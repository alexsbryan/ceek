// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/corpus-engine/src/engine/reindex_tests.rs@4b029d3d0
//! Tests for `reindex.rs`, moved out of it unchanged.

// Cut (quality/cut-tests.toml): the two rescope_* tests drive
// rescope_outgoing_links_for_bullet, cut from reindex.rs with the portal
// chunker pass pack (LIFT_PLAN §1: semantic/threaded/portal are pass packs).

use super::*;
use crate::index::CorpusIndex;
use crate::recipe::{ChunkerConfig, ExtractorConfig};
use std::path::Path;
use std::sync::Arc;

fn mock_embed_fn() -> crate::types::EmbedFn {
    Arc::new(|_text: &str| Box::pin(async { Ok(vec![0.1_f32; 4]) }))
}

async fn fixture_engine(index_dir: &Path) -> (CorpusEngine, CorpusIndex) {
    let recipes_dir = index_dir.parent().unwrap().join("recipes");
    std::fs::create_dir_all(&recipes_dir).unwrap();
    let engine = CorpusEngine::new(recipes_dir, index_dir.to_path_buf(), mock_embed_fn());

    let idx_path = index_dir.join("test-corpus");
    let index = CorpusIndex::create(
        &idx_path,
        "test-corpus",
        "Test Corpus",
        "test-model",
        4,
        false,
        "MIT",
    )
    .await
    .expect("create index");
    (engine, index)
}

#[tokio::test]
async fn reindex_by_source_doc_id_inserts_when_absent() {
    let dir = tempfile::tempdir().unwrap();
    let idx_dir = dir.path().join("indexes");
    std::fs::create_dir_all(&idx_dir).unwrap();
    let (engine, _index) = fixture_engine(&idx_dir).await;

    let result = engine
        .reindex_by_source_doc_id(
            "test-corpus",
            "Donald_Trump",
            "Body of the Donald Trump article. One paragraph.",
            &ExtractorConfig::Plaintext {
                title_pattern: None,
                strip_boilerplate: None,
            },
            &ChunkerConfig::Passthrough,
        )
        .await
        .expect("reindex absent doc");

    match result {
        ReindexResult::Updated { chunks_written, .. } => {
            assert_eq!(chunks_written, 1, "passthrough chunker → one chunk")
        }
        other => panic!("expected Updated, got {other:?}"),
    }

    // Reopen the index and verify the chunk is queryable.
    let reopened = CorpusIndex::open(&idx_dir.join("test-corpus"))
        .await
        .unwrap();
    assert_eq!(reopened.chunk_count().await.unwrap(), 1);
    let ids = reopened.list_indexed_source_doc_ids().await.unwrap();
    assert!(ids.contains("Donald_Trump"));
}

#[tokio::test]
async fn reindex_by_source_doc_id_replaces_when_present() {
    let dir = tempfile::tempdir().unwrap();
    let idx_dir = dir.path().join("indexes");
    std::fs::create_dir_all(&idx_dir).unwrap();
    let (engine, _index) = fixture_engine(&idx_dir).await;

    // First call — initial insert.
    engine
        .reindex_by_source_doc_id(
            "test-corpus",
            "Joe_Biden",
            "Original revision of the Biden article.",
            &ExtractorConfig::Plaintext {
                title_pattern: None,
                strip_boilerplate: None,
            },
            &ChunkerConfig::Passthrough,
        )
        .await
        .expect("initial insert");

    // Second call with new content — must replace, not append.
    engine
        .reindex_by_source_doc_id(
            "test-corpus",
            "Joe_Biden",
            "Updated revision with substantially different content body.",
            &ExtractorConfig::Plaintext {
                title_pattern: None,
                strip_boilerplate: None,
            },
            &ChunkerConfig::Passthrough,
        )
        .await
        .expect("refresh");

    let reopened = CorpusIndex::open(&idx_dir.join("test-corpus"))
        .await
        .unwrap();
    // Total chunk count is 1 — old must be replaced, not duplicated.
    // (If the delete-by-source-doc step had been skipped, count
    //  would be 2 with both revisions co-resident.)
    assert_eq!(
        reopened.chunk_count().await.unwrap(),
        1,
        "old chunk must be replaced, not duplicated",
    );
    let ids = reopened.list_indexed_source_doc_ids().await.unwrap();
    assert!(ids.contains("Joe_Biden"));
    assert_eq!(ids.len(), 1);
}

