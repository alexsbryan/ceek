//! Typed host actions over synthetic local corpora: exact reads, recipe test,
//! progress, word and meaning search, relation rulings, join, alignment,
//! permitted publication and install, verify, prove, falsify and corrections.
use ceek::api::{
    AlignInput, AlignRecordInput, Capability, CitationInput, CorrectionInput, EvidenceStatement,
    ExactSelector, ExportGrant, Host, HostError, Operation, PROTOCOL_VERSION, ProgressState, Reply,
    Request, RulingQuery, RulingVerdict, StatementConflict, StatementReopening,
};
use ceek_corpus::graph::{
    GraphOutput, GraphReader, ProposedDecisions, ProposedEntity, ProposedHolder, ProposedRelation,
};
use ceek_corpus::retrieval::{
    EmbeddingStamp, Embeddings, Normalization, PassageEmbedding, RetrievalState, SearchRequest,
    VectorQuery,
};
use ceek_corpus::{Recipe, Store};
use ceek_records::{AlignSpec, FieldPair, TextAnchor, Value};
use corpus_protocol::{Citation, CorpusRef, Document, Fact, Query, Read, Refusal, SemanticSupport};
use serde_json::{Value as JsonValue, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn bin(cwd: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_ceek"))
        .current_dir(cwd)
        .env_clear()
        .args(args)
        .output()
        .unwrap()
}

fn cli_ok(cwd: &Path, args: &[&str]) -> JsonValue {
    let out = bin(cwd, args);
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

fn cli_fail(cwd: &Path, args: &[&str]) -> String {
    let out = bin(cwd, args);
    assert!(
        !out.status.success(),
        "{args:?} unexpectedly succeeded: {}",
        String::from_utf8_lossy(&out.stdout)
    );
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn reader(cwd: &Path) -> Host {
    Host::new(Capability::ReadOnly).allowing(cwd)
}

fn writer(cwd: &Path) -> Host {
    Host::new(Capability::Writer).allowing(cwd)
}

fn write_json(path: &Path, value: &impl serde::Serialize) {
    fs::write(path, serde_json::to_vec(value).unwrap()).unwrap();
}

fn write_jsonl(path: &Path, records: &[JsonValue]) {
    let mut body = String::new();
    for record in records {
        body.push_str(&serde_json::to_string(record).unwrap());
        body.push('\n');
    }
    fs::write(path, body).unwrap();
}

fn rules_recipe(path: &Path, corpus: &str, custody: &str, deferred: &[&str]) -> PathBuf {
    write_json(
        path,
        &json!({
            "corpus": corpus,
            "scope": "Synthetic actions corpus",
            "custody": custody,
            "split_headings": false,
            "deferred": deferred,
            "ontology": { "fields": { "record.cost": "One" } },
            "rules": [
                {
                    "field": "record.cost",
                    "pattern": "cost (?<value>£[0-9]+)",
                    "subject": "record"
                }
            ]
        }),
    );
    path.to_path_buf()
}

fn simple_records(path: &Path, corpus: &str, deferred: &[&str]) -> PathBuf {
    let _ = corpus;
    let _ = deferred;
    write_jsonl(
        path,
        &[
            json!({"id":"doc-a","content":"Record A cost £10. alpha tram.","url":"https://example.test/a","author":"Ada"}),
            json!({"id":"doc-b","content":"Record B cost £20. beta tram timetable.","url":"https://example.test/b","author":"Grace"}),
            json!({"id":"doc-c","content":"Record C cost £30. gamma tram.","url":"https://example.test/c","author":"Ada"}),
        ],
    );
    path.to_path_buf()
}

fn build_cli(cwd: &Path, root: &Path, recipe: &Path, source: &Path) -> CorpusRef {
    let value = cli_ok(
        cwd,
        &[
            "--root",
            root.to_str().unwrap(),
            "build",
            recipe.to_str().unwrap(),
            source.to_str().unwrap(),
        ],
    );
    serde_json::from_value(value).unwrap()
}

fn search_request_path(dir: &Path, name: &str, request: &SearchRequest) -> PathBuf {
    let path = dir.join(name);
    write_json(&path, request);
    path
}

fn embeddings_for(snapshot: &ceek_corpus::Snapshot) -> Embeddings {
    let passages = snapshot.passages();
    let vectors: Vec<Vec<f32>> = passages
        .iter()
        .enumerate()
        .map(|(index, _)| {
            let mut vector = vec![0.0f32; 3];
            vector[index % 3] = 1.0;
            vector
        })
        .collect();
    Embeddings {
        stamp: EmbeddingStamp {
            encoder: "toy-actions/1".into(),
            normalization: Normalization::L2,
            dimension: 3,
            pin: snapshot.reference().clone(),
        },
        vectors: passages
            .into_iter()
            .zip(vectors)
            .map(|(passage, vector)| PassageEmbedding {
                document_id: passage.document_id,
                passage_id: passage.passage_id,
                vector,
            })
            .collect(),
    }
}

fn query_for(snapshot: &ceek_corpus::Snapshot, vector: Vec<f32>) -> VectorQuery {
    VectorQuery {
        stamp: EmbeddingStamp {
            encoder: "toy-actions/1".into(),
            normalization: Normalization::L2,
            dimension: vector.len(),
            pin: snapshot.reference().clone(),
        },
        vector,
        min_score: None,
    }
}

#[test]
fn exact_reads_require_all_six_fields_without_fallback() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path();
    let recipe = rules_recipe(&cwd.join("recipe.json"), "exact-actions", "Personal", &[]);
    let records = simple_records(&cwd.join("records.jsonl"), "exact-actions", &[]);
    let root = cwd.join("store");
    let at = build_cli(cwd, &root, &recipe, &records);
    let ask = cli_ok(
        cwd,
        &["--root", root.to_str().unwrap(), "ask", "record.cost"],
    );
    let receipt: ceek::Receipt = serde_json::from_value(ask).unwrap();
    let cite: Citation = receipt
        .answer
        .rows
        .iter()
        .find(|row| row.cite.document == "doc-a")
        .unwrap()
        .cite
        .clone();
    let reader = reader(cwd);
    let exact = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::Read {
                root: root.clone(),
                citation: CitationInput::Exact(ExactSelector::from_citation(&cite)),
            },
        )
        .unwrap();
    let Reply::Passage(passage) = &exact else {
        panic!("expected passage");
    };
    assert_eq!(passage.quote, "cost £10");
    let citation_file = cwd.join("citation.json");
    write_json(&citation_file, &cite);
    assert_eq!(
        serde_json::to_value(&exact).unwrap(),
        cli_ok(
            cwd,
            &[
                "--root",
                root.to_str().unwrap(),
                "read",
                citation_file.to_str().unwrap(),
            ]
        )
    );

    let base = ExactSelector::from_citation(&cite);
    let mut cases: Vec<(&'static str, ExactSelector)> = Vec::new();
    let mut missing = base.clone();
    missing.at = None;
    cases.push(("at", missing));
    let mut missing = base.clone();
    missing.document = None;
    cases.push(("document", missing));
    let mut blank = base.clone();
    blank.document = Some(String::new());
    cases.push(("document", blank));
    let mut missing = base.clone();
    missing.record_hash = None;
    cases.push(("record_hash", missing));
    let mut blank = base.clone();
    blank.record_hash = Some(String::new());
    cases.push(("record_hash", blank));
    let mut missing = base.clone();
    missing.start = None;
    cases.push(("start", missing));
    let mut missing = base.clone();
    missing.end = None;
    cases.push(("end", missing));
    let mut missing = base.clone();
    missing.quote_hash = None;
    cases.push(("quote_hash", missing));
    let mut blank = base.clone();
    blank.quote_hash = Some(String::new());
    cases.push(("quote_hash", blank));

    let never = cwd.join("never-created");
    for (field, selector) in cases {
        let err = reader
            .dispatch(
                PROTOCOL_VERSION,
                Request::Read {
                    root: never.clone(),
                    citation: CitationInput::Exact(selector),
                },
            )
            .unwrap_err();
        assert!(
            matches!(err, HostError::MissingSelector(name) if name == field),
            "{field}: {err:?}"
        );
        assert!(!never.exists(), "selector refusal opened or created a root");
    }

    // A complete selector whose pin is absent is refused; it never falls back
    // to another record or a digest-only read.
    let mut stale = cite.clone();
    stale.at = CorpusRef {
        revision: "0".repeat(64),
        ..at.clone()
    };
    let err = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::Read {
                root: root.clone(),
                citation: CitationInput::Exact(ExactSelector::from_citation(&stale)),
            },
        )
        .unwrap_err();
    assert!(matches!(err, HostError::Operation(_)), "{err:?}");
}

#[test]
fn recipe_test_and_progress_report_pin_and_coverage() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path();
    let recipe = rules_recipe(
        &cwd.join("recipe.json"),
        "recipe-actions",
        "Personal",
        &["doc-b"],
    );
    let records = simple_records(&cwd.join("records.jsonl"), "recipe-actions", &["doc-b"]);
    let reader = reader(cwd);
    let reply = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::RecipeTest {
                recipe: recipe.clone(),
                source: records.clone(),
            },
        )
        .unwrap();
    let Reply::RecipeTest(test) = &reply else {
        panic!("expected recipe test");
    };
    assert_eq!(test.corpus, "recipe-actions");
    assert_eq!(test.scope, "Synthetic actions corpus");
    assert_eq!(test.documents, 3);
    assert_eq!(test.coverage.examined, ["doc-a", "doc-c"]);
    assert_eq!(test.coverage.missing, ["doc-b"]);
    assert!(test.at.is_some());
    assert_eq!(
        serde_json::to_value(&reply).unwrap(),
        cli_ok(
            cwd,
            &[
                "recipe-test",
                recipe.to_str().unwrap(),
                records.to_str().unwrap()
            ]
        )
    );

    // Invalid rule fields and malformed records refuse during the dry run.
    let bad_recipe = cwd.join("bad-recipe.json");
    write_json(
        &bad_recipe,
        &json!({
            "corpus": "bad",
            "scope": "Bad recipe",
            "custody": "Personal",
            "split_headings": false,
            "ontology": { "fields": { "record.cost": "One" } },
            "rules": [{"field": "record.unknown", "pattern": "x (?<value>y)", "subject": "record"}]
        }),
    );
    let err = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::RecipeTest {
                recipe: bad_recipe,
                source: records.clone(),
            },
        )
        .unwrap_err();
    assert!(format!("{err:#}").contains("unknown rule field"), "{err:#}");
    let bad_records = cwd.join("bad-records.jsonl");
    fs::write(
        &bad_records,
        concat!(
            r#"{"id":"a","content":"alpha cost £1","url":"https://example.test/a"}"#,
            "\n",
            r#"{"id":"a","content":"again cost £2","url":"https://example.test/b"}"#,
            "\n"
        ),
    )
    .unwrap();
    let err = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::RecipeTest {
                recipe: recipe.clone(),
                source: bad_records,
            },
        )
        .unwrap_err();
    assert!(format!("{err:#}").contains("duplicate id"), "{err:#}");

    let root = cwd.join("store");
    let reply = reader
        .dispatch(PROTOCOL_VERSION, Request::Progress { root: root.clone() })
        .unwrap();
    let Reply::Progress(progress) = &reply else {
        panic!("expected progress");
    };
    assert_eq!(progress.state, ProgressState::Absent);
    assert!(progress.at.is_none());
    assert_eq!(progress.processed, 0);
    assert_eq!(progress.total, 0);
    assert!(progress.coverage.is_none());

    let at = build_cli(cwd, &root, &recipe, &records);
    let reply = reader
        .dispatch(PROTOCOL_VERSION, Request::Progress { root: root.clone() })
        .unwrap();
    let Reply::Progress(progress) = &reply else {
        panic!("expected progress");
    };
    assert_eq!(progress.state, ProgressState::Complete);
    assert_eq!(progress.at.as_ref(), Some(&at));
    assert_eq!(progress.processed, 3);
    assert_eq!(progress.total, 3);
    assert_eq!(
        progress.coverage.as_ref().unwrap().examined,
        ["doc-a", "doc-c"]
    );
    assert_eq!(progress.coverage.as_ref().unwrap().missing, ["doc-b"]);
    assert_eq!(
        serde_json::to_value(&reply).unwrap(),
        cli_ok(cwd, &["--root", root.to_str().unwrap(), "progress"])
    );

    // A damaged CURRENT is a refusal, never reported as absent or complete.
    fs::write(root.join("CURRENT"), b"not json").unwrap();
    let err = reader
        .dispatch(PROTOCOL_VERSION, Request::Progress { root: root.clone() })
        .unwrap_err();
    assert!(matches!(err, HostError::Operation(_)), "{err:?}");
    let err = cli_fail(cwd, &["--root", root.to_str().unwrap(), "progress"]);
    assert!(!err.is_empty());
}

