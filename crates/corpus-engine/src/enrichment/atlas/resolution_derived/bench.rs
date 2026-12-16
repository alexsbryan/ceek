// SPDX-License-Identifier: AGPL-3.0-or-later
//! The bench as a closed world (spec/ONTOLOGY.md §4.3, laws T2-T5). The
//! holders a table of terms seats on a subject's date (a case's), less each
//! one a statement of the subject says took no part, are its members. A
//! member's side is stated, when a statement of the subject gives it, or
//! derived: the opinion of the Court speaks for every member no paper notes
//! otherwise, so the side it gives is that member's, but only when a reader
//! judged every document naming the subject ("searched, not found", promise
//! 4's reasoning, `ceek-enrich` `coverage.rs`) and no statement read could be
//! the one that says otherwise (E2: an unknown is no negative). A derived side
//! is written as a statement of the claim kind, marked derived, its pin its
//! receipt set (the statements of the opinion of the Court it rests on), so
//! a query through the member and the subject returns it beside the stated
//! ones. Each subject's line on `derived_decisions.jsonl`
//! is the receipt: the rows, the dates, the statements and the coverage.
//! A derived side's own receipt also names every text it rests on, with the
//! sha256 each had (`rests_on`): the opinion of the Court's document and every
//! document searched for a statement otherwise. Its pin holds only the first,
//! and "searched, not found" rests on the rest; [`rests_on_now`] judges them
//! against the texts a store holds now (promise 5, `ceek-enrich invalidated`).
//! It names, too, the lookup each seat's record rests on (`lookups`: the
//! table's holder by identity value, and the records it matched), which
//! `lookups::lookups_now` judges against the records now.
//! Nothing here asks a model.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use tracing::info;

use super::outcome::{BenchMember, DerivedBenchAudit};
use super::tenure::{holder_lookup, holder_record, load, Table};
use super::{DeriveStage, DerivedOutcome, DerivedReport, DerivedTally, DerivedValue};
use crate::enrichment::atlas::atoms::{AtomId, Claim};
use crate::enrichment::atlas::precision::{Precision, SourcePrecision};
use crate::enrichment::atlas::resolution_attest::{verdict_class, ReadScope};
use crate::enrichment::atlas::resolution_documents::SourceDocument;
use crate::enrichment::atlas::resolution_documents::{locate, SectionDocuments};
use crate::enrichment::atlas::resolution_records::BuildAtoms;
use crate::enrichment::atlas::resolution_rules::{PIN_ATTRIBUTE, RECEIPTS_PIN_KEY, RULE_ATTRIBUTE};
use crate::enrichment::ontology::{OntologyPolicies, OntologyTypeDecl, TypeIndex};
use understanding_vocab::ontology::tenure::{BenchDecl, BENCH, BENCH_DERIVED_ATTRIBUTE};

/// A statement as a receipt quotes it.
fn quoted(c: &Claim, doc: Option<&str>, read: &[(&str, Option<&str>)]) -> Value {
    let mut v = json!({
        "claim": c.id.as_str(),
        "quote": c.quotable_excerpt.as_deref().unwrap_or(&c.content),
        "document": doc,
    });
    for (field, value) in read {
        v[*field] = json!(value);
    }
    v
}

fn text<'c>(c: &'c Claim, field: &str) -> Option<&'c str> {
    c.attributes.get(field).and_then(Value::as_str)
}

