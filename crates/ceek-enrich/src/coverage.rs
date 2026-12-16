// SPDX-License-Identifier: AGPL-3.0-or-later
//! The coverage record a typed query's answer stands on, and `ontology
//! coverage`, which reopens one by its id.
//!
//! Why: an answer that finds nothing must say whether the evidence was
//! searched (docs/EVIDENCE_GOALS.md, promise 4). Before this, `ontology query`
//! on an unanswerable question printed `hit: false` and empty rows, and an
//! undeclared type was a miss at exit 0 (a silent default, AGENTS rule 8).
//!
//! Every query response carries exactly one of three answers, or the refusal,
//! in the engine's own words (docs/EVIDENCE_BARS.md section 3; the operator
//! took the coverage field and this use of `query_invalid` on 2026-11-24):
//!
//! - `stated`: the store holds rows for it.
//! - `searched, not found`: no rows, and a reader judged every document naming
//!   every record the absence rests on. A record no document's fields name (one
//!   a reader found in the text) is named, for this, by every document when the
//!   document reader read the corpus, since it looked for every declared kind
//!   in every window; the answer then names that read and its model
//!   (`ReadScope::everywhere`). With another reader such a record is named by
//!   no document, and its absence is `not searched`.
//! - `not searched`: no rows, and some document naming such a record was never
//!   judged by a reader, a named record is not in the store, an atom was set
//!   aside unreadable (or with no value under a negated condition, where it
//!   could have been a row, or with no value of an attribute declared
//!   `exclusive` that the query asks one value of), or the derived document
//!   list disagrees with the count RESOLVE stamped. `ontology_query` also
//!   answers `not searched` when the query's own negated conditions, or its
//!   pick of one value of a listed attribute not declared `exclusive`,
//!   emptied it, or when its writer names parts of the question it does not
//!   express.
//! - the refusal `query_invalid` (corpus-protocol's `Refusal::QueryInvalid`):
//!   the declared vocabulary refuses the query. No answer is given; exit 3,
//!   distinct from an empty answer.
//!
//! Every response's coverage carries the snapshot, what was traversed, and the
//! count of documents naming the records it rests on and how many of those a
//! reader judged (`documents_naming`, `documents_judged`).
//!
//! The records an absence rests on are the ones the query names (a relation's
//! `other_name`, a `name` filter on the target). With none named, they are
//! every record of the target type, or of the declared subject type when the
//! target is a claim kind.
//!
//! A coverage record is per record and is addressed
//! `coverage:<sha256 of atoms.json>:<record id>`. It lists the documents naming
//! the record and which a reader judged, derived again as RESOLVE counts them
//! (`atlas_resolve::searched_documents`), and is held to the stamped
//! `__read_coverage` counts. The auditor (2026-11-24) ruled that the atlas stays
//! byte-identical, so the list is derived, not stored. `ontology coverage`
//! reopens a record only while the store is at that digest. A store at another
//! digest is refused by name, never answered from the current one.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use corpus_engine::atlas_traversal::typed::Reach;
use corpus_engine::enrichment::atlas::atoms::AtomEnvelope;
use corpus_engine::enrichment::atlas::resolution_attest::READ_COVERAGE_ATTRIBUTE;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sovereign_enrichment_build::atlas_resolve::searched_documents;
use sovereign_enrichment_catalog::paths;

/// The three answers, and `derived`. Nothing else is written to `answer`.
pub const STATED: &str = "stated";
/// Rows, every one resting only on statements a derivation wrote and no paper
/// makes (the bench, spec/ONTOLOGY.md 4.3): never called stated. Written by
/// `ontology_query::mark_derived` over a `stated` answer; a mix of stated and
/// derived rows stays `stated`, each derived cite marked `derived: true`.
pub const DERIVED: &str = "derived";
pub const SEARCHED_NOT_FOUND: &str = "searched, not found";
pub const NOT_SEARCHED: &str = "not searched";
/// The refusal's code, as corpus-protocol names it (`Refusal::QueryInvalid`);
/// written to `refusal`, never to `answer`.
pub const QUERY_INVALID: &str = "query_invalid";

