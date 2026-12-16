// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/corpus-engine/src/update/delta_tests.rs@4b029d3d0
//! Tests for `delta.rs`, moved out of it unchanged.

use super::*;

#[test]
fn stamp_doc_identity_sets_doc_id_and_stem_title() {
    let mut chunks = vec![
        crate::index::InsertChunk {
            content: "body".into(),
            title: None,
            url: None,
            metadata: None,
            content_hash: None,
            source_doc_id: None,
            source_file: None,
            code: crate::index::InsertCodeMeta::default(),
            unit_id: None,
            text_sha256: None,

            span: None,
            embed_hash: None,

            doc_ordinal: None,

            start_char: None,
            end_char: None,
        },
        crate::index::InsertChunk {
            content: "body2".into(),
            // A chunker-provided title must survive the stamp.
            title: Some("Existing".into()),
            url: None,
            metadata: None,
            content_hash: None,
            source_doc_id: None,
            source_file: None,
            code: crate::index::InsertCodeMeta::default(),
            unit_id: None,
            text_sha256: None,

            span: None,
            embed_hash: None,

            doc_ordinal: None,

            start_char: None,
            end_char: None,
        },
    ];
    stamp_doc_identity(&mut chunks, "notes/daily/2026-06-10.md", None);
    for c in &chunks {
        assert_eq!(
            c.source_doc_id.as_deref(),
            Some("notes/daily/2026-06-10.md")
        );
    }
    assert_eq!(chunks[0].title.as_deref(), Some("2026-06-10"));
    assert_eq!(chunks[1].title.as_deref(), Some("Existing"));
}

fn make_manifest(corpus_id: &str, version: &str, entries: &[(&str, &str)]) -> VersionManifest {
    VersionManifest {
        corpus_id: corpus_id.into(),
        version: version.into(),
        entries: entries
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
    }
}

#[test]
fn manifest_diff_compute_all_buckets() {
    let old = make_manifest(
        "sep",
        "v1",
        &[("doc-a", "hash1"), ("doc-b", "hash2"), ("doc-c", "hash3")],
    );
    let new = make_manifest(
        "sep",
        "v2",
        &[
            ("doc-b", "hash2-updated"),
            ("doc-c", "hash3"), // unchanged
            ("doc-d", "hash4"), // new
        ],
    );
    let diff = ManifestDiff::compute(&old, &new);
    assert_eq!(diff.new_documents, vec!["doc-d"]);
    assert_eq!(diff.updated_documents, vec!["doc-b"]);
    assert_eq!(diff.deleted_documents, vec!["doc-a"]);
}

#[test]
fn manifest_diff_empty_when_identical() {
    let m = make_manifest("sep", "v1", &[("doc-a", "hash1")]);
    let diff = ManifestDiff::compute(&m, &m);
    assert!(diff.is_empty());
}

#[test]
fn manifest_diff_all_new() {
    let old = make_manifest("sep", "v1", &[]);
    let new = make_manifest("sep", "v2", &[("doc-a", "h1"), ("doc-b", "h2")]);
    let diff = ManifestDiff::compute(&old, &new);
    assert_eq!(diff.new_documents.len(), 2);
    assert!(diff.updated_documents.is_empty());
    assert!(diff.deleted_documents.is_empty());
}

#[test]
fn manifest_diff_all_deleted() {
    let old = make_manifest("sep", "v1", &[("doc-a", "h1")]);
    let new = make_manifest("sep", "v2", &[]);
    let diff = ManifestDiff::compute(&old, &new);
    assert!(diff.new_documents.is_empty());
    assert!(diff.updated_documents.is_empty());
    assert_eq!(diff.deleted_documents.len(), 1);
}

/// An update reads `[corpus] strip_think_blocks` as the ingest does (fourth
/// batch, 2026-11-07): a recipe that keeps the tags its text quotes keeps
/// them in an updated document's stored text and chunks.
#[tokio::test]
async fn an_update_keeps_the_think_tags_when_the_recipe_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let idx = dir.path().join("indexes");
    std::fs::create_dir_all(&idx).unwrap();
    let embed: crate::types::EmbedFn =
        Arc::new(|_t: &str| Box::pin(async { Ok(vec![0.1_f32; 4]) }));
    let engine = CorpusEngine::new(dir.path().join("recipes"), idx.clone(), embed);
    let index = crate::index::CorpusIndex::create(
        &idx.join("think"),
        "think",
        "Think",
        "test-model",
        4,
        false,
        "MIT",
    )
    .await
    .unwrap();
    let recipe = crate::recipe::Recipe::from_toml(
        "[corpus]\nid = \"think\"\nname = \"Think\"\nlicense = \"MIT\"\n\
         strip_think_blocks = false\n\n[acquire]\ntype = \"local_file\"\npath = \"/x\"\n\n\
         [extract]\ntype = \"plaintext\"\n\n[chunk]\ntype = \"passthrough\"\n",
    )
    .unwrap();
    let mut texts = TextWriter::open(&index, "plaintext", true).await.unwrap();
    let declared = DeclaredMetadata::default();
    let fetched = FetchedDoc {
        content: "The model prints <think>, then </think> after.".into(),
        source: crate::index::DocSource::Record,
        title: None,
        url: None,
        metadata: None,
    };
    let chunks = stored_chunks(
        &engine,
        &recipe,
        (&mut texts, &declared),
        "issue-1",
        &fetched,
    )
    .unwrap();
    assert_eq!(chunks.len(), 1);
    assert_eq!(
        chunks[0].content,
        "The model prints <think>, then </think> after."
    );
}

