// SPDX-License-Identifier: AGPL-3.0-or-later
//! `ceek-enrich invalidated <corpus> <from-snapshot> <to-snapshot> [--json]`:
//! what an update from one source snapshot to another broke, the invalidation
//! set. The operator took this act on 2026-11-24 (EVIDENCE_BARS.md section 9;
//! promise 5).
//!
//! Why: after an update a claim read from the old text was served as if the
//! new text still said it, until someone re-read the whole corpus; nothing
//! named the claims the change reached.
//!
//! The set is judged at the claim's span, not its document: an edit to a
//! sentence nothing rests on leaves the set empty, and an edit to a sentence a
//! claim quotes puts that claim in it. For each record held at `from` (the
//! family archived under it, or the live store when `from` is current):
//!
//! - a claim pinned to a document is **held** when the document still holds
//!   the pinned text, or when its quote still stands in the document's text
//!   now (whitespace runs folded, as the pin's own match folds them); it is
//!   **invalidated** when the quote no longer stands there, or the document is
//!   gone;
//! - a claim with no span (the pin's `range` gave a reason, or there is no
//!   pin) is invalidated whenever its document changed, since nothing narrower
//!   can be judged; this errs toward extras, never misses;
//! - a side the bench derived (spec/ONTOLOGY.md 4.3) rests on more than its
//!   pin: on the opinion of the Court and on "searched, not found" in every
//!   document searched for a statement otherwise. Its receipt names each of
//!   those texts with its sha256 (`rests_on`), and it is **invalidated** when
//!   any of them now differs or is gone, the `why` naming the document
//!   (`corpus_engine` `bench::rests_on_now`); a document it does not rest on
//!   (one no statement kind it searched admits, such as an argument
//!   transcript) changes nothing. When they all stand, its own pin is judged
//!   as any claim's; a text it names without a sha256 leaves it not judged;
//! - a resolution rests on the records its lookups saw beyond its own
//!   document, an absence included: a statement's reference keeps each
//!   lookup under `__resolve_lookups` and a derived side its seats' under its
//!   receipt's `lookups` (`corpus_engine` `lookups`), each with its type, how
//!   it matched, its folded key and the records it matched. The same lookup
//!   is run over the records now: those the current documents' metadata
//!   projects (`project_source_atoms`, no model asked) and every held record
//!   no metadata projected, as held. A record is **invalidated** when one
//!   matches another set (a new candidate, a record gone, an absence filled),
//!   the `why` naming the key and the records then and now; an unchanged
//!   lookup changes nothing. When the records now cannot be had, a record
//!   with lookups whose pin holds is not judged;
//! - a derived side of a bench whose reader still reads a statement kind
//!   cites the reader's verdict on every paper naming its subject
//!   (`coverage.reader`, by class: judged, not judged, no read): it rests on
//!   them as on texts. The verdicts now are those the store's Phase 1 cache
//!   gives, counted as RESOLVE counts them
//!   (`resolution_attest::reader_verdicts`). A side is **invalidated** when a
//!   paper's class now differs or the paper is gone, and when it recorded
//!   `no read` of one: the next extract reads that window and the coverage
//!   changes with it (`corpus_engine` `bench::verdicts_now`). A side whose
//!   kinds are all read only by their rules cites no reader's verdict, since
//!   it rests on the rules' reads alone, so a reader's read changes nothing
//!   of it. When the verdicts now cannot be had, a side with a recorded
//!   verdict whose pin holds is not judged;
//! - a derived side rests, too, on the statements of its subject the bench
//!   read (the opinion of the Court it cites, and every statement of a kind
//!   the bench searched): it is invalidated with any of them;
//! - a relation a table row made is held while its table pin holds, or,
//!   when the table changed, while a row with the pinned row's content still
//!   stands in it (`resolution_tables::table_row_stands`): a table that
//!   gained rows leaves its other rows' relations standing, as a document
//!   that gained sentences leaves the quotes it still holds. The table is
//!   read where the corpus reads it now (its source's directory, as RESOLVE
//!   does), not at the path the pin was read from;
//! - a relation's stance (`__attestation`) is derived from claims: it is
//!   invalidated with a claim that states it, and when the current relation
//!   of the same row has another stance;
//! - an entity is judged against the records store now, which RESOLVE made
//!   from the current documents: gone, or another name, type or declared
//!   attribute, is invalidated; a tally (`document_count`) is not content;
//! - an edge is invalidated when either end is.
//!
//! `to` must be the index's current snapshot: this build holds the current
//! documents only, so a later state's text is not to be had. Anything else is
//! refused, named, never answered from another state.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use corpus_engine::enrichment::atlas::resolution_attest::{ReadDocuments, reader_verdicts};
use corpus_engine::enrichment::atlas::resolution_derived::bench::{
    RestsOn, rests_on_now, verdicts_now,
};
use corpus_engine::enrichment::atlas::resolution_derived::lookups::{
    Lookup, World, lookups_now, lookups_of,
};
use corpus_engine::enrichment::atlas::resolution_rules::PIN_ATTRIBUTE;
use corpus_engine::enrichment::atlas::resolution_tables;
use corpus_engine::enrichment::ontology::DOCUMENT_COUNT_ATTR;
use serde_json::{Value, json};
use sovereign_enrichment_catalog::paths;
use understanding_vocab::ontology::tenure::BENCH_DERIVED_ATTRIBUTE;

const USAGE: &str =
    "usage: ceek-enrich invalidated <corpus> <from-snapshot> <to-snapshot> [--json]";

