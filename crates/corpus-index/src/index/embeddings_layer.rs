// SPDX-License-Identifier: AGPL-3.0-or-later
//! The `embeddings` layer: one vector per distinct embedded text, keyed by
//! the BLAKE3 of the exact text the embedder saw (docs/OPEN_LAYERS.md §3,
//! §4).
//!
//! A shard is `embeddings/part-NNNNN.parquet`; its footer carries the same
//! `cec` layout declaration as the other layers, plus `embed_space` (§4.1).
//! Beside each shard, `part-NNNNN.lookup` maps `embed_hash -> row`, so a
//! build can ask "has this text been embedded?" without reading the vectors.
//! The layer is the recorded-embedding cache: a build embeds only the texts
//! the layer lacks, and the lean gate's replay is the same lookup with the
//! model absent.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow_array::{
    Array, ArrayRef, FixedSizeListArray, Float16Array, Float32Array, RecordBatch, StringArray,
};
use arrow_schema::{DataType, Field, Schema, SchemaRef};
use half::f16;
use kernel_types::Sha256Hash;
use parquet::arrow::arrow_reader::{ParquetRecordBatchReaderBuilder, RowSelection};
use parquet::arrow::ArrowWriter;
use parquet::arrow::ProjectionMask;
use parquet::basic::Compression;
use parquet::file::metadata::KeyValue;
use parquet::file::properties::WriterProperties;

use crate::corpus::Corpus;
use crate::error::{Error, Result};
use crate::index::VectorElement;

/// The layer's directory inside a corpus index.
pub const EMBEDDINGS_DIRNAME: &str = "embeddings";
/// The layout version the writer emits and the reader accepts.
pub const EMBEDDINGS_LAYOUT: u32 = 1;
const LAYOUT_KEY: &str = "cec";
const MAX_ROW_GROUP_ROWS: usize = 1024;
const MAX_SHARD_BYTES: usize = 128 * 1024 * 1024;

const LOOKUP_MAGIC: &[u8; 8] = b"CECELK1\0";
const LOOKUP_VERSION: u32 = 1;
const LOOKUP_ENTRY_BYTES: usize = 32 + 4;
const LOOKUP_HEADER_BYTES: usize = 8 + 4 + 4 + 8;

/// One vector in the layer.
#[derive(Debug, Clone, PartialEq)]
pub struct EmbeddingRow {
    /// BLAKE3 hex of the exact text sent to the embedder.
    pub embed_hash: String,
    pub vector: Vec<f32>,
}

/// The layer's directory inside `index_dir`.
pub fn layer_dir(index_dir: impl AsRef<Path>) -> PathBuf {
    index_dir.as_ref().join(EMBEDDINGS_DIRNAME)
}

/// Every shard in `index_dir`, in name order.
pub fn shards(index_dir: impl AsRef<Path>) -> Result<Vec<PathBuf>> {
    layer_shards(&layer_dir(index_dir))
}

fn layer_shards(dir: &Path) -> Result<Vec<PathBuf>> {
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if name.starts_with("part-") && name.ends_with(".parquet") && entry.file_type()?.is_file() {
            out.push(entry.path());
        }
    }
    out.sort();
    Ok(out)
}

fn shard_path(dir: &Path, shard: u32) -> PathBuf {
    dir.join(format!("part-{shard:05}.parquet"))
}

fn lookup_path(shard: &Path) -> PathBuf {
    shard.with_extension("lookup")
}

/// The Arrow schema every shard carries.
pub fn schema(element: VectorElement, dimensions: usize) -> SchemaRef {
    Arc::new(Schema::new(vec![
        Field::new("embed_hash", DataType::Utf8, false),
        Field::new(
            "embedding",
            DataType::FixedSizeList(
                Arc::new(Field::new("item", element.data_type(), true)),
                dimensions as i32,
            ),
            false,
        ),
    ]))
}

fn footer(corpus_id: &str, recipe_sha256: Option<&str>, embed_space: &serde_json::Value) -> String {
    serde_json::json!({
        "layout": EMBEDDINGS_LAYOUT,
        "layer": EMBEDDINGS_DIRNAME,
        "corpus_id": corpus_id,
        "recipe_sha256": recipe_sha256,
        "embed_space": embed_space,
    })
    .to_string()
}

