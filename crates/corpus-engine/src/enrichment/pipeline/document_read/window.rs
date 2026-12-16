// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/corpus-engine/src/enrichment/pipeline/document_read/window.rs@4b029d3d0
//! The window reader (ONTOLOGY_METHOD §Reading): one call reads a whole
//! chapter, a window of documents in clock order (`window_manifest` in the
//! build crate), and names each particular once across them. Two claims in two
//! messages the model reads as one deal reach RESOLVE as one subject
//! ([`SubjectScope::Chapter`]), and RESOLVE decides only across windows.
//!
//! The model writes values and quotes; code keeps the contract. Every declared
//! field is answered, or unknown with a reason; a closed value is one of its
//! declared values; a reference is a record the document's own fields name, or
//! words the document holds; a field's evidence is in the claim's own
//! document. A claim whose quote is not in its document is refused by
//! validation (`validate_and_stamp`), never projected.

use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap};

use serde_json::{json, Value};
use tracing::{debug, info, trace, warn};

use super::line_classes::LineClasses;
use super::pick::{candidates, Candidate};
use super::validation::{field_evidence_exists, metadata_strings};
use super::{
    DocumentReadClaim, DocumentReadField, DocumentReadOutcome, DocumentReadRefusal,
    DocumentReadStatus, SubjectScope,
};
use crate::enrichment::atlas::precision::{Precision, SourcePrecision};
use crate::enrichment::atlas::resolution_records::decides;
use crate::enrichment::atlas::SourceDocument;
use crate::enrichment::ontology::{
    AttrDecl, AttrFamily, OntologyPolicies, OntologyTypeDecl, SourceDecl, SupersessionClock,
    TypeIndex,
};
use crate::enrichment::pipeline::pipelines::literary::prepare_phase_json;
use crate::enrichment::pipeline::text_helpers::strip_reasoning_tags;
use crate::enrichment::pipeline::types::{ChapterInput, ChatPrompt};
use crate::error::{Error, Result};
use crate::InferenceFn;

pub(super) const WINDOW_PHASE: &str = "document_window";
/// The shortest opening run of a drifting quote that anchors it to a sentence:
/// shorter runs ("I think that the Court") recur across a transcript.
const PREFIX_WORDS: usize = 8;
const PROMPT: &str = include_str!("window_prompt.md");
/// The request of a window read as verdicts (`window_verdicts.rs`).
const VERDICT_PROMPT: &str = include_str!("window_verdict_prompt.md");
/// Set, a window whose documents' fields name what their statements are
/// about is read as verdicts. Experimental, as `SOVEREIGN_WINDOW_SCHEMA` is.
const VERDICTS_ENV: &str = "SOVEREIGN_WINDOW_VERDICTS";
/// A claim's `grade` in the answer shape (`{grade}` in `PROMPT`), shown only
/// when a kind the window reads lists grades: offered to a recipe with none,
/// the reader wrote the stage there (`the_grade_slot_is_shown_only_when_a_kind_lists_grades`).
pub(super) const GRADE_SLOT: &str = "\"grade\": <one of its kind's grades, when it lists them>, ";
const SYSTEM: &str = "You read documents and write what an ontology describes, as JSON.";
/// The answer a window's call is given, its reasoning included: the engine
/// counts both against it. A window holds about 5k tokens
/// (`window_manifest::WINDOW_CHARS`), so prompt and answer fit 128k, the
/// context the system is held to (a 64GB machine on a capable local model,
/// operator 2026-10-14). The longest reasoning and answer on the worlds'
/// windows ran to ~47k tokens (runs/loop/reader-think-uncapped, 2026-10-14);
/// these two values are that arm's, so its reads are the default's.
const MAX_ANSWER_TOKENS: u32 = 64_000;

/// How many times an answer may write one statement, identical in every
/// field, before it counts as repeating itself (`ask`).
const REPEATED: usize = 3;
/// The reader reasons before it answers. Set on the prompt, so the answer
/// store keys a read by it (`asker::chat_key`). An engine that honours it
/// closes the reasoning here and answers; one that does not (DeepSeek) is
/// still held by `MAX_ANSWER_TOKENS`. Just above the 35B-A3B's longest
/// reasoning on world-s4's windows (21,241 tokens over 47 calls,
/// runs/loop/local35b-s4-*): at 48,000 the dense 27B, decoding at 11.9 tok/s,
/// was still reasoning at the daemon's 3600s deadline (model-track-prereg.md).
const THINKING_TOKENS: u32 = 22_000;

/// What the window reader reads from a declaration: the claim kinds it reads,
/// each with its subject type, and the types it names particulars of, each
/// once: those subjects, then every other type RESOLVE decides.
struct Contract<'a> {
    kinds: Vec<(&'a OntologyTypeDecl, &'a OntologyTypeDecl)>,
    subjects: Vec<&'a OntologyTypeDecl>,
}

impl<'a> Contract<'a> {
    fn of(policies: &'a OntologyPolicies) -> Self {
        let kinds: Vec<_> = policies
            .shape
            .types
            .iter()
            .filter(|t| super::schema::read_kind(t, policies))
            // A kind read only by its rules is not the window reader's to
            // read (`read_by = "rules"`, spec/ONTOLOGY.md 4.4): its prompt
            // does not list it, and RESOLVE refuses a reading of it.
            .filter(|t| !t.read_only_by_rules())
            .filter_map(|t| Some((t, policies.type_decl(t.read_subject()?)?)))
            .collect();
        let index = TypeIndex::from_policies(policies);
        let mut subjects: Vec<&OntologyTypeDecl> = Vec::new();
        let decided = policies
            .shape
            .types
            .iter()
            .filter(|t| decides(&index, &t.name));
        for s in kinds.iter().map(|(_, s)| *s).chain(decided) {
            if !subjects.iter().any(|t| t.name == s.name) {
                subjects.push(s);
            }
        }
        Self { kinds, subjects }
    }

    /// Every type a read reference names, or a subject its metadata source
    /// names: the types a document lists its candidates of.
    fn named(
        &self,
        policies: &'a OntologyPolicies,
        index: &TypeIndex<'a>,
    ) -> Vec<&'a OntologyTypeDecl> {
        let mut names: BTreeSet<&str> = BTreeSet::new();
        for (kind, subject) in &self.kinds {
            let attrs = read_attrs(index, kind).into_iter().chain(
                subject_attrs(policies, index, &subject.name)
                    .into_iter()
                    .map(Cow::Borrowed),
            );
            for attr in attrs {
                // The target's name borrowed from its declaration: an owned
                // field (a relation's `to`) cannot lend its own.
                if let AttrFamily::Ref { of } = &attr.family {
                    if let Some(target) = policies.type_decl(of) {
                        names.insert(target.name.as_str());
                    }
                }
            }
            if matches!(subject.source, Some(SourceDecl::Metadata(_))) {
                names.insert(subject.name.as_str());
            }
        }
        names
            .into_iter()
            .filter_map(|n| policies.type_decl(n))
            .collect()
    }
}

fn read_attrs<'a>(index: &TypeIndex<'a>, kind: &'a OntologyTypeDecl) -> Vec<Cow<'a, AttrDecl>> {
    super::schema::statement_attributes(index, kind)
        .into_iter()
        .filter(|a| a.derived.is_none())
        // A start the kind's `period` derives at RESOLVE is not the reader's
        // to state (spec/ONTOLOGY.md 4.7).
        .filter(|a| !kind.resolved_fields().contains(&a.name.as_str()))
        .collect()
}

fn subject_attrs<'a>(
    policies: &'a OntologyPolicies,
    index: &TypeIndex<'a>,
    subject: &str,
) -> Vec<&'a AttrDecl> {
    super::schema::subject_read_attributes(policies, index, subject)
        .into_iter()
        .filter(|a| a.derived.is_none())
        .collect()
}

fn attr_line(attr: &AttrDecl) -> String {
    let kind = match &attr.family {
        AttrFamily::Text { .. } => "text".to_string(),
        AttrFamily::Quantity { unit: Some(u) } => format!("a number, in {u}"),
        AttrFamily::Quantity { unit: None } => "a number".to_string(),
        AttrFamily::Time { .. } => "a time".to_string(),
        AttrFamily::Ref { of } => format!("a {of}"),
    };
    let mut line = format!("  * {} ({kind})", attr.name);
    if !attr.description.is_empty() {
        line.push_str(&format!(": {}", attr.description));
    }
    if let AttrFamily::Text { values } = &attr.family {
        if !values.is_empty() {
            line.push_str(&format!(" One of: {}.", values.join(" | ")));
        }
    }
    line
}

/// `PROMPT` with the grade slot the declaration calls for, and the names a
/// particular's `type` and a claim's `kind` take, each set listed apart.
fn answer_shape(template: &str, contract: &Contract<'_>, policies: &OntologyPolicies) -> String {
    let graded = contract.kinds.iter().any(|(k, _)| !k.grades.is_empty());
    let names = |it: &mut dyn Iterator<Item = &str>| it.collect::<Vec<_>>().join(" | ");
    let (order, supersession) = match policies.change.clock {
        SupersessionClock::DocumentDate => (
            "in date order",
            "- A document that says one particular is replaced by, rolled into or superseded \
             by another: the first has ended, the second has begun. Write the first's ending \
             even when nothing else in the window speaks of it.",
        ),
        SupersessionClock::Narrative => (
            "in the order of one work's parts",
            "- A document that says one particular is replaced by, rolled into or superseded \
             by another: the first has ended, the second has begun. Write the first's ending \
             even when nothing else in the window speaks of it.",
        ),
        SupersessionClock::None => ("as independent reference documents", ""),
    };
    template
        .replace("{grade}", if graded { GRADE_SLOT } else { "" })
        .replace("{order}", order)
        .replace("{supersession}", supersession)
        .replace("{reading_unit}", match policies.change.clock {
            SupersessionClock::DocumentDate => "Read the documents as one stream.",
            SupersessionClock::Narrative => "Read the parts as one work, in their narrative order.",
            SupersessionClock::None => "Read the documents as independent references; their order implies no ending or supersession.",
        })
        .replace(
            "{types}",
            &names(&mut contract.subjects.iter().map(|t| t.name.as_str())),
        )
        .replace(
            "{kinds}",
            &names(&mut contract.kinds.iter().map(|(k, _)| k.name.as_str())),
        )
}

/// Beside a document some kind's `documents` does not admit, the statement
/// kinds it can state (`documents` on a claim type, the one filter RESOLVE
/// holds each claim to, `resolution_admission`). Shown only there, so a
/// corpus that declares no `documents` reads byte for byte as before. Told
/// before the read, the reader can write what such a document says as the
/// kind it is; told only after, the statement is refused and lost
/// (court-graph-all, 2026-11-11: 8 holdings and 5 dispositions read from
/// dissents and argument, FINDINGS §25). Named positively: the same rule as
/// "Not a source of: …, write it as another kind or not at all" made the
/// reader write nothing for a dissent, twice, where it had read 21 positions
/// (court-graph-bench, FINDINGS §28).
const STATES_ONLY: &str = "States only";

/// The reading rule that line asks for, shown once when any kind declares
/// `documents`.
const NOT_A_SOURCE_RULE: &str = "A document's \"States only\" line names the statement \
     kinds it can state: write each statement it makes as one of those kinds.";

