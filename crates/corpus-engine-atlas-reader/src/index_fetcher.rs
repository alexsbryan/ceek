// SPDX-License-Identifier: AGPL-3.0-or-later
//! The production [`EvidenceFetcher`]: an installed corpus's open index.
//!
//! [`EvidenceFetcher::by_row`] is the placed id — the atlas record's
//! `index_chunk` (`ChunkSelector::RowId`). [`EvidenceFetcher::by_search`] is
//! the section fallback (`ChunkSelector::Section`): the corpus keeps no
//! section join, so the resolver searches the article with the caller's
//! embedder. The resolver counts that path on its ledger
//! (`ResolveLedger::section_searched`), so a section resolved by search is
//! never mistaken for one resolved exactly.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use kernel_types::CorpusId;
use tokio::sync::Mutex;

use corpus_index::corpus::Corpus;
use corpus_index::index::CorpusIndex;
use corpus_index::types::{EmbedFn, ScoredChunk};

use crate::resolve::EvidenceFetcher;

/// An [`EvidenceFetcher`] over the installed corpora's `CorpusIndex` handles.
///
/// The handles are opened once per corpus and kept, so a resolve's many row
/// fetches and searches share one connection.
pub struct IndexFetcher {
    indexes_dir: PathBuf,
    embed: EmbedFn,
    open: Mutex<HashMap<String, Arc<CorpusIndex>>>,
}

impl IndexFetcher {
    /// A fetcher over `<indexes_dir>/<corpus-id>` with `embed` for the
    /// fallback search.
    pub fn new(indexes_dir: impl Into<PathBuf>, embed: EmbedFn) -> Self {
        Self {
            indexes_dir: indexes_dir.into(),
            embed,
            open: Mutex::new(HashMap::new()),
        }
    }

    async fn index(&self, corpus: &CorpusId) -> Option<Arc<CorpusIndex>> {
        let mut open = self.open.lock().await;
        if let Some(index) = open.get(corpus.as_str()) {
            return Some(index.clone());
        }
        let Some(corpus) = Corpus::named(self.indexes_dir.clone(), corpus.as_str()) else {
            tracing::warn!(corpus = %corpus, "evidence fetcher: not a corpus id");
            return None;
        };
        let index = match CorpusIndex::open(&corpus.root()).await {
            Ok(index) => Arc::new(index),
            Err(e) => {
                tracing::warn!(corpus = %corpus.id(), "evidence fetcher: {e}");
                return None;
            }
        };
        open.insert(corpus.id().as_str().to_string(), index.clone());
        Some(index)
    }
}

impl EvidenceFetcher for IndexFetcher {
    async fn by_row(&self, corpus: &CorpusId, row: u64) -> Option<ScoredChunk> {
        let index = self.index(corpus).await?;
        match index.acquire_chunks(&[row]).await {
            Ok(mut chunks) => chunks.pop(),
            Err(e) => {
                tracing::warn!(corpus = %corpus, row, "evidence fetcher: {e}");
                None
            }
        }
    }

    async fn by_search(&self, corpus: &CorpusId, query: &str, limit: usize) -> Vec<ScoredChunk> {
        let Some(index) = self.index(corpus).await else {
            return Vec::new();
        };
        let embedding = match (self.embed)(query).await {
            Ok(embedding) => embedding,
            Err(e) => {
                tracing::warn!(corpus = %corpus, "evidence fetcher: embed: {e}");
                return Vec::new();
            }
        };
        match index.search(&embedding, query, limit).await {
            Ok(hits) => hits,
            Err(e) => {
                tracing::warn!(corpus = %corpus, "evidence fetcher: search: {e}");
                Vec::new()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::context::ChunkRequest;
    use crate::evidence_site::{ChunkSelector, EvidenceSite};
    use crate::resolve::resolve_evidence;
    use corpus_index::index::{InsertChunk, VectorElement};
    use kernel_types::ContentHash;

    fn embed() -> EmbedFn {
        Arc::new(|text: &str| {
            let mut v = vec![0f32; 4];
            for b in text.as_bytes() {
                v[(*b as usize) % 4] += 1.0;
            }
            Box::pin(async move { Ok(v) })
        })
    }

    fn chunk(content: &str) -> InsertChunk {
        InsertChunk {
            content: content.to_string(),
            title: Some("Article".into()),
            url: None,
            metadata: None,
            content_hash: Some(ContentHash::of_str(content).to_hex()),
            source_doc_id: Some("doc".into()),
            source_file: None,
            code: Default::default(),
            unit_id: None,
            text_sha256: None,
            span: None,
            embed_hash: None,
            doc_ordinal: Some(0),
            start_char: None,
            end_char: None,
        }
    }

    async fn index(dir: &std::path::Path) -> Vec<u64> {
        let root = dir.join("c");
        let index = CorpusIndex::create_with_sharing_and_element(
            &root,
            "c",
            "C",
            "test",
            4,
            false,
            None,
            "MIT",
            VectorElement::F32,
        )
        .await
        .unwrap();
        let ids = index
            .insert_batch(&[
                (
                    chunk("the placed passage about alpha"),
                    vec![1.0, 0.0, 0.0, 0.0],
                ),
                (
                    chunk("another passage about beta"),
                    vec![0.0, 1.0, 0.0, 0.0],
                ),
            ])
            .await
            .unwrap();
        index.build_indexes(false, true, None).await.unwrap();
        ids
    }

    fn request(selector: ChunkSelector) -> ChunkRequest {
        ChunkRequest {
            site: EvidenceSite::SelfHosted {
                corpus: CorpusId::new("c").unwrap(),
            },
            selector,
            passage_preview: "alpha".into(),
            score: 1.0,
            motivating_atoms: vec!["atom".into()],
            verbatim_excerpts: Vec::new(),
            passage_previews: Vec::new(),
            section_rows: Vec::new(),
        }
    }

    #[tokio::test]
    async fn a_row_is_fetched_by_its_placed_id() {
        let dir = tempfile::tempdir().unwrap();
        let ids = index(dir.path()).await;
        let fetcher = IndexFetcher::new(dir.path(), embed());
        let corpus = CorpusId::new("c").unwrap();

        let placed = fetcher.by_row(&corpus, ids[0]).await.expect("the row");
        assert_eq!(placed.chunk_id, Some(ids[0]));
        assert!(placed.content.contains("alpha"));
        assert_eq!(placed.provenance.corpus(), Some("c"));
    }

    #[tokio::test]
    async fn a_section_with_no_placed_id_is_counted_as_the_fallback() {
        let dir = tempfile::tempdir().unwrap();
        let ids = index(dir.path()).await;
        let fetcher = IndexFetcher::new(dir.path(), embed());

        let (out, ledger) =
            resolve_evidence(&[request(ChunkSelector::RowId(ids[0]))], 4, None, &fetcher).await;
        assert_eq!(out.len(), 1, "the placed id resolves");
        assert_eq!(ledger.section_searched, 0);

        let (out, ledger) = resolve_evidence(
            &[request(ChunkSelector::Section("sec_0001".into()))],
            4,
            None,
            &fetcher,
        )
        .await;
        assert_eq!(ledger.section_exact, 0, "there is no section join");
        assert_eq!(
            ledger.section_searched, 1,
            "plant: a section-only ref is counted as the fallback, never exact"
        );
        assert!(!out.is_empty(), "the fallback still resolves by search");
    }
}