fn rows_to_batch(
    rows: &[EmbeddingRow],
    element: VectorElement,
    dimensions: usize,
) -> Result<RecordBatch> {
    let list = match element {
        VectorElement::F16 => {
            let flat: Vec<f16> = rows
                .iter()
                .flat_map(|r| r.vector.iter().copied().map(f16::from_f32))
                .collect();
            let values = Float16Array::from(flat);
            FixedSizeListArray::new(
                Arc::new(Field::new("item", DataType::Float16, true)),
                dimensions as i32,
                Arc::new(values) as ArrayRef,
                None,
            )
        }
        VectorElement::F32 => {
            let flat: Vec<f32> = rows.iter().flat_map(|r| r.vector.iter().copied()).collect();
            let values = Float32Array::from(flat);
            FixedSizeListArray::new(
                Arc::new(Field::new("item", DataType::Float32, true)),
                dimensions as i32,
                Arc::new(values) as ArrayRef,
                None,
            )
        }
    };
    RecordBatch::try_new(
        schema(element, dimensions),
        vec![
            Arc::new(StringArray::from_iter_values(
                rows.iter().map(|r| r.embed_hash.as_str()),
            )) as ArrayRef,
            Arc::new(list) as ArrayRef,
        ],
    )
    .map_err(|e| Error::Serialization(format!("embeddings layer batch: {e}")))
}

fn write_lookup(shard: &Path, rows: &[EmbeddingRow]) -> Result<()> {
    let mut entries: Vec<(Sha256Hash, u32)> = rows
        .iter()
        .enumerate()
        .map(|(i, r)| Ok((parse_name(&r.embed_hash)?, i as u32)))
        .collect::<Result<Vec<_>>>()?;
    entries.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    entries.dedup_by(|a, b| a.0 == b.0);
    let path = lookup_path(shard);
    let tmp = path.with_extension("lookup.tmp");
    let mut file = File::create(&tmp)?;
    file.write_all(LOOKUP_MAGIC)?;
    file.write_all(&LOOKUP_VERSION.to_le_bytes())?;
    file.write_all(&(LOOKUP_ENTRY_BYTES as u32).to_le_bytes())?;
    file.write_all(&(entries.len() as u64).to_le_bytes())?;
    for (hash, row) in &entries {
        file.write_all(hash.as_bytes())?;
        file.write_all(&row.to_le_bytes())?;
    }
    file.sync_all()?;
    std::fs::rename(&tmp, &path)?;
    Ok(())
}

fn write_shard(
    dir: &Path,
    shard: u32,
    rows: &[EmbeddingRow],
    element: VectorElement,
    dimensions: usize,
    corpus_id: &str,
    recipe_sha256: Option<&str>,
    embed_space: &serde_json::Value,
) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    let path = shard_path(dir, shard);
    let file = File::create(&path)?;
    let props = WriterProperties::builder()
        .set_compression(Compression::ZSTD(Default::default()))
        .set_max_row_group_size(MAX_ROW_GROUP_ROWS)
        .set_key_value_metadata(Some(vec![KeyValue::new(
            LAYOUT_KEY.to_string(),
            footer(corpus_id, recipe_sha256, embed_space),
        )]))
        .build();
    let mut writer = ArrowWriter::try_new(file, schema(element, dimensions), Some(props))
        .map_err(|e| Error::Serialization(format!("embeddings layer writer: {e}")))?;
    for chunk in rows.chunks(MAX_ROW_GROUP_ROWS) {
        writer
            .write(&rows_to_batch(chunk, element, dimensions)?)
            .map_err(|e| Error::Serialization(format!("embeddings layer write: {e}")))?;
    }
    writer
        .close()
        .map_err(|e| Error::Serialization(format!("embeddings layer close: {e}")))?;
    write_lookup(&path, rows)?;
    Ok(())
}

fn estimate_bytes(row: &EmbeddingRow) -> usize {
    row.embed_hash.len() + row.vector.len() * 4 + 64
}

fn write_shards(
    dir: &Path,
    mut next: u32,
    rows: &[EmbeddingRow],
    element: VectorElement,
    dimensions: usize,
    corpus_id: &str,
    recipe_sha256: Option<&str>,
    embed_space: &serde_json::Value,
) -> Result<u32> {
    let mut start = 0usize;
    let mut bytes = 0usize;
    for (i, row) in rows.iter().enumerate() {
        let row_bytes = estimate_bytes(row);
        if bytes > 0 && bytes + row_bytes > MAX_SHARD_BYTES {
            write_shard(
                dir,
                next,
                &rows[start..i],
                element,
                dimensions,
                corpus_id,
                recipe_sha256,
                embed_space,
            )?;
            next += 1;
            start = i;
            bytes = 0;
        }
        bytes += row_bytes;
    }
    if start < rows.len() {
        write_shard(
            dir,
            next,
            &rows[start..],
            element,
            dimensions,
            corpus_id,
            recipe_sha256,
            embed_space,
        )?;
        next += 1;
    }
    Ok(next)
}

