// SPDX-License-Identifier: AGPL-3.0-or-later
//! The window read as verdicts (`window.rs`, experimental, off unless
//! `SOVEREIGN_WINDOW_VERDICTS` is set; whether it becomes a recipe key or the
//! default is the operator's call).
//!
//! The free read asks the model to write, for every statement, the document's
//! label, the envelope's keys and the document's exact words. The engine
//! holds all three. Failing input, named: court-graph-bench (2026-11-12), 25
//! Flash answers over oral-argument windows, read four ways (20,000 and
//! 6,000-character windows, thinking closed at 2,048 tokens and left free,
//! the answer schema, temperature 0.7): every failed answer failed on that
//! bookkeeping (`doc` for `document`, no label, a label that does not hold
//! the quote, one statement 5 to 33 times, the prompt recited back for
//! 11,000 tokens) and none on what a turn says (court-graph FINDINGS §33).
//!
//! Here the engine keeps the bookkeeping. Each document's own lines are
//! numbered; the answer is one entry per document, in window order, listing
//! the numbered lines that make a statement kind the document admits (an
//! empty list: none does). It was one verdict per line, `none` included,
//! until rung 8's miniature (2026-11-27; [`Plan::schema`]). Each verdict is keyed by its line's number and opening words
//! ([`key`]), which the schema makes the model write just before it judges:
//! as a bare list, with or without reasoning, whole windows came back as one
//! verdict repeated ("We --" and "Resident --" as arguments, 34 of 34;
//! keyed, 13 of those 34 were `none`, the same window, 2026-11-12). A JSON
//! Schema built from the window holds the labels, their order, each
//! document's lines and its admitted kinds, so the model
//! cannot skip a document, label one wrongly, quote words that are not there
//! or write a statement twice, and a line that states nothing is a verdict,
//! not a silence. A kind with a required reference is offered only on the
//! lines that name one of its listed values, each line only the values it
//! names ([`offers`]), so a listed line's quote names its reference.
//! [`Plan::standard`] turns the verdicts into the free read's answer, so the
//! envelope, validation and the second ask are unchanged.
//!
//! A window is read this way only when every kind a document admits is about
//! the one particular of its subject type the document's fields name
//! ([`Plan::of`]); any other window is read free, and the reason is logged.

use serde_json::{json, Map, Value};

use super::super::pick::Candidate;
use crate::enrichment::ontology::{AttrDecl, AttrFamily};

/// How many of a line's words key its verdict.
const KEY_WORDS: usize = 8;

/// What keys line `n`'s verdict in the answer: its number as shown and its
/// opening words. The number keeps two lines that open alike apart.
fn key(n: usize, unit: &str) -> String {
    let opening: Vec<&str> = unit.split_whitespace().take(KEY_WORDS).collect();
    format!("[{n}] {}", opening.join(" "))
}

/// A statement kind a document admits, as a verdict can give it.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Kind {
    pub(super) name: String,
    /// The kind's subject type and the one particular of it the document's
    /// fields name.
    pub(super) subject: String,
    pub(super) about: String,
    /// The kind's read fields, each with the schema of its value.
    pub(super) fields: Vec<(String, Value)>,
    /// The fields a statement of the kind is not one without (`required`),
    /// each among `fields`: the schema makes a listed line give them.
    pub(super) required: Vec<String>,
    /// Its required references: each field with the values the document
    /// lists for it, in listed order, each with what cites the record it
    /// lands on. A line is offered the kind only with the values it names.
    pub(super) refs: Vec<(String, Vec<(String, String)>)>,
}

/// The lines of a document that may make one kind, and the values each of
/// the kind's required references may take there (one list per `Kind::refs`
/// entry): the lines that name the same values share one offer.
#[derive(Debug, Clone, PartialEq)]
struct Offer {
    /// Indexes into the document's judged lines.
    lines: Vec<usize>,
    values: Vec<Vec<String>>,
}

/// Where `kind` may be stated among `lines`: every line, for a kind with no
/// required reference; else each line that names, by the reference check's
/// own rule (`quote_names_reference`, the claim's quote being its line), a
/// value of every required reference, grouped by the values it names. A line
/// naming none is not offered the kind, so the answer cannot pair a line with
/// a record the line does not name. Failing input, named: rung 8 attempt 6's
/// miniature (2026-12-01): every value of `change` was offered to every line,
/// and a document's one fix_statement gave a change its line did not name,
/// which `required` refused, leaving the document could_not_judge (1 of 584;
/// 2 of 584 after the re-read alone, c735c93e).
fn offers(kind: &Kind, lines: &[String]) -> Vec<Offer> {
    if kind.refs.is_empty() {
        return if lines.is_empty() {
            Vec::new()
        } else {
            vec![Offer {
                lines: (0..lines.len()).collect(),
                values: Vec::new(),
            }]
        };
    }
    let mut out: Vec<Offer> = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let values: Vec<Vec<String>> = kind
            .refs
            .iter()
            .map(|(_, listed)| {
                listed
                    .iter()
                    .filter(|(value, cited)| {
                        super::quote_names_reference(line, value, cited, vec![value.clone()])
                    })
                    .map(|(value, _)| value.clone())
                    .collect()
            })
            .collect();
        if values.iter().any(Vec::is_empty) {
            continue;
        }
        match out.iter_mut().find(|o| o.values == values) {
            Some(offer) => offer.lines.push(i),
            None => out.push(Offer {
                lines: vec![i],
                values,
            }),
        }
    }
    out
}

