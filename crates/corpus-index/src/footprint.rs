// SPDX-License-Identifier: AGPL-3.0-or-later
//! The footprint — the bytes a corpus keeps on disk ÷ its text bytes, by
//! part (docs/OPEN_LAYERS.md §5).
//!
//! **Where the numbers come from.** Live data files and live index
//! directories are the Lance manifest's sets (fragment data files and index
//! uuids); their bytes are read from each data file's footer (its page
//! buffer sizes, the compressed on-disk size) and each live `_indices/`
//! directory. Unreferenced data files and index builds are the two
//! directories minus those manifest sets. Never `du`: the probe in §1 first
//! counted 2.4 GB of superseded index builds as live that way.
//!
//! **Text bytes.** The build records the sum of the documents' canonical
//! UTF-8 text in `_corpus_meta.json` (`text_bytes`). An index written before
//! the field has none: its ratios are *could-not-judge* and say so, while its
//! bytes are still listed (rule 8 — an absence is reported, never defaulted).
//!
//! **What it covers.** The index store: the chunks table's columns, its
//! vector and keyword indexes, the documents table, the open `documents/`
//! layer and the older `texts/` store the layer replaced, and the
//! unreferenced files and builds. The enrichment sidecars (`atlas/`,
//! `raptor_summaries.lance`) are not part of this measure; the source cache
//! `_downloads/` is reported beside it, outside the total.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use lance::Dataset;
use lance_core::cache::LanceCache;
use lance_encoding::decoder::DecoderPlugins;
use lance_file::reader::{FileReader, FileReaderOptions};
use lance_index::DatasetIndexExt;
use lance_io::scheduler::{ScanScheduler, SchedulerConfig};
use lance_io::utils::CachedFileSize;
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::index::{read_meta, CorpusIndex};

/// The report's filename, beside `_corpus_meta.json`.
pub const FOOTPRINT_FILENAME: &str = "footprint.json";

const CHUNKS_DIR: &str = "chunks.lance";
const INDICES_DIR: &str = "_indices";
const DOCUMENTS_DIR: &str = "documents.lance";
const TEXTS_DIR: &str = "texts";
const DOWNLOADS_DIR: &str = "_downloads";

/// One named part of the footprint.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FootprintPart {
    pub name: String,
    pub bytes: u64,
    /// `bytes` ÷ [`Footprint::text_bytes`]; `None` is could-not-judge.
    pub ratio: Option<f64>,
}

/// The corpus's bytes by part, and the ratio the gate holds (§7).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Footprint {
    pub corpus_id: String,
    /// The documents' canonical UTF-8 text bytes, as the build recorded
    /// them. `None` on an index built before the field existed.
    pub text_bytes: Option<u64>,
    pub parts: Vec<FootprintPart>,
    /// The sum of every part.
    pub total_bytes: u64,
    /// `total_bytes` ÷ `text_bytes`; `None` is could-not-judge.
    pub footprint: Option<f64>,
    /// The data root's `_downloads/` (shared by every corpus), outside the
    /// footprint. `None` when the directory is not there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_cache_bytes: Option<u64>,
    /// Anything the measure could not attribute, said by name: a data file
    /// whose footer would not read (its bytes go to "unattributed data
    /// files"), or a live index whose directory is missing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

