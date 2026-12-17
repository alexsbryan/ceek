// SPDX-License-Identifier: AGPL-3.0-or-later
//! `lean-publish-text` (docs/OPEN_LAYERS.md §9): the documents layer is
//! published with the card, recipe and manifest; a personal-custody document
//! is refused before anything is written, and a grant releases the classes
//! it names.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use corpus_engine::install::{install_from_layers, InstallOptions, LocalLayerSource};
use corpus_engine::publish::{publish_corpus, PublishOptions};
use corpus_engine::{CorpusEngine, CorpusSpec, Recipe};
use corpus_index::index::{
    read_chunks_layer, read_documents_layer, read_embeddings_layer, CorpusIndex,
};
use corpus_index::types::EmbedFn;
use kernel_types::Custody;

const ID: &str = "publish-fixture";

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

/// A JSONL corpus whose records carry `custody`; the JSON extractor keeps
/// every field but content/title/url as metadata, which is where the layer's
/// custody comes from.
async fn build(dir: &Path, docs: &[(&str, &str, &str, &str)]) -> (PathBuf, PathBuf) {
    let staging = dir.join("documents.jsonl");
    let mut body = String::new();
    for (id, title, text, custody) in docs {
        body.push_str(
            &serde_json::json!({
                "id": id,
                "title": title,
                "content": text,
                "custody": custody,
            })
            .to_string(),
        );
        body.push('\n');
    }
    std::fs::write(&staging, body).unwrap();
    let recipe = format!(
        "[corpus]\nid = \"{ID}\"\nname = \"Publish\"\ndescription = \"d\"\nlicense = \"MIT\"\n\
         mesh_sharing = true\nschema_version = 1\n\n[acquire]\ntype = \"local_file\"\n\
         path = \"{}\"\n\n[extract]\ntype = \"jsonl\"\ncontent_field = \"content\"\n\
         title_field = \"title\"\n\n[chunk]\ntype = \"paragraph\"\nmax_chars = 40\n\
         overlap_chars = 0\n\n[index]\nfts = true\nvector = true\n",
        staging.display()
    );
    let recipe_path = dir.join("recipes").join(ID).join("recipe.toml");
    std::fs::create_dir_all(recipe_path.parent().unwrap()).unwrap();
    std::fs::write(&recipe_path, &recipe).unwrap();
    let engine = engine_at(dir);
    let parsed = Recipe::from_file(&recipe_path).unwrap();
    engine
        .ingest(&CorpusSpec::Inline(Box::new(parsed)), None)
        .await
        .expect("ingest");
    (dir.join("indexes").join(ID), recipe_path)
}

async fn publish(
    root: PathBuf,
    recipe: PathBuf,
    dest: PathBuf,
    grant: Custody,
) -> corpus_engine::error::Result<corpus_engine::publish::PublishReport> {
    publish_corpus(PublishOptions {
        corpus_root: root,
        recipe_path: recipe,
        dest,
        grant,
        hf_repo: Some("test/publish-fixture".into()),
        enrichment_dir: None,
        snapshot: true,
    })
    .await
}

