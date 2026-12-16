// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai shared/crates/corpus-index/src/index/enrichment.rs@4b029d3d0
//! Enrichment data access — embedding streams and bulk updates.

use std::collections::{HashMap, HashSet};

use arrow_array::{Array, FixedSizeListArray, Float32Array, Int64Array, RecordBatch, StringArray};
use futures::TryStreamExt;
use lancedb::query::{ExecutableQuery, QueryBase};

use crate::error::{Error, Result};

use super::{CorpusIndex, EnrichmentChunkRow, StoredChunk, StoredChunkWithMetadata};

impl CorpusIndex {
    /// Visit the installed chunk fields that identify a source document,
    /// without materialising chunk bodies. Query coverage needs the document
    /// fields and first installed chunk, not 1.8 million court chunk texts.
    pub async fn for_each_chunk_source_row(
        &self,
        include_metadata: bool,
        mut visit: impl FnMut(u64, Option<&str>, Option<&str>),
    ) -> Result<()> {
        let mut columns = vec!["id".to_string(), "source_doc_id".to_string()];
        if include_metadata {
            columns.push("metadata".to_string());
        }
        let mut stream = self
            .table
            .query()
            .select(lancedb::query::Select::Columns(columns))
            .execute()
            .await
            .map_err(|e| Error::Database(format!("chunk source fields scan: {e}")))?;
        while let Some(batch) = stream
            .try_next()
            .await
            .map_err(|e| Error::Database(format!("chunk source fields stream: {e}")))?
        {
            let ids = batch
                .column_by_name("id")
                .and_then(|c| c.as_any().downcast_ref::<Int64Array>())
                .ok_or_else(|| Error::Serialization("missing id column".into()))?;
            let sources = batch
                .column_by_name("source_doc_id")
                .and_then(|c| c.as_any().downcast_ref::<StringArray>())
                .ok_or_else(|| Error::Serialization("missing source_doc_id column".into()))?;
            let metadata = if include_metadata {
                Some(
                    batch
                        .column_by_name("metadata")
                        .and_then(|c| c.as_any().downcast_ref::<StringArray>())
                        .ok_or_else(|| Error::Serialization("missing metadata column".into()))?,
                )
            } else {
                None
            };
            for i in 0..batch.num_rows() {
                visit(
                    ids.value(i) as u64,
                    (!sources.is_null(i)).then(|| sources.value(i)),
                    metadata.and_then(|v| (!v.is_null(i)).then(|| v.value(i))),
                );
            }
        }
        Ok(())
    }

    /// Sample up to `n` chunk embeddings for integrity checking.
    /// Returns `(chunk_id, embedding)` pairs.
    pub async fn sample_embeddings(&self, n: usize) -> Result<Vec<(u64, Vec<f32>)>> {
        let batches: Vec<RecordBatch> = self
            .table
            .query()
            .select(lancedb::query::Select::Columns(vec![
                "id".to_string(),
                "embedding".to_string(),
            ]))
            .limit(n)
            .execute()
            .await
            .map_err(|e| Error::Database(format!("sample_embeddings query: {e}")))?
            .try_collect()
            .await
            .map_err(|e| Error::Database(format!("sample_embeddings collect: {e}")))?;

        let mut out = Vec::new();
        for batch in &batches {
            let ids = match batch
                .column_by_name("id")
                .and_then(|c| c.as_any().downcast_ref::<Int64Array>())
            {
                Some(a) => a,
                None => continue,
            };
            let embeddings = match batch
                .column_by_name("embedding")
                .and_then(|c| c.as_any().downcast_ref::<FixedSizeListArray>())
            {
                Some(a) => a,
                None => continue,
            };
            for i in 0..batch.num_rows() {
                let id = ids.value(i) as u64;
                let values = embeddings.value(i);
                let floats = values
                    .as_any()
                    .downcast_ref::<Float32Array>()
                    .map(|a| (0..a.len()).map(|j| a.value(j)).collect::<Vec<_>>())
                    .unwrap_or_default();
                out.push((id, floats));
            }
        }
        Ok(out)
    }