/// The ontology as the prompt shows it, generated from the declaration alone.
fn ontology_text(
    contract: &Contract<'_>,
    policies: &OntologyPolicies,
    index: &TypeIndex<'_>,
) -> String {
    let mut out = vec!["Statement kinds, written in `claims`:".to_string()];
    if contract.kinds.iter().any(|(k, _)| !k.documents.is_empty()) {
        out.push(NOT_A_SOURCE_RULE.to_string());
    }
    for (kind, subject) in &contract.kinds {
        out.push(format!(
            "- {} (a statement about one {}): {}",
            kind.name, subject.name, kind.description
        ));
        out.extend(read_attrs(index, kind).iter().map(|a| attr_line(a)));
        if !kind.grades.is_empty() {
            out.push(format!(
                "  Grade, its evidence, strongest first: {}.",
                kind.grades.join(" | ")
            ));
        }
    }
    out.push("Types, written in `particulars`:".to_string());
    // Once, not per type (oc-gjdisu): a record named beside a document needs
    // no particular (`named_particulars`).
    if contract
        .subjects
        .iter()
        .any(|t| matches!(t.source, Some(SourceDecl::Metadata(_))))
    {
        out.push(
            "A record named beside a document (\"Named here\") need not be written in \
             `particulars`: give its name as a statement's `about` or a field's value."
                .to_string(),
        );
    }
    for subject in &contract.subjects {
        out.push(format!("- {}: {}", subject.name, subject.description));
        if let Some(same) = &subject.identity_criterion {
            out.push(format!("  Same {} when: {same}", subject.name));
        }
        if matches!(subject.source, Some(SourceDecl::Metadata(_))) {
            out.push(format!(
                "  Named beside each document that names one; write it as one of those names."
            ));
        }
        out.extend(
            subject_attrs(policies, index, &subject.name)
                .into_iter()
                .map(attr_line),
        );
    }
    if !policies.prose.guidance.trim().is_empty() {
        out.push(format!("Guidance: {}", policies.prose.guidance.trim()));
    }
    out.join("\n")
}

/// The fields a document shows beside its text: the ones the declaration
/// reads, its document stamps, its author and its metadata sources' fields.
/// The author is shown as `validate` says it is: without it a transcript
/// turn named its speaker only by an id (congress-trades-119's reader saw
/// `member_id: C001103`, never "Buddy Carter", 2026-12-09).
fn shown_fields(policies: &OntologyPolicies) -> Vec<String> {
    let mut fields: Vec<String> = Vec::new();
    let mut add = |f: &str| {
        if !fields.iter().any(|x| x == f) {
            fields.push(f.to_string());
        }
    };
    if let Some(d) = &policies.change.document {
        for (_, f) in d.declared() {
            add(f);
        }
        if let Some(f) = d.author.as_deref() {
            add(f);
        }
    }
    for t in &policies.shape.types {
        if let Some(SourceDecl::Metadata(src)) = &t.source {
            for f in &src.metadata {
                add(f);
            }
        }
    }
    fields
}

fn compose(
    chapter: &ChapterInput,
    policies: &OntologyPolicies,
    index: &TypeIndex<'_>,
    contract: &Contract<'_>,
    labels: &[String],
    classes: &LineClasses,
    plan: Option<&verdicts::Plan>,
    names: &HashMap<String, BTreeSet<String>>,
) -> ChatPrompt {
    let fields = shown_fields(policies);
    let named = contract.named(policies, index);
    let by_key = shown::labels(&chapter.source_documents, labels);
    let documents: String = chapter
        .source_documents
        .iter()
        .zip(labels)
        .enumerate()
        .map(|(k, (doc, label))| {
            let mut head = vec![format!("=== {label} ===")];
            let picked: Vec<(String, Candidate)> = named
                .iter()
                .flat_map(|t| {
                    let name = t.name.clone();
                    candidates(doc, policies, t)
                        .shown
                        .into_iter()
                        .map(move |c| (name.clone(), c))
                })
                .collect();
            // Experimental, off unless set: a field "Named here" already lists,
            // and the id and thread a claim is stamped with, are not shown
            // again. Shown, a transcript turn's header outweighed its words: a
            // justice's four names twice and three stamps, about 450
            // characters over turns of about 300, and argument windows of
            // 19,000-29,650 prompt tokens (court-graph-all, 2026-11-10).
            let slim = std::env::var_os("SOVEREIGN_WINDOW_SLIM_HEADER").is_some();
            let covered: BTreeSet<&str> = picked.iter().map(|(_, c)| c.field()).collect();
            let stamps: Vec<&str> = policies
                .change
                .document
                .as_ref()
                .map(|d| {
                    [d.id.as_deref(), d.thread.as_deref()]
                        .into_iter()
                        .flatten()
                        .collect()
                })
                .unwrap_or_default();
            for f in &fields {
                if slim && (covered.contains(f.as_str()) || stamps.contains(&f.as_str())) {
                    continue;
                }
                if let Some(v) = doc.metadata().get(f) {
                    let v = metadata_strings(v).join(", ");
                    if !v.is_empty() {
                        head.push(format!("{f}: {v}"));
                    }
                }
            }
            let listed: Vec<String> = picked.iter().map(|(of, c)| c.shown(of)).collect();
            if !listed.is_empty() {
                head.push(format!("Named here: {}", listed.join("; ")));
            }
            let own = shown::own_text(doc, classes);
            let admitted = |k: &OntologyTypeDecl| offered(k, doc, &own, policies, names);
            if contract.kinds.iter().any(|(k, _)| !admitted(k)) {
                let states: Vec<&str> = contract
                    .kinds
                    .iter()
                    .filter(|(k, _)| admitted(k))
                    .map(|(k, _)| k.name.as_str())
                    .collect();
                head.push(format!(
                    "{STATES_ONLY}: {}",
                    if states.is_empty() {
                        "none of the statement kinds".to_string()
                    } else {
                        states.join(", ")
                    }
                ));
            }
            let body = match plan {
                Some(plan) => plan.shown(k).to_string(),
                None => shown::shown_text(doc, classes, &by_key),
            };
            format!("{}\n\n{body}\n", head.join("\n"))
        })
        .collect::<Vec<_>>()
        .join("\n");
    let template = if plan.is_some() {
        VERDICT_PROMPT
    } else {
        PROMPT
    };
    let user = answer_shape(template, contract, policies)
        .replace("{ontology}", &ontology_text(contract, policies, index))
        .replace("{documents}", &documents);
    let mut prompt = ChatPrompt::new(SYSTEM, user)
        .with_phase_id(WINDOW_PHASE)
        .with_max_output_tokens(MAX_ANSWER_TOKENS);
    // Experimental, off unless set (lean test 2, 2026-11-09): whether this
    // becomes a recipe key is the operator's call. After a forced close of
    // its thinking, Flash wrote `doc` and `who` for `document` and `said_by`
    // in 3 of 5 windows, and every claim of those windows was lost.
    if std::env::var_os("SOVEREIGN_WINDOW_SCHEMA").is_some() {
        prompt = prompt.with_response_schema("document_window", answer_schema(contract));
    }
    // The verdict read's schema is the window's own: its labels, their
    // order, each document's lines and admitted kinds.
    if let Some(plan) = plan {
        prompt = prompt.with_response_schema("document_window_verdicts", plan.schema());
    }
    prompt.thinking_tokens = Some(THINKING_TOKENS);
    prompt
}