#[test]
fn search_combines_words_and_meaning_with_distinct_absent_skipped_zero() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path();
    let recipe = rules_recipe(&cwd.join("recipe.json"), "search-actions", "Personal", &[]);
    let records = simple_records(&cwd.join("records.jsonl"), "search-actions", &[]);
    let root = cwd.join("store");
    let at = build_cli(cwd, &root, &recipe, &records);
    let snapshot = Store::new(&root).current().unwrap();
    let passages = snapshot.passages();
    let corpus = embeddings_for(&snapshot);
    let meaning = query_for(&snapshot, vec![1.0, 0.0, 0.0]);
    let reader = reader(cwd);

    let request = SearchRequest {
        words: Some("tram".into()),
        meaning: Some(meaning.clone()),
        embeddings: Some(corpus.clone()),
        limit: 2,
    };
    let input = search_request_path(cwd, "search.json", &request);
    let reply = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::Search {
                root: root.clone(),
                input: input.clone(),
            },
        )
        .unwrap();
    let Reply::Search(result) = &reply else {
        panic!("expected search");
    };
    assert_eq!(result.pin, at);
    assert_eq!(result.word.state, RetrievalState::Hits);
    assert_eq!(result.meaning.state, RetrievalState::Hits);
    assert_eq!(result.word.total_inspected, passages.len());
    assert_eq!(result.meaning.total_inspected, passages.len());
    assert!(result.word.hits.len() <= 2 && result.meaning.hits.len() <= 2);
    assert_eq!(
        serde_json::to_value(&reply).unwrap(),
        cli_ok(
            cwd,
            &[
                "--root",
                root.to_str().unwrap(),
                "search",
                input.to_str().unwrap()
            ]
        )
    );

    // Word zero hits and no corpus embeddings are distinct states.
    let zero = SearchRequest {
        words: Some("zzzznomatch".into()),
        meaning: None,
        embeddings: None,
        limit: 5,
    };
    let zero_path = search_request_path(cwd, "zero.json", &zero);
    let reply = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::Search {
                root: root.clone(),
                input: zero_path,
            },
        )
        .unwrap();
    let Reply::Search(result) = &reply else {
        panic!("expected search");
    };
    assert_eq!(result.word.state, RetrievalState::ZeroHits);
    assert_eq!(result.meaning.state, RetrievalState::Absent);

    // An omitted word query is skipped; an omitted meaning query with corpus
    // embeddings present is skipped, not absent.
    let skipped = SearchRequest {
        words: None,
        meaning: None,
        embeddings: None,
        limit: 5,
    };
    let skipped_path = search_request_path(cwd, "skipped.json", &skipped);
    let reply = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::Search {
                root: root.clone(),
                input: skipped_path,
            },
        )
        .unwrap();
    let Reply::Search(result) = &reply else {
        panic!("expected search");
    };
    assert_eq!(result.word.state, RetrievalState::Skipped);
    assert_eq!(result.meaning.state, RetrievalState::Absent);

    let meaning_skipped = SearchRequest {
        words: Some("tram".into()),
        meaning: None,
        embeddings: Some(corpus.clone()),
        limit: 5,
    };
    let meaning_skipped_path = search_request_path(cwd, "meaning-skipped.json", &meaning_skipped);
    let reply = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::Search {
                root: root.clone(),
                input: meaning_skipped_path,
            },
        )
        .unwrap();
    let Reply::Search(result) = &reply else {
        panic!("expected search");
    };
    assert_eq!(result.word.state, RetrievalState::Hits);
    assert_eq!(result.meaning.state, RetrievalState::Skipped);

    // Zero limit, wrong pin, incomplete vectors and a wrong same-width encoder
    // all refuse instead of returning partial hits.
    let zero_limit = SearchRequest {
        words: Some("tram".into()),
        meaning: None,
        embeddings: None,
        limit: 0,
    };
    let zero_limit_path = search_request_path(cwd, "zero-limit.json", &zero_limit);
    let err = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::Search {
                root: root.clone(),
                input: zero_limit_path,
            },
        )
        .unwrap_err();
    assert!(format!("{err:#}").contains("limit"), "{err:#}");

    let mut wrong_pin = corpus.clone();
    wrong_pin.stamp.pin.revision = "f".repeat(64);
    let wrong_pin_request = SearchRequest {
        words: None,
        meaning: Some(meaning.clone()),
        embeddings: Some(wrong_pin),
        limit: 5,
    };
    let wrong_pin_path = search_request_path(cwd, "wrong-pin.json", &wrong_pin_request);
    let err = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::Search {
                root: root.clone(),
                input: wrong_pin_path,
            },
        )
        .unwrap_err();
    assert!(format!("{err:#}").contains("snapshot mismatch"), "{err:#}");

    let mut incomplete = corpus.clone();
    incomplete.vectors.pop();
    let incomplete_request = SearchRequest {
        words: None,
        meaning: Some(meaning.clone()),
        embeddings: Some(incomplete),
        limit: 5,
    };
    let incomplete_path = search_request_path(cwd, "incomplete.json", &incomplete_request);
    let err = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::Search {
                root: root.clone(),
                input: incomplete_path,
            },
        )
        .unwrap_err();
    assert!(format!("{err:#}").contains("missing embedding"), "{err:#}");

    let mut wrong_encoder = corpus.clone();
    wrong_encoder.stamp.encoder = "other-actions/1".into();
    let wrong_encoder_request = SearchRequest {
        words: None,
        meaning: Some(meaning),
        embeddings: Some(wrong_encoder),
        limit: 5,
    };
    let wrong_encoder_path = search_request_path(cwd, "wrong-encoder.json", &wrong_encoder_request);
    let err = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::Search {
                root: root.clone(),
                input: wrong_encoder_path,
            },
        )
        .unwrap_err();
    assert!(format!("{err:#}").contains("encoder mismatch"), "{err:#}");
}

