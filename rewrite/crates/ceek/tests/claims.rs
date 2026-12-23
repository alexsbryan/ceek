use ceek_corpus::claims::ClaimValue;
use ceek_corpus::{Recipe, Store};
use corpus_protocol::{Custody, Query, Read, Status};
use sha2::{Digest, Sha256};
use std::{fs, path::Path};

fn recipe() -> Recipe {
    serde_json::from_value(serde_json::json!({
        "corpus": "synthetic-claims",
        "scope": "Synthetic claim reading",
        "custody": "Personal",
        "split_headings": false,
        "ontology": { "fields": { "record.placeholder": "Many" } },
        "types": [
            {
                "name": "doc_default",
                "kind": "claim",
                "attributes": [
                    { "name": "name", "type": "text" },
                    { "name": "amount", "type": "quantity" },
                    { "name": "value", "type": "text" }
                ],
                "rules": [
                    {
                        "id": "field-default",
                        "pattern": "`(?<name>[a-z_]+)`: (?<value>[^.\\n]+?)\\. Default: `(?<amount>-?[0-9][0-9.]*)`",
                        "documents": { "kind": ["doc"] }
                    },
                    {
                        "id": "field-entry",
                        "pattern": "`(?<name>[a-z_]+)`: ",
                        "documents": { "kind": ["doc"] }
                    }
                ]
            },
            {
                "name": "doc_program",
                "kind": "claim",
                "attributes": [{ "name": "name", "type": "text" }],
                "rules": [{
                    "id": "program-targets",
                    "pattern": "TARGETS=\"(?<list>[^\"]+)\"",
                    "each": {
                        "group": "list",
                        "field": "name",
                        "split": "\\s+",
                        "item": "(?<value>llama-[a-z0-9-]+)"
                    },
                    "documents": { "kind": ["doc"] }
                }]
            },
            {
                "name": "code_file",
                "kind": "claim",
                "attributes": [{ "name": "path", "type": "text" }],
                "rules": [{
                    "id": "path-rule",
                    "pattern": "path (?<path>[A-Za-z0-9_./-]+)",
                    "documents": { "kind": ["code"], "ext": ["h"] }
                }]
            },
            {
                "name": "word",
                "kind": "entity",
                "attributes": [{ "name": "spelling", "type": "text" }],
                "identity": ["spelling"],
                "source": {
                    "metadata": ["names"],
                    "attributes": { "spelling": "value" }
                }
            }
        ]
    }))
    .unwrap()
}

fn write_jsonl(path: &Path) -> Vec<corpus_protocol::Document> {
    fs::write(
        path,
        concat!(
            r#"{"id":"manual","content":"`repeat_penalty`: Control repetition. Default: `1.1`\n`content`: The text.\nTARGETS=\"llama-run llama-bench skip\"\nuse --top-p <n> now\n","url":"https://example.test/manual.md","kind":"doc","ext":"md","names":["manual","repeat_penalty"]}"#,
            "\n",
            r#"{"id":"header","content":"path common/common.h\n","url":"https://example.test/header.h","kind":"code","ext":"h","names":["params","repeat_penalty"]}"#,
            "\n",
            r#"{"id":"source","content":"path tools/server.cpp\n","url":"https://example.test/source.cpp","kind":"code","ext":"cpp","names":["top_p"]}"#,
            "\n"
        ),
    )
    .unwrap();
    recipe().sources(path).unwrap()
}

fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

