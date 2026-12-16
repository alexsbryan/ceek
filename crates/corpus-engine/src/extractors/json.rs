// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/corpus-engine/src/extractors/json.rs@4b029d3d0
use std::collections::VecDeque;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

use serde::Deserialize;

use super::{ExtractedDoc, Extractor, SkipTally};
use crate::error::{Error, Result};

/// JSONL (JSON Lines) file extractor.
///
/// Parses line-delimited JSON files, with optional GZ decompression.
/// Supports OpenAlex-style inverted index abstract reconstruction.
pub struct JsonlExtractor {
    /// JSON field name containing the main content.
    pub content_field: Option<String>,
    /// The text rendered from the record's fields, in place of
    /// `content_field` (operator Addition, 2026-11-07, second batch).
    pub content_template: Option<super::template::ContentTemplate>,
    /// A field holding the text as a list of tokens, joined by
    /// [`super::tokens::detokenize`] (operator Addition, 2026-11-07, third
    /// batch).
    pub content_tokens: Option<String>,
    /// With `content_tokens`, the field of one IOB2 label a token, read as
    /// the metadata's `spans`.
    pub token_labels: Option<String>,
    /// Fields given to each record from other files by key (third batch).
    pub joins: Vec<super::join::JoinConfig>,
    /// JSON field name containing the title.
    pub title_field: Option<String>,
    /// Optional filter (currently unused, reserved for future JSONPath filtering).
    pub filter: Option<String>,
    /// Decompression mode: Some("gzip") or None.
    pub decompress: Option<String>,
}

impl JsonlExtractor {
    pub fn new() -> Self {
        Self {
            content_field: None,
            content_template: None,
            content_tokens: None,
            token_labels: None,
            joins: Vec::new(),
            title_field: None,
            filter: None,
            decompress: None,
        }
    }

    /// Create an extractor configured for OpenAlex works JSONL files.
    pub fn openalex() -> Self {
        Self {
            content_field: Some("abstract_inverted_index".to_string()),
            content_template: None,
            content_tokens: None,
            token_labels: None,
            joins: Vec::new(),
            title_field: Some("title".to_string()),
            filter: None,
            decompress: Some("gzip".to_string()),
        }
    }
}

impl Default for JsonlExtractor {
    fn default() -> Self {
        Self::new()
    }
}

impl Extractor for JsonlExtractor {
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
        // `local_file` may name a single .jsonl file OR a directory of
        // them (the recipe author commonly points `acquire.path` at a
        // "folder"). Resolve to a concrete, ordered file list up front
        // so the iterator never reads a directory file descriptor: on
        // Unix `File::open` *succeeds* on a directory, but every read
        // then returns EISDIR ("Is a directory"). The old single-file
        // iterator surfaced that as `Some(Err(..))` on every `next()`
        // and never terminated, spinning the ingest skip-loop to
        // millions of phantom "skipped" documents. See `collect_jsonl_files`.
        let files = collect_jsonl_files(source_path)?;
        let many_files = source_path.is_dir();
        // A join's file is read from beside the records (the ingest places
        // another zip member or a downloaded file there first).
        let beside = if many_files {
            source_path.to_path_buf()
        } else {
            source_path
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_default()
        };
        let joins = self
            .joins
            .iter()
            .map(|j| super::join::JoinTable::load(j, &beside))
            .collect::<Result<Vec<_>>>()?;

        Ok(Box::new(JsonlIterator {
            many_files,
            remaining_files: files.into(),
            current: None,
            content_field: self.content_field.clone(),
            content_template: self.content_template.clone(),
            content_tokens: self.content_tokens.clone(),
            token_labels: self.token_labels.clone(),
            joins,
            title_field: self.title_field.clone(),
            decompress: self.decompress.clone(),
            pending: VecDeque::new(),
            skips: skips.clone(),
        }))
    }
}

