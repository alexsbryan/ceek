// SPDX-License-Identifier: AGPL-3.0-or-later
//! RESOLVE's table reader (`totals` on a claim type, [`TotalsDecl`],
//! spec/ONTOLOGY.md 4.8): the structure of a table is code's, one judgement
//! is the model's.
//!
//! On each page a concept's `page` pattern matches and no claim of that
//! concept came from, code finds the tables: a header line of bare year
//! labels and the rows below it that end in as many figures. Flash is asked
//! one closed question per table: which numbered row is the concept's total,
//! or none. The answer is a row number, so the call asks for a few tokens and
//! reserves little. Code then writes one claim per column of that row, its
//! value the figure as printed, quoting the row, pinned to it, naming the
//! reader (`__read_by_table`); `period`'s column dating dates it, the sign,
//! scale and heading passes hold it as they hold the window reader's.
//!
//! A rollforward (`totals.balances`) is read the same way by column: code
//! finds the rows labelled with their own date ("Balance at December 31,
//! 2021"), Flash is asked which numbered column holds the concept, and code
//! writes that column's figure of each row, an instant dated by its label
//! (`dated_by` in `__read_by_table`, which `period`'s column dating leaves
//! alone; its snap still holds the date to the filing's calendar). Failing
//! input, named: the round 9 fresh reads (2026-11-29) left 16
//! StockholdersEquity, 13 AOCI, 10 retained-earnings, 12 goodwill and 23
//! unrecognized-tax-benefit cells on pages Flash read alone and stated none
//! of, many of them a rollforward's "Balance as of <date>" rows.
//!
//! Failing input, named: rung 8-SEC development, 2026-11-29: of the misses
//! left on four development sets, 56 deferred-tax, 33 current-federal and 31
//! unrecognized-tax-benefit cells sat in tax notes the window reader read empty
//! or skipped; told in prose which rows are totals, it stated components.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use futures::stream::{self, StreamExt};
use regex::Regex;
use serde_json::{json, Value};
use tracing::info;

use super::atoms::Entity;
use super::precision::{Precision, SourcePrecision};
use super::resolution_documents::{SectionDocuments, SourceDocument};
use super::resolution_periods::{header_columns, row_figure};
use super::resolution_rules::{source_pin, PIN_ATTRIBUTE};
use super::resolution_sources::{key_name, Participants};
use crate::enrichment::ontology::{OntologyPolicies, TypeIndex};
use crate::enrichment::pipeline::atlas::ClaimSketch;
use crate::enrichment::pipeline::document_read::{
    sketches_of, DocumentReadClaim, DocumentReadField, DocumentReadOutcome, DocumentReadStatus,
    SubjectScope, SOURCE_DOCUMENT_ATTRIBUTE,
};
use crate::enrichment::pipeline::types::ChatPrompt;
use crate::enrichment::pipeline::SectionExtraction;
use crate::InferenceFn;

/// How a table claim was read, on each.
pub const TABLE_ATTRIBUTE: &str = "__read_by_table";
const TABLE_PHASE: &str = "table_total";
const IN_FLIGHT: usize = 4;
/// The answer is `{"total": n}`: a few tokens. Sized so the relay's per-call
/// reservation is the question's, not a 64k-token answer's.
const ANSWER_TOKENS: u32 = 40;
const SYSTEM: &str = "You answer one question about one table with a row number, as JSON.";
const SYSTEM_COLUMN: &str =
    "You answer one question about one table with a column number, as JSON.";

/// What a question asks: which row of a table is the total, or which column
/// of a rollforward's balance rows holds the concept.
enum Ask {
    /// Which row is the total; `true`: which row is the opening balance.
    Row(Table, bool),
    Column(Balances),
}

/// One table code found: its header's years, its rows (label, figures as
/// printed, the row's text).
#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    pub years: Vec<i64>,
    /// Each column's header as `header_columns` reads it: its year, and the
    /// month and day when the header is dated.
    pub columns: Vec<(i64, Option<(i64, i64)>)>,
    pub rows: Vec<(String, Vec<String>, String)>,
    /// Its heading: the up to 8 lines above its header line, after the
    /// previous table's last row, and the header line itself.
    pub heading: String,
}

