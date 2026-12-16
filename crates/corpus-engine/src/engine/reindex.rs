// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/corpus-engine/src/engine/reindex.rs@4b029d3d0
//! Incremental re-index — the hot path the freshness daemon and the
//! (dropped) `CodeWatcher` call on every content change.
//!
//! Contract:
//! - Document present → extract it, delete old chunks for that
//!   `source_doc_id`, batch-embed the new chunks, insert.
//! - Batching is critical: one `embed` call per document, not one per
//!   chunk. A 300-chunk article takes one round-trip to the embed model,
//!   not 300.
//!
//! Campaign cut, named (lift-engine, the engine slice): upstream this file
//! also carries `reindex_file` (+ `build_insert_pairs`, `file_mtime_secs`)
//! — the per-source-file code path the `CodeWatcher` drives, which leans
//! on `extractors::code` (`CodeExtractor`, `is_source_file`,
//! `InsertCodeMeta`), lift-source's family (LIVE_INVENTORY §5: the old code
//! intelligence is not lifted; code is E1 on the live ontology). The path
//! returns beside that row. The bullet-scoped link rescope
//! (`rescope_outgoing_links_for_bullet`) reads through
//! `chunkers::portal_event_bullet::extract_bullet_links` — the portal
//! chunker is a pass pack (LIVE_INVENTORY "Chunkers") and returns beside
//! it; the branch is unreachable in this build because `make_chunker`
//! refuses `PortalEventBullet` before any chunk exists.

use std::time::Instant;

use crate::engine::CorpusEngine;
use crate::error::{Error, Result};
use crate::index::{code_meta_from_json, CorpusIndex, InsertChunk};
use crate::recipe::{ChunkerConfig, ExtractorConfig};

/// Outcome of a single reindex call. Carries enough information
/// for the watcher to log useful events without the caller having to
/// re-query the index.
#[derive(Debug, Clone)]
pub enum ReindexResult {
    /// File is absent — existing chunks for that path have been deleted.
    Deleted { chunks_removed_known: bool },
    /// File was re-indexed. `chunks_written` is 0 when the file is
    /// supported but contains no extractable symbols (e.g. empty).
    Updated {
        chunks_written: usize,
        elapsed_ms: u64,
    },
    /// File exists but its extension isn't in the language registry.
    /// No index state was touched.
    Skipped,
}

impl CorpusEngine {
    /// Re-index a single logical document against an existing corpus by
    /// `source_doc_id`. The freshness daemon's hot path: fetch a
    /// MediaWiki article over HTTP, hand the response body to this
    /// method, and the chunks for that article in `wikipedia` are
    /// replaced atomically.
    ///
    /// One unified function instead of two — the underlying
    /// `delete_chunks_by_source_doc` is idempotent on absent rows, so
    /// "absent → present" (initial fetch) and "present → updated"
    /// (revision refresh) collapse into the same call site. Callers
    /// that care about the transition track it externally.
    ///
    /// Contract:
    ///   - `extractor` runs against a temp file containing
    ///     `raw_content` (the existing extractor trait is
    ///     path-shaped, so we stage a temp file rather than refactor
    ///     the trait for one new caller).
    ///   - The extractor's per-doc metadata JSON is preserved on
    ///     each chunk, with one transformation: when
    ///     `chunker == PortalEventBullet`, the chunk's
    ///     `outgoing_links` are replaced by the wikilinks that
    ///     actually appear in *that bullet* — so the per-chunk
    ///     `outbound_links` field is bullet-scoped, not section-scoped.
    ///     (Campaign cut, named above: the rescope returns beside the
    ///     portal chunker pass pack; this build stores section-scoped
    ///     metadata on every chunker.)
    pub async fn reindex_by_source_doc_id(
        &self,
        corpus_id: &str,
        source_doc_id: &str,
        raw_content: &str,
        extractor_config: &ExtractorConfig,
        chunker_config: &ChunkerConfig,
    ) -> Result<ReindexResult> {
        let mut results = self
            .reindex_by_source_doc_ids(
                corpus_id,
                &[(source_doc_id, raw_content)],
                extractor_config,
                chunker_config,
            )
            .await?;
        Ok(results
            .pop()
            .map(|(_, result)| result)
            .unwrap_or(ReindexResult::Skipped))
    }

