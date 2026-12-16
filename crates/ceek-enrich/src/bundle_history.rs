// SPDX-License-Identifier: AGPL-3.0-or-later
//! A record's findings from source revisions the corpus has since moved past
//! (option (A), 2026-11-22; demo/findings.sh). A refresh archives the
//! ontology families exported over the departing documents, each under its
//! source snapshot (`corpus_index::index::history`). This view reads those
//! archives for claims about the bundle's record and keeps them apart from the
//! current items, each with a status from comparing its pin with the current
//! record of the same source:
//!
//! - `needs review for current use`: the pinned document's current text or
//!   record differs from the pin (or the document is no longer held). The
//!   finding stays valid as history, at its pinned revision, and its citation
//!   opens through `GET /oicp/v1/text/{text_sha256}` when the pin has a range.
//! - `currency not judged`: the archived claim carries no pin (read before
//!   pins, or from a document with no canonical text). Nothing guesses one.
//!
//! - `source unchanged; not among the current findings`: the pinned
//!   document's current record is the pin's, but no current finding is the
//!   same finding. The evidence is the same and the reading is not (a rule or
//!   pass changed, say), so it is kept, not dropped.
//!
//! An archived claim is left out only when it is a duplicate of a current
//! finding: [`finding_identity`] equal (oc-eaagai: the same quote can carry
//! another claim or another voice, so nothing weaker counts). Current reads,
//! RESOLVE and the current items are unchanged: history is only ever this
//! separate list.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use corpus_engine::enrichment::atlas::resolution_rules::{PIN_ATTRIBUTE, RULE_ATTRIBUTE};
use corpus_index::index::history::{archive_ids, record_sha256, source_snapshot};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The status a pin's source no longer matches.
pub const NEEDS_REVIEW: &str = "needs review for current use";
/// The status of an archived claim with no pin.
pub const NOT_JUDGED: &str = "currency not judged";
/// The status of an archived claim whose source is current but whose finding
/// is not.
pub const SOURCE_UNCHANGED: &str = "source unchanged; not among the current findings";

/// A finding's identity across builds: its claim in canonical JSON with only
/// what one build numbers removed. The claim id is dropped, the subject and the
/// voice are their entities' `(type, name)`, and the evidence is each ref's
/// `(document, passage)`, without chunk numbers. Everything else is in it: the
/// content, kind, act, scope, quote and every attribute, the rule (provenance),
/// the read fields and the pin among them. `entity` resolves an entity id in
/// the claim's own graph.
pub fn finding_identity(claim: &Value, entity: &dyn Fn(&str) -> Option<Value>) -> String {
    let mut c = claim.clone();
    let name_of = |v: &Value| -> Value {
        v.as_str().and_then(entity).map_or(Value::Null, |e| {
            json!([e["entity_type"], e["canonical_name"]])
        })
    };
    if let Some(obj) = c.as_object_mut() {
        obj.remove("id");
        for field in ["subject", "attributed_to"] {
            if let Some(v) = obj.get(field).cloned() {
                obj.insert(field.into(), name_of(&v));
            }
        }
        if let Some(Value::Array(refs)) = obj.get("evidence").cloned() {
            let refs: Vec<Value> = refs
                .iter()
                .map(|r| json!([r["source_doc_id"], r["passage_preview"]]))
                .collect();
            obj.insert("evidence".into(), Value::Array(refs));
        }
    }
    corpus_index::index::history::canonical_json(&c)
}

/// A current item's pin against its document's current record: `current`, or
/// `not the current source` when the item was read from a text the document no
/// longer holds (a read kept from before a refresh). The item is then not
/// shown as current without saying so.
pub fn pin_status(current: &CurrentRecords, pin: &Value) -> &'static str {
    // A table relation's pin names a table and a row, not a document: it is
    // current while that table still holds those bytes and that row.
    if pin.get("table").is_some() {
        return match corpus_engine::enrichment::atlas::resolution_tables::table_pin_holds(pin) {
            Ok(()) => "current",
            Err(_) => "not the current source: the table it was read from changed or is gone",
        };
    }
    if pin_is_current(current, pin) {
        "current"
    } else {
        "not the current source: read from a text this document no longer holds"
    }
}

