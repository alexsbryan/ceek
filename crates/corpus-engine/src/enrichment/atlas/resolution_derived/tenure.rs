// SPDX-License-Identifier: AGPL-3.0-or-later
//! A table of terms as the build reads it (`ontology::tenure::TenureDecl`,
//! spec/ONTOLOGY.md §4.3), and its first use, law T1: a reading whose words
//! are one of a title's forms ("THE CHIEF JUSTICE") holds the one holder of
//! that title on its paper's own date, and nothing else. No date, no row, or
//! two holders is refused with its reason; nothing is minted. The bench, the
//! second use, is `bench.rs`.
//!
//! A paper's dates are its declared field's and, when the declaration gives
//! a `stated` form, each date its text states in it. The court floor needs
//! both: the documents' `date` field is not the decision date for 15 of the
//! 60 cases (floor-p3-v1, compared with each report's "Decided" line), and
//! for 1971-009 (field 1972-01-10, decided 1971-11-15) it puts Powell and
//! Rehnquist, sworn 1972-01-07, on a bench they never sat. Every date counts,
//! so a disagreement that changes the answer is refused, never chosen.

use std::collections::{BTreeMap, BTreeSet};

use chrono::NaiveDate;
use regex::Regex;
use sha2::{Digest, Sha256};

use super::lookups::{by_identity, receipt, By, Lookup};
use super::Graph;
use crate::enrichment::atlas::resolution_documents::{read_stamp, SourceDocument};
use crate::enrichment::atlas::resolution_tables::table_path;
use crate::enrichment::ontology::{DocumentStamp, OntologyPolicies, TypeIndex};
use crate::enrichment::reconciliation::identity_signals::fold_identity_value;
use understanding_vocab::ontology::tenure::TenureDecl;

/// One row of the table: a term.
#[derive(Debug, Clone)]
pub(super) struct Term {
    /// The row's number, counted from 1 with the header not counted (as a
    /// table source's rows are, `resolution_tables::TABLE_SOURCE_ATTRIBUTE`).
    pub row: usize,
    /// The holder's identity value, folded; `None` for an empty cell.
    pub holder: Option<String>,
    pub role: String,
    pub from: NaiveDate,
    /// The last day held, `None` for `present`.
    pub to: Option<NaiveDate>,
}

impl Term {
    /// Held on `d`: from the first day through the last, both counted. The
    /// Court's "Date Service Terminated" is the last day a justice served:
    /// Reed's is 1957-02-25, the day 1956-047 was decided, and he sat in it
    /// (rung 10, EVIDENCE_LEDGER row 10). On a day one term ends and the next
    /// begins, both hold, and a title held by both is refused (T1).
    pub fn holds_on(&self, d: NaiveDate) -> bool {
        self.from <= d && self.to.is_none_or(|to| d <= to)
    }
}

/// A date a paper has, and what gave it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct PaperDate {
    pub date: NaiveDate,
    /// `field <name>` or `stated "<words>"`.
    pub by: String,
}

/// A tenure declaration with its table read and checked.
pub(super) struct Table {
    pub decl: TenureDecl,
    /// Where it was read.
    pub path: String,
    pub sha256: String,
    pub terms: Vec<Term>,
    stated: Option<Regex>,
    /// Folded form → the role it names.
    forms: BTreeMap<String, String>,
}

fn day(raw: &str) -> Option<NaiveDate> {
    let s = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let s = s.trim().trim_end_matches(['.', ',']);
    NaiveDate::parse_from_str(s.get(..10).unwrap_or(s), "%Y-%m-%d")
        .ok()
        .or_else(|| NaiveDate::parse_from_str(s, "%B %d, %Y").ok())
}