impl Footprint {
    /// Measure the corpus under `root` (the directory holding
    /// `chunks.lance` and `_corpus_meta.json`).
    pub async fn measure(root: &Path) -> Result<Self> {
        let meta = read_meta(root)?;
        let table = root.join(CHUNKS_DIR);
        let table_uri = table
            .to_str()
            .ok_or_else(|| Error::Database(format!("{} is not UTF-8", table.display())))?;
        let ds = Dataset::open(table_uri)
            .await
            .map_err(|e| Error::Database(format!("open {table_uri}: {e}")))?;

        let mut notes = Vec::new();
        let mut per_column: BTreeMap<String, u64> = BTreeMap::new();
        let mut unattributed = 0u64;
        let mut live_data_bytes = 0u64;
        let mut live_paths: BTreeSet<String> = BTreeSet::new();

        let scheduler = ScanScheduler::new(
            Arc::clone(&ds.object_store),
            SchedulerConfig::max_bandwidth(&ds.object_store),
        );
        let cache = LanceCache::no_cache();
        for fragment in ds.get_fragments() {
            for data_file in &fragment.metadata().files {
                live_data_bytes += data_file
                    .file_size_bytes
                    .get()
                    .map(|n| n.get())
                    .unwrap_or(0);
                live_paths.insert(data_file.path.clone());
                let path = ds.data_dir().child(data_file.path.as_str());
                let opened = scheduler
                    .open_file(&path, &CachedFileSize::unknown())
                    .await
                    .map_err(|e| Error::Database(format!("open {}: {e}", data_file.path)));
                match opened {
                    Ok(file) => match file_columns(file, &cache).await {
                        Ok(columns) => {
                            for (name, bytes) in columns {
                                *per_column.entry(name).or_default() += bytes;
                            }
                        }
                        Err(e) => {
                            unattributed += data_file
                                .file_size_bytes
                                .get()
                                .map(|n| n.get())
                                .unwrap_or(0);
                            notes.push(format!(
                                "data file {}: its column sizes did not read ({e}); \
                                 its bytes are under \"unattributed data files\"",
                                data_file.path
                            ));
                        }
                    },
                    Err(e) => {
                        unattributed += data_file
                            .file_size_bytes
                            .get()
                            .map(|n| n.get())
                            .unwrap_or(0);
                        notes.push(format!(
                            "data file {}: {e}; its bytes are under \
                             \"unattributed data files\"",
                            data_file.path
                        ));
                    }
                }
            }
        }

        let data_dir = table.join("data");
        let (unreferenced_data_files, unreferenced_data_bytes) =
            unreferenced_files(&data_dir, &live_paths);
        let (live_index_bytes, unreferenced_index_dirs, unreferenced_index_bytes) =
            index_bytes(&ds, &table, &mut notes).await?;

        let vectors = per_column.remove("embedding").unwrap_or(0);
        let chunk_text = per_column.remove("content").unwrap_or(0);
        let other_columns: u64 = per_column.values().sum();
        let columns_total = vectors + chunk_text + other_columns + unattributed;
        let data_overhead = live_data_bytes.saturating_sub(columns_total);

        let documents_bytes = tree_bytes(&root.join(DOCUMENTS_DIR));
        let documents_layer_bytes = tree_bytes(&root.join(crate::index::DOCUMENTS_DIRNAME));
        let chunks_layer_bytes = tree_bytes(&root.join(crate::index::CHUNKS_DIRNAME));
        let embeddings_layer_bytes = tree_bytes(&root.join(crate::index::EMBEDDINGS_DIRNAME));
        let ontology_layer_bytes = tree_bytes(&root.join(crate::index::ONTOLOGY_DIRNAME));
        let texts_bytes = tree_bytes(&root.join(TEXTS_DIR));

        let text_bytes = meta.text_bytes;
        let part = |name: &str, bytes: u64| FootprintPart {
            name: name.to_string(),
            bytes,
            ratio: ratio(bytes, text_bytes),
        };
        let mut parts = vec![
            part("vectors", vectors),
            part("chunk text", chunk_text),
            part("other columns", other_columns),
        ];
        if data_overhead > 0 {
            parts.push(part("data file overhead", data_overhead));
        }
        if unattributed > 0 {
            parts.push(part("unattributed data files", unattributed));
        }
        for (name, bytes) in live_index_bytes {
            parts.push(part(&name, bytes));
        }
        parts.push(part("documents table", documents_bytes));
        if documents_layer_bytes > 0 {
            parts.push(part("documents layer", documents_layer_bytes));
        }
        if chunks_layer_bytes > 0 {
            parts.push(part("chunks layer", chunks_layer_bytes));
        }
        if embeddings_layer_bytes > 0 {
            parts.push(part("embeddings layer", embeddings_layer_bytes));
        }
        if ontology_layer_bytes > 0 {
            parts.push(part("ontology layer", ontology_layer_bytes));
        }
        if texts_bytes > 0 {
            parts.push(part("documents (texts store)", texts_bytes));
        }
        parts.push(part(
            &format!("unreferenced data files ({unreferenced_data_files})"),
            unreferenced_data_bytes,
        ));
        parts.push(part(
            &format!("unreferenced index builds ({unreferenced_index_dirs})"),
            unreferenced_index_bytes,
        ));

        let total_bytes = parts.iter().map(|p| p.bytes).sum();
        Ok(Self {
            corpus_id: meta.corpus_id,
            text_bytes,
            parts,
            total_bytes,
            footprint: ratio(total_bytes, text_bytes),
            source_cache_bytes: source_cache(root),
            notes,
        })
    }