/// Whether the source `pin` names holds, now, exactly one document with the
/// pinned text and record digests. A source's documents are told apart by
/// their content, never by ordinal: an ordinal is a place within one
/// snapshot, so a section that moved is current when one row still holds its
/// text and record, and a row that took its place with other content is not.
/// Two current rows holding the same text and record are not one document,
/// so neither is judged the pinned one.
pub fn pin_is_current(current: &CurrentRecords, pin: &Value) -> bool {
    let pinned = (
        pin["text_sha256"].as_str().unwrap_or_default(),
        pin["record_sha256"].as_str().unwrap_or_default(),
    );
    let Some(rows) = pin["document"].as_str().and_then(|d| current.get(d)) else {
        return false;
    };
    rows.iter()
        .filter(|(_, text, record)| (text.as_str(), record.as_str()) == pinned)
        .count()
        == 1
}

/// Each source's current documents, `(ordinal, text_sha256, record_sha256)`,
/// by source id.
pub type CurrentRecords = HashMap<String, Vec<(u32, String, String)>>;

/// The current documents of each source the index holds, by source id.
pub fn current_records(index_root: &Path) -> Result<CurrentRecords, String> {
    let mut out: CurrentRecords = HashMap::new();
    corpus_index::index::for_each_document_row(index_root, |row| {
        out.entry(row.doc_id.clone()).or_default().push((
            row.ordinal,
            row.text_sha256.to_hex(),
            record_sha256(row.metadata.as_deref()),
        ));
        Ok(())
    })
    .map_err(|e| format!("{}: documents layer: {e}", index_root.display()))?;
    Ok(out)
}

/// The current source snapshot of the corpus at `index_root`, as JSON (null
/// with no documents layer).
pub fn current_snapshot(index_root: &Path) -> Result<Value, String> {
    Ok(source_snapshot(index_root)
        .map_err(|e| e.to_string())?
        .map_or(Value::Null, Value::String))
}

/// One archived claim about a record, as [`history`] needs it: the claim, its
/// voice's name and its [`finding_identity`], each resolved in its own
/// archive's graph.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Archived {
    claim: Value,
    voice: Option<String>,
    identity: String,
}

/// The claims of one archived family by their subject record, `(type, name)`,
/// each list in the family's row order.
type BySubject = HashMap<(String, String), Vec<Archived>>;

/// One archived family read and indexed by subject. An entity is the first
/// atom of its id, as the family's rows give them; a claim whose subject is no
/// entity of the family is about no record and is left out.
fn by_subject(layer: &corpus_index::index::OntologyLayer) -> BySubject {
    let atoms: Vec<Value> = layer
        .rows
        .iter()
        .filter(|r| r.record_type == "atom")
        .filter_map(|r| serde_json::from_str::<Value>(&r.payload).ok())
        .collect();
    let mut entities: HashMap<&str, &Value> = HashMap::new();
    for a in atoms.iter().filter(|a| a["atom_type"] == "Entity") {
        if let Some(id) = a["data"]["id"].as_str() {
            entities.entry(id).or_insert(&a["data"]);
        }
    }
    let entity = |id: &str| entities.get(id).copied();
    let owned = |id: &str| entity(id).cloned();
    let mut out: BySubject = HashMap::new();
    for atom in atoms.iter().filter(|a| a["atom_type"] == "Claim") {
        let claim = &atom["data"];
        let Some(subject) = claim["subject"].as_str().and_then(entity) else {
            continue;
        };
        let (Some(ty), Some(name)) = (
            subject["entity_type"].as_str(),
            subject["canonical_name"].as_str(),
        ) else {
            continue;
        };
        let voice = claim["attributed_to"]
            .as_str()
            .and_then(entity)
            .and_then(|e| e["canonical_name"].as_str())
            .map(str::to_string);
        out.entry((ty.to_string(), name.to_string()))
            .or_default()
            .push(Archived {
                claim: claim.clone(),
                voice,
                identity: finding_identity(claim, &owned),
            });
    }
    out
}