    /// Sample up to `n` `(content, embedding)` pairs for post-merge integrity
    /// verification. The caller re-embeds `content` locally and compares
    /// cosine against the stored (peer-produced) `embedding` — a cosine ≈ 1
    /// confirms the peer used the exact same embedding model. Mirrors
    /// [`Self::sample_embeddings`] but carries the chunk text.
    pub async fn sample_chunks_with_embeddings(&self, n: usize) -> Result<Vec<(String, Vec<f32>)>> {
        let batches: Vec<RecordBatch> = self
            .table
            .query()
            .select(lancedb::query::Select::Columns(vec![
                "content".to_string(),
                "embedding".to_string(),
            ]))
            .limit(n)
            .execute()
            .await
            .map_err(|e| Error::Database(format!("sample_chunks_with_embeddings query: {e}")))?
            .try_collect()
            .await
            .map_err(|e| Error::Database(format!("sample_chunks_with_embeddings collect: {e}")))?;

        let mut out = Vec::new();
        for batch in &batches {
            let contents = match batch
                .column_by_name("content")
                .and_then(|c| c.as_any().downcast_ref::<StringArray>())
            {
                Some(a) => a,
                None => continue,
            };
            let embeddings = match batch
                .column_by_name("embedding")
                .and_then(|c| c.as_any().downcast_ref::<FixedSizeListArray>())
            {
                Some(a) => a,
                None => continue,
            };
            for i in 0..batch.num_rows() {
                let content = contents.value(i).to_string();
                let floats = embeddings
                    .value(i)
                    .as_any()
                    .downcast_ref::<Float32Array>()
                    .map(|a| a.values().to_vec())
                    .unwrap_or_default();
                out.push((content, floats));
            }
        }
        Ok(out)
    }

    /// Stream all chunk embeddings from the index.
    /// Returns `(chunk_ids, embeddings)` — columnar projection, does not
    /// load chunk text.
    pub async fn stream_embedding_column(&self) -> Result<(Vec<u64>, Vec<Vec<f32>>)> {
        let batches: Vec<RecordBatch> = self
            .table
            .query()
            .select(lancedb::query::Select::Columns(vec![
                "id".to_string(),
                "embedding".to_string(),
            ]))
            .execute()
            .await
            .map_err(|e| Error::Database(format!("stream_embedding_column query: {e}")))?
            .try_collect()
            .await
            .map_err(|e| Error::Database(format!("stream_embedding_column collect: {e}")))?;

        let mut ids = Vec::new();
        let mut embeddings = Vec::new();

        for batch in &batches {
            let id_col = batch
                .column_by_name("id")
                .and_then(|c| c.as_any().downcast_ref::<Int64Array>())
                .ok_or_else(|| Error::Serialization("missing id column".into()))?;

            let emb_col = batch
                .column_by_name("embedding")
                .and_then(|c| c.as_any().downcast_ref::<FixedSizeListArray>())
                .ok_or_else(|| Error::Serialization("missing embedding column".into()))?;

            for i in 0..batch.num_rows() {
                ids.push(id_col.value(i) as u64);

                let values = emb_col
                    .value(i)
                    .as_any()
                    .downcast_ref::<Float32Array>()
                    .map(|a| a.values().to_vec())
                    .unwrap_or_default();
                embeddings.push(values);
            }
        }

        Ok((ids, embeddings))
    }

    /// Read every chunk in the index. Used by the enrichment pipeline
    /// to feed claim extraction prompts.
    ///
    /// Materializes all chunks into memory. For very large corpora this
    /// is significant — but enrichment runs offline as a one-time job
    /// and the chunks are reasonably bounded (a few hundred bytes each
    /// of content + title; embeddings are not loaded here).
    pub async fn all_chunks(&self) -> Result<Vec<StoredChunk>> {
        let batches: Vec<RecordBatch> = self
            .table
            .query()
            .select(lancedb::query::Select::Columns(vec![
                "id".to_string(),
                "content".to_string(),
                "title".to_string(),
            ]))
            .execute()
            .await
            .map_err(|e| Error::Database(format!("all_chunks query: {e}")))?
            .try_collect()
            .await
            .map_err(|e| Error::Database(format!("all_chunks collect: {e}")))?;

        let mut out = Vec::new();
        for batch in &batches {
            let ids = batch
                .column_by_name("id")
                .and_then(|c| c.as_any().downcast_ref::<Int64Array>())
                .ok_or_else(|| Error::Serialization("missing id column".into()))?;
            let contents = batch
                .column_by_name("content")
                .and_then(|c| c.as_any().downcast_ref::<StringArray>())
                .ok_or_else(|| Error::Serialization("missing content column".into()))?;
            let titles = batch
                .column_by_name("title")
                .and_then(|c| c.as_any().downcast_ref::<StringArray>())
                .ok_or_else(|| Error::Serialization("missing title column".into()))?;

            for i in 0..batch.num_rows() {
                out.push(StoredChunk {
                    id: ids.value(i) as u64,
                    content: contents.value(i).to_string(),
                    title: if titles.is_null(i) {
                        None
                    } else {
                        Some(titles.value(i).to_string())
                    },
                    // `all_chunks` doesn't select the source_doc_id
                    // column; callers needing doc identity use
                    // `get_chunks` / `chunks_by_source_doc_ids`.
                    source_doc_id: None,
                });
            }
        }
        Ok(out)
    }

