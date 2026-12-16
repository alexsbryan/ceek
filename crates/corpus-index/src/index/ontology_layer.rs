// SPDX-License-Identifier: AGPL-3.0-or-later
//! The ontology layer family: the pass's records, published beside the
//! corpus and keyed to the evidence (docs/ONTOLOGY_LAYERS.md).
//!
//! One family per pass at `ontology/<name>/part-NNNNN.parquet`; its `cec`
//! footer carries the [`OntologyKey`], and every row carries its own
//! `input_hash` so a changed chunk re-evaluates only its records. The family
//! is the pass's recorded output; the records store is built from it.

use std::collections::HashSet;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow_array::{Array, ArrayRef, BooleanArray, Int64Array, RecordBatch, StringArray};
use arrow_schema::{DataType, Field, Schema, SchemaRef};
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use parquet::arrow::ArrowWriter;
use parquet::basic::Compression;
use parquet::file::metadata::KeyValue;
use parquet::file::properties::WriterProperties;

use crate::corpus::Corpus;
use crate::error::{Error, Result};

/// The family's directory inside a corpus index.
pub const ONTOLOGY_DIRNAME: &str = "ontology";
/// The layout version the writer emits and the reader accepts.
pub const ONTOLOGY_LAYOUT: u32 = 1;
const LAYOUT_KEY: &str = "cec";
const MAX_ROW_GROUP_ROWS: usize = 1024;
const MAX_SHARD_BYTES: usize = 128 * 1024 * 1024;

/// The dependency contract a family carries: what evidence and what pass it
/// is the recorded output of. A family is reusable only when all of it
/// matches.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct OntologyKey {
    pub ontology_version: String,
    pub pass: String,
    pub pass_version: String,
    pub config_sha256: String,
    pub model: String,
    /// The chunks layer's content fingerprint the pass read.
    pub input_fingerprint: String,
}

/// One record/atom/edge in the family.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OntologyRow {
    pub record_id: String,
    /// `atom` / `edge` / `record`.
    pub record_type: String,
    /// The ontology kind (the atom/edge type label).
    pub kind: String,
    pub ontology_version: String,
    pub doc_id: String,
    pub ordinal: u32,
    pub chunk_id: Option<u64>,
    pub start_char: Option<u32>,
    pub end_char: Option<u32>,
    pub quote: Option<String>,
    /// The typed record/atom/edge JSON.
    pub payload: String,
    pub derived: bool,
    /// The pass, model, prompt/config that produced it, as JSON.
    pub provenance: Option<String>,
    pub custody: Option<String>,
    /// BLAKE3 of the exact evidence the pass saw.
    pub input_hash: String,
    pub pass: String,
    pub pass_version: String,
    pub model: String,
    pub config_sha256: String,
}

impl OntologyRow {
    /// Fill the key columns from the family's key.
    pub fn with_key(mut self, key: &OntologyKey) -> Self {
        self.ontology_version = key.ontology_version.clone();
        self.pass = key.pass.clone();
        self.pass_version = key.pass_version.clone();
        self.model = key.model.clone();
        self.config_sha256 = key.config_sha256.clone();
        self
    }
}

/// The layer's directory for `name`.
pub fn family_dir(index_dir: impl AsRef<Path>, name: &str) -> PathBuf {
    index_dir.as_ref().join(ONTOLOGY_DIRNAME).join(name)
}

/// Every family name under `index_dir`, sorted.
pub fn names(index_dir: impl AsRef<Path>) -> Result<Vec<String>> {
    let root = index_dir.as_ref().join(ONTOLOGY_DIRNAME);
    if !root.is_dir() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for entry in std::fs::read_dir(&root)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            if let Some(name) = entry.file_name().to_str() {
                out.push(name.to_string());
            }
        }
    }
    out.sort();
    Ok(out)
}

/// Every shard in a family, in name order.
pub fn shards(index_dir: impl AsRef<Path>, name: &str) -> Result<Vec<PathBuf>> {
    layer_shards(&family_dir(index_dir, name))
}