#[test]
fn claims_read_attributes_filters_items_quantities_spans_and_entities() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("manual.jsonl");
    let docs = write_jsonl(&source);
    assert_eq!(docs.len(), 3);
    let recipe = recipe();
    let store = Store::new(temp.path().join("built"));
    let snapshot = store.build(&recipe, docs).unwrap();

    let records = snapshot.claims();
    let of_type = |name: &str| -> Vec<_> { records.iter().filter(|r| r.r#type == name).collect() };

    // One rule yields a multi-attribute claim; its shorter sibling span inside
    // the longer match of the same type is suppressed, while the shorter match
    // on the next line stands.
    let defaults = of_type("doc_default");
    assert_eq!(defaults.len(), 2, "{defaults:#?}");
    let full = defaults
        .iter()
        .find(|r| r.rule_id == "field-default")
        .expect("long field default");
    assert_eq!(
        full.attributes["name"],
        ClaimValue::Text("repeat_penalty".into())
    );
    assert_eq!(
        full.attributes["value"],
        ClaimValue::Text("Control repetition".into())
    );
    assert_eq!(
        full.attributes["amount"],
        ClaimValue::Number(serde_json::Number::from_f64(1.1).unwrap())
    );
    let entry = defaults
        .iter()
        .find(|r| r.rule_id == "field-entry")
        .expect("short field entry");
    assert_eq!(entry.attributes["name"], ClaimValue::Text("content".into()));
    assert!(!entry.attributes.contains_key("amount"));
    for record in [full, entry] {
        assert_eq!(record.citations.len(), 1);
        let cite = &record.citations[0];
        assert_eq!(cite.at, *snapshot.reference());
        let doc = snapshot
            .documents()
            .iter()
            .find(|d| d.id == cite.document)
            .unwrap();
        let span: String = doc
            .text
            .chars()
            .skip(cite.start)
            .take(cite.end - cite.start)
            .collect();
        assert!(span.starts_with('`'));
        assert_eq!(cite.record_hash, sha(&serde_json::to_vec(doc).unwrap()));
        assert_eq!(cite.quote_hash, sha(span.as_bytes()));
        assert_eq!(snapshot.reopen(cite).unwrap().quote, span);
    }

    // A document filter excludes the .cpp file by extension; the excluded
    // document is reported unread by name rather than defaulted as empty.
    let files = of_type("code_file");
    assert_eq!(files.len(), 1, "{files:#?}");
    assert_eq!(
        files[0].attributes["path"],
        ClaimValue::Text("common/common.h".into())
    );
    assert_eq!(files[0].citations[0].document, "header");
    assert_eq!(snapshot.claims_layer().unread, vec!["source".to_string()]);

    // each/split/item expands one group into one record per matching item.
    let mut programs: Vec<_> = of_type("doc_program")
        .into_iter()
        .map(|r| r.attributes["name"].as_text().unwrap().to_string())
        .collect();
    programs.sort();
    assert_eq!(programs, vec!["llama-bench", "llama-run"]);
    assert!(
        of_type("doc_program")
            .iter()
            .all(|r| r.citations.len() == 1)
    );

    // Entity records come from a document metadata list and deduplicate.
    let mut words: Vec<_> = of_type("word")
        .into_iter()
        .map(|r| r.attributes["spelling"].as_text().unwrap().to_string())
        .collect();
    words.sort();
    assert_eq!(words, vec!["manual", "params", "repeat_penalty", "top_p"]);
    let entity = of_type("word")
        .into_iter()
        .find(|r| r.attributes["spelling"].as_text() == Some("params"))
        .unwrap();
    assert!(entity.entity);
    assert_eq!(entity.rule_id, "metadata:names");
    assert!(entity.citations.is_empty());

    // Claims are persisted with the revision and survive package reinstall.
    let package = temp.path().join("package");
    store.pack(snapshot.reference(), &package).unwrap();
    let other = Store::new(temp.path().join("installed"));
    let installed = other.install(&package, snapshot.reference()).unwrap();
    assert_eq!(installed.reference(), snapshot.reference());
    assert_eq!(installed.claims(), snapshot.claims());
    assert_eq!(installed.claims_layer().unread, vec!["source".to_string()]);
}

#[test]
fn existing_recipe_builds_unchanged_without_claims() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/falkirk");
    let recipe = Recipe::load(&fixture.join("recipe.json")).unwrap();
    let value = serde_json::to_value(&recipe).unwrap();
    assert!(value.get("types").is_none());
    let docs = recipe.sources(&fixture.join("source")).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let snapshot = Store::new(temp.path()).build(&recipe, docs).unwrap();
    assert!(snapshot.claims().is_empty());
    assert!(snapshot.claims_layer().unread.is_empty());
    let answer = snapshot.query(&Query::field("tram.cost")).unwrap();
    assert_eq!(answer.status, Status::Stated);
    assert_eq!(answer.rows.len(), 1);
    assert_eq!(answer.rows[0].fact.value, "£223,400");
    assert_eq!(answer.rows[0].cite.at, *snapshot.reference());
    assert_eq!(answer.rows[0].cite.document, "act-and-construction.md");
}

