// SPDX-License-Identifier: AGPL-3.0-or-later
//! The read scope `searched_documents` derives, kept once per state of its
//! inputs. Why: every `ontology query` builds a coverage record (promise 4),
//! and deriving the scope loaded every document of the corpus with its
//! canonical text, about 36 s and 2.4 GB of a 55 s query on llama.cpp's 54,714
//! documents (rung 12's live harness, 2026-11-29), though the scope reads
//! only which documents' fields name each record and which a reader judged
//! (`ReadScope`): no text. Ten standing questions asked the same store ten
//! times, and a census of 3,735 claims many more.
//!
//! The scope is a function of the documents layer (its source snapshot, which
//! hashes every row's text and record), the chapter manifest, the enrichment
//! config (the ontology that projects the records) and the Phase 1 cache (the
//! reads). The metadata-only form also pins the installed source, atlas atoms,
//! current Lance manifest, and the open chunk shards whose ordinals define
//! document identity. A store whose key differs, or that has no
//! required pin, derives the scope again and nothing is served from the file. The
//! file is beside the Phase 1 cache, never in the atlas, which stays
//! byte-identical.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use corpus_engine::ContentHash;
use kernel_types::Sha256Hash;
use serde::{Deserialize, Serialize};

use super::config::EnrichConfig;
use super::paths;

/// The file's shape; a change to it or to what the scope means bumps it.
const FULL_FORMAT: &str = "searched-documents-v2";
const METADATA_FORMAT: &str = "searched-documents-metadata-v4";
/// The scope's entry for a record no document's fields name: where the
/// document reader searched it (`ReadScope::everywhere`), or nothing. Not a
/// record id, which is never empty. Its arrival bumped both formats.
pub(crate) const UNNAMED: &str = "";
pub(crate) const FILE: &str = "searched-documents.json";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    Full,
    MetadataOnly,
}

impl Mode {
    fn format(self) -> &'static str {
        match self {
            Self::Full => FULL_FORMAT,
            Self::MetadataOnly => METADATA_FORMAT,
        }
    }
}

/// Record id -> the documents whose fields name it, each with whether a
/// reader judged it: `ReadScope::documents_of` for every record it knows.
pub(crate) type Scope = BTreeMap<String, Vec<(String, bool)>>;

#[derive(Serialize, Deserialize)]
struct Cached {
    format: String,
    key: String,
    scope: Scope,
}

fn file(corpus_id: &str) -> PathBuf {
    paths::enrichment_root(corpus_id).join("cache").join(FILE)
}

fn part(hash: &mut String, name: &str, path: &Path) {
    hash.push_str(name);
    match std::fs::read(path) {
        Ok(bytes) => {
            hash.push_str(&ContentHash::of(&bytes).to_hex());
        }
        Err(_) => hash.push('-'),
    }
    hash.push('\n');
}

/// A missing required field-only input forbids a cache hit. Large atlas
/// files are hashed as a stream so computing a cache key does not recreate
/// the query's memory pressure.
fn required_part(hash: &mut String, name: &str, path: &Path) -> Option<()> {
    let file = std::fs::File::open(path).ok()?;
    hash.push_str(name);
    hash.push_str(&Sha256Hash::of_reader(file).ok()?.to_hex());
    hash.push('\n');
    Some(())
}

fn chunk_layer_part(hash: &mut String, source: &str) -> Option<()> {
    let dir = paths::index_root(source).join("chunks.lance/_versions");
    chunk_layer_part_at(hash, &dir)
}

fn chunk_layer_part_at(hash: &mut String, dir: &Path) -> Option<()> {
    let mut manifests: Vec<_> = std::fs::read_dir(&dir)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "manifest")
        })
        .collect();
    manifests.sort_by_key(|path| {
        path.file_stem()
            .and_then(|stem| stem.to_str())
            .and_then(|stem| stem.parse::<u64>().ok())
            .unwrap_or(0)
    });
    let latest = manifests.last()?;
    let name = format!(
        "source chunks version {} ",
        latest.file_name()?.to_string_lossy()
    );
    required_part(hash, &name, latest)
}