/// Read every vector in the layer.
pub fn read_all(index_dir: impl AsRef<Path>) -> Result<Vec<EmbeddingRow>> {
    let mut out = Vec::new();
    for shard in shards(index_dir)? {
        out.extend(read_shard(&shard)?);
    }
    Ok(out)
}

/// Read every vector in one shard.
pub fn read_shard(shard: &Path) -> Result<Vec<EmbeddingRow>> {
    let file = File::open(shard)?;
    let builder = ParquetRecordBatchReaderBuilder::try_new(file)
        .map_err(|e| Error::Database(format!("embeddings layer open {}: {e}", shard.display())))?;
    check_layout(shard, builder.metadata().file_metadata())?;
    let reader = builder
        .build()
        .map_err(|e| Error::Database(format!("embeddings layer read {}: {e}", shard.display())))?;
    let mut out = Vec::new();
    for batch in reader {
        let batch = batch.map_err(|e| {
            Error::Database(format!("embeddings layer batch {}: {e}", shard.display()))
        })?;
        let hashes = batch
            .column_by_name("embed_hash")
            .and_then(|c| c.as_any().downcast_ref::<StringArray>())
            .ok_or_else(|| Error::Database("embeddings layer: embed_hash column".into()))?;
        let list = batch
            .column_by_name("embedding")
            .and_then(|c| c.as_any().downcast_ref::<FixedSizeListArray>())
            .ok_or_else(|| Error::Database("embeddings layer: embedding column".into()))?;
        for i in 0..batch.num_rows() {
            out.push(EmbeddingRow {
                embed_hash: hashes.value(i).to_string(),
                vector: vector_at(list, i)?,
            });
        }
    }
    Ok(out)
}

/// The vectors for the requested hashes; a hash the layer lacks is absent.
/// The lookup is per shard; a shard whose lookup is missing rebuilds it.
pub fn get_many(
    index_dir: impl AsRef<Path>,
    hashes: &[String],
    element: VectorElement,
    dimensions: usize,
) -> Result<HashMap<String, Vec<f32>>> {
    let wanted: HashSet<String> = hashes.iter().cloned().collect();
    let mut out = HashMap::new();
    let shards = shards(index_dir)?;
    if shards.is_empty() {
        return Ok(out);
    }
    // Parsed once per call, not once per shard per hash. A build asks for each
    // batch of 256 texts against every shard, so the per-shard parse was
    // 256 x shards hex decodes a batch: finer-139 at 471,000 texts (1,783
    // shards) spent its time here and in `Lookup::find`'s seeks
    // (`sample` of ceek-enrich, fourth batch, 2026-11-08), and its rate fell
    // from 67 to under 20 chunks/s as the layer grew. A malformed hash is still
    // refused whenever a shard exists, as before: it can never be found, so it
    // was always among the remaining at the first shard.
    let parsed: Vec<(&String, Sha256Hash)> = wanted
        .iter()
        .map(|h| Ok((h, parse_name(h)?)))
        .collect::<Result<Vec<_>>>()?;
    for shard in shards {
        let remaining: Vec<&(&String, Sha256Hash)> = parsed
            .iter()
            .filter(|(h, _)| !out.contains_key(*h))
            .collect();
        if remaining.is_empty() {
            break;
        }
        let mut lookup = match Lookup::open(&lookup_path(&shard))? {
            Some(l) => l,
            None => {
                build_lookup(&shard)?;
                Lookup::open(&lookup_path(&shard))?.ok_or_else(|| {
                    Error::Database(format!(
                        "embeddings layer {}: lookup could not be built",
                        shard.display()
                    ))
                })?
            }
        };
        let mut rows: Vec<u32> = Vec::new();
        for (_, name) in &remaining {
            if let Some(row) = lookup.find(name)? {
                rows.push(row);
            }
        }
        rows.sort_unstable();
        rows.dedup();
        if rows.is_empty() {
            continue;
        }
        let file = File::open(&shard)?;
        let builder = ParquetRecordBatchReaderBuilder::try_new(file).map_err(|e| {
            Error::Database(format!("embeddings layer open {}: {e}", shard.display()))
        })?;
        check_layout(&shard, builder.metadata().file_metadata())?;
        let total = builder.metadata().file_metadata().num_rows() as usize;
        rows.retain(|r| (*r as usize) < total);
        if rows.is_empty() {
            continue;
        }
        let selection = RowSelection::from_consecutive_ranges(
            rows.iter().map(|r| *r as usize..*r as usize + 1),
            total,
        );
        let mask = ProjectionMask::columns(builder.parquet_schema(), ["embed_hash", "embedding"]);
        let reader = builder
            .with_projection(mask)
            .with_row_selection(selection)
            .build()
            .map_err(|e| {
                Error::Database(format!("embeddings layer read {}: {e}", shard.display()))
            })?;
        for batch in reader {
            let batch = batch.map_err(|e| {
                Error::Database(format!("embeddings layer batch {}: {e}", shard.display()))
            })?;
            let hashes = batch
                .column_by_name("embed_hash")
                .and_then(|c| c.as_any().downcast_ref::<StringArray>())
                .ok_or_else(|| Error::Database("embeddings layer: embed_hash column".into()))?;
            let list = batch
                .column_by_name("embedding")
                .and_then(|c| c.as_any().downcast_ref::<FixedSizeListArray>())
                .ok_or_else(|| Error::Database("embeddings layer: embedding column".into()))?;
            for i in 0..batch.num_rows() {
                let hash = hashes.value(i).to_string();
                if !wanted.contains(&hash) || out.contains_key(&hash) {
                    continue;
                }
                let vector = vector_at(list, i)?;
                if vector.len() != dimensions {
                    return Err(Error::Database(format!(
                        "embeddings layer: {} has {} dimensions, expected {dimensions}",
                        hash,
                        vector.len()
                    )));
                }
                out.insert(hash, vector);
            }
        }
        let _ = element;
    }
    Ok(out)
}