/// Resolve a `local_file` source path into the ordered list of JSONL
/// files to read.
///
/// - regular file → `[path]` (extension is not re-checked; the recipe
///   author chose `jsonl` extraction deliberately);
/// - directory → every `*.jsonl` / `*.jsonl.gz` inside it, sorted for
///   deterministic, resume-stable iteration order;
/// - a directory with no JSONL files is a recipe error surfaced
///   cleanly — not an empty corpus, not a runaway.
fn collect_jsonl_files(source_path: &Path) -> Result<Vec<std::path::PathBuf>> {
    let meta = std::fs::metadata(source_path)
        .map_err(|e| Error::Extraction(format!("Failed to stat {}: {e}", source_path.display())))?;
    if meta.is_file() {
        return Ok(vec![source_path.to_path_buf()]);
    }
    if meta.is_dir() {
        let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(source_path)
            .map_err(|e| {
                Error::Extraction(format!(
                    "Failed to read directory {}: {e}",
                    source_path.display()
                ))
            })?
            .filter_map(|entry| entry.ok().map(|e| e.path()))
            .filter(|p| p.is_file() && is_jsonl_path(p))
            .collect();
        files.sort();
        if files.is_empty() {
            return Err(Error::Extraction(format!(
                "no .jsonl or .jsonl.gz files in directory {} — point \
                 `acquire.path` at a .jsonl file or a folder containing them",
                source_path.display()
            )));
        }
        return Ok(files);
    }
    Err(Error::Extraction(format!(
        "{} is neither a file nor a directory",
        source_path.display()
    )))
}

/// `true` for `*.jsonl` and `*.jsonl.gz` (case-insensitive).
fn is_jsonl_path(p: &Path) -> bool {
    let lower = p
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    lower.ends_with(".jsonl") || lower.ends_with(".jsonl.gz")
}

/// The file currently being streamed by `JsonlIterator`.
struct CurrentFile {
    lines: std::io::Lines<Box<dyn BufRead + Send>>,
    /// Lines read so far (1-based once a line is read): a record with no
    /// `id` is named by its file and line.
    line: u64,
    /// Bare file name, stamped onto each `ExtractedDoc.source_file` so
    /// the ingest loop's per-file boundary detection works across a
    /// multi-file (directory) source.
    source_file: String,
}

struct JsonlIterator {
    /// The source is a directory: each record's metadata names its file
    /// (`source_file`), so a page is traced to its filing.
    many_files: bool,
    /// Files still to read, in deterministic order. Popped from the
    /// front as each is exhausted.
    remaining_files: VecDeque<std::path::PathBuf>,
    /// The file currently open, or `None` between files / at end.
    current: Option<CurrentFile>,
    content_field: Option<String>,
    content_template: Option<super::template::ContentTemplate>,
    content_tokens: Option<String>,
    token_labels: Option<String>,
    /// Read once; each line's counts are printed when the records end.
    joins: Vec<super::join::JoinTable>,
    title_field: Option<String>,
    decompress: Option<String>,
    pending: VecDeque<ExtractedDoc>,
    /// Lines read and made no document of, by reason.
    skips: SkipTally,
}

impl JsonlIterator {
    /// Open the next queued file. Returns:
    /// - `None` when the queue is empty (the whole stream is done);
    /// - `Some(Err)` when a file can't be opened — surfaced once, with
    ///   `current` left cleared so the following `next()` advances to
    ///   the file after it (one bad file never stalls a directory run);
    /// - `Some(Ok(()))` when a file opened and `current` is now set.
    fn open_next(&mut self) -> Option<Result<()>> {
        let path = self.remaining_files.pop_front()?;
        let file = match File::open(&path) {
            Ok(f) => f,
            Err(e) => {
                return Some(Err(Error::Extraction(format!(
                    "Failed to open {}: {e}",
                    path.display()
                ))));
            }
        };
        let is_gz = self.decompress.as_deref() == Some("gzip")
            || path.extension().and_then(|e| e.to_str()) == Some("gz");
        let reader: Box<dyn BufRead + Send> = if is_gz {
            Box::new(BufReader::new(flate2::read::GzDecoder::new(file)))
        } else {
            Box::new(BufReader::new(file))
        };
        let source_file = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();
        self.current = Some(CurrentFile {
            lines: reader.lines(),
            line: 0,
            source_file,
        });
        Some(Ok(()))
    }
}

