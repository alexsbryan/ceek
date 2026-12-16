// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/corpus-engine/src/extractors/parquet.rs@4b029d3d0
use std::collections::VecDeque;
use std::fs::File;
use std::path::{Path, PathBuf};

use arrow::array::{Array, AsArray, RecordBatch};
use arrow::datatypes::{
    DataType, Int16Type, Int32Type, Int64Type, Int8Type, UInt16Type, UInt32Type, UInt64Type,
    UInt8Type,
};
use arrow::error::ArrowError;
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;

use super::template::ContentTemplate;
use super::{slug, ExtractedDoc, Extractor, SkipTally};
use crate::error::{Error, Result};

/// Parquet file extractor.
///
/// Reads columnar Parquet data (e.g., from HuggingFace datasets) and
/// extracts text from configurable columns.
pub struct ParquetExtractor {
    /// Column name containing the main text content.
    pub content_column: String,
    /// Column name for a category/title label (optional).
    pub label_column: Option<String>,
    /// Column name for a source URL (optional). Populates `ExtractedDoc::url`.
    pub url_column: Option<String>,
    /// Optional transform applied to the content column before use.
    /// `"openalex_inverted_index"` reconstructs text from OpenAlex's
    /// inverted-index JSON format.
    pub content_transform: Option<String>,
    /// The text rendered from the row's columns (and the element's fields),
    /// in place of `content_column` (operator Addition, 2026-11-07, second
    /// batch).
    pub content_template: Option<ContentTemplate>,
    /// A list-of-structs column read as one document per element (operator
    /// Addition, 2026-11-07, second batch): cold-cases' `opinions`.
    pub explode: Option<String>,
    /// With `explode`, the row's own text: one parent document per row,
    /// named by its elements as `parent_id` (operator Addition, 2026-11-07,
    /// third batch): cold-cases' `headmatter`, stored once.
    pub parent_content_column: Option<String>,
}

impl ParquetExtractor {
    pub fn new(content_column: &str, label_column: Option<&str>) -> Self {
        Self {
            content_column: content_column.to_string(),
            label_column: label_column.map(|s| s.to_string()),
            url_column: None,
            content_transform: None,
            content_template: None,
            explode: None,
            parent_content_column: None,
        }
    }

    pub fn with_url_column(mut self, col: &str) -> Self {
        self.url_column = Some(col.to_string());
        self
    }
}

impl Extractor for ParquetExtractor {
    fn extract(
        &self,
        source_path: &Path,
    ) -> Result<Box<dyn Iterator<Item = Result<ExtractedDoc>> + Send>> {
        self.extract_counted(source_path, &SkipTally::default())
    }

    fn extract_counted(
        &self,
        source_path: &Path,
        skips: &SkipTally,
    ) -> Result<Box<dyn Iterator<Item = Result<ExtractedDoc>> + Send>> {
        if source_path.is_dir() {
            // Collect all .parquet files in the directory, sorted so shards
            // are processed in the correct order (zero-padded names sort correctly).
            let mut paths: Vec<PathBuf> = std::fs::read_dir(source_path)
                .map_err(|e| {
                    Error::Extraction(format!(
                        "Failed to read directory {}: {e}",
                        source_path.display()
                    ))
                })?
                .filter_map(|entry| entry.ok())
                .map(|e| e.path())
                .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("parquet"))
                .collect();

            if paths.is_empty() {
                return Err(Error::Extraction(format!(
                    "No .parquet files found in directory: {}",
                    source_path.display()
                )));
            }

            paths.sort();

            Ok(Box::new(MultiShardParquetIterator {
                paths: paths.into(),
                current: None,
                content_column: self.content_column.clone(),
                label_column: self.label_column.clone(),
                url_column: self.url_column.clone(),
                content_transform: self.content_transform.clone(),
                content_template: self.content_template.clone(),
                explode: self.explode.clone(),
                parent_content_column: self.parent_content_column.clone(),
                skips: skips.clone(),
                ids: LabelIds::default(),
            }))
        } else {
            let file = File::open(source_path).map_err(|e| {
                Error::Extraction(format!("Failed to open {}: {e}", source_path.display()))
            })?;

            let builder = ParquetRecordBatchReaderBuilder::try_new(file)
                .map_err(|e| Error::Extraction(format!("Failed to read Parquet: {e}")))?;

            let reader = builder
                .with_batch_size(256)
                .build()
                .map_err(|e| Error::Extraction(format!("Failed to build Parquet reader: {e}")))?;

            let source_file = source_path
                .file_name()
                .and_then(|n| n.to_str())
                .map(|s| s.to_string());

            Ok(Box::new(ParquetIterator {
                reader: Box::new(reader),
                content_column: self.content_column.clone(),
                label_column: self.label_column.clone(),
                url_column: self.url_column.clone(),
                content_transform: self.content_transform.clone(),
                content_template: self.content_template.clone(),
                explode: self.explode.clone(),
                parent_content_column: self.parent_content_column.clone(),
                source_file,
                pending: VecDeque::new(),
                row_counter: 0,
                skips: skips.clone(),
                ids: LabelIds::default(),
            }))
        }
    }
}