#[tokio::test]
async fn reindex_by_source_doc_id_returns_error_when_corpus_missing() {
    let dir = tempfile::tempdir().unwrap();
    let idx_dir = dir.path().join("indexes");
    std::fs::create_dir_all(&idx_dir).unwrap();
    let (engine, _index) = fixture_engine(&idx_dir).await;

    let err = engine
        .reindex_by_source_doc_id(
            "no-such-corpus",
            "Anything",
            "body",
            &ExtractorConfig::Plaintext {
                title_pattern: None,
                strip_boilerplate: None,
            },
            &ChunkerConfig::Passthrough,
        )
        .await;
    assert!(matches!(err, Err(Error::IndexNotFound(_))));
}

/// A reindex reads `[corpus] strip_think_blocks` as the ingest does
/// (2026-11-07, fourth batch): a corpus whose recipe keeps the tags its text
/// quotes keeps them when one document is reindexed; with no recipe, or
/// `true`, the spans are stripped as before.
#[tokio::test]
async fn reindex_keeps_the_think_tags_when_the_recipe_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let idx_dir = dir.path().join("indexes");
    std::fs::create_dir_all(&idx_dir).unwrap();
    let (engine, _index) = fixture_engine(&idx_dir).await;
    let recipes_dir = idx_dir.parent().unwrap().join("recipes");
    std::fs::write(
        recipes_dir.join("test-corpus.toml"),
        "[corpus]\nid = \"test-corpus\"\nname = \"Test Corpus\"\nlicense = \"MIT\"\n\
         strip_think_blocks = false\n\n[acquire]\ntype = \"inline\"\n\n\
         [extract]\ntype = \"plaintext\"\n\n[chunk]\ntype = \"passthrough\"\n\n\
         [[document]]\nname = \"issue-1\"\ntext = \"first\"\n",
    )
    .unwrap();

    let recipe = engine
        .load_recipe("test-corpus")
        .await
        .expect("the override loads");
    assert!(!recipe.corpus.strip_think_blocks);

    let body = "The model prints <think>, then reasons, then </think> after.";
    engine
        .reindex_by_source_doc_id(
            "test-corpus",
            "issue-1",
            body,
            &ExtractorConfig::Plaintext {
                title_pattern: None,
                strip_boilerplate: None,
            },
            &ChunkerConfig::Passthrough,
        )
        .await
        .expect("reindex");

    let reopened = CorpusIndex::open(&idx_dir.join("test-corpus"))
        .await
        .unwrap();
    let chunks = reopened.all_chunks().await.unwrap();
    assert_eq!(chunks.len(), 1);
    assert!(
        chunks[0]
            .content
            .contains("<think>, then reasons, then </think> after."),
        "the recipe keeps the tags: {:?}",
        chunks[0].content
    );
}

/// The table versions under `table` (a Lance dataset directory), counted.
fn versions(table: &Path) -> usize {
    std::fs::read_dir(table.join("_versions"))
        .map(|d| d.count())
        .unwrap_or(0)
}

/// One reindex of many documents is one update: its versions do not grow
/// with the document count (2026-11-28: one commit per document made each
/// commit's version cleanup read every earlier manifest, 3.4 s per document
/// at 1,600 and 19 s at 2,100). A name given twice is reindexed once.
#[tokio::test]
async fn reindex_by_source_doc_ids_commits_per_batch_not_per_document() {
    let dir = tempfile::tempdir().unwrap();
    let idx_dir = dir.path().join("indexes");
    std::fs::create_dir_all(&idx_dir).unwrap();
    let (engine, _index) = fixture_engine(&idx_dir).await;
    let root = idx_dir.join("test-corpus");

    let names: Vec<String> = (0..40).map(|i| format!("doc-{i}")).collect();
    let bodies: Vec<String> = (0..40).map(|i| format!("Body of document {i}.")).collect();
    let mut documents: Vec<(&str, &str)> = names
        .iter()
        .zip(&bodies)
        .map(|(n, b)| (n.as_str(), b.as_str()))
        .collect();
    documents.push((names[0].as_str(), "Body of document 0, again."));

    let before = versions(&root.join("chunks.lance"));
    let results = engine
        .reindex_by_source_doc_ids(
            "test-corpus",
            &documents,
            &ExtractorConfig::Plaintext {
                title_pattern: None,
                strip_boilerplate: None,
            },
            &ChunkerConfig::Passthrough,
        )
        .await
        .expect("reindex many");

    assert_eq!(results.len(), 40, "one result per distinct name");
    assert_eq!(results[0].0, "doc-0", "in the order given");
    let grown = versions(&root.join("chunks.lance")) - before;
    assert!(
        grown <= 4,
        "40 documents added {grown} chunk-table versions"
    );
    let reopened = CorpusIndex::open(&root).await.unwrap();
    assert_eq!(
        reopened.chunk_count().await.unwrap(),
        40,
        "doc-0 once, not twice"
    );
}