pub fn run(args: &[String]) -> i32 {
    let json_out = args.iter().any(|a| a == "--json");
    let positional: Vec<&str> = args
        .iter()
        .map(String::as_str)
        .filter(|a| !a.starts_with("--"))
        .collect();
    let [corpus, from, to] = positional.as_slice() else {
        eprintln!("{USAGE}");
        return 2;
    };
    match invalidated(corpus, &paths::index_root(corpus), from, to) {
        Ok(out) => {
            if json_out {
                println!("{out}");
            } else {
                print!("{}", render(&out));
            }
            0
        }
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

fn fold(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The records held at `from`: its archived `atlas` family, or the live store
/// when `from` is the current snapshot. Atoms and edges, as JSON.
fn held_at(root: &Path, from: &str, current: &str) -> Result<(Vec<Value>, Vec<Value>), String> {
    use corpus_index::index::history;
    if from == current {
        let (atoms, edges, _) =
            corpus_engine_atlas_reader::bundle::read_atlas(&root.join("atlas"))?;
        let atoms = atoms
            .iter()
            .map(|a| serde_json::to_value(a).map_err(|e| e.to_string()))
            .collect::<Result<_, _>>()?;
        let edges = edges
            .iter()
            .map(|e| serde_json::to_value(e).map_err(|e| e.to_string()))
            .collect::<Result<_, _>>()?;
        return Ok((atoms, edges));
    }
    let archives: Vec<_> = history::archived_families(root)
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter(|(id, _)| id.snapshot == from && id.family == "atlas")
        .collect();
    let layer = match archives.as_slice() {
        [(_, layer)] => layer,
        [] => {
            return Err(format!(
                "the store holds no archive of source snapshot {from}"
            ));
        }
        many => {
            return Err(format!(
                "source snapshot {from} has {} archives; this build reads one",
                many.len()
            ));
        }
    };
    let (mut atoms, mut edges) = (Vec::new(), Vec::new());
    for row in &layer.rows {
        let v: Value =
            serde_json::from_str(&row.payload).map_err(|e| format!("{}: {e}", row.record_id))?;
        match row.record_type.as_str() {
            "atom" => atoms.push(v),
            "edge" => edges.push(v),
            _ => {}
        }
    }
    Ok((atoms, edges))
}

pub fn invalidated(corpus: &str, root: &Path, from: &str, to: &str) -> Result<Value, String> {
    use corpus_index::index::history;
    let current = history::source_snapshot(root)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("{} holds no documents", root.display()))?;
    if to != current {
        return Err(format!(
            "to-snapshot {to} is not the current snapshot {current}; this build holds the current documents only"
        ));
    }
    // The documents now: name -> their (ordinal, text sha256, folded text),
    // and each one's record (its fields), for a field relation's verdict.
    let mut now: Now = HashMap::new();
    let mut records_of: HashMap<String, Value> = HashMap::new();
    corpus_index::index::for_each_document_row(root, |row| {
        now.entry(row.doc_id.clone()).or_default().push((
            row.ordinal,
            row.text_sha256.to_hex(),
            fold(&row.text),
        ));
        if let Some(m) = row
            .metadata
            .as_deref()
            .and_then(|m| serde_json::from_str(m).ok())
        {
            records_of.insert(row.doc_id.clone(), m);
        }
        Ok(())
    })
    .map_err(|e| e.to_string())?;
    let (atoms, edges) = held_at(root, from, &current)?;
    // The records a lookup sees now, built only when a held record names one.
    let needed = atoms.iter().any(|a| {
        let attrs = &a["data"]["attributes"];
        !lookups_of(attrs, &attrs[BENCH_DERIVED_ATTRIBUTE]).is_empty()
    });
    let records = if needed {
        records_now(corpus, &atoms)
    } else {
        Err("no held record names a lookup".into())
    };
    let world = match &records {
        Ok(r) => Ok(World::new(
            &r.projected,
            r.held.iter().cloned(),
            &r.participants,
            &r.index,
        )),
        Err(why) => Err(why.clone()),
    };
    let lookup_now = |l: &Lookup| match &world {
        Ok(w) => Ok(w.now(l)),
        Err(why) => Err(why.clone()),
    };
    // The reader's verdicts now, built only when a held side records some.
    let verdicts = if atoms
        .iter()
        .any(|a| !a["data"]["attributes"][BENCH_DERIVED_ATTRIBUTE]["coverage"]["reader"].is_null())
    {
        verdicts_of(corpus)
    } else {
        Err("no held side records a reader's verdict".into())
    };
    let verdict_now = |doc: &str| match &verdicts {
        Ok(v) => Ok(v.get(doc).map(|w| w.to_string())),
        Err(why) => Err(why.clone()),
    };
    // The records store now: `to` is the current snapshot, and the store is
    // what RESOLVE made of it. A store with no atlas judges no entity.
    let graph_now = if from == current {
        None
    } else {
        let table_base = sovereign_enrichment_catalog::config::EnrichConfig::load(corpus)
            .ok()
            .flatten()
            .and_then(|cfg| sovereign_enrichment_build::corpus_io::source_dir(&cfg));
        let (now_atoms, _) = held_at(root, &current, &current)?;
        Some(GraphNow::from_atoms(&now_atoms, table_base))
    };
    let mut out = judge(
        &atoms,
        &edges,
        &now,
        &|pin| old_text(root, pin),
        &|doc| records_of.get(doc).cloned(),
        &lookup_now,
        &verdict_now,
        graph_now.as_ref(),
    );
    out["from"] = json!(from);
    out["to"] = json!(to);
    Ok(out)
}

/// The documents now: name -> their (ordinal, text sha256, folded text).
type Now = HashMap<String, Vec<(u32, String, String)>>;

/// The reader's verdict now on every document the store holds, as RESOLVE
/// counts it for a derived side's coverage: the Phase 1 cache's reads over
/// the current documents (`resolution_attest::reader_verdicts`).
fn verdicts_of(corpus: &str) -> Result<HashMap<String, &'static str>, String> {
    let cfg = sovereign_enrichment_catalog::config::EnrichConfig::load(corpus)
        .map_err(|e| format!("the enrichment config of {corpus} cannot be read: {e}"))?
        .ok_or_else(|| format!("{corpus} has no enrichment config"))?;
    let docs = sovereign_enrichment_build::corpus_io::section_documents(&cfg)
        .map_err(|e| format!("the current documents cannot be loaded: {e}"))?;
    let sections = sovereign_enrichment_build::atlas_resolve::reader_sections(&cfg)?;
    let read = ReadDocuments::from_sections(&sections);
    Ok(reader_verdicts(&docs, &read))
}

/// What a lookup is run over now: the records the current documents'
/// metadata projects, who each document names, and the held records no
/// metadata projected.
struct RecordsNow {
    projected: Vec<corpus_engine::enrichment::atlas::Entity>,
    participants: corpus_engine::enrichment::atlas::Participants,
    held: Vec<corpus_engine::enrichment::atlas::Entity>,
    index: TypeIndexOwned,
}

/// A type index over policies it owns.
struct TypeIndexOwned {
    index: corpus_engine::enrichment::ontology::TypeIndex<'static>,
}

impl std::ops::Deref for TypeIndexOwned {
    type Target = corpus_engine::enrichment::ontology::TypeIndex<'static>;
    fn deref(&self) -> &Self::Target {
        &self.index
    }
}

fn records_now(corpus: &str, atoms: &[Value]) -> Result<RecordsNow, String> {
    let cfg = sovereign_enrichment_catalog::config::EnrichConfig::load(corpus)
        .map_err(|e| format!("the enrichment config of {corpus} cannot be read: {e}"))?
        .ok_or_else(|| format!("{corpus} has no enrichment config"))?;
    // Leaked once per run: the index borrows the policies for the run's life.
    let policies: &'static _ = Box::leak(Box::new(
        cfg.ontology
            .as_ref()
            .map(|p| p.policies())
            .unwrap_or_default(),
    ));
    let docs = sovereign_enrichment_build::corpus_io::section_documents(&cfg)
        .map_err(|e| format!("the current documents cannot be loaded: {e}"))?;
    let projection =
        corpus_engine::enrichment::atlas::project_source_atoms(&docs, policies, &cfg.corpus_id)?;
    let held = atoms
        .iter()
        .filter(|a| a["atom_type"] == "Entity")
        .filter_map(|a| serde_json::from_value(a["data"].clone()).ok())
        .collect();
    Ok(RecordsNow {
        projected: projection.atoms,
        participants: projection.participants,
        held,
        index: TypeIndexOwned {
            index: corpus_engine::enrichment::ontology::TypeIndex::from_policies(policies),
        },
    })
}

