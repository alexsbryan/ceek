// SPDX-License-Identifier: AGPL-3.0-or-later
//! The ontology layer's default path through the `ceek-enrich` binary on the
//! `layer/issues` fixture, every model answer replayed from
//! `fixtures/issues/answers.jsonl` (recorded on deepseek-flash through
//! `ceek-enrich extract`/`resolve` with `--asker daemon`). The model service
//! is pointed at a closed port, so a question the store does not hold fails
//! the run rather than reaching a model.
//!
//! The corpus is ingested in-process: `ceek-enrich install` embeds through the
//! model service, and this test has none. Re-record after a change to what
//! the reader or RESOLVE asks: run the five verbs live on a scratch
//! `SOVEREIGN_DATA_DIR` and copy its `enrichment/layer-issues/answers.jsonl`.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use corpus_engine::{CorpusEngine, CorpusSpec, EmbedFn};
use serde_json::Value;

const CORPUS: &str = "layer-issues";
const EMBED_MODEL: &str = "qwen3-embedding-0.6b";

fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn fixture_dir() -> PathBuf {
    manifest_dir().join("../sovereign-enrichment-build/tests/fixtures/layer/issues")
}

/// `install` without the model service: the same register-then-ingest, its
/// embedder a fixed vector (the recipe declares `vector = false`, so only
/// the engine's probe reads it).
async fn ingest(root: &Path) {
    let recipes = root.join("recipes");
    let registered =
        corpus_engine::recipe_install::register(&fixture_dir().join("recipe.toml"), &recipes)
            .unwrap();
    let recipe = corpus_engine::Recipe::from_file(&registered.registered_at).unwrap();
    let embed: EmbedFn = Arc::new(|_| Box::pin(async { Ok(vec![0.5f32; 1024]) }));
    CorpusEngine::new(recipes, root.join("indexes"), embed)
        .with_embedding_model(EMBED_MODEL)
        .ingest(&CorpusSpec::Inline(Box::new(recipe)), None)
        .await
        .unwrap();
}