/// Where the rules of a bench's rule-only statement kinds read the papers
/// naming one subject (spec/ONTOLOGY.md 4.3 T3, as 4.4 gives it).
struct RulesSearch {
    kinds: Vec<String>,
    /// Papers every rule-only kind admitting them had a rule read.
    read: Vec<String>,
    /// Papers none of those kinds admits: no statement of them comes from
    /// there (RESOLVE refuses one), so nothing is left unsearched.
    not_admitted: Vec<String>,
    /// (paper, kind, why) where a kind admits the paper and no rule of it
    /// could read the text.
    not_read: Vec<(String, String, &'static str)>,
}

impl RulesSearch {
    fn receipt(&self) -> Value {
        json!({
            "kinds": self.kinds,
            "read": self.read,
            "not_admitted": self.not_admitted,
            "not_read": self
                .not_read
                .iter()
                .map(|(d, k, why)| json!({ "document": d, "kind": k, "why": why }))
                .collect::<Vec<_>>(),
        })
    }
}

/// Which papers the rules of `kinds` read: `None` when no statement kind is
/// read only by its rules.
fn searched_by_rules(
    papers: &[(String, bool)],
    docs: &std::collections::HashMap<&str, &SourceDocument>,
    kinds: &[&OntologyTypeDecl],
) -> Option<RulesSearch> {
    if kinds.is_empty() {
        return None;
    }
    let mut out = RulesSearch {
        kinds: kinds.iter().map(|k| k.name.clone()).collect(),
        read: Vec::new(),
        not_admitted: Vec::new(),
        not_read: Vec::new(),
    };
    for (d, _) in papers {
        let Some(doc) = docs.get(d.as_str()) else {
            for k in kinds {
                out.not_read
                    .push((d.clone(), k.name.clone(), "its text is not loaded"));
            }
            continue;
        };
        let admitting: Vec<&&OntologyTypeDecl> = kinds
            .iter()
            .filter(|k| k.documents.admits(doc.metadata()))
            .collect();
        if admitting.is_empty() {
            out.not_admitted.push(d.clone());
            continue;
        }
        let empty = doc.raw_body().trim().is_empty();
        let mut read = true;
        for k in admitting {
            let why = if empty {
                Some("its text is empty")
            } else if !k.rules.iter().any(|r| r.documents.admits(doc.metadata())) {
                Some("no rule of the kind reads it")
            } else {
                None
            };
            if let Some(why) = why {
                read = false;
                out.not_read.push((d.clone(), k.name.clone(), why));
            }
        }
        if read {
            out.read.push(d.clone());
        }
    }
    Some(out)
}

/// One subject's bench, decided before anything is written.
struct Seated {
    record: String,
    outcome: DerivedOutcome,
    audit: DerivedBenchAudit,
    derived: Vec<Claim>,
}

/// Derive the bench of every subject of every declared bench: write each
/// derived side as a statement and tell `sink` each subject's receipt. Run
/// after RESOLVE and the reference derive, over the records and references
/// they made; `scope` is the reader coverage `__read_coverage` is stamped
/// from.
pub fn derive_benches(
    atoms: &mut BuildAtoms<'_>,
    documents: &SectionDocuments,
    scope: &ReadScope<'_>,
    policies: &OntologyPolicies,
    sink: &mut (dyn FnMut(&DerivedValue) + Send),
) -> Result<DerivedReport, String> {
    let mut report = DerivedReport::new();
    let tables = load(policies)?;
    let index = TypeIndex::from_policies(policies);
    for table in &tables {
        let Some(bench) = &table.decl.bench else {
            continue;
        };
        let seated = seat(atoms, documents, scope, &index, table, bench);
        let mut tally = DerivedTally::default();
        for s in seated {
            atoms.claims.extend(s.derived);
            tally.atoms += 1;
            *tally.outcomes.entry(s.outcome.label()).or_default() += 1;
            sink(&DerivedValue {
                stage: DeriveStage::AfterResolve,
                type_name: bench.subject.clone(),
                attribute: BENCH.into(),
                atom: s.record,
                derived: BENCH.into(),
                outcome: s.outcome,
                excluded: Vec::new(),
                unresolved: Vec::new(),
                unjudged: Vec::new(),
                replaced: None,
                protocol: None,
                eliminate: None,
                bench: Some(s.audit),
                by: SourcePrecision::new(format!("derived:{BENCH}"), Precision::Unmeasured),
            });
        }
        info!(subject = %bench.subject, subjects = tally.atoms, outcomes = ?tally.outcomes, "atlas/derive: benches seated");
        report.insert(format!("{}.{BENCH}", bench.subject), tally);
    }
    Ok(report)
}

fn seat(
    atoms: &BuildAtoms<'_>,
    documents: &SectionDocuments,
    scope: &ReadScope<'_>,
    index: &TypeIndex<'_>,
    table: &Table,
    bench: &BenchDecl,
) -> Vec<Seated> {
    let docs = documents.by_key();
    let holder = table.decl.holder.as_str();
    let claim_doc: Vec<Option<String>> = atoms
        .claims
        .iter()
        .map(|c| locate(c, documents).ok().map(|d| d.key().to_string()))
        .collect();
    let mut about: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (j, c) in atoms.claims.iter().enumerate() {
        if let Some(s) = &c.subject {
            about.entry(s.as_str()).or_default().push(j);
        }
    }
    // By claim id, never the order RESOLVE left them in (law T5): which
    // statement of the Court a derived side cites, and every list a receipt
    // keeps, are the same for the same statements.
    for js in about.values_mut() {
        js.sort_by(|a, b| {
            atoms.claims[*a]
                .id
                .as_str()
                .cmp(atoms.claims[*b].id.as_str())
        });
    }
    // Where each rule-read statement of the side's kind stands: its pinned
    // span in its document's text, and its side.
    let mut rule_spans: BTreeMap<(String, String), Vec<Span>> = BTreeMap::new();
    for c in atoms.claims.iter().filter(|c| {
        c.claim_kind.as_deref() == Some(bench.claim_kind.as_str())
            && c.attributes.contains_key(RULE_ATTRIBUTE)
    }) {
        if let Some((key, start, end)) = pinned(c) {
            rule_spans.entry(key).or_default().push(Span {
                start,
                end,
                side: text(c, &bench.side).map(str::to_string),
                claim: c.id.as_str().to_string(),
            });
        }
    }
    // Every record the table holds a term for.
    let holders: BTreeSet<String> = table
        .terms
        .iter()
        .filter_map(|t| t.holder.as_deref())
        .filter_map(|h| holder_record(atoms.entities, index, holder, h).ok())
        .map(|i| atoms.entities[i].id.as_str().to_string())
        .collect();
    // The bench's statement kinds: those read only by their rules, and
    // whether any is still the reader's.
    let kinds = [bench.claim_kind.as_str(), bench.absent.claim_kind.as_str()];
    let statement_kinds: Vec<&OntologyTypeDecl> = kinds
        .iter()
        .filter_map(|k| index.get(k))
        .filter(|d| d.read_only_by_rules())
        .collect();
    let reader_reads = kinds
        .iter()
        .any(|k| index.get(k).is_none_or(|d| !d.read_only_by_rules()));
    let mut out = Vec::new();
    for e in atoms.entities.iter() {
        let t = e.entity_type.as_str_repr();
        if t != bench.subject && !index.is_a(t, &bench.subject) {
            continue;
        }
        let record = e.id.as_str();
        let mut reasons: Vec<String> = Vec::new();
        // Law T2/T3's coverage: every document naming the subject, judged or
        // not. A statement kind read only by its rules (`read_by = "rules"`,
        // spec/ONTOLOGY.md 4.4) is searched wherever its rules read the text,
        // whatever the reader's verdict; the reader's verdict decides only for
        // a statement kind the reader still reads.
        let papers = scope.documents_of(record);
        let not_judged: Vec<&str> = papers
            .iter()
            .filter(|(_, judged)| !judged)
            .map(|(d, _)| d.as_str())
            .collect();
        let searched = searched_by_rules(&papers, &docs, &statement_kinds);
        // The reader's verdict on each paper, by class (`judged`, `not
        // judged`, `no read`): what the coverage's counts rest on. Where the
        // reader still reads a statement kind, a derived side rests on them
        // (T3), and one whose class changes, or a `no read` the next extract
        // fills, changes the side with no text changing (`ceek-enrich
        // invalidated`, promise 5).
        let mut reader: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (d, _) in &papers {
            reader
                .entry(verdict_class(scope.verdict(d)))
                .or_default()
                .push(d.as_str());
        }
        let mut coverage = json!({
            "record": record,
            "documents": papers.len(),
            "read": papers.len() - not_judged.len(),
            "not_judged": not_judged,
            "reader": reader,
        });
        if let Some(by_rules) = &searched {
            coverage["searched_by"] = json!(if reader_reads {
                "rules and reader"
            } else {
                "rules"
            });
            coverage["rules"] = by_rules.receipt();
        }
        // What a derived side's receipt cites of the coverage: all of it where
        // the reader still reads a kind. Where every kind is read only by its
        // rules, the side rests on the rules' reads alone, so it cites those
        // and not the reader's verdicts, which T3 keeps beside it on the
        // subject's line (the audit) and not under the side: a reader's read of
        // a paper whose window failed changes no side (failing input:
        // court/p5-chain update 1, ledger row 12, where Territory of Guam v.
        // Olsen's sides changed when update 1 read Marshall's dissent, though
        // no text, lookup or rule's read had changed).
        let side_coverage = if reader_reads {
            coverage.clone()
        } else {
            let mut c = coverage.clone();
            if let Some(m) = c.as_object_mut() {
                for k in ["read", "not_judged", "reader"] {
                    m.remove(k);
                }
            }
            c
        };
        if reader_reads && !not_judged.is_empty() {
            reasons.push(format!(
                "{} of the {} documents naming the {} were not judged by a reader: a side no \
                 statement gives is not searched, so none is derived (T3)",
                not_judged.len(),
                papers.len(),
                bench.subject
            ));
        }
        if let Some(by_rules) = searched.as_ref().filter(|r| !r.not_read.is_empty()) {
            reasons.push(format!(
                "{} of the {} documents naming the {} could hold a statement read only by its \
                 rules and the rules could not read them ({}): a side no statement gives is not \
                 searched, so none is derived (T3)",
                by_rules.not_read.len(),
                papers.len(),
                bench.subject,
                by_rules
                    .not_read
                    .iter()
                    .map(|(d, k, why)| format!("{d}: {k}, {why}"))
                    .collect::<Vec<_>>()
                    .join("; ")
            ));
        }
        // The subject's date: every date its papers give.
        let mut dates: BTreeMap<chrono::NaiveDate, Vec<Value>> = BTreeMap::new();
        for (d, _) in &papers {
            if let Some(Ok(on)) = docs.get(d.as_str()).map(|p| table.dates_of(p)) {
                for pd in on {
                    dates
                        .entry(pd.date)
                        .or_default()
                        .push(json!({ "document": d, "by": pd.by }));
                }
            }
        }
        let dates_cited: Vec<Value> = dates
            .iter()
            .map(|(d, by)| json!({ "date": d.to_string(), "papers": by }))
            .collect();
        // The holders sitting, as the same set on every date, else none.
        let benches: BTreeMap<chrono::NaiveDate, BTreeMap<Option<String>, usize>> = dates
            .keys()
            .map(|d| {
                let rows = table
                    .sitting(*d)
                    .map(|t| (t.holder.clone(), t.row))
                    .collect();
                (*d, rows)
            })
            .collect();
        let mut sitting: Option<&BTreeMap<Option<String>, usize>> = None;
        // A term's last day is held (the Court's "Date Service Terminated"), so
        // on a day one term ends and another begins both hold: the table does
        // not say who sat on that day's paper.
        let turnover: Vec<String> = benches
            .keys()
            .filter(|d| table.turnover(**d))
            .map(|d| d.to_string())
            .collect();
        if !turnover.is_empty() {
            reasons.push(format!(
                "on {} one term ends and another begins: the table does not say who sat that \
                 day, so no bench",
                turnover.join(", ")
            ));
        }
        match benches.values().next().filter(|_| turnover.is_empty()) {
            None => reasons.push(format!(
                "no paper naming the {} has a date: no bench",
                bench.subject
            )),
            Some(first) => {
                let differ: Vec<String> = benches
                    .iter()
                    .filter(|(_, b)| {
                        b.keys().collect::<Vec<_>>() != first.keys().collect::<Vec<_>>()
                    })
                    .map(|(d, _)| d.to_string())
                    .collect();
                if differ.is_empty() {
                    sitting = Some(first);
                } else {
                    reasons.push(format!(
                        "the papers date the {} {} and the bench differs between those dates \
                         (on {}): no bench",
                        bench.subject,
                        benches
                            .keys()
                            .map(|d| d.to_string())
                            .collect::<Vec<_>>()
                            .join(", "),
                        differ.join(", ")
                    ));
                }
            }
        }
        // Each sitting holder's record.
        let mut seats: BTreeMap<String, (usize, String)> = BTreeMap::new();
        // The lookup each seat's record rests on: a record added with a
        // holder's identity value changes the bench with no text changing.
        let mut seat_lookups = Vec::new();
        for (h, row) in sitting.into_iter().flatten() {
            let Some(h) = h else {
                reasons.push(format!(
                    "row {row} of {} sits on the date and names no holder: the bench is not known",
                    table.decl.table.path
                ));
                continue;
            };
            let (found, lookup) = holder_lookup(atoms.entities, index, holder, h);
            seat_lookups.push(lookup);
            match found {
                Ok(i) => {
                    let p = &atoms.entities[i];
                    seats.insert(p.id.as_str().to_string(), (*row, p.canonical_name.clone()));
                }
                Err(why) => reasons.push(format!("row {row}: {why}: the bench is not known")),
            }
        }
        // A bench with a seat that names no record is not known: no member.
        if sitting.is_none_or(|s| s.len() != seats.len()) {
            seats.clear();
        }
        // The subject's statements.
        let mut stated: BTreeMap<String, (BTreeSet<String>, Vec<Value>)> = BTreeMap::new();
        let mut absent: BTreeMap<String, Vec<Value>> = BTreeMap::new();
        let mut court: Vec<usize> = Vec::new();
        let mut set_aside: Vec<Value> = Vec::new();
        let mut unknown_member = 0usize;
        let mut off_bench = 0usize;
        for &j in about.get(record).into_iter().flatten() {
            let c = &atoms.claims[j];
            let doc = claim_doc[j].as_deref();
            let kind = c.claim_kind.as_deref();
            if kind == Some(bench.court.as_str()) {
                court.push(j);
            } else if kind == Some(bench.claim_kind.as_str()) {
                let side = text(c, &bench.side);
                let member = text(c, &bench.member);
                let q = quoted(c, doc, &[(bench.side.as_str(), side)]);
                // A statement read without a field its kind requires is no
                // statement of the kind (the recipe's `required`, as the
                // window reader holds it): "It is so ordered." read as a vote
                // with no side states no vote, and is no unknown (E2).
                let missing = index
                    .get(bench.claim_kind.as_str())
                    .into_iter()
                    .flat_map(|d| d.required.iter())
                    .find(|r| text(c, r).is_none());
                if let Some(missing) = missing {
                    let mut q = q;
                    q["why"] = json!(format!(
                        "its required field `{missing}` is not read: a {} without it is no \
                         statement of the kind (the recipe's `required`)",
                        bench.claim_kind
                    ));
                    set_aside.push(q);
                    continue;
                }
                match member {
                    Some(m) if seats.contains_key(m) => {
                        let (sides, by) = stated.entry(m.to_string()).or_default();
                        sides.extend(side.map(str::to_string));
                        by.push(q);
                    }
                    // A holder the table has, off this bench: the papers and
                    // the table disagree, when the bench is known at all.
                    Some(m) if holders.contains(m) => {
                        off_bench += usize::from(!seats.is_empty());
                        let mut q = q;
                        q["why"] = json!(format!("its {} {m} is not on the bench", bench.member));
                        set_aside.push(q);
                    }
                    // A record the table holds no term for is outside the
                    // closed world (E1): no statement about a member.
                    Some(m) => {
                        let mut q = q;
                        q["why"] = json!(format!(
                            "its {} {m} holds no term in the table: outside the bench's world",
                            bench.member
                        ));
                        set_aside.push(q);
                    }
                    None if side == Some(bench.gives.as_str()) => {
                        let mut q = q;
                        q["why"] = json!(format!(
                            "its {} names no record; its side is the one the opinion of the \
                             Court gives, so it states no other",
                            bench.member
                        ));
                        set_aside.push(q);
                    }
                    None if !duplicate_of(c, side, &rule_spans).is_empty() => {
                        let of = duplicate_of(c, side, &rule_spans);
                        let mut q = q;
                        q["why"] = json!(format!(
                            "its {} names no record, and its words lie within those of the \
                             statement(s) a rule read with the same side: one statement read \
                             twice, whose members the rule's reading names",
                            bench.member
                        ));
                        q["duplicate_of"] = json!(of);
                        set_aside.push(q);
                    }
                    None => {
                        unknown_member += 1;
                        let mut q = q;
                        q["why"] = json!(format!(
                            "its {} names no record, and its side is {}: it may state \
                             otherwise for any member no statement names",
                            bench.member,
                            side.map_or("unknown".to_string(), |s| format!("{s:?}"))
                        ));
                        set_aside.push(q);
                    }
                }
            } else if kind == Some(bench.absent.claim_kind.as_str()) {
                let q = quoted(c, doc, &[]);
                match text(c, &bench.absent.member) {
                    Some(m) => absent.entry(m.to_string()).or_default().push(q),
                    None => {
                        unknown_member += 1;
                        let mut q = q;
                        q["why"] = json!(
                            "it names no record: any member could be the one who took no part"
                        );
                        set_aside.push(q);
                    }
                }
            }
        }
        if unknown_member > 0 {
            reasons.push(format!(
                "{unknown_member} statement(s) of the {} name no member and could state \
                 otherwise for any member none names (E2: an unknown is no negative)",
                bench.subject
            ));
        }
        if off_bench > 0 {
            reasons.push(format!(
                "{off_bench} statement(s) give a side to a holder not on the bench on its date: \
                 the papers and the table disagree, so the closed world is not this one"
            ));
        }
        for m in absent.keys().filter(|m| stated.contains_key(*m)) {
            reasons.push(format!(
                "{m} is stated both to take no part and to take a side"
            ));
        }
        if court.is_empty() {
            reasons.push(format!(
                "no statement of `{}` about the {}: nothing speaks for the bench",
                bench.court, bench.subject
            ));
        }
        let court_cited: Vec<Value> = court
            .iter()
            .map(|&j| quoted(&atoms.claims[j], claim_doc[j].as_deref(), &[]))
            .collect();
        // The texts a derived side rests on (T4's receipt): the opinion of the
        // Court's documents, and every paper searched for a statement
        // otherwise, by the rules where they read it and by the reader where
        // it still reads a kind. A paper no rule-only kind admits (an argument
        // transcript) can hold no statement of them, so nothing rests on it.
        let mut rests: BTreeSet<&str> = court
            .iter()
            .filter_map(|&j| claim_doc[j].as_deref())
            .collect();
        if let Some(by_rules) = &searched {
            rests.extend(by_rules.read.iter().map(String::as_str));
        }
        if reader_reads {
            rests.extend(
                papers
                    .iter()
                    .filter(|(_, judged)| *judged)
                    .map(|(d, _)| d.as_str()),
            );
        }
        let rests_on: Vec<Value> = rests.iter().map(|d| text_named(d, docs.get(d))).collect();
        // A derived side's receipt pin: every statement of the opinion of the
        // Court about the subject, the side's whole ground in words.
        let premises: Vec<String> = court
            .iter()
            .map(|&j| atoms.claims[j].id.as_str().to_string())
            .collect();
        let derive = reasons.is_empty();
        let mut members = Vec::new();
        let mut absents = Vec::new();
        let mut derived = Vec::new();
        for (id, (row, name)) in &seats {
            let tenure_row = table.cite(*row);
            if let Some(by) = absent.get(id) {
                absents.push(BenchMember {
                    record: id.clone(),
                    name: name.clone(),
                    tenure_row,
                    how: "absent",
                    sides: Vec::new(),
                    statements: by.clone(),
                    claim: None,
                });
                continue;
            }
            let member = match stated.get(id) {
                Some((sides, by)) => BenchMember {
                    record: id.clone(),
                    name: name.clone(),
                    tenure_row,
                    how: "stated",
                    sides: sides.iter().cloned().collect(),
                    statements: by.clone(),
                    claim: None,
                },
                None if derive => {
                    let c = side_claim(
                        &atoms.claims[court[0]],
                        &premises,
                        claim_doc[court[0]].as_deref(),
                        record,
                        id,
                        name,
                        bench,
                        json!({
                            "derivation": BENCH,
                            "subject": record,
                            "tenure_row": tenure_row,
                            "court": court_cited,
                            "coverage": side_coverage,
                            "rests_on": rests_on,
                            "lookups": seat_lookups,
                        }),
                    );
                    let claim = c.id.as_str().to_string();
                    derived.push(c);
                    BenchMember {
                        record: id.clone(),
                        name: name.clone(),
                        tenure_row,
                        how: "derived",
                        sides: vec![bench.gives.clone()],
                        statements: Vec::new(),
                        claim: Some(claim),
                    }
                }
                None => BenchMember {
                    record: id.clone(),
                    name: name.clone(),
                    tenure_row,
                    how: "none",
                    sides: Vec::new(),
                    statements: Vec::new(),
                    claim: None,
                },
            };
            members.push(member);
        }
        let full = !members.is_empty() && members.iter().all(|m| !m.sides.is_empty());
        let ids: Vec<String> = members.iter().map(|m| m.record.clone()).collect();
        let outcome = if full {
            DerivedOutcome::Decided {
                values: ids,
                input: None,
                documents: court
                    .iter()
                    .filter_map(|&j| claim_doc[j].clone())
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect(),
                superseded: Vec::new(),
            }
        } else {
            let mut why = reasons.clone();
            if why.is_empty() {
                why.push("a member's stated side reads no value".into());
            }
            DerivedOutcome::Pending {
                values: ids,
                reasons: why,
            }
        };
        out.push(Seated {
            record: record.to_string(),
            outcome,
            audit: DerivedBenchAudit {
                table: json!({ "file": table.decl.table.path, "path": table.path, "sha256": table.sha256 }),
                dates: dates_cited,
                members,
                absent: absents,
                court: court_cited,
                coverage,
                set_aside,
                reasons,
            },
            derived,
        });
    }
    out
}

/// A document a derived side rests on, named as a pin names its document (the
/// source's id and ordinal, [`crate::enrichment::atlas::resolution_rules::source_pin`])
/// with the sha256 of the canonical text it was derived from. A document whose
/// store gave no canonical text says so: its text is not named, never guessed.
fn text_named(key: &str, doc: Option<&&SourceDocument>) -> Value {
    let Some(doc) = doc else {
        return json!({ "document": key, "why": "its text is not loaded" });
    };
    let mut v = json!({ "document": doc.source_doc_id().unwrap_or(doc.key()) });
    if let Some(ordinal) = doc.ordinal() {
        v["ordinal"] = json!(ordinal);
    }
    match doc.stored_text() {
        Some(text) => v["text_sha256"] = json!(kernel_types::Sha256Hash::of_str(text).to_hex()),
        None => v["why"] = json!("its store gave no canonical text, so the text is not named"),
    }
    v
}

/// Whether the texts a derived side rests on still stand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestsOn {
    /// The receipt names no texts (not a derived side, or one derived before
    /// `rests_on` was recorded): its own pin is all there is to judge.
    Unrecorded,
    /// Every text it rests on is the one it was derived from.
    Held,
    /// A text it rests on changed or is gone; the reason names each document.
    Changed(String),
    /// None changed that can be told, and one is named without its text.
    NotJudged(String),
}

