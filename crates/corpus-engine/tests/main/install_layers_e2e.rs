// SPDX-License-Identifier: AGPL-3.0-or-later
//! `lean-install` (docs/OPEN_LAYERS.md §9): install from the open layers with
//! no model call for any chunk; a mismatched embed space refuses before a
//! layer byte is fetched.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use corpus_engine::install::{install_from_layers, InstallOptions, LayerSource};
use corpus_engine::rebuild::rebuild_in_place;
use corpus_engine::{CorpusEngine, CorpusSpec, Recipe};
use corpus_index::index::{read_documents_layer, CorpusIndex};
use corpus_index::types::EmbedFn;
use kernel_types::Sha256Hash;
use lancedb::query::ExecutableQuery;

const ID: &str = "install-fixture";

#[derive(Clone, Default)]
struct Embed {
    calls: Arc<AtomicUsize>,
}

impl Embed {
    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    fn engine(&self, dir: &Path) -> Arc<CorpusEngine> {
        let calls = Arc::clone(&self.calls);
        let embed: EmbedFn = Arc::new(move |text: &str| {
            calls.fetch_add(1, Ordering::SeqCst);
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

fn recipe_text(source: &Path, prebuilt: Option<&str>) -> String {
    let mut text = format!(
        "[corpus]\nid = \"{ID}\"\nname = \"Install\"\ndescription = \"d\"\nlicense = \"MIT\"\n\
         mesh_sharing = false\nschema_version = 1\n\n[acquire]\ntype = \"local_file\"\n\
         path = \"{}\"\n\n[extract]\ntype = \"jsonl\"\ncontent_field = \"content\"\n\
         title_field = \"title\"\n\n[chunk]\ntype = \"paragraph\"\nmax_chars = 70\n\
         overlap_chars = 0\n\n[index]\nfts = true\nvector = true\n",
        source.display()
    );
    if let Some(prebuilt) = prebuilt {
        text.push_str(prebuilt);
    }
    text
}

fn stage(dir: &Path) -> (PathBuf, PathBuf) {
    let mut body = String::new();
    for i in 0..2 {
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
    let build_recipe = dir.join("recipes").join(ID).join("recipe.toml");
    std::fs::create_dir_all(build_recipe.parent().unwrap()).unwrap();
    std::fs::write(&build_recipe, recipe_text(&source, None)).unwrap();
    let install_recipe = dir.join("install-recipe.toml");
    (build_recipe, install_recipe)
}

/// A local `datasets`-repo stand-in: the layer files and the manifest.
async fn publish_repo(root: &Path, repo: &Path, recipe_sha: &str) {
    std::fs::create_dir_all(repo).unwrap();
    let mut files = Vec::new();
    for layer in ["documents", "chunks", "embeddings"] {
        let from = root.join(layer);
        let to = repo.join(layer);
        std::fs::create_dir_all(&to).unwrap();
        for entry in std::fs::read_dir(&from).unwrap() {
            let entry = entry.unwrap();
            let name = entry.file_name().to_string_lossy().into_owned();
            if !(name.starts_with("part-") && name.ends_with(".parquet")) {
                continue;
            }
            let bytes = std::fs::read(entry.path()).unwrap();
            std::fs::write(to.join(&name), &bytes).unwrap();
            files.push(serde_json::json!({
                "path": format!("{layer}/{name}"),
                "layer": layer,
                "sha256": Sha256Hash::of(&bytes).to_hex(),
                "bytes": bytes.len(),
                "rows": 0,
            }));
        }
    }
    let docs = read_documents_layer(root).unwrap();
    let text_bytes: u64 = docs.iter().map(|d| d.text.len() as u64).sum();
    let index = CorpusIndex::open(root).await.unwrap();
    let manifest = serde_json::json!({
        "layout": 1,
        "corpus_id": ID,
        "recipe_sha256": recipe_sha,
        "text_bytes": text_bytes,
        "chunk_text": "inline",
        "embed_space": {
            "model": index.embedding_model(),
            "dimensions": index.embedding_dim(),
            "element": "f16",
            "model_revision": null,
            "quirks": null,
        },
        "files": files,
    });
    std::fs::write(
        repo.join("cec-manifest.json"),
        serde_json::to_vec_pretty(&manifest).unwrap(),
    )
    .unwrap();
}

struct LocalSource {
    root: PathBuf,
    gets: Arc<Mutex<Vec<String>>>,
}

#[async_trait]
impl LayerSource for LocalSource {
    async fn get(&self, path: &str) -> corpus_engine::Result<Vec<u8>> {
        self.gets.lock().unwrap().push(path.to_string());
        Ok(std::fs::read(self.root.join(path))?)
    }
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
async fn installs_from_the_layers_without_a_model_call() {
    let dir = tempfile::tempdir().unwrap();
    let embed = Embed::default();
    let engine = embed.engine(dir.path());
    let (build_recipe, install_recipe) = stage(dir.path());
    let parsed = Recipe::from_file(&build_recipe).unwrap();
    engine
        .ingest(&CorpusSpec::Inline(Box::new(parsed)), None)
        .await
        .expect("build");
    let root = engine.index_dir().join(ID);
    let original = CorpusIndex::open(&root).await.unwrap();
    let original_ids = chunk_ids(&original).await;
    let original_hits: Vec<u64> = original
        .search(&[], "paragraph two", 10)
        .await
        .unwrap()
        .iter()
        .filter_map(|h| h.chunk_id)
        .collect();
    let recipe_sha =
        corpus_index::corpus::recipe_sha256(&std::fs::read_to_string(&build_recipe).unwrap());
    let repo = dir.path().join("repo");
    publish_repo(&root, &repo, &recipe_sha).await;

    let manifest = std::fs::read(repo.join("cec-manifest.json")).unwrap();
    let prebuilt = format!(
        "\n[prebuilt]\nhf_repo = \"test/repo\"\nrevision = \"main\"\n\
         manifest_sha256 = \"{}\"\nchunk_text = \"inline\"\n",
        Sha256Hash::of(&manifest).to_hex()
    );
    std::fs::write(
        &install_recipe,
        recipe_text(&dir.path().join("documents.jsonl"), Some(&prebuilt)),
    )
    .unwrap();
    let recipe = Recipe::from_file(&install_recipe).unwrap();
    let gets = Arc::new(Mutex::new(Vec::new()));
    let source = Arc::new(LocalSource {
        root: repo,
        gets: Arc::clone(&gets),
    });
    embed.calls.store(0, Ordering::SeqCst);
    let report = install_from_layers(InstallOptions {
        recipe,
        index_dir: dir.path().join("clean-indexes"),
        source,
        local_model: "test-mock".into(),
        local_dimensions: 8,
        local_quirks: None,
    })
    .await
    .expect("install");
    assert_eq!(report.chunks, 6);
    assert_eq!(report.vectors, 6);
    assert_eq!(embed.calls(), 0, "the install calls no model");
    assert!(gets
        .lock()
        .unwrap()
        .iter()
        .any(|p| p == "cec-manifest.json"));
    assert!(gets
        .lock()
        .unwrap()
        .iter()
        .any(|p| p.starts_with("chunks/")));

    let installed = CorpusIndex::open(&report.dest).await.unwrap();
    assert_eq!(installed.chunk_count().await.unwrap(), 6);
    assert_eq!(chunk_ids(&installed).await, original_ids, "the layer ids");
    let hits: Vec<u64> = installed
        .search(&[], "paragraph two", 10)
        .await
        .unwrap()
        .iter()
        .filter_map(|h| h.chunk_id)
        .collect();
    assert_eq!(hits, original_hits, "the index is rebuilt from the layers");
    assert_eq!(
        corpus_index::corpus::Corpus::recipe_sha256_in(&report.dest),
        Some(recipe_sha)
    );
    let name = kernel_types::Sha256Hash::of_str(
        "Document 0 paragraph one has its own words.\n\nDocument 0 paragraph two has its own words.\n\nDocument 0 paragraph three has its own words.",
    );
    let stored = match installed.text(&name).await.unwrap() {
        Ok(stored) => stored,
        Err(absence) => panic!("the installed text is unreadable: {absence:?}"),
    };
    let cfg = quote_align::AlignConfig::shipped().unwrap();
    let verbatim = quote_align::align(
        "Document 0 paragraph two has its own words.",
        &[stored.text.as_str()],
        &cfg,
    );
    assert!(
        verbatim.alignments.iter().any(|a| a.edits.is_empty()),
        "the installed text holds the verbatim quote"
    );
    let fabricated = quote_align::align(
        "Zebras migrate across the savannah in the dry season.",
        &[stored.text.as_str()],
        &cfg,
    );
    assert!(
        fabricated.alignments.is_empty(),
        "a fabricated quote does not align"
    );
    drop(installed);

    // Delete the index and rebuild it from the same layers.
    let rebuilt = rebuild_in_place(&report.dest).await.expect("rebuild");
    assert_eq!(rebuilt.chunks, 6);
    let after = CorpusIndex::open(&report.dest).await.unwrap();
    assert_eq!(chunk_ids(&after).await, original_ids);
    let after_hits: Vec<u64> = after
        .search(&[], "paragraph two", 10)
        .await
        .unwrap()
        .iter()
        .filter_map(|h| h.chunk_id)
        .collect();
    assert_eq!(after_hits, original_hits);
    assert!(matches!(after.text(&name).await.unwrap(), Ok(_)));
    assert!(report.dest.join("chunks").is_dir(), "the layers remain");
}

#[tokio::test]
async fn a_mismatched_embed_space_refuses_before_a_layer_download() {
    let dir = tempfile::tempdir().unwrap();
    let embed = Embed::default();
    let engine = embed.engine(dir.path());
    let (build_recipe, install_recipe) = stage(dir.path());
    let parsed = Recipe::from_file(&build_recipe).unwrap();
    engine
        .ingest(&CorpusSpec::Inline(Box::new(parsed)), None)
        .await
        .expect("build");
    let root = engine.index_dir().join(ID);
    let recipe_sha =
        corpus_index::corpus::recipe_sha256(&std::fs::read_to_string(&build_recipe).unwrap());
    let repo = dir.path().join("repo");
    publish_repo(&root, &repo, &recipe_sha).await;
    let manifest = std::fs::read(repo.join("cec-manifest.json")).unwrap();
    let prebuilt = format!(
        "\n[prebuilt]\nhf_repo = \"test/repo\"\nrevision = \"main\"\n\
         manifest_sha256 = \"{}\"\n",
        Sha256Hash::of(&manifest).to_hex()
    );
    std::fs::write(
        &install_recipe,
        recipe_text(&dir.path().join("documents.jsonl"), Some(&prebuilt)),
    )
    .unwrap();
    let recipe = Recipe::from_file(&install_recipe).unwrap();
    let gets = Arc::new(Mutex::new(Vec::new()));
    let source = Arc::new(LocalSource {
        root: repo,
        gets: Arc::clone(&gets),
    });
    let error = install_from_layers(InstallOptions {
        recipe,
        index_dir: dir.path().join("clean-indexes"),
        source,
        local_model: "other-model".into(),
        local_dimensions: 8,
        local_quirks: None,
    })
    .await
    .expect_err("the space differs");
    let message = error.to_string();
    assert!(message.contains("test-mock"), "{message}");
    assert!(message.contains("other-model"), "{message}");
    assert_eq!(
        *gets.lock().unwrap(),
        vec!["cec-manifest.json".to_string()],
        "only the manifest was fetched"
    );
    assert!(!dir.path().join("clean-indexes").join(ID).exists());
}
