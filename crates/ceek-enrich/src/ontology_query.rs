// SPDX-License-Identifier: AGPL-3.0-or-later
//! `ceek-enrich ontology query`, `ontology grammar` and `ontology table`: the typed query
//! (`understanding_atlas::atlas_traversal::typed`) over an installed atlas.
//!
//! Why: the typed query is the engine's one decider for "which atoms of a
//! declared type", with its vocabulary check, its matcher, tally and sum, and
//! a cited answer table. It was ported and tested but no verb ran it, so a
//! caller wanting "the cases in which Justice X dissented" built its own
//! path beside the engine (the whole-game study's G: a name regex and a
//! record's whole view in one prompt). `grammar` prints what a model writes a
//! query against: the corpus's declared ontology as documentation, the
//! grammar, and the JSON schema. `query` runs one and prints the table, each
//! row with the documents and quotes of its evidence. `table` prints the whole
//! graph compactly, each claim as `query` cites it.

use std::collections::HashMap;

use corpus_engine::atlas_traversal::engine::AtlasView;
use corpus_engine::atlas_traversal::typed::{self, TypedQuery};
use corpus_engine::enrichment::atlas::atoms::AtomEnvelope;
use corpus_engine::enrichment::atlas::resolution_rules::PIN_ATTRIBUTE;
use corpus_engine_atlas_reader::bundle::read_atlas;
use serde_json::{Value, json};
use sha2::Digest;
use sovereign_enrichment_catalog::paths;
use understanding_atlas::atlas_traversal::typed_prompt::query_grammar;
use understanding_vocab::ontology::tenure::BENCH_DERIVED_ATTRIBUTE;

mod multi;

const QUERY_USAGE: &str = "usage: ceek-enrich ontology query <corpus> '<typed query JSON>' | --file <path> [--json] [--snapshot <source snapshot sha256>] [--name-match exact|loose]";

/// The records store as it stood at source snapshot `snapshot`: the family
/// `refresh` archived under `revisions/snapshots/<snapshot>/<archive>/`,
/// restored into a scratch directory so the store itself is never written.
/// Why: before this, the archived claims were kept only as a file that no query
/// read (EVIDENCE_GOALS.md promise 2, its degenerate case). A snapshot the
/// store does not hold is refused, and the query never falls back to the
/// current store. The vocabulary (`ontology.json`) is the current recipe's,
/// because the family holds only atoms and edges.
fn snapshot_atlas(
    index_root: &std::path::Path,
    snapshot: &str,
) -> Result<(tempfile::TempDir, Value, String), String> {
    if snapshot.len() != 64 || !snapshot.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!(
            "--snapshot `{snapshot}` is not a sha256 source snapshot"
        ));
    }
    let snapshots = index_root.join("revisions").join("snapshots");
    let held = |dir: &std::path::Path| -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().is_dir())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    };
    let archives = held(&snapshots.join(snapshot));
    let archive = match archives.as_slice() {
        [one] => one,
        [] => {
            return Err(format!(
                "the store holds no archive for source snapshot {snapshot}; it holds {:?}",
                held(&snapshots)
            ));
        }
        many => {
            return Err(format!(
                "source snapshot {snapshot} has {} archives {many:?}; this build reads one",
                many.len()
            ));
        }
    };
    let archive_dir = snapshots.join(snapshot).join(archive);
    let record: Value = std::fs::read(archive_dir.join("archive.json"))
        .map_err(|e| format!("{}: {e}", archive_dir.join("archive.json").display()))
        .and_then(|b| serde_json::from_slice(&b).map_err(|e| format!("archive.json: {e}")))?;
    let scratch = tempfile::tempdir().map_err(|e| format!("scratch directory: {e}"))?;
    corpus_engine::ontology::restore_atlas(&archive_dir, "atlas", scratch.path())
        .map_err(|e| format!("archive {archive} of source snapshot {snapshot}: {e}"))?;
    // The vocabulary the archive was resolved under, which refresh keeps beside
    // it (ARCHIVED_VOCABULARY); an older archive has none, and the current
    // recipe's stands in, said in `as_of.vocabulary`.
    let mut record = record;
    let archived = archive_dir.join(crate::ARCHIVED_VOCABULARY);
    let current = index_root.join("atlas").join("ontology.json");
    let (vocabulary, from) = if archived.is_file() {
        (Some(archived), "archived with the snapshot")
    } else if current.is_file() {
        (Some(current), "the current store's: the archive kept none")
    } else {
        (
            None,
            "none: neither the archive nor the current store holds one",
        )
    };
    if let Some(v) = vocabulary {
        std::fs::copy(&v, scratch.path().join("ontology.json"))
            .map_err(|e| format!("{}: {e}", v.display()))?;
    }
    record["vocabulary"] = json!(from);
    Ok((scratch, record, archive.clone()))
}
const GRAMMAR_USAGE: &str = "usage: ceek-enrich ontology grammar <corpus> [--json]";

/// `ontology grammar <corpus> [--json]`.
pub fn grammar(args: &[String]) -> i32 {
    let json_out = args.iter().any(|a| a == "--json");
    let positional: Vec<&String> = args.iter().filter(|a| *a != "--json").collect();
    let [corpus] = positional.as_slice() else {
        eprintln!("{GRAMMAR_USAGE}");
        return 2;
    };
    let atlas_dir = paths::index_root(corpus).join("atlas");
    let Some(policies) = corpus_engine_atlas_reader::raw::read_atlas_ontology(&atlas_dir)
        .map(|f| f.policies)
        .filter(|p| p.has_declarations())
    else {
        eprintln!(
            "error: {} declares no ontology, so a typed query has no types",
            atlas_dir.display()
        );
        return 1;
    };
    let g = query_grammar(&policies);
    if json_out {
        println!(
            "{}",
            json!({ "documentation": g.documentation, "schema": g.schema })
        );
    } else {
        println!("{}", g.documentation);
    }
    0
}

/// `ontology query <corpus> '<json>' | --file <path> [--json]`.
pub fn query(args: &[String]) -> i32 {
    if args.iter().any(|arg| arg == "--corpora") {
        return multi::query(args);
    }
    let mut json_out = false;
    let mut file: Option<&str> = None;
    let mut snapshot: Option<&str> = None;
    let mut positional: Vec<&str> = Vec::new();
    let mut matching = typed::NameMatch::default();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => json_out = true,
            "--file" => {
                let Some(f) = args.get(i + 1) else {
                    eprintln!("{QUERY_USAGE}");
                    return 2;
                };
                file = Some(f);
                i += 1;
            }
            "--name-match" => {
                match args.get(i + 1).map(String::as_str).map(name_match) {
                    Some(Ok(m)) => matching = m,
                    Some(Err(e)) => {
                        eprintln!("error: {e}");
                        return 2;
                    }
                    None => {
                        eprintln!("{QUERY_USAGE}");
                        return 2;
                    }
                }
                i += 1;
            }
            "--snapshot" => {
                let Some(s) = args.get(i + 1) else {
                    eprintln!("{QUERY_USAGE}");
                    return 2;
                };
                snapshot = Some(s);
                i += 1;
            }
            other if other.starts_with("--") => {
                eprintln!("error: unexpected argument `{other}`\n{QUERY_USAGE}");
                return 2;
            }
            other => positional.push(other),
        }
        i += 1;
    }
    let text = match (positional.as_slice(), file) {
        ([_corpus], Some(f)) => match std::fs::read_to_string(f) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("error: {f}: {e}");
                return 1;
            }
        },
        ([_corpus, q], None) => q.to_string(),
        _ => {
            eprintln!("{QUERY_USAGE}");
            return 2;
        }
    };
    let corpus = positional[0];
    let q: TypedQuery = match serde_json::from_str(&text) {
        Ok(q) => q,
        Err(e) => {
            eprintln!("error: the query is not a typed query: {e}");
            return 2;
        }
    };
    let out = match query_value(corpus, &q, snapshot, matching) {
        Ok(out) => out,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    if json_out {
        println!("{out}");
    } else {
        print!("{}", render(&out));
    }
    if out["refusal"] == crate::coverage::QUERY_INVALID {
        return crate::coverage::EXIT_QUERY_INVALID;
    }
    0
}

/// One typed query over `corpus`'s installed store (at `snapshot`, when
/// given), as the value `ontology query --json` prints: the rows, the answer
/// word or the refusal, the coverage record, and each cite's pin, currency,
/// lifetime and citation token. Why a value: the CLI and the MCP door
/// (`mcp.rs`) answer through this one path, so a door answer is the CLI's.
/// `Err` is a store that could not be read, never a refusal: a query the
/// store refuses is `Ok` with `refusal` set.
/// `--name-match`'s value: `exact` (the folded name only) or `loose` (the
/// default: the fallback rules when the exact name matches nothing).
pub fn name_match(v: &str) -> Result<typed::NameMatch, String> {
    match v {
        "exact" => Ok(typed::NameMatch::Exact),
        "loose" => Ok(typed::NameMatch::Loose),
        other => Err(format!("--name-match `{other}` is not exact or loose")),
    }
}

/// [`query_value_asked`] with no question: the query's negations are not
/// checked against one, and a query that has any says so in its notes.
pub fn query_value(
    corpus: &str,
    q: &TypedQuery,
    snapshot: Option<&str>,
    matching: typed::NameMatch,
) -> Result<Value, String> {
    query_value_asked(corpus, q, None, snapshot, matching)
}

/// One typed query, as [`query_value`], answering `question` when it is
/// known: each negated condition must then cite the question's words that
/// ask for it ([`TypedQuery::unasked_negation`]), or the query is refused
/// `query_invalid` before it runs.
pub fn query_value_asked(
    corpus: &str,
    q: &TypedQuery,
    question: Option<&str>,
    snapshot: Option<&str>,
    matching: typed::NameMatch,
) -> Result<Value, String> {
    let Some(variants) = one_subject_each(q) else {
        return query_value_one(corpus, q, question, snapshot, matching);
    };
    // A statement has one subject: each named subject is asked alone, and
    // the answers are joined.
    let mut each = Vec::new();
    for (name, v) in &variants {
        each.push((
            name.clone(),
            query_value_one(corpus, v, question, snapshot, matching)?,
        ));
    }
    Ok(join_subjects(q, each))
}

/// When `q` names two or more different records through one `<kind>.subject`
/// relation at its top level (not negated), the query once per named record,
/// each keeping that one of them; `None` otherwise. Why: a statement has one
/// subject, so "positions of Marx and Engels" written as two subject
/// conditions matched nothing by its form, and with every document read the
/// empty answer came back `searched, not found` while Marx's and Engels's
/// positions on private property are in the store (communist-manifesto-doc,
/// 2026-12-07). Read as each, the question gets what the record states of
/// either, and the answer says it was read so.
fn one_subject_each(q: &TypedQuery) -> Option<Vec<(String, TypedQuery)>> {
    fn named(r: &typed::RelationConstraint) -> Option<&str> {
        (r.relation.ends_with(".subject") && !r.negate)
            .then_some(r.other_name.as_deref())
            .flatten()
    }
    let mut by_relation: std::collections::BTreeMap<&str, Vec<&str>> = Default::default();
    for r in &q.relations {
        if let Some(n) = named(r) {
            let names = by_relation.entry(r.relation.as_str()).or_default();
            if !names.contains(&n) {
                names.push(n);
            }
        }
    }
    let (relation, names) = by_relation.into_iter().find(|(_, n)| n.len() > 1)?;
    Some(
        names
            .iter()
            .map(|keep| {
                let relations = q
                    .relations
                    .iter()
                    .filter(|r| {
                        r.relation != relation || named(r).is_none() || named(r) == Some(*keep)
                    })
                    .cloned()
                    .collect();
                (
                    (*keep).to_string(),
                    TypedQuery {
                        relations,
                        ..q.clone()
                    },
                )
            })
            .collect(),
    )
}

/// One answer from the answers to each named subject: every row of each
/// (once), `stated` when any is, else the shared word when they agree, else
/// `not searched`; each one's word and why in `answer_why`, each one's notes,
/// and each joint record once.
fn join_subjects(q: &TypedQuery, each: Vec<(String, Value)>) -> Value {
    let words: Vec<&str> = each
        .iter()
        .map(|(_, o)| o["answer"].as_str().or(o["refusal"].as_str()).unwrap_or(""))
        .collect();
    let names: Vec<&str> = each.iter().map(|(n, _)| n.as_str()).collect();
    let mut out = each[0].1.clone();
    if let Some(refused) = each.iter().find(|(_, o)| !o["refusal"].is_null()) {
        return refused.1.clone();
    }
    let mut rows: Vec<Value> = Vec::new();
    let mut notes: Vec<Value> = Vec::new();
    let mut joint: Vec<Value> = Vec::new();
    for (_, o) in &each {
        for r in o["rows"].as_array().into_iter().flatten() {
            if !rows.iter().any(|x| x["atom_id"] == r["atom_id"]) {
                rows.push(r.clone());
            }
        }
        for n in o["notes"].as_array().into_iter().flatten() {
            if !notes.contains(n) {
                notes.push(n.clone());
            }
        }
        for j in o["joint_records"].as_array().into_iter().flatten() {
            if !joint.iter().any(|x| x["record"] == j["record"]) {
                joint.push(j.clone());
            }
        }
    }
    let answer = if words.contains(&crate::coverage::STATED) {
        crate::coverage::STATED
    } else if words.iter().all(|w| *w == words[0]) {
        words[0]
    } else {
        crate::coverage::NOT_SEARCHED
    };
    let why: Vec<String> = each
        .iter()
        .map(|(n, o)| {
            format!(
                "for '{n}': {} ({})",
                o["answer"].as_str().unwrap_or(""),
                o["answer_why"].as_str().unwrap_or("")
            )
        })
        .collect();
    notes.insert(
        0,
        json!(format!(
            "a {} has one subject, so the query's subject conditions naming {} are read as each in turn, and the answer holds what the record states of any of them.",
            q.target_type,
            names.iter().map(|n| format!("'{n}'")).collect::<Vec<_>>().join(" and ")
        )),
    );
    out["matched"] = json!(rows.len());
    out["rows"] = json!(rows);
    out["notes"] = json!(notes);
    out["answer"] = json!(answer);
    out["answer_why"] = json!(why.join("; "));
    out["asked_as"] = json!(format!(
        "each of: {}",
        each.iter()
            .map(|(_, o)| o["asked_as"].as_str().unwrap_or("").to_string())
            .collect::<Vec<_>>()
            .join(" | ")
    ));
    if joint.is_empty() {
        out.as_object_mut().map(|m| m.remove("joint_records"));
    } else {
        out["joint_records"] = json!(joint);
    }
    out
}

