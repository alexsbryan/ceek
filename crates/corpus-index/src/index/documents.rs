// SPDX-License-Identifier: AGPL-3.0-or-later
//! The `documents` layer: each document's canonical text, as open zstd
//! Parquet shards (docs/OPEN_LAYERS.md §3).
//!
//! A layer shard is `documents/part-NNNNN.parquet`; beside it,
//! `part-NNNNN.lookup` is the `text_sha256 -> row` index a reader uses to
//! select one row through Parquet's row selection instead of reading the
//! shard. The lookup is a cache: a missing or stale one is rebuilt from the
//! shard's `text_sha256` column.
//!
//! The index's Lance `documents` table stays the record table (identity,
//! ordinal, extractor, metadata). This layer is the text and the published
//! per-document fields; a corpus built before the layer reads its old
//! `texts/` store instead (see [`super::texts`]).

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow_array::{Array, ArrayRef, Int64Array, RecordBatch, StringArray};
use arrow_schema::{DataType, Field, Schema, SchemaRef};
use kernel_types::Sha256Hash;
use parquet::arrow::arrow_reader::{ParquetRecordBatchReaderBuilder, RowSelection};
use parquet::arrow::ArrowWriter;
use parquet::arrow::ProjectionMask;
use parquet::basic::Compression;
use parquet::file::metadata::KeyValue;
use parquet::file::properties::WriterProperties;

use crate::corpus::Corpus;
use crate::error::{Error, Result};

/// The layer's directory inside a corpus index.
pub const DOCUMENTS_DIRNAME: &str = "documents";
/// The layout version the writer emits and the reader accepts.
pub const DOCUMENTS_LAYOUT: u32 = 1;
/// The footer key carrying the layout declaration.
pub const LAYOUT_KEY: &str = "cec";
/// The largest uncompressed row group the writer emits (§3).
const MAX_ROW_GROUP_ROWS: usize = 1024;
/// The largest shard the writer targets, by estimated text bytes (§3's 1 GiB
/// cap; kept well under it so one shard stays cheap to rewrite).
const MAX_SHARD_BYTES: usize = 128 * 1024 * 1024;

const LOOKUP_MAGIC: &[u8; 8] = b"CECDLK1\0";
const LOOKUP_VERSION: u32 = 1;
const LOOKUP_ENTRY_BYTES: usize = 32 + 4;
const LOOKUP_HEADER_BYTES: usize = 8 + 4 + 4 + 8;

/// One document's row in the layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentRow {
    /// `source_doc_id`: the url, else the extractor's source id.
    pub doc_id: String,
    /// SHA-256 of `text`; the record table's key.
    pub text_sha256: Sha256Hash,
    pub title: Option<String>,
    pub url: Option<String>,
    pub text: String,
    pub extractor: String,
    pub source_sha256: Option<Sha256Hash>,
    /// The metadata's `custody`, or `None` (never defaulted).
    pub custody: Option<String>,
    /// The extractor's per-document fields, verbatim JSON.
    pub metadata: Option<String>,
    /// The places the text's spans are located by (JSON).
    pub locators: Option<String>,
    /// The text's position among its source's texts.
    pub ordinal: u32,
}

/// A text read from the layer, with its locators.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayerText {
    pub text: String,
    pub locators: Option<String>,
}

/// The layer's directory inside `index_dir`.
pub fn layer_dir(index_dir: impl AsRef<Path>) -> PathBuf {
    index_dir.as_ref().join(DOCUMENTS_DIRNAME)
}

/// Every shard in `index_dir`, in name order.
pub fn shards(index_dir: impl AsRef<Path>) -> Result<Vec<PathBuf>> {
    layer_shards(&layer_dir(index_dir))
}

/// Every shard in a layer directory, in name order.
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

