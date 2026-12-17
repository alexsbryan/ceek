// SPDX-License-Identifier: AGPL-3.0-or-later
//! `source_update` and `apply_source_update` over a document the install
//! stored in several parts: a Markdown file whose three headings make three
//! texts of one document (ordinals 0, 1, 2). One paragraph of the middle
//! part is edited; the update must leave the index as an install of the
//! edited file leaves it (every part under its ordinal, every chunk in the
//! chunks layer with its ordinal), and the parts not edited as they were.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use corpus_index::ingest_port::LocalCorpusPort;

use crate::engine::CorpusEngine;
use crate::types::EmbedFn;

const ID: &str = "parts";

const TEXT: &str = "# Faction\n\nBy a faction I understand a number of citizens.\n\n\
The latent causes of faction are sown in the nature of man.\n\n\
# Separation\n\nAmbition must be made to counteract ambition.\n\n\
If men were angels, no government would be necessary.\n\n\
# Republic\n\nIn the extended republic of the United States, a coalition seldom takes place.\n";

const EDITED: (&str, &str) = (
    "If men were angels, no government would be necessary.",
    "If men were angels, no government would be needed at all.",
);

/// Model embed calls made by the engines this module builds.
static EMBEDS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn engine_at(dir: &Path) -> Arc<CorpusEngine> {
    let embed: EmbedFn = Arc::new(|text: &str| {
        EMBEDS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let mut v = vec![0f32; 16];
        for b in text.as_bytes() {
            v[(*b as usize) % 16] += 1.0;
        }
        Box::pin(async move { Ok(v) })
    });
    let engine = CorpusEngine::new(dir.join("recipes"), dir.join("indexes"), embed);
    Arc::new(engine.with_embedding_model("test-mock"))
}

async fn install(dir: &Path, source: &Path) -> Arc<CorpusEngine> {
    let engine = engine_at(dir);
    let recipe = format!(
        "[corpus]\nid = \"{ID}\"\nname = \"Parts\"\ndescription = \"d\"\nlicense = \"local\"\n\
         mesh_sharing = false\nschema_version = 1\n\n[acquire]\ntype = \"local_file\"\n\
         path = \"{}\"\n\n[extract]\ntype = \"markdown\"\n\n[chunk]\ntype = \"paragraph\"\n\
         max_chars = 60\noverlap_chars = 0\n\n[index]\nfts = true\nvector = true\nstore_texts = true\n",
        source.display()
    );
    let path = dir.join("recipes").join(format!("{ID}.toml"));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, recipe).unwrap();
    let port: &dyn LocalCorpusPort = engine.as_ref();
    port.ingest_recipe_path(&path, None).await.expect("install");
    engine
}

/// Each document row: (doc, ordinal, text digest, record digest).
type Parts = BTreeSet<(String, u32, String, String)>;
/// Each chunk: (doc, ordinal, words).
type Chunks = Vec<(String, u32, String)>;

/// What the index holds of the source: its document rows, and its chunks as
/// the chunks layer gives them (ordinal included). The layer is checked
/// against the chunks table: the same ids, the same words.
async fn held(engine: &CorpusEngine) -> (Parts, Chunks) {
    let root = engine.index_dir().join(ID);
    let mut parts = Parts::new();
    crate::index::for_each_document_row(&root, |row| {
        parts.insert((
            row.doc_id.clone(),
            row.ordinal,
            row.text_sha256.to_hex(),
            crate::index::history::record_sha256(row.metadata.as_deref()),
        ));
        Ok(())
    })
    .unwrap();
    let layer = crate::index::read_chunks_layer(&root).unwrap();
    let index = crate::index::CorpusIndex::open(&root).await.unwrap();
    let table: std::collections::BTreeMap<u64, String> = index
        .all_chunks_full()
        .await
        .unwrap()
        .into_iter()
        .map(|r| (r.id, r.content))
        .collect();
    let layered: std::collections::BTreeMap<u64, String> = layer
        .iter()
        .map(|r| (r.chunk_id, r.text.clone().unwrap_or_default()))
        .collect();
    assert_eq!(
        layered, table,
        "the chunks layer holds exactly the table's chunks"
    );
    let mut chunks: Chunks = layer
        .into_iter()
        .map(|r| (r.doc_id, r.ordinal, r.text.unwrap_or_default()))
        .collect();
    chunks.sort();
    (parts, chunks)
}

