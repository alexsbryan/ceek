// SPDX-License-Identifier: AGPL-3.0-or-later
//! Typed queries across two installed atlases. A name detector never supplies
//! the outside-identifier bridge required by promise 13.

use std::collections::BTreeMap;
use std::fs;

use corpus_engine::atlas_traversal::typed::TypedQuery;
use corpus_engine_atlas_reader::bundle::read_atlas;
use corpus_engine_atlas_reader::cross_corpus::CrossCorpusEdgesFile;
use corpus_engine_atlas_reader::party_bridge::{LoadedPartyBridges, read_table, sha256};
use serde::Deserialize;
use serde_json::{Value, json};
use sovereign_enrichment_catalog::paths;
use understanding_vocab::atoms::AtomEnvelope;

use super::{attach_pins, mark_derived, run_reached};

mod link_proof;

const USAGE: &str = "usage: ceek-enrich ontology query --corpora <sec-id>,<court-id> '<{\"local\": typed query, \"peer\": typed query}>' | --file <path> [--json]";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PairQuery {
    local: TypedQuery,
    peer: TypedQuery,
}

struct Side {
    corpus: String,
    out: Value,
    current: crate::bundle_history::CurrentRecords,
    atoms: Vec<AtomEnvelope>,
    bridges: Option<CrossCorpusEdgesFile>,
    bridge_hash: Option<String>,
    bridge_error: Option<String>,
    table: Option<LoadedPartyBridges>,
    table_error: Option<String>,
    recipe_hash: Option<String>,
    atlas_hashes: BTreeMap<String, String>,
}

pub(super) fn query(args: &[String]) -> i32 {
    let (local_id, peer_id, question, compact) = match parse(args) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("error: {e}\n{USAGE}");
            return 2;
        }
    };
    let local = match run_side(&local_id, &question.local) {
        Ok(v) => v,
        Err(e) => {
            print_result(
                &json!({"corpora": [local_id, peer_id],
                    "refusal": crate::coverage::QUERY_INVALID, "reason": e}),
                compact,
            );
            return crate::coverage::EXIT_QUERY_INVALID;
        }
    };
    if !paths::index_root(&peer_id)
        .join("atlas/atoms.json")
        .is_file()
    {
        print_result(
            &json!({"corpora": [local_id, peer_id],
                "answer": crate::coverage::NOT_SEARCHED,
                "links": [], "gaps": [{"code": "missing_peer_corpus",
                    "reason": "the named peer has no installed atlas"}],
                "local": local.out}),
            compact,
        );
        return 0;
    }
    let peer = match run_side(&peer_id, &question.peer) {
        Ok(v) => v,
        Err(e) => {
            print_result(
                &json!({"corpora": [local_id, peer_id],
                "refusal": crate::coverage::QUERY_INVALID, "reason": e,
                "local": local.out}),
                compact,
            );
            return crate::coverage::EXIT_QUERY_INVALID;
        }
    };
    if local.out.get("refusal").is_some() || peer.out.get("refusal").is_some() {
        print_result(
            &json!({"corpora": [local_id, peer_id],
            "refusal": crate::coverage::QUERY_INVALID,
            "local": local.out, "peer": peer.out}),
            compact,
        );
        return crate::coverage::EXIT_QUERY_INVALID;
    }
    let (links, gaps) = match link_proof::identifier_links(&local, &peer) {
        Ok(v) => v,
        Err(e) => {
            print_result(
                &json!({"corpora": [local_id, peer_id],
                "refusal": crate::coverage::QUERY_INVALID, "reason": e,
                "local": local.out, "peer": peer.out}),
                compact,
            );
            return crate::coverage::EXIT_QUERY_INVALID;
        }
    };
    let answer = if links.is_empty() {
        crate::coverage::NOT_SEARCHED
    } else {
        crate::coverage::DERIVED
    };
    print_result(
        &json!({"corpora": [local.corpus, peer.corpus],
        "answer": answer, "links": links, "gaps": gaps,
        "local": local.out, "peer": peer.out}),
        compact,
    );
    0
}

fn print_result(out: &Value, compact: bool) {
    if compact {
        println!("{out}");
    } else {
        println!("{}", serde_json::to_string_pretty(out).expect("JSON value"));
    }
}