#[tokio::test]
async fn the_open_layers_repo_carries_the_card_recipe_and_manifest() {
    let dir = tempfile::tempdir().unwrap();
    let (root, recipe) = build(
        dir.path(),
        &[
            (
                "a",
                "A",
                "alpha keeps its exact words and enough of them to chunk.",
                "public-web",
            ),
            (
                "b",
                "B",
                "beta keeps its exact words and enough of them to chunk.",
                "public-web",
            ),
        ],
    )
    .await;
    let dest = dir.path().join("published");
    let report = publish(
        root.clone(),
        recipe.clone(),
        dest.clone(),
        Custody::PublicWeb,
    )
    .await
    .expect("publish");
    assert_eq!(report.corpus_id, ID);
    assert_eq!(report.files.len(), 3, "documents, chunks and embeddings");
    assert_eq!(report.files[0].layer, "documents");
    assert_eq!(report.files[0].path, "documents/part-00000.parquet");
    assert_eq!(report.files[0].rows, 2);
    assert_eq!(report.files[1].layer, "chunks");
    assert!(report.files[1].rows > 0);
    assert_eq!(report.files[2].layer, "embeddings");
    assert_eq!(report.files[2].rows, report.files[1].rows);
    assert!(report.text_bytes > 0);
    assert!(report.published_footprint.is_some());

    let manifest: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dest.join("cec-manifest.json")).unwrap())
            .unwrap();
    assert_eq!(manifest["layout"], 1);
    assert_eq!(manifest["corpus_id"], ID);
    assert_eq!(manifest["chunk_text"], "inline");
    assert_eq!(manifest["files"][0]["layer"], "documents");
    assert_eq!(manifest["files"][0]["rows"], 2);
    assert_eq!(manifest["files"][1]["layer"], "chunks");
    assert_eq!(manifest["files"][2]["layer"], "embeddings");
    let recipe_text = std::fs::read_to_string(&recipe).unwrap();
    assert_eq!(
        manifest["recipe_sha256"],
        corpus_index::corpus::recipe_sha256(&recipe_text)
    );
    assert_eq!(
        std::fs::read_to_string(dest.join("recipe.toml")).unwrap(),
        recipe_text,
        "the recipe travels verbatim"
    );

    let card = std::fs::read_to_string(dest.join("README.md")).unwrap();
    assert!(
        card.starts_with("---\n"),
        "the card begins with its YAML front matter"
    );
    assert!(card.contains("license: mit"));
    assert!(card.contains("config_name: documents"));
    assert!(card.contains("data_files: documents/*.parquet"));
    assert!(card.contains("config_name: chunks"));
    assert!(card.contains("data_files: chunks/*.parquet"));
    assert!(card.contains("config_name: embeddings"));
    assert!(card.contains("data_files: embeddings/*.parquet"));
    assert!(card.contains("default: true"));
    assert!(card.contains("read_parquet('documents/*.parquet')"));
    assert!(card.contains("read_parquet('chunks/*.parquet')"));
    assert!(card.contains("read_parquet('embeddings/*.parquet')"));
    assert!(card.contains("load_dataset(\"test/publish-fixture\", \"documents\""));
    assert!(card.contains("load_dataset(\"test/publish-fixture\", \"chunks\""));
    assert!(card.contains("load_dataset(\"test/publish-fixture\", \"embeddings\""));
    assert!(
        card.contains("did not declare this model's embed space"),
        "test-mock has no declared family; the card says so: {card}"
    );

    let published = read_documents_layer(&dest).unwrap();
    assert_eq!(published.len(), 2);
    assert!(published
        .iter()
        .all(|r| r.custody.as_deref() == Some("public-web")));
    assert_eq!(
        published.iter().map(|r| r.text.len() as u64).sum::<u64>(),
        report.text_bytes
    );
    assert_eq!(
        read_chunks_layer(&dest).unwrap().len() as u64,
        report.files[1].rows
    );
    assert_eq!(
        read_embeddings_layer(&dest).unwrap().len() as u64,
        report.files[2].rows
    );
    let snapshot = report.snapshot.as_ref().expect("the snapshot was written");
    assert!(dest.join(&snapshot.file).is_file());
    assert!(card.contains("Optional snapshot"));
    let block = corpus_engine::publish::prebuilt_block(&report, "test/publish-fixture", "main");
    assert!(block.contains("manifest_sha256 = \""));
    assert!(block.contains(&format!("hf_filename = \"{}\"", snapshot.file)));
    assert!(block.contains(&format!("sha256 = \"{}\"", snapshot.sha256)));

    // Install the real repo on a clean root, then delete the index and
    // rebuild it from the installed layers.
    let recipe_text = std::fs::read_to_string(&recipe).unwrap();
    let install_recipe = dir.path().join("install-recipe.toml");
    std::fs::write(
        &install_recipe,
        format!(
            "{recipe_text}\n{}",
            corpus_engine::publish::prebuilt_block(&report, "test/publish-fixture", "main")
        ),
    )
    .unwrap();
    let parsed = Recipe::from_file(&install_recipe).unwrap();
    let installed = install_from_layers(InstallOptions {
        recipe: parsed,
        index_dir: dir.path().join("clean-indexes"),
        source: Arc::new(LocalLayerSource::new(&dest)),
        local_model: "test-mock".into(),
        local_dimensions: 8,
        local_quirks: None,
    })
    .await
    .expect("install the published repo");
    assert_eq!(installed.chunks, report.files[1].rows);
    let installed_index = CorpusIndex::open(&installed.dest).await.unwrap();
    assert_eq!(
        installed_index.chunk_count().await.unwrap(),
        installed.chunks
    );
    assert!(installed_index
        .search(&[], "alpha", 5)
        .await
        .unwrap()
        .iter()
        .any(|h| h.content.contains("alpha")));
    let rebuilt = corpus_engine::rebuild::rebuild_in_place(&installed.dest)
        .await
        .expect("rebuild the installed index");
    assert_eq!(rebuilt.chunks, installed.chunks);
    assert!(CorpusIndex::open(&installed.dest)
        .await
        .unwrap()
        .text(&kernel_types::Sha256Hash::of_str(
            "alpha keeps its exact words and enough of them to chunk."
        ))
        .await
        .unwrap()
        .is_ok());

    corpus_engine::publish::delete_local_layers(&root).unwrap();
    assert!(!root.join("chunks").exists());
    assert!(!root.join("embeddings").exists());
    assert!(root.join("documents").is_dir());
    assert!(dest.join("chunks").is_dir(), "the repo keeps the layers");
}