impl Table {
    /// The table's own text, its heading and its rows: what a concept's
    /// `page` pattern is matched against, not the rest of the page.
    pub fn scope(&self) -> String {
        let rows: Vec<&str> = self.rows.iter().map(|r| r.2.as_str()).collect();
        format!("{}\n{}", self.heading, rows.join("\n"))
    }
}

/// The tables of a page: each header line of bare year labels (no month in
/// it) and the rows below it ending in exactly as many figures, until a line
/// with letters and no figures follows two such rows... or the next header.
pub fn tables_of(text: &str) -> Vec<Table> {
    let mut out: Vec<Table> = Vec::new();
    let mut cur: Option<Table> = None;
    let mut section: Option<String> = None;
    let lines: Vec<&str> = text.lines().collect();
    let mut after = 0usize;
    for (i, line) in lines.iter().copied().enumerate() {
        let toks: Vec<&str> = line.split_whitespace().collect();
        if let Some(h) = header_columns(line) {
            let heading = lines[after.max(i.saturating_sub(8))..=i].join("\n");
            let years: Vec<i64> = h.iter().map(|c| c.0).collect();
            if let Some(t) = cur.take().filter(|t| t.rows.len() >= 2) {
                out.push(t);
            }
            cur = Some(Table {
                years,
                columns: h.clone(),
                rows: Vec::new(),
                heading,
            });
            after = i + 1;
            continue;
        }
        let Some(t) = cur.as_mut() else { continue };
        let mut joined: Vec<String> = Vec::new();
        for tok in &toks {
            if *tok == ")" {
                if let Some(l) = joined.last_mut() {
                    l.push(')');
                }
                continue;
            }
            if *tok != "$" {
                joined.push(tok.to_string());
            }
        }
        let mut run = joined.iter().rev().take_while(|x| row_figure(x)).count();
        // A label ending in a day of a month ("Unrecognized tax benefits –
        // January 1 $1,617 ..."): the day is the label's, not a column.
        if run == t.years.len() + 1 && joined.len() > run {
            let before = joined[joined.len() - run - 1].to_ascii_lowercase();
            let day = joined[joined.len() - run].parse::<u32>().ok();
            let before = before.trim_end_matches(['.', ',']);
            let months = [
                "january",
                "february",
                "march",
                "april",
                "may",
                "june",
                "july",
                "august",
                "september",
                "october",
                "november",
                "december",
            ];
            let month = months.iter().any(|m| {
                *m == before || (before.len() >= 3 && m.starts_with(before) && before.len() <= 4)
            });
            if day.is_some_and(|d| (1..=31).contains(&d)) && month {
                run -= 1;
            }
        }
        // A line of words alone inside a table heads the rows below it
        // ("Current:", "Deferred:"): it is part of their labels, so the reader
        // sees which "Federal" is which.
        if run == 0
            && !line.chars().any(|c| c.is_ascii_digit())
            && line.trim().len() <= 50
            && line.chars().any(char::is_alphabetic)
        {
            section = Some(line.trim().trim_end_matches(':').to_string());
            continue;
        }
        if run == t.years.len() && joined.len() > run {
            let own = joined[..joined.len() - run].join(" ");
            let label = match &section {
                Some(s) => format!("{s}: {own}"),
                None => own,
            };
            let figs = joined[joined.len() - run..].to_vec();
            t.rows.push((label, figs, line.trim().to_string()));
            after = i + 1;
        }
    }
    if let Some(t) = cur.filter(|t| t.rows.len() >= 2) {
        out.push(t);
    }
    out
}

/// The row number an answer names, or None for "none" or an unreadable one.
pub fn answer_row(answer: &str, rows: usize) -> Option<usize> {
    answer_number(answer, "total", rows)
}