/// The shape `PROMPT` asks for, as a JSON Schema: the fields' names, the closed
/// sets of a particular's `type` and a claim's `kind`, and an answer that closes.
///
/// The caps make that closing certain. Uncapped, one window of a five-window case
/// ran to ~48,000 tokens and the 3600s deadline, and another passed 15,000 when
/// the others took 1,000-7,000 (lean test 2 pilot, 2026-11-09).
///
/// A quote is a span the check widens to its sentence (`sentence_of`), so 400
/// characters lose no sentence. At 1,000, an argument window wrote 40 quotes
/// near the cap, 38 of them reworded speech the check refused, in 802s
/// (court-graph-a sec_00021, 2026-11-09).
fn answer_schema(contract: &Contract<'_>) -> Value {
    let text = json!({"type": "string", "maxLength": 200});
    let quote = json!({"type": "string", "maxLength": 400});
    // Experimental, a probe's knob like SOVEREIGN_WINDOW_SCHEMA itself: the
    // windows that filled 40 claims kept 0-13 of them, as if a full answer
    // were a paraphrased one (court-graph-all, 2026-11-10).
    let max_claims: u64 = std::env::var("SOVEREIGN_WINDOW_MAX_CLAIMS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(40);
    let types: Vec<&str> = contract.subjects.iter().map(|t| t.name.as_str()).collect();
    let kinds: Vec<&str> = contract
        .kinds
        .iter()
        .map(|(k, _)| k.name.as_str())
        .collect();
    let mut claim = json!({
        "kind": {"enum": kinds},
        "about": text,
        "document": text,
        "quote": quote,
        "said_by": text,
        "fields": {"type": "object"},
    });
    if contract.kinds.iter().any(|(k, _)| !k.grades.is_empty()) {
        claim["grade"] = text.clone();
    }
    json!({
        "type": "object",
        "properties": {
            "particulars": {"type": "array", "maxItems": 30, "items": {
                "type": "object",
                "properties": {
                    "ref": text,
                    "type": {"enum": types},
                    "name": text,
                    "other_names": {"type": "array", "maxItems": 8, "items": text},
                    "fields": {"type": "object"},
                },
                "required": ["ref", "type", "name"],
            }},
            "claims": {"type": "array", "maxItems": max_claims, "items": {
                "type": "object",
                "properties": claim,
                "required": ["kind", "about", "document", "quote", "said_by", "fields"],
            }},
        },
        "required": ["particulars", "claims"],
    })
}

/// What the reader asks, rendered from the declaration: a change to the
/// prompt or the ontology's rendering changes the read contract's fingerprint.
pub(super) fn contract_value(policies: &OntologyPolicies) -> Value {
    let index = TypeIndex::from_policies(policies);
    let contract = Contract::of(policies);
    json!({
        "reader": "window",
        "prompt": answer_shape(PROMPT, &contract, policies),
        "ontology": ontology_text(&contract, policies, &index),
        "shown_fields": shown_fields(policies),
        "max_answer_tokens": MAX_ANSWER_TOKENS,
        "thinking_tokens": THINKING_TOKENS,
    })
}

/// Read `chapter` in one call and return the envelope `parse_response` reads.
/// It is read as verdicts when `SOVEREIGN_WINDOW_VERDICTS` is set
/// (`verdict_plan`).
pub async fn read(
    chapter: &ChapterInput,
    policies: &OntologyPolicies,
    classes: &LineClasses,
    infer: &InferenceFn,
) -> Result<String> {
    let verdicts = std::env::var_os(VERDICTS_ENV).is_some();
    read_as(chapter, policies, classes, infer, verdicts).await
}

/// [`read`], with whether the window is read as verdicts given rather than
/// read from the environment.
pub(super) async fn read_as(
    chapter: &ChapterInput,
    policies: &OntologyPolicies,
    classes: &LineClasses,
    infer: &InferenceFn,
    verdicts: bool,
) -> Result<String> {
    let documents = read_window(chapter, policies, classes, infer, verdicts).await?;
    serde_json::to_string(&json!({ "documents": documents, "subjects": SubjectScope::Chapter }))
        .map_err(|e| Error::Serialization(format!("window reader envelope: {e}")))
}

/// Every document of `chapter` with nothing read and `status`, for `reason`.
fn blank(
    chapter: &ChapterInput,
    policies: &OntologyPolicies,
    classes: &LineClasses,
    status: DocumentReadStatus,
    reason: &str,
) -> Vec<DocumentReadOutcome> {
    let index = TypeIndex::from_policies(policies);
    let contract = Contract::of(policies);
    let labels: Vec<String> = (1..=chapter.source_documents.len())
        .map(|n| format!("d{n}"))
        .collect();
    let owns: Vec<String> = chapter
        .source_documents
        .iter()
        .map(|doc| shown::own_text(doc, classes))
        .collect();
    let quoted: Vec<String> = chapter
        .source_documents
        .iter()
        .map(|doc| shown::quoted_text(doc, classes))
        .collect();
    let (mut documents, _) = envelope(
        chapter,
        policies,
        &index,
        &contract,
        &labels,
        &owns,
        &quoted,
        &json!({"particulars": [], "claims": []}),
        0,
    );
    for o in &mut documents {
        o.status = status;
        o.reason = Some(reason.to_string());
    }
    documents
}

/// Why each document of a window that is not asked is not read.
const NOT_ASKED: &str = "not read: no document of its window is offered a statement kind: its \
                         `documents` filter admits none, or none names a record a kind's \
                         required reference could land on (`required`)";

/// Why a document of a window not asked, which no statement kind's
/// `documents` filter admits, has nothing applicable.
const NO_KIND_ADMITS: &str =
    "nothing applicable: no statement kind's `documents` filter admits the document";

/// One outcome for each document of `chapter`, in its order: the window
/// read once, asked again as the rules below say, and, read as verdicts and
/// unreadable after its second ask, read again in halves (`split`). A
/// document of several whose every statement was refused is then read again
/// alone, once (`alone::again`).
async fn read_window(
    chapter: &ChapterInput,
    policies: &OntologyPolicies,
    classes: &LineClasses,
    infer: &InferenceFn,
    verdicts: bool,
) -> Result<Vec<DocumentReadOutcome>> {
    let index = TypeIndex::from_policies(policies);
    let contract = Contract::of(policies);
    let Some(window) = prepare(chapter, policies, &index, &contract, classes, verdicts)? else {
        let mut documents = blank(
            chapter,
            policies,
            classes,
            DocumentReadStatus::NotRead,
            NOT_ASKED,
        );
        // A document no statement kind's `documents` filter admits can hold
        // no read statement: nothing applies to it, which is a judgement, not
        // a read left undone. Counted as not read, a trade filing made every
        // absence about its member "not searched" ("What has Buddy Carter said
        // about drug prices?", congress-trades-119, 2026-12-08).
        for (o, doc) in documents.iter_mut().zip(&chapter.source_documents) {
            if !contract
                .kinds
                .iter()
                .any(|(k, _)| k.documents.admits(doc.metadata()))
            {
                o.status = DocumentReadStatus::NothingApplicable;
                o.reason = Some(NO_KIND_ADMITS.to_string());
            }
        }
        info!(chapter = %chapter.chapter_id, documents = documents.len(), "document_read/window: no document is offered a statement kind; the window is not asked");
        return Ok(documents);
    };
    let shown = window.shown(chapter, policies, &index, &contract);
    let prompt = &window.prompt;
    // A verdict answer the plan cannot read (cut off, or a line that is not
    // the document's) is asked once more, as a reading the checks mostly
    // refuse is: the window is not failed on one sample. Failing input,
    // named: rung 8's miniature (2026-11-27), 4 of 71 windows failed on one
    // unreadable answer each. Unreadable again, the window is read in halves
    // (`split`).
    let mut asked_again = false;
    let mut documents = match ask(&shown, prompt, infer, None).await {
        Ok(Asked::Read(documents)) => documents,
        Ok(Asked::Unreadable(why)) | Err(Error::Serialization(why)) if shown.verdicts.is_some() => {
            warn!(chapter = %chapter.chapter_id, %why, "document_read/window: the verdicts could not be read; read again");
            asked_again = true;
            match ask(&shown, prompt, infer, Some(MAX_ANSWER_TOKENS)).await? {
                Asked::Read(documents) => documents,
                Asked::Unreadable(why) => {
                    return split(chapter, policies, classes, infer, why).await;
                }
            }
        }
        Ok(Asked::Unreadable(why)) => return Err(Error::Serialization(why)),
        Err(e) => return Err(e),
    };
    let (kept, refused) = tally(&documents, &window.owns);
    // A reading whose statements the checks mostly refuse shows its own
    // failure, with no truth consulted: the same request is asked once more,
    // and the reading they keep more of stands. The per-call budget is the
    // prompt's own, so the wire request is the same; it keys the answer
    // store apart (`asker::chat_key`), as a retry path's does, so the second
    // ask is a second sample and a replay gives both. Failing input, named:
    // window_again_tests.rs. A reading that left a document unjudged with
    // nothing refused there (its answer cut at the budget, or statements that
    // named no document of the window) failed as an answer, not as readings
    // the checks refused, and is asked again too; the reading that keeps more stands, and of two that keep as
    // many, the one that leaves fewer unjudged. Failing input, named:
    // court-graph-bench (2026-11-11), two answers for one dissent window that
    // fell into writing one sentence 100 times, or `435.300-` without end,
    // until the budget cut them (court-graph FINDINGS §28-29).
    let unjudged = |d: &[DocumentReadOutcome]| {
        d.iter()
            .filter(|o| o.status == DocumentReadStatus::CouldNotJudge && o.refused.is_empty())
            .count()
    };
    let unjudged_first = unjudged(&documents);
    if !asked_again && (refused > kept || unjudged_first > 0) {
        match ask(&shown, prompt, infer, Some(MAX_ANSWER_TOKENS)).await {
            Ok(Asked::Unreadable(why)) => {
                warn!(chapter = %chapter.chapter_id, %why, "document_read/window: the second reading's verdicts could not be read; the first stands");
            }
            Ok(Asked::Read(again)) => {
                let (kept_again, refused_again) = tally(&again, &window.owns);
                let unjudged_again = unjudged(&again);
                info!(chapter = %chapter.chapter_id, kept, refused, unjudged = unjudged_first, kept_again, refused_again, unjudged_again, "document_read/window: the reading refused most or left documents unjudged; read again");
                if kept_again > kept || (kept_again == kept && unjudged_again < unjudged_first) {
                    documents = again;
                }
            }
            Err(e) => {
                warn!(chapter = %chapter.chapter_id, error = %e, "document_read/window: the second reading failed; the first stands");
            }
        }
    }
    alone::again(chapter, policies, classes, infer, verdicts, &mut documents).await;
    Ok(documents)
}

/// What a window shows the reader and asks, composed once: its labels, each
/// document's own and quoted lines, its verdict plan when it is read as
/// verdicts, and the prompt.
struct Window {
    labels: Vec<String>,
    owns: Vec<String>,
    quoted: Vec<String>,
    plan: Option<verdicts::Plan>,
    prompt: ChatPrompt,
}

impl Window {
    fn shown<'a>(
        &'a self,
        chapter: &'a ChapterInput,
        policies: &'a OntologyPolicies,
        index: &'a TypeIndex<'a>,
        contract: &'a Contract<'a>,
    ) -> Shown<'a> {
        Shown {
            chapter,
            policies,
            index,
            contract,
            labels: &self.labels,
            owns: &self.owns,
            quoted: &self.quoted,
            verdicts: self.plan.as_ref(),
        }
    }
}

/// The window [`read_window`] asks of `chapter`, or `None` when it is not
/// asked: no document of it can ground a required reference (`required`).
fn prepare(
    chapter: &ChapterInput,
    policies: &OntologyPolicies,
    index: &TypeIndex<'_>,
    contract: &Contract<'_>,
    classes: &LineClasses,
    verdicts: bool,
) -> Result<Option<Window>> {
    if contract.kinds.is_empty() {
        return Err(Error::InvalidInput(
            "the window reader found no eligible declared claim kind".into(),
        ));
    }
    let labels: Vec<String> = (1..=chapter.source_documents.len())
        .map(|n| format!("d{n}"))
        .collect();
    let names = window_names(chapter, policies, classes);
    if !asked(chapter, policies, contract, classes, &names) {
        return Ok(None);
    }
    let plan = verdicts
        .then(|| verdict_plan(chapter, policies, index, contract, &labels, classes))
        .flatten();
    if let Some(plan) = &plan {
        debug!(chapter = %chapter.chapter_id, lines = plan.lines(), "document_read/window: read as verdicts, one for each numbered line");
    }
    let prompt = compose(
        chapter,
        policies,
        index,
        contract,
        &labels,
        classes,
        plan.as_ref(),
        &names,
    );
    debug!(chapter = %chapter.chapter_id, documents = labels.len(), prompt_chars = prompt.user.len(), "document_read/window: asking");
    // What the model sees and says, whole, so a miss is diagnosed from the
    // read itself: the labels map d1..dn back to document keys.
    let keys: Vec<String> = chapter
        .source_documents
        .iter()
        .zip(&labels)
        .map(|(doc, label)| format!("{label}={}", doc.key()))
        .collect();
    trace!(chapter = %chapter.chapter_id, labels = %keys.join(" "), prompt = %prompt.user, "document_read/window: prompt");
    let owns: Vec<String> = chapter
        .source_documents
        .iter()
        .map(|doc| shown::own_text(doc, classes))
        .collect();
    let quoted: Vec<String> = chapter
        .source_documents
        .iter()
        .map(|doc| shown::quoted_text(doc, classes))
        .collect();
    Ok(Some(Window {
        labels,
        owns,
        quoted,
        plan,
        prompt,
    }))
}

/// A window read as verdicts whose answer could not be read when it was
/// asked and again when it was asked once more is read again in halves, each
/// a window of its own: asked, asked again and split as any window is, down
/// to one document. The halves are the first `ceil(n / 2)` documents and the
/// rest, read in that order, so a replay asks the same questions. Each is a
/// fresh question with its own key (its prompt shows only its documents).
/// Their outcomes come back in the chapter's document order, with one
/// particular one reference as one read gives it (`merge`). A document whose
/// own window is still unreadable is reported `could_not_judge`, with why,
/// never dropped. Failing input, named: rung 8 attempt 5 (2026-12-01), window
/// sec_00167 (19 documents, a 20,637-byte request) answered `{` and 49,063
/// characters of whitespace twice under the verdict schema, the chapter
/// failed, and its 19 documents went unjudged.
async fn split(
    chapter: &ChapterInput,
    policies: &OntologyPolicies,
    classes: &LineClasses,
    infer: &InferenceFn,
    why: String,
) -> Result<Vec<DocumentReadOutcome>> {
    let n = chapter.source_documents.len();
    if n <= 1 {
        warn!(chapter = %chapter.chapter_id, %why, "document_read/window: a document's verdicts could not be read alone, asked twice; it is not judged");
        return Ok(blank(
            chapter,
            policies,
            classes,
            DocumentReadStatus::CouldNotJudge,
            &format!(
                "could not judge: its window's verdict answer could not be read, asked twice, \
                 nor its own read alone, asked twice: {why}"
            ),
        ));
    }
    let mid = n.div_ceil(2);
    warn!(chapter = %chapter.chapter_id, documents = n, first = mid, %why, "document_read/window: the verdicts could not be read, asked twice; read again in halves");
    let mut reads = Vec::new();
    for part in [
        &chapter.source_documents[..mid],
        &chapter.source_documents[mid..],
    ] {
        let half = ChapterInput {
            source_documents: part.to_vec(),
            ..chapter.clone()
        };
        reads.push(Box::pin(read_window(&half, policies, classes, infer, true)).await?);
    }
    Ok(merge(&chapter.chapter_id, reads))
}