/// Judge a derived side's `rests_on` (its `__derived_by_bench` receipt)
/// against the texts now: `now(document, ordinal)` gives the sha256 of each
/// text the store holds now under that document (any ordinal when `None`),
/// none when it is gone. A side whose texts all stand is held; one an edit
/// reached is changed, whatever its own pin says, since "searched, not found"
/// was read in those texts.
pub fn rests_on_now(receipt: &Value, now: &dyn Fn(&str, Option<u32>) -> Vec<String>) -> RestsOn {
    let Some(texts) = receipt.get("rests_on").and_then(Value::as_array) else {
        return RestsOn::Unrecorded;
    };
    let (mut changed, mut gone, mut unnamed) = (Vec::new(), Vec::new(), Vec::new());
    for t in texts {
        let doc = t["document"].as_str().unwrap_or("(none named)");
        let ordinal = t["ordinal"].as_u64().and_then(|o| u32::try_from(o).ok());
        let shas = now(doc, ordinal);
        if shas.is_empty() {
            gone.push(doc);
            continue;
        }
        match t["text_sha256"].as_str() {
            Some(sha) if shas.iter().any(|s| s == sha) => {}
            Some(_) => changed.push(doc),
            None => unnamed.push(doc),
        }
    }
    let mut why = Vec::new();
    if !changed.is_empty() {
        why.push(format!(
            "it rests on the text of {}, which changed since it was derived",
            changed.join(", ")
        ));
    }
    if !gone.is_empty() {
        why.push(format!("it rests on {}, which is gone", gone.join(", ")));
    }
    if !why.is_empty() {
        return RestsOn::Changed(why.join("; "));
    }
    if !unnamed.is_empty() {
        return RestsOn::NotJudged(format!(
            "it rests on {}, whose text it was derived from is not named",
            unnamed.join(", ")
        ));
    }
    RestsOn::Held
}