fn graph_recipe(path: &Path) -> PathBuf {
    write_json(
        path,
        &json!({
            "corpus": "graph-actions",
            "scope": "Synthetic graph actions",
            "custody": "Personal",
            "split_headings": false,
            "deferred": ["doc-c"],
            "ontology": { "fields": { "record.cost": "One" } },
            "descriptions": { "record.cost": "Return the cost." }
        }),
    );
    path.to_path_buf()
}

fn graph_records(path: &Path) -> PathBuf {
    write_jsonl(
        path,
        &[
            json!({"id":"doc-a","content":"Record A cost £10. note alpha.","url":"https://example.test/shared.md"}),
            json!({"id":"doc-b","content":"Record B cost £20. note beta.","url":"https://example.test/b.md"}),
            json!({"id":"doc-c","content":"Record C cost £30. note gamma.","url":"https://example.test/c.md"}),
        ],
    );
    path.to_path_buf()
}

struct Scripted;

fn quote(doc: &Document, text: &str) -> ceek_records::EvidenceLocator {
    let byte = doc.text.find(text).unwrap();
    let start = doc.text[..byte].chars().count();
    ceek_records::EvidenceLocator::Quote(ceek_records::QuoteLocator {
        document: doc.id.clone(),
        start,
        end: start + text.chars().count(),
        quote: text.into(),
    })
}

fn finding(doc: &Document, span: &str, value: &str) -> ceek_records::Finding {
    let byte = doc.text.find(span).unwrap();
    let start = doc.text[..byte].chars().count();
    ceek_records::Finding {
        fact: Fact {
            subject: "record".into(),
            field: "record.cost".into(),
            value: value.into(),
        },
        start,
        end: start + span.chars().count(),
    }
}

