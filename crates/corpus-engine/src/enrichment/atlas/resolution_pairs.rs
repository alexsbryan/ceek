// SPDX-License-Identifier: AGPL-3.0-or-later
//! Claims read pair by pair: the reader asked one closed question about one
//! pair of records (`pairs = { other, answer }` on a claim kind,
//! [`PairDecl`]), at RESOLVE, through the build's asked chat port.
//!
//! A candidate pair is the one record of the kind's `subject` type that a
//! document's fields name and a record of the `other` attribute's type that
//! the same document's fields name ([`Participants`]), in a document the
//! kind's `documents` admit. Its sentences are the sentences of those
//! documents that name the other record in their text, by a name the
//! document's fields give it or by its identity value, each with the sentence
//! before and after it as context. The reader is shown the kind's
//! declaration (its description and the answer field's), the two records and
//! the numbered sentences, and asked whether one numbered sentence makes a
//! statement of the kind about this pair; which of the answer field's
//! declared values it states, or none; and which sentence. A pair answered
//! with a value becomes one claim, built as a rule's claim is
//! ([`DocumentReadClaim`], projected by `document_read::sketches_of`), so it
//! reaches RESOLVE's admission, reference resolution, voices and attestation
//! unchanged. Its quote is the sentence the engine numbered, verbatim by
//! construction, pinned to its document's canonical text
//! ([`source_pin`]); its fields cite `pair_reader`; and [`PAIR_ATTRIBUTE`]
//! names the question's key in the answer store and the model that answered.
//!
//! Why a pair and not a window: asked to find the fixes in a window of an
//! issue thread, the window reader wrote fix claims for contrary, mention,
//! prerequisite, first-bad-commit and build-hash sentences (the llama.cpp CUDA
//! slice, read-v7 chunk 1, 2026-11-20: 53 new links read, 28 not fixes;
//! quality/evidence-studies/llama-cpp-graph/cost-result.md). A pair question
//! asks only the decision those sentences needed, about records the fields
//! already name, so the reader neither finds the pair nor resolves a name.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use futures::stream::{self, StreamExt};
use serde_json::{json, Value};
use tracing::{debug, info};

use super::atoms::Entity;
use super::precision::{Precision, SourcePrecision};
use super::resolution_documents::{SectionDocuments, SourceDocument};
use super::resolution_rules::{source_pin, PIN_ATTRIBUTE};
use super::resolution_sources::{key_name, Participants};
use crate::enrichment::ontology::{
    AttrFamily, OntologyPolicies, OntologyTypeDecl, PairDecl, TypeIndex,
};
use crate::enrichment::pipeline::atlas::ClaimSketch;
use crate::enrichment::pipeline::document_read::{
    sketches_of, statement_attributes, DocumentReadClaim, DocumentReadField, DocumentReadOutcome,
    DocumentReadStatus, SubjectScope,
};
use crate::enrichment::pipeline::types::ChatPrompt;
use crate::InferenceFn;

/// On every claim the pair reader read: the question's key in the answer
/// store (`question`), the model that answered it (`reader`), the value
/// answered (`answer`) and how many sentences the question numbered.
pub const PAIR_ATTRIBUTE: &str = "__read_by_pair";

/// The phase id a pair question carries, for the answer store and a
/// per-phase model.
pub const PAIR_PHASE: &str = "pair_read";

/// The answer that states no claim.
const NONE: &str = "none";

/// The most lines a bare reference walks back over a list of them to the
/// sentence introducing the list.
const MAX_LIST_LINES: usize = 6;

/// Questions in flight at once.
const IN_FLIGHT: usize = 8;

/// A numbered sentence longer than this is cut to the stretch around the name
/// it holds (a log line, a table row), so one sentence cannot fill a question.
const MAX_SENTENCE: usize = 600;

/// Sentences shown per pair: the first in the documents' order. A pair named
/// in more is counted (`PairKindReport::sentences_cut`).
const MAX_SENTENCES: usize = 24;

const SYSTEM: &str = include_str!("resolve_pair_prompt.md");

/// What the pair reader read for one claim kind.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PairKindReport {
    pub kind: String,
    /// Documents the kind admits.
    pub documents: usize,
    /// Admitted documents whose fields name no one record of the subject type.
    pub no_subject: usize,
    /// Pairs whose other record no sentence of the naming documents names in
    /// its text (its fields name it; its text does not, by any name given).
    pub unnamed_in_text: usize,
    /// Pairs asked, and the questions they were asked in (one per document).
    pub pairs: usize,
    pub asked: usize,
    /// Pairs answered with a value: one claim each, unless refused.
    pub claims: usize,
    /// Questions answered with a value that another document's question of the
    /// same pair outranked in the declared order: no claim, traced.
    pub outranked: usize,
    /// Questions answered none.
    pub none: usize,
    /// Answers that could not be read (not JSON, a value or sentence not
    /// offered, a value with no sentence): no claim, the first one's words kept.
    pub unreadable: usize,
    pub first_unreadable: Option<String>,
    /// Claims the shared field validation refused, with the first reason.
    pub refused: usize,
    pub first_refusal: Option<String>,
    /// Pairs named in more than [`MAX_SENTENCES`] sentences (the rest not shown).
    pub sentences_cut: usize,
    /// Claims whose quote has no pinned range in its document's canonical text.
    pub unpinned: usize,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PairsReport {
    pub kinds: Vec<PairKindReport>,
    /// What the reader was shown and answered, pair by pair, and every pair
    /// its fields name that no sentence names: one JSON object each, for
    /// `pair_questions.jsonl`, so a link the graph lacks can be placed at the
    /// layer that lost it (candidate, evidence, reader, admission) from the
    /// build alone.
    pub trace: Vec<Value>,
}