/// The table versions under `table` (a Lance dataset directory), counted.
fn versions(table: &std::path::Path) -> usize {
    std::fs::read_dir(table.join("_versions"))
        .map(|d| d.count())
        .unwrap_or(0)
}

/// A delta of many documents commits per batch, not per document
/// (2026-11-28: one commit per document made each commit's version cleanup
/// read every earlier manifest, so a 3,000-document update ran past 6 h). A
/// name the diff gives twice is written once.
#[tokio::test]
async fn a_delta_commits_per_batch_not_per_document() {
    let dir = tempfile::tempdir().unwrap();
    let idx = dir.path().join("indexes");
    let recipes = dir.path().join("recipes");
    std::fs::create_dir_all(&idx).unwrap();
    std::fs::create_dir_all(&recipes).unwrap();
    std::fs::write(
        recipes.join("many.toml"),
        "[corpus]\nid = \"many\"\nname = \"Many\"\nlicense = \"MIT\"\n\n\
         [acquire]\ntype = \"local_file\"\npath = \"/x\"\n\n\
         [extract]\ntype = \"plaintext\"\n\n[chunk]\ntype = \"passthrough\"\n",
    )
    .unwrap();
    let embed: crate::types::EmbedFn =
        Arc::new(|_t: &str| Box::pin(async { Ok(vec![0.1_f32; 4]) }));
    let engine = Arc::new(CorpusEngine::new(recipes, idx.clone(), embed));
    crate::index::CorpusIndex::create(
        &idx.join("many"),
        "many",
        "Many",
        "test-model",
        4,
        false,
        "MIT",
    )
    .await
    .unwrap();
    let root = idx.join("many");

    let fetch = |round: &'static str| {
        move |doc_id: &str| {
            let content = format!("Document {doc_id}, {round}.");
            Box::pin(async move {
                Ok(FetchedDoc {
                    content,
                    source: crate::index::DocSource::Record,
                    title: None,
                    url: None,
                    metadata: None,
                })
            })
                as std::pin::Pin<Box<dyn std::future::Future<Output = Result<FetchedDoc>> + Send>>
        }
    };
    let names: Vec<String> = (0..40).map(|i| format!("doc-{i}")).collect();
    let entries: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), "h1")).collect();
    let mut added = names.clone();
    added.push(names[0].clone());
    let updater = CorpusUpdater::new(Arc::clone(&engine));

    let before = versions(&root.join("chunks.lance"));
    updater
        .apply_update(
            "many",
            &ManifestDiff {
                new_documents: added,
                updated_documents: vec![],
                deleted_documents: vec![],
            },
            &make_manifest("many", "v1", &entries),
            fetch("first"),
        )
        .await
        .unwrap();
    let grown = versions(&root.join("chunks.lance")) - before;
    assert!(
        grown <= 4,
        "40 added documents made {grown} chunk-table versions"
    );
    let index = crate::index::CorpusIndex::open(&root).await.unwrap();
    assert_eq!(
        index.chunk_count().await.unwrap(),
        40,
        "doc-0 once, not twice"
    );

    let before = versions(&root.join("chunks.lance"));
    updater
        .apply_update(
            "many",
            &ManifestDiff {
                new_documents: vec![],
                updated_documents: names.clone(),
                deleted_documents: vec![],
            },
            &make_manifest("many", "v2", &entries),
            fetch("second"),
        )
        .await
        .unwrap();
    let grown = versions(&root.join("chunks.lance")) - before;
    assert!(
        grown <= 6,
        "40 updated documents made {grown} chunk-table versions"
    );
    let index = crate::index::CorpusIndex::open(&root).await.unwrap();
    assert_eq!(index.chunk_count().await.unwrap(), 40);
}
