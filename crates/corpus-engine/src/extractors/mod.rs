// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/corpus-engine/src/extractors/mod.rs@4b029d3d0
//
// Campaign cut (lift-engine, first slice): the 29 extractor submodule
// declarations (plus the `markdown`/`treesitter`-gated ones) are deferred to
// lift-source — the 34 format families, 17k lines, are that row's slice
// (LIVE_INVENTORY "Extraction"). What lands here is the shared vocabulary
// every later row names: `ExtractedDoc`, the `Extractor` trait, `DocSource`
// (re-exported from the corpus-index leaf), the three shared title/text
// utilities, and the `strip_html` re-export from the sections leaf. The
// utilities are `pub(crate)` and warn dead until the families land; they
// stay verbatim because their home is this file.
//
// Landed (lift-source): the submodule declarations below, verbatim from
// upstream, with the families that do not land cut by name. Still out,
// each with its row:
//
// - `code` landed 2026-11-07 behind the `code` feature, with C and
//   C++ grammars added (operator, OPEN_LAYERS §10.1, ahead of E1). The SCIP
//   half of E1 is still not lifted.
// - `tabular_atoms` — its output IS the `enrichment::atlas::atoms` /
//   `enrichment::pipeline::atlas` vocabulary (lift-reader); there is no
//   extractor left if the atoms are cut. Lands beside them.
// - `described_asset`, `docx`, `xlsx` — the described-asset vertical: the
//   dispatcher and its two in-tree sub-extractors are constructed only
//   through the `AssetSubExtractorRegistry` and the `crate::asset_store`
//   handle, and asset_store is on the LIVE_INVENTORY drop list ("p4 /
//   drop"); the dispatcher's atom/edge sidecars also reach
//   `enrichment::atlas` (lift-reader). Lands beside the store decision and
//   the atoms. The email extractor's optional attachment dispatch rides
//   the same vertical — cut at its sites in `email_rfc5322.rs`.
// - `column_aware` — landed (lift-engine, the recipe-hub slice) as the two
//   serde shapes the recipe names; its extractor half reads the same
//   enrichment::atlas atoms as `tabular_atoms` and lands with them.

#[cfg(feature = "code")]
pub mod code;
#[cfg(feature = "markdown")]
pub mod markdown;
#[cfg(feature = "markdown")]
pub mod markdown_types;

pub mod alignment_workspace;
pub mod anthropic_export;
pub mod chatgpt_export;
pub mod column_aware;
pub mod csv;
pub mod custom_file;
mod email_base_subject;
mod email_embedded;
mod email_parties;
pub mod email_rfc5322;
mod email_segments;
// 2026-12-21: Word, PowerPoint and Excel files, for `files`.
pub mod office;
// 2026-12-21: rows as text, and a saved web page as text, for `files`.
mod tables;
mod web_page;
// Recipe-format Addition (2026-12-20): a folder of mixed files, each read by
// the reader for its kind.
pub mod files;
pub mod gutenberg_catalog;
pub mod html;
pub mod html_sections;
pub mod json;
pub mod json_api;
pub mod json_kinds;
pub mod parquet;
pub mod plaintext;
pub mod wikipedia_api_article;
pub mod wikipedia_catalog;
pub mod wikipedia_jsonl;
pub mod wikipedia_structured;
pub mod wikipedia_types;
pub mod xml;
pub mod xml_sections;
// Recipe hardening (2026-11-07): a one-file zip read through its member, or
// the member `[acquire] member` names (second batch).
pub(crate) mod zip_member;
// Recipe-format Addition (2026-11-07, second batch): `content_template`.
pub mod template;
// Recipe-format Additions (2026-11-07, third batch): a jsonl record's tokens
// and their labels, and fields joined from another file by key.
pub mod join;
pub mod tokens;

use crate::error::Result;

/// A raw document extracted from a source, before chunking.
#[derive(Debug, Clone)]
pub struct ExtractedDoc {
    pub title: Option<String>,
    pub content: String,
    pub url: Option<String>,
    pub source_id: String,
    pub metadata: Option<serde_json::Value>,
    /// The source file this document came from (filename only, e.g.
    /// `"train-00021-of-00041.parquet"`). Set by multi-shard extractors
    /// (HuggingFace parquet, JSONL splits) to enable per-file progress
    /// tracking and collaborative ingestion.  `None` for single-file sources.
    pub source_file: Option<String>,
    /// Optional override for the text used to compute the chunk's vector
    /// embedding. When `Some`, the ingest pipeline embeds this string
    /// instead of `content` (FTS still indexes the full `content`). Only
    /// honored when the configured chunker yields exactly one chunk for
    /// the document — i.e. paired with `passthrough` chunking. Used by
    /// the StackExchange `question_with_answers` mode to embed a
    /// purpose-built breadth summary (question title + first sentence of
    /// each answer) instead of the multi-thousand-token full thread,
    /// which would silently truncate to the embedding model's context
    /// window. `None` for the common case.
    pub embed_text: Option<String>,
    /// Where the bytes came from, as the stored text's record says it:
    /// `File(path)` for one file the extractor read whole, `Hashed` when a
    /// front door states the hash and its own extractor, `Record` for one
    /// record among many in a file. Required, so every extractor decides.
    pub source: DocSource,
}