fn vector_at(list: &FixedSizeListArray, row: usize) -> Result<Vec<f32>> {
    let values = list.value(row);
    if let Some(values) = values.as_any().downcast_ref::<Float16Array>() {
        return Ok((0..values.len())
            .map(|i| values.value(i).to_f32())
            .collect());
    }
    if let Some(values) = values.as_any().downcast_ref::<Float32Array>() {
        return Ok((0..values.len()).map(|i| values.value(i)).collect());
    }
    Err(Error::Database(
        "embeddings layer: embedding is neither float16 nor float32".into(),
    ))
}

fn check_layout(shard: &Path, meta: &parquet::file::metadata::FileMetaData) -> Result<()> {
    let Some(kv) = meta.key_value_metadata() else {
        return Err(Error::Database(format!(
            "embeddings layer {}: no cec layout footer",
            shard.display()
        )));
    };
    let Some(held) = kv.iter().find(|kv| kv.key == LAYOUT_KEY) else {
        return Err(Error::Database(format!(
            "embeddings layer {}: no cec layout footer",
            shard.display()
        )));
    };
    let value: serde_json::Value = serde_json::from_str(held.value.as_deref().unwrap_or(""))
        .map_err(|e| {
            Error::Database(format!(
                "embeddings layer {}: cec footer: {e}",
                shard.display()
            ))
        })?;
    match value.get("layout").and_then(|v| v.as_u64()) {
        Some(v) if v == EMBEDDINGS_LAYOUT as u64 => Ok(()),
        Some(v) => Err(Error::Database(format!(
            "embeddings layer {}: layout {v} is not known (this reader knows {EMBEDDINGS_LAYOUT})",
            shard.display()
        ))),
        None => Err(Error::Database(format!(
            "embeddings layer {}: cec footer has no layout",
            shard.display()
        ))),
    }
}