/// Every shard in a family directory itself (an archive's, say), in name order.
pub(crate) fn shards_in(dir: &Path) -> Result<Vec<PathBuf>> {
    layer_shards(dir)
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

/// The Arrow schema every shard carries.
pub fn schema() -> SchemaRef {
    let string = |name: &str, nullable: bool| Field::new(name, DataType::Utf8, nullable);
    Arc::new(Schema::new(vec![
        string("record_id", false),
        string("record_type", false),
        string("kind", false),
        string("ontology_version", false),
        string("doc_id", false),
        Field::new("ordinal", DataType::Int64, false),
        Field::new("chunk_id", DataType::Int64, true),
        Field::new("start_char", DataType::Int64, true),
        Field::new("end_char", DataType::Int64, true),
        string("quote", true),
        Field::new("payload", DataType::Utf8, false)
            .with_extension_type(arrow_schema::extension::Json::default()),
        Field::new("derived", DataType::Boolean, false),
        string("provenance", true),
        string("custody", true),
        string("input_hash", false),
        string("pass", false),
        string("pass_version", false),
        string("model", false),
        string("config_sha256", false),
    ]))
}

fn footer(corpus_id: &str, recipe_sha256: Option<&str>, name: &str, key: &OntologyKey) -> String {
    serde_json::json!({
        "layout": ONTOLOGY_LAYOUT,
        "layer": ONTOLOGY_DIRNAME,
        "name": name,
        "corpus_id": corpus_id,
        "recipe_sha256": recipe_sha256,
        "ontology_version": key.ontology_version,
        "pass": key.pass,
        "pass_version": key.pass_version,
        "config_sha256": key.config_sha256,
        "model": key.model,
        "input_fingerprint": key.input_fingerprint,
    })
    .to_string()
}

fn rows_to_batch(rows: &[OntologyRow]) -> Result<RecordBatch> {
    let opt_u64 = |rows: &[OntologyRow], f: fn(&OntologyRow) -> Option<u64>| {
        Arc::new(Int64Array::from(
            rows.iter()
                .map(|r| f(r).map(|v| v as i64))
                .collect::<Vec<_>>(),
        )) as ArrayRef
    };
    let opt_u32 = |rows: &[OntologyRow], f: fn(&OntologyRow) -> Option<u32>| {
        Arc::new(Int64Array::from(
            rows.iter()
                .map(|r| f(r).map(|v| v as i64))
                .collect::<Vec<_>>(),
        )) as ArrayRef
    };
    let opt_str = |rows: &[OntologyRow], f: fn(&OntologyRow) -> Option<&str>| {
        Arc::new(StringArray::from(rows.iter().map(f).collect::<Vec<_>>())) as ArrayRef
    };
    RecordBatch::try_new(
        schema(),
        vec![
            Arc::new(StringArray::from_iter_values(
                rows.iter().map(|r| r.record_id.as_str()),
            )) as ArrayRef,
            Arc::new(StringArray::from_iter_values(
                rows.iter().map(|r| r.record_type.as_str()),
            )) as ArrayRef,
            Arc::new(StringArray::from_iter_values(
                rows.iter().map(|r| r.kind.as_str()),
            )) as ArrayRef,
            Arc::new(StringArray::from_iter_values(
                rows.iter().map(|r| r.ontology_version.as_str()),
            )) as ArrayRef,
            Arc::new(StringArray::from_iter_values(
                rows.iter().map(|r| r.doc_id.as_str()),
            )) as ArrayRef,
            Arc::new(Int64Array::from_iter_values(
                rows.iter().map(|r| r.ordinal as i64),
            )) as ArrayRef,
            opt_u64(rows, |r| r.chunk_id),
            opt_u32(rows, |r| r.start_char),
            opt_u32(rows, |r| r.end_char),
            opt_str(rows, |r| r.quote.as_deref()),
            Arc::new(StringArray::from_iter_values(
                rows.iter().map(|r| r.payload.as_str()),
            )) as ArrayRef,
            Arc::new(BooleanArray::from(
                rows.iter().map(|r| r.derived).collect::<Vec<_>>(),
            )) as ArrayRef,
            opt_str(rows, |r| r.provenance.as_deref()),
            opt_str(rows, |r| r.custody.as_deref()),
            Arc::new(StringArray::from_iter_values(
                rows.iter().map(|r| r.input_hash.as_str()),
            )) as ArrayRef,
            Arc::new(StringArray::from_iter_values(
                rows.iter().map(|r| r.pass.as_str()),
            )) as ArrayRef,
            Arc::new(StringArray::from_iter_values(
                rows.iter().map(|r| r.pass_version.as_str()),
            )) as ArrayRef,
            Arc::new(StringArray::from_iter_values(
                rows.iter().map(|r| r.model.as_str()),
            )) as ArrayRef,
            Arc::new(StringArray::from_iter_values(
                rows.iter().map(|r| r.config_sha256.as_str()),
            )) as ArrayRef,
        ],
    )
    .map_err(|e| Error::Serialization(format!("ontology layer batch: {e}")))
}

fn estimate_bytes(row: &OntologyRow) -> usize {
    row.payload.len()
        + row.quote.as_ref().map_or(0, String::len)
        + row.record_id.len()
        + row.doc_id.len()
        + 256
}

fn write_shard(
    dir: &Path,
    shard: u32,
    rows: &[OntologyRow],
    corpus_id: &str,
    recipe_sha256: Option<&str>,
    name: &str,
    key: &OntologyKey,
) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    let path = shard_path(dir, shard);
    let file = File::create(&path)?;
    let props = WriterProperties::builder()
        .set_compression(Compression::ZSTD(Default::default()))
        .set_max_row_group_size(MAX_ROW_GROUP_ROWS)
        .set_key_value_metadata(Some(vec![KeyValue::new(
            LAYOUT_KEY.to_string(),
            footer(corpus_id, recipe_sha256, name, key),
        )]))
        .build();
    let mut writer = ArrowWriter::try_new(file, schema(), Some(props))
        .map_err(|e| Error::Serialization(format!("ontology layer writer: {e}")))?;
    for chunk in rows.chunks(MAX_ROW_GROUP_ROWS) {
        writer
            .write(&rows_to_batch(chunk)?)
            .map_err(|e| Error::Serialization(format!("ontology layer write: {e}")))?;
    }
    writer
        .close()
        .map_err(|e| Error::Serialization(format!("ontology layer close: {e}")))?;
    Ok(())
}

