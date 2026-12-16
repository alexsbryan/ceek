// SPDX-License-Identifier: AGPL-3.0-or-later
//! `ontology export-atlases` (docs/SEP_EVAL_PLAN.md step 4): sibling atlases
//! become one family over the main corpus's chunks, each record placed by
//! quote. The 2.5 atlas is excluded and named; the originals are not touched.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use corpus_engine::ontology::{export_atlases, LayerEvidence};
use corpus_engine::{CorpusEngine, CorpusSpec, Recipe};
use corpus_index::index::{read_ontology_layer, OntologyKey};
use corpus_index::types::EmbedFn;

const ID: &str = "sep";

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

async fn build(dir: &Path) -> PathBuf {
    let source = dir.join("documents.jsonl");
    let mut body = String::new();
    for (id, text) in [
        (
            "alpha",
            "Alpha begins here. The middle words hold a quote that spans one chunk. Alpha ends here.",
        ),
        ("beta", "Beta text only."),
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
        "[corpus]\nid = \"{ID}\"\nname = \"Field atlas\"\ndescription = \"d\"\nlicense = \"MIT\"\n\
         mesh_sharing = false\nschema_version = 1\n\n[acquire]\ntype = \"local_file\"\n\
         path = \"{}\"\n\n[extract]\ntype = \"jsonl\"\ncontent_field = \"content\"\n\
         title_field = \"title\"\n\n[chunk]\ntype = \"paragraph\"\nmax_chars = 2000\n\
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
    dir.join("indexes").join(ID)
}

fn write_atlas(
    root: &Path,
    name: &str,
    schema: &str,
    atoms: serde_json::Value,
    edge: Option<&str>,
) {
    let atlas = root.join(name).join("atlas");
    std::fs::create_dir_all(&atlas).unwrap();
    let atoms = serde_json::json!({ "schema_version": schema, "atoms": atoms });
    std::fs::write(
        atlas.join("atoms.json"),
        serde_json::to_vec_pretty(&atoms).unwrap(),
    )
    .unwrap();
    let edges = match edge {
        Some(quote) => serde_json::json!({
            "schema_version": "2.0",
            "edges": [{
                "id": "edge-00001",
                "edge_type": "Involves",
                "source": "entity-0001",
                "target": "entity-0002",
                "evidence": [{
                    "chunk_id": "sec_0001",
                    "passage_preview": quote,
                }],
                "confidence": 1.0,
                "provenance": "derived",
            }],
        }),
        None => serde_json::json!({ "schema_version": "2.0", "edges": [] }),
    };
    std::fs::write(
        atlas.join("edges.json"),
        serde_json::to_vec_pretty(&edges).unwrap(),
    )
    .unwrap();
}

fn entity(id: &str, quote: &str) -> serde_json::Value {
    serde_json::json!({
        "atom_type": "Entity",
        "data": {
            "id": id,
            "canonical_name": id,
            "entity_type": "concept",
            "first_appearance": {
                "chunk_id": "sec_0001",
                "passage_preview": quote,
            },
            "description": "a fixture entity",
            "salience": 0.5,
            "enrichment_depth": "extracted",
        }
    })
}

fn key() -> OntologyKey {
    OntologyKey {
        ontology_version: "2.0".into(),
        pass: "philosophy_atlas".into(),
        pass_version: "5c4752fb".into(),
        config_sha256: "3ce8460d".into(),
        model: "test-model".into(),
        input_fingerprint: String::new(),
    }
}

fn checksum(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut files = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(next) = stack.pop() {
        for entry in std::fs::read_dir(&next).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else {
                files.push((path.clone(), std::fs::read(&path).unwrap()));
            }
        }
    }
    files.sort();
    files
}

#[tokio::test]
async fn sibling_atlases_become_one_family_placed_by_quote() {
    let dir = tempfile::tempdir().unwrap();
    let root = build(dir.path()).await;
    let indexes = dir.path().join("indexes");
    write_atlas(
        &indexes,
        "sep-alpha",
        "2.0",
        serde_json::json!([
            entity("entity-0001", "middle words hold a quote"),
            entity("entity-0002", "words that are not here"),
        ]),
        Some("Alpha begins here\u{2026}Alpha ends here"),
    );
    write_atlas(
        &indexes,
        "sep-beta",
        "2.0",
        serde_json::json!([entity("entity-0003", "Beta text only")]),
        None,
    );
    write_atlas(
        &indexes,
        "sep-gamma",
        "2.5",
        serde_json::json!([entity("entity-0004", "unread")]),
        None,
    );

    let originals: Vec<_> = ["sep-alpha", "sep-beta", "sep-gamma"]
        .iter()
        .map(|name| (name.to_string(), checksum(&indexes.join(name))))
        .collect();

    let dirs: Vec<PathBuf> = ["sep-alpha", "sep-beta", "sep-gamma"]
        .iter()
        .map(|name| indexes.join(name).join("atlas"))
        .collect();
    let evidence = LayerEvidence::new(&root).unwrap();
    let report = export_atlases(&root, &dirs, "field", key(), &evidence).unwrap();

    assert_eq!(report.records, 4, "three atoms and one edge");
    assert_eq!(report.placed, 3);
    assert_eq!(
        report
            .unplaced
            .get(&corpus_engine::ontology::Unplaced::NoChunk),
        Some(&1),
        "the absent quote stays unplaced"
    );
    assert_eq!(
        report.excluded,
        vec![("sep-gamma".to_string(), "2.5".to_string())]
    );

    let family = read_ontology_layer(&root, "field").unwrap().unwrap();
    assert_eq!(family.key.pass, "philosophy_atlas");
    assert_eq!(family.key.ontology_version, "2.0");
    assert_eq!(family.rows.len(), 4);
    let placed = family
        .rows
        .iter()
        .filter(|row| row.chunk_id.is_some())
        .count();
    assert_eq!(placed, 3);
    let unplaced = family
        .rows
        .iter()
        .find(|row| row.record_id == "entity-0002")
        .unwrap();
    assert_eq!(unplaced.chunk_id, None);
    let alpha = family
        .rows
        .iter()
        .find(|row| row.record_id == "entity-0001")
        .unwrap();
    assert!(
        !alpha.doc_id.is_empty(),
        "a placed record names its document"
    );
    assert_eq!(
        unplaced.doc_id, alpha.doc_id,
        "an unplaced record keeps its atlas's article"
    );

    for (name, before) in originals {
        assert_eq!(before, checksum(&indexes.join(&name)), "{name} changed");
    }
}