fn parse(args: &[String]) -> Result<(String, String, PairQuery, bool), String> {
    let (mut corpora, mut file, mut compact) = (None, None, false);
    let mut positional = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--corpora" => {
                if corpora.is_some() {
                    return Err("--corpora was supplied twice".into());
                }
                corpora = Some(args.get(i + 1).ok_or("--corpora needs two ids")?.as_str());
                i += 1;
            }
            "--file" => {
                if file.is_some() {
                    return Err("--file was supplied twice".into());
                }
                file = Some(args.get(i + 1).ok_or("--file needs a path")?.as_str());
                i += 1;
            }
            "--json" => compact = true,
            flag if flag.starts_with("--") => return Err(format!("unexpected argument `{flag}`")),
            value => positional.push(value),
        }
        i += 1;
    }
    let ids = corpora.ok_or("--corpora is required")?;
    let mut parts = ids.split(',');
    let local = parts.next().unwrap_or_default();
    let peer = parts.next().unwrap_or_default();
    if parts.next().is_some() || !valid_id(local) || !valid_id(peer) || local == peer {
        return Err("--corpora needs two different corpus ids, separated by one comma".into());
    }
    let text = match (positional.as_slice(), file) {
        ([text], None) => (*text).to_string(),
        ([], Some(path)) => std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?,
        _ => return Err("give one query JSON or one --file".into()),
    };
    let question: PairQuery =
        serde_json::from_str(&text).map_err(|e| format!("the two-corpus query is invalid: {e}"))?;
    if question.local.target_type != "company" || question.peer.target_type != "case" {
        return Err(
            "the two-corpus bridge requires a local company query and a peer case query".into(),
        );
    }
    Ok((local.into(), peer.into(), question, compact))
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn run_side(corpus: &str, q: &TypedQuery) -> Result<Side, String> {
    let index_root = paths::index_root(corpus);
    let atlas_dir = index_root.join("atlas");
    let recipe_dir = paths::recipes_dir().join(corpus);
    let recipe_hash = Some(checked_recipe_hash(corpus, &index_root, &recipe_dir)?);
    let (atoms, edges, policies) = read_atlas(&atlas_dir)
        .map_err(|e| format!("corpus `{corpus}` has no readable atlas: {e}"))?;
    let (table, table_error) = match policies
        .as_ref()
        .and_then(|p| p.derivation.party_bridges.as_ref())
    {
        Some(decl) => match read_table(&recipe_dir, decl) {
            Ok(table) => (Some(table), None),
            Err(e) => (None, Some(e)),
        },
        None => (None, None),
    };
    let mut atlas_hashes = BTreeMap::new();
    for name in ["atoms.json", "edges.json", "ontology.json"] {
        if let Ok(bytes) = fs::read(atlas_dir.join(name)) {
            atlas_hashes.insert(name.into(), sha256(&bytes));
        }
    }
    let (mut out, reach) = run_reached(q, &atoms, &edges, policies.as_ref());
    let rows = out["rows"].as_array().map_or(0, Vec::len);
    let (answer, why, coverage) =
        crate::coverage::answer(corpus, &atlas_dir, &atoms, &reach, rows)?;
    if answer == crate::coverage::QUERY_INVALID {
        out["refusal"] = json!(answer);
        out["message"] = json!(why);
    } else {
        out["answer"] = json!(answer);
        out["answer_why"] = json!(why);
    }
    out["coverage"] = coverage;
    let current = crate::bundle_history::current_records(&index_root)?;
    attach_pins(&mut out, &atoms, Some(&current));
    mark_derived(&mut out, &atoms);
    crate::lifetime::attach(&mut out, &index_root, &atoms, &atoms)
        .map_err(|e| format!("{corpus}: claim lifetime: {e}"))?;
    let (bridges, bridge_hash, bridge_error) = load_bridge(&atlas_dir);
    Ok(Side {
        corpus: corpus.into(),
        out,
        current,
        atoms,
        bridges,
        bridge_hash,
        bridge_error,
        table,
        table_error,
        recipe_hash,
        atlas_hashes,
    })
}

fn checked_recipe_hash(
    corpus_id: &str,
    index_root: &std::path::Path,
    recipe_dir: &std::path::Path,
) -> Result<String, String> {
    let path = recipe_dir.join("recipe.toml");
    let bytes = fs::read(&path).map_err(|e| format!("missing_source: {}: {e}", path.display()))?;
    let registered = sha256(&bytes);
    let built = corpus_index::corpus::Corpus::recipe_sha256_for_local_index(
        index_root
            .parent()
            .ok_or("stale_recipe: index root has no parent")?,
        corpus_id,
    )
    .ok_or_else(|| {
        format!(
            "stale_recipe: {} has no installed recipe stamp",
            index_root.display()
        )
    })?;
    if registered != built {
        return Err(format!(
            "stale_recipe: registered recipe {} hashes to {registered}, but atlas source was built from {built}",
            path.display()
        ));
    }
    let atlas = index_root.join("atlas");
    let resolved = corpus_index::corpus::Corpus::recipe_sha256_in(&atlas).ok_or_else(|| {
        format!(
            "stale_recipe: {} has no completed atlas recipe stamp",
            atlas.display()
        )
    })?;
    if registered != resolved {
        return Err(format!(
            "stale_recipe: registered recipe {} hashes to {registered}, but atlas was resolved from {resolved}",
            path.display()
        ));
    }
    Ok(registered)
}