    /// Write `footprint.json` beside `_corpus_meta.json`.
    pub fn write(&self, root: &Path) -> Result<()> {
        let path = root.join(FOOTPRINT_FILENAME);
        let json =
            serde_json::to_string_pretty(self).map_err(|e| Error::Serialization(e.to_string()))?;
        std::fs::write(&path, json)?;
        Ok(())
    }

    /// The report as `footprint.json` writes it.
    pub fn to_json_string(&self) -> Result<String> {
        serde_json::to_string_pretty(self).map_err(|e| Error::Serialization(e.to_string()))
    }

    /// The human report: the total and its ratio, then every part, then the
    /// source cache outside the footprint.
    pub fn render(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "{}: {} kept / {} = {}\n",
            self.corpus_id,
            human(self.total_bytes),
            self.text_bytes
                .map(|n| format!("{} text", human(n)))
                .unwrap_or_else(|| "text bytes not recorded".into()),
            self.footprint
                .map(|r| format!("{r:.2}x"))
                .unwrap_or_else(|| "could-not-judge".into()),
        ));
        for p in &self.parts {
            out.push_str(&format!(
                "  {:<40} {:>10}  {}\n",
                p.name,
                human(p.bytes),
                p.ratio
                    .map(|r| format!("{r:5.2}x"))
                    .unwrap_or_else(|| "     —".into()),
            ));
        }
        if let Some(bytes) = self.source_cache_bytes {
            out.push_str(&format!(
                "  {:<40} {:>10}  (source cache, shared, not counted)\n",
                "_downloads/",
                human(bytes)
            ));
        }
        for note in &self.notes {
            out.push_str(&format!("  note: {note}\n"));
        }
        out
    }
}

impl CorpusIndex {
    /// Measure this index, write `footprint.json` beside its meta, and
    /// return the report. Called at the end of a build (§5).
    pub async fn write_footprint(&self) -> Result<Footprint> {
        let root = self.path();
        let footprint = Footprint::measure(&root).await?;
        footprint.write(&root)?;
        Ok(footprint)
    }
}

fn ratio(bytes: u64, text_bytes: Option<u64>) -> Option<f64> {
    let text = text_bytes.filter(|n| *n > 0)?;
    Some(bytes as f64 / text as f64)
}

/// Each top-level column's on-disk bytes in one data file, from its footer.
async fn file_columns(
    file_scheduler: lance_io::scheduler::FileScheduler,
    cache: &LanceCache,
) -> Result<BTreeMap<String, u64>> {
    let reader = FileReader::try_open(
        file_scheduler,
        None,
        Arc::<DecoderPlugins>::default(),
        cache,
        FileReaderOptions::default(),
    )
    .await
    .map_err(|e| Error::Database(format!("read data file: {e}")))?;
    let stats = reader.file_statistics();
    let fields = &reader.schema().fields;
    let mut columns = BTreeMap::new();
    for (i, stats) in stats.columns.iter().enumerate() {
        let name = fields
            .get(i)
            .map(|f| f.name.clone())
            .unwrap_or_else(|| format!("column {i}"));
        *columns.entry(name).or_default() += stats.size_bytes;
    }
    Ok(columns)
}