fn query_value_one(
    corpus: &str,
    q: &TypedQuery,
    question: Option<&str>,
    snapshot: Option<&str>,
    matching: typed::NameMatch,
) -> Result<Value, String> {
    let index_root = paths::index_root(corpus);
    let (_scratch, as_of, atlas_dir, archive) = match snapshot {
        None => (None, None, index_root.join("atlas"), None),
        Some(s) => {
            let (scratch, record, archive) = snapshot_atlas(&index_root, s)?;
            let dir = scratch.path().to_path_buf();
            (Some(scratch), Some(record), dir, Some(archive))
        }
    };
    let (atoms, edges, policies) = read_atlas(&atlas_dir)?;
    let unasked = question.and_then(|text| q.unasked_negation(text));
    let (mut out, reach) = match unasked {
        Some(why) => (
            json!({ "hit": false, "headline": why, "matched": 0, "rows": [], "notes": [] }),
            typed::Reach {
                target_type: q.target_type.clone(),
                refused: Some(why),
                ..typed::Reach::default()
            },
        ),
        None => run_matched(q, &atoms, &edges, policies.as_ref(), matching),
    };
    if question.is_none() && q.without_negations().is_some() {
        if let Some(notes) = out["notes"].as_array_mut() {
            notes.push(json!(
                "no question came with this query, so its negations were not checked against the words that ask for them."
            ));
        }
    }
    let rows = out["rows"].as_array().map_or(0, Vec::len);
    let (mut answer, mut why, mut coverage) =
        crate::coverage::answer(corpus, &atlas_dir, &atoms, &reach, rows)
            .map_err(|e| format!("the coverage record could not be built: {e}"))?;
    if answer == crate::coverage::SEARCHED_NOT_FOUND {
        // What the query asks for before it excludes anything or picks one
        // value of a listed attribute; both together, since a stray negation
        // and a listed value each hide what the other would show.
        let index = policies
            .as_ref()
            .map(corpus_engine::enrichment::ontology::TypeIndex::from_policies);
        let picked = |t: &str, f: &typed::AttrFilter| {
            index
                .as_ref()
                .is_some_and(|i| picks_a_listed_value(i, t, f))
        };
        let unnegated = q.without_negations();
        let base = unnegated.clone().unwrap_or_else(|| q.clone());
        let any_value = base.without_filters(&picked);
        let by = Taken {
            negations: unnegated.is_some(),
            listed_values: any_value.is_some(),
        };
        if let Some(core) = any_value.or(unnegated) {
            let (found, _) = run_matched(&core, &atoms, &edges, policies.as_ref(), matching);
            if let Some(why_not) = emptied_by(&q.target_type, &found, by) {
                answer = crate::coverage::NOT_SEARCHED;
                why = why_not;
            }
        }
    }
    if answer == crate::coverage::STATED {
        // Rows the query's own negations left out: the rows stand, but the
        // answer may not be all the record states of what was asked.
        if let Some(unnegated) = q.without_negations() {
            let (found, _) = run_matched(&unnegated, &atoms, &edges, policies.as_ref(), matching);
            if let Some(left) = left_out_by_negations(&q.target_type, &out, &found) {
                why = format!("{why}; {left}");
            }
        }
    }
    if answer == crate::coverage::SEARCHED_NOT_FOUND {
        // The looser reading: a condition on one statement read over every
        // statement of its kind about the same record, wherever pinned.
        let (found, _) = run_joined(
            q,
            &atoms,
            &edges,
            policies.as_ref(),
            matching,
            typed::Joining::Subject,
        );
        if let Some(why_not) = split_across(&q.target_type, &found) {
            answer = crate::coverage::NOT_SEARCHED;
            why = why_not;
        }
    }
    if answer == crate::coverage::SEARCHED_NOT_FOUND {
        if let Some(why_not) = unread_mentions(&atoms, policies.as_ref(), &reach) {
            answer = crate::coverage::NOT_SEARCHED;
            why = why_not;
        }
    }
    if let Some(record) = &as_of {
        // The coverage's documents are the current documents layer, so an
        // absence at a past snapshot is not judged here; rows and refusals are.
        coverage["snapshot"]["source"] = record.clone();
        if answer != crate::coverage::STATED && answer != crate::coverage::QUERY_INVALID {
            answer = crate::coverage::NOT_SEARCHED;
            why = format!(
                "absence at source snapshot {} is not judged: this build searches only the current documents",
                record["source_snapshot"].as_str().unwrap_or("?")
            );
            coverage["records"] = json!([]);
        }
        // The counts are the current documents layer's, not the snapshot's.
        coverage["documents_naming"] = Value::Null;
        coverage["documents_judged"] = Value::Null;
        coverage["documents_not_counted"] = json!(
            "at a past snapshot this build counts no documents: it holds only the current documents layer"
        );
        out["as_of"] = record.clone();
    }
    if answer == crate::coverage::QUERY_INVALID {
        out["refusal"] = json!(answer);
        out["message"] = json!(why);
    } else {
        out["answer"] = json!(answer);
        out["answer_why"] = json!(why);
    }
    out["coverage"] = coverage;
    let current = crate::bundle_history::current_records(&index_root);
    attach_pins(
        &mut out,
        &atoms,
        current.as_ref().ok().filter(|rows| !rows.is_empty()),
    );
    mark_derived(&mut out, &atoms);
    if out["refusal"].is_null() {
        out["asked_as"] = json!(q.in_words());
        let (left, expressed) = own_voice_expressed(q, policies.as_ref(), &atoms);
        if !expressed.is_empty() {
            if let Some(notes) = out["notes"].as_array_mut() {
                notes.push(json!(format!(
                    "the query writer named {} as not expressed; each names the record's own voice or only asks what the query answers, so it is read as expressed",
                    expressed.iter().map(|p| format!("'{p}'")).collect::<Vec<_>>().join(", ")
                )));
            }
        }
        let undeclared = voice_undeclared(q, policies.as_ref(), &atoms, &left);
        if let Some(notes) = out["notes"].as_array_mut() {
            notes.extend(undeclared.into_iter().map(Value::from));
        }
        mark_not_expressed(&mut out, &left);
    }
    if let Err(error) = current {
        if let Some(notes) = out["notes"].as_array_mut() {
            notes.push(json!(format!(
                "could not verify query evidence against current source records: {error}"
            )));
        }
    }
    // Each cited claim's first and last snapshot. Under --snapshot the live
    // store's claims are read apart, for the current state; a store whose
    // live atlas is gone has none there.
    let live_atoms;
    let live: &[AtomEnvelope] = if as_of.is_some() {
        live_atoms = read_atlas(&index_root.join("atlas"))
            .map(|(a, _, _)| a)
            .unwrap_or_default();
        &live_atoms
    } else {
        &atoms
    };
    crate::lifetime::attach(&mut out, &index_root, &atoms, live)
        .map_err(|e| format!("the claims' first and last snapshots could not be read: {e}"))?;
    // The token that cites each pinned claim: the current store's digest, or
    // under --snapshot the archive the claims were restored from.
    let (kind, digest) = match archive {
        None => {
            let atoms_json = atlas_dir.join("atoms.json");
            let bytes =
                std::fs::read(&atoms_json).map_err(|e| format!("{}: {e}", atoms_json.display()))?;
            ("atlas", format!("{:x}", sha2::Sha256::digest(&bytes)))
        }
        Some(archive) => ("archive", archive),
    };
    attach_tokens(&mut out, corpus, kind, &digest);
    if out["refusal"].is_null() {
        let joint = joint_records(q, &reach);
        if !joint.is_empty() {
            let mut listed = Vec::new();
            for (record, variant) in joint {
                let (mut found, _) =
                    run_matched(&variant, &atoms, &edges, policies.as_ref(), matching);
                attach_pins(
                    &mut found,
                    &atoms,
                    crate::bundle_history::current_records(&index_root)
                        .ok()
                        .as_ref()
                        .filter(|rows| !rows.is_empty()),
                );
                mark_derived(&mut found, &atoms);
                attach_tokens(&mut found, corpus, kind, &digest);
                let rows = found["rows"].as_array().cloned().unwrap_or_default();
                let names: Vec<&str> = rows.iter().filter_map(|r| r["name"].as_str()).collect();
                if let Some(notes) = out["notes"].as_array_mut() {
                    notes.push(json!(if rows.is_empty() {
                        format!("the joint record '{record}' holds no rows for this query either.")
                    } else {
                        format!(
                            "the joint record '{record}' holds {} row(s) for this query ({}), listed apart in `joint_records`: they are said of the record jointly, not of the one asked about, and they do not count toward the answer.",
                            rows.len(),
                            names.join("; ")
                        )
                    }));
                }
                listed.push(json!({
                    "record": record,
                    "asked_as": variant.in_words(),
                    "rows": rows,
                }));
            }
            out["joint_records"] = json!(listed);
        }
    }
    Ok(out)
}

/// The names a query asks for (not negated) that no record of their type
/// carries, by exact name or by the stated rules, each with the names of every
/// record of that type (canonical name and aliases): what a match by meaning
/// may choose among (`mcp.rs`, `Meaning`). Empty when every name was found.
pub fn unmatched_names(
    corpus: &str,
    q: &TypedQuery,
    matching: typed::NameMatch,
) -> Result<Vec<(String, String, Vec<(String, Vec<String>)>)>, String> {
    let atlas_dir = paths::index_root(corpus).join("atlas");
    let (atoms, edges, policies) = read_atlas(&atlas_dir)?;
    let (_, reach) = run_matched(q, &atoms, &edges, policies.as_ref(), matching);
    let mut out = Vec::new();
    for n in reach.named.iter().filter(|n| !n.negate && n.ids.is_empty()) {
        let records: Vec<(String, Vec<String>)> = atoms
            .iter()
            .filter_map(|a| match a {
                AtomEnvelope::Entity(e) if e.entity_type.as_str_repr() == n.record_type => {
                    let mut names = vec![e.canonical_name.clone()];
                    names.extend(e.aliases.iter().cloned());
                    Some((e.canonical_name.clone(), names))
                }
                _ => None,
            })
            .collect();
        if !records.is_empty() {
            out.push((n.record_type.clone(), n.name.clone(), records));
        }
    }
    Ok(out)
}

/// Why `q` may hold one two-party statement the wrong way round, when the
/// store says so: `q` matches nothing over the current atlas, and a reading
/// with that statement's sides swapped ([`TypedQuery::sides_swapped`]), or
/// with one of two statements asking one tie both ways dropped
/// ([`TypedQuery::both_ways`]), matches records, named here with how many. `None` when `q` matches, or no
/// swapped reading does. The store does not say which reading the question
/// means; the engine's query writer is shown this and decides
/// (`mcp.rs`, `write_query`).
pub fn sides_reversed(
    corpus: &str,
    q: &TypedQuery,
    matching: typed::NameMatch,
) -> Result<Option<String>, String> {
    let mut swapped: Vec<(TypedQuery, String, &str)> = q
        .sides_swapped()
        .into_iter()
        .map(|(s, w)| (s, w, "swapped"))
        .collect();
    swapped.extend(q.both_ways().into_iter().map(|(s, w)| (s, w, "so read")));
    if swapped.is_empty() {
        return Ok(None);
    }
    let atlas_dir = paths::index_root(corpus).join("atlas");
    let (atoms, edges, policies) = read_atlas(&atlas_dir)?;
    let rows = |q: &TypedQuery| {
        let (out, _) = run_matched(q, &atoms, &edges, policies.as_ref(), matching);
        out["rows"].as_array().cloned().unwrap_or_default()
    };
    if !rows(q).is_empty() {
        return Ok(None);
    }
    for (s, words, read) in &swapped {
        let found = rows(s);
        if found.is_empty() {
            continue;
        }
        let mut names: Vec<&str> = found.iter().filter_map(|r| r["name"].as_str()).collect();
        let more = names.len().saturating_sub(5);
        names.truncate(5);
        let more = if more > 0 {
            format!(" and {more} more")
        } else {
            String::new()
        };
        // The record's own words for the first record the other reading
        // holds, and that reading as a query: given only the reason in
        // words, Qwen4 wrote the same query again on 2 of 3 retries
        // (brothers-karamazov-book-1-doc, 2026-12-07).
        let quote = found[0]["cites"][0]["quote"]
            .as_str()
            .map(|t| {
                let t: String = t.chars().take(200).collect();
                format!(" The record's words for {}: \"{t}\".", names[0])
            })
            .unwrap_or_default();
        let other = serde_json::to_string(s).map_err(|e| e.to_string())?;
        return Ok(Some(format!(
            "{words}. The store holds no record the query asks for; {read}, it holds {} ({}{more}).{quote} That reading as a query: {other} Which side the question puts each record on is the question's, read by the declared meaning of each attribute: write the query the way the question asks it, or yours again if it asks what you wrote.",
            found.len(),
            names.join(", ")
        )));
    }
    Ok(None)
}

