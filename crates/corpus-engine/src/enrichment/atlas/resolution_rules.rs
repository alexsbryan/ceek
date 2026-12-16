// SPDX-License-Identifier: AGPL-3.0-or-later
//! Claims read by rule: the fixed forms a recipe declares on a claim kind
//! (`rules = [{ id, pattern, fields, each, documents, content }]`,
//! [`RuleDecl`]), read from each document's text with no model call.
//!
//! A rule's claim is a document-read claim like any other: it is built as the
//! window reader's outcome is ([`DocumentReadClaim`]) and projected by the
//! same code (`document_read::sketches_of`), so it passes the same field
//! validation and reaches RESOLVE's subject binding, reference resolution,
//! voices and attestation unchanged. It differs in three ways, each kept on
//! the claim: its evidence is the matched text, verbatim by construction; its
//! fields cite the rule (`by = rule:<id>`); and it is about the one record of
//! its kind's `subject` type that its document's fields name
//! ([`Participants`]), whose identity values are its subject fields. A
//! document that names none or several gets no claim from the rule, counted.
//!
//! A rule's claim is said in its document's own voice, and that voice is the
//! document's declared author (`document = { author = "<field>" }`), when it
//! declares one and the document has a value: the claim's `said_by` is that
//! value as the document's fields give it, so the voice pass
//! (`resolution_voices`) attributes it to the one record that document names
//! by those words, as it does a reader's `said_by`. A document with no author
//! value (a court's report, a novel) leaves the claim unvoiced, as the reader's
//! "the document" does. Failing input, named: llama-cpp-graph (2026-11-11),
//! all 209 rule-read `fix_statement` claims without a voice, among them
//! prusnak's in #313 and slaren's in #519, each comment's `author` declared.
//!
//! Failing input, named: court-graph-all (2026-11-11). Of SCDB's 268 seats the
//! model read a vote for 84 and none for 184, though every paper naming those
//! cases was read; the papers state most of them in one syllabus line ("Kennedy,
//! J., delivered the opinion of the Court, in which Rehnquist, C. J., and
//! Brennan, White, ... joined"), which a script read by rule outside the graph
//! (`votes_rules.py`, 89 seats).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use regex::Regex;
use serde_json::Value;
use tracing::{debug, info};

use super::atoms::Entity;
use super::precision::{Precision, SourcePrecision};
use super::resolution_documents::SectionDocuments;
use super::resolution_sources::{key_name, Participants};
use crate::enrichment::ontology::{
    AttrFamily, OntologyPolicies, OntologyTypeDecl, RuleDecl, TypeIndex,
};
use crate::enrichment::pipeline::atlas::{ClaimSketch, EnrichmentDepth, SectionExtraction};
use crate::enrichment::pipeline::document_read::{
    sketches_of, statement_attributes, DocumentRead, DocumentReadClaim, DocumentReadField,
    DocumentReadOutcome, DocumentReadStatus, SubjectScope,
};

/// The rule a claim was read by, on every claim a rule read.
pub const RULE_ATTRIBUTE: &str = "__read_by_rule";

/// The source a rule's claim was read from, recorded when it is read
/// (option (A), 2026-11-22; demo/findings.sh). It holds the evidence document
/// (`document`, its key), the canonical text it was read in (`text_sha256`,
/// the text's name in the documents and revisions layers), the stored
/// record's digest (`record_sha256`, [`corpus_index::index::history`]), the
/// record's `revision` when it has one, and the quote's range (`start`,
/// `end`) in code points of the canonical text, when the quote stands there
/// exactly once. Otherwise `range` says why there is none. A claim from a
/// document whose store gave no canonical text has no pin: whether it is
/// current cannot be judged, and nothing guesses it.
pub const PIN_ATTRIBUTE: &str = "__document_read_pin";

/// A derived claim's pin (a bench's side, spec/ONTOLOGY.md 4.3): no document
/// states it, so its pin holds no span of its own and no `range` reason, but
/// `receipts`, the ids of the claims it rests on. It counts as pinned only when
/// every receipt is a claim whose own span reopens to its quote (ledger row 50
/// (2a), promise 1); `ceek-enrich verify` reopens each in its place, and a
/// missing or unpinned receipt is a fault, never a pass.
pub const RECEIPTS_PIN_KEY: &str = "receipts";