#[tokio::test]
async fn a_personal_document_is_refused_before_anything_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let (root, recipe) = build(
        dir.path(),
        &[
            (
                "a",
                "A",
                "alpha keeps its exact words and enough of them to chunk.",
                "public-web",
            ),
            (
                "b",
                "B",
                "beta is private and must never be published.",
                "personal",
            ),
        ],
    )
    .await;
    let dest = dir.path().join("published");
    let error = publish(root, recipe, dest.clone(), Custody::PublicWeb)
        .await
        .expect_err("personal custody is refused");
    let message = error.to_string();
    assert!(message.contains("personal"), "{message}");
    assert!(
        message.contains("first: b"),
        "the refusal names a document: {message}"
    );
    assert!(!dest.exists(), "nothing is written before the check");
}

#[tokio::test]
async fn a_peer_document_needs_a_peer_grant() {
    let dir = tempfile::tempdir().unwrap();
    let (root, recipe) = build(
        dir.path(),
        &[(
            "p",
            "P",
            "peer material arrives from another node on the mesh.",
            "peer",
        )],
    )
    .await;
    let refused = publish(
        root.clone(),
        recipe.clone(),
        dir.path().join("refused"),
        Custody::PublicWeb,
    )
    .await
    .expect_err("public-web does not release peer");
    assert!(refused.to_string().contains("peer"), "{refused}");

    let report = publish(root, recipe, dir.path().join("granted"), Custody::Peer)
        .await
        .expect("peer grant releases peer");
    assert_eq!(report.custody_grant, Custody::Peer);
    assert!(dir.path().join("granted/cec-manifest.json").is_file());
}

/// The index side is unchanged by publishing: the corpus still opens and
/// serves its texts.
#[tokio::test]
async fn publishing_leaves_the_corpus_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let (root, recipe) = build(
        dir.path(),
        &[(
            "a",
            "A",
            "alpha keeps its exact words and enough of them to chunk.",
            "public-web",
        )],
    )
    .await;
    publish(
        root.clone(),
        recipe,
        dir.path().join("published"),
        Custody::PublicWeb,
    )
    .await
    .unwrap();
    let index = CorpusIndex::open(&root).await.unwrap();
    let name = kernel_types::Sha256Hash::of_str(
        "alpha keeps its exact words and enough of them to chunk.",
    );
    assert!(matches!(index.text(&name).await.unwrap(), Ok(_)));
}

/// `mesh_sharing = false` forbids redistributing the corpus's bytes
/// (`CorpusMeta::mesh_sharing`: "governs byte-level redistribution"; the SEP
/// recipe sets it because its licence forbids redistributing the text), and
/// a publish is that redistribution. Recipe hardening, 2026-11-07: publish
/// never read the flag.
#[tokio::test]
async fn a_recipe_that_forbids_redistribution_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let (root, recipe) = build(
        dir.path(),
        &[(
            "a",
            "A",
            "alpha keeps its exact words and enough of them to chunk.",
            "public-web",
        )],
    )
    .await;
    let text = std::fs::read_to_string(&recipe).unwrap();
    std::fs::write(
        &recipe,
        text.replace("mesh_sharing = true", "mesh_sharing = false"),
    )
    .unwrap();
    let dest = dir.path().join("published");
    let error = publish(root, recipe, dest.clone(), Custody::PublicWeb)
        .await
        .expect_err("mesh_sharing = false is refused");
    assert!(error.to_string().contains("mesh_sharing"), "{error}");
    assert!(!dest.exists(), "nothing is written before the check");
}