impl GraphReader for Scripted {
    fn read(&self, doc: &Document) -> Result<GraphOutput, Refusal> {
        match doc.id.as_str() {
            "doc-a" => Ok(GraphOutput {
                findings: vec![finding(doc, "cost £10", "£10")],
                decisions: ProposedDecisions {
                    entities: vec![
                        ProposedEntity {
                            id: "e-ada".into(),
                            subject: "person:ada".into(),
                            kind: "person".into(),
                            name: "Ada".into(),
                            supersedes: None,
                        },
                        ProposedEntity {
                            id: "e-bo".into(),
                            subject: "person:bo".into(),
                            kind: "person".into(),
                            name: "Bo".into(),
                            supersedes: None,
                        },
                        ProposedEntity {
                            id: "e-offa".into(),
                            subject: "work:offa".into(),
                            kind: "work".into(),
                            name: "Offa".into(),
                            supersedes: None,
                        },
                    ],
                    holders: vec![ProposedHolder {
                        id: "h-claim-a".into(),
                        subject: "person:ada".into(),
                        claim: "claim-a".into(),
                        evidence: quote(doc, "cost £10"),
                        supersedes: None,
                    }],
                    relations: vec![ProposedRelation {
                        id: "r-reject".into(),
                        edge: ceek_records::TypedEdge {
                            kind: "rejects".into(),
                            from: "person:bo".into(),
                            to: "work:offa".into(),
                        },
                        evidence: quote(doc, "Record A"),
                        supersedes: None,
                    }],
                    ..Default::default()
                },
            }),
            "doc-b" => Ok(GraphOutput {
                findings: vec![finding(doc, "cost £20", "£20")],
                decisions: ProposedDecisions {
                    holders: vec![ProposedHolder {
                        id: "h-claim-b".into(),
                        subject: "person:bo".into(),
                        claim: "claim-b".into(),
                        evidence: quote(doc, "cost £20"),
                        supersedes: None,
                    }],
                    ..Default::default()
                },
            }),
            _ => Ok(GraphOutput::default()),
        }
    }
}

fn kinds() -> ceek_records::Kinds {
    ceek_records::Kinds {
        subjects: ["person", "work"].into_iter().map(String::from).collect(),
        relations: ["rejects", "mentions"]
            .into_iter()
            .map(String::from)
            .collect(),
        single_valued: ["mentions"].into_iter().map(String::from).collect(),
    }
}

#[test]
fn rulings_and_prove_use_the_manifest_graph_layer_and_coverage() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path();
    let rules_recipe_path = rules_recipe(&cwd.join("rules.json"), "rules-actions", "Personal", &[]);
    let rules_records = simple_records(&cwd.join("records.jsonl"), "rules-actions", &[]);
    let rules_root = cwd.join("rules-store");
    let rules_at = build_cli(cwd, &rules_root, &rules_recipe_path, &rules_records);

    let recipe = Recipe::load(&graph_recipe(&cwd.join("graph.json"))).unwrap();
    let docs = recipe
        .sources(&graph_records(&cwd.join("graph-records.jsonl")))
        .unwrap();
    let graph_root = cwd.join("graph-store");
    let graph_snapshot = Store::new(&graph_root)
        .build_with_graph_reader(
            &recipe,
            docs,
            &Scripted,
            "scripted-actions/1".into(),
            kinds(),
        )
        .unwrap();
    let graph_at = graph_snapshot.reference().clone();

    let reader = reader(cwd);
    let reply = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::Rulings {
                root: rules_root.clone(),
                at: None,
            },
        )
        .unwrap();
    let Reply::Rulings(rulings) = &reply else {
        panic!("expected rulings");
    };
    assert_eq!(rulings.at, rules_at);
    assert!(!rulings.graph_recorded);
    assert!(rulings.identity.subjects.is_empty());
    assert_eq!(rulings.coverage.examined, ["doc-a", "doc-b", "doc-c"]);
    assert!(rulings.coverage.missing.is_empty());

    let reply = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::Rulings {
                root: graph_root.clone(),
                at: None,
            },
        )
        .unwrap();
    let Reply::Rulings(rulings) = &reply else {
        panic!("expected rulings");
    };
    assert_eq!(rulings.at, graph_at);
    assert!(rulings.graph_recorded);
    assert!(rulings.identity.subjects.contains_key("person:ada"));
    assert_eq!(rulings.identity.edges.len(), 1);
    assert_eq!(rulings.coverage.examined, ["doc-a", "doc-b"]);
    assert_eq!(rulings.coverage.missing, ["doc-c"]);
    assert_eq!(
        serde_json::to_value(&reply).unwrap(),
        cli_ok(cwd, &["--root", graph_root.to_str().unwrap(), "rulings"])
    );

    let prove_path = cwd.join("prove.json");
    write_json(
        &prove_path,
        &RulingQuery::Holder {
            claim: "claim-a".into(),
            claimed: "person:ada".into(),
        },
    );
    let reply = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::Prove {
                root: graph_root.clone(),
                at: None,
                input: prove_path.clone(),
            },
        )
        .unwrap();
    let Reply::Prove(proof) = &reply else {
        panic!("expected prove");
    };
    assert_eq!(proof.at, graph_at);
    assert!(proof.graph_recorded);
    assert_eq!(proof.verdict, RulingVerdict::Confirmed);
    assert_eq!(proof.documents_read, ["doc-a", "doc-b"]);
    assert_eq!(proof.missing_documents, ["doc-c"]);
    assert_eq!(proof.coverage.examined, ["doc-a", "doc-b"]);
    assert_eq!(proof.coverage.missing, ["doc-c"]);
    assert_eq!(
        serde_json::to_value(&reply).unwrap(),
        cli_ok(
            cwd,
            &[
                "--root",
                graph_root.to_str().unwrap(),
                "prove",
                prove_path.to_str().unwrap()
            ]
        )
    );

    // Swapped holder, unread coverage and a declared relation are distinct.
    let swapped_path = cwd.join("swapped.json");
    write_json(
        &swapped_path,
        &RulingQuery::Holder {
            claim: "claim-a".into(),
            claimed: "person:bo".into(),
        },
    );
    let Reply::Prove(proof) = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::Prove {
                root: graph_root.clone(),
                at: None,
                input: swapped_path,
            },
        )
        .unwrap()
    else {
        panic!("expected prove");
    };
    assert_eq!(
        proof.verdict,
        RulingVerdict::Swapped {
            claimed: "person:bo".into(),
            actual: vec!["person:ada".into()],
        }
    );

    let unread_path = cwd.join("unread.json");
    write_json(
        &unread_path,
        &RulingQuery::Holder {
            claim: "claim-none".into(),
            claimed: "person:ada".into(),
        },
    );
    let Reply::Prove(proof) = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::Prove {
                root: graph_root.clone(),
                at: None,
                input: unread_path,
            },
        )
        .unwrap()
    else {
        panic!("expected prove");
    };
    assert_eq!(
        proof.verdict,
        RulingVerdict::Unverifiable("unread documents: doc-c".into())
    );

    let relation_path = cwd.join("relation.json");
    write_json(
        &relation_path,
        &RulingQuery::Relation {
            kind: "rejects".into(),
            from: "person:bo".into(),
            claimed_to: "work:offa".into(),
        },
    );
    let Reply::Prove(proof) = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::Prove {
                root: graph_root.clone(),
                at: None,
                input: relation_path,
            },
        )
        .unwrap()
    else {
        panic!("expected prove");
    };
    assert_eq!(proof.verdict, RulingVerdict::Confirmed);

    // A rules-only pin has no graph layer; an undeclared relation is refused.
    let no_graph_path = cwd.join("no-graph.json");
    write_json(
        &no_graph_path,
        &RulingQuery::Holder {
            claim: "claim-a".into(),
            claimed: "person:ada".into(),
        },
    );
    let Reply::Prove(proof) = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::Prove {
                root: rules_root.clone(),
                at: None,
                input: no_graph_path,
            },
        )
        .unwrap()
    else {
        panic!("expected prove");
    };
    assert_eq!(
        proof.verdict,
        RulingVerdict::Unverifiable("no graph layer at this pin".into())
    );
    let unknown_path = cwd.join("unknown-relation.json");
    write_json(
        &unknown_path,
        &RulingQuery::Relation {
            kind: "invented".into(),
            from: "person:bo".into(),
            claimed_to: "work:offa".into(),
        },
    );
    let err = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::Prove {
                root: graph_root.clone(),
                at: None,
                input: unknown_path,
            },
        )
        .unwrap_err();
    assert!(format!("{err:#}").contains("invented"), "{err:#}");
}