#[test]
fn malformed_rules_unknown_attributes_and_missing_groups_are_refused_by_name() {
    let base = serde_json::to_value(recipe()).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("manual.jsonl");
    let docs = write_jsonl(&source);
    let cases: Vec<(&str, serde_json::Value, &str)> = vec![
        (
            "bad pattern",
            serde_json::json!({
                "id": "broken-pattern",
                "pattern": "`(?<name>[a-z_]+)` (",
                "documents": { "kind": ["doc"] }
            }),
            "broken-pattern",
        ),
        (
            "unknown capture attribute",
            serde_json::json!({
                "id": "unknown-capture",
                "pattern": "`(?<mystery>[a-z_]+)`: ",
                "documents": { "kind": ["doc"] }
            }),
            "mystery",
        ),
        (
            "unknown fixed attribute",
            serde_json::json!({
                "id": "unknown-fixed",
                "pattern": "`(?<name>[a-z_]+)`: ",
                "fields": { "bogus": "x" },
                "documents": { "kind": ["doc"] }
            }),
            "bogus",
        ),
        (
            "missing each group",
            serde_json::json!({
                "id": "missing-group",
                "pattern": "TARGETS=\"(?<list>[^\"]+)\"",
                "each": { "group": "absent", "field": "name", "split": "\\s+" },
                "documents": { "kind": ["doc"] }
            }),
            "absent",
        ),
    ];
    for (label, rule, needle) in cases {
        let mut value = base.clone();
        value["types"][1]["rules"] = serde_json::json!([rule]);
        let bad: Recipe = serde_json::from_value(value).unwrap();
        let store = Store::new(temp.path().join(label.replace(' ', "-")));
        let err = store
            .build(&bad, docs.clone())
            .err()
            .expect("malformed rule must be refused");
        let text = format!("{err:#}");
        assert!(
            text.contains(needle),
            "{label}: {needle:?} missing from {text:?}"
        );
        assert!(
            store.head().is_err(),
            "{label}: refused build published CURRENT"
        );
    }
}

#[test]
fn non_numeric_quantity_is_refused_by_name() {
    let mut value = serde_json::to_value(recipe()).unwrap();
    value["types"][0]["rules"][0] = serde_json::json!({
        "id": "bad-quantity",
        "pattern": "`(?<name>[a-z_]+)`: (?<amount>[A-Za-z]+)",
        "documents": { "kind": ["doc"] }
    });
    let bad: Recipe = serde_json::from_value(value).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("manual.jsonl");
    let docs = write_jsonl(&source);
    let store = Store::new(temp.path().join("bad-quantity"));
    let err = store
        .build(&bad, docs)
        .err()
        .expect("bad quantity must be refused");
    let text = format!("{err:#}");
    assert!(text.contains("amount"), "{text}");
    assert!(text.contains("bad-quantity"), "{text}");
    assert!(store.head().is_err());
}

#[test]
fn deferred_document_is_reported_unread_by_name() {
    let mut recipe = recipe();
    recipe.deferred.insert("header".into());
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("manual.jsonl");
    let docs = write_jsonl(&source);
    let store = Store::new(temp.path().join("deferred"));
    let snapshot = store.build(&recipe, docs).unwrap();
    assert!(
        snapshot
            .claims_layer()
            .unread
            .contains(&"header".to_string())
    );
    assert!(
        snapshot
            .claims()
            .iter()
            .all(|r| { r.citations.iter().all(|c| c.document != "header") })
    );
    assert_eq!(snapshot.documents()[1].custody, Custody::Personal);
}
