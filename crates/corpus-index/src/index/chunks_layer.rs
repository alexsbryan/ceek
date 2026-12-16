// SPDX-License-Identifier: AGPL-3.0-or-later
//! The `chunks` layer: each chunk's text, place and hashes, as open zstd
//! Parquet shards (docs/OPEN_LAYERS.md §3).
//!
//! A shard is `chunks/part-NNNNN.parquet`; its footer carries the same
//! `cec` layout declaration as the documents layer. The index's `chunks`
//! table remains the searchable cache; this layer is what a reader without
//! CEC (or an install, unit 11) rebuilds it from.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow_array::{Array, ArrayRef, Int64Array, RecordBatch, StringArray};
use arrow_schema::{DataType, Field, Schema, SchemaRef};
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use parquet::arrow::ArrowWriter;
use parquet::basic::Compression;
use parquet::file::metadata::KeyValue;
use parquet::file::properties::WriterProperties;

use crate::corpus::Corpus;
use crate::error::{Error, Result};

/// The layer's directory inside a corpus index.
pub const CHUNKS_DIRNAME: &str = "chunks";
/// The layout version the writer emits and the reader accepts.
pub const CHUNKS_LAYOUT: u32 = 1;
const LAYOUT_KEY: &str = "cec";
const MAX_ROW_GROUP_ROWS: usize = 1024;
const MAX_SHARD_BYTES: usize = 128 * 1024 * 1024;

/// One chunk's row in the layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChunkRow {
    pub chunk_id: u64,
    pub doc_id: String,
    /// The document's ordinal among its source's texts; the join key with
    /// the documents layer.
    pub ordinal: u32,
    /// The chunk's place in `documents.text`, in Unicode code points.
    pub start_char: u32,
    pub end_char: u32,
    pub text: Option<String>,
    pub content_hash: Option<String>,
    pub embed_hash: Option<String>,
}

/// The layer's directory inside `index_dir`.
pub fn layer_dir(index_dir: impl AsRef<Path>) -> PathBuf {
    index_dir.as_ref().join(CHUNKS_DIRNAME)
}

