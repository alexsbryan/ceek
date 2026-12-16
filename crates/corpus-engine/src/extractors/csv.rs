// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/corpus-engine/src/extractors/csv.rs@4b029d3d0
use std::fs::File;
use std::path::Path;

use super::{slug, ExtractedDoc, Extractor, SkipTally};
use crate::error::{Error, Result};

/// CSV file extractor.
///
/// Reads CSV files row by row, extracting text from configurable columns.
pub struct CsvExtractor {
    /// Column name containing the main text content.
    pub content_column: String,
    /// The text rendered from the row's cells, in place of `content_column`
    /// (operator Addition, 2026-11-07, second batch).
    pub content_template: Option<super::template::ContentTemplate>,
    /// Column name for the title (optional).
    pub title_column: Option<String>,
    /// Delimiter byte (defaults to b',').
    pub delimiter: Option<u8>,
}

impl CsvExtractor {
    pub fn new(content_column: &str) -> Self {
        Self {
            content_column: content_column.to_string(),
            content_template: None,
            title_column: None,
            delimiter: None,
        }
    }

    pub fn with_title_column(mut self, title_column: &str) -> Self {
        self.title_column = Some(title_column.to_string());
        self
    }

    pub fn with_delimiter(mut self, delimiter: u8) -> Self {
        self.delimiter = Some(delimiter);
        self
    }
}

impl Extractor for CsvExtractor {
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
        let file = File::open(source_path).map_err(|e| {
            Error::Extraction(format!("Failed to open {}: {e}", source_path.display()))
        })?;

        let delimiter = self.delimiter.unwrap_or(b',');
        let mut rdr = csv::ReaderBuilder::new()
            .delimiter(delimiter)
            .flexible(true)
            .from_reader(file);

        // Read headers to find column indices.
        let headers = rdr
            .headers()
            .map_err(|e| Error::Extraction(format!("Failed to read CSV headers: {e}")))?
            .clone();

        // With a template every column it names must be in the header, and
        // the text is no one column: all but the title ride as metadata.
        let template = match &self.content_template {
            Some(t) => {
                let cols = template_columns(&headers, t)?;
                Some((t, cols))
            }
            None => None,
        };
        let content_idx = match template {
            Some(_) => None,
            None => Some(
                headers
                    .iter()
                    .position(|h| h == self.content_column)
                    .ok_or_else(|| {
                        Error::Extraction(format!(
                            "Column '{}' not found in CSV. Available: {}",
                            self.content_column,
                            headers.iter().collect::<Vec<_>>().join(", ")
                        ))
                    })?,
            ),
        };

        let title_idx = self
            .title_column
            .as_ref()
            .and_then(|name| headers.iter().position(|h| h == name.as_str()));
        // Every other column rides as metadata, as the jsonl extractor's other
        // fields do (recipe hardening, 2026-11-07): a CSV of cases keeps its
        // votes and citation. Cells stay strings, as the CSV wrote them; an
        // empty cell is left out.
        let meta_cols: Vec<(usize, String)> = headers
            .iter()
            .enumerate()
            .filter(|(i, _)| Some(*i) != content_idx && Some(*i) != title_idx)
            .map(|(i, h)| (i, h.to_string()))
            .collect();

        // Collect records into a Vec to avoid lifetime issues with the reader.
        let mut docs = Vec::new();
        let mut row_counter = 0;

        for result in rdr.records() {
            let record = match result {
                Ok(r) => r,
                Err(e) => {
                    docs.push(Err(Error::Extraction(format!("CSV row error: {e}"))));
                    continue;
                }
            };

            let content = match (&template, content_idx) {
                (Some((t, cols)), _) => {
                    // An empty cell is a missing field: a CSV has no null.
                    let cell = |name: &str| {
                        let i = cols.iter().find(|(n, _)| n == name)?.1;
                        record
                            .get(i)
                            .filter(|c| !c.trim().is_empty())
                            .map(|c| serde_json::Value::String(c.to_string()))
                    };
                    match t.render(cell) {
                        Ok(text) => text,
                        Err(reason) => {
                            skips.add(reason);
                            row_counter += 1;
                            continue;
                        }
                    }
                }
                (None, idx) => {
                    let content = idx.and_then(|i| record.get(i)).unwrap_or("").to_string();
                    if content.trim().is_empty() {
                        skips.add("row's text is empty");
                        row_counter += 1;
                        continue;
                    }
                    content
                }
            };

            let title = title_idx.and_then(|idx| {
                let t = record.get(idx)?.trim();
                if t.is_empty() {
                    None
                } else {
                    Some(t.to_string())
                }
            });

            let source_id = title
                .as_ref()
                .map(|t| slug(t))
                .unwrap_or_else(|| format!("row-{row_counter}"));

            let metadata = {
                let mut map = serde_json::Map::new();
                for (idx, name) in &meta_cols {
                    if let Some(cell) = record.get(*idx).filter(|c| !c.trim().is_empty()) {
                        map.insert(name.clone(), cell.into());
                    }
                }
                (!map.is_empty()).then_some(serde_json::Value::Object(map))
            };
            docs.push(Ok(ExtractedDoc {
                title,
                content,
                url: None,
                source_id,
                metadata,
                source_file: None,
                embed_text: None,
                source: super::DocSource::Record,
            }));
            row_counter += 1;
        }