/// Lazily chains multiple parquet shards. Opens each file only when the
/// previous shard is exhausted — only one file handle and one batch buffer
/// are live at a time regardless of shard count.
///
/// Each `ExtractedDoc` produced by this iterator carries `source_file` set
/// to the shard's filename (e.g. `"train-00021-of-00041.parquet"`).
/// The ingest pipeline uses this to track per-file commit progress and drive
/// collaborative ingestion partition boundaries.
struct MultiShardParquetIterator {
    paths: VecDeque<PathBuf>,
    current: Option<ParquetIterator>,
    content_column: String,
    label_column: Option<String>,
    url_column: Option<String>,
    content_transform: Option<String>,
    content_template: Option<ContentTemplate>,
    explode: Option<String>,
    parent_content_column: Option<String>,
    skips: SkipTally,
    /// Carried from shard to shard, so a label's run spans a shard edge and
    /// a label recurring in a later shard is still told apart.
    ids: LabelIds,
}

impl Iterator for MultiShardParquetIterator {
    type Item = Result<ExtractedDoc>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            // Drain the active shard first.
            if let Some(ref mut iter) = self.current {
                if let Some(item) = iter.next() {
                    return Some(item);
                }
                if let Some(done) = self.current.take() {
                    self.ids = done.ids;
                }
            }

            // Open the next shard.
            let path = self.paths.pop_front()?;
            let filename = path
                .file_name()
                .and_then(|n| n.to_str())
                .map(|s| s.to_string());

            let file = match File::open(&path) {
                Ok(f) => f,
                Err(e) => {
                    return Some(Err(Error::Extraction(format!(
                        "Failed to open shard {}: {e}",
                        path.display()
                    ))));
                }
            };

            let builder = match ParquetRecordBatchReaderBuilder::try_new(file) {
                Ok(b) => b,
                Err(e) => {
                    return Some(Err(Error::Extraction(format!(
                        "Failed to read parquet shard {}: {e}",
                        path.display()
                    ))));
                }
            };

            let reader = match builder.with_batch_size(256).build() {
                Ok(r) => r,
                Err(e) => {
                    return Some(Err(Error::Extraction(format!(
                        "Failed to build reader for shard {}: {e}",
                        path.display()
                    ))));
                }
            };

            self.current = Some(ParquetIterator {
                reader: Box::new(reader),
                content_column: self.content_column.clone(),
                label_column: self.label_column.clone(),
                url_column: self.url_column.clone(),
                content_transform: self.content_transform.clone(),
                content_template: self.content_template.clone(),
                explode: self.explode.clone(),
                parent_content_column: self.parent_content_column.clone(),
                source_file: filename,
                pending: VecDeque::new(),
                row_counter: 0,
                skips: self.skips.clone(),
                ids: std::mem::take(&mut self.ids),
            });
        }
    }
}

struct ParquetIterator {
    reader: Box<dyn Iterator<Item = std::result::Result<RecordBatch, ArrowError>> + Send>,
    content_column: String,
    label_column: Option<String>,
    url_column: Option<String>,
    content_transform: Option<String>,
    content_template: Option<ContentTemplate>,
    explode: Option<String>,
    parent_content_column: Option<String>,
    /// Filename of this shard, propagated to every `ExtractedDoc::source_file`.
    source_file: Option<String>,
    pending: VecDeque<ExtractedDoc>,
    row_counter: usize,
    skips: SkipTally,
    ids: LabelIds,
}

/// Document ids from labels (recipe hardening, 2026-11-07). Rows that share a
/// label one after another are one document's parts, as before (SEP's
/// sections, a paragraph-per-row dataset): they share the id and the ingest
/// numbers them by ordinal. A label that comes back after another label is a
/// different document with the same name (two cases called *United States
/// v. Smith*), and gets `<slug>~<n>`, which no slug can spell.
#[derive(Default)]
struct LabelIds {
    last: Option<String>,
    runs: std::collections::HashMap<String, u32>,
}

impl LabelIds {
    fn id(&mut self, slug: String) -> String {
        if self.last.as_deref() == Some(slug.as_str()) {
            let n = self.runs.get(&slug).copied().unwrap_or(1);
            return if n == 1 { slug } else { format!("{slug}~{n}") };
        }
        let n = self.runs.entry(slug.clone()).or_insert(0);
        *n += 1;
        let id = if *n == 1 {
            slug.clone()
        } else {
            format!("{slug}~{n}")
        };
        self.last = Some(slug);
        id
    }