impl Iterator for JsonlIterator {
    type Item = Result<ExtractedDoc>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if let Some(doc) = self.pending.pop_front() {
                return Some(Ok(doc));
            }

            // Make sure a file is open. Open failures surface once and
            // leave `current` cleared, so the next iteration advances
            // past the bad file rather than retrying it.
            if self.current.is_none() {
                match self.open_next() {
                    None => {
                        // Queue drained — stream complete. A join's misses
                        // are said once, then the tables are let go.
                        for join in self.joins.drain(..) {
                            tracing::info!("{}", join.summary());
                            eprintln!("  {}", join.summary());
                        }
                        return None;
                    }
                    Some(Ok(())) => {}
                    Some(Err(e)) => return Some(Err(e)),
                }
            }

            // Read one line from the current file. A hard read error
            // (EISDIR from a directory fd, mid-stream gzip corruption,
            // …) is surfaced ONCE, then the file is dropped — we never
            // re-yield the same OS error forever. That infinite
            // re-yield was the root of the multi-million phantom-skip
            // runaway (#6).
            let (line, source_file, line_no) = {
                let current = match self.current.as_mut() {
                    Some(c) => c,
                    None => continue,
                };
                current.line += 1;
                match current.lines.next() {
                    None => {
                        self.current = None; // exhausted — advance to next file
                        continue;
                    }
                    Some(Ok(l)) => (l, current.source_file.clone(), current.line),
                    Some(Err(e)) => {
                        let src = current.source_file.clone();
                        self.current = None;
                        return Some(Err(Error::Extraction(format!("read error in {src}: {e}"))));
                    }
                }
            };
            if line.trim().is_empty() {
                continue;
            }

            // Try OpenAlex-specific format first.
            if self.content_field.as_deref() == Some("abstract_inverted_index") {
                let work: OpenAlexWork = match serde_json::from_str(&line) {
                    Ok(w) => w,
                    Err(_) => {
                        self.skips.add(SKIP_NOT_JSON);
                        continue;
                    }
                };
                if let Some(mut doc) = format_openalex_work(&work) {
                    doc.source_file = Some(source_file.clone());
                    self.pending.push_back(doc);
                    continue;
                }
                self.skips.add(SKIP_NO_TEXT);
                continue;
            }

            // Generic JSONL parsing.
            let mut obj: serde_json::Value = match serde_json::from_str(&line) {
                Ok(v) => v,
                Err(_) => {
                    self.skips.add(SKIP_NOT_JSON);
                    continue;
                }
            };
            for join in &mut self.joins {
                join.apply(&mut obj);
            }

            let mut spans = None;
            let content = if let Some(field) = &self.content_tokens {
                match tokens_text(&obj, field, self.token_labels.as_deref()) {
                    Ok((text, found)) => {
                        spans = found;
                        text
                    }
                    Err(reason) => {
                        self.skips.add(reason);
                        continue;
                    }
                }
            } else if let Some(template) = &self.content_template {
                match template.render(|f| obj.get(f).cloned()) {
                    Ok(text) => text,
                    Err(reason) => {
                        self.skips.add(reason);
                        continue;
                    }
                }
            } else {
                let content = self
                    .content_field
                    .as_ref()
                    .and_then(|f| obj.get(f))
                    .and_then(|v| v.as_str())
                    .or_else(|| obj.get("content").and_then(|v| v.as_str()))
                    .or_else(|| obj.get("text").and_then(|v| v.as_str()));
                match content {
                    Some(c) if !c.trim().is_empty() => c.to_string(),
                    Some(_) => {
                        self.skips.add(SKIP_EMPTY_TEXT);
                        continue;
                    }
                    None => {
                        self.skips.add(SKIP_NO_TEXT);
                        continue;
                    }
                }
            };

            let title = self
                .title_field
                .as_ref()
                .and_then(|f| obj.get(f))
                .and_then(|v| v.as_str())
                .or_else(|| obj.get("title").and_then(|v| v.as_str()))
                .map(|s| s.to_string());

