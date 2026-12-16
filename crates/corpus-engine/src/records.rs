// SPDX-License-Identifier: AGPL-3.0-or-later
//! `[records]`: typed rows beside the documents layer (operator Addition,
//! 2026-11-07, third batch; docs/OPEN_LAYERS.md §10.1). An SEC fact was a
//! sentence a search could find and no one could sum: its value was text in
//! a sentence and a string in its metadata. A recipe's `[records]` names
//! typed columns read from each stored document's metadata; the documents
//! build writes them, one row per document keyed by `doc_id`, to
//! `records/records.parquet` in the partition, and [`query`] filters, groups
//! and sums them (`ceek-enrich records`).
//!
//! Upstream's `tabular_atoms` (commonwealth-ai, cut here) put such columns on
//! atlas `Entity` atoms, read from a JSON page; that needs the atoms layer,
//! which is not lifted, and reads no parquet. This is the leanest typed
//! store that does the job instead: one Parquet file, four types.
//!
//! A value is read from its metadata field (a dotted path), through
//! `pattern`'s first capture group when one is given. Absent or null is a
//! null cell; present and not readable as its type is a null cell too, and
//! counted by column, so the build says how many it could not read (never a
//! zero or a guess, AGENTS.md rule 8).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow::array::{
    Array, ArrayRef, Date32Array, Date32Builder, Float64Array, Float64Builder, Int64Array,
    Int64Builder, RecordBatch, StringArray, StringBuilder,
};
use arrow::datatypes::{DataType, Field, Schema};
use serde_json::Value;

use crate::error::{Error, Result};
use crate::recipe::{RecordColumn, RecordTable, RecordType, RecordsConfig};

/// Where the records sit in a partition.
pub fn records_path(partition: &Path) -> PathBuf {
    partition.join("records").join("records.parquet")
}

/// A column's reader, its pattern compiled.
struct Reader<'c> {
    column: &'c RecordColumn,
    pattern: Option<regex::Regex>,
}

/// The refusal of a `[records]` block that cannot be built: no column, a
/// name used twice or named `doc_id`, a pattern that does not compile or has
/// no capture group.
pub fn check(config: &RecordsConfig) -> Result<()> {
    readers(config).map(|_| ())
}

fn readers(config: &RecordsConfig) -> Result<Vec<Reader<'_>>> {
    if config.columns.is_empty() && config.tables.is_empty() {
        return Err(Error::Recipe(
            "[records]: names no [[records.column]] and no [[records.table]]".into(),
        ));
    }
    tables_check(config)?;
    readers_of(&config.columns, "[records]")
}

/// The readers of one list of columns, `at` naming its block.
fn readers_of<'c>(columns: &'c [RecordColumn], at: &str) -> Result<Vec<Reader<'c>>> {
    let bad = |why: String| Error::Recipe(format!("{at}: {why}"));
    let mut seen = std::collections::BTreeSet::new();
    columns
        .iter()
        .map(|c| {
            if c.name == "doc_id" || !seen.insert(c.name.as_str()) {
                return Err(bad(format!(
                    "column `{}` is named twice, or `doc_id`, which every row has",
                    c.name
                )));
            }
            let pattern = match &c.pattern {
                None => None,
                Some(p) => {
                    let re = regex::Regex::new(p)
                        .map_err(|e| bad(format!("column `{}`: pattern {p:?}: {e}", c.name)))?;
                    if re.captures_len() < 2 {
                        return Err(bad(format!(
                            "column `{}`: pattern {p:?} has no capture group; its first group \
                             is the value",
                            c.name
                        )));
                    }
                    Some(re)
                }
            };
            Ok(Reader { column: c, pattern })
        })
        .collect()
}

/// What a build wrote.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RecordsReport {
    pub rows: u64,
    /// By column: values read, absent or null, present and not readable.
    pub columns: Vec<(String, u64, u64, u64)>,
}

impl RecordsReport {
    /// The lines an install prints.
    pub fn lines(&self) -> Vec<String> {
        let mut out = vec![format!("records: {} typed rows", self.rows)];
        for (name, read, absent, unreadable) in &self.columns {
            let mut line = format!("  {name}: {read} read, {absent} absent");
            if *unreadable > 0 {
                line.push_str(&format!(
                    ", {unreadable} present and not readable as its type"
                ));
            }
            out.push(line);
        }
        out
    }
}

#[derive(Clone)]
enum Cell {
    Str(String),
    Int(i64),
    Float(f64),
    Date(i32),
}

/// A value's text: a string as itself, a number or boolean as JSON spells it.
fn text_of(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

const EPOCH_DAYS_CE: i32 = 719_163;

fn read_cell(reader: &Reader<'_>, value: &Value) -> Option<Cell> {
    let raw = match &reader.pattern {
        None => value.clone(),
        Some(re) => {
            let t = text_of(value)?;
            Value::String(re.captures(&t)?.get(1)?.as_str().to_string())
        }
    };
    match reader.column.kind {
        RecordType::String => text_of(&raw).map(Cell::Str),
        RecordType::Int => match &raw {
            Value::Number(n) => n.as_i64().map(Cell::Int),
            Value::String(s) => s.trim().parse().ok().map(Cell::Int),
            _ => None,
        },
        RecordType::Float => match &raw {
            Value::Number(n) => n.as_f64().map(Cell::Float),
            Value::String(s) => s
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|f| f.is_finite())
                .map(Cell::Float),
            _ => None,
        },
        RecordType::Date => {
            use chrono::Datelike;
            let s = raw.as_str()?;
            let d = chrono::NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d").ok()?;
            Some(Cell::Date(d.num_days_from_ce() - EPOCH_DAYS_CE))
        }
    }
}