/// Judge a derived side's record of the reader's verdicts (its receipt's
/// `coverage.reader`, by class) against the verdicts a store holds now:
/// `now(document)` gives the reader's verdict on it now
/// ([`crate::enrichment::atlas::resolution_attest::ReadDocuments::verdict`]'s
/// words, judged by [`verdict_class`]), or `None` when the document is gone. A side whose coverage recorded `no read`
/// of a paper rests on a read the store is due to make: the next extract
/// reads that window, and the coverage changes with it, so it is changed
/// whatever the verdict is now. A side one of whose papers has another
/// verdict now, or is gone, is changed too. Its side may well stand; its
/// record does not.
pub fn verdicts_now(receipt: &Value, now: &dyn Fn(&str) -> Option<String>) -> RestsOn {
    let Some(reader) = receipt
        .get("coverage")
        .and_then(|c| c.get("reader"))
        .and_then(Value::as_object)
    else {
        return RestsOn::Unrecorded;
    };
    let no_read = crate::enrichment::atlas::resolution_attest::NO_READ;
    let (mut due, mut moved) = (Vec::new(), Vec::new());
    for (then, docs) in reader {
        for d in docs
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            let v = now(d).map(|w| verdict_class(&w).to_string());
            if then == no_read {
                due.push(match v {
                    Some(v) if v != no_read => format!("{d} (now {v})"),
                    _ => d.to_string(),
                });
            } else if v.as_deref() != Some(then.as_str()) {
                moved.push(format!(
                    "{d} ({then}, now {})",
                    v.as_deref().unwrap_or("gone")
                ));
            }
        }
    }
    let mut why = Vec::new();
    if !due.is_empty() {
        why.push(format!(
            "its coverage records no read of {} by a reader: a read of it is due, and the \
             coverage changes with it",
            due.join(", ")
        ));
    }
    if !moved.is_empty() {
        why.push(format!(
            "the reader's verdict its coverage records changed for {}",
            moved.join(", ")
        ));
    }
    if why.is_empty() {
        RestsOn::Held
    } else {
        RestsOn::Changed(why.join("; "))
    }
}

