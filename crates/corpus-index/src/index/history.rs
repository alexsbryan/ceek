// SPDX-License-Identifier: AGPL-3.0-or-later
//! What a refresh keeps of the build it replaces, beside the texts
//! ([`super::documents::retain_revisions`]): the native keyed ontology
//! families, each archived under the source snapshot it was exported from.
//! This is the operator's option (A), 2026-11-22, under rule 5, for the
//! workflow in demo/findings.sh: a finding read from one revision of a source
//! is still there, as history, after the source moves on.
//!
//! - A **record digest** is the sha256 of a document record's metadata in
//!   canonical JSON (object keys sorted at every depth, no whitespace), so the
//!   same record hashes the same whatever order its keys were written in.
//! - A **source snapshot** is the sha256 over an index's current document
//!   rows, one line a row (`doc_id`, `ordinal`, `text_sha256`,
//!   `source_sha256`, `extractor`, record digest), sorted. It names the
//!   sources a build read. Unlike the library digest, it changes when only a
//!   record's metadata (a revision field) does, and two documents with the
//!   same bytes stay two lines.
//! - `ontology export` **binds** a family to the snapshot of the documents it
//!   was exported over (`ontology/<name>/source-snapshot.json`). At a refresh
//!   a family is archived only when its binding is the departing snapshot: a
//!   stale export, or one written before bindings, is never labelled as the
//!   build the refresh replaces. It is named in the report and not archived.
//! - An archive is `revisions/snapshots/<snapshot>/ontology/<name>/`, the
//!   family's files byte for byte, so it reads through
//!   [`super::ontology_layer::read`] with the snapshot directory as its index
//!   root. Archives the old build carried are carried on. An archive that
//!   exists is never rewritten.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use kernel_types::Sha256Hash;
use serde_json::Value;

use super::documents::{read_shard, revisions_dir};
use super::ontology_layer::{self, OntologyLayer, ONTOLOGY_DIRNAME};
use crate::error::{Error, Result};

/// The binding file `ontology export` writes beside a family's shards.
pub const SNAPSHOT_BINDING: &str = "source-snapshot.json";
/// The archives' directory under `revisions/`.
pub const SNAPSHOTS_DIRNAME: &str = "snapshots";

/// `value` as canonical JSON: object keys sorted at every depth, arrays in
/// order, no whitespace.
pub fn canonical_json(value: &Value) -> String {
    fn sorted(v: &Value) -> Value {
        match v {
            Value::Object(m) => {
                let ordered: BTreeMap<&String, Value> =
                    m.iter().map(|(k, v)| (k, sorted(v))).collect();
                let mut out = serde_json::Map::new();
                for (k, v) in ordered {
                    out.insert(k.clone(), v);
                }
                Value::Object(out)
            }
            Value::Array(a) => Value::Array(a.iter().map(sorted).collect()),
            other => other.clone(),
        }
    }
    // serde_json writes a map in its iteration order; built from a BTreeMap
    // that order is sorted whether or not `preserve_order` is on.
    serde_json::to_string(&sorted(value)).unwrap_or_default()
}

/// The digest of a document record's metadata (its JSON as stored): sha256 of
/// its canonical JSON. No metadata hashes as JSON `null`; metadata that is not
/// JSON hashes its raw text under a `raw:` prefix, so it is still told apart.
pub fn record_sha256(metadata: Option<&str>) -> String {
    let canonical = match metadata {
        None => "null".to_string(),
        Some(raw) => match serde_json::from_str::<Value>(raw) {
            Ok(v) => canonical_json(&v),
            Err(_) => format!("raw:{raw}"),
        },
    };
    Sha256Hash::of_str(&canonical).to_hex()
}

/// The record digest of a metadata object already parsed.
pub fn record_sha256_of(metadata: &serde_json::Map<String, Value>) -> String {
    Sha256Hash::of_str(&canonical_json(&Value::Object(metadata.clone()))).to_hex()
}