fn write_shards(
    dir: &Path,
    mut next: u32,
    rows: &[OntologyRow],
    corpus_id: &str,
    recipe_sha256: Option<&str>,
    name: &str,
    key: &OntologyKey,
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
                corpus_id,
                recipe_sha256,
                name,
                key,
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
            corpus_id,
            recipe_sha256,
            name,
            key,
        )?;
        next += 1;
    }
    Ok(next)
}

/// Read one family: its key (from the first shard's footer) and every row.
#[derive(Debug, Clone)]
pub struct OntologyLayer {
    pub key: OntologyKey,
    pub rows: Vec<OntologyRow>,
}

impl OntologyLayer {
    /// The `input_hash` values the family holds.
    pub fn inputs(&self) -> HashSet<String> {
        self.rows.iter().map(|r| r.input_hash.clone()).collect()
    }

    /// Whether the family holds a record for this exact evidence.
    pub fn has_input(&self, input_hash: &str) -> bool {
        self.rows.iter().any(|r| r.input_hash == input_hash)
    }
}

/// Read a family, or `None` when it does not exist.
pub fn read(index_dir: impl AsRef<Path>, name: &str) -> Result<Option<OntologyLayer>> {
    let shards = shards(index_dir, name)?;
    if shards.is_empty() {
        return Ok(None);
    }
    let mut key = None;
    let mut rows = Vec::new();
    for shard in &shards {
        let (shard_key, shard_rows) = read_shard(shard)?;
        if key.is_none() {
            key = Some(shard_key);
        }
        rows.extend(shard_rows);
    }
    Ok(Some(OntologyLayer {
        key: key.expect("a shard yields a key"),
        rows,
    }))
}

/// Read one shard, returning its key and rows.
pub fn read_shard(shard: &Path) -> Result<(OntologyKey, Vec<OntologyRow>)> {
    let file = File::open(shard)?;
    let builder = ParquetRecordBatchReaderBuilder::try_new(file)
        .map_err(|e| Error::Database(format!("ontology layer open {}: {e}", shard.display())))?;
    let key = check_layout(shard, builder.metadata().file_metadata())?;
    let reader = builder
        .build()
        .map_err(|e| Error::Database(format!("ontology layer read {}: {e}", shard.display())))?;
    let mut out = Vec::new();
    for batch in reader {
        let batch = batch.map_err(|e| {
            Error::Database(format!("ontology layer batch {}: {e}", shard.display()))
        })?;
        for i in 0..batch.num_rows() {
            out.push(row_from_batch(&batch, i)?);
        }
    }
    Ok((key, out))
}

