// SPDX-License-Identifier: AGPL-3.0-or-later
//! RESOLVE's line reader (`lines = { by, labels }` on a claim type,
//! [`LinesDecl`], spec/ONTOLOGY.md 4.8): a closed question per page line that
//! a value's declared labels match, holding a figure, on a page from which no
//! claim of that value came. The question shows the page, marks the line, and
//! asks for the kind's read fields of each figure the line states for that
//! value, or none. Each answer is a claim of the kind quoting the line, pinned
//! to it, its reader named (`__read_by_line`); the page-field, sign, admit and
//! period passes then hold it as they hold the window reader's.
//!
//! Failing input, named: rung 8-SEC development, devm7 (2026-11-29). Of the
//! 106 key cells no claim stated, 49 were printed on a page the window reader
//! stated other figures from and 41 only on pages no claim came from: the
//! window reader saw the line and wrote nothing for it (a deferred tax total, a
//! rollforward's balances, a balance sheet it answered empty).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use futures::stream::{self, StreamExt};
use regex::Regex;
use serde_json::{json, Value};
use tracing::info;

use super::atoms::Entity;
use super::precision::{Precision, SourcePrecision};
use super::resolution_documents::SectionDocuments;
use super::resolution_rules::{source_pin, PIN_ATTRIBUTE};
use super::resolution_sources::{key_name, Participants};
use crate::enrichment::ontology::{AttrFamily, OntologyPolicies, TypeIndex};
use crate::enrichment::pipeline::atlas::ClaimSketch;
use crate::enrichment::pipeline::document_read::{
    sketches_of, statement_attributes, DocumentReadClaim, DocumentReadField, DocumentReadOutcome,
    DocumentReadStatus, SubjectScope, SOURCE_DOCUMENT_ATTRIBUTE,
};
use crate::enrichment::pipeline::types::ChatPrompt;
use crate::enrichment::pipeline::SectionExtraction;
use crate::InferenceFn;

/// How a line claim was read, on each.
pub const LINE_ATTRIBUTE: &str = "__read_by_line";
const LINE_PHASE: &str = "line_read";
const IN_FLIGHT: usize = 8;
/// The most questions one page asks: a page whose labels match more lines is
/// a narrative page naming the concepts in prose.
const MAX_PER_PAGE: usize = 12;
const SYSTEM: &str =
    "You read one marked line of a page of a document and say what it states, as JSON.";

/// What the reader read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LinesReport {
    pub kinds: BTreeMap<String, [usize; 4]>,
}

impl LinesReport {
    pub fn summary_lines(&self) -> Vec<String> {
        self.kinds
            .iter()
            .map(|(k, [asked, claims, none, unreadable])| {
                format!("lines {k}: {asked} line(s) asked, {claims} claim(s) read, {none} answered none, {unreadable} unreadable")
            })
            .collect()
    }
}

struct Question<'a> {
    kind: String,
    by_value: String,
    section: String,
    doc: &'a super::resolution_documents::SourceDocument,
    line: String,
    subject: &'a Entity,
    prompt: ChatPrompt,
}

fn has_figure(line: &str) -> bool {
    line.split_whitespace()
        .any(|t| t.chars().filter(|c| c.is_ascii_digit()).count() >= 2)
}