/// Every shard in `index_dir`, in name order.
pub fn shards(index_dir: impl AsRef<Path>) -> Result<Vec<PathBuf>> {
    let dir = layer_dir(index_dir);
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for entry in std::fs::read_dir(&dir)? {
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

/// The Arrow schema every shard carries.
pub fn schema() -> SchemaRef {
    let string = |name: &str, nullable: bool| Field::new(name, DataType::Utf8, nullable);
    Arc::new(Schema::new(vec![
        Field::new("chunk_id", DataType::Int64, false),
        string("doc_id", false),
        Field::new("ordinal", DataType::Int64, false),
        Field::new("start_char", DataType::Int64, false),
        Field::new("end_char", DataType::Int64, false),
        string("text", true),
        string("content_hash", true),
        string("embed_hash", true),
    ]))
}

fn footer(corpus_id: &str, recipe_sha256: Option<&str>) -> String {
    serde_json::json!({
        "layout": CHUNKS_LAYOUT,
        "layer": CHUNKS_DIRNAME,
        "corpus_id": corpus_id,
        "recipe_sha256": recipe_sha256,
    })
    .to_string()
}

fn rows_to_batch(rows: &[ChunkRow]) -> Result<RecordBatch> {
    RecordBatch::try_new(
        schema(),
        vec![
            Arc::new(Int64Array::from_iter_values(
                rows.iter().map(|r| r.chunk_id as i64),
            )) as ArrayRef,
            Arc::new(StringArray::from_iter_values(
                rows.iter().map(|r| r.doc_id.as_str()),
            )) as ArrayRef,
            Arc::new(Int64Array::from_iter_values(
                rows.iter().map(|r| r.ordinal as i64),
            )) as ArrayRef,
            Arc::new(Int64Array::from_iter_values(
                rows.iter().map(|r| r.start_char as i64),
            )) as ArrayRef,
            Arc::new(Int64Array::from_iter_values(
                rows.iter().map(|r| r.end_char as i64),
            )) as ArrayRef,
            Arc::new(StringArray::from(
                rows.iter().map(|r| r.text.as_deref()).collect::<Vec<_>>(),
            )) as ArrayRef,
            Arc::new(StringArray::from(
                rows.iter()
                    .map(|r| r.content_hash.as_deref())
                    .collect::<Vec<_>>(),
            )) as ArrayRef,
            Arc::new(StringArray::from(
                rows.iter()
                    .map(|r| r.embed_hash.as_deref())
                    .collect::<Vec<_>>(),
            )) as ArrayRef,
        ],
    )
    .map_err(|e| Error::Serialization(format!("chunks layer batch: {e}")))
}

fn estimate_bytes(row: &ChunkRow) -> usize {
    row.text.as_ref().map_or(0, String::len)
        + row.doc_id.len()
        + row.content_hash.as_ref().map_or(0, String::len)
        + row.embed_hash.as_ref().map_or(0, String::len)
        + 128
}

fn write_shard(
    dir: &Path,
    shard: u32,
    rows: &[ChunkRow],
    corpus_id: &str,
    recipe_sha256: Option<&str>,
) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    let path = shard_path(dir, shard);
    let file = File::create(&path)?;
    let props = WriterProperties::builder()
        .set_compression(Compression::ZSTD(Default::default()))
        .set_max_row_group_size(MAX_ROW_GROUP_ROWS)
        .set_key_value_metadata(Some(vec![KeyValue::new(
            LAYOUT_KEY.to_string(),
            footer(corpus_id, recipe_sha256),
        )]))
        .build();
    let mut writer = ArrowWriter::try_new(file, schema(), Some(props))
        .map_err(|e| Error::Serialization(format!("chunks layer writer: {e}")))?;
    for chunk in rows.chunks(MAX_ROW_GROUP_ROWS) {
        writer
            .write(&rows_to_batch(chunk)?)
            .map_err(|e| Error::Serialization(format!("chunks layer write: {e}")))?;
    }
    writer
        .close()
        .map_err(|e| Error::Serialization(format!("chunks layer close: {e}")))?;
    Ok(())
}

fn write_shards(
    dir: &Path,
    mut next: u32,
    rows: &[ChunkRow],
    corpus_id: &str,
    recipe_sha256: Option<&str>,
) -> Result<u32> {
    let mut start = 0usize;
    let mut bytes = 0usize;
    for (i, row) in rows.iter().enumerate() {
        let row_bytes = estimate_bytes(row);
        if bytes > 0 && bytes + row_bytes > MAX_SHARD_BYTES {
            write_shard(dir, next, &rows[start..i], corpus_id, recipe_sha256)?;
            next += 1;
            start = i;
            bytes = 0;
        }
        bytes += row_bytes;
    }
    if start < rows.len() {
        write_shard(dir, next, &rows[start..], corpus_id, recipe_sha256)?;
        next += 1;
    }
    Ok(next)
}

/// The chunks layer's content fingerprint: the sorted `(chunk_id,
/// content_hash)` set, BLAKE3-hex. The ontology key names the evidence it
/// read by this, so a family can be checked against any copy of the chunks
/// without trusting the index.
pub fn content_fingerprint(index_dir: impl AsRef<Path>) -> Result<String> {
    let mut lines: Vec<String> = read_all(index_dir)?
        .iter()
        .map(|row| {
            format!(
                "{}:{}",
                row.chunk_id,
                row.content_hash.as_deref().unwrap_or_default()
            )
        })
        .collect();
    lines.sort();
    Ok(kernel_types::ContentHash::of_str(&lines.join("\n")).to_hex())
}

/// Read every row of every shard, in shard then row order.
pub fn read_all(index_dir: impl AsRef<Path>) -> Result<Vec<ChunkRow>> {
    let mut out = Vec::new();
    for shard in shards(index_dir)? {
        out.extend(read_shard(&shard)?);
    }
    Ok(out)
}

/// Read every row of one shard, in row order.
pub fn read_shard(shard: &Path) -> Result<Vec<ChunkRow>> {
    let file = File::open(shard)?;
    let builder = ParquetRecordBatchReaderBuilder::try_new(file)
        .map_err(|e| Error::Database(format!("chunks layer open {}: {e}", shard.display())))?;
    check_layout(shard, builder.metadata().file_metadata())?;
    let reader = builder
        .build()
        .map_err(|e| Error::Database(format!("chunks layer read {}: {e}", shard.display())))?;
    let mut out = Vec::new();
    for batch in reader {
        let batch = batch
            .map_err(|e| Error::Database(format!("chunks layer batch {}: {e}", shard.display())))?;
        let ids = int64(&batch, "chunk_id")?;
        let doc_ids = str_col(&batch, "doc_id")?;
        let ordinals = int64(&batch, "ordinal")?;
        let starts = int64(&batch, "start_char")?;
        let ends = int64(&batch, "end_char")?;
        let texts = str_col(&batch, "text")?;
        let content_hashes = str_col(&batch, "content_hash")?;
        let embed_hashes = str_col(&batch, "embed_hash")?;
        for i in 0..batch.num_rows() {
            out.push(ChunkRow {
                chunk_id: ids.value(i) as u64,
                doc_id: doc_ids.value(i).to_string(),
                ordinal: ordinals.value(i) as u32,
                start_char: starts.value(i) as u32,
                end_char: ends.value(i) as u32,
                text: (!texts.is_null(i)).then(|| texts.value(i).to_string()),
                content_hash: (!content_hashes.is_null(i))
                    .then(|| content_hashes.value(i).to_string()),
                embed_hash: (!embed_hashes.is_null(i)).then(|| embed_hashes.value(i).to_string()),
            });
        }
    }
    Ok(out)
}

/// Each chunk's ordinal among its document's texts, for the chunks of the
/// documents `doc_ids` names: the `(doc_id, ordinal)` identity the layer
/// joins a chunk to its document by (docs/OPEN_LAYERS.md §3), read without
/// the chunk texts. A corpus with no chunks layer gives none.
pub fn ordinals_for(
    index_dir: impl AsRef<Path>,
    doc_ids: &std::collections::HashSet<String>,
) -> Result<std::collections::HashMap<u64, u32>> {
    let mut out = std::collections::HashMap::new();
    if doc_ids.is_empty() {
        return Ok(out);
    }
    for shard in shards(index_dir)? {
        let file = File::open(&shard)?;
        let builder = ParquetRecordBatchReaderBuilder::try_new(file)
            .map_err(|e| Error::Database(format!("chunks layer open {}: {e}", shard.display())))?;
        check_layout(&shard, builder.metadata().file_metadata())?;
        let mask = parquet::arrow::ProjectionMask::columns(
            builder.parquet_schema(),
            ["chunk_id", "doc_id", "ordinal"],
        );
        let reader = builder
            .with_projection(mask)
            .build()
            .map_err(|e| Error::Database(format!("chunks layer read {}: {e}", shard.display())))?;
        for batch in reader {
            let batch = batch.map_err(|e| {
                Error::Database(format!("chunks layer batch {}: {e}", shard.display()))
            })?;
            let ids = int64(&batch, "chunk_id")?;
            let docs = str_col(&batch, "doc_id")?;
            let ordinals = int64(&batch, "ordinal")?;
            for i in 0..batch.num_rows() {
                if doc_ids.contains(docs.value(i)) {
                    out.insert(ids.value(i) as u64, ordinals.value(i) as u32);
                }
            }
        }
    }
    Ok(out)
}

fn check_layout(shard: &Path, meta: &parquet::file::metadata::FileMetaData) -> Result<()> {
    let Some(kv) = meta.key_value_metadata() else {
        return Err(Error::Database(format!(
            "chunks layer {}: no cec layout footer",
            shard.display()
        )));
    };
    let Some(held) = kv.iter().find(|kv| kv.key == LAYOUT_KEY) else {
        return Err(Error::Database(format!(
            "chunks layer {}: no cec layout footer",
            shard.display()
        )));
    };
    let value: serde_json::Value = serde_json::from_str(held.value.as_deref().unwrap_or(""))
        .map_err(|e| {
            Error::Database(format!("chunks layer {}: cec footer: {e}", shard.display()))
        })?;
    match value.get("layout").and_then(|v| v.as_u64()) {
        Some(v) if v == CHUNKS_LAYOUT as u64 => Ok(()),
        Some(v) => Err(Error::Database(format!(
            "chunks layer {}: layout {v} is not known (this reader knows {CHUNKS_LAYOUT})",
            shard.display()
        ))),
        None => Err(Error::Database(format!(
            "chunks layer {}: cec footer has no layout",
            shard.display()
        ))),
    }
}

fn str_col<'a>(batch: &'a RecordBatch, name: &str) -> Result<&'a StringArray> {
    batch
        .column_by_name(name)
        .and_then(|c| c.as_any().downcast_ref::<StringArray>())
        .ok_or_else(|| Error::Database(format!("chunks layer: {name} column")))
}