    /// [`reindex_by_source_doc_id`](Self::reindex_by_source_doc_id) for many
    /// documents as one update: the departing history is kept once, the
    /// records and chunks are replaced in batches, and the corpus moves from
    /// the departing snapshot to the new one in one step. One document at a
    /// time committed a table version per document (each commit's cleanup
    /// reading every earlier version's manifest) and passed through a
    /// snapshot per document that nobody held (2026-11-28: 3.4 s per document
    /// at 1,600, 19 s at 2,100). A name given twice is reindexed once, from
    /// its last content. Returns each name's result, in the order given.
    pub async fn reindex_by_source_doc_ids(
        &self,
        corpus_id: &str,
        documents: &[(&str, &str)],
        extractor_config: &ExtractorConfig,
        chunker_config: &ChunkerConfig,
    ) -> Result<Vec<(String, ReindexResult)>> {
        let index_path = self.index_dir().join(corpus_id);
        if !index_path.exists() {
            return Err(Error::IndexNotFound(format!(
                "No index for corpus '{corpus_id}' at {}",
                index_path.display()
            )));
        }
        let mut order: Vec<&str> = Vec::new();
        let mut content: std::collections::HashMap<&str, &str> = std::collections::HashMap::new();
        for (name, raw) in documents {
            if content.insert(name, raw).is_none() {
                order.push(name);
            }
        }
        if order.is_empty() {
            return Ok(Vec::new());
        }
        let names: Vec<String> = order.iter().map(|n| n.to_string()).collect();

        // History, before anything is replaced (promise 2; the operator's
        // act of 2026-11-24, "old claims kept on every update path"): the
        // documents' departing rows go into the index's revisions (their
        // texts are then never deleted), and every family bound to the
        // departing snapshot is archived under it, as the delta path and
        // `refresh` keep them. Exporting a records store no family
        // represents is the caller's (`ceek-enrich reindex` does it first).
        let departing = crate::index::history::source_snapshot(&index_path)?;
        crate::index::retain_departing(&index_path, &names)?;
        crate::index::history::archive_families(&index_path, &index_path)?;

        let extractor = self.make_extractor(extractor_config, corpus_id)?;
        let chunker = self.make_chunker(chunker_config)?;
        let index = CorpusIndex::open(&index_path).await?;
        let (mut store, declared, strip_think_blocks) = self
            .reindex_text_writer(&index, corpus_id, extractor_config)
            .await?;

        // (content, per_chunk_metadata_json, doc_title, doc_url, text name)
        type Rec = (
            String,
            Option<serde_json::Value>,
            Option<String>,
            Option<String>,
        );
        let t = Instant::now();
        let mut chunk_records: Vec<(&str, Rec, Option<kernel_types::Sha256Hash>)> = Vec::new();
        let mut extracted: Vec<(&str, usize)> = Vec::new();
        for &source_doc_id in &order {
            // Stage the raw content as a temp file so the existing
            // path-based Extractor trait can run unchanged. The temp file
            // is dropped after extraction completes.
            let tmp = tempfile::NamedTempFile::new().map_err(Error::Io)?;
            tokio::fs::write(tmp.path(), content[source_doc_id])
                .await
                .map_err(Error::Io)?;
            let docs: Vec<crate::extractors::ExtractedDoc> =
                extractor.extract(tmp.path())?.collect::<Result<Vec<_>>>()?;
            extracted.push((source_doc_id, docs.len()));

            // Each document's canonical text is stored through the one writer
            // and its chunks cut from that same string, as in the main loop.
            for (ordinal, doc) in docs.iter().enumerate() {
                let read = declared.read(
                    &super::canonical_content(&doc.content, strip_think_blocks),
                    source_doc_id,
                    &doc.source,
                )?;
                let text = read.text;
                let name = store.store_document_located(
                    declared.input(
                        &text,
                        source_doc_id,
                        ordinal as u32,
                        &doc.source,
                        doc.metadata.as_ref(),
                        doc.title.as_deref(),
                        doc.url.as_deref(),
                    ),
                    crate::recipe_documents::page_locators(doc.metadata.as_ref())?
                        .or(read.locators.clone())
                        .as_deref(),
                )?;
                for piece in chunker.chunk(&text) {
                    // Campaign cut, named (see the module note): upstream
                    // rescopes section-scoped `outgoing_links` to the bullet's
                    // own wikilinks when chunking PortalEventBullet. The rescope
                    // leans on the portal chunker's `extract_bullet_links` (a
                    // pass pack) and the branch is unreachable here —
                    // `make_chunker` refuses the config above — so this build
                    // stores the section-scoped metadata on every chunker.
                    let metadata_json = doc.metadata.clone();
                    // The main path heads a chunk with its title before storing
                    // it; the reindex must do the same or its text (and its
                    // embed_hash) is a different chunk.
                    let content =
                        corpus_index::chunkers::title_headed(doc.title.as_deref(), &piece.content);
                    let rec = (content, metadata_json, doc.title.clone(), doc.url.clone());
                    chunk_records.push((source_doc_id, rec, name));
                }
            }
        }

        // Delete first — brief query gap is acceptable; duplicate
        // chunks from a half-applied refresh are not. The records follow
        // the chunks: these sources' are replaced by the ones just stored.
        index.delete_chunks_by_source_docs(&names).await?;
        store.replace_sources(&index, &names).await?;
        // The state left goes into the snapshot order (a no-op adds none).
        crate::index::history::carry_snapshot_order(
            &index_path,
            &index_path,
            departing.as_deref(),
        )?;

        let mut written: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
        for (source_doc_id, _, _) in &chunk_records {
            *written.entry(source_doc_id).or_default() += 1;
        }
        for (source_doc_id, docs_extracted) in &extracted {
            if !written.contains_key(source_doc_id) {
                // Glassbox: a silent 0-chunk return looks identical to
                // "reindex never ran" from the operator's view. Emit the
                // same shape as the success path so log greps catch both.
                // Distinct event name (`reindex.empty`) keeps the success
                // counter clean for callers that only want positive
                // landings, while ensuring failures-to-chunk are visible.
                tracing::warn!(
                    corpus_id,
                    source_doc_id,
                    docs_extracted,
                    "reindex.empty — extractor produced docs but chunker returned no chunks; \
                     nothing committed. Common cause: an extractor that strips the document body \
                     to whitespace (e.g. template-wrapped wikitext where the body lives inside a \
                     `content=` arg the stripper drops wholesale)."
                );
            }
        }

        if !chunk_records.is_empty() {
            // Batched embed — one call for the whole update.
            let texts: Vec<&str> = chunk_records
                .iter()
                .map(|(_, (c, _, _, _), _)| c.as_str())
                .collect();
            let embeddings = self.batch_embed_with_layer(&index, &texts).await?;
            if embeddings.len() != chunk_records.len() {
                return Err(Error::Embed(format!(
                    "batch embed returned {} vectors for {} chunks",
                    embeddings.len(),
                    chunk_records.len()
                )));
            }

            let insert_pairs: Vec<(InsertChunk, Vec<f32>)> = chunk_records
                .into_iter()
                .zip(embeddings)
                .map(
                    |((source_doc_id, (content, metadata, title, url), text_sha256), emb)| {
                        let content_hash = kernel_types::ContentHash::of_str(&content).to_hex();
                        let embed_hash = crate::engine::embed_hash_for(
                            self.expected_embedding_model(),
                            &content,
                        );
                        let code = code_meta_from_json(metadata.as_ref());
                        let insert = InsertChunk {
                            content,
                            title,
                            url,
                            metadata: metadata.as_ref().map(|m| m.to_string()),
                            content_hash: Some(content_hash),
                            source_doc_id: Some(source_doc_id.to_string()),
                            source_file: None,
                            code,
                            unit_id: None,
                            text_sha256,

                            span: None,
                            embed_hash: Some(embed_hash),

                            doc_ordinal: None,

                            start_char: None,
                            end_char: None,
                        };
                        (insert, emb)
                    },
                )
                .collect();
            index.insert_batch(&insert_pairs).await?;

            // Stamp these documents' index recency. Source-agnostic: the
            // newsworthy watcher, the watched-folder reindex, and the delta
            // updater all converge here, so every incremental (re)index
            // marks its document "fresh" and the Atlas bubbles its atoms to
            // the top — no per-source code. See `crate::freshness`.
            let fresh: Vec<&str> = order
                .iter()
                .copied()
                .filter(|n| written.contains_key(n))
                .collect();
            crate::freshness::stamp_docs_indexed(&index_path, &fresh, crate::freshness::now_unix());
        }

        // Glassbox: every reindex is a live mutation that downstream
        // consumers (atlas, /v1/knowledge/search) read from. Emitting an
        // info event per document so newsworthy watcher ticks land as
        // concrete chunk-counts in the daemon log — operators can grep
        // `reindex.committed corpus_id=wikipedia source_doc_id=…` and
        // answer "what did the watcher actually write?" without attaching
        // a Lance reader.
        let elapsed_ms = t.elapsed().as_millis() as u64;
        Ok(order
            .iter()
            .map(|&source_doc_id| {
                let chunks_written = written.get(source_doc_id).copied().unwrap_or(0);
                if chunks_written > 0 {
                    tracing::info!(
                        corpus_id,
                        source_doc_id,
                        chunks_written,
                        elapsed_ms,
                        "reindex.committed"
                    );
                }
                (
                    source_doc_id.to_string(),
                    ReindexResult::Updated {
                        chunks_written,
                        elapsed_ms,
                    },
                )
            })
            .collect())
    }