/// The source snapshot of `index_dir`'s current documents layer, or `None`
/// when the layer holds no row.
pub fn source_snapshot(index_dir: impl AsRef<Path>) -> Result<Option<String>> {
    let index_dir = index_dir.as_ref();
    let shards = super::documents::shards(index_dir)?;
    let held = shard_fingerprint(&shards);
    let cache = super::documents::layer_dir(index_dir).join(SNAPSHOT_CACHE);
    if let (Some(held), Ok(text)) = (&held, std::fs::read_to_string(&cache)) {
        if let Ok(c) = serde_json::from_str::<SnapshotCache>(&text) {
            if c.version == 1 && &c.shards == held {
                return Ok(Some(c.snapshot));
            }
        }
    }
    let mut lines = Vec::new();
    for shard in &shards {
        lines.extend(read_shard(shard)?.iter().map(snapshot_line));
    }
    if lines.is_empty() {
        return Ok(None);
    }
    lines.sort();
    lines.dedup();
    let snapshot = Sha256Hash::of_str(&lines.concat()).to_hex();
    if let Some(shards) = held {
        // A cache, as a shard's lookup is: best effort, never the reason a
        // read fails. A store that cannot be written recomputes each time.
        let tmp = cache.with_extension(format!("tmp.{}", std::process::id()));
        let body = SnapshotCache {
            version: 1,
            snapshot: snapshot.clone(),
            shards,
        };
        if serde_json::to_vec(&body)
            .ok()
            .and_then(|b| std::fs::write(&tmp, b).ok())
            .and_then(|_| std::fs::rename(&tmp, &cache).ok())
            .is_none()
        {
            let _ = std::fs::remove_file(&tmp);
        }
    }
    Ok(Some(snapshot))
}

/// The documents layer's cached source snapshot, beside its shards: the
/// value [`source_snapshot`] computed and the shards it was computed over,
/// each by name, byte length and modification time. A shard is never
/// rewritten in place (a removal writes a new shard and deletes the old), so
/// a layer whose shards are those has that snapshot; any other is recomputed
/// from its rows. Recomputing over the whole llama.cpp record's 72,087 rows
/// was about 14 of each query's 17 seconds (2026-11-30).
pub const SNAPSHOT_CACHE: &str = "source-snapshot.cache";

#[derive(serde::Serialize, serde::Deserialize)]
struct SnapshotCache {
    version: u32,
    snapshot: String,
    shards: Vec<(String, u64, u128)>,
}

/// Each shard's name, byte length and modification time in nanoseconds, or
/// `None` when one cannot be read (then nothing is cached).
fn shard_fingerprint(shards: &[PathBuf]) -> Option<Vec<(String, u64, u128)>> {
    shards
        .iter()
        .map(|p| {
            let meta = std::fs::metadata(p).ok()?;
            let at = meta
                .modified()
                .ok()?
                .duration_since(std::time::UNIX_EPOCH)
                .ok()?
                .as_nanos();
            Some((p.file_name()?.to_str()?.to_string(), meta.len(), at))
        })
        .collect()
}