/// Read every declared table, refusing one that is missing, hashes otherwise
/// than declared, or has a row whose dates do not read.
pub(super) fn load(policies: &OntologyPolicies) -> Result<Vec<Table>, String> {
    policies
        .derivation
        .tenures
        .iter()
        .map(|decl| {
            let declared = decl.table.found.as_deref().unwrap_or(&decl.table.path);
            let path = table_path(declared, None)
                .map_err(|e| format!("tenure table: {e} (the build reads it beside the recipe)"))?;
            let shown = path.display().to_string();
            let bytes = std::fs::read(&path).map_err(|e| format!("tenure table {shown}: {e}"))?;
            let sha256 = format!("{:x}", Sha256::digest(&bytes));
            if sha256 != decl.table.sha256 {
                return Err(format!(
                    "tenure table {shown} hashes to {sha256}; the recipe pins {}",
                    decl.table.sha256
                ));
            }
            let rows =
                crate::records::rows_of(&path).map_err(|e| format!("tenure table {shown}: {e}"))?;
            let mut terms = Vec::new();
            for (n, r) in rows.iter().enumerate() {
                let cell = |c: &str| r.get(c).map(String::as_str).unwrap_or("");
                let bad = |c: &str| {
                    format!(
                        "tenure table {shown} row {}: `{c}` = {:?} is no date",
                        n + 1,
                        cell(c)
                    )
                };
                let to = match cell(&decl.to) {
                    "present" => None,
                    v => Some(day(v).ok_or_else(|| bad(&decl.to))?),
                };
                terms.push(Term {
                    row: n + 1,
                    holder: fold_identity_value(cell(&decl.holder_key)),
                    role: cell(&decl.role).to_string(),
                    from: day(cell(&decl.from)).ok_or_else(|| bad(&decl.from))?,
                    to,
                });
            }
            let stated = decl
                .stated
                .as_deref()
                .map(Regex::new)
                .transpose()
                .map_err(|e| format!("tenure `stated`: {e}"))?;
            let forms = decl
                .titles
                .iter()
                .flat_map(|t| {
                    t.forms
                        .iter()
                        .filter_map(|f| fold_identity_value(f))
                        .map(|f| (f, t.role.clone()))
                })
                .collect();
            Ok(Table {
                decl: decl.clone(),
                path: shown,
                sha256,
                terms,
                stated,
                forms,
            })
        })
        .collect()
}

impl Table {
    /// The table as a receipt cites it, with one row.
    pub fn cite(&self, row: usize) -> serde_json::Value {
        serde_json::json!({ "file": self.decl.table.path, "sha256": self.sha256, "row": row })
    }

    /// Every date `doc` has: its field's, and each its text states. Empty
    /// with the reasons when it has none.
    pub fn dates_of(&self, doc: &SourceDocument) -> Result<BTreeSet<PaperDate>, String> {
        let mut out = BTreeSet::new();
        let mut why = Vec::new();
        match read_stamp(&doc.fields, DocumentStamp::Date, &self.decl.date)
            .and_then(|d| day(&d).ok_or_else(|| format!("`{}` = {d:?} is no day", self.decl.date)))
        {
            Ok(date) => {
                out.insert(PaperDate {
                    date,
                    by: format!("field `{}`", self.decl.date),
                });
            }
            Err(e) => why.push(e),
        }
        if let Some(re) = &self.stated {
            let text = doc
                .stored_text()
                .map(str::to_string)
                .unwrap_or_else(|| doc.raw_body());
            let mut any = false;
            for m in re.captures_iter(&text) {
                let Some(words) = m.name("date").map(|g| g.as_str()) else {
                    continue;
                };
                any = true;
                match day(words) {
                    Some(date) => {
                        out.insert(PaperDate {
                            date,
                            by: format!(
                                "stated {:?}",
                                words.split_whitespace().collect::<Vec<_>>().join(" ")
                            ),
                        });
                    }
                    None => why.push(format!("the stated date {words:?} is no day")),
                }
            }
            if !any {
                why.push("its text states no date in the `stated` form".into());
            }
        }
        if out.is_empty() {
            return Err(why.join("; "));
        }
        Ok(out)
    }

    /// The terms holding on `d` with a holder.
    pub fn sitting(&self, d: NaiveDate) -> impl Iterator<Item = &Term> {
        self.terms.iter().filter(move |t| t.holds_on(d))
    }

    /// Whether on `d` one term ends and another begins: both hold that day,
    /// and the table does not say who sat on a paper of that day.
    pub fn turnover(&self, d: NaiveDate) -> bool {
        turnover_in(&self.terms, d)
    }
}

/// The one record of `of` whose identity value folds to `holder`, or why not.
pub(super) fn holder_record(
    entities: &[crate::enrichment::atlas::atoms::Entity],
    index: &TypeIndex<'_>,
    of: &str,
    holder: &str,
) -> Result<usize, String> {
    holder_lookup(entities, index, of, holder).0
}

/// [`holder_record`], with the receipt of the lookup it rests on: every
/// record whose identity value folds to `holder` (`lookups`).
pub(super) fn holder_lookup(
    entities: &[crate::enrichment::atlas::atoms::Entity],
    index: &TypeIndex<'_>,
    of: &str,
    holder: &str,
) -> (Result<usize, String>, Lookup) {
    let found = by_identity(entities, index, of, holder);
    let seen = receipt(entities, of, By::Identity, holder, found.iter().copied());
    (one_holder(&found, of, holder), seen)
}

