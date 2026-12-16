// SPDX-License-Identifier: AGPL-3.0-or-later
//! `lean-embeddings` (docs/OPEN_LAYERS.md §4, §12): the embeddings layer is
//! the recorded-embedding cache. A build looks a text's hash up before
//! calling the model; a re-chunk embeds only new text; a cancelled build
//! resumes from the layer; the index rebuilt from the layers reproduces the
//! original's rows and search.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use corpus_engine::rebuild::{rebuild_from_layers, RebuildOptions};
use corpus_engine::{CorpusEngine, CorpusSpec, Recipe};
use corpus_index::index::{read_embeddings_layer, CorpusIndex};
use corpus_index::types::EmbedFn;
use lancedb::query::ExecutableQuery;

const ID: &str = "embeddings-fixture";

#[derive(Clone)]
struct Embed {
    calls: Arc<AtomicUsize>,
    cancel_at: Arc<Mutex<Option<(corpus_engine::CancellationFlag, usize)>>>,
}

impl Embed {
    fn new() -> Self {
        Self {
            calls: Arc::new(AtomicUsize::new(0)),
            cancel_at: Arc::new(Mutex::new(None)),
        }
    }

    fn set_cancel(&self, flag: corpus_engine::CancellationFlag, at: usize) {
        *self.cancel_at.lock().unwrap() = Some((flag, at));
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    fn reset(&self) {
        self.calls.store(0, Ordering::SeqCst);
    }

    fn engine(&self, dir: &Path) -> Arc<CorpusEngine> {
        let calls = Arc::clone(&self.calls);
        let cancel = Arc::clone(&self.cancel_at);
        let embed: EmbedFn = Arc::new(move |text: &str| {
            let n = calls.fetch_add(1, Ordering::SeqCst) + 1;
            if let Some((flag, at)) = cancel.lock().unwrap().clone() {
                if n >= at {
                    flag.cancel();
                }
            }
            let mut v = vec![0f32; 8];
            for b in text.as_bytes() {
                v[(*b as usize) % 8] += 1.0;
            }
            Box::pin(async move { Ok(v) })
        });
        Arc::new(
            CorpusEngine::new(dir.join("recipes"), dir.join("indexes"), embed)
                .with_embedding_model("test-mock"),
        )
    }
}

/// A JSONL source of `docs` paragraphs; the recipe's paragraph chunker with
/// a small max makes several chunks per document.
fn stage(dir: &Path, docs: usize) -> PathBuf {
    let mut body = String::new();
    for i in 0..docs {
        let content = format!(
            "Document {i} paragraph one has its own words.\n\n\
             Document {i} paragraph two has its own words.\n\n\
             Document {i} paragraph three has its own words."
        );
        body.push_str(
            &serde_json::json!({
                "id": format!("d{i}"),
                "title": format!("Doc {i}"),
                "content": content,
                "custody": "public-web",
            })
            .to_string(),
        );
        body.push('\n');
    }
    let source = dir.join("documents.jsonl");
    std::fs::write(&source, body).unwrap();
    let recipe = format!(
        "[corpus]\nid = \"{ID}\"\nname = \"Embeddings\"\ndescription = \"d\"\nlicense = \"MIT\"\n\
         mesh_sharing = false\nschema_version = 1\n\n[acquire]\ntype = \"local_file\"\n\
         path = \"{}\"\n\n[extract]\ntype = \"jsonl\"\ncontent_field = \"content\"\n\
         title_field = \"title\"\n\n[chunk]\ntype = \"paragraph\"\nmax_chars = 70\n\
         overlap_chars = 0\n\n[index]\nfts = true\nvector = true\n",
        source.display()
    );
    let path = dir.join("recipes").join(ID).join("recipe.toml");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, recipe).unwrap();
    path
}

async fn build(engine: &Arc<CorpusEngine>, recipe_path: &Path) -> PathBuf {
    let recipe = Recipe::from_file(recipe_path).unwrap();
    engine
        .ingest(&CorpusSpec::Inline(Box::new(recipe)), None)
        .await
        .expect("ingest");
    engine.index_dir().join(ID)
}

async fn chunk_ids(index: &CorpusIndex) -> Vec<u64> {
    use futures::TryStreamExt;
    let mut ids = Vec::new();
    let batches = index
        .table()
        .query()
        .execute()
        .await
        .unwrap()
        .try_collect::<Vec<_>>()
        .await
        .unwrap();
    for batch in &batches {
        let col = batch
            .column_by_name("id")
            .and_then(|c| c.as_any().downcast_ref::<arrow_array::Int64Array>())
            .unwrap();
        for i in 0..batch.num_rows() {
            ids.push(col.value(i) as u64);
        }
    }
    ids.sort_unstable();
    ids
}

