// SPDX-License-Identifier: AGPL-3.0-or-later
//! Relations a document's own fields state (spec/ONTOLOGY.md 4.13) from
//! several kinds of document in one JSON pull (`[[extract.documents]]`, both
//! Additions approved 2026-12-17), end to end with no model: a page of a
//! repository's issues and pull requests, as GitHub's GraphQL answers, read
//! into issue and change documents; `fixes` from each change's `closes` list
//! and `authored` from its author; RESOLVE with no reader; a typed query
//! through `ceek-enrich tool ask`; and the answer citing the relation checked
//! by `tool check`, its pin reopened in the document's record.

use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use corpus_engine::{CorpusEngine, CorpusSpec, EmbedFn};
use serde_json::{Value, json};

const CORPUS: &str = "repo-demo";
const EMBED_MODEL: &str = "qwen3-embedding-0.6b";

fn write_recipe(root: &Path) -> std::path::PathBuf {
    let page = json!({"data": {"repository": {
        "issues": {"nodes": [
            {"number": 5, "title": "Crash on load", "body": "It crashes on load.", "author": {"login": "ana"}},
            {"number": 6, "title": "Typo in docs", "body": "The docs misspell it.", "author": {"login": "bo"}}]},
        "pullRequests": {"nodes": [
            {"number": 8, "title": "Fix the docs", "body": "Fixes the typo and more.", "author": {"login": "cy"},
             "closingIssuesReferences": {"nodes": [{"number": 6}, {"number": 9}]}},
            {"number": 10, "title": "Fix load", "body": "Loads again.", "author": {"login": "ana"},
             "closingIssuesReferences": {"nodes": [{"number": 5}]}}]}}}});
    let source = root.join("page.json");
    std::fs::write(&source, page.to_string()).unwrap();
    let recipe = root.join("recipe.toml");
    std::fs::write(
        &recipe,
        format!(
            r#"[corpus]
id = "{CORPUS}"
name = "repository demo"
description = "Issues and pull requests of one repository, as one GraphQL page."
license = ""
mesh_sharing = false
query_sharing = false
strip_think_blocks = false

[acquire]
type = "local_file"
path = "{source}"

[[extract.documents]]
kind = "issue"
document_path = "$.data.repository.issues.nodes[*]"
content_template = "{{title}}\n\n{{body}}"
title_field = "title"
id_field = "number"
fields = {{ issue_number = "$.number", author = "$.author.login" }}

[[extract.documents]]
kind = "change"
document_path = "$.data.repository.pullRequests.nodes[*]"
content_template = "{{title}}\n\n{{body}}"
title_field = "title"
id_field = "number"
fields = {{ change_number = "$.number", author = "$.author.login", closes = "$.closingIssuesReferences.nodes[*].number" }}

[extract]
type = "json"

[chunk]
type = "paragraph"
max_chars = 4096
overlap_chars = 0

[index]
fts = true
vector = false
embedding_model = "{EMBED_MODEL}"
embedding_dimensions = 1024
store_texts = true

[enrichment]
enabled = true
type = "atlas"

[enrichment.ontology]
version = 1
guidance = "A repository's issues and the pull requests that close them."

[enrichment.ontology.change]
document = {{ id = "id", author = "author" }}

[[enrichment.ontology.types]]
name = "issue"
kind = "entity"
attributes = [{{ name = "number", type = "text" }}]
identity = ["number"]
source = {{ metadata = ["issue_number"], attributes = {{ number = "value" }} }}

[[enrichment.ontology.types]]
name = "change"
kind = "entity"
attributes = [{{ name = "number", type = "text" }}]
identity = ["number"]
source = {{ metadata = ["change_number"], attributes = {{ number = "value" }} }}

[[enrichment.ontology.types]]
name = "person"
kind = "entity"
attributes = [{{ name = "login", type = "text" }}]
identity = ["login"]
source = {{ metadata = ["author"], attributes = {{ login = "value" }} }}

[[enrichment.ontology.types]]
name = "fixes"
kind = "relation"
from = "change"
to = "issue"
source = {{ metadata = ["closes"], from_field = "change_number", documents = {{ kind = ["change"] }} }}

[[enrichment.ontology.types]]
name = "authored"
kind = "relation"
from = "person"
to = "change"
source = {{ metadata = ["author"], to_field = "change_number", documents = {{ kind = ["change"] }} }}
"#,
            source = source.display()
        ),
    )
    .unwrap();
    recipe
}

