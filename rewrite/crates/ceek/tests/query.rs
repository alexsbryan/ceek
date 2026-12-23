use ceek_records::query::{
    AttributeKind, ClaimQuery, Quantity, QueryRecord, QuerySchema, QueryType, QueryValue, evaluate,
};
use corpus_protocol::Refusal;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::{fs, path::Path, process::Command};

fn schema() -> QuerySchema {
    let mut types = BTreeMap::new();
    let mut add = |name: &str, attrs: &[(&str, AttributeKind)]| {
        let attributes = attrs
            .iter()
            .map(|(key, kind)| ((*key).to_string(), kind.clone()))
            .collect();
        types.insert(name.to_string(), QueryType { attributes });
    };
    add(
        "doc_default",
        &[
            ("name", AttributeKind::Ref("word".into())),
            ("amount", AttributeKind::Quantity),
            ("value", AttributeKind::Text),
        ],
    );
    add(
        "code_default",
        &[
            ("name", AttributeKind::Ref("word".into())),
            ("amount", AttributeKind::Quantity),
            ("value", AttributeKind::Text),
        ],
    );
    add(
        "code_reads",
        &[
            ("name", AttributeKind::Ref("word".into())),
            ("member", AttributeKind::Ref("word".into())),
        ],
    );
    add("word", &[("spelling", AttributeKind::Text)]);
    add(
        "doc_env",
        &[("name", AttributeKind::Ref("constant".into()))],
    );
    add("constant", &[("spelling", AttributeKind::Text)]);
    QuerySchema { types }
}

fn value(raw: Value) -> QueryValue {
    serde_json::from_value(raw).unwrap()
}

fn record(id: &str, kind: &str, attrs: Value) -> QueryRecord {
    let attributes: BTreeMap<String, QueryValue> =
        serde_json::from_value(attrs).expect("record attributes");
    QueryRecord {
        id: id.to_string(),
        r#type: kind.to_string(),
        attributes,
        citations: Vec::new(),
        entity: false,
        identity: None,
    }
}

fn entity(id: &str, kind: &str, identity: &str, attrs: Value) -> QueryRecord {
    let mut record = record(id, kind, attrs);
    record.entity = true;
    record.identity = Some(identity.to_string());
    record
}

fn records() -> Vec<QueryRecord> {
    vec![
        record(
            "doc-default:repeat",
            "doc_default",
            json!({"name": "repeat_penalty", "amount": 1.1, "value": "Control repetition"}),
        ),
        record(
            "doc-default:ctx",
            "doc_default",
            json!({"name": "ctx_size", "amount": 4096, "value": "Context size"}),
        ),
        record(
            "doc-default:top",
            "doc_default",
            json!({"name": "top_p", "amount": 0.9, "value": "Top p"}),
        ),
        record(
            "doc-default:content",
            "doc_default",
            json!({"name": "content", "value": "The text"}),
        ),
        record(
            "code-default:repeat",
            "code_default",
            json!({"name": "penalty_repeat", "amount": 1.0}),
        ),
        record(
            "code-default:ctx",
            "code_default",
            json!({"name": "n_ctx", "amount": 4096}),
        ),
        record(
            "code-reads:repeat",
            "code_reads",
            json!({"name": "repeat_penalty", "member": "penalty_repeat"}),
        ),
        record(
            "code-reads:ctx",
            "code_reads",
            json!({"name": "ctx_size", "member": "n_ctx"}),
        ),
        entity(
            "entity:word:repeat_penalty",
            "word",
            "repeat_penalty",
            json!({"spelling": "repeat_penalty"}),
        ),
        entity(
            "entity:word:penalty_repeat",
            "word",
            "penalty_repeat",
            json!({"spelling": "penalty_repeat"}),
        ),
        entity(
            "entity:word:ctx_size",
            "word",
            "ctx_size",
            json!({"spelling": "ctx_size"}),
        ),
        entity(
            "entity:word:n_ctx",
            "word",
            "n_ctx",
            json!({"spelling": "n_ctx"}),
        ),
        entity(
            "entity:word:top_p",
            "word",
            "top_p",
            json!({"spelling": "top_p"}),
        ),
        entity(
            "entity:word:content",
            "word",
            "content",
            json!({"spelling": "content"}),
        ),
        record("doc-env:ok", "doc_env", json!({"name": "LLAMA_OK"})),
        record(
            "doc-env:missing",
            "doc_env",
            json!({"name": "LLAMA_MISSING"}),
        ),
        entity(
            "entity:constant:llama_ok",
            "constant",
            "llama_ok",
            json!({"spelling": "LLAMA_OK"}),
        ),
    ]
}