            // A string `id`, or an integer one (GitHub's `number`, FiNER's
            // `id`); with neither, the file and line name the record, where
            // every such record had been `unknown` (recipe hardening,
            // 2026-11-07).
            let id = obj
                .get("id")
                .and_then(|v| match v {
                    serde_json::Value::String(s) => Some(s.clone()),
                    serde_json::Value::Number(n) if n.is_i64() || n.is_u64() => Some(n.to_string()),
                    _ => None,
                })
                .unwrap_or_else(|| format!("{source_file}:{line_no}"));

            // Pass-through metadata: strip out the fields we already
            // copied onto the ExtractedDoc (content / title / url) and
            // keep the rest as a metadata object so downstream
            // ChunkFilter predicates (see ChunkFilter::metadata_in /
            // metadata_compare) can reach them. `id` stays: the index
            // keys a document by its url when it has one, so the
            // record's own id survives only here, where a recipe's
            // `change.document.id` reads it.
            let Some(source) = stated_source(&obj, &id) else {
                self.skips.add(SKIP_HALF_STATED);
                continue;
            };
            let metadata = match obj.as_object() {
                Some(map) => {
                    let mut filtered = serde_json::Map::new();
                    for (k, v) in map {
                        if Some(k) == self.content_tokens.as_ref()
                            || Some(k) == self.token_labels.as_ref()
                        {
                            continue;
                        }
                        match k.as_str() {
                            "content" | "title" | "url" | "text" => continue,
                            STATED_SHA256 | STATED_EXTRACTOR
                                if matches!(source, super::DocSource::Hashed { .. }) =>
                            {
                                continue
                            }
                            _ => {
                                filtered.insert(k.clone(), v.clone());
                            }
                        }
                    }
                    if self.many_files && !filtered.contains_key("source_file") {
                        filtered.insert("source_file".into(), source_file.clone().into());
                    }
                    if let Some(spans) = spans.take().filter(|s: &Vec<_>| !s.is_empty()) {
                        filtered.insert("spans".into(), serde_json::Value::Array(spans));
                    }
                    if filtered.is_empty() {
                        None
                    } else {
                        Some(serde_json::Value::Object(filtered))
                    }
                }
                None => None,
            };

            self.pending.push_back(ExtractedDoc {
                title,
                content,
                url: obj
                    .get("url")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
                source_id: id,
                metadata,
                source_file: Some(source_file),
                embed_text: None,
                source: source,
            });
        }
    }
}

use corpus_index::index::{
    STAGED_EXTRACTOR as STATED_EXTRACTOR, STAGED_SOURCE_SHA256 as STATED_SHA256,
};

/// A record's text from its list of tokens, and with `labels` its labelled
/// spans as metadata (`{text, label, start, end}`, code points). `Err` is the
/// skip reason, naming the field.
fn tokens_text(
    obj: &serde_json::Value,
    field: &str,
    labels: Option<&str>,
) -> std::result::Result<(String, Option<Vec<serde_json::Value>>), super::SkipReason> {
    let strings = |name: &str| -> Option<Vec<&str>> {
        obj.get(name)?
            .as_array()?
            .iter()
            .map(|v| v.as_str())
            .collect()
    };
    let tokens = strings(field).ok_or_else(|| {
        super::SkipReason::from(format!(
            "content_tokens field `{field}` is missing or not a list of strings"
        ))
    })?;
    let (text, ranges) = super::tokens::detokenize(&tokens);
    if text.trim().is_empty() {
        return Err(SKIP_EMPTY_TEXT.into());
    }
    let Some(name) = labels else {
        return Ok((text, None));
    };
    let tags = strings(name)
        .filter(|t| t.len() == tokens.len())
        .ok_or_else(|| {
            super::SkipReason::from(format!(
                "token_labels field `{name}` is not one string label a token"
            ))
        })?;
    let (found, strays) = super::tokens::spans(&ranges, &tags).map_err(super::SkipReason::from)?;
    if strays > 0 {
        tracing::debug!(strays, "token labels: an I- label opened a span");
    }
    let chars: Vec<char> = text.chars().collect();
    let spans = found
        .into_iter()
        .map(|s| {
            serde_json::json!({
                "text": chars[s.start..s.end].iter().collect::<String>(),
                "label": s.label,
                "start": s.start,
                "end": s.end,
            })
        })
        .collect();
    Ok((text, Some(spans)))
}