    /// Like `all_chunks` but also returns the raw `metadata` JSON string and
    /// the URL, for use by the structural enrichment pipeline (link graph
    /// builder and article profile builder).
    pub async fn all_chunks_with_raw_metadata(&self) -> Result<Vec<StoredChunkWithMetadata>> {
        let batches: Vec<RecordBatch> = self
            .table
            .query()
            .select(lancedb::query::Select::Columns(vec![
                "id".to_string(),
                "title".to_string(),
                "url".to_string(),
                "metadata".to_string(),
            ]))
            .execute()
            .await
            .map_err(|e| Error::Database(format!("all_chunks_with_raw_metadata query: {e}")))?
            .try_collect()
            .await
            .map_err(|e| Error::Database(format!("all_chunks_with_raw_metadata collect: {e}")))?;

        let mut out = Vec::new();
        for batch in &batches {
            let ids = batch
                .column_by_name("id")
                .and_then(|c| c.as_any().downcast_ref::<Int64Array>())
                .ok_or_else(|| Error::Serialization("missing id column".into()))?;
            let titles = batch
                .column_by_name("title")
                .and_then(|c| c.as_any().downcast_ref::<StringArray>());
            let urls = batch
                .column_by_name("url")
                .and_then(|c| c.as_any().downcast_ref::<StringArray>());
            let metadatas = batch
                .column_by_name("metadata")
                .and_then(|c| c.as_any().downcast_ref::<StringArray>());

            for i in 0..batch.num_rows() {
                out.push(StoredChunkWithMetadata {
                    id: ids.value(i) as u64,
                    title: titles.and_then(|t| {
                        if t.is_null(i) {
                            None
                        } else {
                            Some(t.value(i).to_string())
                        }
                    }),
                    url: urls.and_then(|u| {
                        if u.is_null(i) {
                            None
                        } else {
                            Some(u.value(i).to_string())
                        }
                    }),
                    metadata_raw: metadatas.and_then(|m| {
                        if m.is_null(i) {
                            None
                        } else {
                            Some(m.value(i).to_string())
                        }
                    }),
                });
            }
        }
        Ok(out)
    }

    /// Read every chunk with its full content + metadata + source-doc
    /// id. Used by atlas-pipeline adapters that need to reconstruct
    /// source text from an already-indexed corpus (e.g. the
    /// `enrich init --from-corpus` adapter synthesises a
    /// `ChapterManifest` from these rows).
    ///
    /// Materialises everything in memory — fine at Vital L5 scope
    /// (~1.85M chunks × ~1KB ≈ 2GB). For larger corpora a streaming
    /// variant should land alongside this; today every consumer fits.
    pub async fn all_chunks_full(&self) -> Result<Vec<EnrichmentChunkRow>> {
        let batches: Vec<RecordBatch> = self
            .table
            .query()
            .select(lancedb::query::Select::Columns(vec![
                "id".to_string(),
                "content".to_string(),
                "title".to_string(),
                "url".to_string(),
                "metadata".to_string(),
                "source_doc_id".to_string(),
            ]))
            .execute()
            .await
            .map_err(|e| Error::Database(format!("all_chunks_full query: {e}")))?
            .try_collect()
            .await
            .map_err(|e| Error::Database(format!("all_chunks_full collect: {e}")))?;

        let mut out = Vec::new();
        for batch in &batches {
            let ids = batch
                .column_by_name("id")
                .and_then(|c| c.as_any().downcast_ref::<Int64Array>())
                .ok_or_else(|| Error::Serialization("missing id column".into()))?;
            let contents = batch
                .column_by_name("content")
                .and_then(|c| c.as_any().downcast_ref::<StringArray>())
                .ok_or_else(|| Error::Serialization("missing content column".into()))?;
            let titles = batch
                .column_by_name("title")
                .and_then(|c| c.as_any().downcast_ref::<StringArray>());
            let urls = batch
                .column_by_name("url")
                .and_then(|c| c.as_any().downcast_ref::<StringArray>());
            let metadatas = batch
                .column_by_name("metadata")
                .and_then(|c| c.as_any().downcast_ref::<StringArray>());
            let source_doc_ids = batch
                .column_by_name("source_doc_id")
                .and_then(|c| c.as_any().downcast_ref::<StringArray>());

            for i in 0..batch.num_rows() {
                out.push(EnrichmentChunkRow {
                    id: ids.value(i) as u64,
                    content: contents.value(i).to_string(),
                    title: titles.and_then(|t| {
                        if t.is_null(i) {
                            None
                        } else {
                            Some(t.value(i).to_string())
                        }
                    }),
                    url: urls.and_then(|u| {
                        if u.is_null(i) {
                            None
                        } else {
                            Some(u.value(i).to_string())
                        }
                    }),
                    metadata_raw: metadatas.and_then(|m| {
                        if m.is_null(i) {
                            None
                        } else {
                            Some(m.value(i).to_string())
                        }
                    }),
                    source_doc_id: source_doc_ids.and_then(|s| {
                        if s.is_null(i) {
                            None
                        } else {
                            Some(s.value(i).to_string())
                        }
                    }),
                });
            }
        }
        Ok(out)
    }