        Ok(Box::new(docs.into_iter()))
    }
}

/// Each column a content template names, with its index in `headers`; a
/// column the header lacks is refused, naming the columns there are.
fn template_columns(
    headers: &csv::StringRecord,
    template: &super::template::ContentTemplate,
) -> Result<Vec<(String, usize)>> {
    template
        .fields()
        .iter()
        .map(|name| {
            headers
                .iter()
                .position(|h| h == name)
                .map(|i| (name.clone(), i))
                .ok_or_else(|| {
                    Error::Extraction(format!(
                        "content_template names `{name}`, which is not a column in the CSV. \
                         Available: {}",
                        headers.iter().collect::<Vec<_>>().join(", ")
                    ))
                })
        })
        .collect()
}

/// [`check_columns`] for a recipe whose text is a content template.
pub(crate) fn check_template_columns(
    path: &Path,
    template: &super::template::ContentTemplate,
    delimiter: Option<u8>,
) -> Result<()> {
    let file = File::open(path)
        .map_err(|e| Error::Extraction(format!("Failed to open {}: {e}", path.display())))?;
    let mut rdr = csv::ReaderBuilder::new()
        .delimiter(delimiter.unwrap_or(b','))
        .flexible(true)
        .from_reader(file);
    let headers = rdr
        .headers()
        .map_err(|e| Error::Extraction(format!("Failed to read CSV headers: {e}")))?;
    template_columns(headers, template).map(|_| ())
}

/// The refusal [`CsvExtractor::extract`] would make of `path` on its header
/// row, read without the records (recipe hardening, 2026-11-07: validate
/// refuses what install refuses).
pub(crate) fn check_columns(path: &Path, content: &str, delimiter: Option<u8>) -> Result<()> {
    let file = File::open(path)
        .map_err(|e| Error::Extraction(format!("Failed to open {}: {e}", path.display())))?;
    let mut rdr = csv::ReaderBuilder::new()
        .delimiter(delimiter.unwrap_or(b','))
        .flexible(true)
        .from_reader(file);
    let headers = rdr
        .headers()
        .map_err(|e| Error::Extraction(format!("Failed to read CSV headers: {e}")))?;
    if headers.iter().any(|h| h == content) {
        return Ok(());
    }
    Err(Error::Extraction(format!(
        "Column '{content}' not found in CSV. Available: {}",
        headers.iter().collect::<Vec<_>>().join(", ")
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn parse_csv_file() {
        let dir = tempfile::tempdir().unwrap();
        let file_path = dir.path().join("data.csv");
        let mut f = File::create(&file_path).unwrap();
        writeln!(f, "title,content,other").unwrap();
        writeln!(f, "Doc One,Content of doc one.,extra1").unwrap();
        writeln!(f, "Doc Two,Content of doc two.,extra2").unwrap();
        writeln!(f, "Empty,,extra3").unwrap();

        let extractor = CsvExtractor::new("content").with_title_column("title");
        let docs: Vec<_> = extractor
            .extract(&file_path)
            .unwrap()
            .collect::<std::result::Result<Vec<_>, _>>()
            .unwrap();

        assert_eq!(docs.len(), 2);
        assert_eq!(docs[0].title.as_deref(), Some("Doc One"));
        assert_eq!(docs[0].content, "Content of doc one.");
        assert_eq!(docs[1].title.as_deref(), Some("Doc Two"));
    }

    #[test]
    fn parse_tsv_file() {
        let dir = tempfile::tempdir().unwrap();
        let file_path = dir.path().join("data.tsv");
        let mut f = File::create(&file_path).unwrap();
        writeln!(f, "title\tcontent").unwrap();
        writeln!(f, "Doc One\tContent one.").unwrap();
        writeln!(f, "Doc Two\tContent two.").unwrap();

        let extractor = CsvExtractor::new("content")
            .with_title_column("title")
            .with_delimiter(b'\t');
        let docs: Vec<_> = extractor
            .extract(&file_path)
            .unwrap()
            .collect::<std::result::Result<Vec<_>, _>>()
            .unwrap();

        assert_eq!(docs.len(), 2);
        assert_eq!(docs[0].content, "Content one.");
    }

    #[test]
    fn missing_column_returns_error() {
        let dir = tempfile::tempdir().unwrap();
        let file_path = dir.path().join("data.csv");
        let mut f = File::create(&file_path).unwrap();
        writeln!(f, "a,b").unwrap();
        writeln!(f, "1,2").unwrap();

        let extractor = CsvExtractor::new("nonexistent");
        let result = extractor.extract(&file_path);
        assert!(result.is_err());
    }

    #[test]
    fn parse_csv_without_title() {
        let dir = tempfile::tempdir().unwrap();
        let file_path = dir.path().join("data.csv");
        let mut f = File::create(&file_path).unwrap();
        writeln!(f, "content").unwrap();
        writeln!(f, "Some content here.").unwrap();

        let extractor = CsvExtractor::new("content");
        let docs: Vec<_> = extractor
            .extract(&file_path)
            .unwrap()
            .collect::<std::result::Result<Vec<_>, _>>()
            .unwrap();

        assert_eq!(docs.len(), 1);
        assert!(docs[0].title.is_none());
        assert_eq!(docs[0].source_id, "row-0");
    }
}
