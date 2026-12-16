// SPDX-License-Identifier: AGPL-3.0-or-later
//! `lean-chunks` (docs/OPEN_LAYERS.md §3, §12): every chunk in the fixture's
//! chunks layer is `title_headed(title, documents.text[start_char..end_char])`.
//!
//! The fixture is the lean gate's 645 documents and its paragraph chunker.
//! A chunk the chunker could not name as one slice is recorded at 0..0 and
//! reported; the test fails if the fixture has any, because the unit's check
//! is that every fixture chunk is its document's slice.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use corpus_engine::{CorpusEngine, CorpusSpec, Recipe};
use corpus_index::chunkers::title_headed;
use corpus_index::index::{
    read_chunks_layer, read_documents_layer, ChunkRow, CorpusIndex, DocumentRow,
};
use corpus_index::types::EmbedFn;

const ID: &str = "lean-fixture";

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn engine_at(dir: &Path) -> Arc<CorpusEngine> {
    let embed: EmbedFn = Arc::new(|text: &str| {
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

/// The lean fixture's recipe with the search indexes off: this test reads the
/// chunks layer, not the index, and IVF training is the slow half.
fn fixture_recipe(dir: &Path) -> PathBuf {
    let source = repo_root().join("quality/lean/fixture/recipe.toml");
    let documents = repo_root().join("quality/lean/fixture/documents.jsonl");
    let text = std::fs::read_to_string(&source)
        .unwrap()
        .replace(
            "path = \"documents.jsonl\"",
            &format!("path = \"{}\"", documents.display()),
        )
        .replace("fts = true", "fts = false")
        .replace("vector = true", "vector = false");
    let path = dir.join("recipe.toml");
    std::fs::write(&path, text).unwrap();
    path
}

fn char_slice(text: &str, start: u32, end: u32) -> String {
    text.chars()
        .skip(start as usize)
        .take(end.saturating_sub(start) as usize)
        .collect()
}

fn document<'a>(docs: &'a [DocumentRow], doc_id: &str, ordinal: u32) -> Option<&'a DocumentRow> {
    docs.iter()
        .find(|d| d.doc_id == doc_id && d.ordinal == ordinal)
}

#[tokio::test]
async fn every_fixture_chunk_is_the_title_headed_slice_of_its_document() {
    let dir = tempfile::tempdir().unwrap();
    let recipe = fixture_recipe(dir.path());
    let registered = corpus_engine::recipe_install::register(&recipe, &dir.path().join("recipes"))
        .expect("register the fixture recipe");
    let parsed = Recipe::from_file(&registered.registered_at).unwrap();
    let engine = engine_at(dir.path());
    engine
        .ingest(&CorpusSpec::Inline(Box::new(parsed)), None)
        .await
        .expect("ingest the fixture");

    let root = dir.path().join("indexes").join(ID);
    let _index = CorpusIndex::open(&root).await.unwrap();
    let docs = read_documents_layer(&root).unwrap();
    let chunks = read_chunks_layer(&root).unwrap();
    assert!(!chunks.is_empty(), "the chunks layer has rows");

    let mut missing_span: Vec<&ChunkRow> = Vec::new();
    let mut mismatched: Vec<(u64, String)> = Vec::new();
    for chunk in &chunks {
        let Some(doc) = document(&docs, &chunk.doc_id, chunk.ordinal) else {
            mismatched.push((
                chunk.chunk_id,
                format!("no document {}#{}", chunk.doc_id, chunk.ordinal),
            ));
            continue;
        };
        if chunk.start_char == 0
            && chunk.end_char == 0
            && !chunk.text.as_deref().unwrap_or("").is_empty()
        {
            missing_span.push(chunk);
            continue;
        }
        let slice = char_slice(&doc.text, chunk.start_char, chunk.end_char);
        let expected = title_headed(doc.title.as_deref(), &slice);
        if chunk.text.as_deref() != Some(expected.as_str()) {
            mismatched.push((
                chunk.chunk_id,
                format!(
                    "{}#{} [{}..{}]: expected {:?}, layer has {:?}",
                    chunk.doc_id,
                    chunk.ordinal,
                    chunk.start_char,
                    chunk.end_char,
                    expected,
                    chunk.text
                ),
            ));
        }
    }
    assert!(
        missing_span.is_empty(),
        "{} chunk(s) have no exact span; first: {:?}",
        missing_span.len(),
        missing_span.first().map(|c| (&c.doc_id, c.chunk_id))
    );
    assert!(
        mismatched.is_empty(),
        "{} chunk(s) are not their document's slice; first: {:?}",
        mismatched.len(),
        mismatched.first()
    );
}