#[test]
fn join_pins_both_roots_and_refuses_stale_pins_and_unknown_fields() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path();
    let left_recipe = rules_recipe(&cwd.join("left.json"), "left-actions", "Personal", &[]);
    let right_recipe = rules_recipe(&cwd.join("right.json"), "right-actions", "Personal", &[]);
    let left_records = cwd.join("left-records.jsonl");
    write_jsonl(
        &left_records,
        &[
            json!({"id":"l1","content":"Left one cost £1","url":"https://example.test/l1","member":"khanna","only":"left"}),
            json!({"id":"l2","content":"Left two cost £2","url":"https://example.test/l2","member":"khanna"}),
            json!({"id":"l3","content":"Left three cost £3","url":"https://example.test/l3","member":"carter"}),
            json!({"id":"l4","content":"Left four cost £4","url":"https://example.test/l4","other":"x"}),
        ],
    );
    let right_records = cwd.join("right-records.jsonl");
    write_jsonl(
        &right_records,
        &[
            json!({"id":"r1","content":"Right one cost £1","url":"https://example.test/r1","member":"khanna"}),
            json!({"id":"r2","content":"Right two cost £2","url":"https://example.test/r2","member":"khanna"}),
            json!({"id":"r3","content":"Right three cost £3","url":"https://example.test/r3","member":"carter"}),
            json!({"id":"r4","content":"Right four cost £4","url":"https://example.test/r4","member":""}),
            json!({"id":"r5","content":"Right five cost £5","url":"https://example.test/r5","other":"x"}),
        ],
    );
    let left_root = cwd.join("left-store");
    let right_root = cwd.join("right-store");
    let left_at = build_cli(cwd, &left_root, &left_recipe, &left_records);
    let right_at = build_cli(cwd, &right_root, &right_recipe, &right_records);
    let reader = reader(cwd);

    let reply = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::Join {
                left_root: left_root.clone(),
                right_root: right_root.clone(),
                left_at: None,
                right_at: None,
                left_field: "member".into(),
                right_field: "member".into(),
                offset: 0,
                limit: 3,
            },
        )
        .unwrap();
    let Reply::Join(links) = &reply else {
        panic!("expected join");
    };
    assert_eq!(links.left, left_at);
    assert_eq!(links.right, right_at);
    assert_eq!(links.total, 5);
    assert_eq!(links.left_missing, 1);
    assert_eq!(links.right_missing, 1);
    assert_eq!(links.left_unmatched, 0);
    assert_eq!(links.right_unmatched, 1);
    assert_eq!(links.edges.len(), 3);
    assert_eq!(
        links.edges[0],
        ceek_records::Link {
            left: "l1".into(),
            right: "r1".into()
        }
    );
    let Reply::Join(next) = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::Join {
                left_root: left_root.clone(),
                right_root: right_root.clone(),
                left_at: Some(left_at.clone()),
                right_at: Some(right_at.clone()),
                left_field: "member".into(),
                right_field: "member".into(),
                offset: 3,
                limit: 3,
            },
        )
        .unwrap()
    else {
        panic!("expected join");
    };
    assert_eq!(next.total, 5);
    assert_eq!(next.edges.len(), 2);
    assert_eq!(next.left, left_at);
    assert_eq!(next.right, right_at);

    let full = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::Join {
                left_root: left_root.clone(),
                right_root: right_root.clone(),
                left_at: None,
                right_at: None,
                left_field: "member".into(),
                right_field: "member".into(),
                offset: 0,
                limit: 10,
            },
        )
        .unwrap();
    assert_eq!(
        serde_json::to_value(&full).unwrap(),
        cli_ok(
            cwd,
            &[
                "join",
                left_root.to_str().unwrap(),
                right_root.to_str().unwrap(),
                "--left-field",
                "member",
                "--right-field",
                "member",
                "--limit",
                "10"
            ]
        )
    );

    let mut stale = left_at.clone();
    stale.revision = "0".repeat(64);
    let err = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::Join {
                left_root: left_root.clone(),
                right_root: right_root.clone(),
                left_at: Some(stale),
                right_at: None,
                left_field: "member".into(),
                right_field: "member".into(),
                offset: 0,
                limit: 10,
            },
        )
        .unwrap_err();
    assert!(
        matches!(err, HostError::StalePin { side: "left", .. }),
        "{err:?}"
    );

    let err = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::Join {
                left_root: left_root.clone(),
                right_root: right_root.clone(),
                left_at: None,
                right_at: None,
                left_field: "nope".into(),
                right_field: "member".into(),
                offset: 0,
                limit: 10,
            },
        )
        .unwrap_err();
    assert!(format!("{err:#}").contains("unknown field"), "{err:#}");

    let err = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::Join {
                left_root,
                right_root,
                left_at: None,
                right_at: None,
                left_field: "member".into(),
                right_field: "member".into(),
                offset: 0,
                limit: 0,
            },
        )
        .unwrap_err();
    assert!(format!("{err:#}").contains("limit"), "{err:#}");
}

fn anchor_for(text: &str, quote: &str) -> TextAnchor {
    let byte = text.find(quote).unwrap();
    let start = text[..byte].chars().count();
    TextAnchor {
        start,
        end: start + quote.chars().count(),
        quote: quote.into(),
    }
}