    /// Subset of [`all_chunks_full`] — fetch only chunks whose `id`
    /// is in `ids`. Lets enrichment subset runs on a multi-document
    /// corpus avoid materialising every chunk in memory just to
    /// hydrate a few chapters' bodies.
    ///
    /// Returns rows in arbitrary order. Empty `ids` returns an empty
    /// `Vec` without hitting the table.
    ///
    /// Implementation note: LanceDB's `only_if` takes a SQL-ish predicate.
    /// Small selections use 1024-id `IN` batches. When a large selection
    /// covers at least half the table, one scan and an exact ID filter avoid
    /// thousands of repeated Lance reads (the full court query asks for
    /// 1,795,160 IDs). Duplicate input IDs never duplicate output rows.
    pub async fn chunks_by_ids(&self, ids: &[u64]) -> Result<Vec<EnrichmentChunkRow>> {
        self.chunks_by_ids_with_scan_min(ids, 10_000).await
    }

    pub(crate) async fn chunks_by_ids_with_scan_min(
        &self,
        ids: &[u64],
        scan_min: usize,
    ) -> Result<Vec<EnrichmentChunkRow>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut unique: Vec<u64> = ids.to_vec();
        unique.sort_unstable();
        unique.dedup();

        if unique.len() >= scan_min {
            let total = self
                .table
                .count_rows(None)
                .await
                .map_err(|e| Error::Database(format!("chunks_by_ids count: {e}")))?;
            if unique.len().saturating_mul(2) >= total {
                let wanted: HashSet<u64> = unique.into_iter().collect();
                // `all_chunks_full` first retains every Arrow batch and then
                // allocates every owned row. At court scale that doubles the
                // peak before coverage hydrates documents. Filter each batch
                // as it arrives and drop it before reading the next.
                let mut stream = self
                    .table
                    .query()
                    .select(lancedb::query::Select::Columns(vec![
                        "id".to_string(),
                        "content".to_string(),
                        "title".to_string(),
                        "url".to_string(),
                        "metadata".to_string(),
                        "source_doc_id".to_string(),
                    ]))
                    .execute()
                    .await
                    .map_err(|e| Error::Database(format!("chunks_by_ids scan: {e}")))?;
                let mut out = Vec::with_capacity(wanted.len().min(total));
                while let Some(batch) = stream
                    .try_next()
                    .await
                    .map_err(|e| Error::Database(format!("chunks_by_ids stream: {e}")))?
                {
                    let id_col = batch
                        .column_by_name("id")
                        .and_then(|c| c.as_any().downcast_ref::<Int64Array>())
                        .ok_or_else(|| Error::Serialization("missing id column".into()))?;
                    let contents = batch
                        .column_by_name("content")
                        .and_then(|c| c.as_any().downcast_ref::<StringArray>())
                        .ok_or_else(|| Error::Serialization("missing content column".into()))?;
                    let titles = batch
                        .column_by_name("title")
                        .and_then(|c| c.as_any().downcast_ref::<StringArray>());
                    let urls = batch
                        .column_by_name("url")
                        .and_then(|c| c.as_any().downcast_ref::<StringArray>());
                    let metadatas = batch
                        .column_by_name("metadata")
                        .and_then(|c| c.as_any().downcast_ref::<StringArray>());
                    let source_doc_ids = batch
                        .column_by_name("source_doc_id")
                        .and_then(|c| c.as_any().downcast_ref::<StringArray>());
                    for i in 0..batch.num_rows() {
                        let id = id_col.value(i) as u64;
                        if !wanted.contains(&id) {
                            continue;
                        }
                        out.push(EnrichmentChunkRow {
                            id,
                            content: contents.value(i).to_string(),
                            title: titles
                                .and_then(|t| (!t.is_null(i)).then(|| t.value(i).to_string())),
                            url: urls.and_then(|u| (!u.is_null(i)).then(|| u.value(i).to_string())),
                            metadata_raw: metadatas
                                .and_then(|m| (!m.is_null(i)).then(|| m.value(i).to_string())),
                            source_doc_id: source_doc_ids
                                .and_then(|s| (!s.is_null(i)).then(|| s.value(i).to_string())),
                        });
                    }
                }
                return Ok(out);
            }
        }