/// The kept index of archived claims by subject, under the enrichment
/// directory's `cache/` (beside `claim-identities/`).
pub const HISTORY_DIR: &str = "bundle-history";
const HISTORY_FORMAT: &str = "bundle-history-v1";
/// The index of one archive is split by its subject's digest into this many
/// files, so a bundle reads one small file of each archive, not its claims.
const BUCKETS: usize = 256;

fn bucket(subject_type: &str, subject_name: &str) -> usize {
    use sha2::{Digest, Sha256};
    let d = Sha256::digest(format!("{subject_type}\0{subject_name}").as_bytes());
    d[0] as usize % BUCKETS
}

/// The archived claims of `id` about the record `(subject_type,
/// subject_name)`, in the family's row order.
///
/// Why kept: an archive is written once and never changed (its directory is
/// named by the sha256 of its files), but every bundle parsed every archive
/// and searched it for each claim's subject and voice. On rung 12's live
/// harness (2026-12-01) that made one bundle grow from about 1.5 min at 2
/// archives to about 7 min at 44, an hourly snapshot adding one. Each
/// archive's claims are indexed by subject once, under `cache` (when given),
/// in [`BUCKETS`] files, with the names, sizes and modification times of the
/// family's files: an index whose family's files differ from what it names is
/// built again, never served.
fn archived_about(
    index_root: &Path,
    cache: Option<&Path>,
    id: &corpus_index::index::history::ArchiveId,
    subject_type: &str,
    subject_name: &str,
) -> Result<Vec<Archived>, String> {
    use corpus_index::index::history;
    let family_dir = history::archived_family_dir(index_root, id);
    let key = (subject_type.to_string(), subject_name.to_string());
    let b = bucket(subject_type, subject_name);
    let dir = cache.map(|c| c.join(format!("{}-{}-{}", id.snapshot, id.archive, id.family)));
    let files = crate::lifetime::listing(&family_dir)?;
    if let Some(dir) = &dir {
        let held = std::fs::read(dir.join("index.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .is_some_and(|v| v["format"] == HISTORY_FORMAT && v["files"] == files);
        if held {
            let path = dir.join(format!("{b:02x}.json"));
            let bucket: Vec<((String, String), Vec<Archived>)> = std::fs::read(&path)
                .map_err(|e| format!("{}: {e}", path.display()))
                .and_then(|bytes| {
                    serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))
                })?;
            return Ok(bucket
                .into_iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| v)
                .unwrap_or_default());
        }
    }
    let Some(layer) = history::archived_family(index_root, id).map_err(|e| e.to_string())? else {
        return Ok(Vec::new());
    };
    let mut all = by_subject(&layer);
    if let Some(dir) = &dir {
        // A failure to keep it costs the next bundle a read, nothing else.
        let _ = keep(dir, &all, &files);
    }
    Ok(all.remove(&key).unwrap_or_default())
}

/// Write one archive's index into `dir`: its buckets, then `index.json`, in a
/// sibling directory renamed into place, so a reader sees a whole index or
/// none (two bundles building the same archive at once: the second rename
/// fails and its copy is dropped).
fn keep(dir: &Path, all: &BySubject, files: &Value) -> std::io::Result<()> {
    let mut buckets: Vec<Vec<(&(String, String), &Vec<Archived>)>> = vec![Vec::new(); BUCKETS];
    for (k, v) in all {
        buckets[bucket(&k.0, &k.1)].push((k, v));
    }
    let tmp = dir.with_extension(format!("tmp-{}", std::process::id()));
    std::fs::create_dir_all(&tmp)?;
    for (i, mut entries) in buckets.into_iter().enumerate() {
        entries.sort_by(|a, b| a.0.cmp(b.0));
        std::fs::write(
            tmp.join(format!("{i:02x}.json")),
            serde_json::to_vec(&entries).map_err(std::io::Error::other)?,
        )?;
    }
    std::fs::write(
        tmp.join("index.json"),
        json!({ "format": HISTORY_FORMAT, "files": files }).to_string(),
    )?;
    if dir.exists() {
        std::fs::remove_dir_all(dir)?;
    }
    if std::fs::rename(&tmp, dir).is_err() {
        std::fs::remove_dir_all(&tmp)?;
    }
    Ok(())
}