fn load_bridge(
    atlas_dir: &std::path::Path,
) -> (Option<CrossCorpusEdgesFile>, Option<String>, Option<String>) {
    let path = atlas_dir.join("cross_corpus_edges.json");
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (None, None, None),
        Err(e) => return (None, None, Some(format!("{}: {e}", path.display()))),
    };
    let hash = sha256(&bytes);
    match serde_json::from_slice(&bytes) {
        Ok(file) => (Some(file), Some(hash), None),
        Err(e) => (None, Some(hash), Some(format!("{}: {e}", path.display()))),
    }
}

fn valid_bridge_file(file: &CrossCorpusEdgesFile, corpus: &str) -> bool {
    file.schema_version == CrossCorpusEdgesFile::SCHEMA_VERSION && file.local_corpus_id == corpus
}

fn normalize_cik(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.len() > 10 || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let number = trimmed.trim_start_matches('0');
    if number.is_empty() {
        return None;
    }
    Some(number.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_two_distinct_corpora_and_closed_query_shape() {
        let q = r#"{"local":{"target_type":"company","filters":[],"relations":[],"aggregate":"none"},"peer":{"target_type":"case","filters":[],"relations":[],"aggregate":"none"}}"#;
        let args = ["--corpora", "sec-v1,court-v1", q, "--json"].map(str::to_string);
        let (a, b, _, compact) = parse(&args).unwrap();
        assert_eq!(
            (a.as_str(), b.as_str(), compact),
            ("sec-v1", "court-v1", true)
        );
        let bad = ["--corpora", "sec-v1,sec-v1", q].map(str::to_string);
        assert!(parse(&bad).is_err());
        let wrong_type = q.replace("\"company\"", "\"person\"");
        let bad = ["--corpora", "sec-v1,court-v1", &wrong_type].map(str::to_string);
        assert!(parse(&bad).unwrap_err().contains("local company"));
    }

    #[test]
    fn cik_is_numeric_not_a_corporate_name() {
        assert_eq!(normalize_cik("0000021344").as_deref(), Some("21344"));
        assert_eq!(normalize_cik("0000"), None);
        assert_eq!(normalize_cik("Acme Corp"), None);
    }

    #[test]
    fn a_changed_registered_recipe_cannot_rename_an_old_atlas_version() {
        let dir = tempfile::tempdir().unwrap();
        let index = dir.path().join("index");
        let partition = dir.path().join("index-partition-local");
        let recipe = dir.path().join("recipe");
        fs::create_dir_all(&index).unwrap();
        fs::create_dir_all(&partition).unwrap();
        fs::create_dir_all(index.join("atlas")).unwrap();
        fs::create_dir_all(&recipe).unwrap();
        fs::write(recipe.join("recipe.toml"), b"old recipe\n").unwrap();
        let old = sha256(b"old recipe\n");
        fs::write(
            partition.join(corpus_index::corpus::RECIPE_STAMP_FILENAME),
            format!("{old}\n"),
        )
        .unwrap();
        fs::write(
            index
                .join("atlas")
                .join(corpus_index::corpus::RECIPE_STAMP_FILENAME),
            format!("{old}\n"),
        )
        .unwrap();
        assert_eq!(checked_recipe_hash("index", &index, &recipe).unwrap(), old);
        fs::write(recipe.join("recipe.toml"), b"new recipe\n").unwrap();
        assert!(
            checked_recipe_hash("index", &index, &recipe)
                .unwrap_err()
                .contains("stale_recipe")
        );
        let new = sha256(b"new recipe\n");
        // A subsequent install can refresh the index stamp while the old
        // atlas remains. The completed resolve stamp must still refuse it.
        fs::write(
            partition.join(corpus_index::corpus::RECIPE_STAMP_FILENAME),
            format!("{new}\n"),
        )
        .unwrap();
        assert!(
            checked_recipe_hash("index", &index, &recipe)
                .unwrap_err()
                .contains("atlas was resolved from")
        );
    }
}