/// The builders of one table's columns and its writer: rows are appended
/// and written in batches of [`BATCH_ROWS`], so a table of 122M rows is never
/// held whole.
struct Sink<'c> {
    readers: Vec<Reader<'c>>,
    ids: Option<StringBuilder>,
    builders: Vec<B>,
    counts: Vec<(u64, u64, u64)>,
    pending: usize,
    rows: u64,
    schema: Arc<Schema>,
    writer: parquet::arrow::ArrowWriter<std::fs::File>,
    part: PathBuf,
    path: PathBuf,
}

enum B {
    S(StringBuilder),
    I(Int64Builder),
    F(Float64Builder),
    D(Date32Builder),
}

const BATCH_ROWS: usize = 65_536;

impl<'c> Sink<'c> {
    /// A sink writing `path`; with `doc_id`, each row starts with its
    /// document's id (the documents' own records).
    fn open(path: PathBuf, readers: Vec<Reader<'c>>, doc_id: bool) -> Result<Self> {
        let mut fields = Vec::new();
        if doc_id {
            fields.push(Field::new("doc_id", DataType::Utf8, false));
        }
        for r in &readers {
            let t = match r.column.kind {
                RecordType::String => DataType::Utf8,
                RecordType::Int => DataType::Int64,
                RecordType::Float => DataType::Float64,
                RecordType::Date => DataType::Date32,
            };
            fields.push(Field::new(&r.column.name, t, true));
        }
        let schema = Arc::new(Schema::new(fields));
        std::fs::create_dir_all(path.parent().unwrap_or(Path::new("."))).map_err(Error::Io)?;
        let part = path.with_extension("parquet.part");
        let file = std::fs::File::create(&part).map_err(Error::Io)?;
        // Snappy: small enough for 122M facts, and pure Rust (fourth batch).
        let props = parquet::file::properties::WriterProperties::builder()
            .set_compression(parquet::basic::Compression::SNAPPY)
            .build();
        let writer = parquet::arrow::ArrowWriter::try_new(file, schema.clone(), Some(props))
            .map_err(|e| Error::Extraction(format!("records: {e}")))?;
        let n = readers.len();
        let mut sink = Self {
            readers,
            ids: doc_id.then(StringBuilder::new),
            builders: Vec::new(),
            counts: vec![(0, 0, 0); n],
            pending: 0,
            rows: 0,
            schema,
            writer,
            part,
            path,
        };
        sink.builders = sink.fresh();
        Ok(sink)
    }

    fn fresh(&self) -> Vec<B> {
        self.readers
            .iter()
            .map(|r| match r.column.kind {
                RecordType::String => B::S(StringBuilder::new()),
                RecordType::Int => B::I(Int64Builder::new()),
                RecordType::Float => B::F(Float64Builder::new()),
                RecordType::Date => B::D(Date32Builder::new()),
            })
            .collect()
    }

    /// Column `i` of the row: absent (`None`), or read (`Some(Some(cell))`),
    /// or present and not readable (`Some(None)`).
    fn put(&mut self, i: usize, read: Option<Option<Cell>>) {
        let cell = match read {
            None => {
                self.counts[i].1 += 1;
                None
            }
            Some(Some(c)) => {
                self.counts[i].0 += 1;
                Some(c)
            }
            Some(None) => {
                self.counts[i].2 += 1;
                None
            }
        };
        match (&mut self.builders[i], cell) {
            (B::S(b), Some(Cell::Str(s))) => b.append_value(s),
            (B::I(b), Some(Cell::Int(n))) => b.append_value(n),
            (B::F(b), Some(Cell::Float(f))) => b.append_value(f),
            (B::D(b), Some(Cell::Date(d))) => b.append_value(d),
            (B::S(b), _) => b.append_null(),
            (B::I(b), _) => b.append_null(),
            (B::F(b), _) => b.append_null(),
            (B::D(b), _) => b.append_null(),
        }
    }