/// A rule-read statement's place: its pinned span and its side.
struct Span {
    start: u64,
    end: u64,
    side: Option<String>,
    claim: String,
}

/// A statement's pinned place: (document, text digest) and its code-point
/// span, when its pin has one.
fn pinned(c: &Claim) -> Option<((String, String), u64, u64)> {
    let pin = c.attributes.get(PIN_ATTRIBUTE)?;
    Some((
        (
            pin["document"].as_str()?.to_string(),
            pin["text_sha256"].as_str()?.to_string(),
        ),
        pin["start"].as_u64()?,
        pin["end"].as_u64()?,
    ))
}

/// The rule-read statements `c` is a second reading of: `c` was read by no
/// rule, and its words, less the punctuation and spaces at either end ("…,
/// dissenting." beside the rule's "…, dissenting"), begin within one's span
/// in the same text, with the same side. A window reader quotes the whole
/// sentence where a rule's pattern stops at its fixed words ("MR. JUSTICE
/// BLACK agrees with the Court of Claims and would affirm its judgment."
/// beside the rule's "… and would affirm", 1963-016), so a reading that starts
/// inside the rule's span and runs past its end is the same sentence. Two readings of one sentence are
/// one statement: the rule's reading names its members, item by item, so the
/// window reader's failed member is not another member's unknown (E2). A
/// reading that lies within no rule's span is none's.
fn duplicate_of(
    c: &Claim,
    side: Option<&str>,
    spans: &BTreeMap<(String, String), Vec<Span>>,
) -> Vec<String> {
    let (Some(side), false) = (side, c.attributes.contains_key(RULE_ATTRIBUTE)) else {
        return Vec::new();
    };
    let Some((key, start, end)) = pinned(c) else {
        return Vec::new();
    };
    let quote = c.quotable_excerpt.as_deref().unwrap_or(&c.content);
    let edge = |it: &mut dyn Iterator<Item = char>| {
        it.take_while(|ch| !ch.is_alphanumeric()).count() as u64
    };
    let (lead, trail) = (edge(&mut quote.chars()), edge(&mut quote.chars().rev()));
    let (start, end) = (start + lead, end.saturating_sub(trail));
    spans
        .get(&key)
        .into_iter()
        .flatten()
        .filter(|r| {
            r.side.as_deref() == Some(side) && r.start <= start && start < r.end && start < end
        })
        .map(|r| r.claim.clone())
        .collect()
}