/// The archived findings about the record of `subject_type` named
/// `subject_name`, each with its snapshot, archive, pin and status.
/// `current_findings` holds the [`finding_identity`] of each current claim.
/// `cache` keeps each archive's claims by subject ([`archived_about`]).
pub fn history(
    index_root: &Path,
    cache: Option<&Path>,
    subject_type: &str,
    subject_name: &str,
    current_findings: &HashSet<String>,
) -> Result<Value, String> {
    let current = current_records(index_root)?;
    let mut out = Vec::new();
    for id in archive_ids(index_root).map_err(|e| e.to_string())? {
        for found in archived_about(index_root, cache, &id, subject_type, subject_name)? {
            let claim = &found.claim;
            let pin = &claim["attributes"][PIN_ATTRIBUTE];
            let status = if !pin.is_object() {
                NOT_JUDGED
            } else if pin_is_current(&current, pin) {
                if current_findings.contains(&found.identity) {
                    continue;
                }
                SOURCE_UNCHANGED
            } else {
                NEEDS_REVIEW
            };
            let voice = found
                .voice
                .as_ref()
                .map_or(Value::Null, |n| Value::String(n.clone()));
            out.push(json!({
                "snapshot": id.snapshot,
                "archive": id.archive,
                "family": id.family,
                "claim": claim["id"],
                "kind": claim["claim_kind"],
                "content": claim["content"],
                "quote": claim["quotable_excerpt"],
                "voice": voice,
                "read_by": claim["attributes"][RULE_ATTRIBUTE]
                    .as_str()
                    .map_or(Value::Null, |r| Value::String(format!("rule:{r}"))),
                "pin": if pin.is_object() { pin.clone() } else { Value::Null },
                "status": status,
                // An archived finding's citation: bound by the full archive id
                // (its records and key), so it opens only this archive's claim.
                "cite": match (pin["start"].as_u64(), claim["id"].as_str(), corpus_of(index_root)) {
                    (Some(_), Some(c), Some(corpus)) => Value::String(format!("cite:{corpus}:archive:{}:{c}", id.archive)),
                    _ => Value::Null,
                },
            }));
        }
    }
    Ok(Value::Array(out))
}

/// The corpus an index root holds: its directory's name.
fn corpus_of(index_root: &Path) -> Option<&str> {
    index_root.file_name().and_then(|n| n.to_str())
}

/// The pin each current claim carries, by claim id.
pub fn pins(atoms: &[Value]) -> HashMap<String, Value> {
    atoms
        .iter()
        .filter(|a| a["atom_type"] == "Claim")
        .filter_map(|a| {
            let pin = &a["data"]["attributes"][PIN_ATTRIBUTE];
            Some((a["data"]["id"].as_str()?.to_string(), pin.clone())).filter(|_| pin.is_object())
        })
        .collect()
}

/// The role an archived family's file has among [`inputs`]: the cache's
/// snapshot stamps it by its path, size and modification time.
pub const ARCHIVE_ROLE: &str = "archive";