/// The pin of a claim quoting `quote` from `doc`, or `None` with no canonical
/// text. One function for both readers: a rule's claim is pinned at RESOLVE to
/// the text the rule read, and a window reader's claim when its response is
/// validated against the documents its prompt held (`document_read`
/// validation), never later against whatever text the key names then.
pub fn source_pin(doc: &super::resolution_documents::SourceDocument, quote: &str) -> Option<Value> {
    let text = doc.stored_text()?;
    let record_sha256 = match doc.stored_record() {
        Some(record) => corpus_index::index::history::record_sha256_of(record),
        None => corpus_index::index::history::record_sha256(None),
    };
    let mut pin = serde_json::Map::new();
    // The source's own id, never the window's key for one of its documents;
    // the ordinal names which of a source's several documents it is.
    let source = doc.source_doc_id().unwrap_or(doc.key());
    pin.insert("document".into(), Value::String(source.to_string()));
    if let Some(ordinal) = doc.ordinal() {
        pin.insert("ordinal".into(), Value::from(ordinal));
    }
    pin.insert(
        "text_sha256".into(),
        Value::String(kernel_types::Sha256Hash::of_str(text).to_hex()),
    );
    pin.insert("record_sha256".into(), Value::String(record_sha256));
    // The record's revision, as its source names it: `revision`, or `revision_id`
    // (MediaWiki's, a number), written as text either way. A record with neither
    // leaves the pin without one; the text name and the record digest still bind it.
    if let Some(revision) = doc.stored_record().and_then(|r| {
        ["revision", "revision_id"]
            .iter()
            .find_map(|k| match r.get(*k) {
                Some(Value::String(s)) if !s.is_empty() => Some(s.clone()),
                Some(Value::Number(n)) => Some(n.to_string()),
                _ => None,
            })
    }) {
        pin.insert("revision".into(), Value::String(revision));
    }
    match quote_range(text, quote) {
        Ok(range) => {
            pin.insert("start".into(), Value::from(range.start));
            pin.insert("end".into(), Value::from(range.end));
            pin.insert("matching".into(), Value::String(range.matching.into()));
            if range.occurrences > 1 {
                pin.insert("occurrences".into(), Value::from(range.occurrences));
            }
            if range.matching != "verbatim" {
                pin.insert("source_excerpt".into(), Value::String(range.excerpt));
            }
        }
        Err(why) => {
            pin.insert("range".into(), Value::String(why));
        }
    }
    Some(Value::Object(pin))
}

/// Where a quote stands in a canonical text: `start` and `end` in code points of
/// the text (OICP's offsets), the original `excerpt` there, and how it was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuoteRange {
    pub start: usize,
    pub end: usize,
    /// `verbatim`, or `whitespace` when only whitespace differs.
    pub matching: &'static str,
    /// The text's own bytes over the range, never the quote's folded form.
    pub excerpt: String,
    /// How many places hold these same characters: more than one when the
    /// text repeats the quoted words exactly, the range then the first.
    pub occurrences: usize,
}