fn ceek_enrich(root: &Path, args: &[&str]) {
    let out = Command::new(env!("CARGO_BIN_EXE_ceek-enrich"))
        .args(args)
        .env("SOVEREIGN_DATA_DIR", root)
        .env_remove("SVRNMESH_DATA_DIR")
        .env("SOVEREIGN_DAEMON_URL", "http://127.0.0.1:9")
        .env_remove("SVRNMESH_DAEMON_URL")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "ceek-enrich {args:?} exited {:?}\nstdout:\n{}\nstderr:\n{}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[tokio::test]
async fn the_default_path_replays_into_the_fixtures_expected_records() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    ingest(root).await;

    ceek_enrich(
        root,
        &[
            "init",
            CORPUS,
            "--from-corpus",
            CORPUS,
            "--chat-model",
            "commonwealth/primary",
            "--embed-model",
            EMBED_MODEL,
            "--embed-base-url",
            "http://127.0.0.1:9",
        ],
    );
    let config: Value = serde_json::from_slice(
        &std::fs::read(root.join("enrichment").join(CORPUS).join("config.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(config["embed_base_url"], "http://127.0.0.1:9");
    std::fs::copy(
        manifest_dir().join("tests/fixtures/issues/answers.jsonl"),
        root.join("enrichment").join(CORPUS).join("answers.jsonl"),
    )
    .unwrap();
    ceek_enrich(root, &["extract", CORPUS, "--full", "--asker", "replay"]);
    ceek_enrich(root, &["resolve", CORPUS, "--asker", "replay"]);
    miniature_of_the_read(root);

    let atoms: Value = serde_json::from_str(
        &std::fs::read_to_string(root.join("indexes").join(CORPUS).join("atlas/atoms.json"))
            .unwrap(),
    )
    .unwrap();
    let atoms: Vec<&Value> = atoms["atoms"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| &a["data"])
        .collect();
    let of_type = |ty: &str| -> Vec<&Value> {
        atoms
            .iter()
            .copied()
            .filter(|a| a["entity_type"] == ty)
            .collect()
    };

    // q1, "List every case and its reporter": the complete case partition.
    let expected: toml::Value =
        toml::from_str(&std::fs::read_to_string(fixture_dir().join("expected.toml")).unwrap())
            .unwrap();
    let q1 = expected["query"]
        .as_array()
        .unwrap()
        .iter()
        .find(|q| q["id"].as_str() == Some("q1"))
        .unwrap();
    let cases = of_type("case");
    assert_eq!(
        cases.len() as i64,
        q1["expected_matched"].as_integer().unwrap(),
        "{cases:#?}"
    );
    for row in q1["rows"].as_array().unwrap() {
        let bind = row["bind"].as_str().unwrap();
        let doc = row["id_bind_from"]["source_doc_id"].as_str().unwrap();
        let quote = row["id_bind_from"]["quote"].as_str().unwrap();
        let case = cases
            .iter()
            .find(|c| c["first_appearance"]["source_doc_id"] == doc)
            .unwrap_or_else(|| panic!("{bind}: no case first appears in {doc}: {cases:#?}"));
        assert!(
            case["description"].as_str().unwrap().contains(quote),
            "{bind}: {case}"
        );
        for r in row["refs"].as_array().unwrap() {
            let attribute = r["attribute"].as_str().unwrap();
            let target = case["attributes"][attribute].as_str().unwrap();
            let person = atoms
                .iter()
                .find(|a| a["id"] == target)
                .unwrap_or_else(|| panic!("{bind}.{attribute} names {target}, no atom"));
            assert_eq!(
                person["entity_type"].as_str(),
                r["type"].as_str(),
                "{person}"
            );
            assert_eq!(
                person["attributes"]["login"].as_str(),
                r["key"].as_str(),
                "{bind}.{attribute}: {person}"
            );
        }
    }
}

/// `ceek-enrich miniature` over the fixture's first two windows, answered
/// from the store: it reads them as `extract` does in a scratch copy, reports
/// every document judged, exits 0, and leaves the store and the scratch
/// directory as they were.
fn miniature_of_the_read(root: &Path) {
    let checkpoint = root
        .join("enrichment")
        .join(CORPUS)
        .join("runs/_phase1_checkpoint.jsonl");
    let answers = root.join("enrichment").join(CORPUS).join("answers.jsonl");
    let before = (
        std::fs::read(&checkpoint).unwrap(),
        std::fs::read(&answers).unwrap(),
    );
    let manifest: Value = serde_json::from_slice(
        &std::fs::read(root.join("indexes").join(CORPUS).join("chapters.json")).unwrap(),
    )
    .unwrap();
    let ids: Vec<&str> = manifest["chapters"]
        .as_array()
        .unwrap()
        .iter()
        .take(2)
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    let scratch = root.join("miniature-scratch");
    let out = Command::new(env!("CARGO_BIN_EXE_ceek-enrich"))
        .args(["miniature", CORPUS, "--chapters", &ids.join(",")])
        .args(["--asker", "replay", "--scratch"])
        .arg(&scratch)
        .env("SOVEREIGN_DATA_DIR", root)
        .env_remove("SVRNMESH_DATA_DIR")
        .env("SOVEREIGN_DAEMON_URL", "http://127.0.0.1:9")
        .env_remove("SVRNMESH_DAEMON_URL")
        .output()
        .unwrap();
    let report: Value = serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "{e}\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    });
    assert!(out.status.success(), "{report:#}");
    assert_eq!(report["format"], "cec-miniature/1");
    assert_eq!(report["clean"], true, "{report:#}");
    assert_eq!(report["chapters"]["asked"], ids.len());
    assert_eq!(report["chapters"]["read"], ids.len(), "{report:#}");
    assert!(
        report["documents"]["judged"].as_u64().unwrap() > 0,
        "{report:#}"
    );
    assert_eq!(report["documents"]["unjudged"], 0);
    // A replay asks no daemon: no call, no cost, nothing projected to cost.
    assert_eq!(report["calls"]["calls"], 0, "{report:#}");
    assert_eq!(
        report["projection"]["chapters"],
        manifest["chapters"].as_array().unwrap().len()
    );
    let after = (
        std::fs::read(&checkpoint).unwrap(),
        std::fs::read(&answers).unwrap(),
    );
    assert!(after == before, "the miniature wrote to the corpus's store");
    assert_eq!(std::fs::read_dir(&scratch).unwrap().count(), 0);
}
