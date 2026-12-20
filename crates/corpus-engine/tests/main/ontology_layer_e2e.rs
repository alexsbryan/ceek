// SPDX-License-Identifier: AGPL-3.0-or-later
//! `lean-ontology` (docs/ONTOLOGY_LAYERS.md): the pass's records are an open
//! family keyed to the evidence. The atlas exports to `ontology/atlas/`, the
//! records store restores from it, a changed chunk replaces only its records,
//! and a published family installs with no pass call.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use corpus_engine::install::{install_from_layers, InstallOptions, LocalLayerSource};
use corpus_engine::ontology::{
    check_key, export_atlas, restore_atlas, ChunkEvidence, LayerEvidence,
};
use corpus_engine::publish::{prebuilt_block, publish_corpus, PublishOptions};
use corpus_engine::{CorpusEngine, CorpusSpec, Recipe};
use corpus_index::index::{
    read_chunks_layer, read_ontology_layer, CorpusIndex, OntologyKey, OntologyLayerWriter,
};
use corpus_index::types::EmbedFn;
use lancedb::query::ExecutableQuery;

const ID: &str = "ontology-fixture";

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

async fn build(dir: &Path) -> (PathBuf, PathBuf) {
    let source = dir.join("documents.jsonl");
    let mut body = String::new();
    for (id, text) in [
        (
            "a",
            "alpha keeps its exact words and enough of them to chunk.",
        ),
        (
            "b",
            "beta keeps its exact words and enough of them to chunk.",
        ),
    ] {
        body.push_str(
            &serde_json::json!({
                "id": id,
                "title": id,
                "content": text,
                "custody": "public-web",
            })
            .to_string(),
        );
        body.push('\n');
    }
    std::fs::write(&source, body).unwrap();
    let recipe_text = format!(
        "[corpus]\nid = \"{ID}\"\nname = \"Ontology\"\ndescription = \"d\"\nlicense = \"MIT\"\n\
         mesh_sharing = true\nschema_version = 1\n\n[acquire]\ntype = \"local_file\"\n\
         path = \"{}\"\n\n[extract]\ntype = \"jsonl\"\ncontent_field = \"content\"\n\
         title_field = \"title\"\n\n[chunk]\ntype = \"paragraph\"\nmax_chars = 40\n\
         overlap_chars = 0\n\n[index]\nfts = true\nvector = true\n",
        source.display()
    );
    let recipe = dir.join("recipes").join(ID).join("recipe.toml");
    std::fs::create_dir_all(recipe.parent().unwrap()).unwrap();
    std::fs::write(&recipe, &recipe_text).unwrap();
    let parsed = Recipe::from_file(&recipe).unwrap();
    engine_at(dir)
        .ingest(&CorpusSpec::Inline(Box::new(parsed)), None)
        .await
        .expect("ingest");
    (dir.join("indexes").join(ID), recipe)
}

fn write_atlas(root: &Path, chunk_id: u64, doc_id: &str, quote: &str) {
    let atlas = root.join("atlas");
    std::fs::create_dir_all(&atlas).unwrap();
    let atom = |id: &str, name: &str, kind: &str| {
        serde_json::json!({
            "atom_type": "Entity",
            "data": {
                "id": id,
                "canonical_name": name,
                "entity_type": kind,
                "first_appearance": {
                    "chunk_id": "sec_0001",
                    "passage_preview": quote,
                    "source_doc_id": doc_id,
                    "index_chunk": chunk_id,
                },
                "description": "a fixture entity",
                "salience": 0.5,
                "enrichment_depth": "extracted",
            }
        })
    };
    let atoms = serde_json::json!({
        "schema_version": "2.5",
        "atoms": [atom("entity-0001", "Alpha", "person"), atom("entity-0002", "Beta", "concept")],
    });
    let edges = serde_json::json!({
        "schema_version": "2.0",
        "edges": [{
            "id": "edge-00001",
            "edge_type": "Involves",
            "source": "entity-0001",
            "target": "entity-0002",
            "evidence": [{
                "chunk_id": "sec_0001",
                "passage_preview": quote,
                "source_doc_id": doc_id,
                "index_chunk": chunk_id,
            }],
            "confidence": 1.0,
            "provenance": "derived",
        }],
    });
    std::fs::write(
        atlas.join("atoms.json"),
        serde_json::to_vec_pretty(&atoms).unwrap(),
    )
    .unwrap();
    std::fs::write(
        atlas.join("edges.json"),
        serde_json::to_vec_pretty(&edges).unwrap(),
    )
    .unwrap();
}