/// `q` with every relation naming `name` of type `t` naming `to` instead (and
/// a `name` filter on a target of type `t`).
pub fn renamed(q: &TypedQuery, t: &str, name: &str, to: &str) -> Option<TypedQuery> {
    let mut v = serde_json::to_value(q).ok()?;
    rename_in(&mut v, &[(t, name)], to);
    if q.target_type == t {
        for f in v["filters"].as_array_mut().into_iter().flatten() {
            if f["attribute"] == "name" && f["op"] == "eq" && f["value"] == name {
                f["value"] = json!(to);
            }
        }
    }
    serde_json::from_value(v).ok()
}

fn rename_in(v: &mut Value, names: &[(&str, &str)], to: &str) {
    match v {
        Value::Object(m) => {
            let hit = names.iter().any(|(t, n)| {
                m.get("other_type").and_then(Value::as_str) == Some(*t)
                    && m.get("other_name").and_then(Value::as_str) == Some(*n)
            });
            if hit {
                m.insert("other_name".into(), json!(to));
            }
            for x in m.values_mut() {
                rename_in(x, names, to);
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|x| rename_in(x, names, to)),
        _ => {}
    }
}

/// For each joint record a query name was also found in ([`typed::NamedRecord::joint`]),
/// the query with every name that joint record carries replaced by its name:
/// what the record states jointly, listed apart from the answer. "Marx and
/// Engels" names two people, both of whom the joint record "Karl Marx and
/// Friedrich Engels" carries, so one query asks it for both.
fn joint_records(q: &TypedQuery, reach: &typed::Reach) -> Vec<(String, TypedQuery)> {
    let mut by_joint: std::collections::BTreeMap<&str, Vec<(&str, &str)>> = Default::default();
    for n in reach.named.iter().filter(|n| !n.negate) {
        for j in &n.joint {
            by_joint
                .entry(j.as_str())
                .or_default()
                .push((n.record_type.as_str(), n.name.as_str()));
        }
    }
    let mut out = Vec::new();
    for (joint, names) in by_joint {
        let Ok(mut v) = serde_json::to_value(q) else {
            continue;
        };
        rename_in(&mut v, &names, joint);
        if let Some(filters) = v["filters"].as_array_mut() {
            let target = q.target_type.as_str();
            for f in filters {
                let named = f["attribute"] == "name" && f["op"] == "eq" && f["negate"] != true;
                if named && names.iter().any(|(t, n)| *t == target && f["value"] == *n) {
                    f["value"] = json!(joint);
                }
            }
        }
        if let Ok(variant) = serde_json::from_value::<TypedQuery>(v) {
            out.push((joint.to_string(), variant));
        }
    }
    out
}

/// Give each cite whose claim can be reopened the token that cites it,
/// `cite:<corpus>:<atlas|archive>:<digest>:<claim>`, the token the record
/// bundle issues (`bundle_cache.rs`) and `verify` opens (`answer.rs`).
/// Why: a model that writes prose from a query's rows had no token to put in
/// it, so its answer could not be checked without a second bundle read
/// (docs/UI_LAYER_SPEC.md §7, "every answer carries its own proof"). A cite
/// with no pin, or a pin with neither a span nor receipts, gets none: it
/// cannot be reopened, and its `pin_status` already says so.
fn attach_tokens(out: &mut Value, corpus: &str, kind: &str, digest: &str) {
    for row in out["rows"].as_array_mut().into_iter().flatten() {
        for cite in row["cites"].as_array_mut().into_iter().flatten() {
            let Some(claim) = cite["claim"].as_str() else {
                continue;
            };
            let pin = &cite["pin"];
            let reopenable =
                (pin["start"].is_u64() && pin["end"].is_u64()) || pin["receipts"].is_array();
            if reopenable {
                cite["token"] = json!(format!("cite:{corpus}:{kind}:{digest}:{claim}"));
            }
        }
    }
}

/// Keep the native read's exact pin on each claim that contributed to the
/// join, with the bundle's own `pin_status` (`current`, `not the current
/// source: ...`, and `currency not judged` with no pin or no current records).
/// Reopening a prior source is useful evidence, but is not currency.
fn attach_pins(
    out: &mut Value,
    atoms: &[AtomEnvelope],
    current: Option<&crate::bundle_history::CurrentRecords>,
) {
    let pins: HashMap<_, _> = atoms
        .iter()
        .filter_map(|a| match a {
            AtomEnvelope::Claim(claim) => claim
                .attributes
                .get(PIN_ATTRIBUTE)
                .filter(|pin| pin.is_object())
                .map(|pin| (claim.id.as_str(), pin)),
            _ => None,
        })
        .collect();
    let mut stale = false;
    for row in out["rows"].as_array_mut().into_iter().flatten() {
        for cite in row["cites"].as_array_mut().into_iter().flatten() {
            let pin = cite["claim"].as_str().and_then(|id| pins.get(id));
            if let Some(pin) = pin {
                cite["pin"] = (*pin).clone();
                let status = current.map_or(crate::bundle_history::NOT_JUDGED, |records| {
                    crate::bundle_history::pin_status(records, pin)
                });
                stale |= current.is_some() && status != "current";
                cite["pin_status"] = json!(status);
            } else {
                // The bundle's own word for a claim with no pin (docs/ONTOLOGY_LAYERS.md): no second one here.
                cite["pin_status"] = json!(crate::bundle_history::NOT_JUDGED);
            }
        }
    }
    if stale {
        if let Some(notes) = out["notes"].as_array_mut() {
            notes.push(json!("Some query evidence is not from the current source; do not use it as current evidence."));
        }
    }
}

/// Mark each cite of a statement no paper makes, which a derivation wrote (a
/// bench's side, spec/ONTOLOGY.md 4.3), `derived: true`; and when every row
/// rests on such statements alone, answer `derived`, never `stated`. A row
/// with a stated cite keeps `stated`, and the reason counts the derived rows.
/// A query that reaches no derived statement is left byte for byte as it was.
fn mark_derived(out: &mut Value, atoms: &[AtomEnvelope]) {
    let derived: std::collections::HashSet<&str> = atoms
        .iter()
        .filter_map(|a| match a {
            AtomEnvelope::Claim(c) if c.attributes.contains_key(BENCH_DERIVED_ATTRIBUTE) => {
                Some(c.id.as_str())
            }
            _ => None,
        })
        .collect();
    if derived.is_empty() {
        return;
    }
    let (mut rows, mut only_derived) = (0usize, 0usize);
    for row in out["rows"].as_array_mut().into_iter().flatten() {
        rows += 1;
        let (mut cites, mut marked) = (0usize, 0usize);
        for cite in row["cites"].as_array_mut().into_iter().flatten() {
            cites += 1;
            if cite["claim"]
                .as_str()
                .is_some_and(|id| derived.contains(id))
            {
                cite["derived"] = json!(true);
                marked += 1;
            }
        }
        if cites > 0 && marked == cites {
            only_derived += 1;
        }
    }
    if only_derived == 0 || out["answer"].as_str() != Some(crate::coverage::STATED) {
        return;
    }
    if only_derived == rows {
        out["answer"] = json!(crate::coverage::DERIVED);
        out["answer_why"] = json!(format!(
            "{rows} row(s) in the store, each resting only on statements derived by the bench \
             (spec/ONTOLOGY.md 4.3): no paper states them"
        ));
    } else {
        let why = out["answer_why"].as_str().unwrap_or("").to_string();
        out["answer_why"] = json!(format!(
            "{why}; {only_derived} of them rest only on statements derived by the bench"
        ));
    }
}

/// Which conditions were taken out of a query to see what it asks for
/// before them ([`emptied_by`]).
#[derive(Clone, Copy)]
struct Taken {
    /// Its negated (`not`) filters and relations.
    negations: bool,
    /// Its filters asking for one value of a listed attribute.
    listed_values: bool,
}

/// Why an empty answer is not the record's silence: `found` is the query run
/// without the conditions `by` names, and it has rows. Then the record
/// states what the rest of the query asks for, and those conditions alone
/// emptied it. Neither makes an absence of what was asked:
///
/// - A negated condition the question did not hold. The query writer added
///   them ("coins struck at Lundenwic and not struck at Lundenwic"), and with
///   the document reader's coverage the empty answers came back `searched,
///   not found` for five facts the hoard states (wessex-hoard-doc dev set,
///   2026-12-06).
/// - One value of a listed attribute not declared `exclusive`. A reader picks
///   one value of such a list per statement, so whether "holds" or
///   "proposes" covers the question's "argues for" is not judged: "Who argues
///   for panpsychism?" came back `searched, not found` while the article says
///   Tononi "explicitly endorses" it, read as `proposes` and `holds`
///   (sep-consciousness-doc probe, 2026-12-06). A list the recipe declares
///   `exclusive` (a coin's metal; the operator's frame act, 2026-12-06) is no
///   such pick: a record stating another value is one the value is not, and
///   the judge sets aside, by name, a record no statement gives a value
///   (`typed_match.rs`, `Judge::unknowns`).
///
/// Both are checked together: a stray negation and a listed value each hid
/// what the other would show ("who argues for substance dualism", with "and
/// holds no view" added, against Descartes who `holds` it).
fn emptied_by(target: &str, found: &Value, by: Taken) -> Option<String> {
    let rows = found["rows"].as_array()?;
    if rows.is_empty() {
        return None;
    }
    let names: Vec<&str> = rows
        .iter()
        .take(5)
        .filter_map(|r| r["name"].as_str())
        .collect();
    let what = match (by.negations, by.listed_values) {
        (true, true) => {
            "its negated (`not`) conditions and its pick of one value of a listed attribute"
        }
        (true, false) => "its negated (`not`) conditions",
        _ => "its pick of one value of a listed attribute",
    };
    Some(format!(
        "{} {target}(s) in the store ({}{}) match this query without {what}, so those conditions alone \
         emptied it; the answer is not the record's silence. A negated condition may be one the \
         question does not hold (read `asked_as`), and a reader picks one value of a listed \
         attribute per statement, and this one is not declared exclusive",
        rows.len(),
        names.join(", "),
        if rows.len() > names.len() {
            ", ..."
        } else {
            ""
        },
    ))
}

/// What a stated answer's own negations left out: `found` is the query run
/// without its negated conditions, `stated` the answer. The rows `found` holds
/// that `stated` does not are named, so a negation the question did not hold
/// is seen where it narrowed the answer, as [`emptied_by`] shows it where it
/// emptied one. `None` when the negations left nothing out.
///
/// Why: with the rebuilt wessex-hoard-doc graph (real embeddings,
/// 2026-12-07) Qwen4 wrote "Which coins were struck at Lundenwic?" as "...
/// and not linked by attribution.subject to any attribution", and the door
/// answered `stated` with the Offa dinar alone; the Coenwulf mancus, struck
/// there too and the subject of two attributions, was dropped without a word.
fn left_out_by_negations(target: &str, stated: &Value, found: &Value) -> Option<String> {
    let key = |r: &Value| {
        r["atom_id"]
            .as_str()
            .or_else(|| r["name"].as_str())
            .map(str::to_string)
    };
    let kept: std::collections::HashSet<String> =
        stated["rows"].as_array()?.iter().filter_map(key).collect();
    let left: Vec<&Value> = found["rows"]
        .as_array()?
        .iter()
        .filter(|r| key(r).is_some_and(|k| !kept.contains(&k)))
        .collect();
    if left.is_empty() {
        return None;
    }
    let names: Vec<&str> = left
        .iter()
        .take(5)
        .filter_map(|r| r["name"].as_str())
        .collect();
    Some(format!(
        "{} more {target}(s) in the store ({}{}) match this query without its negated (`not`) \
         conditions, which left them out; a negated condition may be one the question does not \
         hold (read `asked_as`)",
        left.len(),
        names.join(", "),
        if left.len() > names.len() {
            ", ..."
        } else {
            ""
        },
    ))
}

/// Why an empty answer is not the record's silence when the looser reading
/// fills it: `found` is the query run with each condition on one statement
/// read over every statement of its kind about the same record
/// (`typed::Joining::Subject`). A reader may split what the source says in
/// one place into several statements; split across places, the source may
/// still say it, and the engine cannot tell which. Mirrors [`emptied_by`].
fn split_across(target: &str, found: &Value) -> Option<String> {
    let rows = found["rows"].as_array().filter(|r| !r.is_empty())?;
    let names: Vec<&str> = rows
        .iter()
        .take(5)
        .filter_map(|r| r["name"].as_str())
        .collect();
    Some(format!(
        "{} {target}(s) in the store ({}{}) match this query when its conditions on one statement are read \
         over all the statements of that kind about the same record, wherever they are pinned; a reader \
         may split what the source says into several statements, so the empty answer is not the \
         record's silence",
        rows.len(),
        names.join(", "),
        if rows.len() > names.len() {
            ", ..."
        } else {
            ""
        },
    ))
}

/// Why an empty answer may be the reader's miss: a statement of a kind the
/// query links through (`<kind>.<ref>`) whose reader marked that ref `unknown`
/// (the window read states no value), though its own pinned words name a
/// record the query names there. The mark is the reader's, and its quote
/// contradicts it, so it is not trusted for an absence; `None` when no such
/// statement exists. Only ref fields are checked: a name the query gives is a
/// thing to look for in the words; a free-text, time or quantity value has no
/// such candidate, and finding one would be a second reading.
///
/// Why: on the install-proof read of wessex-hoard-doc (2026-12-06) "A silver
/// penny of Beonna, ... struck at the Gipeswic mint" came out as three
/// statements, each marking the others' fields "the window read states no
/// value", and "Which mints struck coins for Beonna?" answered `searched, not
/// found`.
fn unread_mentions(
    atoms: &[AtomEnvelope],
    policies: Option<&corpus_engine::enrichment::ontology::OntologyPolicies>,
    reach: &typed::Reach,
) -> Option<String> {
    use corpus_engine::enrichment::ontology::{AttrFamily, TypeIndex};
    use understanding_atlas::enrichment::atlas::fold::fold;
    let index = TypeIndex::from_policies(policies?);
    let names_of: HashMap<&str, Vec<String>> = atoms
        .iter()
        .filter_map(|a| match a {
            AtomEnvelope::Entity(e) => Some((
                e.id.as_str(),
                std::iter::once(&e.canonical_name)
                    .chain(&e.aliases)
                    .map(|n| fold(n))
                    .filter(|n| !n.is_empty())
                    .collect(),
            )),
            _ => None,
        })
        .collect();
    let names_word = |hay: &str, needle: &str| {
        hay.match_indices(needle).any(|(i, _)| {
            let before = hay[..i].chars().next_back();
            let after = hay[i + needle.len()..].chars().next();
            !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
        })
    };
    let mut flagged: Vec<String> = Vec::new();
    let mut unlinked: Vec<String> = Vec::new();
    for rel in &reach.relations {
        let Some((kind, attr)) = rel.split_once('.') else {
            continue;
        };
        let Some(of) = index
            .effective_attributes(kind)
            .into_iter()
            .find(|a| a.name == attr)
            .and_then(|a| match &a.family {
                AttrFamily::Ref { of } => Some(of.clone()),
                _ => None,
            })
        else {
            continue;
        };
        let wanted_ids: Vec<&String> = reach
            .named
            .iter()
            .filter(|n| !n.negate && (n.record_type == of || index.is_a(&n.record_type, &of)))
            .flat_map(|n| n.ids.iter())
            .collect();
        let wanted: Vec<&String> = wanted_ids
            .iter()
            .flat_map(|id| names_of.get(id.as_str()).into_iter().flatten())
            .collect();
        if wanted.is_empty() {
            continue;
        }
        for a in atoms {
            let AtomEnvelope::Claim(c) = a else { continue };
            if !c.claim_kind.as_deref().is_some_and(|k| index.is_a(k, kind)) {
                continue;
            }
            if c.attributes.get(attr).is_some_and(|v| !v.is_null()) {
                continue;
            }
            let marked = c
                .attributes
                .get("__document_read_fields")
                .and_then(|f| f[attr]["status"].as_str());
            // Read, but linked to no record: the reader's value names the
            // record the query names, and RESOLVE linked it nowhere (a name
            // on several records, `derived_decisions.jsonl` `nothing`). The
            // statement says it; the store only could not place it.
            if marked == Some("supported") {
                let read = c
                    .attributes
                    .get("__document_read_fields")
                    .and_then(|f| f[attr]["value"].as_str())
                    .map(fold)
                    .unwrap_or_default();
                if !read.is_empty() && wanted.iter().any(|n| names_word(&read, n)) {
                    unlinked.push(format!("{} ({rel} read {read:?})", c.id.as_str()));
                }
                continue;
            }
            if marked != Some("unknown") {
                continue;
            }
            let pin = c.attributes.get(PIN_ATTRIBUTE);
            let words = pin
                .and_then(|p| p["source_excerpt"].as_str())
                .unwrap_or(c.content.as_str());
            let words = fold(words);
            // The statement's voice is the record: the reader gave the
            // record as who says it (`said_by`, resolved to `attributed_to`)
            // and marked the field naming the same role unstated.
            let voiced = c
                .attributed_to
                .as_ref()
                .is_some_and(|by| wanted_ids.iter().any(|id| id.as_str() == by.as_str()));
            if voiced || wanted.iter().any(|n| names_word(&words, n)) {
                flagged.push(format!("{} ({rel})", c.id.as_str()));
            }
        }
    }
    if !unlinked.is_empty() {
        let shown: Vec<&str> = unlinked.iter().take(8).map(String::as_str).collect();
        return Some(format!(
            "{} statement(s) of the kind the query asks through read a value naming the record the query \
             names there, but are linked to no record: {}{}. The name may be on several records and \
             RESOLVE placed it on none, so the empty answer is not the record's silence",
            unlinked.len(),
            shown.join(", "),
            if unlinked.len() > shown.len() {
                ", ..."
            } else {
                ""
            },
        ));
    }
    if flagged.is_empty() {
        return None;
    }
    let shown: Vec<&str> = flagged.iter().take(8).map(String::as_str).collect();
    Some(format!(
        "{} statement(s) the reader marked as stating no value for the field the query links through, \
         though their own pinned words, or who they say says them, name the record the query names there: {}{}. The reader's mark \
         is contradicted by its own reading, so the empty answer is not the record's silence",
        flagged.len(),
        shown.join(", "),
        if flagged.len() > shown.len() {
            ", ..."
        } else {
            ""
        },
    ))
}

/// Whether `f` asks for one value of an attribute of `t` declared with a list
/// of values (`text, one of [...]`), which a reader picks one of, and not
/// declared `exclusive`.
fn picks_a_listed_value(
    index: &corpus_engine::enrichment::ontology::TypeIndex<'_>,
    t: &str,
    f: &typed::AttrFilter,
) -> bool {
    use corpus_engine::enrichment::ontology::AttrFamily;
    f.op == typed::FilterOp::Eq
        && !f.negate
        && matches!(f.value, typed::Scalar::Text(_))
        && index.effective_attributes(t).iter().any(|a| {
            a.name == f.attribute
                && matches!(&a.family, AttrFamily::Text { values } if !values.is_empty())
                && !a.is_exclusive()
        })
}

/// When the query's writer reports parts of the question it does not express
/// (`TypedQuery::not_expressed`), the rows answer a weaker question than was
/// asked: they are not the record stating the answer, and no rows is not the
/// record's silence on it. The answer is `not searched`, naming those parts;
/// the rows stay, as what matches the rest. Why: the dev set's two wrong
/// `stated` answers (wessex-hoard-doc, 2026-12-05) were conditions the writer
/// dropped.
/// `q.not_expressed` split into the parts that stand and the parts that are
/// expressed after all: (1) a part naming the record's own voice (the
/// ontology's `voices.self`) when every statement kind the query reads is the
/// text's own act, which the store shows by holding no statement of that kind
/// whose subject is the voice (a `citation` or `judgement` is the essay's;
/// Thoreau's own `position`s have him as their subject, so a position query
/// must still name him); (2) a part that is only an interrogative ("How",
/// "Which"), which names what the query answers, not a condition. Why: the
/// writer put "Thoreau invokes", "Milton" and "How" in `not_expressed` for
/// "Which people does Thoreau invoke as authorities?" and "How does Milton
/// judge the Inquisition?" (1 of 5 and 5 of 5 asks, 2026-12-07), and each came
/// back `not searched` though its rows are the whole answer.
fn own_voice_expressed(
    q: &TypedQuery,
    policies: Option<&corpus_engine::enrichment::ontology::OntologyPolicies>,
    atoms: &[AtomEnvelope],
) -> (Vec<String>, Vec<String>) {
    fn words(t: &str) -> Vec<String> {
        t.split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(str::to_lowercase)
            .collect()
    }
    fn holds(hay: &[String], needle: &[String]) -> bool {
        !needle.is_empty() && hay.windows(needle.len()).any(|w| w == needle)
    }
    const INTERROGATIVES: [&str; 9] = [
        "how", "what", "which", "who", "whom", "whose", "when", "where", "why",
    ];
    let voice = policies
        .and_then(|p| p.assertion.voices.self_voice.as_deref())
        .map(words)
        .filter(|v| !v.is_empty());
    // The statement kinds the query reads, at every level.
    let claims: Vec<&str> = policies
        .map(|p| {
            p.shape
                .types
                .iter()
                .filter(|t| t.kind == understanding_vocab::ontology::decl::TypeKind::Claim)
                .map(|t| t.name.as_str())
                .collect()
        })
        .unwrap_or_default();
    fn reached<'a>(hops: impl Iterator<Item = &'a typed::Hop>, out: &mut Vec<String>) {
        for h in hops {
            out.push(h.other_type.clone());
            if let Some(w) = &h.within {
                reached(w.relations.iter(), out);
            }
        }
    }
    let mut types = vec![q.target_type.clone()];
    for r in &q.relations {
        types.push(r.other_type.clone());
        if let Some(w) = &r.within {
            reached(w.relations.iter(), &mut types);
        }
    }
    let kinds: Vec<&str> = claims
        .iter()
        .copied()
        .filter(|c| types.iter().any(|t| t == c))
        .collect();
    let own_act = voice.as_ref().filter(|_| !kinds.is_empty()).filter(|v| {
        let voiced: Vec<&str> = atoms
            .iter()
            .filter_map(|a| match a {
                AtomEnvelope::Entity(e)
                    if std::iter::once(&e.canonical_name)
                        .chain(e.aliases.iter())
                        .any(|n| holds(&words(n), v)) =>
                {
                    Some(e.id.as_str())
                }
                _ => None,
            })
            .collect();
        !atoms.iter().any(|a| match a {
            AtomEnvelope::Claim(c) => {
                c.claim_kind.as_deref().is_some_and(|k| kinds.contains(&k))
                    && c.subject
                        .as_ref()
                        .is_some_and(|s| voiced.contains(&s.as_str()))
            }
            _ => false,
        })
    });
    let mut left = Vec::new();
    let mut expressed = Vec::new();
    for p in &q.not_expressed {
        let w = words(p);
        let only_asks = !w.is_empty() && w.iter().all(|x| INTERROGATIVES.contains(&x.as_str()));
        let voiced = own_act.is_some_and(|v| holds(&w, v));
        if only_asks || voiced {
            expressed.push(p.clone());
        } else {
            left.push(p.clone());
        }
    }
    (left, expressed)
}

