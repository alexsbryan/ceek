// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the host plugs into its corpus engine before it serves an install
//! (cec-rc1-reach; zoracite orders/rc1-root-causes, row rc1-reach).
//!
//! - **The per-format extractors the engine's seam expects.** A recipe
//!   `[extract] type = "custom", kind = "pdf" | "epub" | "docx"` dispatches
//!   each file to the extractor registered for its kind. ceek-serve
//!   registered none, so the host refused every such install (`No custom
//!   extractor registered for kind 'pdf'`; zoracite's RCA-draw). The readers
//!   are `sovereign_tools_base::local_corpus::extract_stage`'s, forward from
//!   commonwealth-ai. A file that gives no text (a scanned PDF: OCR is not
//!   in this build) is a failed document with that reason, never skipped
//!   silently.
//! - **The longest embedding input its model takes**, in bytes, from the
//!   context the host declares for its provider in tokens, less what the
//!   input preparation adds (the document instruction, the end-of-sequence
//!   marker) and a margin for the tokenizer's own markers. A byte-level
//!   tokenizer never makes more tokens than bytes, so an input at most this
//!   long fits. Ingest splits a longer chunk before embedding it
//!   (`corpus_engine::engine::embed_limit`), so one never fails an install.

use std::path::Path;
use std::sync::Arc;

use corpus_engine::{CorpusEngine, CustomExtractorFn};
use oicp_types::embed_quirks::EmbedQuirks;
use sovereign_tools_base::local_corpus::extract_stage;

/// The recipe kinds this host extracts, each read through the reader for
/// the extension of the same name.
pub const EXTRACTED_KINDS: [&str; 3] = ["pdf", "epub", "docx"];

/// Tokens the tokenizer may add on its own (a beginning marker, a dummy
/// prefix), beyond what the input preparation adds.
const TOKENIZER_MARGIN: usize = 16;

/// Register the per-format extractors and declare the embed input limit.
pub fn plug(engine: &CorpusEngine, context_tokens: u32, quirks: Option<&EmbedQuirks>) {
    for kind in EXTRACTED_KINDS {
        engine.register_extractor(kind, extractor(kind));
    }
    let limit = embed_input_limit(context_tokens, quirks);
    engine.set_embed_input_limit(limit);
    tracing::info!(
        kinds = ?EXTRACTED_KINDS,
        context_tokens,
        embed_input_limit_bytes = limit,
        "ceek-serve: the per-format extractors registered and the embed input limit declared"
    );
}

/// The `kind` extractor: the file's text through the reader for `kind`.
pub fn extractor(kind: &'static str) -> CustomExtractorFn {
    Arc::new(move |path: &Path| {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        if ext != kind {
            return Err(corpus_engine::Error::Extraction(format!(
                "the {kind} extractor was handed a .{ext} file"
            )));
        }
        let text = extract_stage::extract_text(path).map_err(corpus_engine::Error::Extraction)?;
        if text.trim().is_empty() {
            return Err(corpus_engine::Error::Extraction(format!(
                "{kind}: no text layer (OCR is not in this build)"
            )));
        }
        Ok(text)
    })
}

/// The longest embedding input in bytes for a model with `context_tokens`.
pub fn embed_input_limit(context_tokens: u32, quirks: Option<&EmbedQuirks>) -> usize {
    let prepared = quirks.map_or(0, |q| {
        q.document_instruction.len() + q.eos_token.as_deref().map_or(0, str::len)
    });
    (context_tokens as usize).saturating_sub(prepared + TOKENIZER_MARGIN)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_limit_leaves_room_for_what_preparation_adds() {
        let qwen = EmbedQuirks::qwen3_embedding();
        let added = qwen.document_instruction.len() + qwen.eos_token.as_deref().map_or(0, str::len);
        assert_eq!(embed_input_limit(8192, None), 8192 - TOKENIZER_MARGIN);
        assert_eq!(
            embed_input_limit(8192, Some(&qwen)),
            8192 - TOKENIZER_MARGIN - added
        );
        println!(
            "qwen3: {} bytes of preparation; limit {}",
            added,
            embed_input_limit(8192, Some(&qwen))
        );
    }

    #[test]
    fn an_extractor_refuses_a_file_of_another_kind() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.txt");
        std::fs::write(&path, "text").unwrap();
        let refused = extractor("pdf")(&path).unwrap_err().to_string();
        assert!(refused.contains(".txt"), "{refused}");
    }
}