#[test]
fn align_returns_exact_reopenable_citations_for_every_side() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path();
    let left_recipe = rules_recipe(&cwd.join("left.json"), "align-left", "Personal", &[]);
    let right_recipe = rules_recipe(&cwd.join("right.json"), "align-right", "Personal", &[]);
    let left_records = cwd.join("left-records.jsonl");
    write_jsonl(
        &left_records,
        &[
            json!({"id":"doc-a","content":"Record A cost £10","url":"https://example.test/a"}),
            json!({"id":"doc-c","content":"Record C cost £30","url":"https://example.test/c"}),
        ],
    );
    let right_records = cwd.join("right-records.jsonl");
    write_jsonl(
        &right_records,
        &[
            json!({"id":"doc-b","content":"Record A cost £20","url":"https://example.test/b"}),
            json!({"id":"doc-d","content":"Record D cost £10","url":"https://example.test/d"}),
        ],
    );
    let left_root = cwd.join("left-store");
    let right_root = cwd.join("right-store");
    let left_at = build_cli(cwd, &left_root, &left_recipe, &left_records);
    let right_at = build_cli(cwd, &right_root, &right_recipe, &right_records);

    let input = AlignInput {
        left: vec![
            AlignRecordInput {
                document: "doc-a".into(),
                fields: BTreeMap::from([
                    ("name".into(), Value::Text("A".into())),
                    ("cost".into(), Value::Text("£10".into())),
                ]),
                anchor: Some(anchor_for("Record A cost £10", "cost £10")),
            },
            AlignRecordInput {
                document: "doc-c".into(),
                fields: BTreeMap::from([
                    ("name".into(), Value::Text("C".into())),
                    ("cost".into(), Value::Text("£30".into())),
                ]),
                anchor: Some(anchor_for("Record C cost £30", "cost £30")),
            },
        ],
        right: vec![
            AlignRecordInput {
                document: "doc-b".into(),
                fields: BTreeMap::from([
                    ("name".into(), Value::Text("A".into())),
                    ("cost".into(), Value::Text("£20".into())),
                ]),
                anchor: Some(anchor_for("Record A cost £20", "cost £20")),
            },
            AlignRecordInput {
                document: "doc-d".into(),
                fields: BTreeMap::from([
                    ("name".into(), Value::Text("D".into())),
                    ("cost".into(), Value::Text("£10".into())),
                ]),
                anchor: Some(anchor_for("Record D cost £10", "cost £10")),
            },
        ],
        spec: AlignSpec {
            keys: vec![FieldPair {
                left: "name".into(),
                right: "name".into(),
            }],
            values: vec![FieldPair {
                left: "cost".into(),
                right: "cost".into(),
            }],
        },
    };
    let input_path = cwd.join("align-input.json");
    write_json(&input_path, &input);
    let reader = reader(cwd);
    let reply = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::Align {
                left_root: left_root.clone(),
                right_root: right_root.clone(),
                left_at: None,
                right_at: None,
                input: input_path.clone(),
            },
        )
        .unwrap();
    let Reply::Align(align) = &reply else {
        panic!("expected align");
    };
    assert_eq!(align.left_at, left_at);
    assert_eq!(align.right_at, right_at);
    assert_eq!(align.candidates.len(), 3);
    let conflict = align
        .candidates
        .iter()
        .find(|candidate| candidate.classification == ceek_records::Classification::Conflicting)
        .unwrap();
    assert_eq!(conflict.differences[0].left, Value::Text("£10".into()));
    assert_eq!(conflict.differences[0].right, Value::Text("£20".into()));

    // Every anchored side reopens through Read with no side table.
    for candidate in &align.candidates {
        for (side, root) in [
            (candidate.left.as_ref(), &left_root),
            (candidate.right.as_ref(), &right_root),
        ] {
            let Some(side) = side else { continue };
            let Some(citation) = &side.citation else {
                panic!("anchored side has no citation");
            };
            let reply = reader
                .dispatch(
                    PROTOCOL_VERSION,
                    Request::Read {
                        root: root.clone(),
                        citation: CitationInput::Exact(ExactSelector::from_citation(citation)),
                    },
                )
                .unwrap();
            let Reply::Passage(passage) = reply else {
                panic!("expected passage");
            };
            assert!(
                ["cost £10", "cost £20", "cost £30"].contains(&passage.quote.as_str()),
                "unexpected quote {}",
                passage.quote
            );
            assert_eq!(side.anchor.as_ref().unwrap().quote, passage.quote);
        }
    }
    assert_eq!(
        serde_json::to_value(&reply).unwrap(),
        cli_ok(
            cwd,
            &[
                "align",
                left_root.to_str().unwrap(),
                right_root.to_str().unwrap(),
                input_path.to_str().unwrap()
            ]
        )
    );

    // Unknown documents, non-reopening anchors, stale pins and invalid specs refuse.
    let mut bad_doc = input.clone();
    bad_doc.left[0].document = "missing".into();
    let bad_doc_path = cwd.join("bad-doc.json");
    write_json(&bad_doc_path, &bad_doc);
    let err = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::Align {
                left_root: left_root.clone(),
                right_root: right_root.clone(),
                left_at: None,
                right_at: None,
                input: bad_doc_path,
            },
        )
        .unwrap_err();
    assert!(format!("{err:#}").contains("not held"), "{err:#}");

    let mut bad_anchor = input.clone();
    bad_anchor.left[0].anchor = Some(TextAnchor {
        start: 0,
        end: 4,
        quote: "Reco".into(),
    });
    let bad_anchor_path = cwd.join("bad-anchor.json");
    write_json(&bad_anchor_path, &bad_anchor);
    let err = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::Align {
                left_root: left_root.clone(),
                right_root: right_root.clone(),
                left_at: None,
                right_at: None,
                input: bad_anchor_path,
            },
        )
        .unwrap_err();
    assert!(format!("{err:#}").contains("does not reopen"), "{err:#}");

    let mut stale = left_at.clone();
    stale.revision = "f".repeat(64);
    let err = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::Align {
                left_root: left_root.clone(),
                right_root: right_root.clone(),
                left_at: Some(stale),
                right_at: None,
                input: input_path.clone(),
            },
        )
        .unwrap_err();
    assert!(
        matches!(err, HostError::StalePin { side: "left", .. }),
        "{err:?}"
    );

    let mut bad_spec = input.clone();
    bad_spec.spec.keys.clear();
    let bad_spec_path = cwd.join("bad-spec.json");
    write_json(&bad_spec_path, &bad_spec);
    let err = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::Align {
                left_root,
                right_root,
                left_at: None,
                right_at: None,
                input: bad_spec_path,
            },
        )
        .unwrap_err();
    assert!(format!("{err:#}").contains("join key"), "{err:#}");
}

