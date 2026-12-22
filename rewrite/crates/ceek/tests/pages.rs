//! Local viewer pages: accessible `/map`, `/explore` and `/claims` views over
//! injected read ports, plus the pinned projections and exact receipts they
//! display.
use ceek::api::{
    Capability, CitationInput, ExactSelector, Host, HostError, PROTOCOL_VERSION, Reply, Request,
};
use ceek_corpus::{Recipe, Store};
use corpus_protocol::{CorpusRef, Read};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn ui_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../ui")
}

fn read_ui(name: &str) -> String {
    let path = ui_dir().join(name);
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

fn write_recipe(path: &Path, corpus: &str, rules: &[(&str, &str)]) -> Recipe {
    let ontology: BTreeMap<String, &str> = rules
        .iter()
        .map(|(field, _)| ((*field).to_string(), "One"))
        .collect();
    let rules_json: Vec<Value> = rules
        .iter()
        .map(|(field, pattern)| {
            json!({
                "field": field,
                "pattern": pattern,
                "subject": "record"
            })
        })
        .collect();
    fs::write(
        path,
        serde_json::to_vec(&json!({
            "corpus": corpus,
            "scope": format!("Synthetic pages corpus {corpus}"),
            "custody": "Personal",
            "split_headings": false,
            "ontology": { "fields": ontology },
            "rules": rules_json
        }))
        .unwrap(),
    )
    .unwrap();
    Recipe::load(path).unwrap()
}

fn write_records(path: &Path, records: &[Value]) {
    let mut body = String::new();
    for record in records {
        body.push_str(&serde_json::to_string(record).unwrap());
        body.push('\n');
    }
    fs::write(path, body).unwrap();
}

fn build_root(
    dir: &Path,
    corpus: &str,
    rules: &[(&str, &str)],
    records: &[Value],
) -> (Recipe, CorpusRef) {
    fs::create_dir_all(dir).unwrap();
    let recipe_path = dir.join("recipe.json");
    let recipe = write_recipe(&recipe_path, corpus, rules);
    let records_path = dir.join("records.jsonl");
    write_records(&records_path, records);
    let docs = recipe.sources(&records_path).unwrap();
    let snapshot = Store::new(dir.join("store")).build(&recipe, docs).unwrap();
    (recipe, snapshot.reference().clone())
}

#[test]
fn ui_shell_is_accessible_and_renders_untrusted_text_as_text() {
    let index = read_ui("index.html");
    let app = read_ui("app.js");
    let style = read_ui("style.css");
    let test = read_ui("test.mjs");

    assert!(index.contains("<!doctype html>") || index.contains("<!DOCTYPE html>"));
    assert!(index.contains("lang=\"en\""), "{index}");
    assert!(index.contains("name=\"viewport\""), "{index}");
    assert!(index.contains("<main"), "{index}");
    assert!(index.contains("<noscript"), "{index}");
    assert!(index.contains("aria-label"), "{index}");
    assert!(index.contains("app.js"), "{index}");
    assert!(index.contains("style.css"), "{index}");
    for route in ["/map", "/explore", "/claims"] {
        assert!(index.contains(route), "index.html missing {route}");
        assert!(app.contains(route), "app.js missing {route}");
    }
    for forbidden in [
        "innerHTML",
        "outerHTML",
        "insertAdjacentHTML",
        "document.write",
    ] {
        assert!(
            !app.contains(forbidden),
            "app.js must render untrusted content as text, found {forbidden}"
        );
    }
    assert!(app.contains("createTextNode"));
    assert!(app.contains("export function createViewer"));
    assert!(app.contains("export function highlightScalars"));
    assert!(app.contains("export function routeOf"));
    assert!(style.contains(":focus-visible"));
    assert!(style.contains("@media"));
    assert!(test.contains("node:test"));
    assert!(test.contains("node:assert"));
}

#[test]
fn projections_cover_93_matches_missing_data_and_prior_revisions() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path();
    let dir = cwd.join("corpus");
    let rules = [("record.cost", "cost (?<value>£[0-9]+)")];
    let mut records = Vec::new();
    for i in 0..93 {
        records.push(json!({
            "id": format!("doc-{i:02}"),
            "content": format!("synthetic candidate record {i} cost £{}", 100 + i),
            "url": format!("https://example.test/doc-{i:02}"),
            "author": "Ada",
            "bucket": format!("bucket-{:02}", i % 12),
            "date": format!("2026-01-{:02}", (i % 28) + 1),
            "edition": "A"
        }));
    }
    records.push(json!({
        "id": "other",
        "content": "synthetic candidate record outside cost £999",
        "url": "https://example.test/other"
    }));
    let (recipe, pin1) = build_root(&dir, "pages", &rules, &records);
    let read = Host::new(Capability::ReadOnly).allowing(cwd);

    let map1 = match read
        .dispatch(
            PROTOCOL_VERSION,
            Request::Map {
                root: dir.join("store"),
                at: None,
                since: None,
                group_by: Some("bucket".into()),
                time_by: Some("date".into()),
            },
        )
        .unwrap()
    {
        Reply::Map(map) => map,
        _ => panic!("expected map projection"),
    };
    assert_eq!(map1.at, pin1);
    assert_eq!(map1.documents.len(), 94);
    assert_eq!(map1.groups.len(), 12);
    assert_eq!(map1.missing, 1);
    let doc0 = map1
        .documents
        .iter()
        .find(|doc| doc.document == "doc-00")
        .unwrap();
    assert_eq!(doc0.time.as_deref(), Some("2026-01-01"));
    assert_eq!(doc0.group.as_deref(), Some("bucket-00"));
    let other = map1
        .documents
        .iter()
        .find(|doc| doc.document == "other")
        .unwrap();
    assert!(other.time.is_none());
    assert!(other.group.is_none());
    let old_doc0_hash = doc0.record_hash.clone();

    let explore = match read
        .dispatch(
            PROTOCOL_VERSION,
            Request::Explore {
                root: dir.join("store"),
                at: Some(pin1.clone()),
                since: None,
                fields: BTreeMap::from([("author".to_string(), "Ada".to_string())]),
                contains: Some("candidate".into()),
                by: Some("bucket".into()),
                limit: 10,
            },
        )
        .unwrap()
    {
        Reply::Explore(explore) => explore,
        _ => panic!("expected explore projection"),
    };
    assert_eq!(explore.total, 94);
    assert_eq!(explore.matched, 93);
    assert_eq!(explore.missing, 0);
    assert_eq!(explore.groups.len(), 10);
    assert_eq!(explore.documents.len(), 10);
    assert!(explore.fields.iter().any(|field| field.field == "author"));

    let missing = match read
        .dispatch(
            PROTOCOL_VERSION,
            Request::Explore {
                root: dir.join("store"),
                at: Some(pin1.clone()),
                since: None,
                fields: BTreeMap::new(),
                contains: Some("outside".into()),
                by: Some("bucket".into()),
                limit: 10,
            },
        )
        .unwrap()
    {
        Reply::Explore(explore) => explore,
        _ => panic!("expected explore projection"),
    };
    assert_eq!(missing.total, 94);
    assert_eq!(missing.matched, 1);
    assert_eq!(missing.missing, 1);
    assert!(missing.groups.is_empty());

    // Edit one record and add another, then build a new pinned revision.
    let mut changed = records.clone();
    changed[0]["content"] = json!("synthetic candidate record 0 cost £150");
    changed[0]["edition"] = json!("B");
    changed.push(json!({
        "id": "doc-93",
        "content": "synthetic candidate record 93 cost £193",
        "url": "https://example.test/doc-93",
        "author": "Ada",
        "bucket": "bucket-00",
        "date": "2026-02-01",
        "edition": "A"
    }));
    let records_path = dir.join("records2.jsonl");
    write_records(&records_path, &changed);
    let docs = recipe.sources(&records_path).unwrap();
    let pin2 = Store::new(dir.join("store"))
        .build(&recipe, docs)
        .unwrap()
        .reference()
        .clone();
    assert_ne!(pin1, pin2);

    // A pinned old view remains at its exact old revision after CURRENT moves.
    let old_map = match read
        .dispatch(
            PROTOCOL_VERSION,
            Request::Map {
                root: dir.join("store"),
                at: Some(pin1.clone()),
                since: None,
                group_by: Some("bucket".into()),
                time_by: Some("date".into()),
            },
        )
        .unwrap()
    {
        Reply::Map(map) => map,
        _ => panic!("expected map projection"),
    };
    assert_eq!(old_map.at, pin1);
    assert_eq!(old_map.documents.len(), 94);
    assert_eq!(
        old_map
            .documents
            .iter()
            .find(|doc| doc.document == "doc-00")
            .unwrap()
            .record_hash,
        old_doc0_hash
    );

    // Refreshing with `since` reports stable-ID additions and changes.
    let new_map = match read
        .dispatch(
            PROTOCOL_VERSION,
            Request::Map {
                root: dir.join("store"),
                at: Some(pin2.clone()),
                since: Some(pin1.clone()),
                group_by: Some("bucket".into()),
                time_by: Some("date".into()),
            },
        )
        .unwrap()
    {
        Reply::Map(map) => map,
        _ => panic!("expected map projection"),
    };
    assert_eq!(new_map.at, pin2);
    assert_eq!(new_map.documents.len(), 95);
    let delta = new_map.delta.as_ref().expect("map revision delta");
    assert_eq!(delta.from, pin1);
    assert_eq!(delta.to, pin2);
    assert!(delta.added.contains(&"document:doc-93".into()), "{delta:?}");
    assert!(
        delta.changed.contains(&"document:doc-00".into()),
        "{delta:?}"
    );
    assert!(delta.removed.is_empty(), "{delta:?}");

    // A missing pin is refused, never silently replaced by the current one.
    let bogus = CorpusRef {
        revision: "f".repeat(64),
        ..pin1.clone()
    };
    let refused = read
        .dispatch(
            PROTOCOL_VERSION,
            Request::Map {
                root: dir.join("store"),
                at: Some(bogus),
                since: None,
                group_by: None,
                time_by: None,
            },
        )
        .unwrap_err();
    assert!(matches!(refused, HostError::Operation(_)), "{refused:?}");
}