/// The exit code for `query_invalid`: not 0 (an answer), 1 (an error) or 2
/// (usage).
pub const EXIT_QUERY_INVALID: i32 = 3;

const PREFIX: &str = "coverage:";

/// The store's digest: sha256 of the atlas's `atoms.json` bytes.
pub fn atoms_digest(atlas_dir: &Path) -> Result<String, String> {
    let path = atlas_dir.join("atoms.json");
    let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(format!("{:x}", Sha256::digest(&bytes)))
}

/// A record as the coverage needs it: name, type and stamped counts.
struct Record<'a> {
    name: &'a str,
    ty: String,
    stamped: Option<(u64, u64)>,
}

fn records(atoms: &[AtomEnvelope]) -> HashMap<&str, Record<'_>> {
    atoms
        .iter()
        .filter_map(|a| match a {
            AtomEnvelope::Entity(e) => {
                let c = e.attributes.get(READ_COVERAGE_ATTRIBUTE);
                let n = |k: &str| c.and_then(|c| c.get(k)).and_then(Value::as_u64);
                Some((
                    e.id.as_str(),
                    Record {
                        name: &e.canonical_name,
                        ty: e.entity_type.as_str_repr().to_string(),
                        stamped: n("documents").zip(n("read")),
                    },
                ))
            }
            _ => None,
        })
        .collect()
}

/// How fully a reader judged one record's documents.
fn judged(stamped: Option<(u64, u64)>, docs: &[(String, bool)]) -> &'static str {
    let derived = (
        docs.len() as u64,
        docs.iter().filter(|d| d.1).count() as u64,
    );
    match stamped {
        None => "no read coverage stamped",
        Some(s) if s != derived => "derived documents disagree with the stamped count",
        Some((0, _)) => "named by no document",
        Some((d, r)) if r == d => "fully",
        Some((_, 0)) => "none",
        Some(_) => "partly",
    }
}

/// One record's coverage record.
fn record_json(
    digest: &str,
    snapshot: &Value,
    id: &str,
    r: &Record<'_>,
    docs: &[(String, bool)],
) -> Value {
    let stamped = r
        .stamped
        .map_or(Value::Null, |(d, n)| json!({ "documents": d, "read": n }));
    json!({
        "id": format!("{PREFIX}{digest}:{id}"),
        "snapshot": { "atoms_sha256": digest, "source": snapshot },
        "record": { "id": id, "name": r.name, "type": r.ty },
        "stamped": stamped,
        "documents": docs.iter().map(|(d, read)| json!({ "document": d, "read": read })).collect::<Vec<_>>(),
        "judged": judged(r.stamped, docs),
    })
}