/// Each part of `left` (the writer's `not_expressed` parts that stand) that
/// [`own_voice_expressed`] would read as the text's own act if the store
/// declared the record's voice: the part names a record no statement of a
/// kind the query reads has as its subject, and the ontology declares no
/// `voices.self`. Said in the notes, so the reader learns why the part is
/// not read as expressed and what would read it (AGENTS rule 8). Why: "Which
/// writers does Milton cite as authorities?" came back `not searched` on 3 of
/// 3 asks over cec-graphs' areopagitica-doc (2026-12-07): the writer named
/// "Milton cites" as not expressed, rightly, since a `citation` has no party
/// for the one who cites, and the graph's `atlas/ontology.json` holds
/// `"self": null`, installed before its recipe declared Milton.
fn voice_undeclared(
    q: &TypedQuery,
    policies: Option<&corpus_engine::enrichment::ontology::OntologyPolicies>,
    atoms: &[AtomEnvelope],
    left: &[String],
) -> Vec<String> {
    fn words(t: &str) -> Vec<String> {
        t.split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(str::to_lowercase)
            .collect()
    }
    let Some(p) = policies else {
        return Vec::new();
    };
    if p.assertion
        .voices
        .self_voice
        .as_deref()
        .is_some_and(|v| !v.trim().is_empty())
    {
        return Vec::new();
    }
    let mut types = vec![q.target_type.as_str()];
    fn reached<'a>(hops: impl Iterator<Item = &'a typed::Hop>, out: &mut Vec<&'a str>) {
        for h in hops {
            out.push(h.other_type.as_str());
            if let Some(w) = &h.within {
                reached(w.relations.iter(), out);
            }
        }
    }
    for r in &q.relations {
        types.push(r.other_type.as_str());
        if let Some(w) = &r.within {
            reached(w.relations.iter(), &mut types);
        }
    }
    let kinds: Vec<&str> = p
        .shape
        .types
        .iter()
        .filter(|t| t.kind == understanding_vocab::ontology::decl::TypeKind::Claim)
        .map(|t| t.name.as_str())
        .filter(|c| types.contains(c))
        .collect();
    if kinds.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for part in left {
        let w = words(part);
        let named = atoms.iter().find_map(|a| match a {
            AtomEnvelope::Entity(e) => std::iter::once(&e.canonical_name)
                .chain(e.aliases.iter())
                .map(|n| words(n))
                .any(|n| !n.is_empty() && w.windows(n.len()).any(|x| x == n.as_slice()))
                .then_some(e),
            _ => None,
        });
        let Some(e) = named else { continue };
        let subject_of = atoms.iter().any(|a| match a {
            AtomEnvelope::Claim(c) => {
                c.claim_kind.as_deref().is_some_and(|k| kinds.contains(&k))
                    && c.subject
                        .as_ref()
                        .is_some_and(|s| s.as_str() == e.id.as_str())
            }
            _ => false,
        });
        if !subject_of {
            out.push(format!(
                "'{part}' names {}, whom no {} the query reads has as its subject, so those statements may be the text's own act in {}'s voice; this record's ontology declares no voice (`voices.self`), so '{part}' is not read as expressed. A recipe that declares the voice reads it once the record's ontology is exported again.",
                e.canonical_name,
                kinds.join(" or "),
                e.canonical_name,
            ));
        }
    }
    out
}