/// Place `quote` in `text`. It is matched verbatim first. If that fails, only
/// whitespace is loosened: each run of whitespace in the quote matches a run of
/// one or more whitespace characters in the text. A reader quotes multi-line
/// code with its newlines and indentation folded to single spaces, and that
/// folding is all this inverts. Exactly one place gives the range. None, or
/// several whose characters differ (every match is counted, under either
/// matching), gives the reason instead: an ambiguous quote is not placed by
/// guessing. Several places holding the very same characters (a page printing
/// one line twice) are one text, not an ambiguity: the range is the first and
/// `occurrences` counts them, so the span reopens to the words quoted wherever
/// it is read. Refused before (the SEC development reads, 2026-11-29: six
/// claims on a line a filing prints under basic and under diluted shares).
pub fn quote_range(text: &str, quote: &str) -> Result<QuoteRange, String> {
    let quote = quote.trim();
    if quote.is_empty() {
        return Err("not established: the quote is empty".into());
    }
    let to_range = |b: usize, e: usize, matching: &'static str, occurrences: usize| {
        let start = text[..b].chars().count();
        QuoteRange {
            start,
            end: start + text[b..e].chars().count(),
            matching,
            excerpt: text[b..e].to_string(),
            occurrences,
        }
    };
    let exact: Vec<usize> = text.match_indices(quote).map(|(b, _)| b).collect();
    match exact.as_slice() {
        [] => {}
        // A verbatim match is the quote's own characters each time: one text.
        [b, ..] => return Ok(to_range(*b, *b + quote.len(), "verbatim", exact.len())),
    }
    let pattern = quote
        .split_whitespace()
        .map(regex::escape)
        .collect::<Vec<_>>()
        .join(r"\s+");
    let folded = Regex::new(&pattern)
        .map_err(|e| format!("not established: the quote cannot be matched ({e})"))?;
    let found: Vec<(usize, usize)> = folded
        .find_iter(text)
        .map(|m| (m.start(), m.end()))
        .collect();
    match found.as_slice() {
        [(b, e)] => Ok(to_range(*b, *e, "whitespace", 1)),
        [] => Err(
            "not established: the quote does not stand in the canonical text, verbatim or with \
             only its whitespace folded"
                .into(),
        ),
        [(b, e), rest @ ..] if rest.iter().all(|(b2, e2)| text[*b2..*e2] == text[*b..*e]) => {
            Ok(to_range(*b, *e, "whitespace", found.len()))
        }
        many => Err(format!(
            "not established: with its whitespace folded, the quote stands at {} places in the \
             canonical text, not all the same characters",
            many.len()
        )),
    }
}

/// The separator between a list's items when a rule names none.
const DEFAULT_SPLIT: &str = r"\s*(?:,\s*(?:and\s+)?|\s+and\s+)\s*";

/// What one rule read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RuleReport {
    pub id: String,
    pub kind: String,
    /// Documents the rule read (its `documents` filter passed).
    pub documents: usize,
    pub matches: usize,
    pub claims: usize,
    /// Documents with a match that name no one record of the subject type.
    pub no_subject: usize,
    /// List items `each.item` does not match: no claim.
    pub items_skipped: usize,
    /// Matches inside a longer match of another rule of the same kind in the
    /// same document: a fragment of that rule's sentence, not read.
    pub contained: usize,
    /// Claims the shared field validation refused, with the first reason.
    pub refused: usize,
    pub first_refusal: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RulesReport {
    pub rules: Vec<RuleReport>,
}

impl RulesReport {
    pub fn summary_lines(&self) -> Vec<String> {
        self.rules
            .iter()
            .map(|r| {
                format!(
                    "rule {}.{}: {} document(s) read, {} match(es), {} claim(s); {} match(es) \
                     inside another rule's longer match, {} document(s) \
                     with a match name no one subject, {} list item(s) skipped, {} claim(s) \
                     refused{}",
                    r.kind,
                    r.id,
                    r.documents,
                    r.matches,
                    r.claims,
                    r.contained,
                    r.no_subject,
                    r.items_skipped,
                    r.refused,
                    r.first_refusal
                        .as_deref()
                        .map(|w| format!(" (first: {w})"))
                        .unwrap_or_default()
                )
            })
            .collect()
    }
}