fn build_lookup(shard: &Path) -> Result<()> {
    let file = File::open(shard)?;
    let builder = ParquetRecordBatchReaderBuilder::try_new(file)
        .map_err(|e| Error::Database(format!("embeddings layer open {}: {e}", shard.display())))?;
    let mask = ProjectionMask::columns(builder.parquet_schema(), ["embed_hash"]);
    let reader = builder
        .with_projection(mask)
        .build()
        .map_err(|e| Error::Database(format!("embeddings layer read {}: {e}", shard.display())))?;
    let mut entries: Vec<(Sha256Hash, u32)> = Vec::new();
    let mut row = 0u32;
    for batch in reader {
        let batch = batch.map_err(|e| {
            Error::Database(format!("embeddings layer batch {}: {e}", shard.display()))
        })?;
        let hashes = batch
            .column_by_name("embed_hash")
            .and_then(|c| c.as_any().downcast_ref::<StringArray>())
            .ok_or_else(|| Error::Database("embeddings layer: embed_hash column".into()))?;
        for i in 0..batch.num_rows() {
            entries.push((parse_name(hashes.value(i))?, row));
            row += 1;
        }
    }
    entries.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    entries.dedup_by(|a, b| a.0 == b.0);
    let path = lookup_path(shard);
    let tmp = path.with_extension("lookup.tmp");
    let mut file = File::create(&tmp)?;
    file.write_all(LOOKUP_MAGIC)?;
    file.write_all(&LOOKUP_VERSION.to_le_bytes())?;
    file.write_all(&(LOOKUP_ENTRY_BYTES as u32).to_le_bytes())?;
    file.write_all(&(entries.len() as u64).to_le_bytes())?;
    for (hash, row) in &entries {
        file.write_all(hash.as_bytes())?;
        file.write_all(&row.to_le_bytes())?;
    }
    file.sync_all()?;
    std::fs::rename(&tmp, &path)?;
    Ok(())
}

/// One shard's lookup, read whole: a shard holds at most a few thousand
/// entries of 36 bytes, so one read replaces a seek and a read for each step
/// of each binary search (eight a hash for a shard of 256 rows).
struct Lookup {
    bytes: Vec<u8>,
    count: u64,
}

impl Lookup {
    fn open(path: &Path) -> Result<Option<Self>> {
        let mut file = match File::open(path) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let mut header = [0u8; LOOKUP_HEADER_BYTES];
        if file.read_exact(&mut header).is_err() {
            return Ok(None);
        }
        if &header[..8] != LOOKUP_MAGIC {
            return Ok(None);
        }
        let version = u32::from_le_bytes(header[8..12].try_into().unwrap());
        let entry = u32::from_le_bytes(header[12..16].try_into().unwrap());
        let count = u64::from_le_bytes(header[16..24].try_into().unwrap());
        if version != LOOKUP_VERSION || entry as usize != LOOKUP_ENTRY_BYTES {
            return Ok(None);
        }
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        Ok(Some(Self { bytes, count }))
    }

    fn find(&mut self, name: &Sha256Hash) -> Result<Option<u32>> {
        let (mut lo, mut hi) = (0u64, self.count);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let offset = (mid as usize) * LOOKUP_ENTRY_BYTES;
            // A lookup shorter than its header's count failed here as an
            // UnexpectedEof read before; it still does.
            let entry = self
                .bytes
                .get(offset..offset + LOOKUP_ENTRY_BYTES)
                .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::UnexpectedEof))?;
            let held: &[u8; 32] = entry[..32].try_into().unwrap();
            match held.cmp(name.as_bytes()) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => {
                    return Ok(Some(u32::from_le_bytes(entry[32..36].try_into().unwrap())));
                }
            }
        }
        Ok(None)
    }
}

fn parse_name(s: &str) -> Result<Sha256Hash> {
    Sha256Hash::from_hex(s).ok_or_else(|| {
        Error::Database(format!("embeddings layer: {s:?} is not a 32-byte hex hash"))
    })
}

/// The writer for one index's embeddings layer.
pub struct EmbeddingsLayerWriter {
    dir: PathBuf,
    corpus_id: String,
    recipe_sha256: Option<String>,
    embed_space: serde_json::Value,
    element: VectorElement,
    dimensions: usize,
    next_shard: u32,
    pending: Vec<EmbeddingRow>,
}

impl EmbeddingsLayerWriter {
    pub fn open(
        index_dir: impl AsRef<Path>,
        element: VectorElement,
        dimensions: usize,
        embed_space: serde_json::Value,
    ) -> Result<Self> {
        let index_dir = index_dir.as_ref();
        let dir = layer_dir(index_dir);
        let next_shard = shards(index_dir)?
            .iter()
            .filter_map(|p| {
                p.file_stem()
                    .and_then(|s| s.to_str())
                    .and_then(|s| s.strip_prefix("part-"))
                    .and_then(|s| s.parse::<u32>().ok())
            })
            .max()
            .map_or(0, |n| n + 1);
        Ok(Self {
            dir,
            corpus_id: crate::index::read_meta(index_dir)?.corpus_id,
            recipe_sha256: Corpus::recipe_sha256_in(index_dir),
            embed_space,
            element,
            dimensions,
            next_shard,
            pending: Vec::new(),
        })
    }