/// The answer and its coverage for one query response. `rows` is the number
/// of answer rows the query returned.
pub fn answer(
    corpus: &str,
    atlas_dir: &Path,
    atoms: &[AtomEnvelope],
    reach: &Reach,
    rows: usize,
) -> Result<(&'static str, String, Value), String> {
    let digest = atoms_digest(atlas_dir)?;
    let snapshot =
        crate::bundle_history::current_snapshot(&paths::index_root(corpus)).unwrap_or(Value::Null);
    let traversed = json!({
        "target_type": reach.target_type, "target_kind": reach.target_kind,
        "subject_type": reach.subject_type, "candidates": reach.candidates,
        "relations": reach.relations, "set_aside": reach.set_aside,
        "named": reach.named,
    });
    let mut coverage = json!({
        "snapshot": { "atoms_sha256": digest, "source": snapshot },
        "traversed": traversed,
        "records": [],
    });
    if let Some(why) = &reach.refused {
        return Ok((QUERY_INVALID, why.clone(), coverage));
    }
    let known = records(atoms);
    // The records the absence rests on. A statement about a record is made in
    // a document naming it, so for a claim kind these are the records named
    // through `<kind>.subject`; its other ends only narrow which statement
    // (a fix statement about issue 22 naming change 75 is looked for in the
    // documents naming issue 22). Otherwise, every record the query names.
    let subject_relation = format!("{}.subject", reach.target_type);
    let by_subject = reach.subject_type.is_some()
        && reach
            .named
            .iter()
            .any(|n| !n.negate && n.relation.as_deref() == Some(subject_relation.as_str()));
    let named: Vec<&str> = reach
        .named
        .iter()
        .filter(|n| !n.negate)
        .filter(|n| !by_subject || n.relation.as_deref() == Some(subject_relation.as_str()))
        .flat_map(|n| n.ids.iter().map(String::as_str))
        .collect();
    let unresolved: Vec<&str> = reach
        .named
        .iter()
        .filter(|n| n.ids.is_empty())
        .map(|n| n.name.as_str())
        .collect();
    let subjects: Vec<&str> = if !reach.named.is_empty() {
        named
    } else {
        let ty = reach
            .subject_type
            .as_deref()
            .unwrap_or(reach.target_type.as_str());
        let mut ids: Vec<&str> = known
            .iter()
            .filter(|(_, r)| r.ty == ty)
            .map(|(id, _)| *id)
            .collect();
        ids.sort_unstable();
        ids
    };
    let searched = if subjects.is_empty() {
        Default::default()
    } else {
        searched_documents(corpus, &subjects)?
    };
    let docs = &searched.documents;
    let mut not_full = Vec::new();
    let mut listed = Vec::new();
    for id in &subjects {
        let Some(r) = known.get(id) else {
            not_full.push(format!("{id}: not a record in the store"));
            continue;
        };
        let d = docs.get(*id).map(Vec::as_slice).unwrap_or_default();
        let j = judged(r.stamped, d);
        if j != "fully" {
            not_full.push(format!("{} ({id}): {j}", r.name));
        }
        // A named query lists each record; an unnamed one lists only those
        // not fully judged, as the rest are summarised by count.
        if !reach.named.is_empty() || j != "fully" {
            listed.push(record_json(&digest, &snapshot, id, r, d));
        }
    }
    coverage["records"] = json!(listed);
    coverage["subjects"] = json!(subjects.len());
    // The counts every response carries (EVIDENCE_BARS.md, promise 4): the
    // distinct documents naming the records, and those a reader judged.
    let mut naming: BTreeMap<&str, bool> = BTreeMap::new();
    for d in docs.values().flatten() {
        *naming.entry(d.0.as_str()).or_default() |= d.1;
    }
    coverage["documents_naming"] = json!(naming.len());
    coverage["documents_judged"] = json!(naming.values().filter(|r| **r).count());
    if rows > 0 {
        return Ok((STATED, format!("{rows} row(s) in the store"), coverage));
    }
    let (answer, why) = if !unresolved.is_empty() {
        (
            NOT_SEARCHED,
            format!(
                "the query names {} that no record in the store carries, so no document count stands behind the absence",
                unresolved.join(", ")
            ),
        )
    } else if subjects.is_empty() {
        (
            NOT_SEARCHED,
            "the absence rests on no record, so nothing was searched".to_string(),
        )
    } else if !not_full.is_empty() {
        (
            NOT_SEARCHED,
            format!(
                "{} of {} record(s) the absence rests on are not fully judged: {}",
                not_full.len(),
                subjects.len(),
                not_full
                    .iter()
                    .take(8)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("; ")
            ),
        )
    } else if reach.set_aside > 0 {
        (
            NOT_SEARCHED,
            format!(
                "{} atom(s) could have matched but were not judged: a value that does not read, no value under a negated condition, or no value of an exclusive attribute asked for one value (the notes name them)",
                reach.set_aside
            ),
        )
    } else if !searched.everywhere.is_empty() {
        // Records a reader found in the text: the document reader read every
        // document for every declared kind, so the read is what the absence
        // stands on, and is named (its recall is the answer's limit).
        (
            SEARCHED_NOT_FOUND,
            format!(
                "no {} in this store answers; in snapshot {}, the document reader ({}) read every one of the corpus's {} document(s) for every declared kind, and none states it about the {} record(s) it would be about. Scoped to this kind, this read and snapshot, not a claim that the sources never say it",
                reach.target_type,
                &digest[..12],
                searched
                    .reader_model
                    .as_deref()
                    .unwrap_or("model not recorded"),
                coverage["documents_naming"],
                subjects.len()
            ),
        )
    } else {
        (
            SEARCHED_NOT_FOUND,
            format!(
                "no {} in this store answers; in snapshot {}, a reader judged every document naming the {} record(s) it would be about. Scoped to this kind and snapshot, not a claim that the sources never say it",
                reach.target_type,
                &digest[..12],
                subjects.len()
            ),
        )
    };
    Ok((answer, why, coverage))
}