/// The outcomes of a window's parts as one read gives them: in order, and
/// each part's particular references (`<chapter>/<ref>`, numbered within its
/// own read, so two parts' `p1` may be two particulars) renumbered over the
/// whole window, one reference for one particular (its type and name, which
/// is what a verdict read names it by: `window_verdicts::Plan::standard`),
/// numbered in order of first mention.
fn merge(chapter_id: &str, reads: Vec<Vec<DocumentReadOutcome>>) -> Vec<DocumentReadOutcome> {
    let mut refs: Vec<(String, String)> = Vec::new();
    let mut renumber = |ty: &str, name: &str| {
        let at = refs
            .iter()
            .position(|(t, n)| t == ty && n == name)
            .unwrap_or_else(|| {
                refs.push((ty.to_string(), name.to_string()));
                refs.len() - 1
            });
        format!("{chapter_id}/p{}", at + 1)
    };
    let mut merged = Vec::new();
    for mut outcome in reads.into_iter().flatten() {
        for c in &mut outcome.claims {
            c.subject_local_ref = renumber(&c.subject_type, &c.subject_name);
        }
        for p in &mut outcome.particulars {
            p.subject_local_ref = renumber(&p.subject_type, &p.subject_name);
        }
        merged.push(outcome);
    }
    merged
}

/// One ask of a window: its documents' outcomes, or, read as verdicts, why
/// its answer could not be read.
enum Asked {
    Read(Vec<DocumentReadOutcome>),
    Unreadable(String),
}

/// Whether a window is asked at all: one where no document is offered a
/// statement kind is not (`read`), whether its documents' filters admit none
/// (`documents`) or none can ground a required reference (`required`). A
/// kind read only by its rules is not the reader's, so a window of rule-read
/// lines alone is not asked: 878 of 2,430 windows of congress-trades-119
/// (2026-12-08) held only trades, read again by the model for nothing.
fn asked(
    chapter: &ChapterInput,
    policies: &OntologyPolicies,
    contract: &Contract<'_>,
    classes: &LineClasses,
    names: &HashMap<String, BTreeSet<String>>,
) -> bool {
    chapter.source_documents.iter().any(|doc| {
        let own = shown::own_text(doc, classes);
        contract
            .kinds
            .iter()
            .any(|(k, _)| offered(k, doc, &own, policies, names))
    })
}

/// The answer store's keys of the questions [`read`] asks of a window
/// (`asker::chat_key`): its first ask, then its ask again at the per-call
/// budget, in that order; none for a window that is not asked. Composed as
/// `read` composes them, so a store's recorded answer to a window is found by
/// key with no model asked (`ceek-enrich disagreements`, spec/ONTOLOGY.md 4.5).
/// A verdict window read again in halves (`split`) asks its halves' questions
/// too, as does a document read again alone (`alone::again`); they are not
/// listed here, and the window's own two answers are its.
/// The prompt reads the window settings in the environment
/// (`SOVEREIGN_WINDOW_SCHEMA` and the rest) as `read` does, so the keys are
/// those of a read under the same settings.
pub fn question_keys(
    chapter: &ChapterInput,
    policies: &OntologyPolicies,
    classes: &LineClasses,
) -> Vec<String> {
    let index = TypeIndex::from_policies(policies);
    let contract = Contract::of(policies);
    if contract.kinds.is_empty() {
        return Vec::new();
    }
    let labels: Vec<String> = (1..=chapter.source_documents.len())
        .map(|n| format!("d{n}"))
        .collect();
    let names = window_names(chapter, policies, classes);
    if !asked(chapter, policies, &contract, classes, &names) {
        return Vec::new();
    }
    let plan = std::env::var_os(VERDICTS_ENV)
        .and_then(|_| verdict_plan(chapter, policies, &index, &contract, &labels, classes));
    let prompt = compose(
        chapter,
        policies,
        &index,
        &contract,
        &labels,
        classes,
        plan.as_ref(),
        &names,
    );
    vec![
        crate::enrichment::asker::chat_key(&prompt, None),
        crate::enrichment::asker::chat_key(&prompt, Some(MAX_ANSWER_TOKENS)),
    ]
}

/// What one window shows the reader, and what its answer is checked against.
struct Shown<'a> {
    chapter: &'a ChapterInput,
    policies: &'a OntologyPolicies,
    index: &'a TypeIndex<'a>,
    contract: &'a Contract<'a>,
    labels: &'a [String],
    owns: &'a [String],
    quoted: &'a [String],
    /// How the window is read as verdicts, when it is.
    verdicts: Option<&'a verdicts::Plan>,
}

/// The verdict plan of a window read as verdicts (`VERDICTS_ENV`), when every kind a
/// document admits is about the one particular of its subject type that the
/// document's fields name. Any other window is read free, and why is logged:
/// a verdict names no particular, so the fields must.
fn verdict_plan(
    chapter: &ChapterInput,
    policies: &OntologyPolicies,
    index: &TypeIndex<'_>,
    contract: &Contract<'_>,
    labels: &[String],
    classes: &LineClasses,
) -> Option<verdicts::Plan> {
    let by_key = shown::labels(&chapter.source_documents, labels);
    let mut documents = Vec::new();
    for (doc, label) in chapter.source_documents.iter().zip(labels) {
        let mut kinds = Vec::new();
        for (kind, subject) in &contract.kinds {
            if !kind.documents.admits(doc.metadata()) {
                continue;
            }
            let named = candidates(doc, policies, subject).shown;
            let [about] = named.as_slice() else {
                info!(chapter = %chapter.chapter_id, document = %doc.key(), kind = %kind.name, subject = %subject.name, named = named.len(), "document_read/window: a document's fields do not name the one particular a kind it admits is about; the window is read free");
                return None;
            };
            let mut refs = Vec::new();
            let fields = read_attrs(index, kind)
                .iter()
                .filter_map(|attr| {
                    let listed = match &attr.family {
                        AttrFamily::Ref { of } => policies
                            .type_decl(of)
                            .map(|t| candidates(doc, policies, t).shown)
                            .unwrap_or_default(),
                        _ => Vec::new(),
                    };
                    // A required reference's values, each with what cites the
                    // record it lands on (`refs::reference`): the plan offers a
                    // line only the values it names (`quote_names_reference`).
                    if matches!(attr.family, AttrFamily::Ref { .. })
                        && kind.required.contains(&attr.name)
                    {
                        let values = listed
                            .iter()
                            .filter_map(|c| {
                                let value = c.answer().0;
                                let cited = refs::lands_on(&value, listed.iter())?.answer().1;
                                Some((value, cited))
                            })
                            .collect();
                        refs.push((attr.name.clone(), values));
                    }
                    Some((attr.name.clone(), verdicts::field_schema(attr, &listed)?))
                })
                .collect();
            kinds.push(verdicts::Kind {
                name: kind.name.clone(),
                subject: subject.name.clone(),
                about: about.answer().0,
                fields,
                required: kind.required.clone(),
                refs,
            });
        }
        documents.push((
            label.clone(),
            shown::shown_text(doc, classes, &by_key),
            kinds,
        ));
    }
    Some(verdicts::Plan::of(documents, shown::not_a_line))
}

/// The statements a reading kept and the ones it refused, over its documents.
/// Statements kept and refused across a reading's documents. A kept statement
/// whose evidence is not in its own document's words counts as refused: the
/// window keeps it for validation, which drops it. Counted as kept, a reading of
/// 20 statements whose 20 quotes no document held (invented, or one sentence
/// set under four turns) showed nothing refused and was never read again
/// (court-graph-all sec_00003, 2026-11-10). Outcomes are one per document, in
/// window order, as `owns` is.
fn tally(documents: &[DocumentReadOutcome], owns: &[String]) -> (usize, usize) {
    let fold = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    documents.iter().zip(owns).fold((0, 0), |(k, r), (d, own)| {
        let own = fold(own);
        let placed = d
            .claims
            .iter()
            .filter(|c| own.contains(&fold(&c.evidence)))
            .count();
        (k + placed, r + d.refused.len() + d.claims.len() - placed)
    })
}

/// One ask of the window, its answer parsed and enveloped: one outcome per
/// document. `budget` is the per-call override (`InferenceFn`).
async fn ask(
    shown: &Shown<'_>,
    prompt: &ChatPrompt,
    infer: &InferenceFn,
    budget: Option<u32>,
) -> Result<Asked> {
    let chapter = shown.chapter;
    let raw = infer(prompt, budget).await?;
    trace!(chapter = %chapter.chapter_id, answer = %raw, "document_read/window: answer");
    // Verdicts become the free read's answer here, so everything below reads
    // one form. An answer the plan cannot read is said so, with why.
    let raw = match shown.verdicts {
        Some(plan) => match prepare_phase_json(&raw, "phase 1 (window verdicts)")
            .map_err(|e| e.to_string())
            .and_then(|json| serde_json::from_str::<Value>(&json).map_err(|e| e.to_string()))
            .and_then(|verdicts| plan.standard(&verdicts))
        {
            Ok(standard) => standard.to_string(),
            Err(why) => {
                return Ok(Asked::Unreadable(format!(
                    "the window read's verdicts could not be read: {why} ({} chars)",
                    raw.len()
                )))
            }
        },
        None => raw,
    };
    // A failure keeps the answer's tail: it says whether the answer was cut
    // off at its budget or malformed.
    let failed = |why: String| {
        let tail: String = raw
            .chars()
            .rev()
            .take(240)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        Error::Serialization(format!(
            "the window read's answer is not JSON: {why} ({} chars, ending {tail:?})",
            raw.len()
        ))
    };
    let (parsed, unreadable) = read_answer(&raw, &chapter.chapter_id).map_err(failed)?;
    debug!(chapter = %chapter.chapter_id, repaired = parsed.repaired, dropped = parsed.dropped, beside = parsed.beside, in_grade = parsed.in_grade, cut = parsed.cut, "document_read/window: answer parsed");
    let (mut documents, written) = envelope(
        chapter,
        shown.policies,
        shown.index,
        shown.contract,
        shown.labels,
        shown.owns,
        shown.quoted,
        &parsed.value,
        parsed.dropped,
    );
    // What a failed answer says of each document: one it read keeps its
    // statements and the reason beside them; one with nothing read is not
    // "nothing applicable", since the answer may never have reached it.
    let mut unjudge = |why: String| {
        for o in &mut documents {
            match o.status {
                DocumentReadStatus::Read => o.reason = Some(why.clone()),
                DocumentReadStatus::NothingApplicable => {
                    (o.status, o.reason) = (DocumentReadStatus::CouldNotJudge, Some(why.clone()));
                }
                DocumentReadStatus::CouldNotJudge => {
                    o.reason = Some(match o.reason.take() {
                        Some(r) => format!("{why}; {r}"),
                        None => why.clone(),
                    });
                }
                DocumentReadStatus::NotRead => {}
            }
        }
    };
    // An answer that writes one statement over and over has stopped reading:
    // the copies fill a claim cap or run to the output budget, and the
    // documents after them were never reached. Failing input, named:
    // court-graph-all's recorded read (2026-11-10), where 28 of 200 window
    // answers wrote one statement, identical in every field, five times or
    // more (up to 33 of a 40-claim cap), each closed and well-formed, and the
    // rest of each window's documents were reported as stating nothing
    // (court-graph FINDINGS §31). Two copies can be a slip; three are a loop.
    // Counted as written and as read: an answer under the schema wrote one
    // quote 33 times under different document labels, each moved to the one
    // document that holds it, and 27 documents it never reached were
    // reported as stating nothing (court-graph-bench at `window_chars =
    // 6000`, sec_00012, 2026-11-12).
    if unreadable {
        warn!(chapter = %chapter.chapter_id, "document_read/window: the answer never closed and nothing could be read from it; no document is judged");
        unjudge(
            "the window's answer never closed, and no particular or statement could be read \
             from it"
                .to_string(),
        );
    }
    let repeats = answer::repeats(&parsed.value).max(written);
    if repeats >= REPEATED {
        warn!(chapter = %chapter.chapter_id, repeats, "document_read/window: the answer wrote one statement over and over; documents it read nothing in are not judged");
        unjudge(format!(
            "the window's answer wrote one statement {repeats} times: it repeated itself, and \
             its later lines may be unread"
        ));
    }
    if parsed.cut {
        let read = parsed.value["claims"].as_array().map_or(0, Vec::len);
        // The reader sees the answer's text, not why it ended. Failing input,
        // named: court-graph-bench (2026-11-12), four Flash answers of
        // 3,988 to 8,125 tokens, far under their 64,000, that the model ended
        // itself inside a statement (`finish_reason=stop`); each was reported
        // as "cut at its output budget", which it was not.
        warn!(chapter = %chapter.chapter_id, read, dropped = parsed.dropped, "document_read/window: the answer stopped inside its statements; what it read before that is kept");
        unjudge(format!(
            "the window's answer stopped inside its statements after {read} of them, cut at its \
             output budget or ended there by the model: its later lines may be unread; a \
             smaller `window_chars` reads them"
        ));
    }
    Ok(Asked::Read(documents))
}