    fn end_row(&mut self, doc_id: Option<&str>) -> Result<()> {
        if let (Some(ids), Some(id)) = (&mut self.ids, doc_id) {
            ids.append_value(id);
        }
        self.pending += 1;
        self.rows += 1;
        if self.pending >= BATCH_ROWS {
            self.flush()?;
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<()> {
        if self.pending == 0 {
            return Ok(());
        }
        let mut arrays: Vec<ArrayRef> = Vec::new();
        if let Some(ids) = &mut self.ids {
            arrays.push(Arc::new(ids.finish()));
        }
        let fresh = self.fresh();
        let builders = std::mem::replace(&mut self.builders, fresh);
        for builder in builders {
            arrays.push(match builder {
                B::S(mut b) => Arc::new(b.finish()),
                B::I(mut b) => Arc::new(b.finish()),
                B::F(mut b) => Arc::new(b.finish()),
                B::D(mut b) => Arc::new(b.finish()),
            });
        }
        let batch = RecordBatch::try_new(self.schema.clone(), arrays)
            .map_err(|e| Error::Extraction(format!("records: {e}")))?;
        self.writer
            .write(&batch)
            .map_err(|e| Error::Extraction(format!("records: {e}")))?;
        self.pending = 0;
        Ok(())
    }

    fn finish(mut self) -> Result<RecordsReport> {
        self.flush()?;
        self.writer
            .close()
            .map_err(|e| Error::Extraction(format!("records: {e}")))?;
        std::fs::rename(&self.part, &self.path).map_err(Error::Io)?;
        Ok(RecordsReport {
            rows: self.rows,
            columns: self
                .readers
                .iter()
                .zip(self.counts)
                .map(|(r, (a, b, c))| (r.column.name.clone(), a, b, c))
                .collect(),
        })
    }
}

/// Build the records of the documents layer in `partition`. With no
/// `[[records.column]]` (a block of tables only) nothing is written.
pub fn build(partition: &Path, config: &RecordsConfig) -> Result<RecordsReport> {
    let readers = readers(config)?;
    if readers.is_empty() {
        return Ok(RecordsReport::default());
    }
    let mut sink = Sink::open(records_path(partition), readers, true)?;
    corpus_index::index::for_each_document_row(partition, |row| {
        let meta: Value = row
            .metadata
            .as_deref()
            .and_then(|m| serde_json::from_str(m).ok())
            .unwrap_or(Value::Null);
        for i in 0..sink.readers.len() {
            let reader = &sink.readers[i];
            let value = crate::extractors::join::dotted(&meta, &reader.column.from)
                .filter(|v| !v.is_null());
            let read = value.map(|v| read_cell(reader, v));
            sink.put(i, read);
        }
        sink.end_row(Some(&row.doc_id))
    })?;
    sink.finish()
}

// ── Tables (operator Addition, 2026-11-07, fourth batch) ─────────────────

/// Where table `name` sits in a partition.
pub fn table_path(partition: &Path, name: &str) -> PathBuf {
    partition.join("records").join(format!("{name}.parquet"))
}

/// The refusals of the tables that need no file: a bad or repeated name,
/// not one of `path` and `url`, a malformed pin, columns that cannot be read.
fn tables_check(config: &RecordsConfig) -> Result<()> {
    let mut seen = std::collections::BTreeSet::new();
    for t in &config.tables {
        let at = format!("[[records.table]] `{}`", t.name);
        let ok_name = !t.name.is_empty()
            && t.name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
        if !ok_name || t.name == "records" {
            return Err(Error::Recipe(format!(
                "{at}: a table's name is letters, digits, `_` and `-`, and not `records`, \
                 which is the documents' own"
            )));
        }
        if !seen.insert(t.name.as_str()) {
            return Err(Error::Recipe(format!("{at}: the table is named twice")));
        }
        if t.path.is_some() == t.url.is_some() {
            return Err(Error::Recipe(format!(
                "{at}: name one of `path` and `url`, the file the table is read from"
            )));
        }
        if let Some(pin) = &t.sha256 {
            crate::pinned::check_form(pin, &at)?;
        }
        let columns = table_columns(t, config);
        if columns.is_empty() {
            return Err(Error::Recipe(format!(
                "{at}: names no [[records.table.column]], and [records] names none to take"
            )));
        }
        readers_of(columns, &at)?;
    }
    Ok(())
}

/// A table's columns: its own, or `[records]`' when it names none.
fn table_columns<'c>(t: &'c RecordTable, config: &'c RecordsConfig) -> &'c [RecordColumn] {
    if t.columns.is_empty() {
        &config.columns
    } else {
        &t.columns
    }
}

fn expand_tilde(p: &str) -> PathBuf {
    match (p.strip_prefix("~/"), std::env::var("HOME")) {
        (Some(rest), Ok(home)) => Path::new(&home).join(rest),
        _ => PathBuf::from(p),
    }
}

/// The checks `validate` makes of each table with a local `path`: the file
/// is there, is the one pinned, and holds every column named (csv and
/// parquet; a jsonl path is read at the build).
pub fn check_tables(config: &RecordsConfig) -> Vec<String> {
    let mut out = Vec::new();
    if tables_check(config).is_err() {
        return out; // `check` names it
    }
    for t in &config.tables {
        let Some(path) = &t.path else { continue };
        let at = format!("[[records.table]] `{}`", t.name);
        let path = expand_tilde(path);
        if !path.is_file() {
            out.push(format!("{at}: {} is not a file", path.display()));
            continue;
        }
        if let Some(pin) = &t.sha256 {
            if let Err(e) = crate::pinned::verify(&path, pin, &at) {
                out.push(e.to_string());
                continue;
            }
        }
        // Read from the zip without unpacking it: validate writes nothing.
        let read = crate::extractors::zip_member::member_header(&path, t.member.as_deref())
            .and_then(|zipped| match zipped {
                Some((name, names)) => {
                    format_of(Path::new(&name))?;
                    missing_columns(&at, &path.join(&name), names, table_columns(t, config))
                }
                None => {
                    let names = source_columns(&path)?;
                    missing_columns(&at, &path, names, table_columns(t, config))
                }
            });
        if let Err(e) = read {
            out.push(e.to_string());
        }
    }
    out
}

/// The format of a table's file, by its extension.
#[derive(Clone, Copy, PartialEq)]
enum Format {
    Csv,
    Parquet,
    Jsonl,
}

fn format_of(file: &Path) -> Result<Format> {
    match file
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .as_deref()
    {
        Some("csv") => Ok(Format::Csv),
        Some("parquet") => Ok(Format::Parquet),
        Some("jsonl") | Some("ndjson") => Ok(Format::Jsonl),
        _ => Err(Error::Recipe(format!(
            "{}: a records table reads a .csv, .parquet or .jsonl file, or a zip of one",
            file.display()
        ))),
    }
}

/// The column names of a csv or parquet file; `None` for jsonl, whose
/// records name their own.
fn source_columns(file: &Path) -> Result<Option<Vec<String>>> {
    match format_of(file)? {
        Format::Csv => {
            let mut r = csv::Reader::from_path(file)
                .map_err(|e| Error::Extraction(format!("{}: {e}", file.display())))?;
            let headers = r
                .headers()
                .map_err(|e| Error::Extraction(format!("{}: {e}", file.display())))?;
            Ok(Some(headers.iter().map(String::from).collect()))
        }
        Format::Parquet => {
            let f = std::fs::File::open(file).map_err(Error::Io)?;
            let b = parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder::try_new(f)
                .map_err(|e| Error::Extraction(format!("{}: {e}", file.display())))?;
            Ok(Some(
                b.schema()
                    .fields()
                    .iter()
                    .map(|f| f.name().clone())
                    .collect(),
            ))
        }
        Format::Jsonl => Ok(None),
    }
}

fn missing_columns(
    at: &str,
    file: &Path,
    names: Option<Vec<String>>,
    columns: &[RecordColumn],
) -> Result<()> {
    let Some(names) = names else { return Ok(()) };
    let missing: Vec<&str> = columns
        .iter()
        .map(|c| c.from.as_str())
        .filter(|f| !names.iter().any(|n| n == f))
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    Err(Error::Recipe(format!(
        "{at}: {} has no column {}; it has: {}",
        file.display(),
        missing
            .iter()
            .map(|m| format!("`{m}`"))
            .collect::<Vec<_>>()
            .join(", "),
        names.join(", ")
    )))
}

/// Build every table of `config` into `partition`, a `url` table's file
/// downloaded once into `download_dir/<corpus>-records/`. Each table's
/// report, by name.
pub async fn build_tables(
    partition: &Path,
    config: &RecordsConfig,
    download_dir: &Path,
    corpus_id: &str,
) -> Result<Vec<(String, RecordsReport)>> {
    tables_check(config)?;
    let mut out = Vec::new();
    for t in &config.tables {
        let at = format!("[[records.table]] `{}`", t.name);
        let file = match (&t.path, &t.url) {
            (Some(p), _) => expand_tilde(p),
            (None, Some(url)) => {
                let dir = download_dir.join(format!("{corpus_id}-records"));
                crate::acquirers::bulk_download::BulkDownloader::new(url, true)
                    .download(&dir, &t.name, &None)
                    .await?
            }
            (None, None) => unreachable!("tables_check refuses it"),
        };
        if !file.is_file() {
            return Err(Error::Recipe(format!(
                "{at}: {} is not a file",
                file.display()
            )));
        }
        if let Some(pin) = &t.sha256 {
            crate::pinned::verify(&file, pin, &at)?;
        }
        let file = crate::extractors::zip_member::read_through(&file, t.member.as_deref())?;
        let columns = table_columns(t, config);
        missing_columns(&at, &file, source_columns(&file)?, columns)?;
        let readers = readers_of(columns, &at)?;
        let started = std::time::Instant::now();
        let sink = Sink::open(table_path(partition, &t.name), readers, false)?;
        let report = match format_of(&file)? {
            Format::Csv => table_from_csv(&file, sink)?,
            Format::Parquet => table_from_parquet(&file, sink)?,
            Format::Jsonl => table_from_jsonl(&file, sink)?,
        };
        tracing::info!(
            table = %t.name,
            rows = report.rows,
            secs = started.elapsed().as_secs(),
            "records: table built"
        );
        out.push((t.name.clone(), report));
    }
    Ok(out)
}

/// A table's source value: text, or a number, a boolean or a date as the
/// file typed it.
enum Raw<'a> {
    Text(std::borrow::Cow<'a, str>),
    Int(i64),
    Float(f64),
    Bool(bool),
    /// Days since 1970-01-01.
    Date(i32),
}

impl Raw<'_> {
    fn text(&self) -> String {
        match self {
            Raw::Text(s) => s.to_string(),
            Raw::Int(n) => n.to_string(),
            Raw::Float(f) => f.to_string(),
            Raw::Bool(b) => b.to_string(),
            Raw::Date(d) => iso_date(*d),
        }
    }
}

fn iso_date(days: i32) -> String {
    chrono::NaiveDate::from_num_days_from_ce_opt(days + EPOCH_DAYS_CE)
        .map(|d| d.format("%Y-%m-%d").to_string())
        .unwrap_or_default()
}

/// [`read_cell`] for a table's value, with the last text and its reading
/// kept per column: the SEC files repeat a company's folder name for each
/// of its facts, and the pattern is matched once a run.
fn read_raw(
    reader: &Reader<'_>,
    raw: Raw<'_>,
    last: &mut Option<(String, Option<Cell>)>,
) -> Option<Cell> {
    if let Raw::Text(t) = &raw {
        if let Some((prev, cell)) = last {
            if prev == t.as_ref() {
                return cell.clone();
            }
        }
    }
    let key = match &raw {
        Raw::Text(t) => Some(t.to_string()),
        _ => None,
    };
    let raw = match &reader.pattern {
        None => raw,
        Some(re) => {
            let t = raw.text();
            match re.captures(&t).and_then(|c| c.get(1)) {
                Some(m) => Raw::Text(std::borrow::Cow::Owned(m.as_str().to_string())),
                None => {
                    if let Some(k) = key {
                        *last = Some((k, None));
                    }
                    return None;
                }
            }
        }
    };
    let cell = match reader.column.kind {
        RecordType::String => Some(Cell::Str(raw.text())),
        RecordType::Int => match &raw {
            Raw::Int(n) => Some(Cell::Int(*n)),
            Raw::Text(s) => s.trim().parse().ok().map(Cell::Int),
            _ => None,
        },
        RecordType::Float => match &raw {
            Raw::Int(n) => Some(Cell::Float(*n as f64)),
            Raw::Float(f) if f.is_finite() => Some(Cell::Float(*f)),
            Raw::Text(s) => s
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|f| f.is_finite())
                .map(Cell::Float),
            _ => None,
        },
        RecordType::Date => match &raw {
            Raw::Date(d) => Some(Cell::Date(*d)),
            Raw::Text(s) => {
                use chrono::Datelike;
                chrono::NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d")
                    .ok()
                    .map(|d| Cell::Date(d.num_days_from_ce() - EPOCH_DAYS_CE))
            }
            _ => None,
        },
    };
    if let Some(k) = key {
        *last = Some((k, cell.clone()));
    }
    cell
}