/// Every file this view reads beyond the atlas, for the cache's snapshot: the
/// documents layer's shards and every archived family's files.
pub fn inputs(index_root: &Path) -> Vec<(String, std::path::PathBuf)> {
    let mut out = Vec::new();
    if let Ok(shards) = corpus_index::index::documents_shards(index_root) {
        for s in shards {
            out.push(("documents-shard".to_string(), s));
        }
    }
    let root = corpus_index::index::history::snapshots_dir(index_root);
    let mut stack = vec![root];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut paths: Vec<_> = entries.filter_map(|e| e.ok()).map(|e| e.path()).collect();
        paths.sort();
        for p in paths {
            if p.is_dir() {
                stack.push(p);
            } else {
                out.push((ARCHIVE_ROLE.to_string(), p));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    //! oc-eaagai's two cases (2026-11-22): the same source with another
    //! finding is kept as history, a true duplicate of a current finding is
    //! not, and a changed or unpinned source is said so.
    use super::*;
    use corpus_index::index::{
        CorpusIndex, DocumentRow, DocumentsLayerWriter, OntologyKey, OntologyLayerWriter,
        OntologyRow,
    };
    use kernel_types::Sha256Hash;

    const DOC: &str = "repo:src/server.c";
    const TEXT: &str = "int timeout = 5;";
    const META: &str = r#"{"revision":"a1"}"#;

    fn pin(text: &str) -> Value {
        json!({"document": DOC, "text_sha256": Sha256Hash::of_str(text).to_hex(),
               "record_sha256": record_sha256(Some(META)), "revision": "a1", "start": 0, "end": 16})
    }

    fn claim(id: &str, seconds: &str, voice: &str, pin: Value) -> Value {
        json!({"atom_type": "Claim", "data": {
            "id": id, "content": TEXT, "claim_kind": "timeout_setting", "quotable_excerpt": TEXT,
            "subject": "entity-file", "attributed_to": voice,
            "evidence": [{"chunk_id": format!("sec_{id}"), "index_chunk": 7, "source_doc_id": DOC,
                          "passage_preview": TEXT}],
            "attributes": {"seconds": seconds, "__read_by_rule": "timeout-literal",
                           PIN_ATTRIBUTE: pin}}})
    }

    fn entity(id: &str, kind: &str, name: &str) -> Value {
        json!({"atom_type": "Entity", "data": {"id": id, "entity_type": kind, "canonical_name": name}})
    }

    fn key() -> OntologyKey {
        OntologyKey {
            ontology_version: "1".into(),
            pass: "rules".into(),
            pass_version: "1".into(),
            config_sha256: "0".repeat(64),
            model: "none".into(),
            input_fingerprint: "f".into(),
        }
    }

    /// An index whose current document is `TEXT` at a1, holding one archive of
    /// `atoms`, exported over that same snapshot.
    async fn archived(dir: &Path, atoms: &[Value]) -> std::path::PathBuf {
        let row = DocumentRow {
            doc_id: DOC.into(),
            text_sha256: Sha256Hash::of_str(TEXT),
            title: None,
            url: None,
            text: TEXT.into(),
            extractor: "jsonl@test".into(),
            source_sha256: None,
            custody: Some("public-web".into()),
            metadata: Some(META.into()),
            locators: None,
            ordinal: 0,
        };
        archived_over(dir, vec![row.clone()], vec![row], atoms).await
    }

    /// An index whose documents are `new`, holding one archive of `atoms`
    /// exported over the snapshot `old`.
    async fn archived_over(
        dir: &Path,
        old: Vec<DocumentRow>,
        new: Vec<DocumentRow>,
        atoms: &[Value],
    ) -> std::path::PathBuf {
        let build = |name: &str| dir.join(name);
        for (name, rows) in [("old", old), ("new", new)] {
            CorpusIndex::create(&build(name), "c", "c", "m", 4, true, "MIT")
                .await
                .unwrap();
            let mut w = DocumentsLayerWriter::open(build(name)).unwrap();
            w.append(rows);
            w.flush().unwrap();
        }
        let mut w = OntologyLayerWriter::open(build("old"), "atlas", key()).unwrap();
        w.append(atoms.iter().enumerate().map(|(i, a)| {
            OntologyRow {
                record_id: format!("r{i}"),
                record_type: "atom".into(),
                kind: a["atom_type"].as_str().unwrap().into(),
                ontology_version: String::new(),
                doc_id: DOC.into(),
                ordinal: 0,
                chunk_id: None,
                start_char: None,
                end_char: None,
                quote: None,
                payload: a.to_string(),
                derived: true,
                provenance: None,
                custody: Some("public-web".into()),
                input_hash: "0".repeat(64),
                pass: String::new(),
                pass_version: String::new(),
                model: String::new(),
                config_sha256: String::new(),
            }
            .with_key(&key())
        }));
        w.flush().unwrap();
        corpus_index::index::history::bind_family(build("old"), "atlas").unwrap();
        corpus_index::index::history::archive_families(&build("old"), &build("new")).unwrap();
        build("new")
    }

    /// The current graph's findings about the file, as the bundle computes them.
    fn current(claims: &[Value]) -> HashSet<String> {
        let names: HashMap<&str, Value> = [
            (
                "cur-file",
                entity("cur-file", "file", "src/server.c")["data"].clone(),
            ),
            (
                "cur-ada",
                entity("cur-ada", "person", "Ada")["data"].clone(),
            ),
            ("cur-bo", entity("cur-bo", "person", "Bo")["data"].clone()),
        ]
        .into_iter()
        .collect();
        let e = |id: &str| names.get(id).cloned();
        claims
            .iter()
            .map(|c| finding_identity(&c["data"], &e))
            .collect()
    }

    fn graph(claim: Value) -> Vec<Value> {
        vec![
            entity("entity-file", "file", "src/server.c"),
            entity("ada", "person", "Ada"),
            claim,
        ]
    }

    /// The current claim: renumbered (another id, another chunk) and its
    /// subject and voice are other entity ids naming the same records.
    fn renumbered(seconds: &str, voice: &str) -> Value {
        let mut c = claim("claim-0099", seconds, voice, pin(TEXT));
        c["data"]["subject"] = json!("cur-file");
        c
    }

    #[tokio::test]
    async fn a_true_duplicate_of_a_current_finding_is_not_listed() {
        let dir = tempfile::tempdir().unwrap();
        let root = archived(
            dir.path(),
            &graph(claim("claim-0001", "5", "ada", pin(TEXT))),
        )
        .await;
        let now = current(&[renumbered("5", "cur-ada")]);
        let h = history(&root, None, "file", "src/server.c", &now).unwrap();
        assert_eq!(
            h,
            json!([]),
            "the same finding on the same source is the current one"
        );
    }

    #[tokio::test]
    async fn the_same_source_with_another_finding_is_kept_as_history() {
        let dir = tempfile::tempdir().unwrap();
        let root = archived(
            dir.path(),
            &graph(claim("claim-0001", "5", "ada", pin(TEXT))),
        )
        .await;
        // Another reading of the same quote (another value), and another voice.
        for now in [
            current(&[renumbered("five", "cur-ada")]),
            current(&[renumbered("5", "cur-bo")]),
            HashSet::new(),
        ] {
            let h = history(&root, None, "file", "src/server.c", &now).unwrap();
            assert_eq!(h.as_array().unwrap().len(), 1, "{h}");
            assert_eq!(h[0]["status"], SOURCE_UNCHANGED);
            assert_eq!(h[0]["voice"], "Ada");
        }
    }

    /// An archive's claims are indexed by subject once and served from the
    /// index after, the same history as a read of the archive; an index whose
    /// archive's files are not those it names is built again, never served.
    #[tokio::test]
    async fn an_archive_index_is_served_only_while_its_files_are_those_it_names() {
        let dir = tempfile::tempdir().unwrap();
        let mut atoms = graph(claim("claim-0001", "5", "ada", pin("int timeout = 4;")));
        atoms.push(entity("entity-other", "file", "src/other.c"));
        let mut other = claim("claim-0002", "6", "ada", pin(TEXT));
        other["data"]["subject"] = json!("entity-other");
        atoms.push(other);
        let root = archived(dir.path(), &atoms).await;
        let cache = dir.path().join("cache");
        let read = history(&root, None, "file", "src/server.c", &HashSet::new()).unwrap();
        assert_eq!(read.as_array().unwrap().len(), 1, "{read}");
        let built = history(&root, Some(&cache), "file", "src/server.c", &HashSet::new()).unwrap();
        assert_eq!(
            built, read,
            "building the index gives the archive's history"
        );
        let ids = archive_ids(&root).unwrap();
        let held = cache.join(format!("{}-{}-atlas", ids[0].snapshot, ids[0].archive));
        assert!(held.join("index.json").is_file(), "the index is kept");
        // Served from the index: a change to it shows.
        let path = held.join(format!("{:02x}.json", bucket("file", "src/server.c")));
        let body = std::fs::read_to_string(&path).unwrap();
        std::fs::write(&path, body.replace(TEXT, "int timeout = 9;")).unwrap();
        let served = history(&root, Some(&cache), "file", "src/server.c", &HashSet::new()).unwrap();
        assert_eq!(
            served[0]["quote"], "int timeout = 9;",
            "served from the index"
        );
        // The archive's files moved: the index is not theirs and is built again.
        let family = corpus_index::index::history::archived_family_dir(&root, &ids[0]);
        let shard = std::fs::read_dir(&family)
            .unwrap()
            .flatten()
            .next()
            .unwrap()
            .path();
        std::fs::File::options()
            .write(true)
            .open(&shard)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1))
            .unwrap();
        let again = history(&root, Some(&cache), "file", "src/server.c", &HashSet::new()).unwrap();
        assert_eq!(again, read, "an index whose files moved is built again");
        let other = history(&root, Some(&cache), "file", "src/other.c", &HashSet::new()).unwrap();
        assert_eq!(other.as_array().unwrap().len(), 1, "{other}");
        assert_eq!(other[0]["claim"], "claim-0002");
    }

    #[tokio::test]
    async fn a_changed_source_needs_review_and_an_unpinned_claim_is_not_judged() {
        let dir = tempfile::tempdir().unwrap();
        let mut unpinned = claim("claim-0002", "5", "ada", Value::Null);
        unpinned["data"]["attributes"]
            .as_object_mut()
            .unwrap()
            .remove(PIN_ATTRIBUTE);
        let mut atoms = graph(claim("claim-0001", "5", "ada", pin("int timeout = 4;")));
        atoms.push(unpinned);
        let root = archived(dir.path(), &atoms).await;
        let h = history(&root, None, "file", "src/server.c", &HashSet::new()).unwrap();
        let statuses: Vec<&str> = h
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["status"].as_str().unwrap())
            .collect();
        assert_eq!(statuses, vec![NEEDS_REVIEW, NOT_JUDGED]);
    }

    /// A documents layer holding one source's sections, `(ordinal, text,
    /// section name)`, as the wikipedia-article recipe writes them.
    async fn sections(rows: &[(u32, &str, &str)]) -> CurrentRecords {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("index");
        CorpusIndex::create(&dir, "c", "c", "m", 4, true, "MIT")
            .await
            .unwrap();
        let mut w = DocumentsLayerWriter::open(&dir).unwrap();
        w.append(rows.iter().map(|(ordinal, text, name)| DocumentRow {
            doc_id: "https://en.wikipedia.org/wiki/Sea_lane".into(),
            text_sha256: Sha256Hash::of_str(text),
            title: None,
            url: None,
            text: text.to_string(),
            extractor: "wikipedia_api_article@test".into(),
            source_sha256: None,
            custody: Some("public-web".into()),
            metadata: Some(format!(r#"{{"section_name":"{name}","revision_id":1}}"#)),
            locators: None,
            ordinal: *ordinal,
        }));
        w.flush().unwrap();
        current_records(&dir).unwrap()
    }

    /// The pin of a read of `text` in section `name` at `ordinal`.
    fn section_pin(ordinal: u32, text: &str, name: &str) -> Value {
        let meta = format!(r#"{{"section_name":"{name}","revision_id":1}}"#);
        json!({"document": "https://en.wikipedia.org/wiki/Sea_lane", "ordinal": ordinal,
               "text_sha256": Sha256Hash::of_str(text).to_hex(),
               "record_sha256": record_sha256(Some(&meta)), "start": 0, "end": 4})
    }

    /// oc-eaagai (2026-11-22): a source's sections are judged one by one. A
    /// change to section 2 leaves section 1 current; a section that moved is
    /// current when exactly one row holds its text and record; a row that took
    /// its place with other content, or two rows holding the same text and
    /// record, never pass for it.
    #[tokio::test]
    async fn a_sources_sections_are_judged_apart_by_content_not_by_place() {
        let (one, two) = (
            "Ships keep to the lane in old charts.",
            "In fog, Ships keep to the lane.",
        );
        let pin1 = section_pin(0, one, "History");
        let pin2 = section_pin(1, two, "Advantages");

        let a = sections(&[(0, one, "History"), (1, two, "Advantages")]).await;
        assert!(pin_is_current(&a, &pin1) && pin_is_current(&a, &pin2));

        let changed = sections(&[
            (0, one, "History"),
            (1, "In fog, ships slow down.", "Advantages"),
        ])
        .await;
        assert!(pin_is_current(&changed, &pin1), "section 1 is unchanged");
        assert!(!pin_is_current(&changed, &pin2), "section 2 changed");

        let swapped = sections(&[(0, two, "Advantages"), (1, one, "History")]).await;
        assert!(pin_is_current(&swapped, &pin1) && pin_is_current(&swapped, &pin2));

        let taken = sections(&[(0, one, "History"), (1, one, "History copy")]).await;
        assert!(
            !pin_is_current(&taken, &pin2),
            "another section in its place"
        );

        let twice = sections(&[(0, two, "Advantages"), (1, two, "Advantages")]).await;
        assert!(
            !pin_is_current(&twice, &pin2),
            "two rows, so neither is the one"
        );
    }

    fn section_row(ordinal: u32, text: &str, name: &str) -> DocumentRow {
        DocumentRow {
            doc_id: "https://en.wikipedia.org/wiki/Sea_lane".into(),
            text_sha256: Sha256Hash::of_str(text),
            title: None,
            url: None,
            text: text.to_string(),
            extractor: "wikipedia_api_article@test".into(),
            source_sha256: None,
            custody: Some("public-web".into()),
            metadata: Some(format!(r#"{{"section_name":"{name}","revision_id":1}}"#)),
            locators: None,
            ordinal,
        }
    }

    /// The refresh that changes only section 2: section 1's finding is not
    /// history (it is current, and among the current findings), and section
    /// 2's old finding is, as needing review.
    #[tokio::test]
    async fn a_refresh_of_one_section_sends_only_its_findings_to_history() {
        let (one, two) = (
            "Ships keep to the lane in old charts.",
            "In fog, Ships keep to the lane.",
        );
        let mut first = claim("claim-0001", "5", "ada", section_pin(0, one, "History"));
        first["data"]["quotable_excerpt"] = json!(one);
        let mut second = claim("claim-0002", "6", "ada", section_pin(1, two, "Advantages"));
        second["data"]["quotable_excerpt"] = json!(two);
        let mut atoms = graph(first.clone());
        atoms.push(second);
        let dir = tempfile::tempdir().unwrap();
        let root = archived_over(
            dir.path(),
            vec![
                section_row(0, one, "History"),
                section_row(1, two, "Advantages"),
            ],
            vec![
                section_row(0, one, "History"),
                section_row(1, "In fog, ships slow down.", "Advantages"),
            ],
            &atoms,
        )
        .await;
        let mut now = first;
        now["data"]["subject"] = json!("cur-file");
        now["data"]["attributed_to"] = json!("cur-ada");
        let h = history(&root, None, "file", "src/server.c", &current(&[now])).unwrap();
        let listed: Vec<(Value, Value)> = h
            .as_array()
            .unwrap()
            .iter()
            .map(|x| (x["pin"]["ordinal"].clone(), x["status"].clone()))
            .collect();
        assert_eq!(listed, vec![(json!(1), json!(NEEDS_REVIEW))], "{h}");
    }
}
