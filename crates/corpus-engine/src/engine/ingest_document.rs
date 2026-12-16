// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/corpus-engine/src/engine/ingest_document.rs@4b029d3d0
//! One document's words read, stored and listed, for the ingest loop: moved
//! out of `engine::ingest` whole so that file stays under its ceiling.

use kernel_types::Sha256Hash;

use crate::error::Result;
use crate::extractors::ExtractedDoc;
use crate::index::TextWriter;
use crate::recipe_documents::DeclaredMetadata;

use super::document_ledger::DocumentLedger;
use super::ingest_helpers::canonical_content;

/// `doc` read through its declared format (v0.6 §2.13, §2.14), stored with
/// the places its spans are located by, and listed ready: the words to chunk and the stored text's name.
/// A document its declared format does not read is listed failed, stores
/// nothing, and is `None`.
pub(super) fn store_read(
    texts: &mut TextWriter,
    declared: &DeclaredMetadata,
    documents: &mut DocumentLedger,
    corpus_id: &str,
    strip_think_blocks: bool,
    doc: &ExtractedDoc,
    named: &str,
    ordinal: u32,
) -> Result<Option<(String, Option<Sha256Hash>)>> {
    // `[corpus] strip_think_blocks = false` (2026-11-07) keeps a text that
    // quotes the tags as written.
    let content = canonical_content(&doc.content, strip_think_blocks);
    let read = match declared.read(&content, named, &doc.source) {
        Ok(read) => read,
        Err(e) => {
            let source = documents.failed(declared, &e);
            tracing::warn!(
                corpus = %corpus_id,
                source = source.as_deref().unwrap_or("(unnamed)"),
                error = %e,
                "skipping document: declared format does not read it"
            );
            return Ok(None);
        }
    };
    let text_sha256 = texts.store_document_located(
        declared.input(
            &read.text,
            named,
            ordinal,
            &doc.source,
            doc.metadata.as_ref(),
            doc.title.as_deref(),
            doc.url.as_deref(),
        ),
        // A paged text's pages, where its extractor named them (batch 3).
        crate::recipe_documents::page_locators(doc.metadata.as_ref())?
            .or(read.locators.clone())
            .as_deref(),
    )?;
    documents.ready(declared, named, &doc.source, text_sha256);
    Ok(Some((read.text, text_sha256)))
}