/// The Arrow schema every shard carries. `metadata` is Parquet's JSON logical
/// type; `locators` and `ordinal` are the fields the index's reads need and
/// §3's publish table does not spell.
pub fn schema() -> SchemaRef {
    let string = |name: &str, nullable: bool| Field::new(name, DataType::Utf8, nullable);
    Arc::new(Schema::new(vec![
        string("doc_id", false),
        string("text_sha256", false),
        string("title", true),
        string("url", true),
        string("text", false),
        string("extractor", false),
        string("source_sha256", true),
        string("custody", true),
        Field::new("metadata", DataType::Utf8, true)
            .with_extension_type(arrow_schema::extension::Json::default()),
        string("locators", true),
        Field::new("ordinal", DataType::Int64, false),
    ]))
}

fn footer(corpus_id: &str, recipe_sha256: Option<&str>) -> String {
    serde_json::json!({
        "layout": DOCUMENTS_LAYOUT,
        "layer": DOCUMENTS_DIRNAME,
        "corpus_id": corpus_id,
        "recipe_sha256": recipe_sha256,
    })
    .to_string()
}

pub(crate) fn rows_to_batch(rows: &[DocumentRow]) -> Result<RecordBatch> {
    let hex = |h: &Sha256Hash| h.to_hex();
    RecordBatch::try_new(
        schema(),
        vec![
            Arc::new(StringArray::from_iter_values(
                rows.iter().map(|r| r.doc_id.as_str()),
            )) as ArrayRef,
            Arc::new(StringArray::from_iter_values(
                rows.iter().map(|r| hex(&r.text_sha256)),
            )) as ArrayRef,
            Arc::new(StringArray::from(
                rows.iter().map(|r| r.title.as_deref()).collect::<Vec<_>>(),
            )) as ArrayRef,
            Arc::new(StringArray::from(
                rows.iter().map(|r| r.url.as_deref()).collect::<Vec<_>>(),
            )) as ArrayRef,
            Arc::new(StringArray::from_iter_values(
                rows.iter().map(|r| r.text.as_str()),
            )) as ArrayRef,
            Arc::new(StringArray::from_iter_values(
                rows.iter().map(|r| r.extractor.as_str()),
            )) as ArrayRef,
            Arc::new(StringArray::from(
                rows.iter()
                    .map(|r| r.source_sha256.as_ref().map(hex))
                    .collect::<Vec<_>>(),
            )) as ArrayRef,
            Arc::new(StringArray::from(
                rows.iter()
                    .map(|r| r.custody.as_deref())
                    .collect::<Vec<_>>(),
            )) as ArrayRef,
            Arc::new(StringArray::from(
                rows.iter()
                    .map(|r| r.metadata.as_deref())
                    .collect::<Vec<_>>(),
            )) as ArrayRef,
            Arc::new(StringArray::from(
                rows.iter()
                    .map(|r| r.locators.as_deref())
                    .collect::<Vec<_>>(),
            )) as ArrayRef,
            Arc::new(Int64Array::from_iter_values(
                rows.iter().map(|r| r.ordinal as i64),
            )) as ArrayRef,
        ],
    )
    .map_err(|e| Error::Serialization(format!("documents layer batch: {e}")))
}

fn estimate_bytes(row: &DocumentRow) -> usize {
    row.text.len()
        + row.doc_id.len()
        + row.title.as_ref().map_or(0, String::len)
        + row.url.as_ref().map_or(0, String::len)
        + row.metadata.as_ref().map_or(0, String::len)
        + row.locators.as_ref().map_or(0, String::len)
        + 128
}

/// Write `rows` as one shard, then its lookup.
fn write_shard(
    dir: &Path,
    shard: u32,
    rows: &[DocumentRow],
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
        .map_err(|e| Error::Serialization(format!("documents layer writer: {e}")))?;
    for chunk in rows.chunks(MAX_ROW_GROUP_ROWS) {
        writer
            .write(&rows_to_batch(chunk)?)
            .map_err(|e| Error::Serialization(format!("documents layer write: {e}")))?;
    }
    writer
        .close()
        .map_err(|e| Error::Serialization(format!("documents layer close: {e}")))?;
    write_lookup(&path, rows)?;
    Ok(())
}