#[tokio::test]
async fn the_layer_is_the_cache_and_rebuilds_the_index() {
    let dir = tempfile::tempdir().unwrap();
    let embed = Embed::new();
    let engine = embed.engine(dir.path());
    let recipe = stage(dir.path(), 4);
    let root = build(&engine, &recipe).await;

    let layer = read_embeddings_layer(&root).unwrap();
    assert!(!layer.is_empty(), "the build wrote the embeddings layer");
    let original_calls = embed.calls();
    assert_eq!(
        layer.len() + 1,
        original_calls,
        "one vector per distinct embedded text, plus the ingest probe"
    );
    assert_eq!(layer.len(), 12, "4 documents x 3 paragraphs");

    let original = CorpusIndex::open(&root).await.unwrap();
    let before = original.search(&[], "paragraph two", 10).await.unwrap();
    let before_ids: Vec<u64> = before.iter().filter_map(|h| h.chunk_id).collect();
    let before_chunks = chunk_ids(&original).await;
    assert_eq!(before_chunks.len(), 12);

    let dest = dir.path().join("rebuilt");
    embed.reset();
    let report = rebuild_from_layers(RebuildOptions {
        source_root: root.clone(),
        dest: dest.clone(),
        meta: None,
    })
    .await
    .expect("rebuild");
    assert_eq!(report.chunks, 12);
    assert_eq!(report.vectors, 12);
    assert_eq!(embed.calls(), 0, "the rebuild reads vectors from the layer");

    let rebuilt = CorpusIndex::open(&dest).await.unwrap();
    assert_eq!(rebuilt.chunk_count().await.unwrap(), 12);
    assert_eq!(
        chunk_ids(&rebuilt).await,
        before_chunks,
        "the ids are the layer's"
    );
    let after = rebuilt.search(&[], "paragraph two", 10).await.unwrap();
    let after_ids: Vec<u64> = after.iter().filter_map(|h| h.chunk_id).collect();
    assert_eq!(
        after_ids, before_ids,
        "the rebuilt index serves the same hits"
    );
    let name = kernel_types::Sha256Hash::of_str(
        "Document 0 paragraph one has its own words.\n\nDocument 0 paragraph two has its own words.\n\nDocument 0 paragraph three has its own words.",
    );
    assert!(
        matches!(rebuilt.text(&name).await.unwrap(), Ok(_)),
        "the rebuilt index also holds the documents record table"
    );
    assert!(!read_embeddings_layer(&dest).unwrap().is_empty());
}

#[tokio::test]
async fn a_reindex_embeds_only_new_text() {
    let dir = tempfile::tempdir().unwrap();
    let embed = Embed::new();
    let engine = embed.engine(dir.path());
    let recipe_path = stage(dir.path(), 2);
    let root = build(&engine, &recipe_path).await;
    let recipe = Recipe::from_file(&recipe_path).unwrap();
    embed.reset();

    let changed = serde_json::json!({
        "id": "d0",
        "title": "Doc 0",
        "content": "Document 0 paragraph one has its own words.\n\n\
                    Document 0 paragraph two is now different words.\n\n\
                    Document 0 paragraph three has its own words.",
        "custody": "public-web",
    });
    let result = engine
        .reindex_by_source_doc_id(
            ID,
            "d0",
            &changed.to_string(),
            &recipe.extract,
            &recipe.chunk,
        )
        .await
        .expect("reindex");
    match result {
        corpus_engine::engine::reindex::ReindexResult::Updated { chunks_written, .. } => {
            assert_eq!(chunks_written, 3)
        }
        other => panic!("reindex did not update: {other:?}"),
    }
    assert_eq!(embed.calls(), 1, "only the changed paragraph is new text");
    let layer = read_embeddings_layer(&root).unwrap();
    assert_eq!(layer.len(), 7, "the six old vectors plus the one new one");
}

#[tokio::test]
async fn a_cancelled_build_resumes_from_the_layer() {
    // A small batch lets the cancel land between embed batches.
    std::env::set_var("SOVEREIGN_EMBED_BATCH_SIZE", "10");
    let dir = tempfile::tempdir().unwrap();
    let embed = Embed::new();
    let engine = embed.engine(dir.path());
    let flag = engine.cancel_registry().register(ID);
    embed.set_cancel(flag, 20);
    let recipe_path = stage(dir.path(), 20);
    let recipe = Recipe::from_file(&recipe_path).unwrap();

    let first = engine
        .ingest(&CorpusSpec::Inline(Box::new(recipe.clone())), None)
        .await;
    assert!(first.is_err(), "the build was cancelled");
    let first_calls = embed.calls();
    assert!(first_calls > 0 && first_calls < 60, "cancelled mid-build");

    embed.reset();
    engine
        .ingest(&CorpusSpec::Inline(Box::new(recipe)), None)
        .await
        .expect("resume");
    let resume_calls = embed.calls();
    let root = engine.index_dir().join(ID);
    let index = CorpusIndex::open(&root).await.unwrap();
    assert_eq!(index.chunk_count().await.unwrap(), 60);
    assert_eq!(
        (first_calls - 1) + (resume_calls - 1),
        60,
        "the resumed build embedded only the texts the layer lacked (each ingest's probe is not a text)"
    );
    assert_eq!(read_embeddings_layer(&root).unwrap().len(), 60);
}

#[tokio::test]
async fn until_embeddings_leaves_the_layers_for_a_later_index_build() {
    let dir = tempfile::tempdir().unwrap();
    let embed = Embed::new();
    let engine = embed.engine(dir.path());
    let recipe_path = stage(dir.path(), 2);
    let recipe = Recipe::from_file(&recipe_path).unwrap();
    engine
        .ingest_until(
            &CorpusSpec::Inline(Box::new(recipe.clone())),
            None,
            Some(corpus_engine::BuildUntil::Embeddings),
        )
        .await
        .expect("stopped after embeddings");

    let partition = std::fs::read_dir(engine.index_dir())
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .find(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(&format!("{ID}-partition-")))
        })
        .expect("the partition was left in place");
    let stopped = CorpusIndex::open(&partition).await.unwrap();
    assert_eq!(stopped.chunk_count().await.unwrap(), 6);
    assert!(
        !stopped.info().await.unwrap().indexes_built,
        "the search indexes wait for the full build"
    );
    assert!(!read_embeddings_layer(&partition).unwrap().is_empty());

    engine
        .ingest(&CorpusSpec::Inline(Box::new(recipe)), None)
        .await
        .expect("full build resumes and indexes");
    let canonical = CorpusIndex::open(&engine.index_dir().join(ID))
        .await
        .unwrap();
    assert_eq!(canonical.chunk_count().await.unwrap(), 6);
    assert!(canonical.info().await.unwrap().indexes_built);
}