/// Whether another rule of `c`'s kind that reads this document matches a
/// longer span holding `[start, end)`. Two forms of one kind can overlap: the
/// llama.cpp recipe's `fixed-in-sha` (asserted) matched inside "should be
/// fixed in <sha>", which `should-be-fixed` (proposed) reads whole, and the one
/// sentence became two claims of opposite certainty (llama-cpp-graph FINDINGS
/// section 7, issue 519). The longer match is the sentence's reading; the
/// inner one is a fragment of it. Equal spans are left to both rules.
fn inside_another(
    rules: &[Compiled<'_>],
    c: &Compiled<'_>,
    metadata: &serde_json::Map<String, Value>,
    text: &str,
    start: usize,
    end: usize,
) -> bool {
    rules
        .iter()
        .filter(|o| {
            o.decl.name == c.decl.name
                && o.rule.id != c.rule.id
                && o.rule.documents.admits(metadata)
        })
        .any(|o| {
            o.pattern
                .find_iter(text)
                .any(|w| w.start() <= start && end <= w.end() && w.len() > end - start)
        })
}

/// The number a group's text spells, for a quantity field: `-1`, `0.80`,
/// `1e-5`, as JSON reads a number, an integer kept whole. Text that spells no
/// number (`0.80f`, `true`) gives `None`, and the claim keeps the text, which
/// the shared validation refuses and counts: a rule does not guess a number.
///
/// Failing input, named: llama-cpp-findings miniature (2026-11-28). A rule
/// reading `Default: `1.1`` into a quantity attribute gave the string "1.1",
/// and every such claim was refused as "an unsupported value", so no rule
/// could state a quantity at all.
fn quantity_value(text: &str) -> Option<Value> {
    if let Ok(i) = text.parse::<i64>() {
        return Some(Value::from(i));
    }
    text.parse::<f64>()
        .ok()
        .filter(|f| f.is_finite())
        .and_then(serde_json::Number::from_f64)
        .map(Value::Number)
}

/// A rule compiled and checked against its kind.
struct Compiled<'p> {
    decl: &'p OntologyTypeDecl,
    rule: &'p RuleDecl,
    pattern: Regex,
    split: Option<Regex>,
    item: Option<Regex>,
    subject: String,
    keys: Vec<String>,
    /// The kind's non-derived fields, each of which a claim must give: one
    /// the rule does not read is given as unknown, naming the rule.
    fields: Vec<String>,
    /// The kind's quantity fields: a group filling one gives the number it
    /// spells ([`quantity_value`]).
    quantities: BTreeSet<String>,
}

/// Compile every declared rule, refusing one that cannot read: a pattern or
/// split that does not compile, a group or constant naming no field of its
/// kind, a kind with no subject, a subject type with no identity.
fn compile(policies: &OntologyPolicies) -> Result<Vec<Compiled<'_>>, String> {
    let index = TypeIndex::from_policies(policies);
    let mut out = Vec::new();
    for decl in policies.shape.types.iter().filter(|t| !t.rules.is_empty()) {
        let at = |id: &str| format!("claim type `{}` rule `{id}`", decl.name);
        let attrs = statement_attributes(&index, decl);
        let fields: BTreeSet<String> = attrs.iter().map(|a| a.name.clone()).collect();
        let allowed: HashMap<&str, &Vec<String>> = attrs
            .iter()
            .filter_map(|a| match &a.family {
                AttrFamily::Text { values } if !values.is_empty() => {
                    Some((a.name.as_str(), values))
                }
                _ => None,
            })
            .collect();
        let subject = decl
            .read_subject()
            .ok_or_else(|| format!("claim type `{}` has rules but no `subject`", decl.name))?
            .to_string();
        let keys = index.effective_identity(&subject).to_vec();
        if keys.is_empty() {
            return Err(format!(
                "claim type `{}` has rules, and its subject `{subject}` declares no identity \
                 for a document's fields to name",
                decl.name
            ));
        }
        for rule in &decl.rules {
            let pattern = Regex::new(&rule.pattern)
                .map_err(|e| format!("{}: pattern does not compile: {e}", at(&rule.id)))?;
            let each_group = rule.each.as_ref().map(|e| e.group.as_str());
            for g in pattern.capture_names().flatten() {
                if Some(g) != each_group && !fields.contains(g) {
                    return Err(format!(
                        "{}: group `{g}` names no field of `{}` ({fields:?})",
                        at(&rule.id),
                        decl.name
                    ));
                }
            }
            for f in rule
                .fields
                .keys()
                .chain(rule.each.as_ref().map(|e| &e.field))
            {
                if !fields.contains(f) {
                    return Err(format!(
                        "{}: `{f}` is no field of `{}` ({fields:?})",
                        at(&rule.id),
                        decl.name
                    ));
                }
            }
            // A value the rule fixes is checked once, here; a value read from
            // the text is checked per claim by the shared validation.
            for (f, v) in &rule.fields {
                if let Some(values) = allowed.get(f.as_str()).filter(|vs| !vs.contains(v)) {
                    return Err(format!(
                        "{}: `{f}` = {v:?} is not one of the values `{}` declares ({values:?})",
                        at(&rule.id),
                        decl.name
                    ));
                }
            }
            let split = match &rule.each {
                None => None,
                Some(e) => {
                    if !pattern.capture_names().flatten().any(|g| g == e.group) {
                        return Err(format!(
                            "{}: `each` names group `{}`, which the pattern does not have",
                            at(&rule.id),
                            e.group
                        ));
                    }
                    Some(
                        Regex::new(e.split.as_deref().unwrap_or(DEFAULT_SPLIT)).map_err(|err| {
                            format!("{}: split does not compile: {err}", at(&rule.id))
                        })?,
                    )
                }
            };
            let item = match rule.each.as_ref().and_then(|e| e.item.as_deref()) {
                None => None,
                Some(i) => Some(
                    Regex::new(&format!("^(?:{i})$"))
                        .map_err(|err| format!("{}: item does not compile: {err}", at(&rule.id)))?,
                ),
            };
            out.push(Compiled {
                decl,
                rule,
                pattern,
                split,
                item,
                subject: subject.clone(),
                keys: keys.clone(),
                fields: attrs
                    .iter()
                    .filter(|a| a.derived.is_none())
                    .map(|a| a.name.clone())
                    .collect(),
                quantities: attrs
                    .iter()
                    .filter(|a| matches!(a.family, AttrFamily::Quantity { .. }))
                    .map(|a| a.name.clone())
                    .collect(),
            });
        }
    }
    Ok(out)
}