pub use corpus_index::index::DocSource;

/// Trait for extracting documents from source data.
pub trait Extractor: Send + Sync {
    /// Parse the source and return an iterator of extracted documents.
    /// The iterator must be `Send` so the engine can hold it across
    /// `.await` points inside `tokio::spawn`-ed ingest tasks.
    fn extract(
        &self,
        source_path: &std::path::Path,
    ) -> Result<Box<dyn Iterator<Item = Result<ExtractedDoc>> + Send>>;

    /// [`Self::extract`], counting into `skips` each record the extractor
    /// read and made no document of (an unparseable line, a record with no
    /// text), by reason. The ingest reports the count and an all-skipped
    /// source fails, where a quiet skip had looked like an empty corpus
    /// (recipe hardening, 2026-11-07). An extractor that does not count
    /// reads as before.
    fn extract_counted(
        &self,
        source_path: &std::path::Path,
        skips: &SkipTally,
    ) -> Result<Box<dyn Iterator<Item = Result<ExtractedDoc>> + Send>> {
        let _ = skips;
        self.extract(source_path)
    }
}

/// Records an extractor read but made no document of, by reason: shared by
/// an extractor's iterators and read by the ingest when they are done.
#[derive(Debug, Clone, Default)]
pub struct SkipTally(std::sync::Arc<std::sync::Mutex<std::collections::BTreeMap<SkipReason, u64>>>);

/// A skip reason: a fixed phrase, or one naming a field (a content template's
/// missing field, 2026-11-07's second batch).
pub type SkipReason = std::borrow::Cow<'static, str>;

impl SkipTally {
    pub fn add(&self, reason: impl Into<SkipReason>) {
        if let Ok(mut m) = self.0.lock() {
            *m.entry(reason.into()).or_insert(0) += 1;
        }
    }

    /// Each reason and its count, in reason order.
    pub fn counts(&self) -> Vec<(String, u64)> {
        self.0
            .lock()
            .map(|m| m.iter().map(|(k, v)| (k.to_string(), *v)).collect())
            .unwrap_or_default()
    }

    pub fn total(&self) -> u64 {
        self.counts().iter().map(|(_, n)| n).sum()
    }
}

// ─── Shared Utilities ─────────────────────────────────────────

/// Convert a title or label into a URL-safe slug.
pub(crate) fn slug(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .split('-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

/// Collapse newlines and truncate `body` to at most `max` characters,
/// appending an ellipsis when truncated. Used as the fallback document
/// title for untitled conversations — shared by the chat-export
/// extractors ([`anthropic_export`], [`chatgpt_export`]) so both render
/// an identical legible title in retrieval surfaces. Character-aware
/// (not byte-aware) so multibyte titles never split mid-codepoint.
pub(crate) fn short_summary(body: &str, max: usize) -> String {
    let cleaned: String = body
        .chars()
        .map(|c| if c == '\n' { ' ' } else { c })
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.chars().count() <= max {
        return trimmed.to_string();
    }
    let cut: String = trimmed.chars().take(max).collect();
    format!("{}…", cut.trim_end())
}

/// Reconstruct text from an OpenAlex inverted-index JSON value.
///
/// OpenAlex encodes abstracts as `{ "word": [pos1, pos2], ... }` where
/// positions indicate word order. This function sorts by position and
/// joins the words with spaces to recover the original text.
///
/// Shared between the JSONL extractor (which reads the field from JSON)
/// and the Parquet extractor (which reads it as a string column and
/// parses it).
pub(crate) fn reconstruct_abstract(inverted_index: &serde_json::Value) -> Option<String> {
    let obj = inverted_index.as_object()?;
    let mut words: Vec<(usize, &str)> = Vec::new();
    for (word, positions) in obj {
        if let Some(arr) = positions.as_array() {
            for pos in arr {
                if let Some(idx) = pos.as_u64() {
                    words.push((idx as usize, word.as_str()));
                }
            }
        }
    }
    if words.is_empty() {
        return None;
    }
    words.sort_by_key(|(idx, _)| *idx);
    let text: String = words.iter().map(|(_, w)| *w).collect::<Vec<_>>().join(" ");
    Some(text)
}

// The one implementation lives in the leaf svrn links too.
pub use corpus_engine_sections::strip::strip_html;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slug_basic() {
        assert_eq!(slug("Hello World"), "hello-world");
        assert_eq!(slug("Test 123!"), "test-123");
        assert_eq!(slug("a--b"), "a-b");
    }
}