fn mark_not_expressed(out: &mut Value, parts: &[String]) {
    if parts.is_empty() {
        return;
    }
    out["not_expressed"] = json!(parts);
    let quoted: Vec<String> = parts.iter().map(|p| format!("'{p}'")).collect();
    let rows = out["rows"].as_array().map_or(0, Vec::len);
    let rest = if rows > 0 {
        format!("; the {rows} row(s) match the rest of the question, not all of it")
    } else {
        String::new()
    };
    out["answer"] = json!(crate::coverage::NOT_SEARCHED);
    out["answer_why"] = json!(format!(
        "the query does not express {}, so the record was not searched for {}{rest}",
        quoted.join(", "),
        if parts.len() == 1 { "it" } else { "them" }
    ));
}

/// Run `q` over the atoms and edges, and cite each row's evidence chunks by
/// the document and passage the atlas holds for them.
pub fn run(
    q: &TypedQuery,
    atoms: &[AtomEnvelope],
    edges: &[understanding_vocab::edges::Edge],
    policies: Option<&corpus_engine::enrichment::ontology::OntologyPolicies>,
) -> Value {
    run_reached(q, atoms, edges, policies).0
}

/// [`run`], and what the answer stands on, for its coverage record.
pub fn run_reached(
    q: &TypedQuery,
    atoms: &[AtomEnvelope],
    edges: &[understanding_vocab::edges::Edge],
    policies: Option<&corpus_engine::enrichment::ontology::OntologyPolicies>,
) -> (Value, typed::Reach) {
    run_matched(q, atoms, edges, policies, typed::NameMatch::default())
}

/// [`run_reached`], with the query's names matched as `matching` says.
/// Every record the atlas at `atlas_dir` gives two or more values of an
/// attribute its recipe declares `exclusive` (`typed::exclusive_conflicts`):
/// a conflict in the source, one JSON value each with its note. Listed by
/// `ceek-enrich disagreements`; nothing is written to the graph. Empty when
/// the atlas declares no ontology.
pub fn exclusive_conflicts(atlas_dir: &std::path::Path) -> Result<Vec<Value>, String> {
    let (atoms, edges, policies) = read_atlas(atlas_dir)?;
    let Some(policies) = policies else {
        return Ok(Vec::new());
    };
    let (mut entities, mut events, mut states, mut relations, mut claims) =
        (vec![], vec![], vec![], vec![], vec![]);
    for a in atoms {
        match a {
            AtomEnvelope::Entity(x) => entities.push(x),
            AtomEnvelope::Event(x) => events.push(x),
            AtomEnvelope::State(x) => states.push(x),
            AtomEnvelope::Relation(x) => relations.push(x),
            AtomEnvelope::Claim(x) => claims.push(x),
            _ => {}
        }
    }
    let view = AtlasView {
        entities: &entities,
        events: &events,
        states: &states,
        relations: &relations,
        claims: &claims,
        questions: &[],
        configurations: &[],
        edges: &edges,
        positions: &[],
        oppositions: &[],
        vocab: Some(&policies),
    };
    Ok(typed::exclusive_conflicts(view)
        .iter()
        .map(|c| {
            let mut v = json!(c);
            v["note"] = json!(c.note());
            v
        })
        .collect())
}

pub fn run_matched(
    q: &TypedQuery,
    atoms: &[AtomEnvelope],
    edges: &[understanding_vocab::edges::Edge],
    policies: Option<&corpus_engine::enrichment::ontology::OntologyPolicies>,
    matching: typed::NameMatch,
) -> (Value, typed::Reach) {
    run_joined(
        q,
        atoms,
        edges,
        policies,
        matching,
        typed::Joining::default(),
    )
}

/// [`run_matched`], with statements read together as `joining` says
/// (`typed::Joining`).
pub fn run_joined(
    q: &TypedQuery,
    atoms: &[AtomEnvelope],
    edges: &[understanding_vocab::edges::Edge],
    policies: Option<&corpus_engine::enrichment::ontology::OntologyPolicies>,
    matching: typed::NameMatch,
    joining: typed::Joining,
) -> (Value, typed::Reach) {
    let (mut entities, mut events, mut states, mut relations, mut claims) =
        (vec![], vec![], vec![], vec![], vec![]);
    let (mut questions, mut configurations, mut positions, mut oppositions) =
        (vec![], vec![], vec![], vec![]);
    // claim id -> its citation: document, quote and fields, so a row cites
    // the statements that put it in the answer (`TypedRow::via`)
    let mut said: HashMap<String, Value> = HashMap::new();
    // record id -> the claims of no kind about it: the reader's evidence that
    // a document is about that record ("No. 71-900.", the clerk calling the
    // case at argument). No declared type reaches them, so without this no
    // query could ask for them and they fell outside history (EVIDENCE_LEDGER
    // attempt 6: 7 or 8 such claims missing at every old snapshot).
    let mut identifies: HashMap<&str, Vec<String>> = HashMap::new();
    // record id -> the claims of a declared kind whose subject it is: its
    // mentions. A row nothing else cites (a person asked for by itself) cites
    // these, so the words that put the record in the store come with it and
    // can be reopened (`mention: true` on each).
    let mut about: HashMap<&str, Vec<String>> = HashMap::new();
    for a in atoms {
        match a {
            AtomEnvelope::Entity(x) => entities.push(x.clone()),
            AtomEnvelope::Event(x) => events.push(x.clone()),
            AtomEnvelope::State(x) => states.push(x.clone()),
            AtomEnvelope::Relation(x) => relations.push(x.clone()),
            AtomEnvelope::Claim(x) => {
                said.insert(x.id.as_str().to_string(), claim_cite(x));
                if let Some(s) = x.subject.as_ref() {
                    let into = if x.claim_kind.is_none() {
                        &mut identifies
                    } else {
                        &mut about
                    };
                    into.entry(s.as_str())
                        .or_default()
                        .push(x.id.as_str().to_string());
                }
                claims.push(x.clone());
            }
            AtomEnvelope::Question(x) => questions.push(x.clone()),
            AtomEnvelope::Configuration(x) => configurations.push(x.clone()),
            AtomEnvelope::Position(x) => positions.push(x.clone()),
            AtomEnvelope::Opposition(x) => oppositions.push(x.clone()),
            _ => {}
        }
    }
    let view = AtlasView {
        entities: &entities,
        events: &events,
        states: &states,
        relations: &relations,
        claims: &claims,
        questions: &questions,
        configurations: &configurations,
        edges,
        positions: &positions,
        oppositions: &oppositions,
        vocab: policies,
    };
    let names: HashMap<&str, &String> = entities
        .iter()
        .map(|e| (e.id.as_str(), &e.canonical_name))
        .collect();
    let (r, reach) = typed::execute_joined(q, view, matching, joining);
    let Some(table) = r.table else {
        return (
            json!({ "hit": r.hit, "headline": r.headline, "matched": 0, "rows": [], "notes": [] }),
            reach,
        );
    };
    let rows: Vec<Value> = table
        .rows
        .iter()
        .map(|row| {
            // the claims that carried the match, else the row's own statement,
            // each naming the record it is about and its refs by name; a record
            // asked for by itself (no relation) also cites the claims of no kind
            // that identify it, so every claim the store holds is one some
            // query returns
            let own: &[String] = if q.relations.is_empty() {
                identifies.get(row.atom_id.as_str()).map(Vec::as_slice).unwrap_or(&[])
            } else {
                &[]
            };
            let mut cites: Vec<Value> = row
                .via
                .iter()
                .chain(std::iter::once(&row.atom_id))
                .chain(own.iter())
                .fold(Vec::<&String>::new(), |mut ids, id| {
                    if !ids.contains(&id) {
                        ids.push(id);
                    }
                    ids
                })
                .into_iter()
                .filter_map(|id| said.get(id).cloned())
                .map(|mut c| {
                    name_cite(&mut c, &names);
                    c
                })
                .collect();
            if cites.is_empty() {
                cites = about
                    .get(row.atom_id.as_str())
                    .into_iter()
                    .flatten()
                    .filter_map(|id| said.get(id).cloned())
                    .map(|mut c| {
                        name_cite(&mut c, &names);
                        c["mention"] = json!(true);
                        c
                    })
                    .collect();
            }
            json!({ "name": row.name, "atom_id": row.atom_id, "attributes": row.attributes, "cites": cites })
        })
        .collect();
    (
        json!({ "hit": r.hit, "headline": r.headline, "matched": table.matched, "rows": rows, "notes": table.notes }),
        reach,
    )
}

/// One claim as the query verb cites it: its id, kind, document, quote,
/// declared fields and subject. `run` and `table` both build a claim's line
/// here, so the table says of a claim exactly what a query row cites.
fn claim_cite(x: &understanding_vocab::atoms::Claim) -> Value {
    let ev = x.evidence.first();
    let fields: serde_json::Map<String, Value> = x
        .attributes
        .iter()
        .filter(|(k, _)| {
            !k.starts_with("__")
                && !matches!(
                    k.as_str(),
                    "document_id" | "anchor" | "claim_kind" | "enrichment_depth"
                )
        })
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    json!({
        "claim": x.id.as_str(),
        "kind": x.claim_kind,
        "doc": ev.and_then(|c| c.source_doc_id.clone()),
        "quote": x.quotable_excerpt.clone().or_else(|| ev.and_then(|c| c.passage_preview.clone())),
        "fields": fields,
        "subject": x.subject.as_ref().map(|s| s.as_str().to_string()),
    })
}

/// The record a cited claim is about, by name, and each field that holds a
/// record's id replaced by that record's name.
fn name_cite(c: &mut Value, names: &HashMap<&str, &String>) {
    let about = c["subject"].as_str().and_then(|id| names.get(id)).cloned();
    c["about"] = json!(about);
    if let Some(fields) = c["fields"].as_object_mut() {
        for v in fields.values_mut() {
            if let Some(name) = v.as_str().and_then(|id| names.get(id)) {
                *v = json!(name);
            }
        }
    }
}

const TABLE_USAGE: &str = "usage: ceek-enrich ontology table <corpus> [--quotes] [--json]";