fn table_from_csv(file: &Path, mut sink: Sink<'_>) -> Result<RecordsReport> {
    let mut r = csv::Reader::from_path(file)
        .map_err(|e| Error::Extraction(format!("{}: {e}", file.display())))?;
    let headers = r
        .headers()
        .map_err(|e| Error::Extraction(format!("{}: {e}", file.display())))?
        .clone();
    let at: Vec<usize> = sink
        .readers
        .iter()
        .map(|rd| {
            headers
                .iter()
                .position(|h| h == rd.column.from)
                .unwrap_or(usize::MAX)
        })
        .collect();
    let mut last: Vec<Option<(String, Option<Cell>)>> = vec![None; at.len()];
    let mut record = csv::StringRecord::new();
    while r
        .read_record(&mut record)
        .map_err(|e| Error::Extraction(format!("{}: {e}", file.display())))?
    {
        for (i, &col) in at.iter().enumerate() {
            // An empty cell is absent, as a CSV writes a missing value.
            let read = record.get(col).filter(|v| !v.is_empty()).map(|v| {
                read_raw(
                    &sink.readers[i],
                    Raw::Text(std::borrow::Cow::Borrowed(v)),
                    &mut last[i],
                )
            });
            sink.put(i, read);
        }
        sink.end_row(None)?;
    }
    sink.finish()
}