/// The column number an answer names (`{"column": n}`), or None.
pub fn answer_column(answer: &str, columns: usize) -> Option<usize> {
    answer_number(answer, "column", columns)
}

fn answer_number(answer: &str, key: &str, most: usize) -> Option<usize> {
    let body = answer
        .trim()
        .trim_start_matches("```json")
        .trim_start_matches("```")
        .trim_end_matches("```")
        .trim();
    let v: Value = serde_json::from_str(body).ok()?;
    let n = v.get(key)?.as_u64()? as usize;
    (n >= 1 && n <= most).then_some(n - 1)
}

/// One rollforward code found: the lines above its first balance row (its
/// column headings among them), and its balance rows: (the row's own date,
/// YYYY-MM-DD; its label as printed; its figures as printed; the line).
#[derive(Debug, Clone, PartialEq)]
pub struct Balances {
    pub heading: String,
    pub rows: Vec<(String, String, Vec<String>, String)>,
}

/// A balance row's label and date: "Balance at December 31, 2021",
/// "Balances as of ...", "Balance, ...", then the figures. The date is parsed
/// before the figures are, since its day and year are digits too.
fn balance_row(line: &str) -> Option<(String, String, Vec<String>)> {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r"(?i)^\s*(balances?\s*(?:,|\bat\b|\bas\s+of\b)\s*(jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec)[a-z]*\.?\s+(\d{1,2}),?\s+(\d{4}))\b(.*)$")
            .expect("the balance row pattern compiles")
    });
    let c = re.captures(line)?;
    let month = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ]
    .iter()
    .position(|m| c[2].eq_ignore_ascii_case(m))?
        + 1;
    let day: u32 = c[3].parse().ok()?;
    let year: i64 = c[4].parse().ok()?;
    if !(1..=31).contains(&day) {
        return None;
    }
    let mut figs: Vec<String> = Vec::new();
    for tok in c[5].split_whitespace() {
        if tok == ")" {
            figs.last_mut()?.push(')');
            continue;
        }
        if tok != "$" {
            figs.push(tok.trim_start_matches('$').to_string());
        }
    }
    if figs.is_empty() || !figs.iter().all(|f| row_figure(f)) {
        return None;
    }
    Some((
        format!("{year:04}-{month:02}-{day:02}"),
        c[1].trim().to_string(),
        figs,
    ))
}

/// The rollforwards of a page: runs of dated balance rows ending in as many
/// figures, the rows of one run at most 40 lines apart and each dated after
/// the one before; a run of fewer than
/// two rows is no rollforward. Its heading is the up to 15 lines above its
/// first row (after the previous run), at most 1,200 characters.
pub fn balances_of(text: &str) -> Vec<Balances> {
    let lines: Vec<&str> = text.lines().collect();
    let mut runs: Vec<(usize, usize, Vec<(String, String, Vec<String>, String)>)> = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        let Some((date, label, figs)) = balance_row(l) else {
            continue;
        };
        let row = (date, label, figs, l.trim().to_string());
        match runs.last_mut() {
            // A rollforward's dates rise: a row dated on or before the last
            // one starts the next (American Water Works 2022 p114 prints the
            // unrecognized tax benefits' and then the interest's, both one
            // column wide, 20 lines apart).
            Some((_, last, rows))
                if rows[0].2.len() == row.2.len()
                    && i - *last <= 40
                    && rows.last().is_some_and(|r| r.0 < row.0) =>
            {
                rows.push(row);
                *last = i;
            }
            _ => runs.push((i, i, vec![row])),
        }
    }
    let mut out = Vec::new();
    let mut after = 0usize;
    for (first, last, rows) in runs {
        if rows.len() >= 2 {
            let from = after.max(first.saturating_sub(15));
            let heading = lines[from..first].join("\n");
            let skip = heading.chars().count().saturating_sub(1200);
            out.push(Balances {
                heading: heading.chars().skip(skip).collect(),
                rows,
            });
        }
        after = last + 1;
    }
    out
}