/// `ontology table <corpus> [--quotes] [--json]`: the whole graph, compact.
///
/// Why: a question about records it does not name (which cases had no
/// dissent, who wrote the most) has nothing for a name match to select, and
/// the record views of every record are 910,128 tokens on wg-base, past a
/// 262,144-token model slot. Every claim on one line, as the query verb cites
/// it, without its quote, is about 197,530 (2026-11-17). This prints that:
/// each record (id, type, name, its declared attributes) and each claim (id,
/// kind, the record it is about, its fields with refs by name, its document),
/// with `--quotes` the quote too. It is the graph as one prompt's worth of
/// text, for corpora where that still fits; nothing is chosen by kind.
pub fn table(args: &[String]) -> i32 {
    let json_out = args.iter().any(|a| a == "--json");
    let quotes = args.iter().any(|a| a == "--quotes");
    if let Some(bad) = args
        .iter()
        .find(|a| a.starts_with("--") && !matches!(a.as_str(), "--json" | "--quotes"))
    {
        eprintln!("error: unexpected argument `{bad}`\n{TABLE_USAGE}");
        return 2;
    }
    let positional: Vec<&String> = args.iter().filter(|a| !a.starts_with("--")).collect();
    let [corpus] = positional.as_slice() else {
        eprintln!("{TABLE_USAGE}");
        return 2;
    };
    let atlas_dir = paths::index_root(corpus).join("atlas");
    let (atoms, _edges, _policies) = match read_atlas(&atlas_dir) {
        Ok(read) => read,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    let (records, claims) = table_rows(&atoms);
    if json_out {
        println!("{}", json!({ "records": records, "claims": claims }));
    } else {
        print!("{}", render_table(corpus, &records, &claims, quotes));
    }
    0
}

/// Every entity as a record row and every claim as the query verb cites it.
fn table_rows(atoms: &[AtomEnvelope]) -> (Vec<Value>, Vec<Value>) {
    let names: HashMap<&str, &String> = atoms
        .iter()
        .filter_map(|a| match a {
            AtomEnvelope::Entity(e) => Some((e.id.as_str(), &e.canonical_name)),
            _ => None,
        })
        .collect();
    let mut records = Vec::new();
    let mut claims = Vec::new();
    for a in atoms {
        match a {
            AtomEnvelope::Entity(e) => {
                let attributes: serde_json::Map<String, Value> = e
                    .attributes
                    .iter()
                    .filter(|(k, _)| !k.starts_with("__"))
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect();
                records.push(json!({
                    "id": e.id.as_str(), "type": e.entity_type, "name": e.canonical_name,
                    "attributes": attributes,
                }));
            }
            AtomEnvelope::Claim(x) => {
                let mut c = claim_cite(x);
                name_cite(&mut c, &names);
                claims.push(c);
            }
            _ => {}
        }
    }
    (records, claims)
}

/// A field's value as a reader writes it: a string bare, anything else as JSON.
fn field_text(v: &Value) -> String {
    v.as_str().map_or_else(|| v.to_string(), String::from)
}

fn fields_text(m: Option<&serde_json::Map<String, Value>>) -> String {
    let parts: Vec<String> = m
        .into_iter()
        .flatten()
        .map(|(k, v)| format!("{k}={}", field_text(v)))
        .collect();
    if parts.is_empty() {
        String::new()
    } else {
        format!(" {{{}}}", parts.join(", "))
    }
}

fn render_table(corpus: &str, records: &[Value], claims: &[Value], quotes: bool) -> String {
    let mut s = format!(
        "The graph of {corpus}: {} record(s) and {} claim(s), one line each. A claim is cited by its id.\n\nRecords (id, type, name, attributes):\n",
        records.len(),
        claims.len()
    );
    for r in records {
        s.push_str(&format!(
            "{} {} {:?}{}\n",
            r["id"].as_str().unwrap_or("?"),
            field_text(&r["type"]),
            r["name"].as_str().unwrap_or(""),
            fields_text(r["attributes"].as_object())
        ));
    }
    s.push_str(&format!(
        "\nClaims (id, kind, the record it is about, fields, document{}):\n",
        if quotes { ", quote" } else { "" }
    ));
    for c in claims {
        s.push_str(&format!(
            "{} {} about {:?}{} in {}",
            c["claim"].as_str().unwrap_or("?"),
            c["kind"].as_str().unwrap_or("(no kind)"),
            c["about"].as_str().unwrap_or("(no record)"),
            fields_text(c["fields"].as_object()),
            c["doc"].as_str().unwrap_or("(no document)")
        ));
        if quotes {
            s.push_str(&format!(
                " \"{}\"",
                c["quote"]
                    .as_str()
                    .unwrap_or("")
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
            ));
        }
        s.push('\n');
    }
    s
}

pub(crate) fn render(out: &Value) -> String {
    let mut s = format!("{}\n", out["headline"].as_str().unwrap_or("(no headline)"));
    if let Some(refusal) = out["refusal"].as_str() {
        s.push_str(&format!(
            "refused: {refusal} ({})\n",
            out["message"].as_str().unwrap_or("")
        ));
    }
    if let (Some(n), Some(j)) = (
        out["coverage"]["documents_naming"].as_u64(),
        out["coverage"]["documents_judged"].as_u64(),
    ) {
        s.push_str(&format!(
            "coverage: {n} document(s) name the records this rests on; a reader judged {j}\n"
        ));
    }
    if let Some(asked) = out["asked_as"].as_str() {
        s.push_str(&format!("asked as: {asked}\n"));
    }
    if let Some(answer) = out["answer"].as_str() {
        s.push_str(&format!(
            "answer: {answer} ({})\n",
            out["answer_why"].as_str().unwrap_or("")
        ));
        for c in out["coverage"]["records"].as_array().into_iter().flatten() {
            s.push_str(&format!(
                "  coverage {}: {} document(s), judged {}\n",
                c["id"].as_str().unwrap_or("?"),
                c["documents"].as_array().map_or(0, Vec::len),
                c["judged"].as_str().unwrap_or("?")
            ));
        }
        // The door lists the first few and counts the rest (mcp.rs
        // `shorten_coverage`); the CLI never sets this.
        let rest = &out["coverage"]["records_not_listed"];
        if let Some(n) = rest["count"].as_u64() {
            let by: Vec<String> = rest["by_judgement"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|(j, k)| format!("{k} {j}"))
                .collect();
            s.push_str(&format!(
                "  coverage of {n} more record(s) not listed: {} (all of them: {})\n",
                by.join(", "),
                rest["all_with"].as_str().unwrap_or("")
            ));
        }
    }
    let first = out["rows_from"].as_u64().unwrap_or(0);
    for (i, row) in out["rows"].as_array().into_iter().flatten().enumerate() {
        s.push_str(&format!(
            "  [{}] {}\n",
            first + i as u64 + 1,
            row["name"].as_str().unwrap_or("")
        ));
        for c in row["cites"].as_array().into_iter().flatten() {
            s.push_str(&format!(
                "        \"{}\" (in {})\n",
                c["quote"]
                    .as_str()
                    .unwrap_or("")
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" "),
                c["doc"].as_str().unwrap_or("?")
            ));
            if c["derived"].as_bool() == Some(true) {
                s.push_str("        derived: by the bench; no paper states it\n");
            }
            if let Some(status) = c["pin_status"].as_str() {
                s.push_str(&format!("        source: {status}"));
                let pin = &c["pin"];
                if let (Some(digest), Some(start), Some(end)) = (
                    pin["text_sha256"].as_str(),
                    pin["start"].as_u64(),
                    pin["end"].as_u64(),
                ) {
                    let revision = pin["revision"].as_str().unwrap_or("not recorded");
                    s.push_str(&format!(
                        " (revision {revision}; text {digest} [{start}, {end}) code points)"
                    ));
                }
                s.push('\n');
            }
            if let Some(token) = c["token"].as_str() {
                s.push_str(&format!("        cite [{token}]\n"));
            }
        }
        if let Some(n) = row["mentions_not_listed"].as_u64() {
            s.push_str(&format!(
                "        {n} more passage(s) about it not listed within this result's budget\n"
            ));
        }
    }
    // Set by the door when it fits a result to its reader (fit.rs); the CLI
    // never sets them.
    let rest = &out["rows_not_listed"];
    if let (Some(n), Some(next)) = (rest["count"].as_u64(), rest["next_rows_from"].as_u64()) {
        s.push_str(&format!(
            "  {n} more row(s) not listed within this result's budget: ask again with the same query and rows_from={next}\n"
        ));
    }
    if let Some(over) = out["over_budget"].as_str() {
        s.push_str(&format!("  note: {over}\n"));
    }
    for n in out["notes"].as_array().into_iter().flatten() {
        s.push_str(&format!("  note: {}\n", n.as_str().unwrap_or("")));
    }
    if let Some(url) = out["receipt_url"].as_str() {
        s.push_str(&format!("receipt (open in a browser): {url}\n"));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: &str = "624478fbedda4a60e2d56d332a0a8199ed9f4c91015d321a4194d1ba74d7d86e";

    /// Two subjects named through one `<kind>.subject` are asked one at a
    /// time and the answers joined: a statement has one subject, so asked
    /// together they matched nothing and came back `searched, not found`
    /// (communist-manifesto-doc, 2026-12-07, Marx and Engels on private
    /// property). One answer stated is the joined answer's word.
    #[test]
    fn two_named_subjects_are_asked_each_and_joined() {
        let q: TypedQuery = serde_json::from_value(json!({
            "target_type": "position", "filters": [],
            "relations": [
                {"relation": "position.subject", "other_type": "person", "other_name": "Marx", "negate": false, "where": null},
                {"relation": "position.subject", "other_type": "person", "other_name": "Engels", "negate": false, "where": null},
                {"relation": "position.idea", "other_type": "idea", "other_name": "private property", "negate": false, "where": null}
            ],
            "aggregate": "none", "aggregate_over": null
        }))
        .unwrap();
        let each = one_subject_each(&q).expect("two subjects are split");
        assert_eq!(each.len(), 2);
        for (name, v) in &each {
            let subjects: Vec<_> = v
                .relations
                .iter()
                .filter(|r| r.relation == "position.subject")
                .map(|r| r.other_name.clone().unwrap())
                .collect();
            assert_eq!(subjects, vec![name.clone()]);
            assert_eq!(v.relations.len(), 2, "the idea condition stays");
        }
        let marx = json!({"answer": "stated", "answer_why": "1 row(s)", "rows": [{"atom_id": "c1"}], "notes": [], "asked_as": "A"});
        let engels = json!({"answer": "searched, not found", "answer_why": "none", "rows": [], "notes": [], "asked_as": "B"});
        let joined = join_subjects(&q, vec![("Marx".into(), marx), ("Engels".into(), engels)]);
        assert_eq!(joined["answer"], "stated");
        assert_eq!(joined["rows"].as_array().unwrap().len(), 1);
        assert!(
            joined["notes"][0]
                .as_str()
                .unwrap()
                .contains("has one subject")
        );
        assert_eq!(joined["asked_as"], "each of: A | B");

        let one: TypedQuery = serde_json::from_value(json!({
            "target_type": "position", "filters": [],
            "relations": [{"relation": "position.subject", "other_type": "person", "other_name": "Marx", "negate": false, "where": null}],
            "aggregate": "none", "aggregate_over": null
        }))
        .unwrap();
        assert!(one_subject_each(&one).is_none());
    }

    #[test]
    fn a_snapshot_the_store_does_not_hold_is_refused_and_names_what_it_holds() {
        let root = tempfile::tempdir().unwrap();
        let held = root.path().join("revisions/snapshots").join(S).join("a1");
        std::fs::create_dir_all(&held).unwrap();
        let other = "b".repeat(64);
        let err = snapshot_atlas(root.path(), &other).unwrap_err();
        assert!(err.contains("holds no archive"), "{err}");
        assert!(err.contains(S), "{err}");
        assert!(
            snapshot_atlas(root.path(), "e32d2438")
                .unwrap_err()
                .contains("not a sha256")
        );
    }

    #[test]
    fn two_archives_for_one_snapshot_are_refused_rather_than_one_chosen() {
        let root = tempfile::tempdir().unwrap();
        for a in ["a1", "a2"] {
            std::fs::create_dir_all(root.path().join("revisions/snapshots").join(S).join(a))
                .unwrap();
        }
        let err = snapshot_atlas(root.path(), S).unwrap_err();
        assert!(err.contains("2 archives"), "{err}");
    }

    fn atlas() -> (
        Vec<AtomEnvelope>,
        understanding_vocab::ontology::OntologyPolicies,
    ) {
        let policies = serde_json::from_value::<understanding_vocab::ontology::decl::OntologyV1>(
            json!({ "types": [
                { "name": "meeting", "kind": "entity", "identity": ["meeting_id"],
                  "attributes": [{ "name": "meeting_id", "type": "text" }] },
                { "name": "member", "kind": "entity" },
                { "name": "ballot", "kind": "claim", "force": "assertive", "subject": "meeting",
                  "attributes": [{ "name": "member", "type": "ref", "of": "member" },
                                 { "name": "cast", "type": "text" }] },
                { "name": "minute", "kind": "claim", "force": "assertive", "subject": "meeting" },
            ]}),
        )
        .unwrap()
        .into_policies();
        let entity = |id: &str, name: &str, ty: &str, attrs: Value| {
            json!({ "atom_type": "Entity", "data": {
                "id": id, "canonical_name": name, "entity_type": ty,
                "first_appearance": { "chunk_id": "s1" }, "description": "", "salience": 0.0,
                "enrichment_depth": "structural", "attributes": attrs }})
        };
        let claim = |id: &str, kind: &str, subject: &str, quote: &str, attrs: Value| {
            json!({ "atom_type": "Claim", "data": {
                "id": id, "content": quote, "discourse_act": "assert", "epistemic_status": "attributed",
                "scope": "universal", "subject": subject, "claim_kind": kind,
                "quotable_excerpt": quote, "enrichment_depth": "extracted",
                "evidence": [{ "chunk_id": "s1", "passage_preview": quote, "source_doc_id": "minutes-1" }],
                "attributes": attrs }})
        };
        let atoms = serde_json::from_value(json!([
            entity("entity-m1", "January meeting", "meeting", json!({ "meeting_id": "2026-01", "__internal": 1 })),
            entity("entity-ann", "Ann", "member", json!({})),
            entity("entity-bob", "Bob", "member", json!({})),
            claim("claim-1", "ballot", "entity-m1", "Ayes: Ann.",
                  json!({ "member": "entity-ann", "cast": "aye", "__read_by_rule": "ayes" })),
            claim("claim-2", "ballot", "entity-m1", "Bob voted against\nthe motion.",
                  json!({ "member": "entity-bob", "cast": "nay",
                          "note": { "status": "unknown", "reason": "rule `nays` does not read `note`" } })),
            claim("claim-3", "minute", "entity-m1", "The motion carried.", json!({})),
        ]))
        .unwrap();
        (atoms, policies)
    }

    /// A writer's `not_expressed` part naming the record's own voice
    /// (`voices.self`) is expressed when no statement of a kind the query
    /// reads has that voice as its subject, so those statements are the
    /// text's own act; it stands when one does. A part that is only an
    /// interrogative is expressed. ("Which people does Thoreau invoke as
    /// authorities?" and "How does Milton judge the Inquisition?" came back
    /// `not searched` for "Thoreau invokes", "Milton", "How", 2026-12-07.)
    #[test]
    fn the_records_own_voice_is_expressed_on_the_texts_own_statements() {
        let (mut atoms, mut policies) = atlas();
        policies.assertion.voices.self_voice = Some("Ann".into());
        let q = |kind: &str| {
            serde_json::from_value::<TypedQuery>(json!({
                "target_type": "meeting",
                "relations": [{ "relation": format!("{kind}.subject"), "other_type": kind }],
                "not_expressed": ["Ann records", "How", "the quorum"],
            }))
            .unwrap()
        };
        let (left, expressed) = own_voice_expressed(&q("ballot"), Some(&policies), &atoms);
        assert_eq!(left, vec!["the quorum".to_string()]);
        assert_eq!(
            expressed,
            vec!["Ann records".to_string(), "How".to_string()]
        );

        // Ann is the subject of a minute: a minute is not the text's own act
        // toward her, so a query reading minutes must name her.
        atoms.push(
            serde_json::from_value(json!({ "atom_type": "Claim", "data": {
                "id": "claim-9", "content": "Ann moved.", "discourse_act": "assert",
                "epistemic_status": "attributed", "scope": "universal", "subject": "entity-ann",
                "claim_kind": "minute", "quotable_excerpt": "Ann moved.", "enrichment_depth": "extracted",
                "evidence": [{ "chunk_id": "s1", "passage_preview": "Ann moved.", "source_doc_id": "minutes-1" }],
                "attributes": {} }}))
            .unwrap(),
        );
        let (left, _) = own_voice_expressed(&q("minute"), Some(&policies), &atoms);
        assert_eq!(
            left,
            vec!["Ann records".to_string(), "the quorum".to_string()]
        );
        // No voice declared: only the interrogative goes.
        policies.assertion.voices.self_voice = None;
        let (left, _) = own_voice_expressed(&q("ballot"), Some(&policies), &atoms);
        assert_eq!(
            left,
            vec!["Ann records".to_string(), "the quorum".to_string()]
        );
    }

    /// With no voice declared, a standing part naming a record that no
    /// statement the query reads has as its subject is said in the notes,
    /// with what would read it; a part naming no record, or a record some
    /// such statement is about, is not. ("Milton cites", areopagitica-doc,
    /// whose graph holds `"self": null`, 2026-12-07.)
    #[test]
    fn an_undeclared_voice_is_named_where_it_would_read_a_part_as_expressed() {
        let (mut atoms, mut policies) = atlas();
        let q = |kind: &str| {
            serde_json::from_value::<TypedQuery>(json!({
                "target_type": "meeting",
                "relations": [{ "relation": format!("{kind}.subject"), "other_type": kind }],
            }))
            .unwrap()
        };
        let left = vec!["Ann records".to_string(), "the quorum".to_string()];
        let notes = voice_undeclared(&q("ballot"), Some(&policies), &atoms, &left);
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(
            notes[0].starts_with("'Ann records' names Ann, whom no ballot"),
            "{}",
            notes[0]
        );
        assert!(notes[0].contains("declares no voice (`voices.self`)"));
        // Declared: own_voice_expressed reads it, nothing to say here.
        policies.assertion.voices.self_voice = Some("Ann".into());
        assert!(voice_undeclared(&q("ballot"), Some(&policies), &atoms, &left).is_empty());
        policies.assertion.voices.self_voice = None;
        // Ann is the subject of a minute: not the text's own act toward her.
        atoms.push(
            serde_json::from_value(json!({ "atom_type": "Claim", "data": {
                "id": "claim-9", "content": "Ann moved.", "discourse_act": "assert",
                "epistemic_status": "attributed", "scope": "universal", "subject": "entity-ann",
                "claim_kind": "minute", "quotable_excerpt": "Ann moved.", "enrichment_depth": "extracted",
                "evidence": [{ "chunk_id": "s1", "passage_preview": "Ann moved.", "source_doc_id": "minutes-1" }],
                "attributes": {} }}))
            .unwrap(),
        );
        assert!(voice_undeclared(&q("minute"), Some(&policies), &atoms, &left).is_empty());
    }

    /// A claim of no kind (the reader's evidence that a document is about a
    /// record) is reached by asking for the record itself, so no claim the store
    /// holds is outside every query. A query through a relation cites only what
    /// carried the match, as before.
    #[test]
    fn a_record_asked_for_by_itself_cites_the_claims_of_no_kind_that_identify_it() {
        let (mut atoms, policies) = atlas();
        atoms.push(
            serde_json::from_value(json!({ "atom_type": "Claim", "data": {
                "id": "claim-0", "content": "No. 26-1.", "discourse_act": "assert",
                "epistemic_status": "attributed", "scope": "universal", "subject": "entity-m1",
                "quotable_excerpt": "No. 26-1.", "enrichment_depth": "extracted",
                "evidence": [{ "chunk_id": "s1", "passage_preview": "No. 26-1.", "source_doc_id": "minutes-1" }],
                "attributes": {} }}))
            .unwrap(),
        );
        let ask = |q: Value| {
            let q: TypedQuery = serde_json::from_value(q).unwrap();
            let out = run(&q, &atoms, &[], Some(&policies));
            out["rows"][0]["cites"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| c["claim"].as_str().unwrap().to_string())
                .collect::<Vec<_>>()
        };
        let alone = ask(
            json!({ "target_type": "meeting", "filters": [], "relations": [],
                                "aggregate": "none", "aggregate_over": null }),
        );
        assert_eq!(alone, ["claim-0"], "the record's own identifying claim");
        let related = ask(
            json!({ "target_type": "meeting", "filters": [], "relations": [
            { "relation": "minute.subject", "other_type": "minute", "other_name": null,
              "negate": false, "where": null }], "aggregate": "none", "aggregate_over": null }),
        );
        assert!(!related.contains(&"claim-0".to_string()), "{related:?}");
        assert!(related.contains(&"claim-3".to_string()), "{related:?}");
    }

    /// The table holds every record and every claim once, and each claim's
    /// row is exactly what the query verb cites for that claim: the table is
    /// the query verb's view of the graph, not a second reading of it.
    #[test]
    fn the_table_holds_every_claim_once_as_the_query_verb_cites_it() {
        let (atoms, policies) = atlas();
        let (records, claims) = table_rows(&atoms);
        let ids: Vec<&str> = claims
            .iter()
            .map(|c| c["claim"].as_str().unwrap())
            .collect();
        assert_eq!(ids, ["claim-1", "claim-2", "claim-3"]);
        assert_eq!(records.len(), 3);
        assert_eq!(records[0]["attributes"], json!({ "meeting_id": "2026-01" }));
        let by_id: HashMap<&str, &Value> = ids.iter().copied().zip(claims.iter()).collect();
        let mut seen = 0;
        for kind in ["ballot", "minute"] {
            let q: TypedQuery = serde_json::from_value(json!({
                "target_type": kind, "filters": [], "relations": [], "aggregate": "none",
                "aggregate_over": null }))
            .unwrap();
            let out = run(&q, &atoms, &[], Some(&policies));
            for row in out["rows"].as_array().unwrap() {
                for c in row["cites"].as_array().unwrap() {
                    assert_eq!(&c, by_id.get(c["claim"].as_str().unwrap()).unwrap(), "{c}");
                    seen += 1;
                }
            }
        }
        assert_eq!(seen, 3, "every claim reached by a query of its kind");
        assert_eq!(
            by_id["claim-2"]["fields"]["member"], "Bob",
            "a ref is named"
        );
        assert_eq!(by_id["claim-1"]["about"], "January meeting");

        let text = render_table("council", &records, &claims, false);
        for line in [
            "entity-m1 meeting \"January meeting\" {meeting_id=2026-01}",
            "claim-1 ballot about \"January meeting\" {member=Ann, cast=aye} in minutes-1",
            "claim-3 minute about \"January meeting\" in minutes-1",
        ] {
            assert!(text.lines().any(|l| l == line), "{line:?} not in:\n{text}");
        }
        assert!(
            text.contains(
                r#"note={"status":"unknown","reason":"rule `nays` does not read `note`"}"#
            ),
            "an unknown field is shown with its reason: {text}"
        );
        assert!(
            !text.contains("Ayes: Ann.") && !text.contains("__"),
            "{text}"
        );
        let quoted = render_table("council", &records, &claims, true);
        assert!(
            quoted.contains("in minutes-1 \"Bob voted against the motion.\""),
            "{quoted}"
        );
    }

    #[test]
    fn query_evidence_distinguishes_unchanged_replaced_and_unpinned_sources() {
        let (mut atoms, policies) = atlas();
        let pin = |document, text_digest, record_digest, revision| {
            json!({
                "document": document, "text_sha256": text_digest, "record_sha256": record_digest,
                "ordinal": 0, "start": 3, "end": 11, "revision": revision,
            })
        };
        let unchanged = pin("issue", "issue-text", "issue-record", "issue-r1");
        let prior_code = pin("code", "code-parent", "parent-record", "parent");
        for atom in &mut atoms {
            if let AtomEnvelope::Claim(claim) = atom {
                let pin = match claim.id.as_str() {
                    "claim-1" => &unchanged,
                    "claim-2" => &prior_code,
                    _ => continue,
                };
                claim.attributes.insert(PIN_ATTRIBUTE.into(), pin.clone());
            }
        }
        let records = HashMap::from([
            (
                "issue".into(),
                vec![(0, "issue-text".into(), "issue-record".into())],
            ),
            (
                "code".into(),
                vec![(0, "code-merge".into(), "merge-record".into())],
            ),
        ]);
        let q: TypedQuery = serde_json::from_value(json!({
            "target_type": "ballot", "filters": [], "relations": [], "aggregate": "none",
        }))
        .unwrap();
        let mut out = run(&q, &atoms, &[], Some(&policies));
        attach_pins(&mut out, &atoms, Some(&records));
        let by_id: HashMap<_, _> = out["rows"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|r| r["cites"].as_array().unwrap())
            .map(|c| (c["claim"].as_str().unwrap(), c))
            .collect();
        assert_eq!(by_id["claim-1"]["pin"], unchanged);
        assert_eq!(by_id["claim-1"]["pin_status"], "current");
        assert_eq!(by_id["claim-2"]["pin"], prior_code);
        assert_ne!(by_id["claim-2"]["pin_status"], "current");
        assert!(render(&out).contains("revision parent; text code-parent [3, 11) code points"));
        assert!(render(&out).contains("do not use it as current evidence"));

        let unpinned: TypedQuery = serde_json::from_value(json!({
            "target_type": "minute", "filters": [], "relations": [], "aggregate": "none",
        }))
        .unwrap();
        let mut out = run(&unpinned, &atoms, &[], Some(&policies));
        attach_pins(&mut out, &atoms, Some(&records));
        assert_eq!(
            out["rows"][0]["cites"][0]["pin_status"],
            crate::bundle_history::NOT_JUDGED
        );
        assert!(out["rows"][0]["cites"][0].get("pin").is_none());
    }

    #[test]
    fn a_row_resting_only_on_derived_statements_is_never_called_stated() {
        let (mut atoms, policies) = atlas();
        let ballot: TypedQuery = serde_json::from_value(json!({
            "target_type": "ballot", "filters": [], "relations": [], "aggregate": "none",
        }))
        .unwrap();
        let minute: TypedQuery = serde_json::from_value(json!({
            "target_type": "minute", "filters": [], "relations": [], "aggregate": "none",
        }))
        .unwrap();
        let answered = |q: &TypedQuery, atoms: &[AtomEnvelope]| {
            let mut out = run(q, atoms, &[], Some(&policies));
            out["answer"] = json!(crate::coverage::STATED);
            out["answer_why"] = json!("2 row(s) in the store");
            out
        };
        let derive = |atoms: &mut Vec<AtomEnvelope>, ids: &[&str]| {
            for a in atoms.iter_mut() {
                if let AtomEnvelope::Claim(c) = a {
                    if ids.contains(&c.id.as_str()) {
                        c.attributes.insert(
                            BENCH_DERIVED_ATTRIBUTE.into(),
                            json!({"derivation": "bench"}),
                        );
                    }
                }
            }
        };
        // One ballot statement derived: the answer stays stated, its cite marked.
        derive(&mut atoms, &["claim-1"]);
        let mut out = answered(&ballot, &atoms);
        mark_derived(&mut out, &atoms);
        assert_eq!(out["answer"], crate::coverage::STATED);
        let cites: Vec<&Value> = out["rows"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|r| r["cites"].as_array().unwrap())
            .collect();
        assert!(
            cites
                .iter()
                .any(|c| c["claim"] == "claim-1" && c["derived"] == true)
        );
        assert!(
            cites
                .iter()
                .all(|c| c["claim"] == "claim-1" || c.get("derived").is_none())
        );
        // A query that reaches no derived statement is byte for byte as before.
        let before = answered(&minute, &atoms);
        let mut after = before.clone();
        mark_derived(&mut after, &atoms);
        assert_eq!(
            serde_json::to_string(&before).unwrap(),
            serde_json::to_string(&after).unwrap()
        );
        // Every ballot row derived: the answer is `derived`, and the text says so.
        let ids: Vec<String> = cites
            .iter()
            .filter_map(|c| c["claim"].as_str().map(str::to_string))
            .collect();
        derive(
            &mut atoms,
            &ids.iter().map(String::as_str).collect::<Vec<_>>(),
        );
        let mut out = answered(&ballot, &atoms);
        mark_derived(&mut out, &atoms);
        assert_eq!(out["answer"], crate::coverage::DERIVED);
        assert!(!render(&out).contains("answer: stated"), "{}", render(&out));
        assert!(render(&out).contains("derived: by the bench"));
    }

    /// A query that leaves part of its question unexpressed answers a weaker
    /// question: its rows are never called stated, and no rows is never the
    /// record's silence. Both say which part, and the rows stay. A query that
    /// expresses all of it is left as it was.
    #[test]
    fn what_the_query_does_not_express_is_not_searched() {
        let stated = |rows: usize| {
            json!({
                "answer": crate::coverage::STATED, "answer_why": "4 row(s) in the store",
                "rows": (0..rows).map(|i| json!({ "name": format!("coin {i}") })).collect::<Vec<_>>(),
            })
        };
        let mut out = stated(4);
        mark_not_expressed(&mut out, &["king of the East Angles".to_string()]);
        assert_eq!(out["answer"], crate::coverage::NOT_SEARCHED);
        assert_eq!(
            out["answer_why"],
            "the query does not express 'king of the East Angles', so the record was not \
             searched for it; the 4 row(s) match the rest of the question, not all of it"
        );
        assert_eq!(out["rows"].as_array().unwrap().len(), 4);
        assert_eq!(out["not_expressed"], json!(["king of the East Angles"]));

        let mut silent = json!({ "answer": crate::coverage::SEARCHED_NOT_FOUND, "rows": [] });
        mark_not_expressed(&mut silent, &["metallurgical".to_string()]);
        assert_eq!(silent["answer"], crate::coverage::NOT_SEARCHED);

        let mut whole = stated(4);
        mark_not_expressed(&mut whole, &[]);
        assert_eq!(whole, stated(4));
    }

    /// An empty answer whose query finds rows without its "not" conditions is
    /// the query's emptiness, not the record's silence; one whose query finds
    /// nothing either way is left to the coverage.
    #[test]
    fn an_answer_emptied_by_its_own_negations_is_not_an_absence() {
        let negations = Taken {
            negations: true,
            listed_values: false,
        };
        let why = emptied_by(
            "coin",
            &json!({ "rows": [{ "name": "a" }, { "name": "b" }] }),
            negations,
        )
        .expect("two coins excluded by the negation");
        assert!(why.starts_with(
            "2 coin(s) in the store (a, b) match this query without its negated (`not`) conditions,"
        ));
        assert!(emptied_by("coin", &json!({ "rows": [] }), negations).is_none());
        let both = Taken {
            negations: true,
            listed_values: true,
        };
        let why = emptied_by(
            "person",
            &json!({ "rows": [{ "name": "Descartes" }] }),
            both,
        )
        .unwrap();
        assert!(why.contains(
            "without its negated (`not`) conditions and its pick of one value of a listed attribute"
        ));
    }

    /// A stated answer whose negations left rows out names them; one whose
    /// negations left nothing out, or that had none to leave, says nothing.
    #[test]
    fn a_stated_answer_names_the_rows_its_negations_left_out() {
        let stated = json!({ "rows": [{ "atom_id": "c1", "name": "Offa gold dinar" }] });
        let found = json!({ "rows": [
            { "atom_id": "c1", "name": "Offa gold dinar" },
            { "atom_id": "c2", "name": "Coenwulf gold mancus" },
        ] });
        let why = left_out_by_negations("coin", &stated, &found)
            .expect("the mancus was left out by the negation");
        assert!(
            why.starts_with("1 more coin(s) in the store (Coenwulf gold mancus) match this query without its negated (`not`) conditions"),
            "{why}"
        );
        assert!(left_out_by_negations("coin", &stated, &stated).is_none());
    }

    /// One value of a listed attribute is a pick among overlapping values:
    /// an empty answer that another value would fill is not an absence; a
    /// free-text or numeric filter is not such a pick.
    #[test]
    fn an_absence_resting_on_one_listed_value_is_not_judged() {
        use corpus_engine::enrichment::ontology::TypeIndex;
        let policies = serde_json::from_value::<understanding_vocab::ontology::decl::OntologyV1>(
            json!({ "types": [
                { "name": "person", "kind": "entity" },
                { "name": "coin", "kind": "entity" },
                { "name": "coin_fact", "kind": "claim", "force": "assertive", "subject": "coin",
                  "attributes": [{ "name": "metal", "type": "text", "values": ["gold", "copper"], "exclusive": true }] },
                { "name": "view", "kind": "claim", "force": "assertive", "subject": "person",
                  "attributes": [{ "name": "stance", "type": "text", "values": ["holds", "argues for"] },
                                 { "name": "gloss", "type": "text" }] },
            ]}),
        )
        .unwrap()
        .into_policies();
        let index = TypeIndex::from_policies(&policies);
        let filter = |attribute: &str, value: Value, negate: bool| -> typed::AttrFilter {
            serde_json::from_value(
                json!({ "attribute": attribute, "op": "eq", "value": value, "negate": negate }),
            )
            .unwrap()
        };
        assert!(picks_a_listed_value(
            &index,
            "view",
            &filter("stance", json!("argues for"), false)
        ));
        assert!(!picks_a_listed_value(
            &index,
            "view",
            &filter("stance", json!("argues for"), true)
        ));
        assert!(!picks_a_listed_value(
            &index,
            "view",
            &filter("gloss", json!("x"), false)
        ));
        assert!(!picks_a_listed_value(
            &index,
            "person",
            &filter("stance", json!("holds"), false)
        ));
        // Declared exclusive, one value is no pick among overlapping ones:
        // whether the answer is an absence is the judge's (`set_aside`).
        assert!(!picks_a_listed_value(
            &index,
            "coin_fact",
            &filter("metal", json!("copper"), false)
        ));

        let listed = Taken {
            negations: false,
            listed_values: true,
        };
        let why = emptied_by(
            "person",
            &json!({ "rows": [{ "name": "Giulio Tononi" }, { "name": "Christof Koch" }] }),
            listed,
        )
        .expect("two people hold it with another stance");
        assert!(why.starts_with(
            "2 person(s) in the store (Giulio Tononi, Christof Koch) match this query without its pick of one value of a listed attribute,"
        ));
    }

    /// An empty answer the looser reading fills is not an absence, and names
    /// the rows; none, and it stands.
    #[test]
    fn an_absence_the_looser_reading_fills_is_not_judged() {
        let why = split_across("mint", &json!({ "rows": [{ "name": "Gipeswic" }] }))
            .expect("the looser reading found Gipeswic");
        assert!(why.starts_with("1 mint(s) in the store (Gipeswic) match this query when its conditions on one statement are read over all the statements"), "{why}");
        assert!(split_across("mint", &json!({ "rows": [] })).is_none());
    }

    /// The install-proof read's statement holding only the mint, its ruler
    /// marked "the window read states no value" while its own words name
    /// Beonna: the mark is not trusted for an absence of Beonna's mints. A
    /// quote that does not name him, or a ruler the reader did not mark
    /// unknown, leaves the absence standing.
    #[test]
    fn a_field_marked_unstated_whose_quote_names_the_record_is_not_trusted() {
        let policies = serde_json::from_value::<understanding_vocab::ontology::decl::OntologyV1>(
            json!({ "types": [
                { "name": "coin", "kind": "entity" },
                { "name": "mint", "kind": "entity" },
                { "name": "ruler", "kind": "entity" },
                { "name": "coin_fact", "kind": "claim", "force": "assertive", "subject": "coin",
                  "attributes": [{ "name": "ruler", "type": "ref", "of": "ruler" },
                                 { "name": "mint", "type": "ref", "of": "mint" }] },
            ]}),
        )
        .unwrap()
        .into_policies();
        let entity = |id: &str, name: &str, ty: &str| {
            json!({"atom_type": "Entity", "data": {"id": id, "canonical_name": name, "entity_type": ty,
                "first_appearance": {"chunk_id": "sec_1"}, "description": "", "salience": 0.0,
                "enrichment_depth": "extracted", "attributes": {}}})
        };
        let fact = |quote: &str, ruler_status: &str| {
            json!({"atom_type": "Claim", "data": {"id": "claim-0018", "content": quote,
                "discourse_act": "assert", "epistemic_status": "attributed", "scope": "universal",
                "evidence": [{"chunk_id": "sec_1"}], "subject": "entity-1", "claim_kind": "coin_fact",
                "enrichment_depth": "extracted",
                "attributes": {"mint": "entity-31",
                    "__document_read_fields": {"ruler": {"status": ruler_status, "reason": "the window read states no value"}},
                    "__document_read_pin": {"document": "d", "start": 0, "end": 98, "source_excerpt": quote}}}})
        };
        let atoms = |quote: &str, status: &str| -> Vec<AtomEnvelope> {
            serde_json::from_value(json!([
                entity("entity-1", "Beonna silver penny of Efe", "coin"),
                entity("entity-31", "Gipeswic", "mint"),
                entity("entity-41", "Beonna", "ruler"),
                fact(quote, status)
            ]))
            .unwrap()
        };
        let reach = typed::Reach {
            target_type: "mint".into(),
            relations: vec!["coin_fact.mint".into(), "coin_fact.ruler".into()],
            named: vec![typed::NamedRecord {
                name: "Beonna".into(),
                record_type: "ruler".into(),
                ids: vec!["entity-41".into()],
                ..Default::default()
            }],
            ..Default::default()
        };
        let penny = "A silver penny of Beonna, king of the East Angles, struck at the Gipeswic\nmint by the moneyer Efe.";
        let why = unread_mentions(&atoms(penny, "unknown"), Some(&policies), &reach)
            .expect("the quote names Beonna");
        assert!(why.contains("claim-0018 (coin_fact.ruler)"), "{why}");
        let other = "A silver penny struck at the Gipeswic mint by the moneyer Efe.";
        assert!(unread_mentions(&atoms(other, "unknown"), Some(&policies), &reach).is_none());
        assert!(unread_mentions(&atoms(penny, "supported"), Some(&policies), &reach).is_none());
        // "Beonnas" is not the name.
        let longer = "A penny of the Beonnas struck at the Gipeswic mint.";
        assert!(unread_mentions(&atoms(longer, "unknown"), Some(&policies), &reach).is_none());
        // The statement's voice is the record: the reader gave Beonna as who
        // says it and marked the ruler unstated (federalist-10-51-doc,
        // 2026-12-07: Madison as `said_by` of his own positions, `holder`
        // marked unstated, "What positions does Madison take on faction?"
        // answered `searched, not found`). Another voice leaves it standing.
        let voiced = |by: &str| -> Vec<AtomEnvelope> {
            let mut all = atoms(other, "unknown");
            let mut v = serde_json::to_value(&all[3]).unwrap();
            v["data"]["attributed_to"] = json!(by);
            all[3] = serde_json::from_value(v).unwrap();
            all
        };
        let why = unread_mentions(&voiced("entity-41"), Some(&policies), &reach)
            .expect("the statement is Beonna's own");
        assert!(why.contains("claim-0018 (coin_fact.ruler)"), "{why}");
        assert!(unread_mentions(&voiced("entity-1"), Some(&policies), &reach).is_none());
    }

    /// common-sense-doc (2026-12-07): the reader read 21 of Paine's positions
    /// with idea "monarchy", and RESOLVE linked none, since the name is on
    /// five idea records; "What positions does Paine take on monarchy?"
    /// answered `searched, not found`. A statement read with a value naming
    /// the asked record, linked to no record, is no absence. Linked to
    /// another record, or read with another value, the absence stands.
    #[test]
    fn a_read_value_naming_the_record_but_linked_nowhere_is_no_absence() {
        let policies = serde_json::from_value::<understanding_vocab::ontology::decl::OntologyV1>(
            json!({ "types": [
                { "name": "person", "kind": "entity" },
                { "name": "idea", "kind": "entity" },
                { "name": "position", "kind": "claim", "force": "assertive", "subject": "person",
                  "attributes": [{ "name": "idea", "type": "ref", "of": "idea" }] },
            ]}),
        )
        .unwrap()
        .into_policies();
        let entity = |id: &str, name: &str, ty: &str| {
            json!({"atom_type": "Entity", "data": {"id": id, "canonical_name": name, "entity_type": ty,
                "first_appearance": {"chunk_id": "sec_1"}, "description": "", "salience": 0.0,
                "enrichment_depth": "extracted", "attributes": {}}})
        };
        let position = |read: &str, linked: Option<&str>| {
            let mut attributes = json!({
                "__document_read_fields": {"idea": {"status": "supported", "value": read, "evidence": read}}});
            if let Some(id) = linked {
                attributes["idea"] = json!(id);
            }
            json!({"atom_type": "Claim", "data": {"id": "claim-0013",
                "content": "There is something exceedingly ridiculous in the composition of monarchy.",
                "discourse_act": "assert", "epistemic_status": "attributed", "scope": "universal",
                "evidence": [{"chunk_id": "sec_1"}], "subject": "entity-1", "claim_kind": "position",
                "enrichment_depth": "extracted", "attributes": attributes}})
        };
        let atoms = |read: &str, linked: Option<&str>| -> Vec<AtomEnvelope> {
            serde_json::from_value(json!([
                entity("entity-1", "Paine", "person"),
                entity("entity-2", "monarchy", "idea"),
                entity("entity-3", "monarchy", "idea"),
                entity("entity-4", "independence", "idea"),
                position(read, linked)
            ]))
            .unwrap()
        };
        let reach = typed::Reach {
            target_type: "position".into(),
            relations: vec!["position.idea".into()],
            named: vec![typed::NamedRecord {
                name: "monarchy".into(),
                record_type: "idea".into(),
                ids: vec!["entity-2".into()],
                ..Default::default()
            }],
            ..Default::default()
        };
        let why = unread_mentions(&atoms("monarchy", None), Some(&policies), &reach)
            .expect("the statement reads monarchy and is linked nowhere");
        assert!(
            why.contains("claim-0013 (position.idea read \"monarchy\")"),
            "{why}"
        );
        assert!(why.contains("linked to no record"), "{why}");
        assert!(
            unread_mentions(
                &atoms("monarchy", Some("entity-4")),
                Some(&policies),
                &reach
            )
            .is_none()
        );
        assert!(unread_mentions(&atoms("independence", None), Some(&policies), &reach).is_none());
    }
}