/// The graph now, beside the documents now: the records store RESOLVE wrote
/// from the current documents, and where the corpus reads its tables.
struct GraphNow {
    /// Entities by id.
    entities: HashMap<String, Value>,
    /// A table relation's stance now, by (relation type, row digest).
    stances: HashMap<(String, String), Option<String>>,
    /// The directory the corpus's tables are read from (its source's), as
    /// RESOLVE reads them (`corpus_io::source_dir`).
    table_base: Option<std::path::PathBuf>,
}

impl GraphNow {
    fn from_atoms(atoms: &[Value], table_base: Option<std::path::PathBuf>) -> Self {
        let mut entities = HashMap::new();
        let mut stances = HashMap::new();
        for a in atoms {
            let d = &a["data"];
            match a["atom_type"].as_str() {
                Some("Entity") => {
                    if let Some(id) = d["id"].as_str() {
                        entities.insert(id.to_string(), d.clone());
                    }
                }
                Some("Relation") => {
                    if let Some(row) = d["attributes"][PIN_ATTRIBUTE]["row_sha256"].as_str() {
                        stances.insert(
                            (
                                d["relation_type"].as_str().unwrap_or_default().to_string(),
                                row.to_string(),
                            ),
                            d["attributes"]["__attestation"]["status"]
                                .as_str()
                                .map(str::to_string),
                        );
                    }
                }
                _ => {}
            }
        }
        Self {
            entities,
            stances,
            table_base,
        }
    }

    /// The table a pin names, where the corpus reads it now: not the path the
    /// pin was read from, which an earlier build may have left behind (ledger
    /// row 24: update 1's relations were judged against cut 0's file).
    fn table_at(&self, pin: &Value) -> Option<String> {
        let table = pin["table"].as_str()?;
        resolution_tables::table_path(table, self.table_base.as_deref())
            .ok()
            .map(|p| p.to_string_lossy().into_owned())
    }
}

/// How a held entity differs from the record now, if it does: its name, type
/// or a declared attribute. Tallies (`document_count`) and the engine's own
/// fields (`__…`) are not the record's content.
fn entity_difference(then: &Value, now: &Value) -> Option<String> {
    for field in ["canonical_name", "entity_type", "description"] {
        if then[field] != now[field] {
            return Some(format!(
                "its {field} was {} and is {} now",
                then[field], now[field]
            ));
        }
    }
    // The names a record is found by are its content as its name is: a
    // document that adds one (a short merge sha beside the full one) changes
    // what a lookup of that name finds (ledger row 26: 26, 10 and 28 changes
    // per update). Their order is not content. `salience` and
    // `first_appearance` move with any added document and are left out, as
    // `document_count` is.
    let names = |v: &Value| -> std::collections::BTreeSet<String> {
        v["aliases"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect()
    };
    let (a, b) = (names(then), names(now));
    if a != b {
        return Some(format!(
            "its aliases gained {:?} and lost {:?}",
            b.difference(&a).collect::<Vec<_>>(),
            a.difference(&b).collect::<Vec<_>>()
        ));
    }
    let content = |v: &Value| -> std::collections::BTreeMap<String, Value> {
        v["attributes"]
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(k, _)| !k.starts_with("__") && k.as_str() != DOCUMENT_COUNT_ATTR)
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    };
    let (a, b) = (content(then), content(now));
    a.keys()
        .chain(b.keys())
        .find(|k| a.get(*k) != b.get(*k))
        .map(|k| {
            format!(
                "its {k} was {} and is {} now",
                a.get(k).map_or("absent".to_string(), Value::to_string),
                b.get(k).map_or("absent".to_string(), Value::to_string)
            )
        })
}