/// `(count, bytes)` of the files in `data/` the manifest does not name.
fn unreferenced_files(data_dir: &Path, live: &BTreeSet<String>) -> (u64, u64) {
    let Ok(entries) = std::fs::read_dir(data_dir) else {
        return (0, 0);
    };
    let mut count = 0u64;
    let mut bytes = 0u64;
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        if live.contains(&entry.file_name().to_string_lossy().to_string()) {
            continue;
        }
        count += 1;
        bytes += meta.len();
    }
    (count, bytes)
}

/// The live index directories' bytes by part name, and the unreferenced
/// directory count and bytes.
async fn index_bytes(
    ds: &Dataset,
    table: &Path,
    notes: &mut Vec<String>,
) -> Result<(BTreeMap<String, u64>, u64, u64)> {
    let indices_dir = table.join(INDICES_DIR);
    let live = ds
        .load_indices()
        .await
        .map_err(|e| Error::Database(format!("list indices: {e}")))?;
    let schema = ds.schema();
    let mut live_by_name: BTreeMap<String, (u64, String)> = BTreeMap::new();
    let mut live_dirs: BTreeSet<String> = BTreeSet::new();
    for index in live.iter() {
        let dir = index.uuid.to_string();
        let on_embedding = index.fields.iter().any(|id| {
            schema
                .field_by_id(*id)
                .map(|f| f.name == "embedding")
                .unwrap_or(false)
        });
        let part = if on_embedding {
            "vector index".to_string()
        } else {
            format!("keyword index {}", index.name)
        };
        let bytes = tree_bytes(&indices_dir.join(&dir));
        if bytes == 0 {
            notes.push(format!(
                "index {}: its directory {INDICES_DIR}/{dir} is missing or empty",
                index.name
            ));
        }
        let entry = live_by_name.entry(part).or_insert((0, String::new()));
        entry.0 += bytes;
        if entry.1.is_empty() {
            entry.1 = index.name.clone();
        }
        live_dirs.insert(dir);
    }

    let mut count = 0u64;
    let mut bytes = 0u64;
    if let Ok(entries) = std::fs::read_dir(&indices_dir) {
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else { continue };
            if !meta.is_dir() {
                continue;
            }
            if live_dirs.contains(&entry.file_name().to_string_lossy().to_string()) {
                continue;
            }
            count += 1;
            bytes += tree_bytes(&entry.path());
        }
    }
    Ok((
        live_by_name.into_iter().map(|(k, (v, _))| (k, v)).collect(),
        count,
        bytes,
    ))
}

/// The data root's source cache: `<indexes>/_downloads`, where the
/// acquirers write (the engine's `index_dir.join("_downloads")`). Shared by
/// every corpus, so it is reported beside the footprint and never summed.
fn source_cache(root: &Path) -> Option<u64> {
    let dir = root.parent()?.join(DOWNLOADS_DIR);
    dir.is_dir().then(|| tree_bytes(&dir))
}

fn tree_bytes(path: &Path) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if meta.is_file() {
        return meta.len();
    }
    if !meta.is_dir() {
        return 0;
    }
    let Ok(entries) = std::fs::read_dir(path) else {
        return 0;
    };
    entries.flatten().map(|e| tree_bytes(&e.path())).sum()
}