fn key() -> OntologyKey {
    OntologyKey {
        ontology_version: "2.5".into(),
        pass: "atlas".into(),
        pass_version: "test".into(),
        config_sha256: "00".repeat(32),
        model: "test-mock".into(),
        input_fingerprint: String::new(),
    }
}

#[tokio::test]
async fn the_family_round_trips_the_records_store_and_replaces_only_a_changed_chunk() {
    let dir = tempfile::tempdir().unwrap();
    let (root, _recipe) = build(dir.path()).await;
    let chunks = read_chunks_layer(&root).unwrap();
    let first = chunks.first().unwrap();
    let second = chunks.iter().find(|c| c.doc_id != first.doc_id).unwrap();
    write_atlas(&root, first.chunk_id, &first.doc_id, "alpha keeps");
    let evidence = LayerEvidence::new(&root).unwrap();
    let exported = export_atlas(&root, &root.join("atlas"), "atlas", key(), &evidence).unwrap();
    assert_eq!(exported, 3, "two atoms and one edge");

    let layer = read_ontology_layer(&root, "atlas")
        .unwrap()
        .expect("family");
    assert_eq!(layer.rows.len(), 3);
    assert_eq!(layer.key.input_fingerprint, evidence.fingerprint().unwrap());
    assert!(layer.has_input(first.content_hash.as_deref().unwrap()));
    let atom = layer
        .rows
        .iter()
        .find(|r| r.record_id == "entity-0001")
        .unwrap();
    assert_eq!(atom.chunk_id, Some(first.chunk_id));
    assert_eq!(atom.custody.as_deref(), Some("public-web"));
    assert_eq!(atom.quote.as_deref(), Some("alpha keeps"));

    let restored = dir.path().join("restored-atlas");
    restore_atlas(&root, "atlas", &restored).unwrap();
    let atoms = understanding_vocab::read::read_atlas_atoms(&restored).unwrap();
    let edges = understanding_vocab::read::read_atlas_edges(&restored).unwrap();
    assert_eq!(atoms.len(), 2);
    assert_eq!(edges.edges.len(), 1);

    // A changed chunk: only its records are replaced; the other chunk's
    // input is still held, so a pass over the evidence skips it.
    let mut writer = OntologyLayerWriter::open(&root, "atlas", layer.key.clone()).unwrap();
    assert_eq!(writer.replace_chunk(first.chunk_id).unwrap(), 3);
    writer.append([corpus_index::index::OntologyRow {
        record_id: "entity-0001".into(),
        record_type: "atom".into(),
        kind: "entity".into(),
        ontology_version: "2.5".into(),
        doc_id: first.doc_id.clone(),
        ordinal: first.ordinal,
        chunk_id: Some(first.chunk_id),
        start_char: Some(first.start_char),
        end_char: Some(first.end_char),
        quote: Some("alpha changed".into()),
        payload: "{}".into(),
        derived: true,
        provenance: None,
        custody: Some("public-web".into()),
        input_hash: "changed".into(),
        pass: "atlas".into(),
        pass_version: "test".into(),
        model: "test-mock".into(),
        config_sha256: "00".repeat(32),
    }]);
    writer.flush().unwrap();
    let layer = read_ontology_layer(&root, "atlas").unwrap().unwrap();
    assert_eq!(layer.rows.len(), 1);
    assert!(!layer.has_input(first.content_hash.as_deref().unwrap()));
    assert!(layer.has_input("changed"));
    let _ = second;
}