/// One document row's line of the source snapshot: its name, ordinal, text,
/// source bytes, extractor and record, each by its digest.
pub fn snapshot_line(row: &super::documents::DocumentRow) -> String {
    format!(
        "{}\t{}\t{}\t{}\t{}\t{}\n",
        row.doc_id,
        row.ordinal,
        row.text_sha256.to_hex(),
        row.source_sha256
            .map(|s| s.to_hex())
            .unwrap_or_else(|| "-".into()),
        row.extractor,
        record_sha256(row.metadata.as_deref()),
    )
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Binding {
    source_snapshot: String,
}

/// Bind family `name` of `index_dir` to the index's current source snapshot.
/// Returns the snapshot. Refused when the family has no shard or the index no
/// documents: there is nothing to bind.
pub fn bind_family(index_dir: impl AsRef<Path>, name: &str) -> Result<String> {
    let index_dir = index_dir.as_ref();
    if ontology_layer::shards(index_dir, name)?.is_empty() {
        return Err(Error::InvalidInput(format!(
            "ontology/{name} has no shard to bind"
        )));
    }
    let snapshot = source_snapshot(index_dir)?.ok_or_else(|| {
        Error::InvalidInput(format!(
            "{} holds no document rows: ontology/{name} cannot be bound to a source snapshot",
            index_dir.display()
        ))
    })?;
    let path = ontology_layer::family_dir(index_dir, name).join(SNAPSHOT_BINDING);
    let tmp = path.with_extension("json.tmp");
    std::fs::write(
        &tmp,
        serde_json::to_vec(&Binding {
            source_snapshot: snapshot.clone(),
        })
        .map_err(|e| Error::Database(format!("binding: {e}")))?,
    )?;
    std::fs::rename(&tmp, &path)?;
    Ok(snapshot)
}

/// The snapshot family `name` was bound to at export, or `None` when it was
/// never bound.
pub fn bound_snapshot(index_dir: impl AsRef<Path>, name: &str) -> Result<Option<String>> {
    let path = ontology_layer::family_dir(index_dir, name).join(SNAPSHOT_BINDING);
    match std::fs::read(&path) {
        Ok(bytes) => serde_json::from_slice::<Binding>(&bytes)
            .map(|b| Some(b.source_snapshot))
            .map_err(|e| Error::Database(format!("{}: {e}", path.display()))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// `index_dir`'s archive root: `revisions/snapshots/`.
pub fn snapshots_dir(index_dir: impl AsRef<Path>) -> PathBuf {
    revisions_dir(index_dir).join(SNAPSHOTS_DIRNAME)
}

/// One archive: which snapshot, which archive of it, which family.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ArchiveId {
    /// The source snapshot the family was exported over.
    pub snapshot: String,
    /// The archive's identity: [`family_content_sha256`] of its files, which
    /// hold its key in their footers. A different key or different records
    /// over the same snapshot (a re-run pass) is another archive.
    pub archive: String,
    /// The family's name.
    pub family: String,
}

/// What [`archive_families`] did.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ArchiveReport {
    /// The departing snapshot, when the old build had documents.
    pub departing: Option<String>,
    /// Archived from the old build's current families.
    pub archived: Vec<ArchiveId>,
    /// Archives the old build already held, carried on.
    pub carried: Vec<ArchiveId>,
    /// `(family, why)` current families of the old build not archived.
    pub not_archived: Vec<(String, String)>,
}

/// The archive record written beside an archived family.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct ArchiveRecord {
    family: String,
    source_snapshot: String,
    archive: String,
    key: ontology_layer::OntologyKey,
}

const ARCHIVE_RECORD: &str = "archive.json";

/// The sha256 over a family directory's files, each framed unambiguously as
/// `len(path) path len(bytes) bytes` (lengths as little-endian u64), in path
/// order. The shards' footers carry the family's key, so the key is in it.
pub fn family_content_sha256(family_dir: &Path) -> Result<String> {
    fn files(dir: &Path, base: &Path, out: &mut Vec<(String, PathBuf)>) -> std::io::Result<()> {
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if entry.file_type()?.is_dir() {
                files(&path, base, out)?;
            } else {
                let rel = path
                    .strip_prefix(base)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .into_owned();
                out.push((rel, path));
            }
        }
        Ok(())
    }
    let mut list = Vec::new();
    files(family_dir, family_dir, &mut list)?;
    list.sort();
    let mut framed = Vec::new();
    for (rel, path) in list {
        let bytes = std::fs::read(&path)?;
        framed.extend((rel.len() as u64).to_le_bytes());
        framed.extend(rel.as_bytes());
        framed.extend((bytes.len() as u64).to_le_bytes());
        framed.extend(bytes);
    }
    Ok(Sha256Hash::of(&framed).to_hex())
}