#[test]
fn claims_expose_unicode_scalar_offsets_and_exact_receipts() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path();
    let dir = cwd.join("unicode");
    let rules = [("record.note", "(?s)note (?<value>.+?) £[0-9]+")];
    let prefix = "𝔘nïcode 😀 ";
    let quote = "note café <b>bold</b> £10";
    let text = format!("{prefix}{quote}");
    let records = [json!({
        "id": "doc-u",
        "content": text,
        "url": "https://example.test/<script>alert(1)</script>"
    })];
    let (_, pin1) = build_root(&dir, "unicode-pages", &rules, &records);
    let read = Host::new(Capability::ReadOnly).allowing(cwd);
    let claims = match read
        .dispatch(
            PROTOCOL_VERSION,
            Request::Claims {
                root: dir.join("store"),
                at: Some(pin1.clone()),
                since: None,
            },
        )
        .unwrap()
    {
        Reply::Claims(claims) => claims,
        _ => panic!("expected claims projection"),
    };
    assert_eq!(claims.at, pin1);
    assert_eq!(claims.claims.len(), 1);
    let claim = &claims.claims[0];
    assert_eq!(claim.quote, quote);
    assert_eq!(claim.fact.value, "café <b>bold</b>");
    assert_eq!(claim.citation.start, prefix.chars().count());
    assert_eq!(
        claim.citation.end,
        prefix.chars().count() + quote.chars().count()
    );
    assert!(claim.origin.contains("<script>"));
    let sliced: String = text
        .chars()
        .skip(claim.citation.start)
        .take(claim.citation.end - claim.citation.start)
        .collect();
    assert_eq!(sliced, claim.quote);

    let receipt = match read
        .dispatch(
            PROTOCOL_VERSION,
            Request::Read {
                root: dir.join("store"),
                citation: CitationInput::Exact(ExactSelector::from_citation(&claim.citation)),
            },
        )
        .unwrap()
    {
        Reply::Passage(passage) => passage,
        _ => panic!("expected exact passage"),
    };
    assert_eq!(receipt.quote, claim.quote);
    assert_eq!(receipt.origin, claim.origin);
    assert_eq!(receipt.text_hash, claim.text_hash);
    assert!(receipt.facts.contains(&claim.fact));

    // A later edit produces a new claim ID and an explicit revision delta.
    let quote2 = "note café <b>bold</b> £15";
    let records2 = [json!({
        "id": "doc-u",
        "content": format!("{prefix}{quote2}"),
        "url": "https://example.test/<script>alert(1)</script>"
    })];
    let records_path = dir.join("records2.jsonl");
    write_records(&records_path, &records2);
    let (_, pin2) = build_root(&dir, "unicode-pages", &rules, &records2);
    let claims2 = match read
        .dispatch(
            PROTOCOL_VERSION,
            Request::Claims {
                root: dir.join("store"),
                at: Some(pin2.clone()),
                since: Some(pin1.clone()),
            },
        )
        .unwrap()
    {
        Reply::Claims(claims) => claims,
        _ => panic!("expected claims projection"),
    };
    assert_eq!(claims2.at, pin2);
    assert_eq!(claims2.claims.len(), 1);
    let delta = claims2.delta.as_ref().expect("claims revision delta");
    assert_eq!(claims2.claims[0].id, claim.id);
    assert!(delta.changed.contains(&claim.id), "{delta:?}");
    assert!(delta.added.is_empty(), "{delta:?}");
    assert!(delta.removed.is_empty(), "{delta:?}");
}

#[test]
fn ui_node_suite_passes_with_builtins_only() {
    let ui = ui_dir();
    let test = ui.join("test.mjs");
    assert!(test.is_file(), "missing {}", test.display());
    let output = Command::new("node")
        .args(["--test", "test.mjs"])
        .current_dir(&ui)
        .output()
        .unwrap_or_else(|error| panic!("node is required to run ui/test.mjs: {error}"));
    assert!(
        output.status.success(),
        "node --test ui/test.mjs failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