        let mut out: Vec<EnrichmentChunkRow> = Vec::with_capacity(unique.len());
        for batch_ids in unique.chunks(1024) {
            let in_list = batch_ids
                .iter()
                .map(|i| i.to_string())
                .collect::<Vec<_>>()
                .join(",");
            let filter = format!("id IN ({in_list})");
            let batches: Vec<RecordBatch> = self
                .table
                .query()
                .only_if(filter)
                .select(lancedb::query::Select::Columns(vec![
                    "id".to_string(),
                    "content".to_string(),
                    "title".to_string(),
                    "url".to_string(),
                    "metadata".to_string(),
                    "source_doc_id".to_string(),
                ]))
                .execute()
                .await
                .map_err(|e| Error::Database(format!("chunks_by_ids query: {e}")))?
                .try_collect()
                .await
                .map_err(|e| Error::Database(format!("chunks_by_ids collect: {e}")))?;

            for batch in &batches {
                let id_col = batch
                    .column_by_name("id")
                    .and_then(|c| c.as_any().downcast_ref::<Int64Array>())
                    .ok_or_else(|| Error::Serialization("missing id column".into()))?;
                let contents = batch
                    .column_by_name("content")
                    .and_then(|c| c.as_any().downcast_ref::<StringArray>())
                    .ok_or_else(|| Error::Serialization("missing content column".into()))?;
                let titles = batch
                    .column_by_name("title")
                    .and_then(|c| c.as_any().downcast_ref::<StringArray>());
                let urls = batch
                    .column_by_name("url")
                    .and_then(|c| c.as_any().downcast_ref::<StringArray>());
                let metadatas = batch
                    .column_by_name("metadata")
                    .and_then(|c| c.as_any().downcast_ref::<StringArray>());
                let source_doc_ids = batch
                    .column_by_name("source_doc_id")
                    .and_then(|c| c.as_any().downcast_ref::<StringArray>());

                for i in 0..batch.num_rows() {
                    out.push(EnrichmentChunkRow {
                        id: id_col.value(i) as u64,
                        content: contents.value(i).to_string(),
                        title: titles.and_then(|t| {
                            if t.is_null(i) {
                                None
                            } else {
                                Some(t.value(i).to_string())
                            }
                        }),
                        url: urls.and_then(|u| {
                            if u.is_null(i) {
                                None
                            } else {
                                Some(u.value(i).to_string())
                            }
                        }),
                        metadata_raw: metadatas.and_then(|m| {
                            if m.is_null(i) {
                                None
                            } else {
                                Some(m.value(i).to_string())
                            }
                        }),
                        source_doc_id: source_doc_ids.and_then(|s| {
                            if s.is_null(i) {
                                None
                            } else {
                                Some(s.value(i).to_string())
                            }
                        }),
                    });
                }
            }
        }
        Ok(out)
    }

    /// Bulk-update an Int32 column on the chunks table.
    /// Used by the clustering phase to write `cluster_id`.
    pub async fn bulk_update_i32_column(
        &self,
        _col_name: &str,
        _assignments: &HashMap<u64, i32>,
    ) -> Result<()> {
        // TODO: Implement via LanceDB merge or update API.
        // For now, this is a placeholder that will be filled in during
        // the CorpusIndex extension phase.
        Ok(())
    }

    /// Bulk-update a Utf8 column on the chunks table.
    /// Used by the labeling phase to write `chunk_role`.
    pub async fn bulk_update_str_column(
        &self,
        _col_name: &str,
        _assignments: &HashMap<u64, &str>,
    ) -> Result<()> {
        // TODO: Implement via LanceDB merge or update API.
        Ok(())
    }

    /// True if this index has field model tables (from the new enrichment pipeline).
    pub async fn has_field_model_tables(&self) -> bool {
        self.has_table("field_questions").await
    }
}