fn table_from_jsonl(file: &Path, mut sink: Sink<'_>) -> Result<RecordsReport> {
    use std::io::BufRead;
    let f = std::fs::File::open(file).map_err(Error::Io)?;
    for (n, line) in std::io::BufReader::new(f).lines().enumerate() {
        let line = line.map_err(Error::Io)?;
        if line.trim().is_empty() {
            continue;
        }
        let value: Value = serde_json::from_str(&line)
            .map_err(|e| Error::Extraction(format!("{}: line {}: {e}", file.display(), n + 1)))?;
        for i in 0..sink.readers.len() {
            let reader = &sink.readers[i];
            let read = crate::extractors::join::dotted(&value, &reader.column.from)
                .filter(|v| !v.is_null())
                .map(|v| read_cell(reader, v));
            sink.put(i, read);
        }
        sink.end_row(None)?;
    }
    sink.finish()
}

/// One source column of a parquet batch, read row by row as [`Raw`].
fn raw_at(col: &dyn Array, row: usize) -> Option<std::result::Result<Raw<'_>, ()>> {
    use arrow::array::{AsArray, BooleanArray, Decimal128Array, Float32Array, LargeStringArray};
    use arrow::datatypes::{
        Int16Type, Int32Type, Int8Type, UInt16Type, UInt32Type, UInt64Type, UInt8Type,
    };
    // A column of no type is all null (arrow's NullArray reports no null
    // bitmap, so `is_null` alone would call its rows present).
    if col.is_null(row) || matches!(col.data_type(), DataType::Null) {
        return None;
    }
    let any = col.as_any();
    Some(Ok(match col.data_type() {
        DataType::Utf8 => Raw::Text(any.downcast_ref::<StringArray>()?.value(row).into()),
        DataType::LargeUtf8 => Raw::Text(any.downcast_ref::<LargeStringArray>()?.value(row).into()),
        DataType::Utf8View => Raw::Text(col.as_string_view().value(row).into()),
        DataType::Int64 => Raw::Int(any.downcast_ref::<Int64Array>()?.value(row)),
        DataType::Int32 => Raw::Int(col.as_primitive::<Int32Type>().value(row) as i64),
        DataType::Int16 => Raw::Int(col.as_primitive::<Int16Type>().value(row) as i64),
        DataType::Int8 => Raw::Int(col.as_primitive::<Int8Type>().value(row) as i64),
        DataType::UInt32 => Raw::Int(col.as_primitive::<UInt32Type>().value(row) as i64),
        DataType::UInt16 => Raw::Int(col.as_primitive::<UInt16Type>().value(row) as i64),
        DataType::UInt8 => Raw::Int(col.as_primitive::<UInt8Type>().value(row) as i64),
        DataType::UInt64 => match i64::try_from(col.as_primitive::<UInt64Type>().value(row)) {
            Ok(n) => Raw::Int(n),
            Err(_) => return Some(Err(())),
        },
        DataType::Float64 => Raw::Float(any.downcast_ref::<Float64Array>()?.value(row)),
        DataType::Float32 => Raw::Float(any.downcast_ref::<Float32Array>()?.value(row) as f64),
        DataType::Decimal128(_, scale) => {
            let v = any.downcast_ref::<Decimal128Array>()?.value(row);
            Raw::Float(v as f64 / 10f64.powi(*scale as i32))
        }
        DataType::Boolean => Raw::Bool(any.downcast_ref::<BooleanArray>()?.value(row)),
        DataType::Date32 => Raw::Date(any.downcast_ref::<Date32Array>()?.value(row)),
        _ => return Some(Err(())),
    }))
}