const COVERAGE_USAGE: &str =
    "usage: ceek-enrich ontology coverage <corpus> <coverage:digest:record-id> [--json]";

/// `ontology coverage <corpus> <id> [--json]`: reopen one coverage record.
pub fn reopen(args: &[String]) -> i32 {
    let json_out = args.iter().any(|a| a == "--json");
    let positional: Vec<&String> = args.iter().filter(|a| *a != "--json").collect();
    let [corpus, id] = positional.as_slice() else {
        eprintln!("{COVERAGE_USAGE}");
        return 2;
    };
    let Some((digest, record)) = id
        .strip_prefix(PREFIX)
        .and_then(|rest| rest.split_once(':'))
    else {
        eprintln!("error: `{id}` is not a coverage id\n{COVERAGE_USAGE}");
        return 2;
    };
    let atlas_dir = paths::index_root(corpus).join("atlas");
    let current = match atoms_digest(&atlas_dir) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    if current != digest {
        eprintln!(
            "error: the store is at atoms {current}, not {digest}; this coverage record cannot be reopened from it"
        );
        return 1;
    }
    let (atoms, _edges, _policies) =
        match corpus_engine_atlas_reader::bundle::read_atlas(&atlas_dir) {
            Ok(read) => read,
            Err(e) => {
                eprintln!("error: {e}");
                return 1;
            }
        };
    let known = records(&atoms);
    let Some(r) = known.get(record) else {
        eprintln!("error: no record {record} in the store at {digest}");
        return 1;
    };
    let docs = match searched_documents(corpus, &[record]) {
        Ok(d) => d.documents,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    let snapshot =
        crate::bundle_history::current_snapshot(&paths::index_root(corpus)).unwrap_or(Value::Null);
    let out = record_json(
        digest,
        &snapshot,
        record,
        r,
        docs.get(record).map(Vec::as_slice).unwrap_or_default(),
    );
    if json_out {
        println!("{out}");
    } else {
        print!("{}", render_record(&out));
    }
    0
}

pub fn render_record(c: &Value) -> String {
    let mut s = format!(
        "{}\n  record: {} {:?} ({})\n  judged: {}\n",
        c["id"].as_str().unwrap_or("?"),
        c["record"]["type"].as_str().unwrap_or("?"),
        c["record"]["name"].as_str().unwrap_or(""),
        c["record"]["id"].as_str().unwrap_or("?"),
        c["judged"].as_str().unwrap_or("?"),
    );
    for d in c["documents"].as_array().into_iter().flatten() {
        s.push_str(&format!(
            "    {} {}\n",
            if d["read"].as_bool() == Some(true) {
                "read  "
            } else {
                "unread"
            },
            d["document"].as_str().unwrap_or("?")
        ));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn judged_holds_the_derived_list_to_the_stamp() {
        let d = |r: &[bool]| -> Vec<(String, bool)> {
            r.iter()
                .enumerate()
                .map(|(i, b)| (format!("doc-{i}"), *b))
                .collect()
        };
        assert_eq!(judged(Some((2, 2)), &d(&[true, true])), "fully");
        assert_eq!(judged(Some((2, 1)), &d(&[true, false])), "partly");
        assert_eq!(judged(Some((1, 0)), &d(&[false])), "none");
        assert_eq!(judged(Some((0, 0)), &d(&[])), "named by no document");
        assert_eq!(judged(None, &d(&[true])), "no read coverage stamped");
        // The stamp says fully judged, the derivation does not: never `fully`.
        assert_eq!(
            judged(Some((2, 2)), &d(&[true, false])),
            "derived documents disagree with the stamped count"
        );
    }
}