#[tokio::test]
async fn an_edit_to_one_part_of_a_document_updates_it_as_an_install_of_the_edit_would() {
    let tmp = tempfile::tempdir().unwrap();
    let source = tmp.path().join("federalist.md");
    std::fs::write(&source, TEXT).unwrap();
    let engine = install(&tmp.path().join("a"), &source).await;
    let (before, _) = held(&engine).await;
    let ordinals: BTreeSet<u32> = before.iter().map(|p| p.1).collect();
    assert_eq!(
        ordinals,
        BTreeSet::from([0, 1, 2]),
        "the install stores the file as three parts: {before:?}"
    );

    // Unchanged: nothing to do, and no refusal.
    let delta = engine.source_update(ID, &source).await.expect("compares");
    assert!(delta.update.updated_documents.is_empty() && delta.update.new_documents.is_empty());
    assert!(delta.update.deleted_documents.is_empty());

    std::fs::write(&source, TEXT.replace(EDITED.0, EDITED.1)).unwrap();
    let delta = engine.source_update(ID, &source).await.expect("compares");
    let name = format!("file://{}", source.display());
    assert_eq!(delta.update.updated_documents, vec![name.clone()]);
    assert!(delta.update.new_documents.is_empty() && delta.update.deleted_documents.is_empty());
    assert_eq!(delta.docs[&name].len(), 3, "all three parts are fetched");
    let calls = EMBEDS.load(std::sync::atomic::Ordering::SeqCst);
    Arc::clone(&engine)
        .apply_source_update(delta, Box::new(|_, _, _| {}))
        .await
        .expect("the update applies");
    // Every part is stored again, but only the edited chunk's words are new:
    // the rest take their recorded vectors.
    assert_eq!(
        EMBEDS.load(std::sync::atomic::Ordering::SeqCst) - calls,
        1,
        "one chunk embedded by the model"
    );
    let after = held(&engine).await;

    // The same as an install of the edited file, part for part and chunk
    // for chunk, each under its ordinal.
    let fresh = install(&tmp.path().join("b"), &source).await;
    let installed = held(&fresh).await;
    assert_eq!(after.0, installed.0, "document rows");
    assert_eq!(after.1, installed.1, "chunks, with their ordinals");

    // Only the middle part's text changed; the others are as they were.
    let changed: BTreeSet<u32> = before.difference(&after.0).map(|p| p.1).collect();
    assert_eq!(changed, BTreeSet::from([1]));
    assert!(after
        .1
        .iter()
        .any(|c| c.1 == 1 && c.2.contains("needed at all")));

    // And the source now matches what is stored.
    let again = engine.source_update(ID, &source).await.expect("compares");
    assert!(
        again.update.updated_documents.is_empty(),
        "nothing left to update: {:?}",
        again.update.updated_documents
    );
}

/// The recipe's filters hold on the update path as on the install: a
/// document the install dropped (its body too short once its boilerplate is
/// stripped) is not "new" to the update of the same source. Until 2026-12-17
/// it was: the QUIC list's install dropped 15 of 1,250 messages, and the
/// first `update` of the unchanged source added all 15.
#[tokio::test]
async fn a_document_the_recipes_filter_dropped_at_install_is_not_new_to_an_update() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("f");
    let source = tmp.path().join("notes.jsonl");
    std::fs::write(
        &source,
        "{\"title\": \"long\", \"text\": \"A message long enough to pass the filter, with words in it.\"}\n\
         {\"title\": \"short\", \"text\": \"ok\"}\n",
    )
    .unwrap();
    let engine = engine_at(&dir);
    let recipe = format!(
        "[corpus]\nid = \"filtered\"\nname = \"F\"\ndescription = \"d\"\nlicense = \"local\"\n\
         mesh_sharing = false\nschema_version = 1\n\n[acquire]\ntype = \"local_file\"\n\
         path = \"{}\"\n\n[extract]\ntype = \"jsonl\"\ncontent_field = \"text\"\ntitle_field = \"title\"\n\n\
         [[filter]]\ntype = \"boilerplate\"\nstrip_signatures = true\nstrip_quoted_replies = true\n\
         strip_disclaimers = true\nmin_body_chars_after_strip = 20\n\n\
         [chunk]\ntype = \"paragraph\"\nmax_chars = 200\noverlap_chars = 0\n\n[index]\nfts = true\nvector = true\n",
        source.display()
    );
    let path = dir.join("recipes").join("filtered.toml");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, recipe).unwrap();
    let port: &dyn LocalCorpusPort = engine.as_ref();
    port.ingest_recipe_path(&path, None).await.expect("install");
    let mut stored = 0;
    crate::index::for_each_document_row(&dir.join("indexes").join("filtered"), |_| {
        stored += 1;
        Ok(())
    })
    .unwrap();
    assert_eq!(stored, 1, "the install keeps only the long one");
    let delta = engine
        .source_update("filtered", &source)
        .await
        .expect("compares");
    assert_eq!(
        (
            delta.update.new_documents.len(),
            delta.update.updated_documents.len(),
            delta.update.deleted_documents.len()
        ),
        (0, 0, 0),
        "{:?}",
        delta.update
    );
}