/// Put the family at `from` (named `family`, exported over `snapshot`) into
/// `new`'s archives. An archive already there is accepted only when its
/// record's key and its file tree are this one's; anything else is an error,
/// never a silent skip or a replacement.
fn place(new: &Path, snapshot: &str, family: &str, from: &Path) -> Result<ArchiveId> {
    let archive = family_content_sha256(from)?;
    let key = ontology_layer::read_shard(
        ontology_layer::shards_in(from)?
            .first()
            .ok_or_else(|| Error::InvalidInput(format!("{} has no shard", from.display())))?,
    )?
    .0;
    let record = ArchiveRecord {
        family: family.to_string(),
        source_snapshot: snapshot.to_string(),
        archive: archive.clone(),
        key,
    };
    let root = snapshots_dir(new).join(snapshot).join(&archive);
    let to = root.join(ONTOLOGY_DIRNAME).join(family);
    if to.exists() {
        let held: ArchiveRecord =
            serde_json::from_slice(&std::fs::read(root.join(ARCHIVE_RECORD))?).map_err(|e| {
                Error::Database(format!("{}: {e}", root.join(ARCHIVE_RECORD).display()))
            })?;
        if held != record || family_content_sha256(&to)? != archive {
            return Err(Error::Database(format!(
                "archive {} exists and is not this family's: refused, not replaced",
                to.display()
            )));
        }
    } else {
        copy_dir(from, &to)?;
        std::fs::write(
            root.join(ARCHIVE_RECORD),
            serde_json::to_vec_pretty(&record).map_err(|e| Error::Database(e.to_string()))?,
        )?;
    }
    Ok(ArchiveId {
        snapshot: snapshot.to_string(),
        archive,
        family: family.to_string(),
    })
}

/// Archive into `new` (a staged build, before it is swapped in) `old`'s
/// archives, carried first, then every family of `old` bound to `old`'s
/// current snapshot. No archive is replaced.
pub fn archive_families(old: &Path, new: &Path) -> Result<ArchiveReport> {
    let mut report = ArchiveReport {
        departing: source_snapshot(old)?,
        ..Default::default()
    };
    let carried = snapshots_dir(old);
    if carried.is_dir() {
        for snapshot in sorted_dirs(&carried)? {
            for archive in sorted_dirs(&carried.join(&snapshot))? {
                let root = carried.join(&snapshot).join(&archive);
                for name in ontology_layer::names(&root)? {
                    let from = ontology_layer::family_dir(&root, &name);
                    report.carried.push(place(new, &snapshot, &name, &from)?);
                }
            }
        }
    }
    for name in ontology_layer::names(old)? {
        let bound = bound_snapshot(old, &name)?;
        match (&report.departing, bound) {
            (Some(departing), Some(bound)) if bound == *departing => {
                let from = ontology_layer::family_dir(old, &name);
                let id = place(new, departing, &name, &from)?;
                report.archived.push(id);
            }
            (None, _) => report.not_archived.push((
                name,
                "the build it belongs to holds no document rows, so it has no snapshot".into(),
            )),
            (Some(_), None) => report.not_archived.push((
                name,
                "never bound to a source snapshot (exported before bindings): not labelled as the departing build".into(),
            )),
            (Some(_), Some(bound)) => report.not_archived.push((
                name,
                format!("a stale export, bound to snapshot {bound}, not the departing build's"),
            )),
        }
    }
    Ok(report)
}

/// Every archived family of `index_dir`, with its archive id, in snapshot,
/// archive then name order.
pub fn archived_families(index_dir: impl AsRef<Path>) -> Result<Vec<(ArchiveId, OntologyLayer)>> {
    let index_dir = index_dir.as_ref();
    let mut out = Vec::new();
    for id in archive_ids(index_dir)? {
        if let Some(layer) = archived_family(index_dir, &id)? {
            out.push((id, layer));
        }
    }
    Ok(out)
}