/// How many records [`check_first_records`] reads.
const PROBE_RECORDS: usize = 20;

/// The refusal a jsonl source earns from its first records, read without the
/// rest (recipe-format batch, 2026-11-07; RECIPES.md gap 2): a
/// `content_field` that the first records hold and never as a string. FiNER's
/// `tokens` is a list, so install read the whole file and skipped every
/// record; `validate` had passed it, as a field's type shows only in a
/// record. Only the first file of a directory is read, and a record that
/// lacks the field says nothing.
pub(crate) fn check_first_records(path: &Path, content_field: &str) -> Result<()> {
    let Some(first) = collect_jsonl_files(path)?.into_iter().next() else {
        return Ok(());
    };
    let file = File::open(&first)
        .map_err(|e| Error::Extraction(format!("Failed to open {}: {e}", first.display())))?;
    let reader: Box<dyn BufRead> = if first.extension().and_then(|e| e.to_str()) == Some("gz") {
        Box::new(BufReader::new(flate2::read::GzDecoder::new(file)))
    } else {
        Box::new(BufReader::new(file))
    };
    let (mut read, mut holding, mut strings) = (0usize, 0usize, 0usize);
    let mut kind = "";
    for line in reader.lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        read += 1;
        if let Ok(obj) = serde_json::from_str::<serde_json::Value>(&line) {
            match obj.get(content_field) {
                None | Some(serde_json::Value::Null) => {}
                Some(serde_json::Value::String(_)) => {
                    holding += 1;
                    strings += 1;
                }
                Some(v) => {
                    holding += 1;
                    if kind.is_empty() {
                        kind = match v {
                            serde_json::Value::Array(_) => "a list",
                            serde_json::Value::Object(_) => "an object",
                            serde_json::Value::Number(_) => "a number",
                            _ => "a boolean",
                        };
                    }
                }
            }
        }
        if read >= PROBE_RECORDS {
            break;
        }
    }
    if holding > 0 && strings == 0 {
        return Err(Error::Extraction(format!(
            "content_field `{content_field}` is {kind} in the first {read} record(s) of {},              never a string: jsonl reads text only from a string field, so every record              would be skipped. content_template = \"{{{content_field}}}\" renders a list \
             of strings joined by spaces",
            first.display()
        )));
    }
    Ok(())
}

// The reasons a line is skipped, as the ingest reports them.
const SKIP_NOT_JSON: &str = "line is not JSON";
const SKIP_NO_TEXT: &str = "record has no text field, or it is not a string";
const SKIP_EMPTY_TEXT: &str = "record's text is empty";
const SKIP_HALF_STATED: &str = "record states only one of source_sha256 / extractor";

/// A line stating both keys is `Hashed`; a line stating neither is a
/// `Record`. A line stating one, or a hash that is not 64 lowercase hex, is
/// refused by name (`None`) rather than demoted to a record.
fn stated_source(obj: &serde_json::Value, id: &str) -> Option<super::DocSource> {
    let sha = obj.get(STATED_SHA256).and_then(|v| v.as_str());
    let extractor = obj.get(STATED_EXTRACTOR).and_then(|v| v.as_str());
    match (sha, extractor) {
        (None, None) => Some(super::DocSource::Record),
        (Some(sha), Some(extractor)) => match kernel_types::Sha256Hash::from_hex(sha) {
            Some(sha256) => Some(super::DocSource::Hashed {
                sha256,
                extractor: extractor.to_string(),
            }),
            None => {
                tracing::warn!(
                    id,
                    sha,
                    "jsonl: stated source_sha256 is not a sha256; line refused"
                );
                None
            }
        },
        _ => {
            tracing::warn!(
                id,
                "jsonl: a line states only one of source_sha256 / extractor; refused"
            );
            None
        }
    }
}