/// Two readers' disagreements beside the atlas (`ceek-enrich disagreements`,
/// spec/ONTOLOGY.md 4.5) are published under `ontology/disagreements/`, and
/// the package still installs: the directory is no family, so the rebuild
/// restores none from it. Written against other atoms they are refused.
#[tokio::test]
async fn disagreements_beside_the_atlas_are_published_and_the_package_installs() {
    let dir = tempfile::tempdir().unwrap();
    let (root, recipe) = build(
        dir.path(),
        &[(
            "a",
            "A",
            "alpha keeps its exact words and enough of them to chunk.",
            "public-web",
        )],
    )
    .await;
    let atlas = root.join("atlas");
    std::fs::create_dir_all(&atlas).unwrap();
    let atoms = br#"{"schema_version":"2.0","atoms":[]}"#;
    std::fs::write(atlas.join("atoms.json"), atoms).unwrap();
    let sha = kernel_types::Sha256Hash::of(atoms).to_hex();
    let body = |sha: &str| {
        format!(
            "{}\n{}\n{}\n",
            serde_json::json!({"record": "disagreements_head", "b": {"atoms_sha256": sha}}),
            serde_json::json!({"record": "disagreement", "id": "disagreement-B-claim-1"}),
            serde_json::json!({"record": "disagreement", "id": "disagreement-A-claim-2"}),
        )
    };
    let file = atlas.join(corpus_engine::publish::DISAGREEMENTS_FILE);
    std::fs::write(&file, body("0000")).unwrap();
    let stale = publish(
        root.clone(),
        recipe.clone(),
        dir.path().join("stale"),
        Custody::PublicWeb,
    )
    .await
    .expect_err("disagreements over other atoms are refused");
    assert!(stale.to_string().contains("compared atoms 0000"), "{stale}");

    std::fs::write(&file, body(&sha)).unwrap();
    let dest = dir.path().join("published");
    let report = publish(
        root.clone(),
        recipe.clone(),
        dest.clone(),
        Custody::PublicWeb,
    )
    .await
    .expect("publish");
    let carried = report
        .files
        .iter()
        .find(|f| f.layer == "disagreements")
        .expect("the disagreements are published");
    assert_eq!(carried.path, "ontology/disagreements/disagreements.jsonl");
    assert_eq!(carried.rows, 2, "the records, the head not counted");
    assert_eq!(
        std::fs::read(dest.join(&carried.path)).unwrap(),
        std::fs::read(&file).unwrap()
    );

    let recipe_text = std::fs::read_to_string(&recipe).unwrap();
    let install_recipe = dir.path().join("install-recipe.toml");
    std::fs::write(
        &install_recipe,
        format!(
            "{recipe_text}\n{}",
            corpus_engine::publish::prebuilt_block(&report, "test/publish-fixture", "main")
        ),
    )
    .unwrap();
    install_from_layers(InstallOptions {
        recipe: Recipe::from_file(&install_recipe).unwrap(),
        index_dir: dir.path().join("clean-indexes"),
        source: Arc::new(LocalLayerSource::new(&dest)),
        local_model: "test-mock".into(),
        local_dimensions: 8,
        local_quirks: None,
    })
    .await
    .expect("a package with disagreements installs");
}

/// The atlas's vocabulary (`atlas/ontology.json`, its declared types) is
/// published under `ontology/vocabulary/` and a layer install restores it, so
/// the installed atlas answers typed queries as the corpus it came from does.
/// Before (2026-12-17) a clean install held the records and refused every
/// typed query: "No declared ontology in this atlas".
#[tokio::test]
async fn the_atlas_vocabulary_is_published_and_a_layer_install_restores_it() {
    let dir = tempfile::tempdir().unwrap();
    let (root, recipe) = build(
        dir.path(),
        &[(
            "a",
            "A",
            "alpha keeps its exact words and enough of them to chunk.",
            "public-web",
        )],
    )
    .await;
    let atlas = root.join("atlas");
    std::fs::create_dir_all(&atlas).unwrap();
    std::fs::write(
        atlas.join("atoms.json"),
        br#"{"schema_version":"2.0","atoms":[]}"#,
    )
    .unwrap();
    let vocabulary = br#"{"ontology_version":1,"declared_types":["person","view"]}"#;
    std::fs::write(atlas.join("ontology.json"), vocabulary).unwrap();

    let dest = dir.path().join("published");
    let report = publish(
        root.clone(),
        recipe.clone(),
        dest.clone(),
        Custody::PublicWeb,
    )
    .await
    .expect("publish");
    let carried = report
        .files
        .iter()
        .find(|f| f.layer == "vocabulary")
        .expect("the vocabulary is published");
    assert_eq!(carried.path, "ontology/vocabulary/atlas-ontology.json");
    assert_eq!(std::fs::read(dest.join(&carried.path)).unwrap(), vocabulary);

    let recipe_text = std::fs::read_to_string(&recipe).unwrap();
    let install_recipe = dir.path().join("install-recipe.toml");
    std::fs::write(
        &install_recipe,
        format!(
            "{recipe_text}\n{}",
            corpus_engine::publish::prebuilt_block(&report, "test/publish-fixture", "main")
        ),
    )
    .unwrap();
    let installed = install_from_layers(InstallOptions {
        recipe: Recipe::from_file(&install_recipe).unwrap(),
        index_dir: dir.path().join("clean-indexes"),
        source: Arc::new(LocalLayerSource::new(&dest)),
        local_model: "test-mock".into(),
        local_dimensions: 8,
        local_quirks: None,
    })
    .await
    .expect("the package installs");
    assert_eq!(
        std::fs::read(installed.dest.join("atlas").join("ontology.json")).unwrap(),
        vocabulary,
        "the installed atlas has its vocabulary"
    );
}