/// Ask the line questions and return their claims by section.
#[allow(clippy::too_many_arguments)]
pub async fn line_sketches(
    policies: &OntologyPolicies,
    documents: Option<&SectionDocuments>,
    sections: &[SectionExtraction],
    participants: &Participants,
    projected: &[Entity],
    infer: &InferenceFn,
    reader: &(dyn Fn(&str, &str) -> Option<String> + Sync),
) -> Result<(BTreeMap<String, Vec<ClaimSketch>>, LinesReport), String> {
    let mut out: BTreeMap<String, Vec<ClaimSketch>> = BTreeMap::new();
    let mut report = LinesReport::default();
    let Some(documents) = documents else {
        return Ok((out, report));
    };
    let index = TypeIndex::from_policies(policies);
    let entity: HashMap<&str, &Entity> = projected.iter().map(|e| (e.id.as_str(), e)).collect();
    // The quotes each kind's claims of each (document, value) stand on: a line
    // a claim of that value already quotes is not asked again.
    let fold = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut stated: BTreeMap<(String, String, String), Vec<String>> = BTreeMap::new();
    for t in policies.shape.types.iter().filter(|t| t.lines.is_some()) {
        let by = &t.lines.as_ref().unwrap().by;
        for s in sections {
            for c in s
                .claims
                .iter()
                .filter(|c| c.claim_kind.as_deref() == Some(t.name.as_str()))
            {
                if let (Some(d), Some(v)) = (
                    c.attributes
                        .get(SOURCE_DOCUMENT_ATTRIBUTE)
                        .and_then(Value::as_str),
                    c.attributes.get(by).and_then(Value::as_str),
                ) {
                    stated
                        .entry((t.name.clone(), d.to_string(), v.to_string()))
                        .or_default()
                        .push(fold(&c.content));
                }
            }
        }
    }
    let mut questions: Vec<Question<'_>> = Vec::new();
    for t in &policies.shape.types {
        let Some(l) = &t.lines else { continue };
        let Some(subject_type) = t.read_subject() else {
            continue;
        };
        let labels: Vec<(String, Vec<Regex>)> = l
            .labels
            .iter()
            .map(|(v, ps)| {
                ps.iter()
                    .map(|p| Regex::new(p).map_err(|e| format!("lines label {p:?}: {e}")))
                    .collect::<Result<Vec<_>, _>>()
                    .map(|r| (v.clone(), r))
            })
            .collect::<Result<_, _>>()?;
        let attrs = statement_attributes(&index, t);
        let resolved = t.resolved_fields();
        let asked: Vec<_> = attrs
            .iter()
            .filter(|a| {
                a.derived.is_none() && a.name != l.by && !resolved.contains(&a.name.as_str())
            })
            .collect();
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        for section in documents.sections() {
            for doc in documents.documents_for_section(section) {
                if !t.documents.admits(doc.metadata()) || !seen.insert(doc.key()) {
                    continue;
                }
                let subjects: Vec<&Entity> = participants
                    .get(doc.key())
                    .into_iter()
                    .flatten()
                    .filter_map(|p| entity.get(p.id.as_str()).copied())
                    .filter(|e| {
                        let et = e.entity_type.as_str_repr();
                        et == subject_type || index.is_a(et, subject_type)
                    })
                    .collect();
                let [subject] = subjects[..] else { continue };
                let text = doc.raw_body();
                let mut per_page = 0usize;
                let mut asked_here: BTreeSet<(String, String)> = BTreeSet::new();
                for line in text.lines().map(str::trim).filter(|l| has_figure(l)) {
                    for (value, res) in &labels {
                        // A value a claim already states from this page is the
                        // window reader's: asking its lines again set a second
                        // reading against the first (3 development filings, 2026-11-29:
                        // precision 0.955 to 0.887).
                        if stated.contains_key(&(
                            t.name.clone(),
                            doc.key().to_string(),
                            value.clone(),
                        )) || !res.iter().any(|r| r.is_match(line))
                            || !asked_here.insert((value.clone(), line.to_string()))
                            || per_page >= MAX_PER_PAGE
                        {
                            continue;
                        }
                        per_page += 1;
                        let shown: String = text
                            .lines()
                            .map(|x| {
                                if x.trim() == line {
                                    format!(">>> {x}")
                                } else {
                                    x.to_string()
                                }
                            })
                            .collect::<Vec<_>>()
                            .join("\n");
                        let field_lines: Vec<String> = asked
                            .iter()
                            .map(|a| {
                                let vals = match &a.family {
                                    AttrFamily::Text { values } if !values.is_empty() => {
                                        format!(" One of: {}.", values.join(", "))
                                    }
                                    _ => String::new(),
                                };
                                format!("- {}: {}{vals}", a.name, a.description.trim())
                            })
                            .collect();
                        let user = format!(
                            "Statement kind: {}. {}\nThe value asked about: `{}` = {value}.\n\nFields of each statement:\n{}\n\nThe page, the line asked about marked >>>:\n\n{shown}\n\n\
                             Does the marked line state {value} itself, as the statement kind defines it? If it does, write one statement per column whose figure is {value} as a whole for one date or one period (a line with three year columns is three statements), each figure exactly as the line prints it. A column that breaks {value} down (a segment, a region, a product, an acquisition) is no statement, and neither is a column the statement kind excludes. If it does not, return no statements. Return JSON only: {{\"statements\": [{{<field>: <value>}}]}}.",
                            t.name,
                            t.description.trim(),
                            l.by,
                            field_lines.join("\n")
                        );
                        let prompt = ChatPrompt::new(SYSTEM, user)
                            .with_phase_id(LINE_PHASE)
                            .with_max_output_tokens(1500)
                            .with_temperature(0.0);
                        questions.push(Question {
                            kind: t.name.clone(),
                            by_value: value.clone(),
                            section: section.clone(),
                            doc,
                            line: line.to_string(),
                            subject,
                            prompt,
                        });
                    }
                }
            }
        }
    }
    let answers: Vec<(usize, crate::error::Result<String>)> = stream::iter(
        questions
            .iter()
            .map(|q| q.prompt.clone())
            .enumerate()
            .collect::<Vec<_>>(),
    )
    .map(|(i, q): (usize, ChatPrompt)| {
        let call = infer(&q, None);
        async move { (i, call.await) }
    })
    .buffer_unordered(IN_FLIGHT)
    .collect()
    .await;
    let mut by_index: BTreeMap<usize, crate::error::Result<String>> = answers.into_iter().collect();
    if let Some((i, Err(e))) = by_index.iter().find(|(_, a)| a.is_err()) {
        return Err(format!(
            "the line reader could not ask question {} of {} ({e}); every answer given is recorded, so a resolve run again asks only the rest",
            i + 1,
            questions.len()
        ));
    }
    for (i, q) in questions.iter().enumerate() {
        let tally = report.kinds.entry(q.kind.clone()).or_default();
        tally[0] += 1;
        let Some(Ok(text)) = by_index.remove(&i) else {
            continue;
        };
        let body = text
            .trim()
            .trim_start_matches("```json")
            .trim_start_matches("```")
            .trim_end_matches("```")
            .trim();
        let Ok(v) = serde_json::from_str::<Value>(body) else {
            tally[3] += 1;
            continue;
        };
        let statements = v
            .get("statements")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if statements.is_empty() {
            tally[2] += 1;
            continue;
        }
        let decl = policies
            .type_decl(&q.kind)
            .ok_or("a line kind is undeclared")?;
        let l = decl.lines.as_ref().unwrap();
        let attrs = statement_attributes(&index, decl);
        let key = crate::enrichment::asker::chat_key(&q.prompt, None);
        let model = reader(&key, &text);
        let by = SourcePrecision::new("line_reader", Precision::Unmeasured);
        let mut claims = Vec::new();
        for s in statements {
            let mut fields: BTreeMap<String, DocumentReadField> = BTreeMap::new();
            for a in attrs.iter().filter(|a| {
                a.derived.is_none() && !decl.resolved_fields().contains(&a.name.as_str())
            }) {
                let f = if a.name == l.by {
                    Some(q.by_value.clone())
                } else {
                    s.get(&a.name).and_then(|x| match x {
                        Value::String(t) if !t.trim().is_empty() => Some(t.trim().to_string()),
                        Value::Number(n) => Some(n.to_string()),
                        _ => None,
                    })
                };
                let ok = |v: &str| match &a.family {
                    AttrFamily::Text { values } if !values.is_empty() => {
                        values.iter().find(|x| x.eq_ignore_ascii_case(v)).cloned()
                    }
                    _ => Some(v.to_string()),
                };
                let field = match f.as_deref().and_then(ok) {
                    Some(v) => DocumentReadField::Supported {
                        value: Value::String(v),
                        evidence: q.line.clone(),
                        by: Some(by.clone()),
                    },
                    None => DocumentReadField::Unknown {
                        reason: "the line reader states no value".into(),
                    },
                };
                fields.insert(a.name.clone(), field);
            }
            if decl.required.iter().any(|r| {
                !decl.resolved_fields().contains(&r.as_str())
                    && !matches!(fields.get(r), Some(DocumentReadField::Supported { .. }))
            }) {
                continue;
            }
            let subject_fields: BTreeMap<String, DocumentReadField> = index
                .effective_identity(&q.subject.entity_type.as_str_repr().to_string())
                .iter()
                .filter_map(|k| {
                    let v = key_name(&q.subject.attributes, [k.as_str()]);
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
            claims.push(DocumentReadClaim {
                kind: q.kind.clone(),
                content: q.line.clone(),
                subject_type: decl.read_subject().unwrap_or_default().to_string(),
                subject_local_ref: format!("line:{}", q.subject.id.as_str()),
                subject_name: q.subject.canonical_name.clone(),
                speaker: None,
                grade: None,
                evidence: q.line.clone(),
                fields,
                subject_fields,
                other_names: BTreeMap::new(),
            });
        }
        if claims.is_empty() {
            tally[2] += 1;
            continue;
        }
        let outcome = DocumentReadOutcome {
            document_id: q.doc.key().to_string(),
            status: DocumentReadStatus::Read,
            reason: None,
            claims,
            refused: Vec::new(),
            particulars: Vec::new(),
        };
        let projected = sketches_of(&[outcome], SubjectScope::Document, policies);
        if let Err(e) = &projected {
            tracing::warn!(document = %q.doc.key(), line = %q.line, error = %e, "atlas/lines: an answer's claims did not project");
        }
        if let Ok(mut sketches) = projected {
            let pinned = source_pin(q.doc, &q.line);
            let read = json!({ "question": key, "reader": model.clone().map(Value::String).unwrap_or(Value::String("not recorded".into())), "value": q.by_value });
            for s in &mut sketches {
                s.attributes.insert(LINE_ATTRIBUTE.into(), read.clone());
                if let Some(p) = &pinned {
                    s.attributes.insert(PIN_ATTRIBUTE.into(), p.clone());
                }
            }
            tally[1] += sketches.len();
            out.entry(q.section.clone()).or_default().extend(sketches);
        } else {
            tally[3] += 1;
        }
    }
    for (k, t) in &report.kinds {
        info!(
            kind = k,
            asked = t[0],
            claims = t[1],
            none = t[2],
            unreadable = t[3],
            "atlas/lines: read"
        );
    }
    Ok((out, report))
}