    /// Batch-embed a reindex's texts through the corpus's embeddings layer:
    /// a hash the layer holds is reused, only the rest reaches the model.
    /// The layer is appended and flushed, so the next reindex of the same
    /// text is free.
    async fn batch_embed_with_layer(
        &self,
        index: &CorpusIndex,
        texts: &[&str],
    ) -> Result<Vec<Vec<f32>>> {
        let hashes: Vec<String> = texts
            .iter()
            .map(|text| crate::engine::embed_hash_for(self.expected_embedding_model(), text))
            .collect();
        let found = crate::index::get_embeddings(
            index.path(),
            &hashes,
            index.embedding_element(),
            index.embedding_dim(),
        )?;
        let mut out: Vec<Option<Vec<f32>>> = hashes.iter().map(|h| found.get(h).cloned()).collect();
        let mut unique: Vec<(String, Vec<usize>)> = Vec::new();
        for (i, hash) in hashes.iter().enumerate() {
            if out[i].is_some() {
                continue;
            }
            match unique.iter_mut().find(|(h, _)| h == hash) {
                Some((_, indexes)) => indexes.push(i),
                None => unique.push((hash.clone(), vec![i])),
            }
        }
        if !unique.is_empty() {
            let missing: Vec<String> = unique
                .iter()
                .map(|(_, indexes)| texts[indexes[0]].to_string())
                .collect();
            let vectors: Vec<Vec<f32>> = if let Some(batch) = &self.batch_embed {
                super::embed_batch_with_retry(batch, &missing).await?
            } else {
                let mut vectors = Vec::with_capacity(missing.len());
                for text in &missing {
                    vectors.push(super::embed_one_with_retry(&self.embed, text).await?);
                }
                vectors
            };
            if vectors.len() != unique.len() {
                return Err(Error::Embed(format!(
                    "embed batch returned {} vectors for {} texts",
                    vectors.len(),
                    unique.len()
                )));
            }
            let embed_space = crate::engine::embed_space_json(
                self.expected_embedding_model(),
                index.embedding_dim(),
                index.embedding_element(),
            );
            let mut layer = crate::index::EmbeddingsLayerWriter::open(
                index.path(),
                index.embedding_element(),
                index.embedding_dim(),
                embed_space,
            )?;
            for ((hash, indexes), vector) in unique.into_iter().zip(vectors) {
                layer.append([crate::index::EmbeddingRow {
                    embed_hash: hash,
                    vector: vector.clone(),
                }]);
                for i in indexes {
                    out[i] = Some(vector.clone());
                }
            }
            layer.flush()?;
        }
        out.into_iter()
            .enumerate()
            .map(|(i, v)| {
                v.ok_or_else(|| {
                    Error::Embed(format!(
                        "text {i} was not embedded and the embeddings layer lacks its hash"
                    ))
                })
            })
            .collect()
    }
}