fn table_from_parquet(file: &Path, mut sink: Sink<'_>) -> Result<RecordsReport> {
    let f = std::fs::File::open(file).map_err(Error::Io)?;
    let builder = parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder::try_new(f)
        .map_err(|e| Error::Extraction(format!("{}: {e}", file.display())))?;
    // Only the columns named are read (the SEC files' long descriptions are not).
    let names: Vec<String> = builder
        .schema()
        .fields()
        .iter()
        .map(|f| f.name().clone())
        .collect();
    let wanted: Vec<usize> = sink
        .readers
        .iter()
        .filter_map(|r| names.iter().position(|n| *n == r.column.from))
        .collect();
    let mask = parquet::arrow::ProjectionMask::roots(builder.parquet_schema(), wanted);
    let reader = builder
        .with_projection(mask)
        .with_batch_size(BATCH_ROWS)
        .build()
        .map_err(|e| Error::Extraction(format!("{}: {e}", file.display())))?;
    let mut last: Vec<Option<(String, Option<Cell>)>> = vec![None; sink.readers.len()];
    for batch in reader {
        let batch = batch.map_err(|e| Error::Extraction(format!("{}: {e}", file.display())))?;
        let cols: Vec<ArrayRef> = sink
            .readers
            .iter()
            .map(|r| {
                batch
                    .column_by_name(&r.column.from)
                    .cloned()
                    .ok_or_else(|| {
                        Error::Extraction(format!(
                            "{}: no column `{}`",
                            file.display(),
                            r.column.from
                        ))
                    })
            })
            .collect::<Result<_>>()?;
        for row in 0..batch.num_rows() {
            for (i, col) in cols.iter().enumerate() {
                let read = raw_at(col.as_ref(), row).map(|raw| {
                    raw.ok()
                        .and_then(|raw| read_raw(&sink.readers[i], raw, &mut last[i]))
                });
                sink.put(i, read);
            }
            sink.end_row(None)?;
        }
    }
    sink.finish()
}

/// One row of a table file read as text: column → its value as the file
/// spells it, a number, boolean or date as its text. A cell that is empty
/// (csv), null or absent is no entry: the row does not hold it.
pub type TextRow = BTreeMap<String, String>;

/// Every row of a .csv, .jsonl or .parquet file as [`TextRow`]s, in file
/// order, for a reader that needs no typed columns (the atlas's table
/// sources, `resolution_tables`). A jsonl row's top-level keys are its
/// columns; a nested value is its JSON text. A parquet column of a type
/// [`raw_at`] cannot read is refused, naming it, never read as absent.
pub fn rows_of(file: &Path) -> Result<Vec<TextRow>> {
    let at = |e: &dyn std::fmt::Display| Error::Extraction(format!("{}: {e}", file.display()));
    let mut out = Vec::new();
    match format_of(file)? {
        Format::Csv => {
            let mut r = csv::Reader::from_path(file).map_err(|e| at(&e))?;
            let headers = r.headers().map_err(|e| at(&e))?.clone();
            for record in r.records() {
                let record = record.map_err(|e| at(&e))?;
                out.push(
                    headers
                        .iter()
                        .zip(record.iter())
                        .filter(|(_, v)| !v.is_empty())
                        .map(|(h, v)| (h.to_string(), v.to_string()))
                        .collect(),
                );
            }
        }
        Format::Jsonl => {
            use std::io::BufRead;
            let f = std::fs::File::open(file).map_err(Error::Io)?;
            for (n, line) in std::io::BufReader::new(f).lines().enumerate() {
                let line = line.map_err(Error::Io)?;
                if line.trim().is_empty() {
                    continue;
                }
                let value: Value =
                    serde_json::from_str(&line).map_err(|e| at(&format!("line {}: {e}", n + 1)))?;
                let Value::Object(map) = value else {
                    return Err(at(&format!("line {}: a row is a JSON object", n + 1)));
                };
                out.push(
                    map.into_iter()
                        .filter(|(_, v)| !v.is_null())
                        .map(|(k, v)| match v {
                            Value::String(s) => (k, s),
                            other => (k, other.to_string()),
                        })
                        .collect(),
                );
            }
        }
        Format::Parquet => {
            let f = std::fs::File::open(file).map_err(Error::Io)?;
            let reader = parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder::try_new(f)
                .map_err(|e| at(&e))?
                .with_batch_size(BATCH_ROWS)
                .build()
                .map_err(|e| at(&e))?;
            for batch in reader {
                let batch = batch.map_err(|e| at(&e))?;
                let schema = batch.schema();
                for row in 0..batch.num_rows() {
                    let mut cells = TextRow::new();
                    for (field, col) in schema.fields().iter().zip(batch.columns()) {
                        match raw_at(col.as_ref(), row) {
                            None => {}
                            Some(Ok(raw)) => {
                                cells.insert(field.name().clone(), raw.text());
                            }
                            Some(Err(())) => {
                                return Err(at(&format!(
                                    "column `{}` is of a type a table cannot read ({})",
                                    field.name(),
                                    col.data_type()
                                )))
                            }
                        }
                    }
                    out.push(cells);
                }
            }
        }
    }
    Ok(out)
}