fn query(raw: Value) -> ClaimQuery {
    serde_json::from_value(raw).expect("claim query")
}

#[test]
fn lt_filters_typed_quantities_and_counts_every_match_before_the_limit() {
    let less = query(json!({
        "target_type": "doc_default",
        "filters": [{"attribute": "amount", "op": "lt", "value": 1000}],
        "aggregate": "none"
    }));
    let all = evaluate(&schema(), &records(), &less, 10).unwrap();
    let ids: Vec<_> = all.rows.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(ids, ["doc-default:repeat", "doc-default:top"]);
    assert_eq!(all.total, 2);
    assert_eq!(all.rows[0].attributes["amount"], value(json!(1.1)));
    assert_eq!(all.rows[1].attributes["amount"], value(json!(0.9)));
    let tiny = Quantity::parse("0.001").unwrap();
    assert_eq!(tiny.as_str(), "0.001");
    assert_eq!(Quantity::parse("1e3").unwrap().as_str(), "1000");
    assert_eq!(Quantity::parse("-0.50").unwrap().as_str(), "-0.5");
    assert!(Quantity::parse("not-a-number").is_err());

    let limited = evaluate(&schema(), &records(), &less, 1).unwrap();
    assert_eq!(limited.total, 2);
    assert_eq!(limited.rows.len(), 1);
    assert_eq!(limited.rows[0].id, "doc-default:repeat");

    // le, gt, ge and ne use the same typed comparison.
    for (op, expected) in [
        ("le", vec!["doc-default:repeat", "doc-default:top"]),
        ("gt", vec!["doc-default:ctx"]),
        ("ge", vec!["doc-default:ctx"]),
    ] {
        let ordered = query(json!({
            "target_type": "doc_default",
            "filters": [{"attribute": "amount", "op": op, "value": 1000}],
            "aggregate": "none"
        }));
        let result = evaluate(&schema(), &records(), &ordered, 10).unwrap();
        let ids: Vec<_> = result.rows.iter().map(|row| row.id.as_str()).collect();
        assert_eq!(ids, expected, "op {op}");
    }
    let ne = query(json!({
        "target_type": "doc_default",
        "filters": [{"attribute": "value", "op": "ne", "value": "Control repetition"}],
        "aggregate": "none"
    }));
    let result = evaluate(&schema(), &records(), &ne, 10).unwrap();
    let ids: Vec<_> = result.rows.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(
        ids,
        ["doc-default:content", "doc-default:ctx", "doc-default:top"]
    );
}

#[test]
fn ordered_comparison_of_text_is_refused_by_name() {
    let query = query(json!({
        "target_type": "doc_default",
        "filters": [{"attribute": "value", "op": "lt", "value": "z"}],
        "aggregate": "none"
    }));
    let err = evaluate(&schema(), &records(), &query, 10).unwrap_err();
    let text = err.to_string();
    assert!(text.contains("value"), "{text}");
    assert!(text.contains("non-quantity"), "{text}");
}

#[test]
fn negated_relation_keeps_targets_with_no_related_entity() {
    let query = query(json!({
        "target_type": "doc_env",
        "relations": [{
            "relation": "doc_env.name",
            "other_type": "constant",
            "negate": true
        }],
        "aggregate": "none"
    }));
    let result = evaluate(&schema(), &records(), &query, 10).unwrap();
    assert_eq!(result.total, 1);
    assert_eq!(result.rows[0].id, "doc-env:missing");
}

#[test]
fn target_valued_filter_and_nested_ref_relations_answer_default_via_member() {
    let query = query(json!({
        "target_type": "doc_default",
        "filters": [{"attribute": "amount", "op": "lt", "value": 1000000000000u64}],
        "relations": [{
            "relation": "doc_default.name",
            "other_type": "word",
            "where": {
                "relations": [
                    {"relation": "code_reads.name", "other_type": "code_reads"},
                    {
                        "relation": "code_reads.name",
                        "other_type": "code_reads",
                        "where": {
                            "relations": [{
                                "relation": "code_reads.member",
                                "other_type": "word",
                                "where": {
                                    "relations": [
                                        {"relation": "code_default.name", "other_type": "code_default"},
                                        {
                                            "relation": "code_default.name",
                                            "other_type": "code_default",
                                            "negate": true,
                                            "where": {
                                                "filters": [{
                                                    "attribute": "amount",
                                                    "op": "eq",
                                                    "value": {"target": "amount"}
                                                }]
                                            }
                                        }
                                    ]
                                }
                            }]
                        }
                    }
                ]
            }
        }],
        "aggregate": "none"
    }));
    let result = evaluate(&schema(), &records(), &query, 10).unwrap();
    let ids: Vec<_> = result.rows.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(ids, ["doc-default:repeat"]);
}