impl PairsReport {
    pub fn summary_lines(&self) -> Vec<String> {
        self.kinds
            .iter()
            .map(|r| {
                format!(
                    "pairs {}: {} document(s) admitted ({} name no one subject), {} pair(s) \
                     asked in {} question(s), one a document; {} claim(s), {} answer(s) \
                     outranked by another document's, {} answered none, {} answer(s) \
                     unreadable{}, {} claim(s) refused{}; {} pair(s) named by fields only, {} \
                     question(s) with sentences cut, {} claim(s) unpinned",
                    r.kind,
                    r.documents,
                    r.no_subject,
                    r.pairs,
                    r.asked,
                    r.claims,
                    r.outranked,
                    r.none,
                    r.unreadable,
                    r.first_unreadable
                        .as_deref()
                        .map(|w| format!(" (first: {w})"))
                        .unwrap_or_default(),
                    r.refused,
                    r.first_refusal
                        .as_deref()
                        .map(|w| format!(" (first: {w})"))
                        .unwrap_or_default(),
                    r.unnamed_in_text,
                    r.sentences_cut,
                    r.unpinned,
                )
            })
            .collect()
    }
}

/// A kind read by pairs, checked against its declaration.
struct PairKind<'p> {
    decl: &'p OntologyTypeDecl,
    pairs: &'p PairDecl,
    subject: String,
    other_type: String,
    subject_keys: Vec<String>,
    other_keys: Vec<String>,
    values: Vec<String>,
    answer_description: String,
    /// The kind's non-derived fields, each of which a claim must give.
    fields: Vec<String>,
}

fn compile(policies: &OntologyPolicies) -> Result<Vec<PairKind<'_>>, String> {
    let index = TypeIndex::from_policies(policies);
    let mut out = Vec::new();
    for decl in &policies.shape.types {
        let Some(pairs) = &decl.pairs else { continue };
        let at = format!("claim type `{}` pairs", decl.name);
        let attrs = statement_attributes(&index, decl);
        let attr = |n: &str| attrs.iter().find(|a| a.name == n);
        let other_type = match attr(&pairs.other).map(|a| &a.family) {
            Some(AttrFamily::Ref { of }) => of.clone(),
            _ => return Err(format!("{at}: `{}` is no ref attribute", pairs.other)),
        };
        let (values, answer_description) = match attr(&pairs.answer) {
            Some(a) => match &a.family {
                AttrFamily::Text { values } if !values.is_empty() => {
                    (values.clone(), a.description.clone())
                }
                _ => {
                    return Err(format!(
                        "{at}: `{}` is no text attribute with values",
                        pairs.answer
                    ))
                }
            },
            None => return Err(format!("{at}: `{}` is no attribute", pairs.answer)),
        };
        if values.iter().any(|v| v == NONE) {
            return Err(format!(
                "{at}: `{}` declares the value `{NONE}`, the answer that states no claim",
                pairs.answer
            ));
        }
        let subject = decl
            .read_subject()
            .ok_or_else(|| format!("{at}: the kind has no `subject`"))?
            .to_string();
        let subject_keys = index.effective_identity(&subject).to_vec();
        let other_keys = index.effective_identity(&other_type).to_vec();
        if subject_keys.is_empty() || other_keys.is_empty() {
            return Err(format!(
                "{at}: `{subject}` and `{other_type}` must each declare an identity for a \
                 document's fields to name"
            ));
        }
        out.push(PairKind {
            decl,
            pairs,
            subject,
            other_type,
            subject_keys,
            other_keys,
            values,
            answer_description,
            fields: attrs
                .iter()
                .filter(|a| a.derived.is_none())
                .map(|a| a.name.clone())
                .collect(),
        });
    }
    Ok(out)
}

/// The sentences of `text`, as trimmed byte ranges: each line, cut after a
/// `.`, `!` or `?` that whitespace follows.
pub fn sentences(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut push = |b: usize, e: usize| {
        let s = &text[b..e];
        let lead = s.len() - s.trim_start().len();
        let trail = s.len() - s.trim_end().len();
        if b + lead < e - trail {
            out.push((b + lead, e - trail));
        }
    };
    let mut start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        let next = chars.peek().map(|&(_, n)| n);
        if c == '\n' {
            push(start, i);
            start = i + 1;
        } else if matches!(c, '.' | '!' | '?') && next.is_some_and(char::is_whitespace) {
            push(start, i + 1);
            start = i + 1;
        }
    }
    push(start, text.len());
    out
}