/// A test on one column: equal to a value as its column spells it, or at
/// least / at most one (numbers by value, dates and text in order).
#[derive(Debug, Clone, PartialEq)]
pub enum Test {
    Equals(String, String),
    AtLeast(String, String),
    AtMost(String, String),
}

/// What [`query`] asks: the tests every row passes, and an optional group
/// with a sum.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Query {
    pub tests: Vec<Test>,
    pub group_by: Option<String>,
    pub sum: Option<String>,
}

/// One column's cell, as [`query`] reads it.
#[derive(Debug, Clone, PartialEq)]
pub enum Typed {
    Null,
    Str(String),
    Int(i64),
    Float(f64),
    /// ISO date.
    Date(String),
}

impl Typed {
    fn number(&self) -> Option<f64> {
        match self {
            Typed::Int(n) => Some(*n as f64),
            Typed::Float(f) => Some(*f),
            _ => None,
        }
    }

    /// The cell as text: what a test's value is compared with, and printed.
    pub fn spelled(&self) -> String {
        match self {
            Typed::Null => String::new(),
            Typed::Str(s) | Typed::Date(s) => s.clone(),
            Typed::Int(n) => n.to_string(),
            Typed::Float(f) => f.to_string(),
        }
    }
}

/// What [`query`] answers: the matching rows, or with a group one row per
/// group (`key`, `rows`, and `sum` when asked).
#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Typed>>,
}

/// One cell of a records batch, as [`query`] reads it.
fn typed_at(col: &dyn Array, r: usize) -> Typed {
    if col.is_null(r) {
        return Typed::Null;
    }
    match col.data_type() {
        DataType::Int64 => Typed::Int(
            col.as_any()
                .downcast_ref::<Int64Array>()
                .map_or(0, |a| a.value(r)),
        ),
        DataType::Float64 => Typed::Float(
            col.as_any()
                .downcast_ref::<Float64Array>()
                .map_or(0.0, |a| a.value(r)),
        ),
        DataType::Date32 => Typed::Date(
            col.as_any()
                .downcast_ref::<Date32Array>()
                .and_then(|a| a.value_as_date(r))
                .map(|d| d.format("%Y-%m-%d").to_string())
                .unwrap_or_default(),
        ),
        _ => Typed::Str(
            col.as_any()
                .downcast_ref::<StringArray>()
                .map(|a| a.value(r).to_string())
                .unwrap_or_default(),
        ),
    }
}

/// The records at `path`, opened: their column names and a reader of the
/// columns `wanted` (by index; all when `None`), in batches. A table of
/// 122M rows is read a batch at a time, never whole (fourth batch).
fn open_records(
    path: &Path,
) -> Result<(
    Vec<String>,
    parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder<std::fs::File>,
)> {
    let file = std::fs::File::open(path).map_err(|e| {
        Error::Extraction(format!(
            "{}: no records (the recipe states no [records], or the documents build has not \
             run): {e}",
            path.display()
        ))
    })?;
    let builder = parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder::try_new(file)
        .map_err(|e| Error::Extraction(format!("records: {e}")))?;
    let names = builder
        .schema()
        .fields()
        .iter()
        .map(|f| f.name().clone())
        .collect();
    Ok((names, builder))
}

/// Each row of the columns `wanted`, in the order named, to `f`.
fn scan(
    builder: parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder<std::fs::File>,
    names: &[String],
    wanted: &[usize],
    mut f: impl FnMut(Vec<Typed>),
) -> Result<()> {
    let mut roots: Vec<usize> = wanted.to_vec();
    roots.sort_unstable();
    roots.dedup();
    let mask = parquet::arrow::ProjectionMask::roots(builder.parquet_schema(), roots);
    let reader = builder
        .with_projection(mask)
        .with_batch_size(BATCH_ROWS)
        .build()
        .map_err(|e| Error::Extraction(format!("records: {e}")))?;
    for batch in reader {
        let batch = batch.map_err(|e| Error::Extraction(format!("records: {e}")))?;
        let cols: Vec<ArrayRef> = wanted
            .iter()
            .map(|&i| {
                batch
                    .column_by_name(&names[i])
                    .cloned()
                    .ok_or_else(|| Error::Extraction(format!("records: no column `{}`", names[i])))
            })
            .collect::<Result<_>>()?;
        for r in 0..batch.num_rows() {
            f(cols.iter().map(|c| typed_at(c.as_ref(), r)).collect());
        }
    }
    Ok(())
}