/// A derived side as a statement of the claim kind: about `subject`, naming
/// `member`, with the side the opinion of the Court gives. No paper states it,
/// so no quote of its own stands anywhere: its pin is its receipt set
/// (`receipts`, [`RECEIPTS_PIN_KEY`]), the ids of the statements of the opinion
/// of the Court it rests on, each a claim with its own span, which a checker
/// reopens in their place (ledger row 50 (2a); `ceek-enrich verify`). The pin
/// keeps the first statement's document, text and revision beside them, for
/// what reads a pin's document; `receipt` is the whole of what it rests on.
fn side_claim(
    court: &Claim,
    premises: &[String],
    court_doc: Option<&str>,
    subject: &str,
    member: &str,
    name: &str,
    bench: &BenchDecl,
    receipt: Value,
) -> Claim {
    let id = format!(
        "claim-{BENCH}-{}",
        &format!("{:x}", Sha256::digest(format!("{subject}\u{0}{member}")))[..16]
    );
    let mut attributes = Map::new();
    for (k, v) in court
        .attributes
        .iter()
        .filter(|(k, _)| k.starts_with("document_"))
    {
        attributes.insert(k.clone(), v.clone());
    }
    attributes.insert(bench.member.clone(), json!(member));
    attributes.insert(bench.side.clone(), json!(bench.gives));
    let mut pin = match court.attributes.get(PIN_ATTRIBUTE) {
        Some(Value::Object(p)) => p.clone(),
        _ => Map::new(),
    };
    for k in [
        "start",
        "end",
        "matching",
        "source_excerpt",
        "occurrences",
        "range",
    ] {
        pin.remove(k);
    }
    if !pin.contains_key("document") {
        pin.insert("document".into(), json!(court_doc));
    }
    pin.insert(RECEIPTS_PIN_KEY.into(), json!(premises));
    attributes.insert(PIN_ATTRIBUTE.into(), Value::Object(pin));
    attributes.insert(BENCH_DERIVED_ATTRIBUTE.into(), receipt);
    let mut c = court.clone();
    c.id = AtomId::from_raw(id);
    c.content = format!(
        "{name} takes the side `{}` of the opinion of the Court (derived by the bench)",
        bench.gives
    );
    c.quotable_excerpt = None;
    c.attributed_to = None;
    c.subject = Some(AtomId::from_raw(subject));
    c.attributes = attributes;
    c.confidence = None;
    c.anchor = None;
    c.claim_kind = Some(bench.claim_kind.clone());
    c.concession_outcome = None;
    c.evidence_kind = None;
    c
}