// ─── OpenAlex-specific types ──────────────────────────────────

#[derive(Deserialize)]
struct OpenAlexWork {
    id: Option<String>,
    title: Option<String>,
    publication_year: Option<i32>,
    doi: Option<String>,
    cited_by_count: Option<i32>,
    abstract_inverted_index: Option<serde_json::Value>,
    authorships: Option<Vec<Authorship>>,
}

#[derive(Deserialize)]
struct Authorship {
    author: Option<AuthorInfo>,
}

#[derive(Deserialize)]
struct AuthorInfo {
    display_name: Option<String>,
}

fn format_openalex_work(work: &OpenAlexWork) -> Option<ExtractedDoc> {
    // Filter: year >= 2010 and has abstract.
    let year = work.publication_year?;
    if year < 2010 {
        return None;
    }
    let abstract_text = work
        .abstract_inverted_index
        .as_ref()
        .and_then(reconstruct_abstract)?;
    if abstract_text.is_empty() {
        return None;
    }

    let title = work.title.as_deref().unwrap_or("Untitled").to_string();
    let authors = work
        .authorships
        .as_ref()
        .map(|a| {
            a.iter()
                .filter_map(|a| a.author.as_ref()?.display_name.as_deref())
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();
    let doi = work.doi.as_deref().unwrap_or("");
    let cited_by = work.cited_by_count.unwrap_or(0);

    let mut content = String::new();
    if !authors.is_empty() {
        content.push_str(&format!("Authors: {authors}\n"));
    }
    content.push_str(&format!("Year: {year} | Cited by: {cited_by}"));
    if !doi.is_empty() {
        content.push_str(&format!(" | DOI: {doi}"));
    }
    content.push_str(&format!("\n\n{abstract_text}"));

    let source_id = work
        .id
        .as_deref()
        .unwrap_or(&title)
        .replace("https://openalex.org/", "");

    Some(ExtractedDoc {
        title: Some(title),
        content,
        url: work.doi.clone(),
        source_id,
        metadata: Some(serde_json::json!({
            "year": year,
            "cited_by_count": cited_by,
        })),
        source_file: None,
        embed_text: None,
        source: super::DocSource::Record,
    })
}

// `reconstruct_abstract` lives in `super::reconstruct_abstract` (extractors/mod.rs)
// so both the JSONL and Parquet extractors can use it.
use super::reconstruct_abstract;

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn parse_openalex_jsonl() {
        let dir = tempfile::tempdir().unwrap();
        let file_path = dir.path().join("works.jsonl");
        let mut f = File::create(&file_path).unwrap();

        // Valid record with abstract.
        writeln!(
            f,
            r#"{{"id":"https://openalex.org/W123","title":"Test Paper","publication_year":2020,"doi":"10.1234/test","cited_by_count":42,"abstract_inverted_index":{{"This":[0],"is":[1],"a":[2],"test":[3],"abstract.":[4]}},"authorships":[{{"author":{{"display_name":"Jane Doe"}}}}]}}"#
        )
        .unwrap();

        // Record too old -- should be filtered.
        writeln!(
            f,
            r#"{{"id":"https://openalex.org/W456","title":"Old Paper","publication_year":2005,"abstract_inverted_index":{{"old":[0]}},"authorships":[]}}"#
        )
        .unwrap();

        // Record without abstract -- should be filtered.
        writeln!(
            f,
            r#"{{"id":"https://openalex.org/W789","title":"No Abstract","publication_year":2022,"authorships":[]}}"#
        )
        .unwrap();

        let extractor = JsonlExtractor {
            content_field: Some("abstract_inverted_index".to_string()),
            content_template: None,
            title_field: Some("title".to_string()),
            filter: None,
            decompress: None,
            ..JsonlExtractor::new()
        };
        let docs: Vec<_> = extractor
            .extract(&file_path)
            .unwrap()
            .collect::<std::result::Result<Vec<_>, _>>()
            .unwrap();

        assert_eq!(docs.len(), 1);
        assert_eq!(docs[0].title.as_deref(), Some("Test Paper"));
        assert!(docs[0].content.contains("Jane Doe"));
        assert!(docs[0].content.contains("This is a test abstract."));
        assert!(docs[0].content.contains("2020"));
    }

    #[test]
    fn parse_generic_jsonl() {
        let dir = tempfile::tempdir().unwrap();
        let file_path = dir.path().join("data.jsonl");
        let mut f = File::create(&file_path).unwrap();
        writeln!(
            f,
            r#"{{"id":"1","title":"Doc One","content":"Content of doc one."}}"#
        )
        .unwrap();
        writeln!(
            f,
            r#"{{"id":"2","title":"Doc Two","content":"Content of doc two."}}"#
        )
        .unwrap();
        writeln!(f, r#"{{"id":"3","content":""}}"#).unwrap(); // empty content, skipped

        let extractor = JsonlExtractor::new();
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

    /// Failing input, named: a record with both `url` and `id`. The index
    /// keys the document by its url, so the id must ride in the metadata
    /// or a recipe's `change.document.id = "id"` reads nothing.
    #[test]
    fn record_id_passes_through_as_metadata() {
        let dir = tempfile::tempdir().unwrap();
        let file_path = dir.path().join("data.jsonl");
        let mut f = File::create(&file_path).unwrap();
        writeln!(
            f,
            r#"{{"id":"ev-7","url":"https://x/issues/1","thread":1,"content":"closed"}}"#
        )
        .unwrap();
        let docs: Vec<_> = JsonlExtractor::new()
            .extract(&file_path)
            .unwrap()
            .collect::<std::result::Result<Vec<_>, _>>()
            .unwrap();
        let meta = docs[0].metadata.as_ref().expect("metadata");
        assert_eq!(meta["id"], "ev-7");
        assert_eq!(meta["thread"], 1);
        assert!(meta.get("url").is_none() && meta.get("content").is_none());
    }

    /// A staged line stating its source is `Hashed`; one stating nothing is a
    /// `Record`; one stating half, or a malformed hash, is refused, not demoted.
    #[test]
    fn a_stated_source_is_hashed_and_a_half_statement_is_refused() {
        let sha = kernel_types::Sha256Hash::of(b"pdf bytes");
        let dir = tempfile::tempdir().unwrap();
        let file_path = dir.path().join("staged.jsonl");
        let mut f = File::create(&file_path).unwrap();
        let lines = [
            format!(r#"{{"id":"a","content":"x","source_sha256":"{sha}","extractor":"s@1"}}"#),
            r#"{"id":"b","content":"y"}"#.to_string(),
            r#"{"id":"c","content":"z","source_sha256":"ABC","extractor":"s@1"}"#.to_string(),
            r#"{"id":"d","content":"w","extractor":"s@1"}"#.to_string(),
        ];
        for l in &lines {
            writeln!(f, "{l}").unwrap();
        }
        let docs: Vec<_> = JsonlExtractor::new()
            .extract(&file_path)
            .unwrap()
            .collect::<std::result::Result<Vec<_>, _>>()
            .unwrap();
        let ids: Vec<&str> = docs.iter().map(|d| d.source_id.as_str()).collect();
        assert_eq!(ids, ["a", "b"], "c and d are refused by name");
        let stated = super::super::DocSource::Hashed {
            sha256: sha,
            extractor: "s@1".into(),
        };
        assert_eq!(docs[0].source, stated);
        assert!(docs[0]
            .metadata
            .as_ref()
            .unwrap()
            .get("source_sha256")
            .is_none());
        assert_eq!(docs[1].source, super::super::DocSource::Record);
    }

    #[test]
    fn reconstruct_abstract_works() {
        let idx = serde_json::json!({
            "Machine": [0],
            "learning": [1],
            "is": [2],
            "great.": [3]
        });
        let text = reconstruct_abstract(&idx).unwrap();
        assert_eq!(text, "Machine learning is great.");
    }

    #[test]
    fn parse_gzipped_jsonl() {
        let dir = tempfile::tempdir().unwrap();
        let file_path = dir.path().join("data.jsonl.gz");

        let f = File::create(&file_path).unwrap();
        let mut encoder = flate2::write::GzEncoder::new(f, flate2::Compression::fast());
        writeln!(
            encoder,
            r#"{{"id":"1","title":"Compressed","content":"Compressed content."}}"#
        )
        .unwrap();
        encoder.finish().unwrap();

        let extractor = JsonlExtractor {
            content_field: None,
            content_template: None,
            title_field: None,
            filter: None,
            decompress: Some("gzip".to_string()),
            ..JsonlExtractor::new()
        };
        let docs: Vec<_> = extractor
            .extract(&file_path)
            .unwrap()
            .collect::<std::result::Result<Vec<_>, _>>()
            .unwrap();

        assert_eq!(docs.len(), 1);
        assert_eq!(docs[0].title.as_deref(), Some("Compressed"));
    }

    #[test]
    fn directory_source_walks_all_jsonl_files() {
        // #6 regression: `local_file` pointing at a *directory* must walk
        // the .jsonl files inside it (the recipe author phrases the source
        // as a "folder"), not open the dir fd and spin forever on EISDIR.
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("a.jsonl"),
            "{\"id\":\"1\",\"title\":\"A\",\"content\":\"alpha\"}\n",
        )
        .unwrap();
        std::fs::write(
            dir.path().join("b.jsonl"),
            "{\"id\":\"2\",\"title\":\"B\",\"content\":\"beta\"}\n",
        )
        .unwrap();
        // A non-JSONL sibling must be ignored, not fed to the parser.
        std::fs::write(dir.path().join("README.txt"), "ignore me").unwrap();

        let extractor = JsonlExtractor::new();
        let docs: Vec<_> = extractor
            .extract(dir.path())
            .unwrap()
            .collect::<std::result::Result<Vec<_>, _>>()
            .unwrap();

        assert_eq!(docs.len(), 2, "both .jsonl files walked; .txt ignored");
        // Sorted order: a.jsonl then b.jsonl. Each doc is stamped with its
        // originating file so the ingest loop's boundary tracking works.
        assert_eq!(docs[0].title.as_deref(), Some("A"));
        assert_eq!(docs[0].source_file.as_deref(), Some("a.jsonl"));
        assert_eq!(docs[1].title.as_deref(), Some("B"));
        assert_eq!(docs[1].source_file.as_deref(), Some("b.jsonl"));
    }

    #[test]
    fn directory_with_no_jsonl_files_fails_cleanly() {
        // A folder with nothing matching must error up front — not yield an
        // empty corpus, and never the old EISDIR runaway.
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("notes.txt"), "nope").unwrap();

        let extractor = JsonlExtractor::new();
        let err = match extractor.extract(dir.path()) {
            Ok(_) => panic!("expected an error for a directory with no .jsonl files"),
            Err(e) => e,
        };
        assert!(
            err.to_string().contains("no .jsonl"),
            "expected a clean no-jsonl error, got: {err}"
        );
    }

    #[test]
    fn read_error_terminates_iterator() {
        // Fix A: a hard read error (here, a file claiming to be gzip but
        // holding plain bytes) is surfaced ONCE, then the iterator ends.
        // Before, a read error was re-yielded on every `next()`, so the
        // ingest skip-loop never terminated.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("corrupt.jsonl.gz");
        std::fs::write(&path, b"this is not gzip data").unwrap();

        let extractor = JsonlExtractor {
            content_field: None,
            content_template: None,
            title_field: None,
            filter: None,
            decompress: Some("gzip".to_string()),
            ..JsonlExtractor::new()
        };
        let mut iter = extractor.extract(&path).unwrap();
        // First poll: the decode error surfaces.
        assert!(
            matches!(iter.next(), Some(Err(_))),
            "read error surfaces once"
        );
        // Second poll: terminated, not the same error forever.
        assert!(
            iter.next().is_none(),
            "iterator terminates after a read error"
        );
    }
}
