// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/corpus-engine/src/extractors/custom_file.rs@4b029d3d0
//! Wrapper extractor that delegates per-file text extraction to a
//! [`CustomExtractorFn`](crate::engine::CustomExtractorFn) registered
//! on the engine at startup.
//!
//! Used by `ExtractorConfig::Custom` so per-format heavy deps
//! (pdf-extract, lopdf, libreoffice, …) live in `sovereign-tools`
//! instead of `corpus-engine`. corpus-engine handles directory walk +
//! sort + emit; the registered closure handles bytes → text.
use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};

use super::{slug, ExtractedDoc, Extractor};
use crate::engine::CustomExtractorFn;
use crate::error::{Error, Result};

/// Resolves matched files to `ExtractedDoc`s using a runtime-registered
/// per-file extractor closure.
pub struct CustomFileExtractor {
    /// File extension to filter for (case-insensitive, no leading dot:
    /// `"pdf"`, `"epub"`, …).
    pub extension: String,
    /// Kind string used to look up the closure; round-tripped into
    /// error messages so a missing-registration surfaces with the
    /// recipe-declared key.
    pub kind: String,
    /// The closure itself, pre-resolved at construction so per-file
    /// extraction is one hashmap miss cheaper.
    pub extractor: CustomExtractorFn,
}

impl Extractor for CustomFileExtractor {
    fn extract(
        &self,
        source_path: &Path,
    ) -> Result<Box<dyn Iterator<Item = Result<ExtractedDoc>> + Send>> {
        let files = collect_files(source_path, &self.extension)?;
        Ok(Box::new(CustomFileIterator {
            files: files.into(),
            extension: self.extension.clone(),
            kind: self.kind.clone(),
            extractor: self.extractor.clone(),
        }))
    }
}

struct CustomFileIterator {
    files: VecDeque<PathBuf>,
    /// Kept for diagnostic context; the directory walk has already
    /// applied the filter so the iterator itself doesn't re-check.
    #[allow(dead_code)]
    extension: String,
    kind: String,
    extractor: CustomExtractorFn,
}

impl Iterator for CustomFileIterator {
    type Item = Result<ExtractedDoc>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            let path = self.files.pop_front()?;
            let title = path
                .file_stem()
                .and_then(|s| s.to_str())
                .map(|s| s.to_string());
            let source_id = title
                .as_deref()
                .map(slug)
                .unwrap_or_else(|| "unknown".to_string());
            match (self.extractor)(&path) {
                Ok(text) if text.trim().is_empty() => continue,
                Ok(text) => {
                    let (content, metadata) = paged(text);
                    return Some(Ok(ExtractedDoc {
                        title,
                        content,
                        url: None,
                        source_id,
                        metadata,
                        source_file: path
                            .file_name()
                            .and_then(|s| s.to_str())
                            .map(|s| s.to_string()),
                        embed_text: None,
                        source: super::DocSource::File(path.clone()),
                    }));
                }
                Err(e) => {
                    return Some(Err(Error::Extraction(format!(
                        "custom extractor '{kind}' failed: {e}",
                        kind = self.kind,
                    ))
                    .of_source(path.display())))
                }
            }
        }
    }
}

/// A registered extractor marks a page break with a form feed, as
/// `pdftotext` does (recipe-format batch 3, 2026-11-07): the pages are joined
/// by a blank line, and the metadata keeps their count and where each starts
/// in the text, in code points (`page_starts`), which the stored text's page
/// locators are made from. An empty page keeps its place. A text with no
/// form feed is one unpaged text, as before.
///
/// A page may open with a note between two ASCII SUBs (U+001A, fourth batch,
/// 2026-11-08): what of it the extractor could not read, and why (ceek-enrich's
/// pdf: glyphs that map to no character). The note is not stored as text; it
/// is listed in `unreadable_pages` as `{page, reason}`, pages counted from 1.
pub(super) fn paged(text: String) -> (String, Option<serde_json::Value>) {
    if !text.contains('\x0c') {
        return (text, None);
    }
    let mut out = String::with_capacity(text.len());
    let mut starts = Vec::new();
    let mut unreadable = Vec::new();
    let mut at = 0usize;
    for (i, page) in text.split('\x0c').enumerate() {
        if i > 0 {
            out.push_str("\n\n");
            at += 2;
        }
        starts.push(at);
        let page = match page
            .strip_prefix('\u{1a}')
            .and_then(|p| p.split_once('\u{1a}'))
        {
            Some((reason, rest)) => {
                unreadable.push(serde_json::json!({"page": i + 1, "reason": reason}));
                rest
            }
            None => page,
        };
        out.push_str(page);
        at += page.chars().count();
    }
    // pdftotext ends the last page with a form feed: no page follows it.
    if text.ends_with('\x0c') && starts.len() > 1 {
        starts.pop();
        out.truncate(out.len() - 2);
    }
    let mut meta = serde_json::json!({"pages": starts.len(), "page_starts": starts});
    if !unreadable.is_empty() {
        meta["unreadable_pages"] = serde_json::Value::Array(unreadable);
    }
    (out, Some(meta))
}