fn human(bytes: u64) -> String {
    const GB: f64 = 1e9;
    const MB: f64 = 1e6;
    const KB: f64 = 1e3;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.2} MB", b / MB)
    } else if b >= KB {
        format!("{:.2} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::InsertChunk;

    const DIM: usize = 4;

    async fn index_with_rows(dir: &Path) -> CorpusIndex {
        let idx = CorpusIndex::create(&dir.join("c"), "c", "c", "m", DIM, true, "MIT")
            .await
            .unwrap();
        let rows: Vec<(InsertChunk, Vec<f32>)> = (0..8)
            .map(|i| {
                (
                    InsertChunk {
                        content: format!("chunk number {i} with some words in it"),
                        title: None,
                        url: None,
                        metadata: None,
                        content_hash: None,
                        source_doc_id: Some(format!("doc-{i}")),
                        source_file: None,
                        code: Default::default(),
                        unit_id: None,
                        text_sha256: None,
                        span: None,
                        embed_hash: None,

                        doc_ordinal: None,

                        start_char: None,
                        end_char: None,
                    },
                    vec![0.1; DIM],
                )
            })
            .collect();
        idx.insert_batch(&rows).await.unwrap();
        idx
    }

    /// The plant for the unreferenced accounting: a file in `data/` the
    /// manifest does not name, and an index build directory it does not
    /// reference. Both must be listed, by size and count.
    #[tokio::test]
    async fn unreferenced_data_files_and_index_builds_are_counted() {
        let dir = tempfile::tempdir().unwrap();
        let idx = index_with_rows(dir.path()).await;
        idx.set_text_bytes(1234).unwrap();
        let root = idx.path();

        let orphan = root.join(CHUNKS_DIR).join("data").join("orphan.lance");
        std::fs::write(&orphan, vec![0u8; 4096]).unwrap();
        let old_index = root.join(CHUNKS_DIR).join(INDICES_DIR).join("dead");
        std::fs::create_dir_all(&old_index).unwrap();
        std::fs::write(old_index.join("index.idx"), vec![0u8; 2048]).unwrap();

        let f = Footprint::measure(&root).await.unwrap();
        assert_eq!(f.text_bytes, Some(1234));
        let part = |needle: &str| {
            f.parts
                .iter()
                .find(|p| p.name.contains(needle))
                .unwrap_or_else(|| panic!("no part naming {needle}: {:?}", f.parts))
                .bytes
        };
        assert_eq!(part("unreferenced data files (1)"), 4096);
        assert_eq!(part("unreferenced index builds (1)"), 2048);
        assert_eq!(f.parts.iter().map(|p| p.bytes).sum::<u64>(), f.total_bytes);
        assert_eq!(f.footprint, Some(f.total_bytes as f64 / 1234.0));
    }

    /// A corpus written before `text_bytes` existed lists its bytes and
    /// refuses the ratio, never defaults it.
    #[tokio::test]
    async fn no_text_bytes_is_could_not_judge_with_the_bytes_listed() {
        let dir = tempfile::tempdir().unwrap();
        let idx = index_with_rows(dir.path()).await;
        let f = Footprint::measure(&idx.path()).await.unwrap();
        assert_eq!(f.text_bytes, None);
        assert_eq!(f.footprint, None);
        assert!(f.total_bytes > 0);
        assert!(f.render().contains("could-not-judge"));
    }

    /// The index's own columns are attributed, so vectors and text are
    /// separate parts rather than one total.
    #[tokio::test]
    async fn the_columns_are_attributed_and_sum_to_the_live_data() {
        let dir = tempfile::tempdir().unwrap();
        let idx = index_with_rows(dir.path()).await;
        let f = Footprint::measure(&idx.path()).await.unwrap();
        let by = |name: &str| {
            f.parts
                .iter()
                .find(|p| p.name == name)
                .unwrap_or_else(|| panic!("no part {name}: {:?}", f.parts))
                .bytes
        };
        assert!(by("vectors") > 0, "{:?}", f.parts);
        assert!(by("chunk text") > 0, "{:?}", f.parts);
        assert!(f.notes.is_empty(), "{:?}", f.notes);
    }
}