fn passes(cell: &Typed, test: &Test) -> bool {
    let (want, ord) = match test {
        Test::Equals(_, v) => return !matches!(cell, Typed::Null) && cell.spelled() == *v,
        Test::AtLeast(_, v) => (v, std::cmp::Ordering::Less),
        Test::AtMost(_, v) => (v, std::cmp::Ordering::Greater),
    };
    let found = match (cell.number(), want.parse::<f64>()) {
        (Some(n), Ok(w)) => n.partial_cmp(&w),
        (None, _) if !matches!(cell, Typed::Null) => Some(cell.spelled().as_str().cmp(want)),
        _ => None,
    };
    found.is_some_and(|o| o != ord)
}

/// Run `q` over the records of `partition`. A column a test, the group or
/// the sum names that the records lack is refused, naming those they have.
pub fn query(partition: &Path, q: &Query) -> Result<Answer> {
    query_file(&records_path(partition), q)
}

/// [`query`] over the table `name` of `partition` (`records` is the
/// documents' own). A table the partition lacks is refused, naming those it
/// has.
pub fn query_table(partition: &Path, name: &str, q: &Query) -> Result<Answer> {
    if name == "records" {
        return query(partition, q);
    }
    let path = table_path(partition, name);
    if !path.is_file() {
        return Err(Error::InvalidInput(format!(
            "records have no table `{name}`; they have: {}",
            tables_in(partition).join(", ")
        )));
    }
    query_file(&path, q)
}

/// The tables in `partition`'s records, `records` the documents' own.
pub fn tables_in(partition: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(partition.join("records"))
        .map(|d| {
            d.flatten()
                .filter_map(|e| {
                    let p = e.path();
                    (p.extension().and_then(|x| x.to_str()) == Some("parquet"))
                        .then(|| p.file_stem()?.to_str().map(String::from))
                        .flatten()
                })
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

fn query_file(path: &Path, q: &Query) -> Result<Answer> {
    let (names, builder) = open_records(path)?;
    let index = |name: &str| {
        names.iter().position(|n| n == name).ok_or_else(|| {
            Error::InvalidInput(format!(
                "records have no column `{name}`; they have: {}",
                names.join(", ")
            ))
        })
    };
    let tests: Vec<(usize, &Test)> = q
        .tests
        .iter()
        .map(|t| {
            let (Test::Equals(c, _) | Test::AtLeast(c, _) | Test::AtMost(c, _)) = t;
            index(c).map(|i| (i, t))
        })
        .collect::<Result<_>>()?;
    let g = q.group_by.as_deref().map(index).transpose()?;
    let s = q.sum.as_deref().map(index).transpose()?;
    // The columns read: every one for a listing, else those the tests, the
    // group and the sum name. `wanted[k]` is the k-th cell of each row.
    let listing = g.is_none() && s.is_none();
    let mut wanted: Vec<usize> = if listing {
        (0..names.len()).collect()
    } else {
        Vec::new()
    };
    let mut slot = |i: usize, wanted: &mut Vec<usize>| match wanted.iter().position(|&w| w == i) {
        Some(k) => k,
        None => {
            wanted.push(i);
            wanted.len() - 1
        }
    };
    let tests: Vec<(usize, &Test)> = tests
        .into_iter()
        .map(|(i, t)| (slot(i, &mut wanted), t))
        .collect();
    let gk = g.map(|i| slot(i, &mut wanted));
    let sk = s.map(|i| slot(i, &mut wanted));
    let mut listed: Vec<Vec<Typed>> = Vec::new();
    let mut kept = 0i64;
    let mut total = 0f64;
    let mut groups: BTreeMap<String, (i64, f64)> = BTreeMap::new();
    scan(builder, &names, &wanted, |row| {
        if !tests.iter().all(|(k, t)| passes(&row[*k], t)) {
            return;
        }
        match (gk, sk) {
            (None, None) => listed.push(row),
            (None, Some(sk)) => {
                kept += 1;
                total += row[sk].number().unwrap_or(0.0);
            }
            (Some(gk), _) => {
                let entry = groups.entry(row[gk].spelled()).or_insert((0, 0.0));
                entry.0 += 1;
                if let Some(sk) = sk {
                    entry.1 += row[sk].number().unwrap_or(0.0);
                }
            }
        }
    })?;
    let Some(group) = &q.group_by else {
        if q.sum.is_some() {
            return Ok(Answer {
                columns: vec!["rows".into(), "sum".into()],
                rows: vec![vec![Typed::Int(kept), Typed::Float(total)]],
            });
        }
        return Ok(Answer {
            columns: names,
            rows: listed,
        });
    };
    let mut columns = vec![group.clone(), "rows".to_string()];
    if s.is_some() {
        columns.push("sum".into());
    }
    let rows = groups
        .into_iter()
        .map(|(k, (n, total))| {
            let mut r = vec![Typed::Str(k), Typed::Int(n)];
            if s.is_some() {
                r.push(Typed::Float(total));
            }
            r
        })
        .collect();
    Ok(Answer { columns, rows })
}