#[test]
fn unknown_type_attribute_relation_and_operator_are_refused_by_name() {
    let cases = [
        (
            json!({"target_type": "missing_type", "aggregate": "none"}),
            "missing_type",
        ),
        (
            json!({
                "target_type": "doc_default",
                "filters": [{"attribute": "missing_attr", "op": "eq", "value": "x"}],
                "aggregate": "none"
            }),
            "missing_attr",
        ),
        (
            json!({
                "target_type": "doc_default",
                "relations": [{"relation": "doc_default.missing_rel", "other_type": "word"}],
                "aggregate": "none"
            }),
            "doc_default.missing_rel",
        ),
        (
            json!({
                "target_type": "doc_default",
                "filters": [{"attribute": "value", "op": "like", "value": "x"}],
                "aggregate": "none"
            }),
            "like",
        ),
    ];
    for (raw, needle) in cases {
        let err = evaluate(&schema(), &records(), &query(raw), 10).unwrap_err();
        let text = err.to_string();
        assert!(text.contains(needle), "{needle:?} missing from {text:?}");
    }
    assert!(matches!(
        evaluate(
            &schema(),
            &records(),
            &query(json!({
                "target_type": "doc_default",
                "aggregate": "none"
            })),
            0
        ),
        Err(Refusal::Invalid(_))
    ));
}

#[test]
fn every_tutorial_llama_query_parses_in_this_grammar() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tutorial/llama/queries");
    let mut names = Vec::new();
    for entry in fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let raw: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let parsed = query(raw);
        assert_eq!(parsed.aggregate, "none", "{}", path.display());
        names.push(path.file_stem().unwrap().to_string_lossy().to_string());
    }
    names.sort();
    assert_eq!(names.len(), 17);
    assert!(names.contains(&"default-via-member".to_string()));
    assert!(names.contains(&"field-unread".to_string()));
}

fn recipe() -> ceek_corpus::Recipe {
    serde_json::from_value(json!({
        "corpus": "synthetic-query",
        "scope": "Synthetic typed claim queries",
        "custody": "Personal",
        "split_headings": false,
        "ontology": { "fields": { "record.placeholder": "Many" } },
        "types": [
            {
                "name": "doc_default",
                "kind": "claim",
                "attributes": [
                    {"name": "name", "type": "ref", "of": "word"},
                    {"name": "amount", "type": "quantity"},
                    {"name": "value", "type": "text"}
                ],
                "rules": [{
                    "id": "field-default",
                    "pattern": "`(?<name>[a-z_]+)`: (?<value>[^.\\n]+?)\\. Default: `(?<amount>-?[0-9][0-9.]*)`",
                    "documents": {"kind": ["doc"]}
                }]
            },
            {
                "name": "code_default",
                "kind": "claim",
                "attributes": [
                    {"name": "name", "type": "ref", "of": "word"},
                    {"name": "amount", "type": "quantity"}
                ],
                "rules": [{
                    "id": "code-default",
                    "pattern": "default (?<name>[a-z_]+) = (?<amount>-?[0-9][0-9.]*)",
                    "documents": {"kind": ["code"]}
                }]
            },
            {
                "name": "code_reads",
                "kind": "claim",
                "attributes": [
                    {"name": "name", "type": "ref", "of": "word"},
                    {"name": "member", "type": "ref", "of": "word"}
                ],
                "rules": [{
                    "id": "reads",
                    "pattern": "reads (?<name>[a-z_]+) into (?<member>[a-z_]+)",
                    "documents": {"kind": ["code"]}
                }]
            },
            {
                "name": "word",
                "kind": "entity",
                "attributes": [{"name": "spelling", "type": "text"}],
                "identity": ["spelling"],
                "source": {"metadata": ["names"], "attributes": {"spelling": "value"}}
            }
        ]
    }))
    .unwrap()
}