impl CorpusEngine {
    /// The text writer for a reindex, the recipe's declared metadata and its
    /// `[corpus] strip_think_blocks`: the corpus recipe's `store_texts`,
    /// declarations and flag, or the default (stored, none declared,
    /// stripped) when the corpus has no recipe, said at debug. The staged
    /// source is a temp file, so no file declaration matches it.
    async fn reindex_text_writer(
        &self,
        index: &CorpusIndex,
        corpus_id: &str,
        extract: &ExtractorConfig,
    ) -> Result<(
        crate::index::TextWriter,
        crate::recipe_documents::DeclaredMetadata,
        bool,
    )> {
        let (store_texts, declared, strip) = match self.load_recipe(corpus_id).await {
            Ok(recipe) => (
                recipe.index.store_texts,
                crate::recipe_documents::DeclaredMetadata::of(&recipe, None),
                recipe.corpus.strip_think_blocks,
            ),
            Err(e) => {
                tracing::debug!(corpus_id, error = %e, "reindex: no recipe; texts stored (the default), no metadata declared");
                (true, Default::default(), true)
            }
        };
        let tag = crate::text_store::extractor_tag(extract);
        let writer = crate::index::TextWriter::open(index, tag, store_texts).await?;
        Ok((writer, declared, strip))
    }
}

#[cfg(test)]
#[path = "reindex_tests.rs"]
mod tests;