fn int64<'a>(batch: &'a RecordBatch, name: &str) -> Result<&'a Int64Array> {
    batch
        .column_by_name(name)
        .and_then(|c| c.as_any().downcast_ref::<Int64Array>())
        .ok_or_else(|| Error::Database(format!("chunks layer: {name} column")))
}

/// The writer for one index's chunks layer.
pub struct ChunksLayerWriter {
    dir: PathBuf,
    corpus_id: String,
    recipe_sha256: Option<String>,
    next_shard: u32,
    pending: Vec<ChunkRow>,
}

impl ChunksLayerWriter {
    pub fn open(index_dir: impl AsRef<Path>) -> Result<Self> {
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
            next_shard,
            pending: Vec::new(),
        })
    }

    pub fn append(&mut self, rows: impl IntoIterator<Item = ChunkRow>) {
        self.pending.extend(rows);
    }

    pub fn pending_rows(&self) -> usize {
        self.pending.len()
    }

    /// Remove every row of the documents `doc_ids` from the layer, rewriting
    /// only the shards that hold one; returns the rows removed. The delta
    /// path replaces a document's chunks under new ids, and a row left for a
    /// chunk the index no longer holds would give the old chunk's ordinal to
    /// nothing and keep its text in the layer's fingerprint.
    pub fn remove_documents_of(
        &mut self,
        doc_ids: &std::collections::HashSet<String>,
    ) -> Result<usize> {
        let mut removed = 0usize;
        if doc_ids.is_empty() {
            return Ok(removed);
        }
        for shard in shards(self.dir.parent().unwrap_or(&self.dir))? {
            let rows = read_shard(&shard)?;
            let (keep, gone): (Vec<ChunkRow>, Vec<ChunkRow>) =
                rows.into_iter().partition(|r| !doc_ids.contains(&r.doc_id));
            if gone.is_empty() {
                continue;
            }
            removed += gone.len();
            if !keep.is_empty() {
                self.next_shard = write_shards(
                    &self.dir,
                    self.next_shard,
                    &keep,
                    &self.corpus_id,
                    self.recipe_sha256.as_deref(),
                )?;
            }
            std::fs::remove_file(&shard)?;
        }
        Ok(removed)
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
            &self.corpus_id,
            self.recipe_sha256.as_deref(),
        )?;
        self.next_shard = next;
        Ok(rows.len())
    }
}