/// Every archived family of `index_dir` named, read from nothing but its
/// directory names, in [`archived_families`]' order. Why: a reader that needs
/// one archive, or keeps what it learned of each (an archive never changes:
/// its directory is named by the sha256 of its files), should not parse every
/// archive to find it, and every refresh adds one.
pub fn archive_ids(index_dir: impl AsRef<Path>) -> Result<Vec<ArchiveId>> {
    let root = snapshots_dir(index_dir);
    let mut out = Vec::new();
    if !root.is_dir() {
        return Ok(out);
    }
    for snapshot in sorted_dirs(&root)? {
        for archive in sorted_dirs(&root.join(&snapshot))? {
            for family in ontology_layer::names(&root.join(&snapshot).join(&archive))? {
                out.push(ArchiveId {
                    snapshot: snapshot.clone(),
                    archive: archive.clone(),
                    family,
                });
            }
        }
    }
    Ok(out)
}

/// The directory holding one archived family's files.
pub fn archived_family_dir(index_dir: impl AsRef<Path>, id: &ArchiveId) -> PathBuf {
    ontology_layer::family_dir(
        &snapshots_dir(index_dir)
            .join(&id.snapshot)
            .join(&id.archive),
        &id.family,
    )
}

/// One archived family, read; `None` when it holds no shard.
pub fn archived_family(
    index_dir: impl AsRef<Path>,
    id: &ArchiveId,
) -> Result<Option<OntologyLayer>> {
    ontology_layer::read(
        &snapshots_dir(index_dir)
            .join(&id.snapshot)
            .join(&id.archive),
        &id.family,
    )
}

/// The file, in `revisions/snapshots/`, listing the source snapshots an index
/// has moved through, oldest first, one `{"snapshot": ...}` per line.
pub const SNAPSHOT_ORDER: &str = "order.jsonl";

/// The snapshots `index_dir` has moved through, oldest first, not counting
/// its current one; `None` when it keeps no order (a build from before the
/// order was kept, 2026-11-24). Why: a snapshot is a digest and says nothing
/// of when it held, so a claim's first and last snapshot need this list.
pub fn snapshot_order(index_dir: impl AsRef<Path>) -> Result<Option<Vec<String>>> {
    let path = snapshots_dir(index_dir).join(SNAPSHOT_ORDER);
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let mut out = Vec::new();
    for (n, line) in text
        .lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
    {
        let v: Value = serde_json::from_str(line)
            .map_err(|e| Error::Database(format!("{} line {}: {e}", path.display(), n + 1)))?;
        let Some(s) = v["snapshot"].as_str() else {
            return Err(Error::Database(format!(
                "{} line {}: no snapshot",
                path.display(),
                n + 1
            )));
        };
        out.push(s.to_string());
    }
    Ok(Some(out))
}

/// Write `new`'s snapshot order: `old`'s, then `departing` (the snapshot `old`
/// held as the update began). `old` and `new` may be one directory, for an
/// update in place. An `old` that kept no order starts the list at
/// `departing`. A snapshot can recur (a source put back), so nothing is
/// deduplicated: the list is the sequence of states.
pub fn carry_snapshot_order(old: &Path, new: &Path, departing: Option<&str>) -> Result<()> {
    let mut order = snapshot_order(old)?.unwrap_or_default();
    // An update that changed nothing leaves the index in the state it was in:
    // that is not a new step in its history.
    let arriving = source_snapshot(new)?;
    if let Some(d) = departing.filter(|d| arriving.as_deref() != Some(*d)) {
        order.push(d.to_string());
    }
    if order.is_empty() {
        return Ok(());
    }
    let dir = snapshots_dir(new);
    std::fs::create_dir_all(&dir)?;
    let mut text = String::new();
    for s in &order {
        text.push_str(&serde_json::json!({ "snapshot": s }).to_string());
        text.push('\n');
    }
    let tmp = dir.join(format!(".{SNAPSHOT_ORDER}.tmp"));
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, dir.join(SNAPSHOT_ORDER))?;
    Ok(())
}

fn sorted_dirs(dir: &Path) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            if let Some(name) = entry.file_name().to_str().filter(|n| !n.starts_with('.')) {
                out.push(name.to_string());
            }
        }
    }
    out.sort();
    Ok(out)
}