/// The schema of a field's value in a verdict: one of its listed values, one
/// of the names the document lists for the type it refers to, else text. A
/// reference with no name listed beside the document takes no value here.
pub(super) fn field_schema(attr: &AttrDecl, listed: &[Candidate]) -> Option<Value> {
    match &attr.family {
        AttrFamily::Text { values } if !values.is_empty() => Some(json!({"enum": values})),
        AttrFamily::Ref { .. } => {
            let names: Vec<String> = listed.iter().map(|c| c.answer().0).collect();
            (!names.is_empty()).then(|| json!({"enum": names}))
        }
        _ => Some(json!({"type": "string", "maxLength": 200})),
    }
}

/// One document of the window: its numbered lines and the kinds it admits.
#[derive(Debug, Clone, PartialEq)]
struct Doc {
    label: String,
    /// What the reader is shown of the body, its judged lines numbered.
    shown: String,
    /// The judged lines, in order: `units[n - 1]` is line `[n]`.
    units: Vec<String>,
    kinds: Vec<Kind>,
    /// Where each kind may be stated, one list per kind.
    offered: Vec<Vec<Offer>>,
}

/// How one window is read as verdicts.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Plan {
    docs: Vec<Doc>,
}

impl Plan {
    /// The plan for a window: per document its label, what the reader is
    /// shown of its body (`shown_text`) and the kinds it admits. A document
    /// that admits no kind, or shows no line of its own, is shown and not
    /// judged. `not_a_line` says which shown lines are not the document's
    /// own words (a pointer to a quoted document, the no-own-line notice).
    pub(super) fn of(
        documents: Vec<(String, String, Vec<Kind>)>,
        not_a_line: impl Fn(&str) -> bool,
    ) -> Self {
        let docs = documents
            .into_iter()
            .map(|(label, body, kinds)| {
                // A required field with no value the document can give (a
                // reference naming no record listed beside it) leaves no line
                // of the kind that could stand: the kind is not offered there,
                // and the document is judged on the kinds it can state (ledger
                // row 50 (1)).
                let kinds = kinds.into_iter().filter(|k| {
                    k.required
                        .iter()
                        .all(|r| k.fields.iter().any(|(n, _)| n == r))
                });
                // So is a kind none of whose lines names a value of each of
                // its required references (`offers`).
                let own: Vec<String> = body
                    .lines()
                    .map(str::trim)
                    .filter(|text| !text.is_empty() && !not_a_line(text))
                    .map(str::to_string)
                    .collect();
                let (kinds, offered): (Vec<Kind>, Vec<Vec<Offer>>) = kinds
                    .map(|k| {
                        let o = offers(&k, &own);
                        (k, o)
                    })
                    .filter(|(_, o)| !o.is_empty())
                    .unzip();
                let mut units = Vec::new();
                let shown = body
                    .lines()
                    .map(|line| {
                        let text = line.trim();
                        if kinds.is_empty() || text.is_empty() || not_a_line(text) {
                            line.to_string()
                        } else {
                            units.push(text.to_string());
                            format!("[{}] {text}", units.len())
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                Doc {
                    label,
                    shown,
                    units,
                    kinds,
                    offered,
                }
            })
            .collect();
        Plan { docs }
    }

    /// What the reader is shown of document `k`'s body.
    pub(super) fn shown(&self, k: usize) -> &str {
        &self.docs[k].shown
    }

    /// How many lines the window asks a verdict on.
    pub(super) fn lines(&self) -> usize {
        self.judged().map(|d| d.units.len()).sum()
    }

    fn judged(&self) -> impl Iterator<Item = &Doc> {
        self.docs
            .iter()
            .filter(|d| !d.units.is_empty() && !d.kinds.is_empty())
    }

    /// The answer's schema: every judged document's label, in window order,
    /// each with the list of its lines that make a statement, each line given
    /// by its key (number and opening words) from that document's own, with
    /// the kind it makes and the fields it states. An empty list is the
    /// reader's verdict that no line of the document makes one. Failing
    /// input, named: rung 8's miniature (2026-11-27, `rung8-mini/data-V`),
    /// where one verdict for every line made a window holding a log dump of
    /// hundreds of lines answer 119,465 characters that did not close, and
    /// another skip a line: 4 of 71 windows failed. Listed, the answer grows
    /// with the statements, not the lines, and the engine still holds every
    /// quote and label.
    pub(super) fn schema(&self) -> Value {
        let mut properties = Map::new();
        let mut required = Vec::new();
        for doc in self.judged() {
            let keys: Vec<String> = doc
                .units
                .iter()
                .enumerate()
                .map(|(i, unit)| key(i + 1, unit))
                .collect();
            // One item per kind and offer: a line is listed with a kind only
            // among the lines offered it, and a required reference only with
            // the values its line names (`offers`).
            let items: Vec<Value> = doc
                .kinds
                .iter()
                .zip(&doc.offered)
                .flat_map(|(kind, offered)| offered.iter().map(move |offer| (kind, offer)))
                .map(|(kind, offer)| {
                    let lines: Vec<&String> = offer.lines.iter().map(|&i| &keys[i]).collect();
                    let mut fields = Map::new();
                    fields.insert("line".into(), json!({"enum": lines}));
                    fields.insert("kind".into(), json!({"const": kind.name}));
                    fields.extend(kind.fields.iter().map(|(name, schema)| {
                        let schema = match kind.refs.iter().position(|(r, _)| r == name) {
                            Some(j) => json!({"enum": offer.values[j]}),
                            None => schema.clone(),
                        };
                        (name.clone(), schema)
                    }));
                    // A line listed with a kind gives the kind's required
                    // fields: rung 8 attempt 4 (ledger row 49) listed 272 lines
                    // with a kind and no value, which `required` refused,
                    // leaving 266 documents with nothing kept (row 50 (1)).
                    let required: Vec<&str> = ["line", "kind"]
                        .into_iter()
                        .chain(kind.required.iter().map(String::as_str))
                        .collect();
                    json!({
                        "type": "object",
                        "properties": fields,
                        "required": required,
                        "additionalProperties": false,
                    })
                })
                .collect();
            let item = if items.len() == 1 {
                items.into_iter().next().unwrap_or_default()
            } else {
                json!({"anyOf": items})
            };
            properties.insert(
                doc.label.clone(),
                json!({"type": "array", "items": item, "maxItems": keys.len()}),
            );
            required.push(doc.label.clone());
        }
        json!({
            "type": "object",
            "properties": properties,
            "required": required,
            "additionalProperties": false,
        })
    }

    /// The verdicts as the free read's answer: a particular for each thing a
    /// statement is about, and a claim for each listed line, quoting the
    /// line. An answer that leaves out a judged document fails: a document
    /// with no list is not one judged to state nothing. So does a line that
    /// is not one of the document's keys, or a kind it does not admit. A line
    /// listed twice with the same kind is one statement. A line listed with a
    /// kind or value its offers do not hold (a host that does not enforce the
    /// schema) is passed on as given: the reference check refuses it, as
    /// before, and the window's other verdicts stand.
    pub(super) fn standard(&self, answer: &Value) -> Result<Value, String> {
        let mut particulars: Vec<(String, String)> = Vec::new();
        let mut claims = Vec::new();
        for doc in self.judged() {
            let listed = answer[&doc.label].as_array().ok_or_else(|| {
                format!("the answer gives no verdicts for document {}", doc.label)
            })?;
            let mut seen: Vec<(usize, String)> = Vec::new();
            for given in listed {
                let given = given
                    .as_object()
                    .ok_or_else(|| format!("`{given}` is not a verdict"))?;
                let line = given["line"].as_str().unwrap_or_default();
                let at = (0..doc.units.len())
                    .find(|&i| key(i + 1, &doc.units[i]) == line)
                    .ok_or_else(|| format!("`{line}` is not a line of document {}", doc.label))?;
                let name = given["kind"].as_str().unwrap_or_default();
                let kind = doc.kinds.iter().find(|k| k.name == name).ok_or_else(|| {
                    format!("document {} does not admit the kind `{name}`", doc.label)
                })?;
                if seen.contains(&(at, name.to_string())) {
                    continue;
                }
                seen.push((at, name.to_string()));
                let mut fields = given.clone();
                fields.remove("line");
                fields.remove("kind");
                let subject = (kind.subject.clone(), kind.about.clone());
                let p = particulars
                    .iter()
                    .position(|p| *p == subject)
                    .unwrap_or_else(|| {
                        particulars.push(subject);
                        particulars.len() - 1
                    });
                claims.push(json!({
                    "kind": kind.name,
                    "about": format!("p{}", p + 1),
                    "document": doc.label,
                    "quote": doc.units[at],
                    "said_by": "",
                    "fields": fields,
                }));
            }
        }
        let particulars: Vec<Value> = particulars
            .iter()
            .enumerate()
            .map(|(i, (of, name))| {
                json!({"ref": format!("p{}", i + 1), "type": of, "name": name,
                       "other_names": [], "fields": {}})
            })
            .collect();
        Ok(json!({"particulars": particulars, "claims": claims}))
    }
}

#[cfg(test)]
#[path = "window_verdicts_tests.rs"]
mod tests;