async fn ingest(root: &Path) {
    let recipes = root.join("recipes");
    let registered =
        corpus_engine::recipe_install::register(&write_recipe(root), &recipes).unwrap();
    let recipe = corpus_engine::Recipe::from_file(&registered.registered_at).unwrap();
    let embed: EmbedFn = Arc::new(|_| Box::pin(async { Ok(vec![0.5f32; 1024]) }));
    CorpusEngine::new(recipes, root.join("indexes"), embed)
        .with_embedding_model(EMBED_MODEL)
        .ingest(&CorpusSpec::Inline(Box::new(recipe)), None)
        .await
        .unwrap();
}

fn command(root: &Path) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_ceek-enrich"));
    c.env("SOVEREIGN_DATA_DIR", root)
        .env_remove("SVRNMESH_DATA_DIR")
        .env("SOVEREIGN_DAEMON_URL", "http://127.0.0.1:9")
        .env_remove("SVRNMESH_DAEMON_URL");
    c
}

fn run(root: &Path, args: &[&str]) -> (bool, String, String) {
    let out = command(root).args(args).output().unwrap();
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
    )
}

#[tokio::test]
async fn a_repositorys_relations_come_from_its_records_fields_and_check() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    ingest(root).await;
    let (ok, out, err) = run(root, &["init", CORPUS, "--from-corpus", CORPUS]);
    assert!(ok, "init: {out}\n{err}");
    std::fs::write(
        root.join("enrichment").join(CORPUS).join("answers.jsonl"),
        "",
    )
    .unwrap();
    let (ok, out, err) = run(
        root,
        &["resolve", CORPUS, "--no-reader", "--asker", "replay"],
    );
    assert!(ok, "resolve: {out}\n{err}");
    let (ok, eout, err) = run(root, &["ontology", "export", CORPUS]);
    assert!(ok, "export: {eout}\n{err}");
    // Issue 9 has no document: the `closes` value names no record and makes
    // no relation, said in the resolve's summary; the other three land.
    assert!(out.contains("fixes"), "{out}");

    let ask = |query: Value| {
        let (ok, out, err) = run(
            root,
            &[
                "tool",
                "ask",
                &json!({ "corpus": CORPUS, "query": query }).to_string(),
                "--json",
            ],
        );
        assert!(ok, "ask {query}: {out}\n{err}");
        serde_json::from_str::<Value>(&out).unwrap()
    };
    let fixed_6 = ask(json!({ "target_type": "change", "relations": [
        { "relation": "fixes", "other_type": "issue", "other_name": "6" }] }));
    let rows = fixed_6["rows"]
        .as_array()
        .unwrap_or_else(|| panic!("{fixed_6:#}"));
    assert_eq!(rows.len(), 1, "{fixed_6:#}");
    assert_eq!(rows[0]["name"], "8", "{fixed_6:#}");
    let by_ana = ask(json!({ "target_type": "change", "relations": [
        { "relation": "authored", "other_type": "person", "other_name": "ana" }] }));
    let names: Vec<&str> = by_ana["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|r| r["name"].as_str())
        .collect();
    assert_eq!(names, ["10"], "{by_ana:#}");

    // Change 8's evidence bundle cites the relation: its pin is the change's
    // own record.
    let (ok, out, err) = run(root, &["ontology", "bundle", CORPUS, "8", "--json"]);
    assert!(ok, "bundle: {out}\n{err}");
    let bundle: Value = serde_json::from_str(&out).unwrap_or_else(|e| panic!("{e}: {out}"));
    let cited: Vec<&Value> = bundle["coverage"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|c| c["cite"].is_string())
        .collect();
    assert!(
        !cited.is_empty(),
        "no relation of change 8 is cited: {bundle:#}"
    );
    let token = cited[0]["cite"].as_str().unwrap().to_string();
    let (ok, out, err) = run(
        root,
        &[
            "tool",
            "check",
            &json!({ "corpus": CORPUS, "question": "Which change fixed issue 6?",
                   "answer": format!("Change 8 fixed issue 6. [{token}]") })
            .to_string(),
            "--json",
        ],
    );
    assert!(ok, "check: {out}\n{err}");
    let checked: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(checked["checked"]["faults"], 0, "{checked:#}");
}