/// `chunk_ordinals_for` reads these open Parquet shards, not Lance. Pin
/// their exact bytes, including a same-size ordinal edit that an mtime/size
/// fingerprint could miss. `chunks_shards` gives the same file set and order
/// as the ordinal reader.
fn open_chunks_part(hash: &mut String, source: &str) -> Option<()> {
    open_chunks_part_at(hash, &paths::index_root(source))
}

fn open_chunks_part_at(hash: &mut String, index_dir: &Path) -> Option<()> {
    let shards = corpus_index::index::chunks_shards(index_dir).ok()?;
    hash.push_str(&format!("open chunk shards {}\n", shards.len()));
    for shard in shards {
        let name = format!("chunks/{} ", shard.file_name()?.to_string_lossy());
        required_part(hash, &name, &shard)?;
    }
    Some(())
}

/// The key of the scope's inputs now, or None when the store names no
/// source snapshot (nothing could tell a stale file from a current one).
pub(crate) fn key(cfg: &EnrichConfig, mode: Mode) -> Option<String> {
    let corpus = &cfg.corpus_id;
    let snapshot =
        corpus_index::index::history::source_snapshot(paths::index_root(corpus)).ok()??;
    let mut k = format!("{}\nsource {snapshot}\n", mode.format());
    part(&mut k, "chapters ", &paths::chapters_manifest_path(corpus));
    let root = paths::enrichment_root(corpus);
    part(&mut k, "config ", &root.join("config.json"));
    // The owner's identity rulings decide which records a document names.
    part(
        &mut k,
        "identity rulings ",
        &corpus_engine::enrichment::atlas::identity_rulings_path(
            &sovereign_contracts::rebrand::data_dir(),
            corpus,
        ),
    );
    if mode == Mode::MetadataOnly {
        let source = super::corpus_io::corpus_source_id(cfg)?;
        let source_snapshot =
            corpus_index::index::history::source_snapshot(paths::index_root(&source)).ok()??;
        k.push_str(&format!("installed source {source}: {source_snapshot}\n"));
        required_part(
            &mut k,
            "atlas atoms ",
            &paths::index_root(corpus).join("atlas/atoms.json"),
        )?;
        chunk_layer_part(&mut k, &source)?;
        open_chunks_part(&mut k, &source)?;
    }
    // Every file of the Phase 1 cache directory but this one.
    let cache = root.join("cache");
    let mut names: Vec<PathBuf> = std::fs::read_dir(&cache)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.file_name().is_some_and(|n| n != FILE))
        .collect();
    names.sort();
    for p in names {
        let name = format!(
            "cache/{} ",
            p.file_name().unwrap_or_default().to_string_lossy()
        );
        part(&mut k, &name, &p);
    }
    Some(ContentHash::of_str(&k).to_hex())
}

/// The scope held for `key`, if the file holds that key.
pub(crate) fn read(corpus_id: &str, key: &str, mode: Mode) -> Option<Scope> {
    let bytes = std::fs::read(file(corpus_id)).ok()?;
    let c: Cached = serde_json::from_slice(&bytes).ok()?;
    (c.format == mode.format() && c.key == key).then_some(c.scope)
}

/// Keep `scope` under `key`. A failure to write is not an error: the next
/// query derives the scope again.
pub(crate) fn write(corpus_id: &str, key: &str, mode: Mode, scope: &Scope) {
    let path = file(corpus_id);
    let body = Cached {
        format: mode.format().to_string(),
        key: key.to_string(),
        scope: scope.clone(),
    };
    let Ok(bytes) = serde_json::to_vec(&body) else {
        return;
    };
    let tmp = path.with_extension("tmp");
    if std::fs::create_dir_all(path.parent().unwrap_or(Path::new("."))).is_ok()
        && std::fs::write(&tmp, bytes).is_ok()
    {
        let _ = std::fs::rename(&tmp, &path);
    }
}