    /// The id of a row that is a document's parent, never its part: an
    /// exploded row, whose elements are the documents. A label repeated on
    /// the next row is a second row, so it gets `<slug>~<n>` here too.
    fn distinct(&mut self, slug: String) -> String {
        let n = self.runs.entry(slug.clone()).or_insert(0);
        *n += 1;
        let id = if *n == 1 {
            slug.clone()
        } else {
            format!("{slug}~{n}")
        };
        self.last = None;
        id
    }
}

impl Iterator for ParquetIterator {
    type Item = Result<ExtractedDoc>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if let Some(doc) = self.pending.pop_front() {
                return Some(Ok(doc));
            }

            let batch = match self.reader.next()? {
                Ok(b) => b,
                Err(e) => return Some(Err(Error::Extraction(format!("Parquet read error: {e}")))),
            };

            let schema = batch.schema();
            let layout = match Layout::resolve(
                &schema,
                &self.content_column,
                self.content_template.as_ref(),
                self.explode.as_deref(),
                self.parent_content_column.as_deref(),
                self.label_column.as_deref(),
                self.url_column.as_deref(),
            ) {
                Ok(l) => l,
                Err(e) => return Some(Err(e)),
            };
            if let Some(explode_idx) = layout.explode {
                self.explode_batch(&batch, &layout, explode_idx);
                continue;
            }

            let num_rows = batch.num_rows();
            for row in 0..num_rows {
                let content = match &layout.text {
                    Text::Template(template) => {
                        match template.render(|f| {
                            let idx = schema.index_of(f).ok()?;
                            cell_json(batch.column(idx).as_ref(), row)
                        }) {
                            Ok(text) => text,
                            Err(reason) => {
                                self.skips.add(reason);
                                self.row_counter += 1;
                                continue;
                            }
                        }
                    }
                    // Resolved only with `explode`, which the batch left by.
                    Text::Element(_) => {
                        return Some(Err(Error::Extraction(
                            "an element field is read only with explode".into(),
                        )))
                    }
                    Text::Column(content_idx) => {
                        let content_idx = *content_idx;
                        let raw_content = get_string_value(&batch, content_idx, row);
                        if raw_content.is_empty() {
                            self.skips.add(
                                if is_string_type(schema.field(content_idx).data_type()) {
                                    "row's text is empty or null"
                                } else {
                                    "the content column is not a string column (a list or struct is not read)"
                                },
                            );
                            self.row_counter += 1;
                            continue;
                        }
                        match self.transformed(raw_content) {
                            Some(text) => text,
                            None => {
                                self.row_counter += 1;
                                continue;
                            }
                        }
                    }
                };

                let label = layout
                    .label_idx
                    .map(|idx| get_string_value(&batch, idx, row))
                    .unwrap_or_default();

                let url = layout
                    .url_idx
                    .map(|idx| get_string_value(&batch, idx, row))
                    .filter(|s| !s.is_empty());

                let source_id = if !label.is_empty() {
                    self.ids.id(slug(&label))
                } else {
                    format!("row-{}", self.row_counter)
                };
                let metadata = {
                    let map = row_metadata(&batch, &layout.meta_cols, row);
                    (!map.is_empty()).then_some(serde_json::Value::Object(map))
                };

                let title = if !label.is_empty() { Some(label) } else { None };

                self.pending.push_back(ExtractedDoc {
                    title,
                    content,
                    url,
                    source_id,
                    metadata,
                    source_file: self.source_file.clone(),
                    embed_text: None,
                    source: super::DocSource::Record,
                });
                self.row_counter += 1;
            }
        }
    }
}

impl ParquetIterator {
    /// The content after `content_transform`; `None` (counted) when the
    /// transform makes no text.
    fn transformed(&self, raw_content: String) -> Option<String> {
        match self.content_transform.as_deref() {
            Some("openalex_inverted_index") => {
                match serde_json::from_str::<serde_json::Value>(&raw_content)
                    .ok()
                    .and_then(|v| super::reconstruct_abstract(&v))
                {
                    Some(text) if !text.is_empty() => Some(text),
                    _ => {
                        // Skip rows where abstract reconstruction fails
                        // (null inverted index, empty, malformed JSON).
                        self.skips.add("content transform made no text");
                        None
                    }
                }
            }
            _ => Some(raw_content),
        }
    }