fn row_from_batch(batch: &RecordBatch, i: usize) -> Result<OntologyRow> {
    let text = |name: &str| -> Result<&StringArray> {
        batch
            .column_by_name(name)
            .and_then(|c| c.as_any().downcast_ref::<StringArray>())
            .ok_or_else(|| Error::Database(format!("ontology layer: {name} column")))
    };
    let int = |name: &str| -> Result<&Int64Array> {
        batch
            .column_by_name(name)
            .and_then(|c| c.as_any().downcast_ref::<Int64Array>())
            .ok_or_else(|| Error::Database(format!("ontology layer: {name} column")))
    };
    let derived = batch
        .column_by_name("derived")
        .and_then(|c| c.as_any().downcast_ref::<BooleanArray>())
        .ok_or_else(|| Error::Database("ontology layer: derived column".into()))?;
    let optional = |name: &str| -> Result<Option<String>> {
        let col = text(name)?;
        Ok((!col.is_null(i)).then(|| col.value(i).to_string()))
    };
    let optional_int = |name: &str| -> Result<Option<i64>> {
        let col = int(name)?;
        Ok((!col.is_null(i)).then(|| col.value(i)))
    };
    Ok(OntologyRow {
        record_id: text("record_id")?.value(i).to_string(),
        record_type: text("record_type")?.value(i).to_string(),
        kind: text("kind")?.value(i).to_string(),
        ontology_version: text("ontology_version")?.value(i).to_string(),
        doc_id: text("doc_id")?.value(i).to_string(),
        ordinal: int("ordinal")?.value(i) as u32,
        chunk_id: optional_int("chunk_id")?.map(|v| v as u64),
        start_char: optional_int("start_char")?.map(|v| v as u32),
        end_char: optional_int("end_char")?.map(|v| v as u32),
        quote: optional("quote")?,
        payload: text("payload")?.value(i).to_string(),
        derived: derived.value(i),
        provenance: optional("provenance")?,
        custody: optional("custody")?,
        input_hash: text("input_hash")?.value(i).to_string(),
        pass: text("pass")?.value(i).to_string(),
        pass_version: text("pass_version")?.value(i).to_string(),
        model: text("model")?.value(i).to_string(),
        config_sha256: text("config_sha256")?.value(i).to_string(),
    })
}

fn check_layout(shard: &Path, meta: &parquet::file::metadata::FileMetaData) -> Result<OntologyKey> {
    let Some(kv) = meta.key_value_metadata() else {
        return Err(Error::Database(format!(
            "ontology layer {}: no cec layout footer",
            shard.display()
        )));
    };
    let Some(held) = kv.iter().find(|kv| kv.key == LAYOUT_KEY) else {
        return Err(Error::Database(format!(
            "ontology layer {}: no cec layout footer",
            shard.display()
        )));
    };
    let value: serde_json::Value = serde_json::from_str(held.value.as_deref().unwrap_or(""))
        .map_err(|e| {
            Error::Database(format!(
                "ontology layer {}: cec footer: {e}",
                shard.display()
            ))
        })?;
    match value.get("layout").and_then(|v| v.as_u64()) {
        Some(v) if v == ONTOLOGY_LAYOUT as u64 => {}
        Some(v) => {
            return Err(Error::Database(format!(
                "ontology layer {}: layout {v} is not known (this reader knows {ONTOLOGY_LAYOUT})",
                shard.display()
            )))
        }
        None => {
            return Err(Error::Database(format!(
                "ontology layer {}: cec footer has no layout",
                shard.display()
            )))
        }
    }
    let field = |name: &str| {
        value
            .get(name)
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string()
    };
    Ok(OntologyKey {
        ontology_version: field("ontology_version"),
        pass: field("pass"),
        pass_version: field("pass_version"),
        config_sha256: field("config_sha256"),
        model: field("model"),
        input_fingerprint: field("input_fingerprint"),
    })
}

/// The writer for one family.
pub struct OntologyLayerWriter {
    dir: PathBuf,
    corpus_id: String,
    recipe_sha256: Option<String>,
    name: String,
    key: OntologyKey,
    next_shard: u32,
    pending: Vec<OntologyRow>,
}

impl OntologyLayerWriter {
    pub fn open(index_dir: impl AsRef<Path>, name: &str, key: OntologyKey) -> Result<Self> {
        let index_dir = index_dir.as_ref();
        let dir = family_dir(index_dir, name);
        let next_shard = layer_shards(&dir)?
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
            name: name.to_string(),
            key,
            next_shard,
            pending: Vec::new(),
        })
    }

    pub fn append(&mut self, rows: impl IntoIterator<Item = OntologyRow>) {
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
            &self.corpus_id,
            self.recipe_sha256.as_deref(),
            &self.name,
            &self.key,
        )?;
        self.next_shard = next;
        Ok(rows.len())
    }

    /// Remove the records a chunk's old evaluation produced, rewriting only
    /// the shards that hold them. The new records follow in the next flush.
    pub fn replace_chunk(&mut self, chunk_id: u64) -> Result<usize> {
        let mut removed = 0usize;
        for shard in layer_shards(&self.dir)? {
            let (_, rows) = read_shard(&shard)?;
            if !rows.iter().any(|r| r.chunk_id == Some(chunk_id)) {
                continue;
            }
            let (keep, gone): (Vec<OntologyRow>, Vec<OntologyRow>) =
                rows.into_iter().partition(|r| r.chunk_id != Some(chunk_id));
            removed += gone.len();
            if !keep.is_empty() {
                let next = self.next_shard;
                self.next_shard += 1;
                write_shard(
                    &self.dir,
                    next,
                    &keep,
                    &self.corpus_id,
                    self.recipe_sha256.as_deref(),
                    &self.name,
                    &self.key,
                )?;
            }
            std::fs::remove_file(&shard)?;
        }
        Ok(removed)
    }
}