/// Whether `name` stands in `s` as a token: neither neighbour a letter or digit.
fn names_in(s: &str, name: &str) -> Option<usize> {
    if name.is_empty() {
        return None;
    }
    s.match_indices(name).map(|(b, _)| b).find(|&b| {
        let before = s[..b].chars().next_back();
        let after = s[b + name.len()..].chars().next();
        !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
    })
}

/// How the kind's sentences name the other record: as a token, or in one of
/// the declared `forms` (each `{name}` an escaped name). Each name's forms are
/// compiled once per kind: compiled per sentence, the whole llama.cpp record's
/// candidate walk (72,134 documents and 8,683 commits) ran over 20 minutes in
/// a debug build inside `Regex::new` and had asked no question (2026-11-30).
struct Naming {
    forms: Vec<String>,
    compiled: std::sync::Mutex<HashMap<String, std::sync::Arc<Vec<regex::Regex>>>>,
}

impl Naming {
    fn new(forms: Vec<String>) -> Self {
        Self {
            forms,
            compiled: Default::default(),
        }
    }

    /// The declared forms holding `name`, compiled once.
    fn forms_of(&self, name: &str) -> std::sync::Arc<Vec<regex::Regex>> {
        if let Some(c) = self.compiled.lock().expect("naming cache").get(name) {
            return std::sync::Arc::clone(c);
        }
        let c = std::sync::Arc::new(
            self.forms
                .iter()
                .filter_map(|f| {
                    let pattern = f.replace(
                        "{name}",
                        &format!("{}(?:[^0-9A-Za-z]|$)", regex::escape(name)),
                    );
                    regex::Regex::new(&pattern).ok()
                })
                .collect::<Vec<_>>(),
        );
        self.compiled
            .lock()
            .expect("naming cache")
            .insert(name.to_string(), std::sync::Arc::clone(&c));
        c
    }

    /// The offset of the first naming of any of `names` in `s`.
    fn find(&self, s: &str, names: &[String]) -> Option<usize> {
        if self.forms.is_empty() {
            return names.iter().find_map(|n| names_in(s, n));
        }
        names
            .iter()
            .filter(|n| !n.is_empty())
            .filter_map(|n| {
                self.forms_of(n)
                    .iter()
                    .filter_map(|re| re.find(s).map(|m| m.start()))
                    .min()
            })
            .min()
    }

    /// The first of `names` that `s` names.
    fn first<'n>(&self, s: &str, names: &'n [String]) -> Option<&'n String> {
        names
            .iter()
            .find(|n| self.find(s, std::slice::from_ref(*n)).is_some())
    }
}

/// Whether a sentence holds nothing but references: with its URLs and `#N`
/// numbers taken out, fewer than four letters are left ("https://.../pull/12",
/// "- #12", "PR: #12").
fn bare(s: &str) -> bool {
    let words = s
        .split_whitespace()
        .filter(|w| {
            !w.contains("://")
                && !w
                    .trim_start_matches(|c: char| !c.is_alphanumeric() && c != '#')
                    .starts_with('#')
        })
        .collect::<String>();
    words.chars().filter(|c| c.is_alphabetic()).count() < 4
}

/// A sentence's range, cut around `at` when it is longer than [`MAX_SENTENCE`].
fn bounded(text: &str, (b, e): (usize, usize), at: usize) -> (usize, usize) {
    if e - b <= MAX_SENTENCE {
        return (b, e);
    }
    let half = MAX_SENTENCE / 2;
    let mut lo = at.saturating_sub(half).max(b);
    let mut hi = (at + half).min(e);
    while !text.is_char_boundary(lo) {
        lo -= 1;
    }
    while !text.is_char_boundary(hi) {
        hi += 1;
    }
    let s = &text[lo..hi];
    let lead = s.len() - s.trim_start().len();
    let trail = s.len() - s.trim_end().len();
    (lo + lead, hi - trail)
}

/// One document's part in a pair's question.
struct Passage<'d> {
    section: String,
    doc: &'d SourceDocument,
    text: String,
    /// The sentences that name the other record (numbered), and their
    /// neighbours (context), as byte ranges of `text`, in order.
    shown: Vec<((usize, usize), bool)>,
    /// The name of the other record this document's fields give it, for the
    /// claim's reference field.
    other_name: String,
}

struct Pair<'d> {
    kind: usize,
    subject: String,
    other: String,
    passages: Vec<Passage<'d>>,
}

/// The numbered sentences of a pair, in order: (passage, range).
fn numbered<'a>(pair: &'a Pair<'_>) -> Vec<(usize, (usize, usize))> {
    pair.passages
        .iter()
        .enumerate()
        .flat_map(|(p, passage)| {
            passage
                .shown
                .iter()
                .filter(|(_, n)| *n)
                .map(move |(r, _)| (p, *r))
        })
        .take(MAX_SENTENCES)
        .collect()
}