    /// One document per element of each row's `explode` list (operator
    /// Addition, 2026-11-07, second batch). The row is the parent: its id is
    /// the label's slug (or `row-<n>`), each element's is `<parent>:<i>`,
    /// and the row's other columns and the element's scalar fields ride as
    /// metadata, an element field over a column of the same name.
    fn explode_batch(&mut self, batch: &RecordBatch, layout: &Layout, explode_idx: usize) {
        let column = batch.column(explode_idx);
        for row in 0..batch.num_rows() {
            let elements = if column.is_null(row) {
                None
            } else {
                match column.data_type() {
                    DataType::List(_) => Some(column.as_list::<i32>().value(row)),
                    DataType::LargeList(_) => Some(column.as_list::<i64>().value(row)),
                    _ => None,
                }
            };
            let Some(elements) = elements.filter(|e| !e.is_empty()) else {
                self.skips.add("the explode column's list is empty or null");
                self.row_counter += 1;
                continue;
            };
            let elements = elements.as_struct();
            let label = layout
                .label_idx
                .map(|idx| get_string_value(batch, idx, row))
                .unwrap_or_default();
            let url = layout
                .url_idx
                .map(|idx| get_string_value(batch, idx, row))
                .filter(|s| !s.is_empty());
            let parent = if !label.is_empty() {
                self.ids.distinct(slug(&label))
            } else {
                format!("row-{}", self.row_counter)
            };
            let parent_meta = row_metadata(batch, &layout.meta_cols, row);
            // The row's own document (third batch): its text once, here, and
            // named by each element, which does not repeat it.
            let mut parent_id = None;
            if let Some(idx) = layout.parent_idx {
                let text = get_string_value(batch, idx, row);
                if text.trim().is_empty() {
                    self.skips.add(
                        "the parent_content_column is empty or null: no parent document \
                         (its elements are kept)",
                    );
                } else {
                    self.pending.push_back(ExtractedDoc {
                        title: (!label.is_empty()).then(|| label.clone()),
                        content: text,
                        url: url.clone(),
                        source_id: parent.clone(),
                        metadata: (!parent_meta.is_empty())
                            .then(|| serde_json::Value::Object(parent_meta.clone())),
                        source_file: self.source_file.clone(),
                        embed_text: None,
                        source: super::DocSource::Record,
                    });
                    parent_id = Some(parent.clone());
                }
            }
            for i in 0..elements.len() {
                if elements.is_null(i) {
                    self.skips.add("an element of the explode column is null");
                    continue;
                }
                let content = match &layout.text {
                    Text::Template(template) => {
                        let lookup = |f: &str| match elements.column_by_name(f) {
                            Some(child) => cell_json(child.as_ref(), i),
                            None => {
                                let idx = batch.schema().index_of(f).ok()?;
                                cell_json(batch.column(idx).as_ref(), row)
                            }
                        };
                        match template.render(lookup) {
                            Ok(text) => Some(text),
                            Err(reason) => {
                                self.skips.add(reason);
                                continue;
                            }
                        }
                    }
                    Text::Element(ci) => Some(string_cell(elements.column(*ci).as_ref(), i))
                        .filter(|t| !t.is_empty()),
                    Text::Column(idx) => {
                        Some(get_string_value(batch, *idx, row)).filter(|t| !t.is_empty())
                    }
                };
                let Some(content) = content else {
                    self.skips.add("element's text is empty or null");
                    continue;
                };
                let Some(content) = (match &layout.text {
                    Text::Template(_) => Some(content),
                    _ => self.transformed(content),
                }) else {
                    continue;
                };
                let mut map = parent_meta.clone();
                if let Some(p) = &parent_id {
                    map.insert("parent_id".into(), p.clone().into());
                }
                for (ci, field) in elements.fields().iter().enumerate() {
                    if matches!(layout.text, Text::Element(c) if c == ci) {
                        continue;
                    }
                    if let Some(v) = cell_json(elements.column(ci).as_ref(), i) {
                        map.insert(field.name().clone(), v);
                    }
                }
                self.pending.push_back(ExtractedDoc {
                    title: (!label.is_empty()).then(|| label.clone()),
                    content,
                    url: url.clone(),
                    source_id: format!("{parent}:{i}"),
                    metadata: (!map.is_empty()).then_some(serde_json::Value::Object(map)),
                    source_file: self.source_file.clone(),
                    embed_text: None,
                    source: super::DocSource::Record,
                });
            }
            self.row_counter += 1;
        }
    }
}

/// Every metadata column of `row` that has a value, as JSON.
fn row_metadata(
    batch: &RecordBatch,
    meta_cols: &[(usize, String)],
    row: usize,
) -> serde_json::Map<String, serde_json::Value> {
    let mut map = serde_json::Map::new();
    for (idx, name) in meta_cols {
        if let Some(v) = cell_json(batch.column(*idx).as_ref(), row) {
            map.insert(name.clone(), v);
        }
    }
    map
}

/// Where a document's text comes from.
enum Text {
    /// A column of the row.
    Column(usize),
    /// A field of the exploded element, by its index in the struct.
    Element(usize),
    /// The content template.
    Template(ContentTemplate),
}