/// A window answer read as the window read reads it: what follows the
/// reasoning's last close, its JSON block, or, for an answer that never
/// closes, what it wrote before it stopped, element by element
/// (window_cut_tests.rs). With it, whether the answer is unreadable: it never
/// closed and no particular or statement could be read from it, which is not
/// a window that states nothing. An error is why it could not be read.
/// One function, so `ask` and [`recorded_answer`] read an answer one way.
fn read_answer(raw: &str, chapter: &str) -> std::result::Result<(answer::Parsed, bool), String> {
    let cleaned = strip_reasoning_tags(raw);
    // A reasoning closed for the model can go on in the answer and close
    // again: the answer is what follows the last close. Failing input, named:
    // court-graph-bench (2026-11-12, sec_00011 at temperature 0.7), 58,000
    // characters of drafts after the forced close, a second `</think>`, then
    // the answer; read from the first close it held no statement, and all
    // 21 documents were reported as stating nothing.
    const CLOSE: &str = "</think>";
    let (cleaned, answered) = match cleaned.rfind(CLOSE) {
        Some(at) => (cleaned[at + CLOSE.len()..].to_string(), None),
        None => (cleaned, Some(raw)),
    };
    let open = answer::unclosed(&cleaned);
    let none_read = |p: &answer::Parsed| {
        ["particulars", "claims"]
            .iter()
            .all(|k| p.value[*k].as_array().is_none_or(Vec::is_empty))
    };
    let mut unreadable = false;
    let parsed = match (
        prepare_phase_json(
            answered.unwrap_or(cleaned.as_str()),
            "phase 1 (window read)",
        ),
        open,
    ) {
        (Ok(json), _) => answer::parse(&json, chapter),
        (Err(_), Some(json)) => {
            let parsed = answer::parse(json, chapter);
            unreadable = parsed.as_ref().is_ok_and(none_read);
            parsed
        }
        (Err(e), None) => Err(e.to_string()),
    };
    match (parsed, open) {
        (Ok(p), _) => Ok((p, unreadable)),
        (Err(why), Some(_)) => Err(format!(
            "{why}; the answer ended before it closed, cut at its output budget or malformed: \
             a smaller `window_chars` gives each window a shorter answer"
        )),
        (Err(why), None) => Err(why),
    }
}

/// A recorded free-read window answer (the answer store's `document_window`
/// lines, `asker.rs`), read as the read reads it, for a reader outside the
/// engine: `ceek-enrich windows`. Only the answer is read, never judged: what
/// the envelope and the checks make of it needs the window, which the store
/// does not keep. A verdict-form answer (`window_verdicts.rs`, experimental)
/// is not a free read's answer and reads as neither particulars nor claims.
#[derive(Debug, Clone)]
pub struct RecordedAnswer {
    /// The answer: its `particulars` and `claims` as the model wrote them,
    /// after the repairs `window_answer.rs` names.
    pub value: Value,
    /// Particulars and claims not read: they did not parse, or were about a
    /// particular that did not.
    pub dropped: usize,
    /// It ended inside its `particulars` or `claims`: what came after is unread.
    pub cut: bool,
    /// It never closed and nothing could be read from it.
    pub unreadable: bool,
}

/// The phase id a window read's questions carry in the answer store.
pub const RECORDED_PHASE: &str = WINDOW_PHASE;

/// `raw`, a recorded window answer's text, read; an error says why it could
/// not be read.
pub fn recorded_answer(raw: &str) -> std::result::Result<RecordedAnswer, String> {
    let (parsed, unreadable) = read_answer(raw, "recorded")?;
    Ok(RecordedAnswer {
        value: parsed.value,
        dropped: parsed.dropped,
        cut: parsed.cut,
        unreadable,
    })
}

/// Why the reference reading `field` is not grounded by the claim's own
/// `quote`, or `None` when it is (the operator's rule, 2026-11-18). Three
/// cases: evidence in the quote (a pronoun the reader resolved: kept);
/// evidence outside it, such as a name the document declares, while the quote
/// gives one of the reference's names (the particular's name or other names,
/// the value, an address's local part, the evidence's display part: kept);
/// evidence outside it and no name of the reference in it: refused. The
/// llama.cpp slice read "fixed by change 3" from "- with `your patch` merged
/// with ...", its `3` a gdb frame the document declared as a name.
///
/// A reference whose declaration names document fields it may rest on
/// (`rests_on`, the recipe's choice) is kept when those fields list its person
/// ([`super::rests_on`]); without them the rule is the quote alone.
#[allow(clippy::too_many_arguments)]
fn ungrounded_reference(
    fields: &std::collections::BTreeMap<String, DocumentReadField>,
    field: &str,
    of: &str,
    label: &str,
    quote: &str,
    particulars: &[Value],
    index: &TypeIndex<'_>,
    rests_on: &[&str],
    metadata: &serde_json::Map<String, Value>,
    body: &str,
) -> Option<String> {
    let Some(DocumentReadField::Supported {
        value, evidence, ..
    }) = fields.get(field)
    else {
        return None;
    };
    let value = value.as_str().unwrap_or_default();
    let names = particulars::names_for(particulars, index, of, label);
    if quote_names_reference(quote, value, evidence, names.clone()) {
        return None;
    }
    if !rests_on.is_empty() {
        return super::rests_on::ungrounded_by_fields(
            metadata, rests_on, value, &names, evidence, body,
        )
        .map(|why| format!("`{field}`: {why}"));
    }
    Some(format!(
        "reference `{field}` ({value:?}) is not named in the claim's quote; its evidence \
         {evidence:?} is the document's, not the sentence's"
    ))
}

/// Whether `quote` names the reference read as `value`, cited by `evidence`,
/// whose particular goes by `names` ([`ungrounded_reference`]'s rule). The
/// verdict plan asks it of each line and each value a document lists for a
/// required reference, so a line is offered the kind only with the values it
/// names (`verdicts::Plan::of`).
fn quote_names_reference(quote: &str, value: &str, evidence: &str, mut names: Vec<String>) -> bool {
    let fold = |t: &str| {
        t.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    let said = fold(quote);
    if !evidence.trim().is_empty() && said.contains(&fold(evidence)) {
        return true;
    }
    names.push(value.to_string());
    names.extend(value.split_once('@').map(|(local, _)| local.to_string()));
    // The evidence may be a declared address list (a document's `people`):
    // only the names it gives the reference's own address count, which takes
    // in a document's other names for that record ("The Chief Justice" for
    // Burger) and never another person's (FINDINGS §42).
    names.extend(names_for_address(evidence, value));
    // A quote may name a person by family name ("MR. JUSTICE STEWART" for
    // Potter Stewart, whose reading is the address potter.stewart@...): each
    // name's last word of three or more characters counts too. Over court's
    // 365 vote readings, the whole names alone refused 216, most grounded.
    let last: Vec<String> = names.iter().filter_map(|n| last_word(n)).collect();
    if names
        .iter()
        .chain(&last)
        .any(|n| contains_words(&said, &fold(n)))
    {
        return true;
    }
    // An identity may write as one word what the quote spaces out: the record
    // birchhall.example is "Birch Hall" in "the reading room at Birch Hall"
    // (the mail layer fixture's named customer). A token of the identity (an
    // address's local part, or a domain's labels but the last, so never
    // "changes" or "llama" of 3@changes.llama.invalid) counts when one to three
    // consecutive words of the quote, joined, spell it.
    identity_tokens(value)
        .iter()
        .any(|t| spelled_by_words(&said, t))
}

/// The display names `list` gives `address` when it reads as an address list
/// (`"Warren E. Burger" <warren.e.burger@x>, "The Chief Justice" <warren...>`
/// or `3 <3@changes.x>`), case aside; none when it is not one.
fn names_for_address(list: &str, address: &str) -> Vec<String> {
    let want = address.trim().to_lowercase();
    let mut out = Vec::new();
    let mut rest = list;
    while let Some(open) = rest.find('<') {
        let Some(close) = rest[open..].find('>') else {
            break;
        };
        let name = rest[..open]
            .trim()
            .trim_start_matches(',')
            .trim()
            .trim_matches('"')
            .trim();
        let at = rest[open + 1..open + close].trim().to_lowercase();
        if at == want && !name.is_empty() {
            out.push(name.to_string());
        }
        rest = &rest[open + close + 1..];
    }
    out
}

/// The distinctive words of an opaque identity: an address's local part
/// (`potter.stewart@x` -> potter, stewart), or a domain's labels but the last
/// (`birchhall.example` -> birchhall), each of three or more characters; none
/// for a plain name, which the name checks already cover.
fn identity_tokens(value: &str) -> Vec<String> {
    let value = value.trim().to_lowercase();
    let part: String = match value.split_once('@') {
        Some((local, _)) => local.to_string(),
        None if value.contains('.') && !value.contains(char::is_whitespace) => value
            .rsplit_once('.')
            .map_or(String::new(), |(head, _)| head.to_string()),
        None => String::new(),
    };
    part.split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 3)
        .map(str::to_string)
        .collect()
}