fn describe(e: &Entity) -> String {
    let name = e.canonical_name.trim();
    if name.is_empty() {
        e.id.as_str().to_string()
    } else {
        name.to_string()
    }
}

fn prompt(
    k: &PairKind<'_>,
    pair: &Pair<'_>,
    entity: &HashMap<&str, &Entity>,
    author_field: Option<&str>,
    date_field: Option<&str>,
) -> (ChatPrompt, usize) {
    let subject = entity[pair.subject.as_str()];
    let other = entity[pair.other.as_str()];
    let mut names: Vec<&str> = pair
        .passages
        .iter()
        .map(|p| p.other_name.as_str())
        .collect();
    names.sort_unstable();
    names.dedup();
    let mut u = format!("Statement kind: {}\n", k.decl.name);
    if !k.decl.description.trim().is_empty() {
        u.push_str(&format!("Definition: {}\n", k.decl.description.trim()));
    }
    u.push_str(&format!(
        "\nThe pair:\n- the {} (the statement's subject): {}\n- the {} (its `{}`): {}, \
         written in these documents as {}\n",
        k.subject,
        describe(subject),
        k.other_type,
        k.pairs.other,
        describe(other),
        names
            .iter()
            .map(|n| format!("{n:?}"))
            .collect::<Vec<_>>()
            .join(", ")
    ));
    u.push_str(&format!(
        "\nThe answer is the statement's `{}`: one of {}, or \"{NONE}\".\n",
        k.pairs.answer,
        k.values
            .iter()
            .map(|v| format!("{v:?}"))
            .collect::<Vec<_>>()
            .join(", ")
    ));
    if !k.answer_description.trim().is_empty() {
        u.push_str(&format!(
            "`{}`: {}\n",
            k.pairs.answer,
            k.answer_description.trim()
        ));
    }
    // One answer per pair, so the declaration's order decides between
    // sentences that state different values: a thread that proposes a change
    // and later reports it tried and failing holds both, and the key labels
    // such a pair by its strongest statement (label-precommit.md: a fix "at
    // any certainty" in some sentence). Without it the reader chose either.
    if k.values.len() > 1 {
        u.push_str(&format!(
            "If numbered sentences state different values, answer the one listed first in this \
             order: {}.\n",
            k.values
                .iter()
                .map(|v| format!("{v:?}"))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    u.push_str("\nThe documents that name both, with each sentence that names the ");
    u.push_str(&format!(
        "{} numbered [sN] and the sentences around it as context:\n",
        k.other_type
    ));
    let order = numbered(pair);
    let mut n = 0usize;
    for (p, passage) in pair.passages.iter().enumerate() {
        if !order.iter().any(|(q, _)| *q == p) {
            continue;
        }
        let field = |f: Option<&str>| {
            f.and_then(|f| passage.doc.metadata().get(f))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|v| !v.is_empty())
        };
        u.push_str(&format!("\n=== document {}", passage.doc.key()));
        if let Some(a) = field(author_field) {
            u.push_str(&format!(", by {a}"));
        }
        if let Some(d) = field(date_field) {
            u.push_str(&format!(", {d}"));
        }
        if let Some(t) = passage
            .doc
            .title
            .as_deref()
            .filter(|t| !t.trim().is_empty())
        {
            u.push_str(&format!(", titled {:?}", t.trim()));
        }
        u.push('\n');
        let mut last_end: Option<usize> = None;
        for &((b, e), is_numbered) in &passage.shown {
            if last_end.is_some_and(|l| l < b && passage.text[l..b].trim().len() > 0) {
                u.push_str("  …\n");
            }
            let mut s = passage.text[b..e].replace(['\r', '\n'], " ");
            // A sentence on a markdown quote line is another's words: shown
            // with its `>` even when the sentence cut left it out, so a
            // quotation reads as one ("> Fixes #12" pasted into a thread).
            let line = &passage.text[passage.text[..b].rfind('\n').map_or(0, |i| i + 1)..];
            if line.trim_start().starts_with('>') && !s.trim_start().starts_with('>') {
                s = format!("> {s}");
            }
            if is_numbered && order.iter().any(|&(q, r)| q == p && r == (b, e)) {
                n += 1;
                u.push_str(&format!("[s{n}] {s}\n"));
            } else {
                u.push_str(&format!("      {s}\n"));
            }
            last_end = Some(e);
        }
    }
    u.push_str(&format!(
        "\nReply with JSON only: {{\"reason\": \"<one short sentence>\", \"answer\": {}, \
         \"sentence\": \"s1\".. or \"{NONE}\"}}. With an answer other than \"{NONE}\", \
         `sentence` is the one numbered sentence that itself states it.\n",
        k.values
            .iter()
            .chain(std::iter::once(&NONE.to_string()))
            .map(|v| format!("{v:?}"))
            .collect::<Vec<_>>()
            .join(" | ")
    ));
    let mut answers: Vec<String> = k.values.clone();
    answers.push(NONE.into());
    let mut labels: Vec<String> = (1..=n).map(|i| format!("s{i}")).collect();
    labels.push(NONE.into());
    let schema = json!({
        "type": "object",
        "properties": {
            "reason": {"type": "string"},
            "answer": {"type": "string", "enum": answers},
            "sentence": {"type": "string", "enum": labels},
        },
        "required": ["reason", "answer", "sentence"],
        "additionalProperties": false,
    });
    (
        ChatPrompt::new(SYSTEM, u)
            .with_response_schema("pair_answer", schema)
            .with_phase_id(PAIR_PHASE)
            .with_max_output_tokens(400)
            .with_temperature(0.0),
        n,
    )
}

/// What one answer says: a value and the sentence's number (1-based), or none.
fn read_answer(text: &str, values: &[String], n: usize) -> Result<Option<(String, usize)>, String> {
    let body = text.trim();
    let body = body
        .strip_prefix("```json")
        .or_else(|| body.strip_prefix("```"))
        .map(|b| b.trim_end().trim_end_matches("```").trim())
        .unwrap_or(body);
    let v: Value = serde_json::from_str(body).map_err(|e| format!("not JSON ({e})"))?;
    let answer = v
        .get("answer")
        .and_then(Value::as_str)
        .ok_or("no `answer`")?
        .trim();
    if answer == NONE {
        return Ok(None);
    }
    if !values.iter().any(|x| x == answer) {
        return Err(format!("answer {answer:?} is not offered"));
    }
    let sentence = v
        .get("sentence")
        .and_then(Value::as_str)
        .ok_or("no `sentence`")?
        .trim();
    let i: usize = sentence
        .strip_prefix('s')
        .and_then(|d| d.parse().ok())
        .filter(|&i| (1..=n).contains(&i))
        .ok_or_else(|| format!("answer {answer:?} with sentence {sentence:?}, not one offered"))?;
    Ok(Some((answer.to_string(), i)))
}

/// Every pair of every kind that declares `pairs`, asked through `infer`, as
/// claim sketches by the section that holds the quoted sentence's document.
/// `reader` names the model that gave an answer, by the question's key and
/// the answer's text (the answer store's record of it); a question whose
/// transport fails fails the whole read, so a graph never silently lacks a
/// pair it was to ask.
pub async fn pair_sketches(
    policies: &OntologyPolicies,
    documents: Option<&SectionDocuments>,
    participants: &Participants,
    projected: &[Entity],
    infer: &InferenceFn,
    reader: &(dyn Fn(&str, &str) -> Option<String> + Sync),
) -> Result<(BTreeMap<String, Vec<ClaimSketch>>, PairsReport), String> {
    let kinds = compile(policies)?;
    let mut out: BTreeMap<String, Vec<ClaimSketch>> = BTreeMap::new();
    let mut report = PairsReport {
        kinds: kinds
            .iter()
            .map(|k| PairKindReport {
                kind: k.decl.name.clone(),
                ..Default::default()
            })
            .collect(),
        trace: Vec::new(),
    };
    let Some(documents) = documents.filter(|_| !kinds.is_empty()) else {
        return Ok((out, report));
    };
    let entity: HashMap<&str, &Entity> = projected.iter().map(|e| (e.id.as_str(), e)).collect();
    let index = TypeIndex::from_policies(policies);
    let doc_decl = policies.change.document.as_ref();
    let author_field = doc_decl.and_then(|d| d.author.as_deref());
    let date_field = doc_decl.and_then(|d| d.date.as_deref());
    let of_type = |e: &Entity, t: &str| {
        let et = e.entity_type.as_str_repr();
        et == t || index.is_a(et, t)
    };

    // The pairs, in the documents' order, each document once per kind.
    let mut pairs: Vec<Pair<'_>> = Vec::new();
    let mut at: HashMap<(usize, String, String), usize> = HashMap::new();
    for (ki, k) in kinds.iter().enumerate() {
        let naming = Naming::new(k.pairs.forms.clone());
        let r = &mut report.kinds[ki];
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        let mut unnamed: BTreeSet<(String, String)> = BTreeSet::new();
        let mut named: BTreeSet<(String, String)> = BTreeSet::new();
        let mut unnamed_at: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
        for section in documents.sections() {
            for doc in documents.documents_for_section(section) {
                if !k.decl.documents.admits(doc.metadata()) || !seen.insert(doc.key()) {
                    continue;
                }
                r.documents += 1;
                let named_here: Vec<_> = participants
                    .get(doc.key())
                    .into_iter()
                    .flatten()
                    .filter_map(|p| entity.get(p.id.as_str()).map(|e| (p, *e)))
                    .collect();
                let subjects: BTreeSet<&str> = named_here
                    .iter()
                    .filter(|(_, e)| of_type(e, &k.subject))
                    .map(|(_, e)| e.id.as_str())
                    .collect();
                let [subject] = subjects.into_iter().collect::<Vec<_>>()[..] else {
                    r.no_subject += 1;
                    continue;
                };
                // Each other record once, with every name the document gives it.
                let mut others: BTreeMap<&str, Vec<String>> = BTreeMap::new();
                for (p, e) in &named_here {
                    if e.id.as_str() == subject || !of_type(e, &k.other_type) {
                        continue;
                    }
                    let names = others.entry(e.id.as_str()).or_default();
                    names.extend(p.names.iter().cloned());
                    let id = key_name(&e.attributes, k.other_keys.iter().map(String::as_str));
                    if !id.is_empty() {
                        names.push(id);
                    }
                }
                if others.is_empty() {
                    continue;
                }
                let text = doc.raw_body();
                let spans = sentences(&text);
                for (other, names) in others {
                    let mut names: Vec<String> =
                        names.into_iter().filter(|n| !n.trim().is_empty()).collect();
                    names.dedup();
                    let hits: Vec<(usize, usize)> = spans
                        .iter()
                        .enumerate()
                        .filter_map(|(i, &(b, e))| {
                            naming.find(&text[b..e], &names).map(|off| (i, b + off))
                        })
                        .collect();
                    let key = (subject.to_string(), other.to_string());
                    if hits.is_empty() {
                        unnamed_at
                            .entry(key.clone())
                            .or_insert_with(Vec::new)
                            .push(doc.key().to_string());
                        unnamed.insert(key);
                        continue;
                    }
                    named.insert(key);
                    // A naming sentence that is only the reference (a link or
                    // a number on its own line) is numbered with the sentence
                    // before it, which says what the reference is for ("Wait
                    // for the build with this change, it looks like it fixes
                    // your issue." over a line holding only the pull URL).
                    let hit_at: BTreeSet<usize> = hits.iter().map(|h| h.0).collect();
                    // A list of bare references, one a line, is introduced by
                    // the sentence above the list: the walk goes back over the
                    // list's other lines to it ("It fix the issues:" over two
                    // issue URLs, the second this pair's; SYCL dev, change
                    // 9939, 2026-11-30: numbered with the first URL only, the
                    // reader saw no statement and answered none).
                    let is_bare = |j: usize| bare(&text[spans[j].0..spans[j].1]);
                    let joined: BTreeMap<usize, usize> = hits
                        .iter()
                        .map(|h| h.0)
                        .filter(|&i| i > 0 && !hit_at.contains(&(i - 1)) && is_bare(i))
                        .map(|i| {
                            let mut j = i - 1;
                            while j > 0
                                && i - j < MAX_LIST_LINES
                                && is_bare(j)
                                && !hit_at.contains(&(j - 1))
                            {
                                j -= 1;
                            }
                            (i, if is_bare(j) { i - 1 } else { j })
                        })
                        .collect();
                    let mut shown: BTreeMap<usize, ((usize, usize), bool)> = BTreeMap::new();
                    for &(i, name_at) in &hits {
                        let first = joined.get(&i).copied().unwrap_or(i);
                        for j in [first.wrapping_sub(1), i + 1] {
                            if let Some(&s) = spans.get(j) {
                                shown.entry(j).or_insert((s, false));
                            }
                        }
                        let range = (spans[first].0, spans[i].1);
                        shown.insert(first, (bounded(&text, range, name_at), true));
                    }
                    for (&i, &first) in &joined {
                        if first != i {
                            shown.remove(&i);
                        }
                        // the list's other lines are inside the range now
                        for j in first + 1..i {
                            if shown.get(&j).is_some_and(|s| !s.1) {
                                shown.remove(&j);
                            }
                        }
                    }
                    // The name this document's fields give the other record,
                    // as the reference field's value: the first that its text
                    // holds, else its identity value.
                    let other_name = naming
                        .first(&text, &names)
                        .cloned()
                        .unwrap_or_else(|| names[0].clone());
                    let passage = Passage {
                        section: section.clone(),
                        doc,
                        text: text.clone(),
                        shown: shown.into_values().collect(),
                        other_name,
                    };
                    let slot = *at
                        .entry((ki, subject.to_string(), other.to_string()))
                        .or_insert_with(|| {
                            pairs.push(Pair {
                                kind: ki,
                                subject: subject.to_string(),
                                other: other.to_string(),
                                passages: Vec::new(),
                            });
                            pairs.len() - 1
                        });
                    pairs[slot].passages.push(passage);
                }
            }
        }
        r.unnamed_in_text = unnamed.difference(&named).count();
        for (s, o) in unnamed.difference(&named) {
            report.trace.push(json!({
                "kind": k.decl.name,
                "subject": key_name(&entity[s.as_str()].attributes, k.subject_keys.iter().map(String::as_str)),
                "other": key_name(&entity[o.as_str()].attributes, k.other_keys.iter().map(String::as_str)),
                "outcome": "named by fields only",
                "documents": unnamed_at.get(&(s.clone(), o.clone())),
            }));
        }
    }

    // One question per document of a pair, about that document's own
    // sentences; the pair's stance is combined in code by the declared order
    // of the answer's values (the first any document states). Asked about
    // all of a pair's documents at once, the reader answered by one of them:
    // "So #23174 changed the failure mode without resolving it" (denied) over
    // the issue's own "#23174 ... eliminated garbled output entirely"
    // (asserted), SYCL dev, issue 23533, 2026-11-30.
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let pairs: Vec<Pair<'_>> = {
        let mut out = Vec::new();
        for p in pairs {
            let start = out.len();
            for passage in p.passages {
                out.push(Pair {
                    kind: p.kind,
                    subject: p.subject.clone(),
                    other: p.other.clone(),
                    passages: vec![passage],
                });
            }
            groups.push((start..out.len()).collect());
        }
        out
    };
    for g in &groups {
        report.kinds[pairs[g[0]].kind].pairs += 1;
    }
    // Each question asked IN_FLIGHT at a time, answered in order.
    let questions: Vec<(ChatPrompt, usize)> = pairs
        .iter()
        .map(|p| prompt(&kinds[p.kind], p, &entity, author_field, date_field))
        .collect();
    for (p, _) in pairs.iter().zip(&questions) {
        let r = &mut report.kinds[p.kind];
        r.asked += 1;
        if p.passages
            .iter()
            .map(|x| x.shown.iter().filter(|s| s.1).count())
            .sum::<usize>()
            > MAX_SENTENCES
        {
            r.sentences_cut += 1;
        }
    }
    let answers: Vec<(usize, crate::error::Result<String>)> = stream::iter(
        questions
            .iter()
            .map(|(q, _)| q.clone())
            .enumerate()
            .collect::<Vec<(usize, ChatPrompt)>>(),
    )
    .map(|(i, q): (usize, ChatPrompt)| {
        let call = infer(&q, None);
        async move { (i, call.await) }
    })
    .buffer_unordered(IN_FLIGHT)
    .collect()
    .await;
    let mut answers: Vec<Option<crate::error::Result<String>>> = {
        let mut v: Vec<Option<_>> = (0..questions.len()).map(|_| None).collect();
        for (i, a) in answers {
            v[i] = Some(a);
        }
        v
    };
    let failed: Vec<String> = answers
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match a {
            Some(Err(e)) => Some(format!("{}: {e}", pairs[i].subject)),
            _ => None,
        })
        .collect();
    if !failed.is_empty() {
        return Err(format!(
            "the pair reader could not ask {} of {} pair question(s) (first: {}); every \
             answer given is recorded, so a resolve run again asks only these",
            failed.len(),
            questions.len(),
            failed[0]
        ));
    }

    let texts: Vec<String> = answers
        .iter_mut()
        .map(|a| match a.take() {
            Some(Ok(text)) => text,
            _ => unreachable!("every question was answered or the read failed above"),
        })
        .collect();
    let reads: Vec<Result<Option<(String, usize)>, String>> = pairs
        .iter()
        .enumerate()
        .map(|(i, p)| read_answer(&texts[i], &kinds[p.kind].values, questions[i].1))
        .collect();
    // The question whose value comes first in the declared order stands for
    // its pair; a tie goes to the earlier document.
    let mut stands = vec![false; pairs.len()];
    let mut group_of = vec![0usize; pairs.len()];
    for (g, members) in groups.iter().enumerate() {
        let values = &kinds[pairs[members[0]].kind].values;
        let rank = |i: &usize| match &reads[*i] {
            Ok(Some((v, _))) => values.iter().position(|x| x == v),
            _ => None,
        };
        if let Some(best) = members
            .iter()
            .filter_map(|i| rank(i).map(|r| (r, *i)))
            .min()
        {
            stands[best.1] = true;
        }
        for &i in members {
            group_of[i] = g;
        }
    }
    let documents_of = |g: usize| -> Value {
        Value::Array(
            groups[g]
                .iter()
                .map(|&i| {
                    json!({
                        "document": pairs[i].passages[0].doc.key(),
                        "answer": match &reads[i] {
                            Ok(Some((v, _))) => json!(v),
                            Ok(None) => json!(NONE),
                            Err(_) => json!("unreadable"),
                        },
                    })
                })
                .collect(),
        )
    };
    for (i, pair) in pairs.iter().enumerate() {
        let k = &kinds[pair.kind];
        let r = &mut report.kinds[pair.kind];
        let (question, n) = &questions[i];
        let text = texts[i].clone();
        debug!(kind = %k.decl.name, subject = %describe(entity[pair.subject.as_str()]),
            other = %describe(entity[pair.other.as_str()]), sentences = n, answer = %text,
            "atlas/pairs: answered");
        let order = numbered(pair);
        let shown: Vec<Value> = pair
            .passages
            .iter()
            .enumerate()
            .map(|(p, passage)| {
                json!({
                    "document": passage.doc.key(),
                    "numbered": order.iter().filter(|(q, _)| *q == p)
                        .map(|&(_, (b, e))| passage.text[b..e].to_string()).collect::<Vec<_>>(),
                    "context": passage.shown.iter().filter(|s| !s.1)
                        .map(|&((b, e), _)| passage.text[b..e].to_string()).collect::<Vec<_>>(),
                })
            })
            .collect();
        let mut line = json!({
            "kind": k.decl.name,
            "subject": key_name(&entity[pair.subject.as_str()].attributes, k.subject_keys.iter().map(String::as_str)),
            "other": key_name(&entity[pair.other.as_str()].attributes, k.other_keys.iter().map(String::as_str)),
            "question": crate::enrichment::asker::chat_key(question, None),
            "shown": shown,
            "answer": text,
        });
        let (value, s) = match reads[i].clone() {
            Ok(Some(v)) if !stands[i] => {
                r.outranked += 1;
                line["outcome"] = json!("outranked");
                line["value"] = json!(v.0);
                report.trace.push(line);
                continue;
            }
            Ok(Some(v)) => v,
            Ok(None) => {
                r.none += 1;
                line["outcome"] = json!("none");
                report.trace.push(line);
                continue;
            }
            Err(why) => {
                r.unreadable += 1;
                line["outcome"] = json!("unreadable");
                line["why"] = json!(why);
                r.first_unreadable.get_or_insert(why);
                report.trace.push(line);
                continue;
            }
        };
        line["outcome"] = json!("claim");
        line["value"] = json!(value);
        let (p, (b, e)) = numbered(pair)[s - 1];
        let passage = &pair.passages[p];
        let quote = passage.text[b..e].to_string();
        let key = crate::enrichment::asker::chat_key(question, None);
        let model = reader(&key, &text);
        let subject = entity[pair.subject.as_str()];
        let by = SourcePrecision::new("pair_reader", Precision::Unmeasured);
        let supported = |v: &str| DocumentReadField::Supported {
            value: Value::String(v.to_string()),
            evidence: quote.clone(),
            by: Some(by.clone()),
        };
        let mut fields: BTreeMap<String, DocumentReadField> = BTreeMap::new();
        fields.insert(k.pairs.other.clone(), supported(&passage.other_name));
        fields.insert(k.pairs.answer.clone(), supported(&value));
        for f in &k.fields {
            fields
                .entry(f.clone())
                .or_insert_with(|| DocumentReadField::Unknown {
                    reason: format!("the pair reader does not read `{f}`"),
                });
        }
        let subject_fields: BTreeMap<String, DocumentReadField> = k
            .subject_keys
            .iter()
            .filter_map(|key| {
                let v = key_name(&subject.attributes, [key.as_str()]);
                (!v.is_empty()).then(|| {
                    (
                        key.clone(),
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
        let speaker = author_field
            .and_then(|f| passage.doc.metadata().get(f))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|a| !a.is_empty())
            .map(String::from);
        let outcome = DocumentReadOutcome {
            document_id: passage.doc.key().to_string(),
            status: DocumentReadStatus::Read,
            reason: None,
            claims: vec![DocumentReadClaim {
                kind: k.decl.name.clone(),
                content: quote.clone(),
                subject_type: k.subject.clone(),
                subject_local_ref: format!("pair:{}", subject.id.as_str()),
                subject_name: subject.canonical_name.clone(),
                speaker,
                grade: None,
                evidence: quote.clone(),
                fields,
                subject_fields,
                other_names: BTreeMap::new(),
            }],
            refused: Vec::new(),
            particulars: Vec::new(),
        };
        match sketches_of(&[outcome], SubjectScope::Document, policies) {
            Ok(mut sketches) => {
                let pinned = source_pin(passage.doc, &quote);
                if !pinned
                    .as_ref()
                    .is_some_and(|p| p.get("start").is_some() && p.get("end").is_some())
                {
                    r.unpinned += sketches.len();
                }
                let read = json!({
                    "question": key,
                    "reader": model.clone().map(Value::String).unwrap_or_else(||
                        Value::String("not recorded: the answer store holds no answer to this question".into())),
                    "answer": value,
                    "sentences": n,
                    "documents": documents_of(group_of[i]),
                });
                for s in &mut sketches {
                    s.attributes.insert(PAIR_ATTRIBUTE.into(), read.clone());
                    if let Some(p) = &pinned {
                        s.attributes.insert(PIN_ATTRIBUTE.into(), p.clone());
                    }
                }
                r.claims += sketches.len();
                line["quote"] = json!(quote.clone());
                line["document"] = json!(passage.doc.key());
                report.trace.push(line);
                out.entry(passage.section.clone())
                    .or_default()
                    .extend(sketches);
            }
            Err(e) => {
                r.refused += 1;
                line["outcome"] = json!("refused");
                line["why"] = json!(e.to_string());
                report.trace.push(line);
                r.first_refusal.get_or_insert_with(|| e.to_string());
            }
        }
    }
    for r in &report.kinds {
        info!(kind = %r.kind, asked = r.asked, claims = r.claims, none = r.none,
            unreadable = r.unreadable, refused = r.refused, "atlas/pairs: read");
    }
    Ok((out, report))
}

#[cfg(test)]
#[path = "resolution_pairs_tests.rs"]
mod tests;