    pub fn append(&mut self, rows: impl IntoIterator<Item = EmbeddingRow>) {
        self.pending.extend(rows);
    }

    pub fn pending_rows(&self) -> usize {
        self.pending.len()
    }

    pub fn flush(&mut self) -> Result<usize> {
        if self.pending.is_empty() {
            return Ok(0);
        }
        let rows = std::mem::take(&mut self.pending);
        let next = write_shards(
            &self.dir,
            self.next_shard,
            &rows,
            self.element,
            self.dimensions,
            &self.corpus_id,
            self.recipe_sha256.as_deref(),
            &self.embed_space,
        )?;
        self.next_shard = next;
        Ok(rows.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hash(i: u32) -> String {
        blake3::hash(format!("text {i}").as_bytes())
            .to_hex()
            .to_string()
    }

    fn row(i: u32) -> EmbeddingRow {
        EmbeddingRow {
            embed_hash: hash(i),
            vector: vec![i as f32, 1.0, 2.0, 3.0],
        }
    }

    /// `shards` shards of `per` rows each, rows numbered from 0, written as a
    /// build writes them (parquet plus its lookup).
    fn layer(per: u32, shards: u32) -> tempfile::TempDir {
        let tmp = tempfile::tempdir().unwrap();
        let dir = layer_dir(tmp.path());
        for s in 0..shards {
            let rows: Vec<EmbeddingRow> = (s * per..(s + 1) * per).map(row).collect();
            write_shard(
                &dir,
                s,
                &rows,
                VectorElement::F32,
                4,
                "t",
                None,
                &serde_json::json!({}),
            )
            .unwrap();
        }
        tmp
    }

    #[test]
    fn get_many_finds_hashes_in_any_shard_and_omits_the_absent() {
        let tmp = layer(50, 7);
        let mut asked: Vec<String> = [0, 49, 50, 123, 349].iter().map(|i| hash(*i)).collect();
        asked.push(hash(10_000));
        asked.push(hash(123));
        let got = get_many(tmp.path(), &asked, VectorElement::F32, 4).unwrap();
        assert_eq!(got.len(), 5);
        for i in [0u32, 49, 50, 123, 349] {
            assert_eq!(got[&hash(i)], vec![i as f32, 1.0, 2.0, 3.0]);
        }
        assert!(!got.contains_key(&hash(10_000)));
    }

    #[test]
    fn get_many_rebuilds_a_missing_lookup_and_refuses_a_malformed_hash() {
        let tmp = layer(20, 3);
        let dir = layer_dir(tmp.path());
        std::fs::remove_file(lookup_path(&shard_path(&dir, 1))).unwrap();
        let got = get_many(tmp.path(), &[hash(25)], VectorElement::F32, 4).unwrap();
        assert_eq!(got[&hash(25)][0], 25.0);
        assert!(lookup_path(&shard_path(&dir, 1)).exists());
        let err =
            get_many(tmp.path(), &["not-hex".to_string()], VectorElement::F32, 4).unwrap_err();
        assert!(
            err.to_string().contains("is not a 32-byte hex hash"),
            "{err}"
        );
        // With no shard there is nothing to look in, so nothing is parsed.
        let empty = tempfile::tempdir().unwrap();
        assert!(get_many(
            empty.path(),
            &["not-hex".to_string()],
            VectorElement::F32,
            4
        )
        .unwrap()
        .is_empty());
    }

    #[test]
    fn a_lookup_shorter_than_its_count_is_an_error_not_a_miss() {
        let tmp = layer(30, 1);
        let path = lookup_path(&shard_path(&layer_dir(tmp.path()), 0));
        let bytes = std::fs::read(&path).unwrap();
        std::fs::write(&path, &bytes[..bytes.len() - 100]).unwrap();
        let asked: Vec<String> = (0..30).map(hash).collect();
        assert!(get_many(tmp.path(), &asked, VectorElement::F32, 4).is_err());
    }
}