/// A file's columns as the extractor reads them, resolved from its schema
/// once per batch, and by `validate` from the first shard's.
struct Layout {
    text: Text,
    explode: Option<usize>,
    label_idx: Option<usize>,
    url_idx: Option<usize>,
    /// With `explode`, the column that is the parent document's text.
    parent_idx: Option<usize>,
    /// Every other column a reader can name rides as metadata, as the jsonl
    /// extractor's other fields do (recipe hardening, 2026-11-07): a vote
    /// count, a court, a citation list.
    meta_cols: Vec<(usize, String)>,
}

impl Layout {
    fn resolve(
        schema: &arrow::datatypes::Schema,
        content_column: &str,
        template: Option<&ContentTemplate>,
        explode: Option<&str>,
        parent: Option<&str>,
        label: Option<&str>,
        url: Option<&str>,
    ) -> Result<Self> {
        let available = || {
            schema
                .fields()
                .iter()
                .map(|f| f.name().as_str())
                .collect::<Vec<_>>()
                .join(", ")
        };
        let explode = match explode {
            None => None,
            Some(name) => {
                let idx = schema.index_of(name).map_err(|_| {
                    Error::Extraction(format!(
                        "explode `{name}` is not a column in the Parquet file. Available: {}",
                        available()
                    ))
                })?;
                let fields = element_fields(schema.field(idx).data_type()).ok_or_else(|| {
                    Error::Extraction(format!(
                        "explode `{name}` is {}, not a list of structs: explode reads one \
                         document per element of a list-of-structs column",
                        schema.field(idx).data_type()
                    ))
                })?;
                Some((idx, name, fields))
            }
        };
        let element = |field: &str| {
            explode
                .as_ref()
                .and_then(|(_, _, fields)| fields.iter().position(|f| f.name() == field))
        };
        let element_names = || {
            explode
                .as_ref()
                .map(|(_, _, fields)| {
                    fields
                        .iter()
                        .map(|f| f.name().as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default()
        };
        let text = match template {
            Some(template) => {
                for name in template.fields() {
                    let data_type = match element(name) {
                        Some(ci) => explode.as_ref().map(|(_, _, f)| f[ci].data_type()),
                        None => schema.field_with_name(name).ok().map(|f| f.data_type()),
                    };
                    let Some(data_type) = data_type else {
                        return Err(Error::Extraction(match &explode {
                            Some((_, col, _)) => format!(
                                "content_template names `{name}`, which is neither a field of \
                                 the `{col}` elements ({}) nor a column. Available: {}",
                                element_names(),
                                available()
                            ),
                            None => format!(
                                "content_template names `{name}`, which is not a column in the \
                                 Parquet file. Available: {}",
                                available()
                            ),
                        }));
                    };
                    if !renders(data_type) {
                        return Err(Error::Extraction(format!(
                            "content_template names `{name}`, which is {data_type}: a template \
                             renders text, numbers, booleans, dates and lists of those"
                        )));
                    }
                }
                Text::Template(template.clone())
            }
            None => match explode
                .as_ref()
                .and_then(|(_, _, fields)| element(content_column).map(|ci| (fields, ci)))
            {
                Some((fields, ci)) => {
                    if !is_string_type(fields[ci].data_type()) {
                        return Err(Error::Extraction(format!(
                            "content_column '{content_column}' is {}, not a string field",
                            fields[ci].data_type()
                        )));
                    }
                    Text::Element(ci)
                }
                None => {
                    let idx = schema.index_of(content_column).map_err(|_| {
                        Error::Extraction(match &explode {
                            Some((_, col, _)) => format!(
                                "content_column '{content_column}' is neither a field of the \
                                 `{col}` elements ({}) nor a column. Available: {}",
                                element_names(),
                                available()
                            ),
                            None => format!(
                                "Column '{content_column}' not found in Parquet file. Available: {}",
                                available()
                            ),
                        })
                    })?;
                    if explode.is_some() && !is_string_type(schema.field(idx).data_type()) {
                        return Err(Error::Extraction(format!(
                            "content_column '{content_column}' is {}, not a string column",
                            schema.field(idx).data_type()
                        )));
                    }
                    Text::Column(idx)
                }
            },
        };
        let label_idx = label.and_then(|name| schema.index_of(name).ok());
        let url_idx = url.and_then(|name| schema.index_of(name).ok());
        let explode_idx = explode.as_ref().map(|(idx, _, _)| *idx);
        let parent_idx = match parent {
            None => None,
            Some(name) => {
                let idx = schema.index_of(name).map_err(|_| {
                    Error::Extraction(format!(
                        "parent_content_column `{name}` is not a column in the Parquet file. \
                         Available: {}",
                        available()
                    ))
                })?;
                if !is_string_type(schema.field(idx).data_type()) {
                    return Err(Error::Extraction(format!(
                        "parent_content_column `{name}` is {}, not a string column",
                        schema.field(idx).data_type()
                    )));
                }
                Some(idx)
            }
        };
        let content_idx = match text {
            Text::Column(i) => Some(i),
            _ => None,
        };
        let meta_cols = schema
            .fields()
            .iter()
            .enumerate()
            .filter(|(i, _)| {
                Some(*i) != content_idx
                    && Some(*i) != label_idx
                    && Some(*i) != url_idx
                    && Some(*i) != explode_idx
                    && Some(*i) != parent_idx
            })
            .map(|(i, f)| (i, f.name().clone()))
            .collect();
        Ok(Self {
            text,
            explode: explode_idx,
            label_idx,
            url_idx,
            parent_idx,
            meta_cols,
        })
    }
}

/// The element fields of a list-of-structs type.
fn element_fields(t: &DataType) -> Option<arrow::datatypes::Fields> {
    match t {
        DataType::List(item) | DataType::LargeList(item) => match item.data_type() {
            DataType::Struct(fields) => Some(fields.clone()),
            _ => None,
        },
        _ => None,
    }
}

/// A type a content template can render: what [`cell_json`] spells, a
/// struct or a nested list excepted.
fn renders(t: &DataType) -> bool {
    match t {
        DataType::List(item) | DataType::LargeList(item) => !matches!(
            item.data_type(),
            DataType::Struct(_) | DataType::Map(..) | DataType::List(_) | DataType::LargeList(_)
        ),
        DataType::Struct(_)
        | DataType::Map(..)
        | DataType::Binary
        | DataType::LargeBinary
        | DataType::FixedSizeBinary(_) => false,
        _ => true,
    }
}

/// The refusal the extractor would make of `path` when it opens its first
/// shard, made without reading a row (recipe hardening, 2026-11-07: validate
/// refuses what install refuses): a content column that is missing, or not a
/// string column — a list or struct reads as empty for every row, which had
/// been 0 documents and exit 0. A missing label or URL column is not refused
/// here because the extractor reads none then, as before.
pub(crate) fn check_columns(
    path: &Path,
    content: &str,
    template: Option<&ContentTemplate>,
    explode: Option<&str>,
    parent: Option<&str>,
    label: Option<&str>,
    url: Option<&str>,
) -> Result<()> {
    let first = if path.is_dir() {
        let mut shards: Vec<PathBuf> = std::fs::read_dir(path)
            .map_err(|e| {
                Error::Extraction(format!("Failed to read directory {}: {e}", path.display()))
            })?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("parquet"))
            .collect();
        shards.sort();
        shards.into_iter().next().ok_or_else(|| {
            Error::Extraction(format!(
                "No .parquet files found in directory: {}",
                path.display()
            ))
        })?
    } else {
        path.to_path_buf()
    };
    let file = File::open(&first)
        .map_err(|e| Error::Extraction(format!("Failed to open {}: {e}", first.display())))?;
    let builder = ParquetRecordBatchReaderBuilder::try_new(file).map_err(|e| {
        Error::Extraction(format!("Failed to read Parquet {}: {e}", first.display()))
    })?;
    let schema = builder.schema();
    // The template's fields, the explode column and an element's content
    // field are checked as the extractor resolves them.
    let layout = Layout::resolve(schema, content, template, explode, parent, label, url)?;
    let field = match &layout.text {
        Text::Column(idx) => schema.field(*idx),
        Text::Element(_) | Text::Template(_) => return Ok(()),
    };
    if !is_string_type(field.data_type()) {
        return Err(Error::Extraction(format!(
            "content_column '{content}' is {}, not a string column (a list or struct is not \
             read, so every row would be skipped; `explode` reads a list of structs, and \
             `content_template` a list of strings)",
            field.data_type()
        )));
    }
    for (key, name) in [("label_column", label), ("url_column", url)] {
        if let Some(name) = name {
            if schema.field_with_name(name).is_err() {
                tracing::warn!(
                    column = name,
                    key,
                    "parquet: the named column is not in the file"
                );
            }
        }
    }
    Ok(())
}

/// One cell as JSON for a document's metadata: strings, numbers, booleans,
/// dates and times in their display spelling, and a list of those as an
/// array. A struct, a map, binary, or a list of them is left out (`None`), as
/// is a null: a nested path is not a recipe key (RECIPES.md gap 6), and a
/// list of opinion structs would repeat the corpus's text in its metadata.
fn cell_json(col: &dyn Array, row: usize) -> Option<serde_json::Value> {
    use arrow::util::display::array_value_to_string;
    if col.is_null(row) {
        return None;
    }
    let shown = || array_value_to_string(col, row).ok();
    match col.data_type() {
        DataType::Boolean => Some(col.as_boolean().value(row).into()),
        DataType::Int8 | DataType::Int16 | DataType::Int32 | DataType::Int64 => {
            shown()?.parse::<i64>().ok().map(Into::into)
        }
        DataType::UInt8 | DataType::UInt16 | DataType::UInt32 | DataType::UInt64 => {
            shown()?.parse::<u64>().ok().map(Into::into)
        }
        DataType::Float16 | DataType::Float32 | DataType::Float64 => shown()?
            .parse::<f64>()
            .ok()
            .and_then(serde_json::Number::from_f64)
            .map(serde_json::Value::Number),
        t if is_string_type(t) => Some(shown()?.into()),
        DataType::Date32
        | DataType::Date64
        | DataType::Timestamp(..)
        | DataType::Time32(_)
        | DataType::Time64(_)
        | DataType::Decimal128(..)
        | DataType::Decimal256(..) => Some(shown()?.into()),
        DataType::List(_) => list_json(col.as_list::<i32>().value(row).as_ref()),
        DataType::LargeList(_) => list_json(col.as_list::<i64>().value(row).as_ref()),
        _ => None,
    }
}

fn list_json(values: &dyn Array) -> Option<serde_json::Value> {
    if matches!(
        values.data_type(),
        DataType::Struct(_) | DataType::Map(..) | DataType::List(_) | DataType::LargeList(_)
    ) {
        return None;
    }
    let items: Vec<serde_json::Value> = (0..values.len())
        .filter_map(|i| cell_json(values, i))
        .collect();
    Some(serde_json::Value::Array(items))
}

/// A column type [`get_string_value`] reads text from.
fn is_string_type(t: &DataType) -> bool {
    match t {
        DataType::Utf8 | DataType::LargeUtf8 => true,
        DataType::Dictionary(_, v) => matches!(v.as_ref(), DataType::Utf8 | DataType::LargeUtf8),
        _ => false,
    }
}

/// Extract a string value from a column, handling different Arrow data types.
///
/// Handles `Utf8`, `LargeUtf8`, and `Dictionary` (common in HuggingFace parquets).
/// Returns an empty string for null values or unrecognised types.
fn get_string_value(batch: &RecordBatch, col_idx: usize, row: usize) -> String {
    string_cell(batch.column(col_idx).as_ref(), row)
}

/// [`get_string_value`] of one array: an exploded element's field.
fn string_cell(col: &dyn Array, row: usize) -> String {
    if col.is_null(row) {
        return String::new();
    }

    match col.data_type() {
        DataType::Utf8 => col.as_string::<i32>().value(row).to_string(),
        DataType::LargeUtf8 => col.as_string::<i64>().value(row).to_string(),
        DataType::Dictionary(key_type, value_type) => {
            // HuggingFace parquets commonly encode string columns as
            // Dictionary<Int8/16/32/64, Utf8/LargeUtf8>.
            match (key_type.as_ref(), value_type.as_ref()) {
                (DataType::Int8, DataType::Utf8) => col
                    .as_dictionary::<Int8Type>()
                    .values()
                    .as_string::<i32>()
                    .value(col.as_dictionary::<Int8Type>().keys().value(row) as usize)
                    .to_string(),
                (DataType::Int16, DataType::Utf8) => col
                    .as_dictionary::<Int16Type>()
                    .values()
                    .as_string::<i32>()
                    .value(col.as_dictionary::<Int16Type>().keys().value(row) as usize)
                    .to_string(),
                (DataType::Int32, DataType::Utf8) => col
                    .as_dictionary::<Int32Type>()
                    .values()
                    .as_string::<i32>()
                    .value(col.as_dictionary::<Int32Type>().keys().value(row) as usize)
                    .to_string(),
                (DataType::Int64, DataType::Utf8) => col
                    .as_dictionary::<Int64Type>()
                    .values()
                    .as_string::<i32>()
                    .value(col.as_dictionary::<Int64Type>().keys().value(row) as usize)
                    .to_string(),
                (DataType::UInt8, DataType::Utf8) => col
                    .as_dictionary::<UInt8Type>()
                    .values()
                    .as_string::<i32>()
                    .value(col.as_dictionary::<UInt8Type>().keys().value(row) as usize)
                    .to_string(),
                (DataType::UInt16, DataType::Utf8) => col
                    .as_dictionary::<UInt16Type>()
                    .values()
                    .as_string::<i32>()
                    .value(col.as_dictionary::<UInt16Type>().keys().value(row) as usize)
                    .to_string(),
                (DataType::UInt32, DataType::Utf8) => col
                    .as_dictionary::<UInt32Type>()
                    .values()
                    .as_string::<i32>()
                    .value(col.as_dictionary::<UInt32Type>().keys().value(row) as usize)
                    .to_string(),
                (DataType::UInt64, DataType::Utf8) => col
                    .as_dictionary::<UInt64Type>()
                    .values()
                    .as_string::<i32>()
                    .value(col.as_dictionary::<UInt64Type>().keys().value(row) as usize)
                    .to_string(),
                (DataType::Int8, DataType::LargeUtf8) => col
                    .as_dictionary::<Int8Type>()
                    .values()
                    .as_string::<i64>()
                    .value(col.as_dictionary::<Int8Type>().keys().value(row) as usize)
                    .to_string(),
                (DataType::Int16, DataType::LargeUtf8) => col
                    .as_dictionary::<Int16Type>()
                    .values()
                    .as_string::<i64>()
                    .value(col.as_dictionary::<Int16Type>().keys().value(row) as usize)
                    .to_string(),
                (DataType::Int32, DataType::LargeUtf8) => col
                    .as_dictionary::<Int32Type>()
                    .values()
                    .as_string::<i64>()
                    .value(col.as_dictionary::<Int32Type>().keys().value(row) as usize)
                    .to_string(),
                (DataType::Int64, DataType::LargeUtf8) => col
                    .as_dictionary::<Int64Type>()
                    .values()
                    .as_string::<i64>()
                    .value(col.as_dictionary::<Int64Type>().keys().value(row) as usize)
                    .to_string(),
                _ => String::new(),
            }
        }
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arrow::array::StringArray;
    use arrow::datatypes::{Field, Schema};
    use parquet::arrow::ArrowWriter;
    use std::sync::Arc;

    fn make_test_parquet(path: &Path) {
        let schema = Arc::new(Schema::new(vec![
            Field::new("text", DataType::Utf8, false),
            Field::new("category", DataType::Utf8, true),
        ]));

        let text = StringArray::from(vec![
            "Henri Bergson argued that humor arises from the mechanical encrusted on the living.",
            "Epistemology is the branch of philosophy concerned with the nature and scope of knowledge.",
            "",  // empty row should be skipped
        ]);
        let category =
            StringArray::from(vec![Some("Bergson"), Some("Epistemology"), Some("Empty")]);

        let batch =
            RecordBatch::try_new(schema.clone(), vec![Arc::new(text), Arc::new(category)]).unwrap();

        let file = File::create(path).unwrap();
        let mut writer = ArrowWriter::try_new(file, schema, None).unwrap();
        writer.write(&batch).unwrap();
        writer.close().unwrap();
    }

    #[test]
    fn parse_parquet_file() {
        let dir = tempfile::tempdir().unwrap();
        let file_path = dir.path().join("test.parquet");
        make_test_parquet(&file_path);

        let extractor = ParquetExtractor::new("text", Some("category"));
        let docs: Vec<_> = extractor
            .extract(&file_path)
            .unwrap()
            .collect::<std::result::Result<Vec<_>, _>>()
            .unwrap();

        // Should have 2 docs (empty row skipped).
        assert_eq!(docs.len(), 2);
        assert_eq!(docs[0].title.as_deref(), Some("Bergson"));
        assert!(docs[0].content.contains("humor"));
        assert_eq!(docs[1].title.as_deref(), Some("Epistemology"));
    }

    #[test]
    fn missing_column_returns_error() {
        let dir = tempfile::tempdir().unwrap();
        let file_path = dir.path().join("test.parquet");
        make_test_parquet(&file_path);

        let extractor = ParquetExtractor::new("nonexistent", None);
        let mut iter = extractor.extract(&file_path).unwrap();
        let result = iter.next().unwrap();
        assert!(result.is_err());
    }

    #[test]
    fn parse_parquet_directory_chains_shards() {
        let dir = tempfile::tempdir().unwrap();
        make_test_parquet(&dir.path().join("shard-00.parquet"));
        make_test_parquet(&dir.path().join("shard-01.parquet"));

        let extractor = ParquetExtractor::new("text", Some("category"));
        let docs: Vec<_> = extractor
            .extract(dir.path())
            .unwrap()
            .collect::<std::result::Result<Vec<_>, _>>()
            .unwrap();

        // Each shard has 2 non-empty rows → total 4.
        assert_eq!(docs.len(), 4);
        // Shards processed in sorted order.
        assert_eq!(docs[0].title.as_deref(), Some("Bergson"));
        assert_eq!(docs[2].title.as_deref(), Some("Bergson"));
    }

    #[test]
    fn empty_directory_returns_error() {
        let dir = tempfile::tempdir().unwrap();
        let extractor = ParquetExtractor::new("text", None);
        assert!(extractor.extract(dir.path()).is_err());
    }

    #[test]
    fn parse_parquet_without_label() {
        let dir = tempfile::tempdir().unwrap();
        let file_path = dir.path().join("test.parquet");
        make_test_parquet(&file_path);

        let extractor = ParquetExtractor::new("text", None);
        let docs: Vec<_> = extractor
            .extract(&file_path)
            .unwrap()
            .collect::<std::result::Result<Vec<_>, _>>()
            .unwrap();

        assert_eq!(docs.len(), 2);
        assert!(docs[0].title.is_none());
        assert!(docs[0].source_id.starts_with("row-"));
    }
}
