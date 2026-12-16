// SPDX-License-Identifier: AGPL-3.0-or-later
//! `export-layers`: an index built before the open layers to the layers
//! (docs/OPEN_LAYERS.md §8). The old chunks/vectors are preserved; the
//! documents layer is supplied as JSONL or reconstructed; `rebuild` then
//! builds the new index from the layers.

use corpus_engine::index::{
    get_embeddings, read_chunks_layer, read_documents_layer, CorpusIndex, InsertChunk,
    VectorElement,
};
use corpus_engine::migrate::{export_layers, ExportLayersOptions};
use corpus_engine::rebuild::rebuild_in_place;
use corpus_engine::ContentHash;
use tempfile::tempdir;

fn chunk(id: u64, content: &str, title: &str, source: &str, url: &str) -> InsertChunk {
    InsertChunk {
        content: content.to_string(),
        title: Some(title.to_string()),
        url: Some(url.to_string()),
        metadata: None,
        content_hash: Some(ContentHash::of_str(content).to_hex()),
        source_doc_id: Some(source.to_string()),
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

async fn old_index(root: &std::path::Path) -> CorpusIndex {
    let index = CorpusIndex::create_with_sharing_and_element(
        root,
        "migrate-test",
        "Migrate test",
        "test-model",
        4,
        false,
        None,
        "MIT",
        VectorElement::F32,
    )
    .await
    .expect("create the old index");
    let rows = vec![
        (
            chunk(
                0,
                "Doc one\n\nAlpha beta gamma.",
                "Doc one",
                "doc:1",
                "https://example.org/one",
            ),
            vec![1.0, 0.0, 0.0, 0.0],
        ),
        (
            chunk(
                0,
                "Doc one\n\nDelta epsilon.",
                "Doc one",
                "doc:1",
                "https://example.org/one",
            ),
            vec![0.0, 1.0, 0.0, 0.0],
        ),
        (
            chunk(
                0,
                "Doc two\n\nZeta eta.",
                "Doc two",
                "doc:2",
                "https://example.org/two",
            ),
            vec![0.0, 0.0, 1.0, 0.0],
        ),
    ];
    let ids = index.insert_batch(&rows).await.expect("insert the chunks");
    assert_eq!(ids, vec![1, 2, 3]);
    index
}

fn documents_jsonl(dir: &std::path::Path) -> std::path::PathBuf {
    let path = dir.join("documents.jsonl");
    std::fs::write(
        &path,
        concat!(
            "{\"doc_id\":\"doc:1\",\"ordinal\":0,\"title\":\"Doc one\",",
            "\"url\":\"https://example.org/one\",",
            "\"text\":\"Alpha beta gamma.\\n\\nDelta epsilon.\",",
            "\"metadata\":\"{\\\"custody\\\":\\\"public-web\\\"}\",",
            "\"custody\":\"public-web\"}\n",
            "{\"doc_id\":\"doc:2\",\"ordinal\":0,\"title\":\"Doc two\",",
            "\"url\":\"https://example.org/two\",\"text\":\"Zeta eta.\",",
            "\"custody\":\"public-web\"}\n"
        ),
    )
    .expect("write the documents JSONL");
    path
}

#[tokio::test]
async fn the_old_index_exports_to_layers_and_rebuilds() {
    let dir = tempdir().unwrap();
    let root = dir.path().join("corpus");
    let index = old_index(&root).await;
    drop(index);
    let jsonl = documents_jsonl(dir.path());

    let report = export_layers(ExportLayersOptions {
        corpus_root: root.clone(),
        documents: Some(jsonl),
        element: VectorElement::F32,
        custody: Some("public-web".into()),
        extractor: None,
        recipe: None,
        force: false,
    })
    .await
    .expect("export the layers");
    assert_eq!(
        report,
        corpus_engine::migrate::ExportLayersReport {
            documents: 2,
            chunks: 3,
            embeddings: 3,
            placed: 3,
            unplaced: 0,
            text_bytes: "Alpha beta gamma.\n\nDelta epsilon.".len() as u64
                + "Zeta eta.".len() as u64,
        }
    );

    let documents = read_documents_layer(&root).unwrap();
    assert_eq!(documents.len(), 2);
    assert_eq!(documents[0].doc_id, "doc:1");
    assert_eq!(documents[0].ordinal, 0);
    assert_eq!(documents[0].text, "Alpha beta gamma.\n\nDelta epsilon.");
    assert_eq!(documents[0].title.as_deref(), Some("Doc one"));
    assert_eq!(documents[0].custody.as_deref(), Some("public-web"));
    assert_eq!(
        documents[0].text_sha256,
        kernel_types::Sha256Hash::of_str("Alpha beta gamma.\n\nDelta epsilon.")
    );

    let chunks = read_chunks_layer(&root).unwrap();
    assert_eq!(chunks.len(), 3);
    assert_eq!(chunks[0].chunk_id, 1);
    assert_eq!(chunks[0].doc_id, "doc:1");
    assert_eq!((chunks[0].start_char, chunks[0].end_char), (0, 17));
    assert_eq!((chunks[1].start_char, chunks[1].end_char), (19, 33));
    assert_eq!(chunks[2].doc_id, "doc:2");
    assert_eq!((chunks[2].start_char, chunks[2].end_char), (0, 9));
    assert!(chunks.iter().all(|chunk| chunk.embed_hash.is_some()));

    let hashes: Vec<String> = chunks
        .iter()
        .filter_map(|chunk| chunk.embed_hash.clone())
        .collect();
    let vectors = get_embeddings(&root, &hashes, VectorElement::F32, 4).unwrap();
    assert_eq!(vectors.len(), 3);
    assert_eq!(vectors.get(&hashes[0]).unwrap(), &vec![1.0, 0.0, 0.0, 0.0]);

    let rebuilt = rebuild_in_place(&root).await.expect("rebuild from layers");
    assert_eq!(rebuilt.chunks, 3);
    let index = CorpusIndex::open(&root)
        .await
        .expect("open the rebuilt index");
    assert_eq!(index.embedding_element(), VectorElement::F32);
    assert_eq!(index.text_bytes().unwrap(), Some(report.text_bytes));
    let hits = index
        .search_vector(&[1.0, 0.0, 0.0, 0.0], 3)
        .await
        .expect("search the rebuilt index");
    assert_eq!(hits.first().and_then(|hit| hit.chunk_id), Some(1));

    let again = export_layers(ExportLayersOptions {
        corpus_root: root.clone(),
        documents: Some(documents_jsonl(dir.path())),
        element: VectorElement::F32,
        custody: Some("public-web".into()),
        extractor: None,
        recipe: None,
        force: false,
    })
    .await;
    assert!(
        again.is_err(),
        "an existing layer is refused without --force"
    );
}

#[tokio::test]
async fn the_documents_are_reconstructed_from_the_chunks() {
    let dir = tempdir().unwrap();
    let root = dir.path().join("corpus");
    let index = old_index(&root).await;
    drop(index);

    let report = export_layers(ExportLayersOptions {
        corpus_root: root.clone(),
        documents: None,
        element: VectorElement::F32,
        custody: Some("public-web".into()),
        extractor: None,
        recipe: None,
        force: false,
    })
    .await
    .expect("export the reconstructed layers");
    assert_eq!(report.documents, 2);
    assert_eq!(report.chunks, 3);
    assert_eq!(report.placed, 3);
    assert_eq!(report.unplaced, 0);

    let documents = read_documents_layer(&root).unwrap();
    let one = documents.iter().find(|doc| doc.doc_id == "doc:1").unwrap();
    assert_eq!(one.text, "Alpha beta gamma.\n\nDelta epsilon.");
    assert_eq!(one.title.as_deref(), Some("Doc one"));
    assert_eq!(one.custody.as_deref(), Some("public-web"));
    let chunks = read_chunks_layer(&root).unwrap();
    let second = chunks.iter().find(|chunk| chunk.chunk_id == 2).unwrap();
    assert_eq!((second.start_char, second.end_char), (19, 33));
}

#[tokio::test]
async fn an_unplaced_chunk_is_recorded_at_zero_and_counted() {
    let dir = tempdir().unwrap();
    let root = dir.path().join("corpus");
    let index = old_index(&root).await;
    drop(index);
    let path = dir.path().join("one.jsonl");
    std::fs::write(
        &path,
        "{\"doc_id\":\"doc:1\",\"ordinal\":0,\"title\":\"Doc one\",\
         \"url\":\"https://example.org/one\",\"text\":\"Alpha beta gamma.\",\
         \"custody\":\"public-web\"}\n",
    )
    .unwrap();

    let report = export_layers(ExportLayersOptions {
        corpus_root: root.clone(),
        documents: Some(path),
        element: VectorElement::F32,
        custody: Some("public-web".into()),
        extractor: None,
        recipe: None,
        force: false,
    })
    .await
    .expect("export with a missing document");
    assert_eq!(report.documents, 2, "the missing doc:2 is reconstructed");
    assert_eq!(report.chunks, 3);
    assert_eq!(report.unplaced, 1, "the delta body is not in doc:1");
    assert_eq!(report.placed, 2);
    let chunks = read_chunks_layer(&root).unwrap();
    assert_eq!(chunks[1].start_char, 0);
    assert_eq!(chunks[1].end_char, 0);
    assert_eq!(chunks[2].doc_id, "doc:2");
}

#[tokio::test]
async fn f16_halves_the_layer_and_keeps_the_vector_close() {
    let dir = tempdir().unwrap();
    let root = dir.path().join("corpus");
    let index = old_index(&root).await;
    drop(index);

    export_layers(ExportLayersOptions {
        corpus_root: root.clone(),
        documents: Some(documents_jsonl(dir.path())),
        element: VectorElement::F16,
        custody: Some("public-web".into()),
        extractor: None,
        recipe: None,
        force: false,
    })
    .await
    .expect("export f16");

    let chunks = read_chunks_layer(&root).unwrap();
    let hashes: Vec<String> = chunks
        .iter()
        .filter_map(|chunk| chunk.embed_hash.clone())
        .collect();
    let vectors = get_embeddings(&root, &hashes, VectorElement::F16, 4).unwrap();
    let vector = vectors.get(&hashes[0]).unwrap();
    assert_eq!(vector.len(), 4);
    assert!((vector[0] - 1.0).abs() < 1e-3);
}

/// `--custody` is the class of every document whose JSONL row names none, as
/// it is on the reconstruct path: with `--documents`, every row once came out
/// `unknown` and `publish --grant peer` refused all of them (llama.cpp,
/// 2026-11-28). A row that names its custody keeps it.
#[tokio::test]
async fn the_custody_default_reaches_jsonl_rows_that_name_none() {
    let dir = tempdir().unwrap();
    let root = dir.path().join("corpus");
    let index = old_index(&root).await;
    drop(index);
    let path = dir.path().join("docs.jsonl");
    std::fs::write(
        &path,
        "{\"doc_id\":\"doc:1\",\"ordinal\":0,\"text\":\"Alpha beta gamma.\\n\\nDelta epsilon.\"}\n\
         {\"doc_id\":\"doc:2\",\"ordinal\":0,\"text\":\"Zeta eta.\",\"custody\":\"personal\"}\n",
    )
    .unwrap();
    export_layers(ExportLayersOptions {
        corpus_root: root.clone(),
        documents: Some(path),
        element: VectorElement::F32,
        custody: Some("peer".into()),
        extractor: None,
        recipe: None,
        force: false,
    })
    .await
    .expect("export with a custody default");
    let documents = read_documents_layer(&root).unwrap();
    let custody = |id: &str| {
        documents
            .iter()
            .find(|d| d.doc_id == id)
            .unwrap()
            .custody
            .clone()
    };
    assert_eq!(custody("doc:1").as_deref(), Some("peer"));
    assert_eq!(custody("doc:2").as_deref(), Some("personal"));
}