#[test]
fn publish_and_install_require_permission_and_restore_meaning_search() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path();
    let recipe = rules_recipe(&cwd.join("recipe.json"), "publish-actions", "Personal", &[]);
    let records = simple_records(&cwd.join("records.jsonl"), "publish-actions", &[]);
    let root = cwd.join("store");
    let at = build_cli(cwd, &root, &recipe, &records);
    let snapshot = Store::new(&root).current().unwrap();
    let embeddings = embeddings_for(&snapshot);
    let embeddings_path = cwd.join("embeddings.json");
    write_json(&embeddings_path, &embeddings);
    let reader = reader(cwd);
    let writer = writer(cwd);

    for (name, license, grant, needle) in [
        ("no-license", "   ", ExportGrant::Personal, "license"),
        (
            "bad-grant",
            "CC-BY-4.0",
            ExportGrant::Public,
            "does not release",
        ),
    ] {
        let destination = cwd.join(name);
        let err = writer
            .dispatch(
                PROTOCOL_VERSION,
                Request::Publish {
                    root: root.clone(),
                    at: None,
                    directory: destination.clone(),
                    license: license.into(),
                    grant,
                    embeddings: None,
                },
            )
            .unwrap_err();
        assert!(format!("{err:#}").contains(needle), "{err:#}");
        assert!(!destination.exists(), "refused publish left a package");
    }
    let denied = cwd.join("read-only-publish");
    let err = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::Publish {
                root: root.clone(),
                at: None,
                directory: denied.clone(),
                license: "CC-BY-4.0".into(),
                grant: ExportGrant::Personal,
                embeddings: None,
            },
        )
        .unwrap_err();
    assert!(
        matches!(
            err,
            HostError::CapabilityDenied {
                capability: Capability::ReadOnly,
                operation: Operation::Publish
            }
        ),
        "{err:?}"
    );
    assert!(!denied.exists());

    let package = cwd.join("package");
    let reply = writer
        .dispatch(
            PROTOCOL_VERSION,
            Request::Publish {
                root: root.clone(),
                at: Some(at.clone()),
                directory: package.clone(),
                license: "CC-BY-4.0".into(),
                grant: ExportGrant::Personal,
                embeddings: Some(embeddings_path.clone()),
            },
        )
        .unwrap();
    let Reply::CorpusRef(package_ref) = &reply else {
        panic!("expected package reference");
    };
    assert_ne!(package_ref, &at);
    assert!(package.exists());
    let reference_file = cwd.join("reference.json");
    write_json(&reference_file, package_ref);
    assert_eq!(
        reader
            .dispatch(
                PROTOCOL_VERSION,
                Request::VerifyPackage {
                    package: package.clone(),
                    reference: reference_file.clone(),
                },
            )
            .unwrap(),
        Reply::CorpusRef(package_ref.clone())
    );

    // CLI publish produces the same deterministic package reference.
    let cli_package = cwd.join("cli-package");
    let cli_publish = cli_ok(
        cwd,
        &[
            "--root",
            root.to_str().unwrap(),
            "publish",
            cli_package.to_str().unwrap(),
            "--license",
            "CC-BY-4.0",
            "--grant",
            "personal",
            "--embeddings",
            embeddings_path.to_str().unwrap(),
        ],
    );
    assert_eq!(serde_json::to_value(&reply).unwrap(), cli_publish);

    let clean = cwd.join("clean");
    let Reply::CorpusRef(installed) = writer
        .dispatch(
            PROTOCOL_VERSION,
            Request::Install {
                root: clean.clone(),
                directory: package.clone(),
                reference: reference_file.clone(),
            },
        )
        .unwrap()
    else {
        panic!("expected installed reference");
    };
    assert_eq!(&installed, package_ref);
    let installed_snapshot = Store::new(&clean).current().unwrap();
    assert_eq!(installed_snapshot.documents(), snapshot.documents());

    // Meaning search uses the package's restored embeddings without a model.
    let search = SearchRequest {
        words: None,
        meaning: Some(VectorQuery {
            stamp: EmbeddingStamp {
                encoder: "toy-actions/1".into(),
                normalization: Normalization::L2,
                dimension: 3,
                pin: installed.clone(),
            },
            vector: vec![1.0, 0.0, 0.0],
            min_score: None,
        }),
        embeddings: None,
        limit: 5,
    };
    let search_path = search_request_path(cwd, "restored-search.json", &search);
    let Reply::Search(result) = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::Search {
                root: clean.clone(),
                input: search_path,
            },
        )
        .unwrap()
    else {
        panic!("expected search");
    };
    assert_eq!(result.pin, installed);
    assert_eq!(result.meaning.state, RetrievalState::Hits);

    // A wrong reference refuses install without creating CURRENT.
    let wrong_ref = CorpusRef {
        revision: "0".repeat(64),
        ..installed.clone()
    };
    let wrong_file = cwd.join("wrong-reference.json");
    write_json(&wrong_file, &wrong_ref);
    let other = cwd.join("other-clean");
    let err = writer
        .dispatch(
            PROTOCOL_VERSION,
            Request::Install {
                root: other.clone(),
                directory: package,
                reference: wrong_file,
            },
        )
        .unwrap_err();
    assert!(matches!(err, HostError::Operation(_)), "{err:?}");
    assert!(!other.join("CURRENT").exists());
}

#[test]
fn verify_and_falsify_report_support_conflicts_and_falsifications() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path();
    let recipe = rules_recipe(&cwd.join("recipe.json"), "verify-actions", "Personal", &[]);
    let records = simple_records(&cwd.join("records.jsonl"), "verify-actions", &[]);
    let root = cwd.join("store");
    let at = build_cli(cwd, &root, &recipe, &records);
    let snapshot = Store::new(&root).current().unwrap();
    let cite_a = snapshot
        .query(&Query::field("record.cost"))
        .unwrap()
        .rows
        .into_iter()
        .find(|row| row.cite.document == "doc-a")
        .unwrap()
        .cite;
    let claim = |value: &str| Fact {
        subject: "record".into(),
        field: "record.cost".into(),
        value: value.into(),
    };
    let mut altered = cite_a.clone();
    altered.quote_hash = format!("{:x}", Sha256::digest("cost £999".as_bytes()));
    let statements = vec![
        EvidenceStatement {
            text: "Record A cost £10.".into(),
            claim: Some(claim("£10")),
            claim_id: None,
            holder: None,
            witnesses: vec![cite_a.clone()],
        },
        EvidenceStatement {
            text: "Record A cost £20.".into(),
            claim: Some(claim("£20")),
            claim_id: None,
            holder: None,
            witnesses: vec![cite_a.clone()],
        },
        EvidenceStatement {
            text: "An altered witness says cost £10.".into(),
            claim: Some(claim("£10")),
            claim_id: None,
            holder: None,
            witnesses: vec![altered],
        },
    ];
    let input = cwd.join("statements.json");
    write_json(&input, &statements);
    let reader = reader(cwd);
    let reply = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::Verify {
                root: root.clone(),
                at: None,
                input: input.clone(),
            },
        )
        .unwrap();
    let Reply::Verify(verify) = &reply else {
        panic!("expected verify");
    };
    assert_eq!(verify.at, at);
    assert!(!verify.graph_recorded);
    assert_eq!(verify.statements.len(), 3);
    assert_eq!(verify.statements[0].support, SemanticSupport::Supported);
    assert_eq!(verify.statements[0].corroboration.independent, 1);
    assert_eq!(verify.statements[1].support, SemanticSupport::Contradicted);
    assert!(verify.statements[1].conflicts.iter().any(|conflict| {
        matches!(
            conflict,
            StatementConflict::ValueContradicted { asserted, found, .. }
                if asserted.value == "£20" && found.iter().any(|fact| fact.value == "£10")
        )
    }));
    assert_eq!(
        verify.statements[2].reopening,
        StatementReopening::Failed { total: 1 }
    );
    assert_ne!(verify.statements[2].support, SemanticSupport::Supported);
    assert_eq!(verify.coverage.examined, ["doc-a", "doc-b", "doc-c"]);
    assert_eq!(
        serde_json::to_value(&reply).unwrap(),
        cli_ok(
            cwd,
            &[
                "--root",
                root.to_str().unwrap(),
                "verify",
                input.to_str().unwrap()
            ]
        )
    );

    let reply = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::Falsify {
                root: root.clone(),
                at: None,
                input: input.clone(),
            },
        )
        .unwrap();
    let Reply::Falsify(falsify) = &reply else {
        panic!("expected falsify");
    };
    assert_eq!(falsify.at, at);
    assert_eq!(falsify.falsifications.len(), 1);
    let record = &falsify.falsifications[0];
    assert_eq!(record.statement, 1);
    assert_eq!(record.quote, "cost £10");
    assert_eq!(record.asserted.value, "£20");
    assert_eq!(record.found[0].value, "£10");
    assert_eq!(record.witness, cite_a);
    assert_eq!(falsify.coverage.examined, ["doc-a", "doc-b", "doc-c"]);
    assert_eq!(
        serde_json::to_value(&reply).unwrap(),
        cli_ok(
            cwd,
            &[
                "--root",
                root.to_str().unwrap(),
                "falsify",
                input.to_str().unwrap()
            ]
        )
    );

    // A stale pin is refused rather than re-read at CURRENT.
    let stale = CorpusRef {
        revision: "0".repeat(64),
        ..at.clone()
    };
    let err = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::Verify {
                root: root.clone(),
                at: Some(stale),
                input,
            },
        )
        .unwrap_err();
    assert!(matches!(err, HostError::Operation(_)), "{err:?}");
}