fn one_holder(found: &[usize], of: &str, holder: &str) -> Result<usize, String> {
    match found {
        [one] => Ok(*one),
        [] => Err(format!("the table's holder {holder:?} is no `{of}` record")),
        many => Err(format!(
            "{} `{of}` records have the table's holder {holder:?}",
            many.len()
        )),
    }
}

/// Law T1. `None` when `want` (folded) is no title form of a table whose
/// holders are `of`; else the record of the one holder of that title on
/// `doc`'s dates, or why there is none.
pub(super) fn title_holder(
    graph: &Graph<'_>,
    doc: &str,
    of: &str,
    want: &str,
    seen: &mut Vec<Lookup>,
) -> Option<Result<usize, String>> {
    let (table, role) = graph.tenures.iter().find_map(|t| {
        let holds = t.decl.holder == of || graph.index.is_a(of, &t.decl.holder);
        holds.then(|| t.forms.get(want).map(|r| (t, r)))?
    })?;
    Some((|| {
        let paper = graph
            .docs
            .get(doc)
            .ok_or_else(|| format!("the paper {doc} is in no section"))?;
        let dates = table.dates_of(paper).map_err(|why| {
            format!("the title `{role}` names no one: the paper has no date ({why})")
        })?;
        let mut holders: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
        for d in &dates {
            let on: Vec<&Term> = table
                .sitting(d.date)
                .filter(|t| t.role == *role && t.holder.is_some())
                .collect();
            if on.is_empty() {
                return Err(format!(
                    "the title `{role}` names no one: no row of {} holds it on {} ({})",
                    table.decl.table.path, d.date, d.by
                ));
            }
            for t in on {
                holders
                    .entry(t.holder.as_deref().unwrap())
                    .or_default()
                    .insert(format!("{} ({}, row {})", d.date, d.by, t.row));
            }
        }
        match holders.len() {
            1 => {
                let holder = *holders.keys().next().unwrap();
                let (found, lookup) = holder_lookup(graph.entities, graph.index, of, holder);
                seen.push(lookup);
                found
            }
            n => Err(format!(
                "the title `{role}` names {n} holders on the paper's dates: {}",
                holders
                    .iter()
                    .map(|(h, on)| format!(
                        "{h} on {}",
                        on.iter().cloned().collect::<Vec<_>>().join(", ")
                    ))
                    .collect::<Vec<_>>()
                    .join("; ")
            )),
        }
    })())
}

/// Whether among `terms` one ends on `d` and another begins on `d`.
fn turnover_in(terms: &[Term], d: NaiveDate) -> bool {
    let held: Vec<&Term> = terms.iter().filter(|t| t.holds_on(d)).collect();
    held.iter().any(|t| t.to == Some(d)) && held.iter().any(|t| t.from == d)
}

#[cfg(test)]
mod term_tests {
    use super::*;

    /// A term holds on its last day and not after it: the Court's "Date
    /// Service Terminated" is a day served (Reed, 1957-02-25, sat in 1956-047).
    #[test]
    fn a_term_holds_on_its_last_day() {
        let d = |s| NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        let t = Term {
            row: 1,
            holder: Some("reed".into()),
            role: "Associate Justice".into(),
            from: d("1938-01-31"),
            to: Some(d("1957-02-25")),
        };
        assert!(t.holds_on(d("1957-02-25")), "the last day is served");
        assert!(!t.holds_on(d("1957-02-26")));
        assert!(t.holds_on(d("1938-01-31")) && !t.holds_on(d("1938-01-30")));
    }

    /// On a day one term ends and another begins, both hold, and the day is a
    /// turnover: Warren's service ended and Burger was sworn on 1969-06-23.
    #[test]
    fn a_day_one_term_ends_and_another_begins_is_a_turnover() {
        fn d(s: &str) -> NaiveDate {
            NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
        }
        fn term(h: &str, from: &str, to: &str) -> Term {
            Term {
                row: 1,
                holder: Some(h.into()),
                role: "Chief Justice".into(),
                from: d(from),
                to: Some(d(to)),
            }
        }
        let terms = [
            term("warren", "1953-10-05", "1969-06-23"),
            term("burger", "1969-06-23", "1986-09-26"),
        ];
        assert!(turnover_in(&terms, d("1969-06-23")));
        assert!(!turnover_in(&terms, d("1969-06-22")));
        assert!(!turnover_in(&terms, d("1969-06-24")));
    }
}