/// Every declared rule read over every document, as claim sketches by the
/// section that holds the document (a document cut across sections is read
/// in each part, and a match read twice in an overlap counts once).
pub fn rule_sketches(
    policies: &OntologyPolicies,
    documents: Option<&SectionDocuments>,
    participants: &Participants,
    projected: &[Entity],
) -> Result<(BTreeMap<String, Vec<ClaimSketch>>, RulesReport), String> {
    let rules = compile(policies)?;
    let mut out: BTreeMap<String, Vec<ClaimSketch>> = BTreeMap::new();
    let mut report = RulesReport::default();
    let Some(documents) = documents.filter(|_| !rules.is_empty()) else {
        report.rules = rules
            .iter()
            .map(|c| RuleReport {
                id: c.rule.id.clone(),
                kind: c.decl.name.clone(),
                ..Default::default()
            })
            .collect();
        return Ok((out, report));
    };
    let entity: HashMap<&str, &Entity> = projected.iter().map(|e| (e.id.as_str(), e)).collect();
    let index = TypeIndex::from_policies(policies);
    for c in &rules {
        let mut r = RuleReport {
            id: c.rule.id.clone(),
            kind: c.decl.name.clone(),
            ..Default::default()
        };
        let by = SourcePrecision::new(format!("rule:{}", c.rule.id), Precision::Unmeasured);
        let author_field = policies
            .change
            .document
            .as_ref()
            .and_then(|d| d.author.as_deref());
        let mut seen: BTreeSet<(String, String, String)> = BTreeSet::new();
        let mut counted: BTreeSet<&str> = BTreeSet::new();
        let mut no_subject: BTreeSet<&str> = BTreeSet::new();
        for section in documents.sections() {
            for doc in documents.documents_for_section(section) {
                if !c.rule.documents.admits(doc.metadata()) {
                    continue;
                }
                if counted.insert(doc.key()) {
                    r.documents += 1;
                }
                let text = doc.raw_body();
                let all = c.pattern.captures_iter(&text).count();
                let matches: Vec<regex::Captures<'_>> = c
                    .pattern
                    .captures_iter(&text)
                    .filter(|m| {
                        let w = m.get(0).expect("group 0 is the whole match");
                        !inside_another(&rules, c, doc.metadata(), &text, w.start(), w.end())
                    })
                    .collect();
                r.matches += all;
                r.contained += all - matches.len();
                let author: Option<String> = author_field
                    .and_then(|f| doc.metadata().get(f))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|a| !a.is_empty())
                    .map(String::from);
                if matches.is_empty() {
                    continue;
                }
                // The one record of the subject type the document's fields name.
                let subjects: BTreeSet<&str> = participants
                    .get(doc.key())
                    .into_iter()
                    .flatten()
                    .filter_map(|p| entity.get(p.id.as_str()))
                    .filter(|e| {
                        let t = e.entity_type.as_str_repr();
                        t == c.subject || index.is_a(t, &c.subject)
                    })
                    .map(|e| e.id.as_str())
                    .collect();
                let [subject] = subjects.into_iter().collect::<Vec<_>>()[..] else {
                    if no_subject.insert(doc.key()) {
                        r.no_subject += 1;
                    }
                    continue;
                };
                let subject = entity[subject];
                let subject_fields: BTreeMap<String, DocumentReadField> = c
                    .keys
                    .iter()
                    .filter_map(|k| {
                        let v = key_name(&subject.attributes, [k.as_str()]);
                        (!v.is_empty()).then(|| {
                            (
                                k.clone(),
                                DocumentReadField::Supported {
                                    value: Value::String(v.clone()),
                                    evidence: v,
                                    by: Some(SourcePrecision::new(
                                        "document_fields",
                                        Precision::Unmeasured,
                                    )),
                                },
                            )
                        })
                    })
                    .collect();
                for m in matches {
                    let quote = m.get(0).map(|x| x.as_str()).unwrap_or_default();
                    let items: Vec<Option<String>> = match (&c.rule.each, &c.split) {
                        (Some(e), Some(split)) => m
                            .name(&e.group)
                            .map(|g| {
                                split
                                    .split(g.as_str())
                                    .map(str::trim)
                                    .filter(|s| !s.is_empty())
                                    .filter_map(|s| match &c.item {
                                        None => Some(Some(s.to_string())),
                                        Some(re) => match re.captures(s) {
                                            Some(cap) => Some(Some(
                                                cap.name("value")
                                                    .unwrap_or_else(|| cap.get(0).unwrap())
                                                    .as_str()
                                                    .trim()
                                                    .to_string(),
                                            )),
                                            None => {
                                                r.items_skipped += 1;
                                                None
                                            }
                                        },
                                    })
                                    .collect()
                            })
                            .unwrap_or_default(),
                        _ => vec![None],
                    };
                    for item in items {
                        let key = (
                            doc.key().to_string(),
                            quote.to_string(),
                            item.clone().unwrap_or_default(),
                        );
                        if !seen.insert(key) {
                            continue;
                        }
                        let supported = |v: &str| DocumentReadField::Supported {
                            value: Value::String(v.to_string()),
                            evidence: quote.to_string(),
                            by: Some(by.clone()),
                        };
                        let mut fields: BTreeMap<String, DocumentReadField> = BTreeMap::new();
                        for g in c.pattern.capture_names().flatten() {
                            if c.rule.each.as_ref().is_some_and(|e| e.group == g) {
                                continue;
                            }
                            if let Some(v) = m
                                .name(g)
                                .map(|x| x.as_str().trim())
                                .filter(|v| !v.is_empty())
                            {
                                let mut field = supported(v);
                                if c.quantities.contains(g) {
                                    if let (DocumentReadField::Supported { value, .. }, Some(n)) =
                                        (&mut field, quantity_value(v))
                                    {
                                        *value = n;
                                    }
                                }
                                fields.insert(g.to_string(), field);
                            }
                        }
                        for (f, v) in &c.rule.fields {
                            fields.insert(f.clone(), supported(v));
                        }
                        if let (Some(e), Some(v)) = (&c.rule.each, &item) {
                            fields.insert(e.field.clone(), supported(v));
                        }
                        // A field the form does not state is unknown, named,
                        // never defaulted, and the claim the form does state
                        // stands (rule 8).
                        for f in &c.fields {
                            fields
                                .entry(f.clone())
                                .or_insert_with(|| DocumentReadField::Unknown {
                                    reason: format!("rule `{}` does not read `{f}`", c.rule.id),
                                });
                        }
                        let content = match &c.rule.content {
                            Some(t) => fields.iter().fold(t.clone(), |s, (f, v)| match v {
                                DocumentReadField::Supported { value, .. } => s.replace(
                                    &format!("{{{f}}}"),
                                    value.as_str().unwrap_or_default(),
                                ),
                                DocumentReadField::Unknown { .. } => s,
                            }),
                            None => quote.to_string(),
                        };
                        let outcome = DocumentReadOutcome {
                            document_id: doc.key().to_string(),
                            status: DocumentReadStatus::Read,
                            reason: None,
                            claims: vec![DocumentReadClaim {
                                kind: c.decl.name.clone(),
                                content,
                                subject_type: c.subject.clone(),
                                subject_local_ref: format!("rule:{}", subject.id.as_str()),
                                subject_name: subject.canonical_name.clone(),
                                speaker: author.clone(),
                                grade: None,
                                evidence: quote.to_string(),
                                fields,
                                subject_fields: subject_fields.clone(),
                                other_names: BTreeMap::new(),
                            }],
                            refused: Vec::new(),
                            particulars: Vec::new(),
                        };
                        match sketches_of(&[outcome], SubjectScope::Document, policies) {
                            Ok(mut sketches) => {
                                let pinned = source_pin(doc, quote);
                                for s in &mut sketches {
                                    s.attributes.insert(
                                        RULE_ATTRIBUTE.into(),
                                        Value::String(c.rule.id.clone()),
                                    );
                                    if let Some(p) = &pinned {
                                        s.attributes.insert(PIN_ATTRIBUTE.into(), p.clone());
                                    }
                                }
                                r.claims += sketches.len();
                                out.entry(section.clone()).or_default().extend(sketches);
                            }
                            Err(e) => {
                                debug!(rule = %c.rule.id, document = doc.key(), error = %e, "atlas/rules: a claim the rule read was refused");
                                r.refused += 1;
                                r.first_refusal.get_or_insert_with(|| e.to_string());
                            }
                        }
                    }
                }
            }
        }
        info!(rule = %r.id, kind = %r.kind, documents = r.documents, matches = r.matches,
            claims = r.claims, no_subject = r.no_subject, refused = r.refused, "atlas/rules: read");
        report.rules.push(r);
    }
    Ok((out, report))
}