/// Whether one to three consecutive words of `said` (already lowercased),
/// joined, spell `token`, within one sentence: words are not joined across
/// `. ! ? ; :`, so "birch. hall" mints no "birchhall" (oc-gjdisu).
fn spelled_by_words(said: &str, token: &str) -> bool {
    said.split(['.', '!', '?', ';', ':']).any(|sentence| {
        let words: Vec<&str> = sentence
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .collect();
        (0..words.len())
            .any(|i| (1..=3).any(|k| i + k <= words.len() && words[i..i + k].concat() == token))
    })
}

/// A name's last word of three or more characters, its address's local part
/// split the same way ("potter.stewart@x" -> "stewart", "William J. Brennan,
/// Jr." -> "Brennan"), or `None` when it has none ("3").
fn last_word(name: &str) -> Option<String> {
    let local = name.split_once('@').map_or(name, |(local, _)| local);
    local
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 3)
        .last()
        .map(str::to_string)
}

/// Whether `needle` occurs in `haystack` as whole words: not inside a longer
/// word or number ("3" is not in "13299").
/// Whether `doc` is offered statement `kind`: its document filter admits it,
/// and each required reference (`required`) could land on a record the
/// document names, by its fields or by a name in its own text (`own`). The
/// names are the run's (`LineClasses::grounds`) and the window's own
/// documents'. A kind with no required reference is offered as its filter
/// says. Failing input, named: the llama.cpp CUDA slice (2026-11-19), where
/// 215 of 376 windows named no record of the other type and were read anyway.
fn offered(
    kind: &OntologyTypeDecl,
    doc: &SourceDocument,
    own: &str,
    policies: &OntologyPolicies,
    names: &HashMap<String, BTreeSet<String>>,
) -> bool {
    if !kind.documents.admits(doc.metadata()) {
        return false;
    }
    let folded = own
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    let words: BTreeSet<&str> = folded.split(' ').collect();
    let sentences: Vec<String> = own
        .split(['.', '!', '?', ';', ':'])
        .map(|s| {
            s.split(|c: char| !c.is_alphanumeric())
                .filter(|w| !w.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase()
        })
        .collect();
    required_refs(kind).all(|of| {
        let Some(target) = policies.type_decl(of) else {
            return false;
        };
        !candidates(doc, policies, target).shown.is_empty()
            || names.get(of).is_some_and(|ns| {
                ns.iter().any(|n| {
                    if n.contains(' ') {
                        // A spaced name within one sentence, as the grounding
                        // rule spells one (`spelled_by_words`): "Birch. Hall"
                        // names no "Birch Hall".
                        sentences.iter().any(|s| contains_words(s, n))
                    } else {
                        words.contains(n.as_str())
                    }
                })
            })
    })
}

/// The types `kind`'s required reference fields name, when the kind is offered
/// only where they can land (`offer_where_grounded`); none otherwise.
fn required_refs(kind: &OntologyTypeDecl) -> impl Iterator<Item = &str> {
    let gated: &[String] = if kind.offer_where_grounded {
        &kind.required
    } else {
        &[]
    };
    gated.iter().filter_map(|r| {
        kind.attributes
            .iter()
            .find(|a| &a.name == r)
            .and_then(|a| match &a.family {
                AttrFamily::Ref { of } => Some(of.as_str()),
                _ => None,
            })
    })
}

/// The names a reader's required references could land on in this window:
/// the run's, and each of the window's own documents' records (a run indexed
/// without them, as a test is, still knows its own window).
fn window_names(
    chapter: &ChapterInput,
    policies: &OntologyPolicies,
    classes: &LineClasses,
) -> HashMap<String, BTreeSet<String>> {
    let mut names = classes.grounds.clone();
    for of in super::line_classes::required_targets(policies) {
        let Some(target) = policies.type_decl(&of) else {
            continue;
        };
        let set = names.entry(of.clone()).or_default();
        for doc in &chapter.source_documents {
            set.extend(super::pick::record_names(doc, policies, target));
        }
        set.retain(|n| !classes.common.contains(n));
    }
    names
}

/// The listed particulars with each identity value that names a candidate by
/// its name, not its identity, landed on that candidate: a value that is no
/// candidate's identity but exactly one candidate's display name or an
/// address identity's local part becomes the candidate's identity, cited by
/// its shown line. A reference field already lands so (`window_refs`). Failing
/// input, named: chunk 0b of the llama.cpp slice (2026-11-19), where the
/// reader wrote change 18433 as `handle: "18433"` beside "Named here: change
/// 18433@changes.llama.invalid (18433)", and RESOLVE matched no record, so
/// both of its closes statements lost their subject. `None` when nothing
/// changed.
fn landed_identities(
    particulars: &[Value],
    index: &TypeIndex<'_>,
    outcomes: &[(DocumentReadOutcome, Vec<(String, Vec<Candidate>)>)],
) -> Option<Vec<Value>> {
    let fold = |s: &str| s.trim().to_lowercase();
    let mut out = particulars.to_vec();
    let mut changed = false;
    for p in &mut out {
        let ty = text(&p["type"]);
        let candidates: Vec<&Candidate> = outcomes
            .iter()
            .flat_map(|(_, named)| named)
            .filter(|(t, _)| *t == ty)
            .flat_map(|(_, cs)| cs)
            .collect();
        if candidates.is_empty() {
            continue;
        }
        let keys = index.effective_identity(&ty).to_vec();
        for (i, key) in keys.iter().enumerate() {
            let Some(Value::Array(items)) = p["fields"].get_mut(key) else {
                continue;
            };
            for item in items.iter_mut() {
                let value = text(&item["value"]);
                let is_identity = candidates.iter().any(|c| match c {
                    Candidate::Record { identity, .. } => {
                        identity.get(i).is_some_and(|v| fold(v) == fold(&value))
                    }
                });
                if value.is_empty() || is_identity {
                    continue;
                }
                let named: Vec<&&Candidate> = candidates
                    .iter()
                    .filter(|c| match c {
                        Candidate::Record {
                            identity, names, ..
                        } => {
                            names.iter().any(|n| fold(n) == fold(&value))
                                || identity.get(i).is_some_and(|v| {
                                    v.split_once('@')
                                        .is_some_and(|(local, _)| fold(local) == fold(&value))
                                })
                        }
                    })
                    .collect();
                // The same record may be named in several documents' fields.
                let mut identities: Vec<String> = named
                    .iter()
                    .filter_map(|c| match c {
                        Candidate::Record { identity, .. } => identity.get(i).cloned(),
                    })
                    .collect();
                identities.sort();
                identities.dedup();
                let [identity] = identities.as_slice() else {
                    continue;
                };
                debug!(%ty, %value, %identity, "document_read/window: a particular's identity given by a candidate's name, landed on the candidate");
                item["value"] = json!(identity);
                item["quote"] = json!(named[0].shown(&ty));
                changed = true;
            }
        }
    }
    changed.then_some(out)
}

/// The particulars a window's statements name by a record its documents'
/// fields offer ("Named here") and the answer does not list: one per such
/// `about`, written as the reader writes a copied one, its identity field cited
/// by the candidate's shown line.
fn named_particulars(
    claims: &[Value],
    particulars: &[Value],
    contract: &Contract<'_>,
    index: &TypeIndex<'_>,
    outcomes: &[(DocumentReadOutcome, Vec<(String, Vec<Candidate>)>)],
) -> Vec<Value> {
    let fold = |s: &str| {
        s.split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    let listed = |about: &str| {
        let want = fold(about);
        particulars.iter().any(|p| {
            text(&p["ref"]) == about
                || particulars::names_of(p).iter().any(|n| n == about)
                || (!want.is_empty()
                    && std::iter::once(text(&p["ref"]))
                        .chain(particulars::names_of(p))
                        .any(|n| fold(&n) == want))
        })
    };
    let mut out: Vec<Value> = Vec::new();
    for claim in claims {
        let about = text(&claim["about"]);
        let kind = text(&claim["kind"]);
        let Some((_, subject)) = contract.kinds.iter().find(|(d, _)| d.name == kind) else {
            continue;
        };
        if about.is_empty() || listed(&about) || out.iter().any(|p| text(&p["ref"]) == about) {
            continue;
        }
        let want = fold(&about);
        let found = outcomes
            .iter()
            .flat_map(|(_, named)| named)
            .filter(|(t, _)| *t == subject.name)
            .flat_map(|(_, cs)| cs)
            .find(|c| match c {
                Candidate::Record {
                    identity, names, ..
                } => names
                    .iter()
                    .chain(std::iter::once(&identity.join(" ")))
                    .chain(identity.iter())
                    .any(|n| fold(n) == want),
            });
        let Some(
            c @ Candidate::Record {
                identity, names, ..
            },
        ) = found
        else {
            continue;
        };
        let keys = index.effective_identity(&subject.name);
        let shown = c.shown(&subject.name);
        let mut fields = serde_json::Map::new();
        for (k, v) in keys.iter().zip(identity) {
            fields.insert(k.clone(), json!([{ "value": v, "quote": shown }]));
        }
        out.push(json!({
            "ref": about,
            "type": subject.name,
            "name": names.first().cloned().unwrap_or_else(|| identity.join(" ")),
            "other_names": [],
            "fields": fields,
        }));
    }
    out
}

fn contains_words(haystack: &str, needle: &str) -> bool {
    !needle.is_empty()
        && haystack.match_indices(needle).any(|(at, _)| {
            let before = haystack[..at].chars().next_back();
            let after = haystack[at + needle.len()..].chars().next();
            before.is_none_or(|c| !c.is_alphanumeric())
                && after.is_none_or(|c| !c.is_alphanumeric())
        })
}

fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

fn fold(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn by() -> Option<SourcePrecision> {
    Some(SourcePrecision::new("reader_window", Precision::Unmeasured))
}

fn supported(value: Value, evidence: &str) -> DocumentReadField {
    DocumentReadField::Supported {
        value,
        evidence: evidence.to_string(),
        by: by(),
    }
}

fn unknown(reason: impl Into<String>) -> DocumentReadField {
    DocumentReadField::Unknown {
        reason: reason.into(),
    }
}

/// One field's reading in `document`: `value` as the model wrote it, cited by
/// `evidence` when that is in the document. A reference is a candidate the
/// document's fields name, words it holds, or a `particulars` label read as
/// its name, cited by `evidence` (`label_name`); nothing else is supported.
fn reading(
    attr: &AttrDecl,
    value: Option<&Value>,
    evidence: Option<&str>,
    document: &SourceDocument,
    named: &[(String, Vec<Candidate>)],
    particulars: &[Value],
    index: &TypeIndex<'_>,
) -> DocumentReadField {
    let Some(value) = value.filter(|v| !v.is_null() && !text(v).is_empty()) else {
        return unknown("the window read states no value");
    };
    let words = text(value);
    let cited = evidence.filter(|e| field_evidence_exists(document, e));
    match &attr.family {
        AttrFamily::Ref { of } => {
            refs::reference(of, &words, cited, document, named, particulars, index)
        }
        _ if cited.is_none() && !field_evidence_exists(document, &words) => unknown(format!(
            "{words:?} was read from a passage that is not in this document"
        )),
        AttrFamily::Text { values } if !values.is_empty() => {
            match values.iter().find(|v| fold(v) == fold(&words)) {
                Some(v) => supported(Value::String(v.clone()), cited.unwrap_or(&words)),
                None => unknown(format!("{words:?} is none of the declared values")),
            }
        }
        AttrFamily::Quantity { .. } => {
            let number = value.as_f64().or_else(|| {
                words
                    .chars()
                    .filter(|c| c.is_ascii_digit() || *c == '.' || *c == '-')
                    .collect::<String>()
                    .parse::<f64>()
                    .ok()
            });
            match number.and_then(serde_json::Number::from_f64) {
                Some(n) => supported(Value::Number(n), cited.unwrap_or(&words)),
                None => unknown(format!("{words:?} is not a number")),
            }
        }
        AttrFamily::Text { .. } | AttrFamily::Time { .. } => {
            supported(Value::String(words.clone()), cited.unwrap_or(&words))
        }
    }
}

/// The sentence a quote stands in, from a document's own lines: the quote's
/// words found in order (whitespace and case aside), widened to the
/// sentence's ends (`.`, `!` or `?` before whitespace, a blank line, or the
/// text's ends), its whitespace flattened as a model writes a quote. Words
/// compare with their edge punctuation trimmed. A model
/// cites a span and code widens it, so no reader spends its reasoning copying
/// across a mail's line wraps: reasoned reads cut quotes at the wrap, 8 words
/// at the median against 12 unreasoned (runs/loop/reader-think-uncapped,
/// 2026-10-14). Longer than `MAX_SENTENCE` bytes, the quote's own lines are
/// cited instead. None when the quote's words are not in the text.
pub(super) fn sentence_of(text: &str, quote: &str) -> Option<String> {
    const MAX_SENTENCE: usize = 600;
    let words: Vec<(usize, &str)> = text
        .split_whitespace()
        .map(|w| (w.as_ptr() as usize - text.as_ptr() as usize, w))
        .collect();
    let want: Vec<&str> = quote.split_whitespace().collect();
    if want.is_empty() {
        return None;
    }
    // A span may stop inside a word's punctuation (".50" of ".50,"): words compare with it trimmed.
    let bare = |w: &str| {
        w.trim_matches(|c: char| !c.is_alphanumeric())
            .to_lowercase()
    };
    let at = words
        .windows(want.len())
        .position(|ws| ws.iter().zip(&want).all(|((_, a), b)| bare(a) == bare(b)))?;
    let start = words[at].0;
    let (last, w) = words[at + want.len() - 1];
    let end = last + w.len();
    let bytes = text.as_bytes();
    let stop = |i: usize| matches!(bytes[i], b'.' | b'!' | b'?');
    let mut a = start;
    // Byte steps: every place they stop is an ASCII byte or an end, so a char boundary.
    while a > 0
        && !(stop(a - 1) && bytes[a].is_ascii_whitespace())
        && !bytes[..a].ends_with(b"\n\n")
    {
        a -= 1;
    }
    let mut b = end;
    while b < text.len()
        && !(b > 0 && stop(b - 1) && bytes[b].is_ascii_whitespace())
        && !bytes[b..].starts_with(b"\n\n")
    {
        b += 1;
    }
    let (a, b) = if b - a > MAX_SENTENCE {
        (
            text[..start].rfind('\n').map_or(0, |i| i + 1),
            text[end..].find('\n').map_or(text.len(), |i| end + i),
        )
    } else {
        (a, b)
    };
    let span = text.get(a..b)?;
    Some(span.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// One outcome per supplied document, in order, from the window's answer.
/// `owns` are the documents' own lines (`own_text`), each claim's quote
/// widened to its sentence in them (`sentence_of`); a claim whose quote is
/// instead in the lines its document quotes or embeds (`quoted`,
/// `quoted_text`) is refused, so only a document's own lines are cited;
/// `dropped` elements of the answer did not parse (`answer::parse`) and count
/// as lost.
#[allow(clippy::too_many_arguments)]
fn envelope(
    chapter: &ChapterInput,
    policies: &OntologyPolicies,
    index: &TypeIndex<'_>,
    contract: &Contract<'_>,
    labels: &[String],
    owns: &[String],
    quoted: &[String],
    answer: &Value,
    dropped: usize,
) -> (Vec<DocumentReadOutcome>, usize) {
    let empty = Vec::new();
    let particulars = answer["particulars"].as_array().unwrap_or(&empty);
    let claims = answer["claims"].as_array().unwrap_or(&empty);
    let named_types = contract.named(policies, index);
    let mut outcomes: Vec<(DocumentReadOutcome, Vec<(String, Vec<Candidate>)>)> = chapter
        .source_documents
        .iter()
        .map(|doc| {
            let named = named_types
                .iter()
                .map(|t| (t.name.clone(), candidates(doc, policies, t).shown))
                .collect();
            (
                DocumentReadOutcome {
                    document_id: doc.key().to_string(),
                    status: DocumentReadStatus::Read,
                    reason: None,
                    claims: Vec::new(),
                    refused: Vec::new(),
                    particulars: Vec::new(),
                },
                named,
            )
        })
        .collect();
    // A statement about a record a document's fields name needs no particular:
    // its `about` may give the candidate's name or identity, and the particular
    // the reader would have copied from "Named here" is written here, field and
    // quote as shown. In chunk 0 of the llama.cpp slice every particular of the
    // first three windows was such a copy, 61% of the answers' characters
    // (2026-11-19).
    let synthesized = named_particulars(claims, particulars, contract, index, &outcomes);
    let landed = landed_identities(particulars, index, &outcomes);
    let extended: Vec<Value>;
    let particulars: &Vec<Value> = if synthesized.is_empty() && landed.is_none() {
        particulars
    } else {
        extended = landed
            .unwrap_or_else(|| particulars.clone())
            .into_iter()
            .chain(synthesized)
            .collect();
        &extended
    };
    let mut lost = dropped;
    let mut carried = 0usize;
    let mut copies = 0usize;
    // How many times each kept statement was written, beside `outcomes`.
    let mut times: Vec<Vec<usize>> = vec![Vec::new(); labels.len()];
    let mut placed = 0usize;
    let mut voices: std::collections::BTreeMap<voice::Voice, usize> = Default::default();
    for claim in claims {
        let kind = text(&claim["kind"]);
        // A statement that names no document of the window is placed by its
        // quote when exactly one document holds it, word for word, as a quote
        // under a slipped label is below. After its thinking was cut, Flash
        // wrote 19 statements with a quote and no `document`, and all 19 were
        // lost (court-graph-bench at `window_chars = 6000`, sec_00011,
        // 2026-11-12). Two documents holding the quote, or none, lose it.
        let labelled = labels.iter().position(|l| *l == text(&claim["document"]));
        // A document's label under another key names the document: the label
        // is the window's own, and no field of the kind takes one. Flash
        // wrote `"doc": "d16"` on 15 of an answer's 21 statements (the same
        // window; lean test 2 and FINDINGS §28 saw `doc` and `source`), and
        // a quote two turns hold ("Yes, sir.") cannot place itself. Such a
        // key is read beside `fields` (`answer::fields_beside`), so it is
        // looked for there. Two different labels name no one document.
        let elsewhere = || {
            let declared: Vec<String> = contract
                .kinds
                .iter()
                .find(|(d, _)| d.name == kind)
                .map(|(d, _)| {
                    read_attrs(index, d)
                        .iter()
                        .map(|a| a.name.clone())
                        .collect()
                })
                .unwrap_or_default();
            let mut named = claim["fields"]
                .as_object()
                .into_iter()
                .flatten()
                .filter(|(key, _)| !declared.contains(key))
                .filter_map(|(_, v)| labels.iter().position(|l| *l == text(v)));
            let first = named.next()?;
            named.all(|k| k == first).then_some(first)
        };
        let held = || {
            let quote = text(&claim["quote"]);
            let mut holders = (0..owns.len())
                .filter(|&j| !quote.trim().is_empty() && sentence_of(&owns[j], &quote).is_some());
            match (holders.next(), holders.next()) {
                (Some(j), None) => Some(j),
                _ => None,
            }
        };
        let Some(k) = labelled.or_else(elsewhere).or_else(held) else {
            lost += 1;
            warn!(chapter = %chapter.chapter_id, %kind, document = %claim["document"], "document_read/window: a claim names no document of the window, and no one document holds its quote; dropped");
            continue;
        };
        if labelled.is_none() {
            placed += 1;
            debug!(chapter = %chapter.chapter_id, %kind, to = %labels[k], "document_read/window: a claim that names no document, placed in the one document that holds its quote");
        }
        // A quote its labelled document does not hold, but exactly one other
        // document of the window does, word for word, belongs to that one: the
        // label slipped, not the quote. Over court-graph-all's recorded
        // answers about a third of the quotes refused were mostly another
        // turn's words (2026-11-10). Two documents holding it, or none, leave
        // the label as written.
        let k = {
            let quote = text(&claim["quote"]);
            if quote.trim().is_empty()
                || sentence_of(&owns[k], &quote).is_some()
                || sentence_of(&quoted[k], &quote).is_some()
            {
                k
            } else {
                let words: Vec<&str> = quote.split_whitespace().collect();
                let opening =
                    (words.len() >= PREFIX_WORDS).then(|| words[..PREFIX_WORDS].join(" "));
                let in_own = opening
                    .as_deref()
                    .is_some_and(|o| sentence_of(&owns[k], o).is_some());
                let mut holders: Vec<usize> = (0..owns.len())
                    .filter(|&j| j != k && sentence_of(&owns[j], &quote).is_some())
                    .collect();
                // Then by its opening words, as a drifting quote is anchored,
                // when its own document does not hold even those.
                if holders.is_empty() && !in_own {
                    if let Some(o) = &opening {
                        holders = (0..owns.len())
                            .filter(|&j| j != k && sentence_of(&owns[j], o).is_some())
                            .collect();
                    }
                }
                match holders.as_slice() {
                    [j] => {
                        debug!(chapter = %chapter.chapter_id, from = %labels[k], to = %labels[*j], "document_read/window: a quote under another document's label, moved to the document that holds it");
                        *j
                    }
                    _ => k,
                }
            }
        };
        let document = &chapter.source_documents[k];
        let (outcome, named) = &mut outcomes[k];
        let refuse = |outcome: &mut DocumentReadOutcome, reason: String| {
            debug!(document = %outcome.document_id, %kind, %reason, "document_read/window: claim refused");
            outcome.refused.push(DocumentReadRefusal {
                kind: kind.clone(),
                reason,
            });
        };
        let Some((decl, subject)) = contract.kinds.iter().find(|(d, _)| d.name == kind) else {
            refuse(
                outcome,
                format!("`{kind}` is not a statement kind this recipe reads"),
            );
            continue;
        };
        let said = text(&claim["about"]);
        // `about` is a particular's ref; a claim that gives the particular's
        // name instead names it as well when exactly one particular goes by
        // that name. Both reads of a window wrote ref `case_1981-041`, name
        // `1981-041`, and 40 claims `about: "1981-041"`, and all 80 were
        // refused (court-graph-all sec_00008, 2026-11-10).
        // Then by its ref, a name or a field's value, case and punctuation
        // aside: replayed over 59 windows, 43 claims were `about: "case
        // 1981-041"` beside ref `case_1981-041`, others the case's SCDB id,
        // which the particular holds as its `case_id` (court-graph-all,
        // 2026-11-10).
        let fold = |s: &str| {
            s.chars()
                .map(|c| {
                    if c.is_alphanumeric() {
                        c.to_ascii_lowercase()
                    } else {
                        ' '
                    }
                })
                .collect::<String>()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        };
        let field_values = |p: &Value| -> Vec<String> {
            p["fields"]
                .as_object()
                .into_iter()
                .flat_map(|m| m.values())
                .flat_map(|v| match v {
                    Value::Array(items) => items
                        .iter()
                        .map(|i| text(&i["value"]))
                        .chain(items.iter().map(text))
                        .collect(),
                    other => vec![text(&other["value"]), text(other)],
                })
                .filter(|s| !s.trim().is_empty())
                .collect()
        };
        let particular = particulars
            .iter()
            .find(|p| text(&p["ref"]) == said)
            .or_else(|| {
                let named: Vec<&Value> = particulars
                    .iter()
                    .filter(|p| particulars::names_of(p).contains(&said))
                    .collect();
                (named.len() == 1).then(|| named[0])
            })
            .or_else(|| {
                let want = fold(&said);
                let named: Vec<&Value> = particulars
                    .iter()
                    .filter(|p| {
                        !want.is_empty()
                            && std::iter::once(text(&p["ref"]))
                                .chain(particulars::names_of(p))
                                .chain(field_values(p))
                                .any(|n| fold(&n) == want)
                    })
                    .collect();
                (named.len() == 1).then(|| named[0])
            });
        let Some(particular) = particular else {
            refuse(
                outcome,
                format!("it is about `{said}`, which names no particular"),
            );
            continue;
        };
        let about = text(&particular["ref"]);
        if text(&particular["type"]) != subject.name {
            refuse(
                outcome,
                format!(
                    "`{about}` is a {}, not a {}",
                    text(&particular["type"]),
                    subject.name
                ),
            );
            continue;
        }
        let quote = text(&claim["quote"]);
        let quote = match sentence_of(&owns[k], &quote) {
            Some(sentence) => {
                if sentence != quote {
                    trace!(document = %outcome.document_id, %quote, %sentence, "document_read/window: a quote widened to its sentence");
                }
                sentence
            }
            None if sentence_of(&quoted[k], &quote).is_some() => {
                carried += 1;
                refuse(
                    outcome,
                    format!(
                        "its quote is in lines this document quotes or embeds from another, not its own: {quote:?}"
                    ),
                );
                continue;
            }
            // A quote that begins word for word and then drifts (speech tidied,
            // a clause dropped) names the sentence it began in: its longest
            // opening run of at least PREFIX_WORDS words found in this
            // document, widened to that sentence. The evidence is then the
            // source's own sentence, never the drifted words. Replayed over 59
            // court-graph-all windows, 122 of 1,471 quotes began verbatim and
            // drifted; validation refused every one (2026-11-10).
            None => {
                let words: Vec<&str> = quote.split_whitespace().collect();
                let began = (PREFIX_WORDS..words.len())
                    .rev()
                    .find_map(|n| sentence_of(&owns[k], &words[..n].join(" ")));
                // Experimental, off unless set: a document short enough to be
                // one turn of speech is its own evidence when the quote cannot
                // be placed in it. The claim then carries the speaker's words
                // as transcribed, never the reader's tidied ones.
                let whole = std::env::var("SOVEREIGN_WINDOW_WHOLE_TURN")
                    .ok()
                    .and_then(|v| v.parse::<usize>().ok())
                    .filter(|max| {
                        owns[k].trim().chars().count() <= *max && !owns[k].trim().is_empty()
                    })
                    // ...and only when the turn holds most of the quote's own
                    // words: a quote set under the wrong turn names none of it.
                    .filter(|_| {
                        let words = |s: &str| -> Vec<String> {
                            s.split(|c: char| !c.is_alphanumeric())
                                .filter(|w| w.chars().count() >= 4)
                                .map(str::to_lowercase)
                                .collect()
                        };
                        let turn: BTreeSet<String> = words(&owns[k]).into_iter().collect();
                        let said = words(&quote);
                        !said.is_empty()
                            && said.iter().filter(|w| turn.contains(*w)).count() * 2 >= said.len()
                    });
                match (began, whole) {
                    (Some(sentence), _) => {
                        debug!(document = %outcome.document_id, %quote, %sentence, "document_read/window: a drifting quote anchored at the sentence it began in");
                        sentence
                    }
                    (None, Some(_)) => {
                        debug!(document = %outcome.document_id, %quote, "document_read/window: a short turn is its own evidence");
                        owns[k].trim().to_string()
                    }
                    (None, None) => quote,
                }
            }
        };
        let (speaker, voiced) = voice::said_by(
            &claim["said_by"],
            document,
            particulars,
            &policies.assertion.voices.not_entities,
        );
        *voices.entry(voiced).or_default() += 1;
        let mut fields: std::collections::BTreeMap<String, DocumentReadField> =
            read_attrs(index, decl)
                .iter()
                .map(|a| {
                    let r = reading(
                        a,
                        claim["fields"].get(&a.name),
                        Some(&quote),
                        document,
                        named,
                        particulars,
                        index,
                    );
                    (a.name.clone(), r)
                })
                .collect();
        for a in read_attrs(index, decl).iter() {
            let AttrFamily::Ref { of } = &a.family else {
                continue;
            };
            let label = claim["fields"].get(&a.name).map(text).unwrap_or_default();
            let rests_on: Vec<&str> = a.rests_on_fields().collect();
            if let Some(reason) = ungrounded_reference(
                &fields,
                &a.name,
                of,
                &label,
                &quote,
                particulars,
                index,
                &rests_on,
                document.metadata(),
                &document.raw_body(),
            ) {
                warn!(document = %outcome.document_id, kind = %kind, field = %a.name, %reason, "document_read/window: a reference its quote does not name is refused");
                fields.insert(a.name.clone(), DocumentReadField::Unknown { reason });
            }
        }
        // A statement read without a field its kind requires is not one of
        // that kind (`required`): "I can confirm it" read as a fix statement
        // with no change (the llama.cpp slice, 2026-11-19).
        if let Some(missing) = decl.required.iter().find(|r| {
            !matches!(
                fields.get(r.as_str()),
                Some(DocumentReadField::Supported { .. })
            )
        }) {
            let why = match fields.get(missing.as_str()) {
                Some(DocumentReadField::Unknown { reason }) => format!(" ({reason})"),
                _ => String::new(),
            };
            refuse(
                outcome,
                format!(
                    "its required field `{missing}` is not read{why}: a {kind} without it is not one"
                ),
            );
            continue;
        }
        let subject_fields = particulars::particular_fields(
            policies,
            index,
            subject,
            particular,
            document,
            named,
            particulars,
        );
        let name = Some(text(&particular["name"]))
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| about.clone());
        let mut things = vec![(name.clone(), subject.name.clone())];
        things.extend(particulars::ref_values(
            read_attrs(index, decl).iter().map(|a| &**a),
            &fields,
        ));
        things.extend(particulars::ref_values(
            subject_attrs(policies, index, &subject.name),
            &subject_fields,
        ));
        let other_names = particulars::other_names_for(
            particulars,
            index,
            things.iter().map(|(n, t)| (n.as_str(), t.as_str())),
        );
        if !other_names.is_empty() {
            trace!(document = %outcome.document_id, names = other_names.len(), "document_read/window: a statement carries the other names of what it names");
        }
        let kept = DocumentReadClaim {
            kind: kind.clone(),
            content: quote.clone(),
            subject_type: subject.name.clone(),
            subject_local_ref: format!("{}/{about}", chapter.chapter_id),
            subject_name: name,
            speaker,
            grade: voice::grade(claim, decl),
            evidence: quote,
            fields,
            subject_fields,
            other_names,
        };
        // A statement the answer writes again is the one statement: a
        // looping answer's copies were each kept as a claim (court-graph-bench
        // sec_00012, 2026-11-12: 43 kept, 13 different), and a reading of one
        // statement 20 times must not outweigh a second reading of 12.
        match outcome.claims.iter().position(|c| *c == kept) {
            Some(at) => {
                copies += 1;
                times[k][at] += 1;
            }
            None => {
                outcome.claims.push(kept);
                times[k].push(1);
            }
        }
    }
    particulars::unstated(
        chapter,
        policies,
        index,
        contract,
        particulars,
        claims,
        owns,
        &mut outcomes,
    );
    let read: usize = outcomes.iter().map(|(o, _)| o.claims.len()).sum();
    let refused: usize = outcomes.iter().map(|(o, _)| o.refused.len()).sum();
    info!(chapter = %chapter.chapter_id, documents = outcomes.len(), particulars = particulars.len(), claims = claims.len(), read, refused, copies, placed, carried, lost, ?voices, "document_read/window: chapter read");
    let written = times.iter().flatten().copied().max().unwrap_or(0);
    let outcomes = outcomes
        .into_iter()
        .map(|(mut o, _)| {
            if o.claims.is_empty() && o.particulars.is_empty() {
                // Statements the answer wrote that name no document of the
                // window, or did not parse, may be this document's: nothing
                // applicable would claim to know that none were. Failing
                // input, named: court-graph-bench (2026-11-11), an answer that
                // wrote `source` for `document` on all 67 of its statements,
                // and every one of the window's 30 documents was reported as
                // stating nothing (court-graph FINDINGS §28).
                (o.status, o.reason) = if o.refused.is_empty() && lost > 0 {
                    (
                        DocumentReadStatus::CouldNotJudge,
                        Some(format!(
                            "{lost} statement(s) of the window's answer named no document of \
                             the window or did not parse, so what this document states is \
                             not known"
                        )),
                    )
                } else if o.refused.is_empty() {
                    (
                        DocumentReadStatus::NothingApplicable,
                        Some(
                            "the window read states no declared statement in this document".into(),
                        ),
                    )
                } else {
                    (
                        DocumentReadStatus::CouldNotJudge,
                        Some(format!(
                            "every statement the window read here ({}) was refused",
                            o.refused.len()
                        )),
                    )
                };
            }
            o
        })
        .collect();
    (outcomes, written)
}

#[cfg(test)]
#[path = "window_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "window_widen_tests.rs"]
mod widen_tests;

#[cfg(test)]
#[path = "window_names_tests.rs"]
mod names_tests;

#[cfg(test)]
#[path = "window_lifecycle_tests.rs"]
mod lifecycle_tests;

#[cfg(test)]
#[path = "window_grade_tests.rs"]
mod grade_tests;

#[cfg(test)]
#[path = "window_ref_targets_tests.rs"]
mod ref_targets_tests;

#[cfg(test)]
#[path = "window_required_tests.rs"]
mod required_tests;

#[cfg(test)]
#[path = "window_again_tests.rs"]
mod again_tests;

#[cfg(test)]
#[path = "window_cut_tests.rs"]
mod cut_tests;

#[path = "window_particulars.rs"]
mod particulars;

#[path = "window_text.rs"]
mod shown;

#[path = "window_verdicts.rs"]
mod verdicts;

#[path = "window_alone.rs"]
mod alone;

#[path = "window_answer.rs"]
mod answer;

#[path = "window_refs.rs"]
mod refs;

#[path = "window_voice.rs"]
mod voice;

#[cfg(test)]
#[path = "window_read_by_tests.rs"]
mod read_by_tests;

#[cfg(test)]
#[path = "window_split_tests.rs"]
mod split_tests;