/// What the reader read.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TotalsReport {
    /// Kind → (tables asked, rows answered, claims written, answered none).
    pub kinds: BTreeMap<String, [usize; 4]>,
    /// Every question asked, and every page a concept's pattern matched but a
    /// claim already stated: one JSON object each, for `table_questions.jsonl`.
    pub trace: Vec<Value>,
}

impl TotalsReport {
    pub fn summary_lines(&self) -> Vec<String> {
        self.kinds
            .iter()
            .map(|(k, [a, r, c, n])| {
                format!("totals {k}: {a} table question(s), {r} answered with a row, {c} claim(s) written, {n} answered none")
            })
            .collect()
    }
}

struct Question<'a> {
    kind: String,
    concept: String,
    section: String,
    doc: &'a SourceDocument,
    ask: Ask,
    subject: &'a Entity,
    prompt: ChatPrompt,
}

/// Ask the table questions and return their claims by section.
#[allow(clippy::too_many_arguments)]
pub async fn total_sketches(
    policies: &OntologyPolicies,
    documents: Option<&SectionDocuments>,
    sections: &[SectionExtraction],
    participants: &Participants,
    projected: &[Entity],
    infer: &InferenceFn,
    reader: &(dyn Fn(&str, &str) -> Option<String> + Sync),
) -> Result<(BTreeMap<String, Vec<ClaimSketch>>, TotalsReport), String> {
    let mut out: BTreeMap<String, Vec<ClaimSketch>> = BTreeMap::new();
    let mut report = TotalsReport::default();
    let Some(documents) = documents else {
        return Ok((out, report));
    };
    let index = TypeIndex::from_policies(policies);
    let entity: HashMap<&str, &Entity> = projected.iter().map(|e| (e.id.as_str(), e)).collect();
    let mut questions: Vec<Question<'_>> = Vec::new();
    for t in &policies.shape.types {
        let Some(tot) = &t.totals else { continue };
        let Some(subject_type) = t.read_subject() else {
            continue;
        };
        // Which (document, concept) a claim already states: a claim RESOLVE's
        // admission keeps (every `admit` field holding a listed value, every
        // `required` field held, its value one figure). One it refuses states
        // nothing, so the table is still asked.
        let survives = |c: &ClaimSketch| {
            let held = |f: &str| {
                c.attributes
                    .get(f)
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
            };
            t.admit.iter().all(|(f, values)| {
                held(f).is_some_and(|v| values.iter().any(|a| a.eq_ignore_ascii_case(v)))
            }) && t.required.iter().all(|f| held(f).is_some())
                && held(&tot.value).is_some_and(|v| {
                    let v = v.trim_start_matches('$').trim();
                    !v.contains(char::is_whitespace) && row_figure(v)
                })
        };
        let mut stated: BTreeSet<(String, String)> = BTreeSet::new();
        for s in sections {
            for c in s
                .claims
                .iter()
                .filter(|c| c.claim_kind.as_deref() == Some(t.name.as_str()))
                .filter(|c| survives(c))
            {
                if let (Some(d), Some(v)) = (
                    c.attributes
                        .get(SOURCE_DOCUMENT_ATTRIBUTE)
                        .and_then(Value::as_str),
                    c.attributes.get(&tot.by).and_then(Value::as_str),
                ) {
                    stated.insert((d.to_string(), v.to_string()));
                }
            }
        }
        let pages: Vec<(String, Regex)> = tot
            .concepts
            .iter()
            .map(|(c, d)| {
                Regex::new(&d.page)
                    .map(|r| (c.clone(), r))
                    .map_err(|e| format!("totals {c}: {e}"))
            })
            .collect::<Result<_, _>>()?;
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
                let tables = tables_of(&text);
                let rollforwards = if tot.balances.is_empty() {
                    Vec::new()
                } else {
                    balances_of(&text)
                };
                if tables.is_empty() && rollforwards.is_empty() {
                    continue;
                }
                for (concept, re) in &pages {
                    // The concept's pattern must match a table's own heading and
                    // rows, not words elsewhere on its page (devm9: 3M 2019's
                    // unrecognized-tax-benefit table asked as AOCI).
                    if !tables.iter().any(|t| re.is_match(&t.scope())) {
                        continue;
                    }
                    if stated.contains(&(doc.key().to_string(), concept.clone())) {
                        report.trace.push(json!({ "document": doc.key(), "concept": concept, "skipped": "a claim RESOLVE admits states it on this page" }));
                        continue;
                    }
                    let c = &tot.concepts[concept];
                    let what = &c.description;
                    let pattern = |p: Option<&str>, key: &str| {
                        p.map(Regex::new)
                            .transpose()
                            .map_err(|e| format!("totals {concept} {key}: {e}"))
                    };
                    // The total's row, and, where `opening` is declared, the
                    // opening balance's row: a rollforward's first row is a
                    // figure of its own, the balance a year earlier.
                    let mut asks = vec![(false, pattern(c.rows.as_deref(), "rows")?)];
                    if let Some(o) = pattern(c.opening.as_deref(), "opening")? {
                        asks.push((true, Some(o)));
                    }
                    for full in tables.iter().filter(|t| re.is_match(&t.scope())) {
                        for (opening, offered) in &asks {
                            // Only rows the pattern names are offered: which rows
                            // can be the answer is structure, code's.
                            let table = Table {
                                years: full.years.clone(),
                                columns: full.columns.clone(),
                                heading: full.heading.clone(),
                                rows: full
                                    .rows
                                    .iter()
                                    .filter(|r| {
                                        offered.as_ref().map_or(true, |re| re.is_match(&r.0))
                                    })
                                    .cloned()
                                    .collect(),
                            };
                            if table.rows.is_empty() {
                                continue;
                            }
                            let rows: Vec<String> = table
                                .rows
                                .iter()
                                .enumerate()
                                .map(|(i, (label, figs, _))| {
                                    format!("[{}] {label} | {}", i + 1, figs.join(" | "))
                                })
                                .collect();
                            let years = table
                                .years
                                .iter()
                                .map(|y| y.to_string())
                                .collect::<Vec<_>>()
                                .join(" ");
                            let user = if *opening {
                                format!(
                                    "The table, its columns headed {years}:\n{}\n\nWhich numbered row is the opening balance of {what}: the balance at the beginning of each column's year? Only that balance itself; a closing balance or a change in it is not. Answer JSON only: {{\"total\": <row number>}} or {{\"total\": null}}.",
                                    rows.join("\n")
                                )
                            } else {
                                format!(
                                    "The table, its columns headed {years}:\n{}\n\nWhich numbered row is {what}? Only a row that is that total itself, for the company as a whole; a component of it (one jurisdiction, one kind) is not. Answer JSON only: {{\"total\": <row number>}} or {{\"total\": null}}.",
                                    rows.join("\n")
                                )
                            };
                            let prompt = ChatPrompt::new(SYSTEM, user)
                                .with_phase_id(TABLE_PHASE)
                                .with_max_output_tokens(ANSWER_TOKENS)
                                .with_temperature(0.0);
                            questions.push(Question {
                                kind: t.name.clone(),
                                concept: concept.clone(),
                                section: section.clone(),
                                doc,
                                ask: Ask::Row(table, *opening),
                                subject,
                                prompt,
                            });
                        }
                    }
                }
                for (concept, b) in &tot.balances {
                    let re = Regex::new(&b.page)
                        .map_err(|e| format!("totals balances {concept}: {e}"))?;
                    // As a table's: the rollforward's own heading and rows.
                    let scope = |r: &Balances| {
                        let rows: Vec<&str> = r.rows.iter().map(|x| x.3.as_str()).collect();
                        format!("{}\n{}", r.heading, rows.join("\n"))
                    };
                    if !rollforwards.iter().any(|r| re.is_match(&scope(r))) {
                        continue;
                    }
                    if stated.contains(&(doc.key().to_string(), concept.clone())) {
                        report.trace.push(json!({ "document": doc.key(), "concept": concept, "skipped": "a claim RESOLVE admits states it on this page" }));
                        continue;
                    }
                    for roll in rollforwards.iter().filter(|r| re.is_match(&scope(r))) {
                        let rows: Vec<String> = roll
                            .rows
                            .iter()
                            .map(|(_, label, figs, _)| {
                                let cols: Vec<String> = figs
                                    .iter()
                                    .enumerate()
                                    .map(|(i, f)| format!("[{}] {f}", i + 1))
                                    .collect();
                                format!("{label} | {}", cols.join(" | "))
                            })
                            .collect();
                        let user = format!(
                            "A rollforward on a page of a filing. The lines above its first balance row, its column headings among them:\n{}\n\nIts balance rows, each figure numbered by its column:\n{}\n\nWhich numbered column holds {}? Only a column that is that figure itself; a column of shares, of another component, or of noncontrolling interests is not. Answer JSON only: {{\"column\": <column number>}} or {{\"column\": null}}.",
                            roll.heading,
                            rows.join("\n"),
                            b.description
                        );
                        let prompt = ChatPrompt::new(SYSTEM_COLUMN, user)
                            .with_phase_id(TABLE_PHASE)
                            .with_max_output_tokens(ANSWER_TOKENS)
                            .with_temperature(0.0);
                        questions.push(Question {
                            kind: t.name.clone(),
                            concept: concept.clone(),
                            section: section.clone(),
                            doc,
                            ask: Ask::Column(roll.clone()),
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
            "the table reader could not ask question {} of {} ({e}); every answer given is recorded, so a resolve run again asks only the rest",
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
        let asked = match &q.ask {
            Ask::Row(_, false) => "total row",
            Ask::Row(_, true) => "opening row",
            Ask::Column(_) => "column",
        };
        let mut entry = json!({ "document": q.doc.key(), "concept": q.concept, "ask": asked, "question": q.prompt.user, "answer": text });
        let decl = policies
            .type_decl(&q.kind)
            .ok_or("a totals kind is undeclared")?;
        let tot = decl
            .totals
            .as_ref()
            .ok_or("a totals kind declares no totals")?;
        // Each figure the answer names: (figure, end, unit, span, its line).
        // A row's figures take the cover's end, provisional (`period`'s
        // columns date each); a balance row's figure its label's own date.
        let (items, answer, dated_by_label): (
            Vec<(String, String, String, String, String, Option<Value>)>,
            usize,
            bool,
        ) = match &q.ask {
            Ask::Row(table, _) => {
                let Some(row) = answer_row(&text, table.rows.len()) else {
                    tally[3] += 1;
                    entry["claims"] = json!(0);
                    report.trace.push(entry);
                    continue;
                };
                let c = &tot.concepts[&q.concept];
                let cover = ["period_end"]
                    .iter()
                    .find_map(|f| q.doc.metadata().get(*f).and_then(Value::as_str))
                    .unwrap_or_default()
                    .to_string();
                let (_, figs, line) = &table.rows[row];
                // Each figure's own column header, which `period` dates it by.
                let items = figs
                    .iter()
                    .enumerate()
                    .map(|(j, f)| {
                        let header = table.columns.get(j).map(|(y, md)| match md {
                            Some((m, d)) => json!([y, m, d]),
                            None => json!([y]),
                        });
                        (
                            f.clone(),
                            cover.clone(),
                            c.unit.clone(),
                            c.span.clone(),
                            line.clone(),
                            header,
                        )
                    })
                    .collect();
                (items, row, false)
            }
            Ask::Column(roll) => {
                let width = roll.rows.first().map_or(0, |r| r.2.len());
                let Some(col) = answer_column(&text, width) else {
                    tally[3] += 1;
                    entry["claims"] = json!(0);
                    report.trace.push(entry);
                    continue;
                };
                let b = &tot.balances[&q.concept];
                let items = roll
                    .rows
                    .iter()
                    .map(|(date, _, figs, line)| {
                        (
                            figs[col].clone(),
                            date.clone(),
                            b.unit.clone(),
                            "instant".to_string(),
                            line.clone(),
                            None,
                        )
                    })
                    .collect();
                (items, col, true)
            }
        };
        tally[1] += 1;
        let key = crate::enrichment::asker::chat_key(&q.prompt, None);
        let model = reader(&key, &text);
        let by = SourcePrecision::new("table_reader", Precision::Unmeasured);
        let resolved = decl.resolved_fields();
        let unread: Vec<String> =
            crate::enrichment::pipeline::document_read::statement_attributes(&index, decl)
                .into_iter()
                .filter(|a| a.derived.is_none() && !resolved.contains(&a.name.as_str()))
                .map(|a| a.name.clone())
                .collect();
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
        let mut read = json!({ "question": key, "reader": model.clone().map(Value::String).unwrap_or(Value::String("not recorded".into())), "concept": q.concept });
        if dated_by_label {
            read["column"] = json!(answer + 1);
            read["dated_by"] = json!("its row's label");
        } else {
            read["row"] = json!(answer + 1);
        }
        if matches!(q.ask, Ask::Row(_, true)) {
            // `period` dates it a year before its column (`opening`).
            read["opening"] = json!(true);
        }
        let written_before = tally[2];
        for (fig, end, unit, span, line, header) in items {
            let mut read = read.clone();
            if let Some(h) = header {
                read["header"] = h;
            }
            if matches!(fig.as_str(), "—" | "–" | "-") {
                continue;
            }
            let supported = |v: &str| DocumentReadField::Supported {
                value: Value::String(v.to_string()),
                evidence: line.clone(),
                by: Some(by.clone()),
            };
            let mut fields: BTreeMap<String, DocumentReadField> = BTreeMap::new();
            fields.insert(tot.by.clone(), supported(&q.concept));
            fields.insert(tot.value.clone(), supported(&fig));
            fields.insert(tot.unit.clone(), supported(&unit));
            fields.insert(tot.span.clone(), supported(&span));
            fields.insert(tot.end.clone(), supported(&end));
            for a in &unread {
                fields
                    .entry(a.clone())
                    .or_insert(DocumentReadField::Unknown {
                        reason: "the table reader does not read it".into(),
                    });
            }
            let claim = DocumentReadClaim {
                kind: q.kind.clone(),
                content: line.clone(),
                subject_type: decl.read_subject().unwrap_or_default().to_string(),
                subject_local_ref: format!("table:{}", q.subject.id.as_str()),
                subject_name: q.subject.canonical_name.clone(),
                speaker: None,
                grade: None,
                evidence: line.clone(),
                fields,
                subject_fields: subject_fields.clone(),
                other_names: BTreeMap::new(),
            };
            let outcome = DocumentReadOutcome {
                document_id: q.doc.key().to_string(),
                status: DocumentReadStatus::Read,
                reason: None,
                claims: vec![claim],
                refused: Vec::new(),
                particulars: Vec::new(),
            };
            match sketches_of(&[outcome], SubjectScope::Document, policies) {
                Ok(mut sketches) => {
                    let pinned = source_pin(q.doc, &line);
                    for s in &mut sketches {
                        s.attributes.insert(TABLE_ATTRIBUTE.into(), read.clone());
                        if let Some(p) = &pinned {
                            s.attributes.insert(PIN_ATTRIBUTE.into(), p.clone());
                        }
                    }
                    tally[2] += sketches.len();
                    out.entry(q.section.clone()).or_default().extend(sketches);
                }
                Err(e) => {
                    tracing::warn!(document = %q.doc.key(), error = %e, "atlas/totals: a row's claims did not project");
                }
            }
        }
        entry["claims"] = json!(tally[2] - written_before);
        report.trace.push(entry);
    }
    for (k, t) in &report.kinds {
        info!(
            kind = k,
            asked = t[0],
            rows = t[1],
            claims = t[2],
            none = t[3],
            "atlas/totals: read"
        );
    }
    Ok((out, report))
}

#[cfg(test)]
#[path = "resolution_totals_tests.rs"]
mod tests;