/// The invalidation set of the records held at `from` (`atoms`, `edges`)
/// against the documents `now`; `old_text` gives the text a pin was read
/// from, when the store kept it.
fn judge(
    atoms: &[Value],
    edges: &[Value],
    now: &Now,
    old_text: &dyn Fn(&Value) -> Option<String>,
    record_now: &dyn Fn(&str) -> Option<Value>,
    lookup_now: &dyn Fn(&Lookup) -> Result<Vec<String>, String>,
    verdict_now: &dyn Fn(&str) -> Result<Option<String>, String>,
    graph_now: Option<&GraphNow>,
) -> Value {
    let mut invalid: Vec<Value> = Vec::new();
    let mut not_judged: Vec<Value> = Vec::new();
    let mut gone: HashSet<String> = HashSet::new();
    let mut judged = 0usize;
    let mut verdicts: Vec<(String, &str, &Value, Verdict)> = Vec::new();
    // Each table is read once for all the relations pinned into it.
    let mut tables = resolution_tables::TablesNow::default();
    for atom in atoms {
        let kind = atom["atom_type"].as_str().unwrap_or_default();
        let d = &atom["data"];
        let id = d["id"].as_str().unwrap_or_default().to_string();
        let pin = &d["attributes"][PIN_ATTRIBUTE];
        let verdict = match kind {
            "Claim" => {
                judged += 1;
                let rests = rests_on_now(
                    &d["attributes"][BENCH_DERIVED_ATTRIBUTE],
                    &|doc, ordinal| {
                        now.get(doc)
                            .into_iter()
                            .flatten()
                            .filter(|(o, _, _)| ordinal.is_none_or(|want| *o == want))
                            .map(|(_, sha, _)| sha.clone())
                            .collect()
                    },
                );
                let own = own_pin(d, pin, now, old_text);
                let derived = &d["attributes"][BENCH_DERIVED_ATTRIBUTE];
                let lookups = lookups_of(&d["attributes"], derived);
                let looked = if lookups.is_empty() {
                    Ok(None)
                } else {
                    let failed = std::cell::RefCell::new(None);
                    let why = lookups_now(&lookups, &|l| {
                        lookup_now(l).unwrap_or_else(|e| {
                            failed.borrow_mut().get_or_insert(e);
                            l.matched.clone()
                        })
                    });
                    match failed.into_inner() {
                        Some(e) if why.is_none() => Err(e),
                        _ => Ok(why),
                    }
                };
                // The reader's verdicts its coverage records, judged now.
                let failed = std::cell::RefCell::new(None);
                let reader = verdicts_now(derived, &|doc| {
                    verdict_now(doc).unwrap_or_else(|e| {
                        failed.borrow_mut().get_or_insert(e);
                        None
                    })
                });
                let reader = match (failed.into_inner(), reader) {
                    (_, RestsOn::Unrecorded) => RestsOn::Unrecorded,
                    (Some(e), _) => RestsOn::NotJudged(format!(
                        "its coverage records the reader's verdicts, and the verdicts now cannot be had: {e}"
                    )),
                    (None, v) => v,
                };
                match (rests, looked, reader, own) {
                    (RestsOn::Changed(why), _, _, _) => Verdict::Invalid(why),
                    (_, Ok(Some(why)), _, _) => Verdict::Invalid(why),
                    (_, _, RestsOn::Changed(why), _) => Verdict::Invalid(why),
                    (RestsOn::NotJudged(why), _, _, Verdict::Held) => Verdict::NotJudged(why),
                    (_, Err(e), _, Verdict::Held) => Verdict::NotJudged(format!(
                        "its resolution rests on lookups, and the records now cannot be had: {e}"
                    )),
                    (_, _, RestsOn::NotJudged(why), Verdict::Held) => Verdict::NotJudged(why),
                    (_, _, _, own) => own,
                }
            }
            // A relation a document's field states (spec/ONTOLOGY.md 4.13):
            // it stands while the document's record now still holds the value
            // in the field; the record may have changed elsewhere.
            "Relation" if pin.get("field").is_some() => {
                judged += 1;
                let (doc, field, value) = (
                    pin["document"].as_str().unwrap_or_default(),
                    pin["field"].as_str().unwrap_or_default(),
                    pin["value"].as_str().unwrap_or_default(),
                );
                fn spelled(v: &Value) -> Vec<String> {
                    match v {
                        Value::Array(items) => items.iter().flat_map(spelled).collect(),
                        Value::String(s) => vec![s.clone()],
                        Value::Number(n) => vec![n.to_string()],
                        Value::Bool(b) => vec![b.to_string()],
                        _ => Vec::new(),
                    }
                }
                match record_now(doc) {
                    None => Verdict::Invalid(format!("document {doc} is not in the source now")),
                    Some(r) if spelled(&r[field]).iter().any(|v| v == value) => Verdict::Held,
                    Some(r) => Verdict::Invalid(format!(
                        "document {doc}'s `{field}` no longer holds {value:?}; it holds {}",
                        r.get(field).map_or("nothing".to_string(), Value::to_string)
                    )),
                }
            }
            "Relation" if pin.get("table").is_some() => {
                judged += 1;
                let at = graph_now.and_then(|g| g.table_at(pin));
                match tables
                    .get_at(pin, at.as_deref())
                    .and_then(|now| resolution_tables::table_row_stands(pin, now))
                {
                    Ok(()) => Verdict::Held,
                    Err(why) => Verdict::Invalid(why),
                }
            }
            _ => continue,
        };
        verdicts.push((id, kind, pin, verdict));
    }
    // An entity is judged against the current records store, which RESOLVE
    // rebuilt from the current documents: the same record (its id is its
    // identity's) with the same name, type and declared attributes stands;
    // one gone or changed is invalidated. A tally (`document_count`) moves
    // with any added document and is not the record's content. Before this,
    // no entity was judged: a change whose name moved from its number to its
    // merge commit when a document naming it was added went unlisted, with
    // its edges (ledger row 24).
    if let Some(g) = graph_now {
        for atom in atoms.iter().filter(|a| a["atom_type"] == "Entity") {
            let d = &atom["data"];
            let id = d["id"].as_str().unwrap_or_default().to_string();
            judged += 1;
            let verdict = match g.entities.get(&id) {
                None => Verdict::Invalid("the record is not in the records store now".into()),
                Some(now) => match entity_difference(d, now) {
                    Some(why) => Verdict::Invalid(why),
                    None => Verdict::Held,
                },
            };
            verdicts.push((id, "Entity", &d["attributes"][PIN_ATTRIBUTE], verdict));
        }
    }
    // A relation's stance (`__attestation`: stated, or searched) is derived
    // from the claims a RESOLVE read: it falls with a claim that states it,
    // and with a stance that is not the current one for the same row. Before
    // this, a relation stated by a claim whose quote was edited stood, judged
    // by its table row alone (ledger row 24's derived-conclusion plants).
    let fallen_claims: HashSet<String> = verdicts
        .iter()
        .filter(|(_, k, _, v)| *k == "Claim" && matches!(v, Verdict::Invalid(_)))
        .map(|(id, _, _, _)| id.clone())
        .collect();
    let by_record: HashMap<&str, &Value> = atoms
        .iter()
        .filter_map(|a| Some((a["data"]["id"].as_str()?, &a["data"])))
        .collect();
    for (id, kind, pin, verdict) in verdicts.iter_mut() {
        if *kind != "Relation" || matches!(verdict, Verdict::Invalid(_)) {
            continue;
        }
        let Some(d) = by_record.get(id.as_str()) else {
            continue;
        };
        let stance = &d["attributes"]["__attestation"];
        if let Some(claim) = stance["by"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .find(|c| fallen_claims.contains(*c))
        {
            *verdict = Verdict::Invalid(format!(
                "its stance is stated by {claim}, which is invalidated"
            ));
            continue;
        }
        if let (Some(g), Some(row)) = (graph_now, pin["row_sha256"].as_str()) {
            let then = stance["status"].as_str();
            let key = (
                d["relation_type"].as_str().unwrap_or_default().to_string(),
                row.to_string(),
            );
            match g.stances.get(&key) {
                Some(now) if now.as_deref() != then => {
                    *verdict = Verdict::Invalid(format!(
                        "its stance was {} and is {} now",
                        then.unwrap_or("none"),
                        now.as_deref().unwrap_or("none")
                    ));
                }
                _ => {}
            }
        }
    }
    // A derived side rests on the statements of its subject the bench read:
    // one of them invalidated takes the side with it.
    let by_id: HashMap<&str, &Value> = atoms
        .iter()
        .filter_map(|a| Some((a["data"]["id"].as_str()?, &a["data"])))
        .collect();
    let fallen: Vec<(&str, &str, &str)> = verdicts
        .iter()
        .filter(|(_, _, _, v)| matches!(v, Verdict::Invalid(_)))
        .filter_map(|(id, _, _, _)| {
            let d = by_id.get(id.as_str())?;
            let derived = d["attributes"].get(BENCH_DERIVED_ATTRIBUTE).is_some();
            (!derived).then_some((
                d["id"].as_str()?,
                d["subject"].as_str().unwrap_or_default(),
                d["claim_kind"].as_str().unwrap_or_default(),
            ))
        })
        .collect();
    if !fallen.is_empty() {
        for (id, _, _, verdict) in verdicts.iter_mut() {
            if matches!(verdict, Verdict::Invalid(_)) {
                continue;
            }
            let Some(d) = by_id.get(id.as_str()) else {
                continue;
            };
            let receipt = &d["attributes"][BENCH_DERIVED_ATTRIBUTE];
            if receipt.is_null() {
                continue;
            }
            if let Some(statement) = statement_fallen(d, receipt, &fallen) {
                *verdict = Verdict::Invalid(format!(
                    "it rests on {statement}, a statement of its subject the bench read, which is invalidated"
                ));
            }
        }
    }
    let mut held = 0usize;
    for (id, kind, pin, verdict) in verdicts {
        match verdict {
            Verdict::Held => held += 1,
            Verdict::Invalid(why) => {
                gone.insert(id.clone());
                invalid.push(json!({ "record": id, "kind": kind, "why": why, "pin": pin }));
            }
            Verdict::NotJudged(why) => {
                not_judged.push(json!({ "record": id, "kind": kind, "why": why, "pin": pin }));
            }
        }
    }
    let mut edges_out = Vec::new();
    for e in edges {
        let (s, t) = (
            e["source"].as_str().unwrap_or_default(),
            e["target"].as_str().unwrap_or_default(),
        );
        if gone.contains(s) || gone.contains(t) {
            edges_out.push(json!({
                "edge": e["id"],
                "why": format!("it rests on {}", if gone.contains(s) { s } else { t }),
            }));
        }
    }
    json!({
        "judged": judged,
        "held": held,
        "invalidated": invalid,
        "not_judged": not_judged,
        "edges_invalidated": edges_out,
    })
}

/// The invalidated statement a derived side (`d`, its bench `receipt`)
/// rests on, if any: one its receipt cites as the opinion of the Court, or a
/// statement of its subject of its own kind or a kind the bench searched.
fn statement_fallen<'a>(
    d: &Value,
    receipt: &Value,
    fallen: &[(&'a str, &str, &str)],
) -> Option<&'a str> {
    let subject = d["subject"].as_str()?;
    let court: HashSet<&str> = receipt["court"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| c["claim"].as_str())
        .collect();
    let mut kinds: HashSet<&str> = receipt["coverage"]["rules"]["kinds"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    kinds.extend(d["claim_kind"].as_str());
    fallen
        .iter()
        .find(|(id, s, k)| court.contains(id) || (*s == subject && kinds.contains(k)))
        .map(|(id, _, _)| *id)
}

/// A claim judged at its own pin: whether its quote still stands where it
/// was read.
fn own_pin(
    d: &Value,
    pin: &Value,
    now: &Now,
    old_text: &dyn Fn(&Value) -> Option<String>,
) -> Verdict {
    let document = pin["document"]
        .as_str()
        .or_else(|| d["attributes"]["document_id"].as_str())
        .or_else(|| d["evidence"][0]["source_doc_id"].as_str());
    match document.and_then(|doc| now.get(doc).map(|rows| (doc, rows))) {
        None => Verdict::Invalid(format!(
            "its document {} is gone",
            document.unwrap_or("(none named)")
        )),
        Some((doc, rows)) => {
            let same_text = pin["text_sha256"]
                .as_str()
                .is_some_and(|t| rows.iter().any(|(_, sha, _)| sha == t));
            let spanned = pin["start"].is_number() && pin["end"].is_number();
            let quote = d["quotable_excerpt"]
                .as_str()
                .map(fold)
                .filter(|q| !q.is_empty());
            let stands_now = quote
                .as_ref()
                .is_some_and(|q| rows.iter().any(|(_, _, text)| text.contains(q.as_str())));
            // Whether the quote stood in the text it was read from:
            // a span says so; otherwise the kept revision's text.
            let stood = spanned
                || quote
                    .as_ref()
                    .is_some_and(|q| old_text(pin).is_some_and(|t| fold(&t).contains(q.as_str())));
            if same_text || stands_now {
                Verdict::Held
            } else if stood {
                Verdict::Invalid(format!("its quote no longer stands in {doc}"))
            } else {
                Verdict::NotJudged(format!(
                    "{doc} changed, and the claim's quote did not stand in the text it was read from, so where it rests cannot be told"
                ))
            }
        }
    }
}

enum Verdict {
    Held,
    Invalid(String),
    NotJudged(String),
}

/// The text a document pin was read from, from the index's current rows or
/// its kept revisions, by the pin's `text_sha256`.
fn old_text(root: &Path, pin: &Value) -> Option<String> {
    let sha = kernel_types::Sha256Hash::from_hex(pin["text_sha256"].as_str()?)?;
    let names = HashSet::from([sha]);
    if let Some(row) = corpus_index::index::revision_rows(root, &names)
        .ok()?
        .into_iter()
        .next()
    {
        return Some(row.text);
    }
    let mut found = None;
    let _ = corpus_index::index::for_each_document_row(root, |row| {
        if found.is_none() && row.text_sha256 == sha {
            found = Some(row.text.clone());
        }
        Ok(())
    });
    found
}

pub(crate) fn render(out: &Value) -> String {
    let n = out["invalidated"].as_array().map_or(0, Vec::len);
    let mut s = format!(
        "from {} to {}: {} record(s) judged, {} held, {n} invalidated, {} edge(s) with them\n",
        out["from"].as_str().unwrap_or("?"),
        out["to"].as_str().unwrap_or("?"),
        out["judged"],
        out["held"],
        out["edges_invalidated"].as_array().map_or(0, Vec::len),
    );
    for r in out["invalidated"].as_array().into_iter().flatten() {
        s.push_str(&format!(
            "  {} ({}): {}\n",
            r["record"].as_str().unwrap_or("?"),
            r["kind"].as_str().unwrap_or("?"),
            r["why"].as_str().unwrap_or("?")
        ));
    }
    s
}

#[cfg(test)]
mod tests {
    //! Promise 5 on a derived side: in the set when a text it rests on
    //! changes, and only then. Watched red on a plant (the rests-on check
    //! dropped from `judge`: the dissent added to o1 left Ann's side out, and
    //! the edit to the Court's sentence left it not judged).
    use super::*;
    use corpus_engine::enrichment::atlas::resolution_derived::lookups;

    const R1: &str = "REPORT. Decided June 1, 1955. CY delivered the opinion of the Court.";
    const O1: &str = "DEE dissents.";
    const T1: &str = "ARGUMENT. ANN asked counsel a question.";

    fn sha(t: &str) -> String {
        kernel_types::Sha256Hash::of_str(t).to_hex()
    }

    /// Ann's derived side, resting on r1 (the opinion of the Court) and o1
    /// (a paper the rules read), and Dee's stated vote in o1.
    fn atoms() -> Vec<Value> {
        vec![
            json!({"atom_type": "Claim", "data": {
                "id": "claim-bench-ann",
                "attributes": {
                    PIN_ATTRIBUTE: {"document": "r1", "text_sha256": sha(R1), "receipts": ["s-court"]},
                    BENCH_DERIVED_ATTRIBUTE: {"derivation": "bench", "rests_on": [
                        {"document": "o1", "text_sha256": sha(O1)},
                        {"document": "r1", "text_sha256": sha(R1)},
                    ]},
                },
            }}),
            json!({"atom_type": "Claim", "data": {
                "id": "s-dee",
                "quotable_excerpt": "DEE dissents.",
                "attributes": {
                    PIN_ATTRIBUTE: {"document": "o1", "text_sha256": sha(O1), "start": 0, "end": 13},
                },
            }}),
        ]
    }

    fn set(r1: &str, o1: &str, t1: &str) -> Value {
        let now: Now = [("r1", r1), ("o1", o1), ("t1", t1)]
            .into_iter()
            .map(|(d, t)| (d.to_string(), vec![(0, sha(t), fold(t))]))
            .collect();
        judge(
            &atoms(),
            &[],
            &now,
            &|_| None,
            &|_| None,
            &|l| Ok(l.matched.clone()),
            &|_| Ok(None),
            None,
        )
    }

    fn records(v: &Value, key: &str) -> Vec<String> {
        v[key]
            .as_array()
            .into_iter()
            .flatten()
            .map(|r| r["record"].as_str().unwrap_or("?").to_string())
            .collect()
    }

    #[test]
    fn a_derived_side_is_in_the_set_when_a_text_it_rests_on_changes_and_only_then() {
        let out = set(R1, O1, T1);
        assert_eq!(out["held"], 2, "{out}");

        // "MR. JUSTICE ANN dissents." added to another paper the rules read.
        let out = set(R1, "DEE dissents. ANN dissents.", T1);
        assert_eq!(records(&out, "invalidated"), ["claim-bench-ann"], "{out}");
        assert!(
            out["invalidated"][0]["why"]
                .as_str()
                .is_some_and(|w| w.contains("text of o1")),
            "{out}"
        );

        // A transcript nothing rests on.
        let out = set(R1, O1, "ARGUMENT. ANN dissents from counsel.");
        assert_eq!(records(&out, "invalidated"), Vec::<String>::new(), "{out}");
        assert_eq!(out["held"], 2, "{out}");

        // The opinion of the Court's sentence.
        let out = set(
            "REPORT. Decided June 1, 1955. CY delivered an opinion.",
            O1,
            T1,
        );
        assert_eq!(records(&out, "invalidated"), ["claim-bench-ann"], "{out}");
        assert!(
            out["invalidated"][0]["why"]
                .as_str()
                .is_some_and(|w| w.contains("text of r1")),
            "{out}"
        );
        assert_eq!(records(&out, "not_judged"), Vec::<String>::new(), "{out}");
    }

    /// Thomas's vote, unresolved, rests on two lookups that matched nothing;
    /// a derived side of the same case rests on its seat's lookup and, as a
    /// side the bench derived, on the case's votes.
    fn resolution_atoms() -> Vec<Value> {
        let none = json!([
            {"of": "person", "by": "sourced", "key": "thomas", "matched": []},
            {"of": "person", "by": "name", "key": "thomas", "matched": []},
        ]);
        vec![
            json!({"atom_type": "Claim", "data": {
                "id": "v-thomas", "subject": "c1", "claim_kind": "vote",
                "quotable_excerpt": "DEE dissents.",
                "attributes": {
                    PIN_ATTRIBUTE: {"document": "o1", "text_sha256": sha(O1), "start": 0, "end": 13},
                    "__resolve_lookups": {"justice": none},
                },
            }}),
            json!({"atom_type": "Claim", "data": {
                "id": "claim-bench-ann", "subject": "c1", "claim_kind": "vote",
                "attributes": {
                    PIN_ATTRIBUTE: {"document": "r1", "text_sha256": sha(R1), "receipts": ["s-court"]},
                    BENCH_DERIVED_ATTRIBUTE: {"derivation": "bench", "subject": "c1",
                        "rests_on": [{"document": "r1", "text_sha256": sha(R1)}],
                        "lookups": [{"of": "person", "by": "identity", "key": "ann@c", "matched": ["p-ann"]}],
                    },
                },
            }}),
        ]
    }

    fn resolution_set(now_of: &dyn Fn(&Lookup) -> Result<Vec<String>, String>) -> Value {
        let now: Now = [("r1", R1), ("o1", O1)]
            .into_iter()
            .map(|(d, t)| (d.to_string(), vec![(0, sha(t), fold(t))]))
            .collect();
        let edges = [json!({"id": "e1", "source": "v-thomas", "target": "c1"})];
        judge(
            &resolution_atoms(),
            &edges,
            &now,
            &|_| None,
            &|_| None,
            now_of,
            &|_| Ok(None),
            None,
        )
    }

    /// Promise 5 on a resolution (ledger row 11's miss in miniature): no
    /// text changes, and a held record is in the set exactly when a lookup it
    /// rests on now matches another set of records, with its edges; a
    /// derived side goes with a vote of its case, or with its seat's lookup.
    /// Watched red on a plant (the lookups dropped from `judge`'s verdict:
    /// the filled absence left the set empty).
    #[test]
    fn a_resolution_is_in_the_set_when_a_lookup_it_rests_on_now_matches_other_records() {
        let out = resolution_set(&|l| Ok(l.matched.clone()));
        assert_eq!(out["held"], 2, "{out}");
        assert_eq!(records(&out, "invalidated"), Vec::<String>::new());

        // The 2002 papers project Thomas and give him the name.
        let out = resolution_set(&|l| {
            Ok(if l.key == "thomas" && l.by == lookups::By::Name {
                vec!["p-thomas".into()]
            } else {
                l.matched.clone()
            })
        });
        assert_eq!(
            records(&out, "invalidated"),
            ["v-thomas", "claim-bench-ann"],
            "{out}"
        );
        let why = out["invalidated"][0]["why"].as_str().unwrap();
        assert!(
            why.contains("\"thomas\"") && why.contains("p-thomas"),
            "{why}"
        );
        assert!(
            out["invalidated"][1]["why"]
                .as_str()
                .is_some_and(|w| w.contains("v-thomas")),
            "{out}"
        );
        assert_eq!(out["edges_invalidated"][0]["edge"], "e1", "{out}");

        // A second record with Ann's handle: the seat's lookup alone.
        let out = resolution_set(&|l| {
            Ok(if l.key == "ann@c" {
                vec!["p-ann".into(), "p-ann-2".into()]
            } else {
                l.matched.clone()
            })
        });
        assert_eq!(records(&out, "invalidated"), ["claim-bench-ann"], "{out}");

        // The records now cannot be had: not judged, never held.
        let out = resolution_set(&|_| Err("no config".into()));
        assert_eq!(
            records(&out, "not_judged"),
            ["v-thomas", "claim-bench-ann"],
            "{out}"
        );
        assert_eq!(out["held"], 0, "{out}");
    }

    /// Two sides of one case whose coverage records the reader's verdicts,
    /// and nothing else: their texts and lookups stand throughout.
    fn verdict_atoms(reader: Value) -> Vec<Value> {
        ["claim-bench-ann", "claim-bench-bob"]
            .iter()
            .map(|id| {
                json!({"atom_type": "Claim", "data": {
                    "id": id, "subject": "c1", "claim_kind": "vote",
                    "attributes": {
                        PIN_ATTRIBUTE: {"document": "r1", "text_sha256": sha(R1), "receipts": ["s-court"]},
                        BENCH_DERIVED_ATTRIBUTE: {"derivation": "bench", "subject": "c1",
                            "rests_on": [{"document": "r1", "text_sha256": sha(R1)}, {"document": "o1", "text_sha256": sha(O1)}],
                            "coverage": {"record": "c1", "documents": 2, "reader": reader},
                        },
                    },
                }})
            })
            .collect()
    }

    fn verdict_set(
        reader: Value,
        verdict_now: &dyn Fn(&str) -> Result<Option<String>, String>,
    ) -> Value {
        let now: Now = [("r1", R1), ("o1", O1)]
            .into_iter()
            .map(|(d, t)| (d.to_string(), vec![(0, sha(t), fold(t))]))
            .collect();
        judge(
            &verdict_atoms(reader),
            &[],
            &now,
            &|_| None,
            &|_| None,
            &|l| Ok(l.matched.clone()),
            verdict_now,
            None,
        )
    }

    /// Promise 5 on the reader's verdicts (ledger row 12's miss in
    /// miniature): no text and no lookup changes. A side whose coverage
    /// recorded no read of a paper (its window's read failed) is in the set
    /// before the next extract reads it, and after; one whose recorded
    /// verdict on a paper now differs is in it; one whose verdicts all stand
    /// is not. Watched red on a plant (`verdicts_now` dropped from `judge`'s
    /// verdict: the set was empty with o1 unread).
    #[test]
    fn a_derived_side_is_in_the_set_when_the_reader_verdict_its_coverage_records_is_due_or_changed()
    {
        let unread = json!({"judged": ["r1"], "no read": ["o1"]});
        let read = json!({"judged": ["o1", "r1"]});
        let as_now = |o1: &'static str| {
            move |d: &str| Ok(Some(if d == "o1" { o1 } else { "read" }.to_string()))
        };

        // Before the next extract: o1 still has no read, and a read is due.
        let out = verdict_set(unread.clone(), &as_now("no read"));
        assert_eq!(
            records(&out, "invalidated"),
            ["claim-bench-ann", "claim-bench-bob"],
            "{out}"
        );
        let why = out["invalidated"][0]["why"].as_str().unwrap();
        assert!(why.contains("no read of o1"), "{why}");
        // After it read o1.
        let out = verdict_set(unread, &as_now("read"));
        assert_eq!(records(&out, "invalidated").len(), 2, "{out}");

        // Every verdict stands: nothing; nor when a re-read gives o1 another
        // judged verdict (a read difference, not a change to the coverage).
        let out = verdict_set(read.clone(), &as_now("read"));
        assert_eq!(records(&out, "invalidated"), Vec::<String>::new(), "{out}");
        assert_eq!(out["held"], 2, "{out}");
        let out = verdict_set(read.clone(), &as_now("nothing applicable"));
        assert_eq!(records(&out, "invalidated"), Vec::<String>::new(), "{out}");

        // A verdict moved (a read the store no longer holds).
        let out = verdict_set(read.clone(), &as_now("no read"));
        assert_eq!(records(&out, "invalidated").len(), 2, "{out}");
        let why = out["invalidated"][0]["why"].as_str().unwrap();
        assert!(why.contains("o1 (judged, now no read)"), "{why}");

        // The verdicts now cannot be had: not judged, never held.
        let out = verdict_set(read, &|_| Err("no cache".into()));
        assert_eq!(records(&out, "not_judged").len(), 2, "{out}");
        assert_eq!(out["held"], 0, "{out}");
    }

    /// Ledger row 24's three misses in miniature. An entity is judged against
    /// the records store now (a change whose name moved is in the set, with
    /// its edges; one whose tally alone moved is not); a relation whose stance
    /// a claim states falls with the claim; a table is read where the corpus
    /// reads it now, not at the pin's old path.
    #[test]
    fn entities_stances_and_the_current_table_are_judged() {
        let dir = tempfile::tempdir().unwrap();
        let row = "change,issue\n7,1\n";
        std::fs::write(dir.path().join("fixes.csv"), row).unwrap();
        let rows = corpus_engine::records::rows_of(&dir.path().join("fixes.csv")).unwrap();
        let pin = json!({ "table": "fixes.csv", "path": "/nowhere/fixes.csv",
            "table_sha256": sha(row), "row": 1,
            "row_sha256": resolution_tables::row_sha256(&rows[0]) });
        let quote = "fixed by #7";
        let atoms = vec![
            json!({ "atom_type": "Entity", "data": { "id": "e-change", "entity_type": "change",
                "canonical_name": "7", "attributes": { "handle": "7@c", "document_count": 1 } } }),
            json!({ "atom_type": "Entity", "data": { "id": "e-issue", "entity_type": "issue",
                "canonical_name": "1", "attributes": { "number": "1", "document_count": 1 } } }),
            json!({ "atom_type": "Claim", "data": { "id": "c1", "quotable_excerpt": quote,
                "attributes": { PIN_ATTRIBUTE: { "document": "d1", "text_sha256": sha(quote),
                    "start": 0, "end": 11 } } } }),
            json!({ "atom_type": "Relation", "data": { "id": "r1", "relation_type": "fixes",
                "attributes": { PIN_ATTRIBUTE: pin.clone(),
                    "__attestation": { "status": "stated", "by": ["c1"] } } } }),
        ];
        let edges = vec![
            json!({ "id": "g1", "source": "r1", "target": "e-change" }),
            json!({ "id": "g2", "source": "r1", "target": "e-issue" }),
        ];
        let graph = |name: &str| {
            let mut now = atoms.clone();
            now[0]["data"]["canonical_name"] = json!(name);
            now[1]["data"]["attributes"]["document_count"] = json!(5);
            GraphNow::from_atoms(&now, Some(dir.path().to_path_buf()))
        };
        let docs = |t: &str| -> Now {
            [("d1".to_string(), vec![(0, sha(t), fold(t))])]
                .into_iter()
                .collect()
        };
        let run = |t: &str, g: &GraphNow| {
            judge(
                &atoms,
                &edges,
                &docs(t),
                &|_| None,
                &|_| None,
                &|l| Ok(l.matched.clone()),
                &|_| Ok(None),
                Some(g),
            )
        };
        let set = |v: &Value| records(v, "invalidated");

        let held = run(quote, &graph("7"));
        assert!(set(&held).is_empty(), "nothing moved but a tally: {held}");
        assert_eq!(held["judged"], json!(4), "the entities are judged too");

        let renamed = run(quote, &graph("deadbeef"));
        assert_eq!(set(&renamed), ["e-change"], "{renamed}");
        assert_eq!(renamed["edges_invalidated"].as_array().unwrap().len(), 1);

        // A name it is found by added (ledger row 26), and the same names in
        // another order (not content), and a salience moved (a tally).
        let mut now = atoms.clone();
        now[0]["data"]["aliases"] = json!(["7a3f", "7a3f9c0d"]);
        let mut held_atoms = atoms.clone();
        held_atoms[0]["data"]["aliases"] = json!(["7a3f9c0d"]);
        let alias_run = |n: &[Value]| {
            let g = GraphNow::from_atoms(n, Some(dir.path().to_path_buf()));
            judge(
                &held_atoms,
                &edges,
                &docs(quote),
                &|_| None,
                &|_| None,
                &|l| Ok(l.matched.clone()),
                &|_| Ok(None),
                Some(&g),
            )
        };
        assert_eq!(set(&alias_run(&now)), ["e-change"], "an alias added");
        now[0]["data"]["aliases"] = json!(["7a3f9c0d"]);
        now[0]["data"]["salience"] = json!(0.5);
        assert!(
            set(&alias_run(&now)).is_empty(),
            "same names, a tally moved"
        );

        let edited = run("fixed not by #7", &graph("7"));
        assert_eq!(
            set(&edited),
            ["c1", "r1"],
            "the claim and the relation it states: {edited}"
        );

        std::fs::write(dir.path().join("fixes.csv"), "change,issue\n8,1\n").unwrap();
        let row_gone = run(quote, &graph("7"));
        assert_eq!(
            set(&row_gone),
            ["r1"],
            "the current table, not the pin's path: {row_gone}"
        );
    }

    /// A relation a document's field states (spec/ONTOLOGY.md 4.13) stands
    /// while the document's record still holds the value in the field: a
    /// change elsewhere in the record leaves it held; the value gone from the
    /// field, or the document gone, invalidates it.
    #[test]
    fn a_field_relation_stands_while_its_documents_field_holds_the_value() {
        let atoms = vec![json!({"atom_type": "Relation", "data": {
            "id": "relation-0002",
            "attributes": { PIN_ATTRIBUTE: {
                "document": "change:8", "record_sha256": "old", "field": "closes", "value": "6" } } } })];
        let now: Now = HashMap::new();
        let run = |record: Option<Value>| {
            judge(
                &atoms,
                &[],
                &now,
                &|_| None,
                &|doc| (doc == "change:8").then(|| record.clone()).flatten(),
                &|l| Ok(l.matched.clone()),
                &|_| Ok(None),
                None,
            )
        };
        let held = run(Some(
            json!({"closes": [6, 9], "title": "Fix the docs, again"}),
        ));
        assert_eq!(
            records(&held, "invalidated"),
            Vec::<String>::new(),
            "{held}"
        );
        let moved = run(Some(json!({"closes": [9]})));
        assert_eq!(records(&moved, "invalidated"), ["relation-0002"], "{moved}");
        assert!(
            moved["invalidated"][0]["why"]
                .as_str()
                .unwrap()
                .contains("no longer holds \"6\""),
            "{moved}"
        );
        let gone = run(None);
        assert_eq!(records(&gone, "invalidated"), ["relation-0002"], "{gone}");
    }
}