/// The documents `scope` holds for `records`. A record it does not know is
/// named by no document's fields, and has what `documents_of` gives such a
/// record: the [`UNNAMED`] entry, or no document in a file without one.
pub(crate) fn of(scope: &Scope, records: &[&str]) -> BTreeMap<String, Vec<(String, bool)>> {
    records
        .iter()
        .map(|r| {
            let docs = scope.get(*r).or_else(|| scope.get(UNNAMED));
            (r.to_string(), docs.cloned().unwrap_or_default())
        })
        .collect()
}

/// Every record the documents' fields name, the union `ReadScope` is built over.
pub(crate) fn records_named(
    participants: &corpus_engine::enrichment::atlas::Participants,
) -> BTreeSet<String> {
    participants
        .values()
        .flatten()
        .map(|p| p.id.as_str().to_string())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_the_scope_does_not_know_has_no_document_as_documents_of_gives() {
        let mut scope = Scope::new();
        scope.insert(
            "entity-a".into(),
            vec![
                ("issue:1".into(), false),
                ("issue:1:comment:0001".into(), true),
            ],
        );
        let got = of(&scope, &["entity-a", "entity-b"]);
        assert_eq!(got["entity-a"].len(), 2);
        assert!(got["entity-b"].is_empty());
    }

    /// A record no document's fields name, in a corpus the document reader
    /// read, was searched in every document: the cache serves that list for
    /// it, as `documents_of` does.
    #[test]
    fn a_record_named_by_no_field_has_the_unnamed_entry() {
        let mut scope = Scope::new();
        scope.insert("entity-a".into(), vec![("issue:1".into(), true)]);
        scope.insert(
            UNNAMED.into(),
            vec![("issue:1".into(), true), ("issue:2".into(), false)],
        );
        let got = of(&scope, &["entity-a", "entity-b"]);
        assert_eq!(got["entity-a"].len(), 1);
        assert_eq!(got["entity-b"], scope[UNNAMED]);
    }

    #[test]
    fn metadata_cache_pin_changes_with_chunk_version_or_digest() {
        let temp = tempfile::tempdir().unwrap();
        let versions = temp.path().join("_versions");
        std::fs::create_dir(&versions).unwrap();
        let first = versions.join("1.manifest");
        std::fs::write(&first, b"first").unwrap();
        let mut one = String::new();
        chunk_layer_part_at(&mut one, &versions).unwrap();
        std::fs::write(&first, b"changed").unwrap();
        let mut changed = String::new();
        chunk_layer_part_at(&mut changed, &versions).unwrap();
        assert_ne!(one, changed);
        std::fs::write(versions.join("2.manifest"), b"second").unwrap();
        let mut next = String::new();
        chunk_layer_part_at(&mut next, &versions).unwrap();
        assert_ne!(changed, next);
        assert_eq!(Mode::MetadataOnly.format(), METADATA_FORMAT);
        assert_ne!(Mode::MetadataOnly.format(), Mode::Full.format());
        assert!(chunk_layer_part_at(&mut String::new(), &temp.path().join("absent")).is_none());
    }

    #[test]
    fn metadata_cache_pin_changes_when_an_open_ordinal_shard_changes_in_place() {
        let temp = tempfile::tempdir().unwrap();
        let chunks = temp.path().join("chunks");
        std::fs::create_dir(&chunks).unwrap();
        let mut absent = String::new();
        open_chunks_part_at(&mut absent, temp.path()).unwrap();
        let shard = chunks.join("part-00001.parquet");
        std::fs::write(&shard, b"0001").unwrap();
        let mut first = String::new();
        open_chunks_part_at(&mut first, temp.path()).unwrap();
        assert_ne!(absent, first);
        std::fs::write(&shard, b"0002").unwrap();
        let mut changed = String::new();
        open_chunks_part_at(&mut changed, temp.path()).unwrap();
        assert_ne!(first, changed, "same-size shard edit must invalidate scope");
    }
}