/// Write shards for `rows`, splitting at [`MAX_SHARD_BYTES`]. Returns the
/// next shard number.
fn write_shards(
    dir: &Path,
    mut next: u32,
    rows: &[DocumentRow],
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

fn write_lookup(shard: &Path, rows: &[DocumentRow]) -> Result<()> {
    let mut entries: Vec<(Sha256Hash, u32)> = rows
        .iter()
        .enumerate()
        .map(|(i, r)| (r.text_sha256, i as u32))
        .collect();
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

/// A shard's lookup, read from disk on each query; the file is small and the
/// OS page cache holds it.
struct Lookup {
    file: File,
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
        Ok(Some(Self { file, count }))
    }

    fn find(&mut self, name: &Sha256Hash) -> Result<Option<u32>> {
        let (mut lo, mut hi) = (0u64, self.count);
        let mut entry = [0u8; LOOKUP_ENTRY_BYTES];
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let offset = LOOKUP_HEADER_BYTES as u64 + mid * LOOKUP_ENTRY_BYTES as u64;
            self.file.seek(SeekFrom::Start(offset))?;
            self.file.read_exact(&mut entry)?;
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

    /// For a dense request, one buffered pass avoids a seek and read for
    /// every requested digest in every shard.
    fn find_many(&mut self, names: &HashSet<Sha256Hash>) -> Result<Vec<u32>> {
        self.file
            .seek(SeekFrom::Start(LOOKUP_HEADER_BYTES as u64))?;
        let mut reader = BufReader::new(&mut self.file);
        let mut entry = [0u8; LOOKUP_ENTRY_BYTES];
        let mut rows = Vec::new();
        for _ in 0..self.count {
            reader.read_exact(&mut entry)?;
            let name = Sha256Hash::from_bytes(entry[..32].try_into().unwrap());
            if names.contains(&name) {
                rows.push(u32::from_le_bytes(entry[32..36].try_into().unwrap()));
            }
        }
        Ok(rows)
    }
}

fn build_lookup(shard: &Path) -> Result<()> {
    let file = File::open(shard)?;
    let builder = ParquetRecordBatchReaderBuilder::try_new(file)
        .map_err(|e| Error::Database(format!("documents layer open {}: {e}", shard.display())))?;
    let mask = ProjectionMask::columns(builder.parquet_schema(), ["text_sha256"]);
    let reader = builder
        .with_projection(mask)
        .build()
        .map_err(|e| Error::Database(format!("documents layer read {}: {e}", shard.display())))?;
    let mut entries: Vec<(Sha256Hash, u32)> = Vec::new();
    let mut row = 0u32;
    for batch in reader {
        let batch = batch.map_err(|e| {
            Error::Database(format!("documents layer batch {}: {e}", shard.display()))
        })?;
        let names = batch
            .column_by_name("text_sha256")
            .and_then(|c| c.as_any().downcast_ref::<StringArray>())
            .ok_or_else(|| Error::Database("documents layer: text_sha256 column".into()))?;
        for i in 0..batch.num_rows() {
            entries.push((parse_name(names.value(i))?, row));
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

/// Read the shard's `cec` footer and refuse a layout this reader does not
/// know. A shard without one is refused: the layout is a contract.
fn check_layout(shard: &Path, meta: &parquet::file::metadata::FileMetaData) -> Result<()> {
    let Some(kv) = meta.key_value_metadata() else {
        return Err(Error::Database(format!(
            "documents layer {}: no cec layout footer",
            shard.display()
        )));
    };
    let Some(held) = kv.iter().find(|kv| kv.key == LAYOUT_KEY) else {
        return Err(Error::Database(format!(
            "documents layer {}: no cec layout footer",
            shard.display()
        )));
    };
    let value: serde_json::Value = serde_json::from_str(held.value.as_deref().unwrap_or(""))
        .map_err(|e| {
            Error::Database(format!(
                "documents layer {}: cec footer: {e}",
                shard.display()
            ))
        })?;
    match value.get("layout").and_then(|v| v.as_u64()) {
        Some(v) if v == DOCUMENTS_LAYOUT as u64 => Ok(()),
        Some(v) => Err(Error::Database(format!(
            "documents layer {}: layout {v} is not known (this reader knows {DOCUMENTS_LAYOUT})",
            shard.display()
        ))),
        None => Err(Error::Database(format!(
            "documents layer {}: cec footer has no layout",
            shard.display()
        ))),
    }
}

/// Read every row of one shard, in row order.
pub fn read_shard(shard: &Path) -> Result<Vec<DocumentRow>> {
    let file = File::open(shard)?;
    let builder = ParquetRecordBatchReaderBuilder::try_new(file)
        .map_err(|e| Error::Database(format!("documents layer open {}: {e}", shard.display())))?;
    check_layout(shard, builder.metadata().file_metadata())?;
    let reader = builder
        .build()
        .map_err(|e| Error::Database(format!("documents layer read {}: {e}", shard.display())))?;
    let mut out = Vec::new();
    for batch in reader {
        let batch = batch.map_err(|e| {
            Error::Database(format!("documents layer batch {}: {e}", shard.display()))
        })?;
        for i in 0..batch.num_rows() {
            out.push(row_from_batch(&batch, i)?);
        }
    }
    Ok(out)
}

/// Read every row of every shard, in shard then row order.
pub fn read_all(index_dir: impl AsRef<Path>) -> Result<Vec<DocumentRow>> {
    let mut out = Vec::new();
    for shard in shards(index_dir)? {
        out.extend(read_shard(&shard)?);
    }
    Ok(out)
}

/// Visit every row in shard order. A shard's rows are read together (the
/// shard is bounded), then dropped; the corpus is never all in memory. Used
/// by the merge, which needs the published fields, not just the text.
pub fn for_each_row(
    index_dir: impl AsRef<Path>,
    mut visit: impl FnMut(DocumentRow) -> Result<()>,
) -> Result<()> {
    for shard in shards(index_dir)? {
        for row in read_shard(&shard)? {
            visit(row)?;
        }
    }
    Ok(())
}

/// Visit every row's text in shard order, one row group at a time. The
/// callback sees each row's name, text and locators; memory holds one batch,
/// not the corpus (the align verbatim scan reads every text).
pub fn for_each_text(
    index_dir: impl AsRef<Path>,
    mut visit: impl FnMut(Sha256Hash, &str, Option<&str>) -> Result<()>,
) -> Result<()> {
    for shard in shards(index_dir)? {
        let file = File::open(&shard)?;
        let builder = ParquetRecordBatchReaderBuilder::try_new(file).map_err(|e| {
            Error::Database(format!("documents layer open {}: {e}", shard.display()))
        })?;
        check_layout(&shard, builder.metadata().file_metadata())?;
        let mask = ProjectionMask::columns(
            builder.parquet_schema(),
            ["text_sha256", "text", "locators"],
        );
        let reader = builder.with_projection(mask).build().map_err(|e| {
            Error::Database(format!("documents layer read {}: {e}", shard.display()))
        })?;
        for batch in reader {
            let batch = batch.map_err(|e| {
                Error::Database(format!("documents layer batch {}: {e}", shard.display()))
            })?;
            let names = batch
                .column_by_name("text_sha256")
                .and_then(|c| c.as_any().downcast_ref::<StringArray>())
                .ok_or_else(|| Error::Database("documents layer: text_sha256 column".into()))?;
            let texts = batch
                .column_by_name("text")
                .and_then(|c| c.as_any().downcast_ref::<StringArray>())
                .ok_or_else(|| Error::Database("documents layer: text column".into()))?;
            let locators = batch
                .column_by_name("locators")
                .and_then(|c| c.as_any().downcast_ref::<StringArray>())
                .ok_or_else(|| Error::Database("documents layer: locators column".into()))?;
            for i in 0..batch.num_rows() {
                let locators = (!locators.is_null(i)).then(|| locators.value(i));
                visit(parse_name(names.value(i))?, texts.value(i), locators)?;
            }
        }
    }
    Ok(())
}

/// Read the named texts from the layer. A name the layer does not hold is
/// absent from the map; a lookup that points at the wrong row is rebuilt once
/// and retried.
pub fn read_texts(
    index_dir: impl AsRef<Path>,
    names: &[Sha256Hash],
) -> Result<HashMap<Sha256Hash, LayerText>> {
    read_texts_with_bulk_min(index_dir, names, 10_000)
}

pub(crate) fn read_texts_with_bulk_min(
    index_dir: impl AsRef<Path>,
    names: &[Sha256Hash],
    bulk_min: usize,
) -> Result<HashMap<Sha256Hash, LayerText>> {
    let mut remaining: HashSet<Sha256Hash> = names.iter().copied().collect();
    let mut out: HashMap<Sha256Hash, LayerText> = HashMap::new();
    for shard in shards(index_dir)? {
        if remaining.is_empty() {
            break;
        }
        let mut retried = false;
        loop {
            let (rows, found) = read_rows_of(&shard, &remaining, bulk_min)?;
            let found_any = !found.is_empty();
            for (name, text) in found {
                remaining.remove(&name);
                out.insert(name, text);
            }
            if rows.is_empty() || found_any || retried {
                break;
            }
            // The lookup named rows but the selected rows held none of the
            // wanted names: the lookup is stale. Rebuild it once.
            build_lookup(&shard)?;
            retried = true;
        }
    }
    Ok(out)
}

fn read_rows_of(
    shard: &Path,
    remaining: &HashSet<Sha256Hash>,
    bulk_min: usize,
) -> Result<(Vec<u32>, HashMap<Sha256Hash, LayerText>)> {
    let mut lookup = match Lookup::open(&lookup_path(shard))? {
        Some(l) => l,
        None => {
            build_lookup(shard)?;
            Lookup::open(&lookup_path(shard))?.ok_or_else(|| {
                Error::Database(format!(
                    "documents layer {}: lookup could not be built",
                    shard.display()
                ))
            })?
        }
    };
    let mut rows: Vec<u32> = Vec::new();
    if remaining.len() >= bulk_min {
        rows = lookup.find_many(remaining)?;
    } else {
        for name in remaining {
            if let Some(row) = lookup.find(name)? {
                rows.push(row);
            }
        }
    }
    rows.sort_unstable();
    rows.dedup();
    if rows.is_empty() {
        return Ok((rows, HashMap::new()));
    }
    let file = File::open(shard)?;
    let builder = ParquetRecordBatchReaderBuilder::try_new(file)
        .map_err(|e| Error::Database(format!("documents layer open {}: {e}", shard.display())))?;
    check_layout(shard, builder.metadata().file_metadata())?;
    let total = builder.metadata().file_metadata().num_rows() as usize;
    // A lookup can only point inside its shard; a row past the end is a
    // corrupt cache, refused by the selection (never a panic).
    rows.retain(|r| (*r as usize) < total);
    if rows.is_empty() {
        return Ok((rows, HashMap::new()));
    }
    let selection = RowSelection::from_consecutive_ranges(
        rows.iter().map(|r| *r as usize..*r as usize + 1),
        total,
    );
    let mask = ProjectionMask::columns(
        builder.parquet_schema(),
        ["text_sha256", "text", "locators"],
    );
    let reader = builder
        .with_projection(mask)
        .with_row_selection(selection)
        .build()
        .map_err(|e| Error::Database(format!("documents layer read {}: {e}", shard.display())))?;
    let mut found = HashMap::new();
    for batch in reader {
        let batch = batch.map_err(|e| {
            Error::Database(format!("documents layer batch {}: {e}", shard.display()))
        })?;
        let names = batch
            .column_by_name("text_sha256")
            .and_then(|c| c.as_any().downcast_ref::<StringArray>())
            .ok_or_else(|| Error::Database("documents layer: text_sha256 column".into()))?;
        let texts = batch
            .column_by_name("text")
            .and_then(|c| c.as_any().downcast_ref::<StringArray>())
            .ok_or_else(|| Error::Database("documents layer: text column".into()))?;
        let locators = batch
            .column_by_name("locators")
            .and_then(|c| c.as_any().downcast_ref::<StringArray>())
            .ok_or_else(|| Error::Database("documents layer: locators column".into()))?;
        for i in 0..batch.num_rows() {
            let name = parse_name(names.value(i))?;
            if !remaining.contains(&name) {
                continue;
            }
            found.entry(name).or_insert_with(|| LayerText {
                text: texts.value(i).to_string(),
                locators: (!locators.is_null(i)).then(|| locators.value(i).to_string()),
            });
        }
    }
    Ok((rows, found))
}

fn row_from_batch(batch: &RecordBatch, i: usize) -> Result<DocumentRow> {
    let text = |name: &str| -> Result<&StringArray> {
        batch
            .column_by_name(name)
            .and_then(|c| c.as_any().downcast_ref::<StringArray>())
            .ok_or_else(|| Error::Database(format!("documents layer: {name} column")))
    };
    let ordinal = batch
        .column_by_name("ordinal")
        .and_then(|c| c.as_any().downcast_ref::<Int64Array>())
        .ok_or_else(|| Error::Database("documents layer: ordinal column".into()))?;
    let optional = |name: &str| -> Result<Option<String>> {
        let col = text(name)?;
        Ok((!col.is_null(i)).then(|| col.value(i).to_string()))
    };
    Ok(DocumentRow {
        doc_id: text("doc_id")?.value(i).to_string(),
        text_sha256: parse_name(text("text_sha256")?.value(i))?,
        title: optional("title")?,
        url: optional("url")?,
        text: text("text")?.value(i).to_string(),
        extractor: text("extractor")?.value(i).to_string(),
        source_sha256: match optional("source_sha256")? {
            Some(s) => Some(parse_name(&s)?),
            None => None,
        },
        custody: optional("custody")?,
        metadata: optional("metadata")?,
        locators: optional("locators")?,
        ordinal: ordinal.value(i) as u32,
    })
}

fn parse_name(s: &str) -> Result<Sha256Hash> {
    Sha256Hash::from_hex(s)
        .ok_or_else(|| Error::Database(format!("documents layer: {s:?} is not a sha256 name")))
}

/// The writer for one index's documents layer.
pub struct DocumentsLayerWriter {
    dir: PathBuf,
    corpus_id: String,
    recipe_sha256: Option<String>,
    next_shard: u32,
    pending: Vec<DocumentRow>,
}

impl DocumentsLayerWriter {
    /// Open (or begin) the layer for `index_dir`. Existing shards are counted
    /// so a resumed build appends rather than overwrites.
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
            corpus_id: read_corpus_id(index_dir)?,
            recipe_sha256: Corpus::recipe_sha256_in(index_dir),
            next_shard,
            pending: Vec::new(),
        })
    }

    /// Buffer rows; [`flush`](Self::flush) writes them as a shard.
    pub fn append(&mut self, rows: impl IntoIterator<Item = DocumentRow>) {
        self.pending.extend(rows);
    }

    pub fn pending_rows(&self) -> usize {
        self.pending.len()
    }

    /// Write every buffered row as one or more shards. Returns the rows
    /// written.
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

    /// Fill a pending row's absent published fields from the row it replaces.
    /// A delta fetches content, not a title, url or custody; losing a known
    /// custody would make a public document unpublishable after one edit.
    pub fn backfill_from(&mut self, removed: &[DocumentRow]) {
        for pending in &mut self.pending {
            let Some(old) = removed.iter().find(|r| r.doc_id == pending.doc_id) else {
                continue;
            };
            if pending.title.is_none() {
                pending.title = old.title.clone();
            }
            if pending.url.is_none() {
                pending.url = old.url.clone();
            }
            if pending.custody.is_none() {
                pending.custody = old.custody.clone();
            }
        }
    }

    /// Remove every row of `doc_id`, rewriting only the shards that hold it.
    /// Returns the removed rows so the caller can keep their title, url and
    /// custody when a delta has no fresher values.
    pub fn remove_documents(&mut self, doc_id: &str) -> Result<Vec<DocumentRow>> {
        self.remove_documents_of(&std::collections::HashSet::from([doc_id.to_string()]))
    }

    /// [`remove_documents`](Self::remove_documents) for many documents in one
    /// pass over the shards, so a delta of N documents reads each shard once,
    /// not N times (2026-11-28: one pass per document, each flush adding a
    /// shard, made a 3,000-document update quadratic).
    pub fn remove_documents_of(
        &mut self,
        doc_ids: &std::collections::HashSet<String>,
    ) -> Result<Vec<DocumentRow>> {
        let mut removed = Vec::new();
        if doc_ids.is_empty() {
            return Ok(removed);
        }
        for shard in layer_shards(&self.dir)? {
            if !shard_has_any_doc(&shard, doc_ids)? {
                continue;
            }
            let rows = read_shard(&shard)?;
            let (keep, gone): (Vec<DocumentRow>, Vec<DocumentRow>) =
                rows.into_iter().partition(|r| !doc_ids.contains(&r.doc_id));
            removed.extend(gone);
            if !keep.is_empty() {
                let next = self.next_shard;
                self.next_shard += 1;
                write_shard(
                    &self.dir,
                    next,
                    &keep,
                    &self.corpus_id,
                    self.recipe_sha256.as_deref(),
                )?;
            }
            std::fs::remove_file(&shard)?;
            let _ = std::fs::remove_file(lookup_path(&shard));
        }
        Ok(removed)
    }
}

/// Whether one shard holds any of `doc_ids`, read from the `doc_id` column
/// alone so a delta does not decode every shard's text.
fn shard_has_any_doc(shard: &Path, doc_ids: &std::collections::HashSet<String>) -> Result<bool> {
    let file = File::open(shard)?;
    let builder = ParquetRecordBatchReaderBuilder::try_new(file)
        .map_err(|e| Error::Database(format!("documents layer open {}: {e}", shard.display())))?;
    check_layout(shard, builder.metadata().file_metadata())?;
    let mask = ProjectionMask::columns(builder.parquet_schema(), ["doc_id"]);
    let reader = builder
        .with_projection(mask)
        .build()
        .map_err(|e| Error::Database(format!("documents layer read {}: {e}", shard.display())))?;
    for batch in reader {
        let batch = batch.map_err(|e| {
            Error::Database(format!("documents layer batch {}: {e}", shard.display()))
        })?;
        let ids = batch
            .column_by_name("doc_id")
            .and_then(|c| c.as_any().downcast_ref::<StringArray>())
            .ok_or_else(|| Error::Database("documents layer: doc_id column".into()))?;
        if (0..batch.num_rows()).any(|i| doc_ids.contains(ids.value(i))) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn read_corpus_id(index_dir: &Path) -> Result<String> {
    let meta = super::read_meta(index_dir)?;
    Ok(meta.corpus_id)
}

/// The directory of a corpus's prior revisions: the texts a refresh replaced,
/// kept so a citation to one still opens by its name (demo/revisions.sh). It
/// holds a documents layer of its own, `revisions/documents/part-*.parquet`,
/// in the current layer's format. A read consults it only for a name the
/// current record table does not hold, so the current documents, the records,
/// the digest and search see only the current revision. No chunk, vector or
/// search index is kept for a revision: those are derived, and rebuilt only
/// for what is current.
pub const REVISIONS_DIRNAME: &str = "revisions";

/// `index_dir`'s revisions directory (it holds a `documents` layer).
pub fn revisions_dir(index_dir: impl AsRef<Path>) -> PathBuf {
    index_dir.as_ref().join(REVISIONS_DIRNAME)
}

/// Carry into `new`'s revisions every record of `old` that `new` no longer
/// holds, from both the old current layer and revisions. The key includes the
/// metadata fingerprint so unchanged text can retain distinct revisions.
/// A row keeps every field it had, its
/// custody included. Returns the rows written. `new` must carry its meta,
/// whose corpus id stamps the shards.
///
/// A corpus built before the documents layer (texts in `texts/` only) has no
/// rows here, and so keeps nothing; the caller reports the count.
pub fn retain_revisions(old: &Path, new: &Path) -> Result<usize> {
    let new_revisions = revisions_dir(new);
    let key = |r: &DocumentRow| {
        (
            r.doc_id.clone(),
            r.ordinal,
            r.text_sha256,
            super::history::record_sha256(r.metadata.as_deref()),
        )
    };
    let mut seen = HashSet::new();
    for root in [new, new_revisions.as_path()] {
        for_each_row(root, |row| {
            seen.insert(key(&row));
            Ok(())
        })?;
    }
    let mut keep = Vec::new();
    let mut visit = |row: DocumentRow| {
        if seen.insert(key(&row)) {
            keep.push(row);
        }
        Ok(())
    };
    for_each_row(old, &mut visit)?;
    for_each_row(revisions_dir(old), &mut visit)?;
    if keep.is_empty() {
        return Ok(0);
    }
    let dir = layer_dir(&new_revisions);
    let next = layer_shards(&dir)?
        .iter()
        .filter_map(|p| {
            p.file_stem()
                .and_then(|s| s.to_str())
                .and_then(|s| s.strip_prefix("part-"))
                .and_then(|s| s.parse::<u32>().ok())
        })
        .max()
        .map_or(0, |n| n + 1);
    write_shards(
        &dir,
        next,
        &keep,
        &read_corpus_id(new)?,
        Corpus::recipe_sha256_in(new).as_deref(),
    )?;
    Ok(keep.len())
}

/// Keep, in `index_dir`'s own revisions, the current rows of the documents
/// `doc_ids`, before an update in place replaces or deletes them (the delta
/// path; [`retain_revisions`] is the same for a refresh, which builds a new
/// index beside the old). A row already kept, by the same key, is not kept
/// twice. Returns the rows kept.
pub fn retain_departing(index_dir: &Path, doc_ids: &[String]) -> Result<usize> {
    if doc_ids.is_empty() {
        return Ok(0);
    }
    let leaving: HashSet<&str> = doc_ids.iter().map(String::as_str).collect();
    let revisions = revisions_dir(index_dir);
    let key = |r: &DocumentRow| {
        (
            r.doc_id.clone(),
            r.ordinal,
            r.text_sha256,
            super::history::record_sha256(r.metadata.as_deref()),
        )
    };
    let mut seen = HashSet::new();
    for_each_row(&revisions, |row| {
        seen.insert(key(&row));
        Ok(())
    })?;
    let mut keep = Vec::new();
    for_each_row(index_dir, |row| {
        if leaving.contains(row.doc_id.as_str()) && seen.insert(key(&row)) {
            keep.push(row);
        }
        Ok(())
    })?;
    if keep.is_empty() {
        return Ok(0);
    }
    let dir = layer_dir(&revisions);
    let next = layer_shards(&dir)?
        .iter()
        .filter_map(|p| {
            p.file_stem()
                .and_then(|s| s.to_str())
                .and_then(|s| s.strip_prefix("part-"))
                .and_then(|s| s.parse::<u32>().ok())
        })
        .max()
        .map_or(0, |n| n + 1);
    write_shards(
        &dir,
        next,
        &keep,
        &read_corpus_id(index_dir)?,
        Corpus::recipe_sha256_in(index_dir).as_deref(),
    )?;
    Ok(keep.len())
}

/// The rows of `index_dir`'s revisions whose text is one of `names`.
pub fn revision_rows(
    index_dir: impl AsRef<Path>,
    names: &HashSet<Sha256Hash>,
) -> Result<Vec<DocumentRow>> {
    let mut out = Vec::new();
    if names.is_empty() {
        return Ok(out);
    }
    for_each_row(revisions_dir(index_dir), |row| {
        if names.contains(&row.text_sha256) {
            out.push(row);
        }
        Ok(())
    })?;
    Ok(out)
}

/// A document's custody from its metadata JSON: the `custody` string when the
/// metadata is an object that carries one, else `None` (never defaulted).
pub fn custody_of_metadata(metadata: Option<&str>) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(metadata?).ok()?;
    value
        .get("custody")
        .and_then(|v| v.as_str())
        .map(str::to_string)
}