/// The sections RESOLVE reads, with each rule's claims added to the section
/// that holds its document ([`rule_sketches`]'s `ruled`). A section the build
/// holds no extraction for (its window read failed, or was never read) still
/// gets its rule claims: a rule reads the text with no model, so a reader's
/// failure takes none of its statements away. Such a section is placed in
/// the documents' section order (`order`) and holds a reader's read of no
/// document (`document_read` with no verdict), so the reader's coverage
/// counts none of its documents as judged: only the rules read them.
///
/// Failing input, named: court/p5-chain (2026-11-26). The base's window
/// sec_00151 failed twice (HTTP 500); its four rule-read votes ("Mr. Justice
/// Marshall, with whom Mr. Justice Stewart, Mr. Justice Rehnquist, and Mr.
/// Justice Stevens join, dissenting") were dropped with a warning, while the
/// bench counted the paper as read by its rules (spec/ONTOLOGY.md 4.3 T3) and
/// derived all four into the majority of Territory of Guam v. Olsen.
pub fn place_rule_claims(
    sections: &[SectionExtraction],
    mut ruled: BTreeMap<String, Vec<ClaimSketch>>,
    order: &[String],
) -> Vec<SectionExtraction> {
    let mut out: Vec<SectionExtraction> = sections
        .iter()
        .map(|s| {
            let mut s = s.clone();
            s.claims
                .extend(ruled.remove(&s.section_id).unwrap_or_default());
            s
        })
        .collect();
    if ruled.is_empty() {
        return out;
    }
    let rank: HashMap<&str, usize> = order
        .iter()
        .enumerate()
        .map(|(i, s)| (s.as_str(), i))
        .collect();
    for (section, claims) in ruled {
        info!(section = %section, claims = claims.len(),
            "atlas/rules: rule claims for a section no reader read; added in a section of their own");
        let at = rank.get(section.as_str()).copied();
        // Before the first held section that comes after it in the documents'
        // order; at the end when none does (or its place is unknown).
        let pos = at
            .and_then(|at| {
                out.iter()
                    .position(|s| rank.get(s.section_id.as_str()).is_some_and(|r| *r > at))
            })
            .unwrap_or(out.len());
        out.insert(
            pos,
            SectionExtraction {
                section_id: section,
                enrichment_depth: EnrichmentDepth::Extracted,
                claims,
                document_read: Some(DocumentRead {
                    contract_fingerprint: String::new(),
                    context_fingerprint: String::new(),
                    documents: Vec::new(),
                    subjects: SubjectScope::Document,
                }),
                ..Default::default()
            },
        );
    }
    out
}

#[cfg(test)]
#[path = "resolution_rules_tests.rs"]
mod tests;