#[test]
fn corrections_are_atomic_and_verified_after_refresh() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path();
    let recipe = rules_recipe(&cwd.join("recipe.json"), "correct-actions", "Personal", &[]);
    let records = simple_records(&cwd.join("records.jsonl"), "correct-actions", &[]);
    let root = cwd.join("store");
    let at = build_cli(cwd, &root, &recipe, &records);
    let snapshot = Store::new(&root).current().unwrap();
    let cite_a = snapshot
        .query(&Query::field("record.cost"))
        .unwrap()
        .rows
        .into_iter()
        .find(|row| row.cite.document == "doc-a")
        .unwrap()
        .cite;
    let statement = EvidenceStatement {
        text: "Record A cost £20.".into(),
        claim: Some(Fact {
            subject: "record".into(),
            field: "record.cost".into(),
            value: "£20".into(),
        }),
        claim_id: None,
        holder: None,
        witnesses: vec![cite_a.clone()],
    };
    let input = CorrectionInput {
        statement_index: 0,
        statement: statement.clone(),
        corrected: "Record A cost £10.".into(),
        reason: "matches the reopened witness".into(),
        witnesses: vec![cite_a.clone()],
    };
    let input_path = cwd.join("correction.json");
    write_json(&input_path, &input);
    let journal = cwd.join("corrections.json");
    let reader = reader(cwd);
    let writer = writer(cwd);
    let reply = writer
        .dispatch(
            PROTOCOL_VERSION,
            Request::Correction {
                root: root.clone(),
                journal: journal.clone(),
                at: None,
                input: input_path.clone(),
            },
        )
        .unwrap();
    let Reply::Correction(recorded) = &reply else {
        panic!("expected correction");
    };
    assert_eq!(recorded.at, at);
    assert_eq!(recorded.entry.at, at);
    assert_eq!(recorded.entry.correction.previous, "Record A cost £20.");
    assert_eq!(recorded.entry.correction.corrected, "Record A cost £10.");
    assert_eq!(recorded.journal.entries.len(), 1);
    assert!(journal.exists());
    assert_eq!(
        serde_json::to_value(&reply).unwrap(),
        cli_ok(
            cwd,
            &[
                "--root",
                root.to_str().unwrap(),
                "correction",
                cwd.join("cli-corrections.json").to_str().unwrap(),
                input_path.to_str().unwrap()
            ]
        )
    );

    // A refused correction writes nothing.
    let stale_journal = cwd.join("stale-corrections.json");
    let mut stale_witness = cite_a.clone();
    stale_witness.at = CorpusRef {
        revision: "0".repeat(64),
        ..at.clone()
    };
    let stale_input = CorrectionInput {
        witnesses: vec![stale_witness],
        ..input.clone()
    };
    let stale_path = cwd.join("stale-correction.json");
    write_json(&stale_path, &stale_input);
    let err = writer
        .dispatch(
            PROTOCOL_VERSION,
            Request::Correction {
                root: root.clone(),
                journal: stale_journal.clone(),
                at: None,
                input: stale_path,
            },
        )
        .unwrap_err();
    assert!(format!("{err:#}").contains("pinned"), "{err:#}");
    assert!(!stale_journal.exists());

    // The read-only capability cannot record corrections.
    let denied = cwd.join("denied-corrections.json");
    let err = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::Correction {
                root: root.clone(),
                journal: denied.clone(),
                at: None,
                input: input_path,
            },
        )
        .unwrap_err();
    assert!(
        matches!(
            err,
            HostError::CapabilityDenied {
                capability: Capability::ReadOnly,
                operation: Operation::Correction
            }
        ),
        "{err:?}"
    );
    assert!(!denied.exists());

    let reply = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::Corrections {
                root: root.clone(),
                journal: journal.clone(),
            },
        )
        .unwrap();
    let Reply::Corrections(history) = &reply else {
        panic!("expected corrections");
    };
    assert_eq!(history.at, at);
    assert_eq!(history.entries.len(), 1);
    assert_eq!(
        history.entries[0].state,
        ceek::api::CorrectionState::Current
    );
    assert!(!history.entries[0].source_changed);
    assert_eq!(
        serde_json::to_value(&reply).unwrap(),
        cli_ok(
            cwd,
            &[
                "--root",
                root.to_str().unwrap(),
                "corrections",
                journal.to_str().unwrap()
            ]
        )
    );

    // Refresh after a source edit moves CURRENT; the old correction still
    // reopens at its own pin and is flagged for review.
    let edited = cwd.join("records.jsonl");
    let text = fs::read_to_string(&edited)
        .unwrap()
        .replace("cost £10", "cost £15");
    fs::write(&edited, text).unwrap();
    let refreshed = cli_ok(
        cwd,
        &[
            "--root",
            root.to_str().unwrap(),
            "build",
            recipe.to_str().unwrap(),
            edited.to_str().unwrap(),
            "--refresh",
        ],
    );
    let next: CorpusRef = serde_json::from_value(refreshed).unwrap();
    assert_ne!(next, at);
    let reply = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::Corrections {
                root: root.clone(),
                journal: journal.clone(),
            },
        )
        .unwrap();
    let Reply::Corrections(history) = &reply else {
        panic!("expected corrections");
    };
    assert_eq!(history.at, next);
    assert_eq!(history.entries.len(), 1);
    assert_eq!(history.entries[0].recorded.at, at);
    assert_eq!(
        history.entries[0].state,
        ceek::api::CorrectionState::NeedsReview
    );
    assert!(history.entries[0].source_changed);
    assert_eq!(history.coverage.examined, ["doc-a", "doc-b", "doc-c"]);
    let reply = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::Read {
                root: root.clone(),
                citation: CitationInput::Exact(ExactSelector::from_citation(&cite_a)),
            },
        )
        .unwrap();
    let Reply::Passage(passage) = reply else {
        panic!("expected passage");
    };
    assert_eq!(passage.quote, "cost £10");

    // A forged journal entry is refused and left untouched.
    let mut forged: JsonValue = serde_json::from_slice(&fs::read(&journal).unwrap()).unwrap();
    forged["entries"][0]["correction"]["previous"] = json!("Record A cost £999.");
    fs::write(&journal, serde_json::to_vec(&forged).unwrap()).unwrap();
    let bytes = fs::read(&journal).unwrap();
    let err = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::Corrections {
                root,
                journal: journal.clone(),
            },
        )
        .unwrap_err();
    assert!(format!("{err:#}").contains("correction"), "{err:#}");
    assert_eq!(fs::read(&journal).unwrap(), bytes);
}