/// Copy `from` to `to` (which must not exist), through a temporary sibling
/// renamed into place, so a failed copy leaves no partial archive.
fn copy_dir(from: &Path, to: &Path) -> Result<()> {
    fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(to)?;
        for entry in std::fs::read_dir(from)? {
            let entry = entry?;
            let target = to.join(entry.file_name());
            if entry.file_type()?.is_dir() {
                copy(&entry.path(), &target)?;
            } else {
                std::fs::copy(entry.path(), &target)?;
            }
        }
        Ok(())
    }
    // The temporary copy sits beside the `ontology/` directory, not in it, so
    // a family listing never reads a partial copy as a family; the snapshot
    // listing skips dot names.
    let (Some(family_parent), Some(name)) = (to.parent(), to.file_name()) else {
        return Err(Error::InvalidInput(format!(
            "{} has no parent",
            to.display()
        )));
    };
    let snapshot_root = family_parent.parent().unwrap_or(family_parent);
    std::fs::create_dir_all(family_parent)?;
    let tmp = snapshot_root.join(format!(".partial-{}", name.to_string_lossy()));
    if tmp.exists() {
        std::fs::remove_dir_all(&tmp)?;
    }
    copy(from, &tmp)?;
    std::fs::rename(&tmp, to)?;
    Ok(())
}

#[cfg(test)]
#[path = "history_tests.rs"]
mod tests;

/// What [`make_room_for_export`] found in `ontology/<name>` before a whole
/// export, and did with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportRoom {
    /// No family was there.
    Empty,
    /// A family was there and nothing of it is lost by clearing it: it was
    /// bound to the snapshot the export binds to (a re-export of the same
    /// state), or an archive under its own snapshot holds it byte for byte.
    Cleared {
        bound: Option<String>,
        shards: usize,
    },
}

/// Clear `ontology/<name>` before an export writes it whole, only when nothing
/// is lost, and refuse otherwise, naming what would be.
///
/// An export opened the family's writer and added its shards after the ones
/// already there, so a store an update path had exported into before (bound to
/// the departing snapshot, archived, and left in place) published two
/// families in one current atlas: on the court floor's promise 6 package
/// (2026-11-25) `part-00000` held the 3,007 claims of an archived snapshot
/// beside `part-00001`'s 3,066 current ones, and four claim ids named
/// different claims in the two (EVIDENCE_LEDGER rung 9).
pub fn make_room_for_export(index_dir: impl AsRef<Path>, name: &str) -> Result<ExportRoom> {
    let index_dir = index_dir.as_ref();
    let shards = ontology_layer::shards(index_dir, name)?;
    if shards.is_empty() {
        return Ok(ExportRoom::Empty);
    }
    let dir = ontology_layer::family_dir(index_dir, name);
    let bound = bound_snapshot(index_dir, name)?;
    let current = source_snapshot(index_dir)?;
    let kept = match &bound {
        Some(b) if current.as_deref() == Some(b.as_str()) => true,
        Some(b) => {
            let live = family_content_sha256(&dir)?;
            let under = snapshots_dir(index_dir).join(b);
            let mut held = false;
            if under.is_dir() {
                for archive in sorted_dirs(&under)? {
                    let family = ontology_layer::family_dir(under.join(&archive), name);
                    if family.is_dir() && family_content_sha256(&family)? == live {
                        held = true;
                        break;
                    }
                }
            }
            held
        }
        None => false,
    };
    if !kept {
        return Err(Error::InvalidInput(format!(
            "ontology/{name} holds a family {} that no archive keeps; an export would lose it: \
             archive it first (refresh, update and reindex do) or move it aside by hand",
            match &bound {
                Some(b) => format!("bound to snapshot {b}"),
                None => "bound to no snapshot".to_string(),
            }
        )));
    }
    for shard in &shards {
        std::fs::remove_file(shard)?;
    }
    let binding = dir.join(SNAPSHOT_BINDING);
    if binding.exists() {
        std::fs::remove_file(&binding)?;
    }
    Ok(ExportRoom::Cleared {
        bound,
        shards: shards.len(),
    })
}