#[tokio::test]
async fn a_published_family_installs_with_no_pass_call() {
    let dir = tempfile::tempdir().unwrap();
    let (root, recipe) = build(dir.path()).await;
    let chunks = read_chunks_layer(&root).unwrap();
    let first = chunks.first().unwrap();
    write_atlas(&root, first.chunk_id, &first.doc_id, "alpha keeps");
    let evidence = LayerEvidence::new(&root).unwrap();
    export_atlas(&root, &root.join("atlas"), "atlas", key(), &evidence).unwrap();

    let dest = dir.path().join("repo");
    let report = publish_corpus(PublishOptions {
        corpus_root: root.clone(),
        recipe_path: recipe.clone(),
        dest: dest.clone(),
        grant: kernel_types::Custody::PublicWeb,
        hf_repo: Some("test/ontology".into()),
        enrichment_dir: None,
        snapshot: false,
    })
    .await
    .expect("publish");
    assert_eq!(
        report
            .files
            .iter()
            .filter(|f| f.layer == "ontology")
            .count(),
        1
    );
    let manifest: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dest.join("cec-manifest.json")).unwrap())
            .unwrap();
    assert_eq!(manifest["ontologies"].as_array().unwrap().len(), 1);
    assert!(dest.join("ontology/atlas/part-00000.parquet").is_file());

    let install_recipe = dir.path().join("install-recipe.toml");
    std::fs::write(
        &install_recipe,
        format!(
            "{}\n{}",
            std::fs::read_to_string(&recipe).unwrap(),
            prebuilt_block(&report, "test/ontology", "main")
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
    .expect("install");
    assert_eq!(installed.ontologies, 1);
    let atoms = understanding_vocab::read::read_atlas_atoms(&installed.dest.join("atlas")).unwrap();
    assert_eq!(
        atoms.len(),
        2,
        "the records store is rebuilt from the family"
    );
    let index = CorpusIndex::open(&installed.dest).await.unwrap();
    assert_eq!(index.chunk_count().await.unwrap(), installed.chunks);
    let _ = check_key(
        &read_ontology_layer(&installed.dest, "atlas")
            .unwrap()
            .unwrap(),
        &LayerEvidence::new(&installed.dest).unwrap(),
        None,
    )
    .unwrap();
}

/// The operator's act of 2026-11-24 ("archives inside a published package",
/// EVIDENCE_BARS.md section 9): a corpus's kept history publishes with it and
/// installs with it, so a citation to an earlier revision still opens for
/// whoever installs the package. Here the history is the in-place kind an
/// update keeps: a departed document's rows, the family archived under the
/// snapshot it was bound to, and the snapshot order.
#[tokio::test]
async fn kept_history_publishes_and_installs_with_the_corpus() {
    use corpus_index::index::history;
    let dir = tempfile::tempdir().unwrap();
    let (root, recipe) = build(dir.path()).await;
    let chunks = read_chunks_layer(&root).unwrap();
    let first = chunks.first().unwrap();
    write_atlas(&root, first.chunk_id, &first.doc_id, "alpha keeps");
    let evidence = LayerEvidence::new(&root).unwrap();
    export_atlas(&root, &root.join("atlas"), "atlas", key(), &evidence).unwrap();
    let snapshot = history::bind_family(&root, "atlas").unwrap();
    let kept = corpus_index::index::retain_departing(&root, &["a".to_string()]).unwrap();
    assert_eq!(kept, 1, "the departing document's row is kept");
    let report = history::archive_families(&root, &root).unwrap();
    assert_eq!(report.archived.len(), 1);
    history::carry_snapshot_order(&root, &root, Some("0".repeat(64).as_str())).unwrap();
    let held = history::archived_families(&root).unwrap();

    let dest = dir.path().join("repo");
    let published = publish_corpus(PublishOptions {
        corpus_root: root.clone(),
        recipe_path: recipe.clone(),
        dest: dest.clone(),
        grant: kernel_types::Custody::PublicWeb,
        hf_repo: Some("test/history".into()),
        enrichment_dir: None,
        snapshot: false,
    })
    .await
    .expect("publish");
    let revisions: Vec<&str> = published
        .files
        .iter()
        .filter(|f| f.layer == "revisions")
        .map(|f| f.path.as_str())
        .collect();
    assert!(
        revisions
            .iter()
            .any(|p| p.starts_with(&format!("revisions/snapshots/{snapshot}/"))),
        "the archive is published: {revisions:?}"
    );
    assert!(
        revisions.contains(&"revisions/snapshots/order.jsonl"),
        "{revisions:?}"
    );
    assert!(
        revisions
            .iter()
            .any(|p| p.starts_with("revisions/documents/")),
        "{revisions:?}"
    );

    // The records store the package serves, by the digest a citation token
    // names, so a checker with only the package tells issued tokens apart.
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dest.join("cec-manifest.json")).unwrap()).unwrap();
    assert_eq!(
        manifest["atlas"]["atoms_sha256"].as_str(),
        Some(
            kernel_types::Sha256Hash::of(&std::fs::read(root.join("atlas/atoms.json")).unwrap())
                .to_hex()
                .as_str()
        )
    );
    let install_recipe = dir.path().join("install-recipe.toml");
    std::fs::write(
        &install_recipe,
        format!(
            "{}\n{}",
            std::fs::read_to_string(&recipe).unwrap(),
            prebuilt_block(&published, "test/history", "main")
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
    .expect("install");
    let arrived = history::archived_families(&installed.dest).unwrap();
    assert_eq!(arrived.len(), held.len());
    for ((a, la), (b, lb)) in held.iter().zip(&arrived) {
        assert_eq!(a, b, "the same archive, by its content id");
        assert_eq!(la.rows, lb.rows, "with the same records");
    }
    assert_eq!(
        history::snapshot_order(&installed.dest).unwrap(),
        history::snapshot_order(&root).unwrap()
    );
    let mut departed = Vec::new();
    corpus_index::index::for_each_document_row(
        corpus_index::index::revisions_dir(&installed.dest),
        |row| {
            departed.push(row.doc_id.clone());
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(departed, vec!["a".to_string()]);
}

/// The atlas's seed table (`atlas/atoms_ann.lance`) publishes with the
/// family and a layer install restores it fresh, so the installed graph is
/// searched by meaning with no embedding: built at install, sep-all's 204,777
/// atoms took ~3 h (2026-12-19).
#[tokio::test]
async fn the_seed_table_publishes_and_installs_with_the_family() {
    use corpus_engine::enrichment::atlas::ann_store::ann_table_is_fresh;
    use corpus_engine::enrichment::atlas::context_loader::{backfill_ann, AtlasContextFilter};
    let dir = tempfile::tempdir().unwrap();
    let (root, recipe) = build(dir.path()).await;
    let chunks = read_chunks_layer(&root).unwrap();
    let first = chunks.first().unwrap();
    write_atlas(&root, first.chunk_id, &first.doc_id, "alpha keeps");
    let evidence = LayerEvidence::new(&root).unwrap();
    export_atlas(&root, &root.join("atlas"), "atlas", key(), &evidence).unwrap();
    let embed: EmbedFn = Arc::new(|text: &str| {
        let n = text.len() as f32;
        Box::pin(async move { Ok(vec![n, 1.0, 0.0, 0.0]) })
    });
    let filter = AtlasContextFilter {
        min_description_chars: 10,
        depth_allowlist: vec!["extracted".into()],
        max_entries: None,
        top_k: 3,
        include_claims: false,
        include_tensions: false,
        include_configurations: false,
        include_declared_claim_types: false,
        seed_kinds: None,
    };
    backfill_ann(&embed, &root.join("atlas"), ID, &filter)
        .await
        .unwrap();

    let dest = dir.path().join("repo");
    let report = publish_corpus(PublishOptions {
        corpus_root: root.clone(),
        recipe_path: recipe.clone(),
        dest: dest.clone(),
        grant: kernel_types::Custody::PublicWeb,
        hf_repo: Some("test/ontology".into()),
        enrichment_dir: None,
        snapshot: false,
    })
    .await
    .expect("publish");
    let seeds: Vec<_> = report.files.iter().filter(|f| f.layer == "seeds").collect();
    assert_eq!(seeds.len(), 2, "the table and its population marker");
    assert_eq!(seeds.iter().map(|f| f.rows).sum::<u64>(), 2);

    let install_recipe = dir.path().join("install-recipe.toml");
    std::fs::write(
        &install_recipe,
        format!(
            "{}\n{}",
            std::fs::read_to_string(&recipe).unwrap(),
            prebuilt_block(&report, "test/ontology", "main")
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
    .expect("install");
    let atlas = installed.dest.join("atlas");
    assert!(
        ann_table_is_fresh(&atlas),
        "the installed seed table is fresh"
    );
    let rows = corpus_engine_atlas_reader::ann_store::AnnSeedTable::open_for_atlas(&atlas)
        .await
        .unwrap()
        .all_rows()
        .await
        .unwrap();
    assert_eq!(rows.len(), 2);
}