fn collect_files(dir: &Path, extension: &str) -> Result<Vec<PathBuf>> {
    if dir.is_file() {
        return Ok(vec![dir.to_path_buf()]);
    }
    let ext_lower = extension.to_ascii_lowercase();
    let mut files = Vec::new();
    walk(dir, &ext_lower, &mut files)?;
    files.sort();
    Ok(files)
}

fn walk(dir: &Path, ext_lower: &str, out: &mut Vec<PathBuf>) -> Result<()> {
    let entries = fs::read_dir(dir)
        .map_err(|e| Error::Extraction(format!("read_dir {}: {e}", dir.display())))?;
    for entry in entries {
        let entry = entry.map_err(|e| Error::Extraction(format!("dir entry: {e}")))?;
        let path = entry.path();
        if path.is_dir() {
            walk(&path, ext_lower, out)?;
        } else if path
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.eq_ignore_ascii_case(ext_lower))
            .unwrap_or(false)
        {
            out.push(path);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::sync::Arc;

    #[test]
    fn walks_directory_calls_closure_per_matching_file() {
        let dir = tempfile::tempdir().unwrap();
        for (name, body) in &[
            ("a.pdf", "ALPHA"),
            ("b.pdf", "BETA"),
            ("ignored.txt", "GAMMA"),
        ] {
            let p = dir.path().join(name);
            std::fs::File::create(&p)
                .unwrap()
                .write_all(body.as_bytes())
                .unwrap();
        }
        let extractor: CustomExtractorFn = Arc::new(|p: &Path| {
            let bytes = std::fs::read(p).map_err(|e| Error::Extraction(e.to_string()))?;
            Ok(String::from_utf8_lossy(&bytes).into_owned())
        });
        let ex = CustomFileExtractor {
            extension: "pdf".into(),
            kind: "pdf".into(),
            extractor,
        };
        let docs: Vec<_> = ex
            .extract(dir.path())
            .unwrap()
            .collect::<std::result::Result<Vec<_>, _>>()
            .unwrap();
        let mut texts: Vec<_> = docs.iter().map(|d| d.content.clone()).collect();
        texts.sort();
        assert_eq!(texts, vec!["ALPHA".to_string(), "BETA".to_string()]);
        assert!(docs.iter().all(|d| d.title.is_some()));
    }

    /// ceek-enrich's pdf extractor opens a page with a note between two ASCII
    /// SUBs when glyphs of it map to no character (FinanceBench's McDonald's
    /// release, fourth batch): the note is listed, never stored as text.
    #[test]
    fn a_page_s_note_is_listed_in_unreadable_pages_not_stored() {
        let (content, meta) = paged(
            "\u{1a}5 glyphs map to no characters\u{1a}\x0cRevenue\x0c\u{1a}1 glyph\u{1a}ab\x0c"
                .to_string(),
        );
        assert_eq!(content, "\n\nRevenue\n\nab");
        let meta = meta.unwrap();
        assert_eq!(meta["page_starts"], serde_json::json!([0, 2, 11]));
        assert_eq!(
            meta["unreadable_pages"],
            serde_json::json!([
                {"page": 1, "reason": "5 glyphs map to no characters"},
                {"page": 3, "reason": "1 glyph"},
            ])
        );
        let (_, plain) = paged("one\x0ctwo\x0c".to_string());
        assert!(plain.unwrap().get("unreadable_pages").is_none());
    }

    #[test]
    fn empty_result_skips_file_not_errors() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::File::create(dir.path().join("blank.pdf"))
            .unwrap()
            .write_all(b"")
            .unwrap();
        let extractor: CustomExtractorFn = Arc::new(|_p: &Path| Ok(String::new()));
        let ex = CustomFileExtractor {
            extension: "pdf".into(),
            kind: "pdf".into(),
            extractor,
        };
        let docs: Vec<_> = ex
            .extract(dir.path())
            .unwrap()
            .collect::<std::result::Result<Vec<_>, _>>()
            .unwrap();
        assert!(docs.is_empty(), "empty content must skip, not surface");
    }

    #[test]
    fn closure_error_propagates_with_kind_and_path() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::File::create(dir.path().join("bad.pdf"))
            .unwrap()
            .write_all(b"")
            .unwrap();
        let extractor: CustomExtractorFn =
            Arc::new(|_p: &Path| Err(Error::Extraction("parse panic".into())));
        let ex = CustomFileExtractor {
            extension: "pdf".into(),
            kind: "pdf".into(),
            extractor,
        };
        let mut iter = ex.extract(dir.path()).unwrap();
        let item = iter.next().expect("one item").unwrap_err();
        let msg = item.to_string();
        assert!(msg.contains("pdf"), "kind should appear: {msg}");
        assert!(msg.contains("bad.pdf"), "path should appear: {msg}");
    }
}