fn write_jsonl(path: &Path) {
    fs::write(
        path,
        concat!(
            r#"{"id":"manual","content":"`repeat_penalty`: Control repetition. Default: `1.1`\n`content`: The text.\n`ctx_size`: Context size. Default: `4096`\n`top_p`: Top p. Default: `0.9`\n","url":"https://example.test/manual.md","kind":"doc","names":["manual","repeat_penalty","content","ctx_size","top_p"]}"#,
            "\n",
            r#"{"id":"header","content":"default penalty_repeat = 1.00\ndefault n_ctx = 4096\nreads repeat_penalty into penalty_repeat\n","url":"https://example.test/header.h","kind":"code","names":["penalty_repeat","n_ctx"]}"#,
            "\n",
            r#"{"id":"server","content":"reads ctx_size into n_ctx\n","url":"https://example.test/server.cpp","kind":"code","names":["ctx_size"]}"#,
            "\n"
        ),
    )
    .unwrap();
}

fn run(cwd: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_ceek"))
        .current_dir(cwd)
        .env_clear()
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn public_ask_query_command_returns_ids_attributes_citations_revision_and_total() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path();
    fs::write(
        cwd.join("recipe.json"),
        serde_json::to_vec(&recipe()).unwrap(),
    )
    .unwrap();
    write_jsonl(&cwd.join("records.jsonl"));
    let built = run(
        cwd,
        &["--root", "store", "build", "recipe.json", "records.jsonl"],
    );
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let pin: Value = serde_json::from_slice(&built.stdout).unwrap();

    let query = json!({
        "target_type": "doc_default",
        "filters": [{"attribute": "amount", "op": "lt", "value": 1000}],
        "relations": [{
            "relation": "doc_default.name",
            "other_type": "word",
            "where": {
                "relations": [{
                    "relation": "code_reads.name",
                    "other_type": "code_reads",
                    "where": {
                        "relations": [{
                            "relation": "code_reads.member",
                            "other_type": "word",
                            "where": {
                                "relations": [
                                    {"relation": "code_default.name", "other_type": "code_default"},
                                    {
                                        "relation": "code_default.name",
                                        "other_type": "code_default",
                                        "negate": true,
                                        "where": {
                                            "filters": [{
                                                "attribute": "amount",
                                                "op": "eq",
                                                "value": {"target": "amount"}
                                            }]
                                        }
                                    }
                                ]
                            }
                        }]
                    }
                }]
            }
        }],
        "aggregate": "none"
    });
    fs::write(cwd.join("query.json"), serde_json::to_vec(&query).unwrap()).unwrap();
    let out = run(
        cwd,
        &[
            "--root",
            "store",
            "ask",
            "--query",
            "query.json",
            "--limit",
            "10",
        ],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let reply: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(reply["at"], pin);
    assert_eq!(reply["total"], 1);
    assert_eq!(
        reply["rows"][0]["id"],
        "doc_default:field-default:manual:0:52"
    );
    assert_eq!(reply["rows"][0]["attributes"]["name"], "repeat_penalty");
    assert_eq!(reply["rows"][0]["attributes"]["amount"], json!(1.1));
    assert_eq!(
        reply["rows"][0]["attributes"]["value"],
        "Control repetition"
    );
    let cite = &reply["rows"][0]["citations"][0];
    assert_eq!(cite["document"], "manual");
    assert_eq!(cite["at"], pin);
    assert_eq!(cite["quote_hash"].as_str().unwrap().len(), 64);

    // The same query may be supplied inline, and a limited page still counts
    // every match before the limit.
    let limited = json!({
        "target_type": "doc_default",
        "filters": [{"attribute": "amount", "op": "lt", "value": 1000}],
        "aggregate": "none"
    });
    let inline = run(
        cwd,
        &[
            "--root",
            "store",
            "ask",
            "--query",
            &serde_json::to_string(&limited).unwrap(),
            "--limit",
            "1",
        ],
    );
    assert!(
        inline.status.success(),
        "{}",
        String::from_utf8_lossy(&inline.stderr)
    );
    let page: Value = serde_json::from_slice(&inline.stdout).unwrap();
    assert_eq!(page["total"], 2);
    assert_eq!(page["rows"].as_array().unwrap().len(), 1);
    assert_eq!(
        page["rows"][0]["id"],
        "doc_default:field-default:manual:0:52"
    );

    // An unknown attribute is refused by name through the public command.
    let bad = json!({
        "target_type": "doc_default",
        "filters": [{"attribute": "missing_attr", "op": "eq", "value": "x"}],
        "aggregate": "none"
    });
    let refused = run(
        cwd,
        &[
            "--root",
            "store",
            "ask",
            "--query",
            &serde_json::to_string(&bad).unwrap(),
        ],
    );
    assert!(!refused.status.success());
    let stderr = String::from_utf8_lossy(&refused.stderr);
    assert!(stderr.contains("missing_attr"), "{stderr}");
}
