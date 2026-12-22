//! Typed host research and consultation endpoints: bounded questions, survey,
//! investigation start/resume/render after a changed CURRENT, cancellation,
//! consult coverage, citation chains, challenges and pinned projections with
//! stable IDs and revision deltas.
use ceek::acquisition::{Budget as AcquisitionBudget, Cancellation, ReleaseClass};
use ceek::api::{
    Capability, ChainRelation, ChallengeInput, ChallengeStatus, CitationChainInput,
    ClaimProjection, ConsultInput, Envelope, ExactSelector, ExploreProjection, Host, HostError,
    InvestigationJudgeInput, InvestigationModelInput, InvestigationResume, InvestigationStart,
    MapProjection, Operation, PROTOCOL_VERSION, QuestionInput, Reply, Request, RevisionDelta,
    TextRange, client_request_examples,
};
use ceek::investigate::Config as InvestigationConfig;
use ceek_corpus::{Recipe, Snapshot, Store};
use ceek_research::{Budget, DraftClaim, JudgeDecision, ProposedSubquestion, QuestionProposal};
use corpus_protocol::{CorpusRef, Fact, Query, Read, SemanticSupport};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

fn write_json(path: &Path, value: &impl Serialize) {
    fs::write(path, serde_json::to_vec(value).unwrap()).unwrap();
}

fn write_recipe(path: &Path, corpus: &str, deferred: &[&str], fields: &[(&str, &str)]) -> Recipe {
    let ontology: BTreeMap<String, &str> = fields
        .iter()
        .map(|(name, cardinality)| ((*name).to_string(), *cardinality))
        .collect();
    let rules: Vec<Value> = fields
        .iter()
        .map(|(name, _)| {
            let short = name.split_once('.').unwrap().1;
            json!({
                "field": name,
                "pattern": format!("{short} (?<value>£[0-9]+|[A-Za-z0-9-]+)"),
                "subject": "record"
            })
        })
        .collect();
    write_json(
        path,
        &json!({
            "corpus": corpus,
            "scope": format!("Synthetic endpoints corpus {corpus}"),
            "custody": "Personal",
            "split_headings": false,
            "deferred": deferred,
            "ontology": { "fields": ontology },
            "rules": rules
        }),
    );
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
    deferred: &[&str],
    fields: &[(&str, &str)],
    records: &[Value],
) -> (Recipe, CorpusRef) {
    fs::create_dir_all(dir).unwrap();
    let recipe_path = dir.join("recipe.json");
    let recipe = write_recipe(&recipe_path, corpus, deferred, fields);
    let records_path = dir.join("records.jsonl");
    write_records(&records_path, records);
    let docs = recipe.sources(&records_path).unwrap();
    let snapshot = Store::new(dir.join("store")).build(&recipe, docs).unwrap();
    (recipe, snapshot.reference().clone())
}

fn default_fields() -> Vec<(&'static str, &'static str)> {
    vec![
        ("record.cost", "One"),
        ("record.fee", "One"),
        ("record.maker", "One"),
    ]
}

fn reader(cwd: &Path) -> Host {
    Host::new(Capability::ReadOnly).allowing(cwd)
}

fn writer(cwd: &Path) -> Host {
    Host::new(Capability::Writer).allowing(cwd)
}

fn operation_set(caps: &[Operation]) -> std::collections::BTreeSet<Operation> {
    caps.iter().copied().collect()
}

#[test]
fn authority_checks_are_identical_for_all_endpoints() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path();
    let outside = tempfile::tempdir().unwrap();
    let read = reader(cwd);
    let write = writer(cwd);
    let read_caps = match read
        .dispatch(PROTOCOL_VERSION, Request::Capabilities)
        .unwrap()
    {
        Reply::Capabilities(caps) => caps,
        _ => panic!("expected capabilities"),
    };
    let read_ops = operation_set(&read_caps.operations);
    let new_read_only = [
        Operation::Questions,
        Operation::Survey,
        Operation::Consult,
        Operation::CitationChain,
        Operation::Challenge,
        Operation::RenderInvestigation,
        Operation::Map,
        Operation::Explore,
        Operation::Claims,
    ];
    for operation in new_read_only {
        assert!(read_ops.contains(&operation), "{operation:?}");
    }
    assert!(!read_ops.contains(&Operation::Investigate));
    assert!(!read_ops.contains(&Operation::ResumeInvestigation));
    let write_caps = match write
        .dispatch(PROTOCOL_VERSION, Request::Capabilities)
        .unwrap()
    {
        Reply::Capabilities(caps) => caps,
        _ => panic!("expected capabilities"),
    };
    let write_ops = operation_set(&write_caps.operations);
    assert!(write_ops.contains(&Operation::Investigate));
    assert!(write_ops.contains(&Operation::ResumeInvestigation));

    let outside_root = outside.path().join("corpus");
    let start = InvestigationStart {
        config: InvestigationConfig::new(
            "Unused",
            write_recipe(
                &cwd.join("unused-recipe.json"),
                "unused",
                &[],
                &default_fields(),
            ),
            Budget {
                searches: 1,
                fetches: 1,
                rounds: 1,
            },
        ),
        model: InvestigationModelInput {
            subquestions: Vec::new(),
            drafts: Vec::new(),
        },
        judge: None,
    };
    let start_path = cwd.join("start.json");
    write_json(&start_path, &start);
    let consult_path = cwd.join("consult.json");
    write_json(
        &consult_path,
        &ConsultInput {
            text: "A sentence.".into(),
            stretch: None,
            limit: 2,
        },
    );

    // Capability is checked before paths, for every entry point.
    let denied = read
        .dispatch(
            PROTOCOL_VERSION,
            Request::Investigate {
                roots: vec![outside_root.clone()],
                pins: Vec::new(),
                run: cwd.join("never-run"),
                input: start_path.clone(),
                step: false,
            },
        )
        .unwrap_err();
    assert!(
        matches!(
            denied,
            HostError::CapabilityDenied {
                capability: Capability::ReadOnly,
                operation: Operation::Investigate
            }
        ),
        "{denied:?}"
    );
    assert!(!cwd.join("never-run").exists());
    let denied = read
        .dispatch(
            PROTOCOL_VERSION,
            Request::ResumeInvestigation {
                roots: vec![cwd.join("store")],
                pins: Vec::new(),
                run: cwd.join("never-run"),
                input: start_path.clone(),
                step: false,
            },
        )
        .unwrap_err();
    assert!(
        matches!(denied, HostError::CapabilityDenied { .. }),
        "{denied:?}"
    );

    // Path authorization is checked before I/O for read-only and writer hosts.
    let denied = write
        .dispatch(
            PROTOCOL_VERSION,
            Request::Consult {
                root: outside_root.clone(),
                at: None,
                input: consult_path.clone(),
            },
        )
        .unwrap_err();
    assert!(matches!(denied, HostError::PathDenied { .. }), "{denied:?}");
    let denied = write
        .dispatch(
            PROTOCOL_VERSION,
            Request::Map {
                root: outside_root.clone(),
                at: None,
                since: None,
                group_by: None,
                time_by: None,
            },
        )
        .unwrap_err();
    assert!(matches!(denied, HostError::PathDenied { .. }), "{denied:?}");

    // Version is checked before capability, paths and cancellation.
    let wrong = PROTOCOL_VERSION + 1;
    let cancel = Cancellation::new();
    cancel.cancel();
    let err = read
        .dispatch_with_cancel(
            wrong,
            Request::Consult {
                root: outside_root,
                at: None,
                input: consult_path.clone(),
            },
            &cancel,
        )
        .unwrap_err();
    assert!(
        matches!(err, HostError::UnsupportedVersion { requested, .. } if requested == wrong),
        "{err:?}"
    );

    // Cancellation runs after authority and refuses before any operation I/O.
    let err = write
        .dispatch_with_cancel(
            PROTOCOL_VERSION,
            Request::Consult {
                root: cwd.join("missing-root"),
                at: None,
                input: consult_path,
            },
            &cancel,
        )
        .unwrap_err();
    assert!(matches!(err, HostError::Cancelled), "{err:?}");
    let run = cwd.join("cancelled-run");
    let err = write
        .dispatch_with_cancel(
            PROTOCOL_VERSION,
            Request::Investigate {
                roots: vec![cwd.join("missing-root")],
                pins: Vec::new(),
                run: run.clone(),
                input: start_path,
                step: false,
            },
            &cancel,
        )
        .unwrap_err();
    assert!(matches!(err, HostError::Cancelled), "{err:?}");
    assert!(!run.exists(), "cancellation created a run directory");
}

#[test]
fn questions_survey_and_consult_name_coverage_and_refuse_missing_data() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path();
    let alpha_dir = cwd.join("alpha");
    let (_, alpha_pin) = build_root(
        &alpha_dir,
        "alpha",
        &["a2"],
        &default_fields(),
        &[
            json!({"id":"a1","content":"Record A cost £10 and mentions timetable","url":"https://example.test/a1"}),
            json!({"id":"a2","content":"Deferred record cost £99","url":"https://example.test/a2"}),
            json!({"id":"a3","content":"Record C cost £10","url":"https://example.test/a3"}),
            json!({"id":"a4","content":"Record D cost £20","url":"https://example.test/a4"}),
        ],
    );
    let beta_dir = cwd.join("beta");
    let (_, beta_pin) = build_root(
        &beta_dir,
        "beta",
        &[],
        &default_fields(),
        &[json!({"id":"b1","content":"Record B cost £10","url":"https://example.test/b1"})],
    );
    let read = reader(cwd);

    // Bounded question planning reads the pinned snapshot and names coverage.
    let proposal = QuestionProposal {
        subquestions: vec![
            ProposedSubquestion {
                id: "sq-fee".into(),
                text: "What fee was recorded?".into(),
                targets: vec![Query::field("record.fee")],
            },
            ProposedSubquestion {
                id: "sq-maker".into(),
                text: "Who made it?".into(),
                targets: vec![Query::field("record.maker"), Query::field("record.ghost")],
            },
        ],
        drafts: Vec::new(),
    };
    let question_path = cwd.join("question.json");
    write_json(
        &question_path,
        &QuestionInput {
            question: "Which unreported fee and maker?".into(),
            proposal,
            budget: Budget {
                searches: 1,
                fetches: 2,
                rounds: 1,
            },
            committed: Vec::new(),
        },
    );
    let reply = read
        .dispatch(
            PROTOCOL_VERSION,
            Request::Questions {
                root: alpha_dir.join("store"),
                at: Some(alpha_pin.clone()),
                input: question_path,
            },
        )
        .unwrap();
    let Reply::Questions(questions) = &reply else {
        panic!("expected questions reply");
    };
    assert_eq!(questions.at, alpha_pin);
    assert_eq!(
        questions.plan.intents.len(),
        1,
        "search budget bounds intents"
    );
    assert_eq!(questions.plan.intents[0].limit, 1);
    assert_eq!(questions.plan.rejected_targets.len(), 1);
    assert_eq!(questions.coverage.examined, ["a1", "a3", "a4"]);
    assert_eq!(questions.coverage.missing, ["a2"]);

    // Survey keeps per-corpus failures instead of treating them as zero rows.
    let missing_root = cwd.join("not-a-corpus");
    let reply = read
        .dispatch(
            PROTOCOL_VERSION,
            Request::Survey {
                roots: vec![
                    alpha_dir.join("store"),
                    beta_dir.join("store"),
                    missing_root.clone(),
                ],
                pins: vec![Some(alpha_pin.clone()), Some(beta_pin.clone()), None],
                query: Query::field("record.cost"),
            },
        )
        .unwrap();
    let Reply::Survey(survey) = &reply else {
        panic!("expected survey reply");
    };
    assert_eq!(survey.pins, vec![alpha_pin.clone(), beta_pin.clone()]);
    assert_eq!(survey.survey.corpora.len(), 3);
    assert_eq!(survey.survey.corpora[0].corpus, "alpha");
    assert!(survey.survey.corpora[0].failure.is_none());
    assert_eq!(
        survey.survey.corpora[0].answer.as_ref().unwrap().rows.len(),
        3
    );
    assert_eq!(survey.survey.corpora[1].corpus, "beta");
    assert!(survey.survey.corpora[1].failure.is_none());
    assert_eq!(survey.survey.corpora[2].corpus, "not-a-corpus");
    assert!(survey.survey.corpora[2].answer.is_none());
    assert!(survey.survey.corpora[2].failure.is_some());
    assert_eq!(survey.survey.rows().len(), 4);

    // Pins must line up with roots, and a missing explicit revision is a refusal.
    let err = read
        .dispatch(
            PROTOCOL_VERSION,
            Request::Survey {
                roots: vec![alpha_dir.join("store")],
                pins: vec![Some(alpha_pin.clone()), Some(beta_pin.clone())],
                query: Query::field("record.cost"),
            },
        )
        .unwrap_err();
    assert!(matches!(err, HostError::Operation(_)), "{err:?}");
    let bogus = CorpusRef {
        revision: "f".repeat(64),
        ..alpha_pin.clone()
    };
    let reply = read
        .dispatch(
            PROTOCOL_VERSION,
            Request::Survey {
                roots: vec![alpha_dir.join("store")],
                pins: vec![Some(bogus.clone())],
                query: Query::field("record.cost"),
            },
        )
        .unwrap();
    let Reply::Survey(survey) = &reply else {
        panic!("expected survey reply");
    };
    assert_eq!(survey.pins.len(), 0);
    assert_eq!(survey.survey.corpora.len(), 1);
    assert_eq!(survey.survey.corpora[0].pin, Some(bogus.clone()));
    assert!(survey.survey.corpora[0].failure.is_some());
    assert!(survey.survey.corpora[0].answer.is_none());

    // Consult finds grounded passages, ties rows to spans, and names coverage.
    let consult_path = cwd.join("consult.json");
    write_json(
        &consult_path,
        &ConsultInput {
            text: "The record cost £10. Another sentence mentions timetable.".into(),
            stretch: Some(TextRange { start: 0, end: 21 }),
            limit: 10,
        },
    );
    let reply = read
        .dispatch(
            PROTOCOL_VERSION,
            Request::Consult {
                root: alpha_dir.join("store"),
                at: Some(alpha_pin.clone()),
                input: consult_path.clone(),
            },
        )
        .unwrap();
    let Reply::Consult(consult) = &reply else {
        panic!("expected consult reply");
    };
    assert_eq!(consult.at, alpha_pin);
    assert!(consult.searched);
    assert_eq!(consult.steps, 1);
    assert!(!consult.considerations.is_empty());
    assert_eq!(consult.coverage.examined, ["a1", "a3", "a4"]);
    assert_eq!(consult.coverage.missing, ["a2"]);
    let first = &consult.considerations[0];
    assert_eq!(first.document, "a1");
    assert_eq!(first.step_text, "The record cost £10.");
    assert!(first.quote.contains("cost £10"));
    assert!(first.span.end > first.span.start);
    assert!(
        first
            .rows
            .iter()
            .any(|row| row.fact.field == "record.cost" && row.fact.value == "£10"),
        "{:?}",
        first.rows
    );
    // A zero-hit consult still names coverage and does not infer absence.
    write_json(
        &consult_path,
        &ConsultInput {
            text: "zzzznomatch".into(),
            stretch: None,
            limit: 10,
        },
    );
    let reply = read
        .dispatch(
            PROTOCOL_VERSION,
            Request::Consult {
                root: alpha_dir.join("store"),
                at: Some(alpha_pin.clone()),
                input: consult_path.clone(),
            },
        )
        .unwrap();
    let Reply::Consult(consult) = &reply else {
        panic!("expected consult reply");
    };
    assert!(consult.searched);
    assert!(consult.considerations.is_empty());
    assert_eq!(consult.coverage.missing, ["a2"]);

    // Missing data and invalid consult bounds refuse instead of defaulting.
    write_json(
        &consult_path,
        &ConsultInput {
            text: "short".into(),
            stretch: Some(TextRange { start: 0, end: 99 }),
            limit: 1,
        },
    );
    let err = read
        .dispatch(
            PROTOCOL_VERSION,
            Request::Consult {
                root: alpha_dir.join("store"),
                at: Some(alpha_pin.clone()),
                input: consult_path.clone(),
            },
        )
        .unwrap_err();
    assert!(matches!(err, HostError::Operation(_)), "{err:?}");
    write_json(
        &consult_path,
        &ConsultInput {
            text: "short".into(),
            stretch: None,
            limit: 0,
        },
    );
    let err = read
        .dispatch(
            PROTOCOL_VERSION,
            Request::Consult {
                root: alpha_dir.join("store"),
                at: Some(alpha_pin.clone()),
                input: consult_path.clone(),
            },
        )
        .unwrap_err();
    assert!(matches!(err, HostError::Operation(_)), "{err:?}");
    let err = read
        .dispatch(
            PROTOCOL_VERSION,
            Request::Consult {
                root: alpha_dir.join("store"),
                at: Some(bogus.clone()),
                input: consult_path.clone(),
            },
        )
        .unwrap_err();
    assert!(matches!(err, HostError::Operation(_)), "{err:?}");

    // Citation chains reopen exact citations and are bounded.
    let snapshot = Store::new(alpha_dir.join("store"))
        .open(&alpha_pin)
        .unwrap();
    let cost_row = snapshot
        .query(&Query::field("record.cost"))
        .unwrap()
        .rows
        .into_iter()
        .find(|row| row.cite.document == "a1")
        .unwrap();
    let chain_path = cwd.join("chain.json");
    write_json(
        &chain_path,
        &CitationChainInput {
            citation: cost_row.cite.clone(),
            depth: 2,
            limit: 10,
        },
    );
    let reply = read
        .dispatch(
            PROTOCOL_VERSION,
            Request::CitationChain {
                root: alpha_dir.join("store"),
                at: Some(alpha_pin.clone()),
                input: chain_path.clone(),
            },
        )
        .unwrap();
    let Reply::CitationChain(chain) = &reply else {
        panic!("expected citation chain reply");
    };
    assert_eq!(chain.at, alpha_pin);
    assert!(!chain.truncated);
    assert!(chain.nodes.len() >= 3);
    assert_eq!(chain.nodes[0].relation, ChainRelation::Start);
    assert!(chain.nodes[0].quote.contains("cost £10"));
    assert_eq!(chain.coverage.missing, ["a2"]);
    assert!(
        chain
            .nodes
            .iter()
            .any(|node| node.fact.value == "£10" && node.depth == 1)
    );
    assert!(
        chain
            .nodes
            .iter()
            .any(|node| node.fact.value == "£20" && node.depth <= 2)
    );
    write_json(
        &chain_path,
        &CitationChainInput {
            citation: cost_row.cite.clone(),
            depth: 2,
            limit: 2,
        },
    );
    let reply = read
        .dispatch(
            PROTOCOL_VERSION,
            Request::CitationChain {
                root: alpha_dir.join("store"),
                at: Some(alpha_pin.clone()),
                input: chain_path.clone(),
            },
        )
        .unwrap();
    let Reply::CitationChain(chain) = &reply else {
        panic!("expected citation chain reply");
    };
    assert_eq!(chain.nodes.len(), 2);
    assert!(chain.truncated);
    let mut stale_citation = cost_row.cite.clone();
    stale_citation.at.revision = "0".repeat(64);
    write_json(
        &chain_path,
        &CitationChainInput {
            citation: stale_citation,
            depth: 1,
            limit: 5,
        },
    );
    let err = read
        .dispatch(
            PROTOCOL_VERSION,
            Request::CitationChain {
                root: alpha_dir.join("store"),
                at: Some(alpha_pin.clone()),
                input: chain_path,
            },
        )
        .unwrap_err();
    assert!(matches!(err, HostError::Operation(_)), "{err:?}");

    // Challenge separates supporting and contradicting evidence and names gaps.
    let challenge_path = cwd.join("challenge.json");
    write_json(
        &challenge_path,
        &ChallengeInput {
            claim: cost_row.fact.clone(),
            witnesses: vec![cost_row.cite.clone()],
        },
    );
    let reply = read
        .dispatch(
            PROTOCOL_VERSION,
            Request::Challenge {
                root: alpha_dir.join("store"),
                at: Some(alpha_pin.clone()),
                input: challenge_path.clone(),
            },
        )
        .unwrap();
    let Reply::Challenge(challenge) = &reply else {
        panic!("expected challenge reply");
    };
    assert_eq!(challenge.at, alpha_pin);
    assert_eq!(challenge.status, ChallengeStatus::Contradicted);
    assert_eq!(challenge.supporting.len(), 2);
    assert_eq!(challenge.contradicting.len(), 1);
    assert_eq!(challenge.witnesses.len(), 1);
    assert_eq!(challenge.coverage.missing, ["a2"]);
    assert!(
        challenge.gaps.iter().any(|gap| gap.contains("a2")),
        "{:?}",
        challenge.gaps
    );
    write_json(
        &challenge_path,
        &ChallengeInput {
            claim: Fact {
                subject: "missing".into(),
                field: "record.cost".into(),
                value: "£10".into(),
            },
            witnesses: Vec::new(),
        },
    );
    let reply = read
        .dispatch(
            PROTOCOL_VERSION,
            Request::Challenge {
                root: alpha_dir.join("store"),
                at: Some(alpha_pin.clone()),
                input: challenge_path.clone(),
            },
        )
        .unwrap();
    let Reply::Challenge(challenge) = &reply else {
        panic!("expected challenge reply");
    };
    assert_eq!(challenge.status, ChallengeStatus::NotSearched);
    assert!(challenge.supporting.is_empty());
    write_json(
        &challenge_path,
        &ChallengeInput {
            claim: Fact {
                subject: "record".into(),
                field: "record.ghost".into(),
                value: "x".into(),
            },
            witnesses: Vec::new(),
        },
    );
    let err = read
        .dispatch(
            PROTOCOL_VERSION,
            Request::Challenge {
                root: alpha_dir.join("store"),
                at: Some(alpha_pin.clone()),
                input: challenge_path,
            },
        )
        .unwrap_err();
    assert!(matches!(err, HostError::Operation(_)), "{err:?}");
}

fn investigation_inputs(
    recipe: &Recipe,
    snapshot: &Snapshot,
    start_path: &Path,
    resume_path: &Path,
) {
    let rows: Vec<_> = snapshot.query(&Query::field("record.cost")).unwrap().rows;
    assert_eq!(rows.len(), 2);
    let mut config = InvestigationConfig::new(
        "What did the record cost?",
        recipe.clone(),
        Budget {
            searches: 2,
            fetches: 2,
            rounds: 1,
        },
    );
    config.acquisition_budget = AcquisitionBudget {
        searches: 0,
        fetches: 0,
    };
    config.scope = "run-1".into();
    config.release = ReleaseClass::PublicWeb;
    config.admitted_corpus = "admitted".into();
    config.search_limit = 3;
    config.hits_per_search = 1;
    let model = InvestigationModelInput {
        subquestions: vec![ProposedSubquestion {
            id: "sq-cost".into(),
            text: "Final cost?".into(),
            targets: vec![Query::field("record.cost")],
        }],
        drafts: vec![DraftClaim {
            id: "d-cost".into(),
            subquestion: "sq-cost".into(),
            fact: rows[0].fact.clone(),
            witnesses: vec![rows[0].cite.clone(), rows[1].cite.clone()],
        }],
    };
    let judge = InvestigationJudgeInput {
        identity: "recorded-judge".into(),
        decisions: rows
            .iter()
            .map(|row| JudgeDecision {
                draft: "d-cost".into(),
                witness: row.cite.clone(),
                support: SemanticSupport::Supported,
            })
            .collect(),
    };
    write_json(
        start_path,
        &InvestigationStart {
            config: config.clone(),
            model: model.clone(),
            judge: Some(judge.clone()),
        },
    );
    write_json(
        resume_path,
        &InvestigationResume {
            model,
            judge: Some(judge),
        },
    );
}

#[test]
fn investigation_resumes_and_renders_after_current_changes() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path();
    let root = cwd.join("local");
    let fields = default_fields();
    let records = [
        json!({"id":"doc-a","content":"Record A cost £10","url":"https://local.test/a"}),
        json!({"id":"doc-b","content":"Record B cost £10","url":"https://local.test/b"}),
    ];
    let (recipe, pin1) = build_root(&root, "local", &[], &fields, &records);
    let snapshot1 = Store::new(root.join("store")).open(&pin1).unwrap();
    let start_path = cwd.join("start.json");
    let resume_path = cwd.join("resume.json");
    investigation_inputs(&recipe, &snapshot1, &start_path, &resume_path);
    let write = writer(cwd);

    // Step once, leaving a durable paused checkpoint.
    let reply = write
        .dispatch(
            PROTOCOL_VERSION,
            Request::Investigate {
                roots: vec![root.join("store")],
                pins: vec![Some(pin1.clone())],
                run: cwd.join("run"),
                input: start_path.clone(),
                step: true,
            },
        )
        .unwrap();
    let Reply::Investigation(started) = &reply else {
        panic!("expected investigation reply");
    };
    assert!(!started.finished);
    assert!(started.paused);
    assert!(started.report.is_none());
    assert_eq!(started.pins, vec![pin1.clone()]);
    assert!(cwd.join("run/checkpoint.json").is_file());

    // Move CURRENT to a different revision. The saved pin still replays.
    let changed = [
        json!({"id":"doc-a","content":"Record A cost £99","url":"https://local.test/a"}),
        json!({"id":"doc-b","content":"Record B cost £99","url":"https://local.test/b"}),
    ];
    let changed_path = root.join("records2.jsonl");
    write_records(&changed_path, &changed);
    let docs = recipe.sources(&changed_path).unwrap();
    let pin2 = Store::new(root.join("store"))
        .build(&recipe, docs)
        .unwrap()
        .reference()
        .clone();
    assert_ne!(pin1, pin2);
    assert_eq!(Store::new(root.join("store")).head().unwrap(), pin2);

    // Omitting the original pin now refuses rather than replaying against CURRENT.
    let err = write
        .dispatch(
            PROTOCOL_VERSION,
            Request::ResumeInvestigation {
                roots: vec![root.join("store")],
                pins: Vec::new(),
                run: cwd.join("run"),
                input: resume_path.clone(),
                step: false,
            },
        )
        .unwrap_err();
    assert!(format!("{err:#}").contains("local source pins"), "{err:#}");

    let reply = write
        .dispatch(
            PROTOCOL_VERSION,
            Request::ResumeInvestigation {
                roots: vec![root.join("store")],
                pins: vec![Some(pin1.clone())],
                run: cwd.join("run"),
                input: resume_path.clone(),
                step: false,
            },
        )
        .unwrap();
    let Reply::Investigation(finished) = &reply else {
        panic!("expected investigation reply");
    };
    assert!(finished.finished);
    assert!(!finished.paused);
    assert_eq!(finished.pins, vec![pin1.clone()]);
    let report = finished.report.as_ref().expect("finished report");
    assert_eq!(report.parent.pins, vec![pin1.clone()]);
    assert_eq!(report.parent.claims.len(), 1);
    assert_eq!(
        report.parent.claims[0].claim.verdict,
        ceek_research::Verdict::Passed
    );
    assert_eq!(report.parent.judge.as_deref(), Some("recorded-judge"));

    let reply = write
        .dispatch(
            PROTOCOL_VERSION,
            Request::RenderInvestigation {
                roots: vec![root.join("store")],
                pins: vec![Some(pin1.clone())],
                run: cwd.join("run"),
            },
        )
        .unwrap();
    let Reply::Text(markdown) = &reply else {
        panic!("expected rendered text");
    };
    assert!(markdown.starts_with("# Audited investigation\n"));
    assert!(markdown.contains("## Question"));
    assert!(markdown.contains("What did the record cost\\?"));
    assert!(markdown.contains(&pin1.revision));
    assert!(markdown.contains("- Verdict: Passed"));
    assert!(markdown.contains("cost £10"));
    assert!(markdown.contains("local\\.test"));
    assert!(markdown.contains("Custody: Personal"));
    assert!(markdown.contains("## Citations"));
    // Rendering the same pin after CURRENT moved is deterministic.
    let again = write
        .dispatch(
            PROTOCOL_VERSION,
            Request::RenderInvestigation {
                roots: vec![root.join("store")],
                pins: vec![Some(pin1.clone())],
                run: cwd.join("run"),
            },
        )
        .unwrap();
    assert_eq!(reply, again);

    // Missing data refuses: rendering against CURRENT cannot find the old pin.
    let err = write
        .dispatch(
            PROTOCOL_VERSION,
            Request::RenderInvestigation {
                roots: vec![root.join("store")],
                pins: Vec::new(),
                run: cwd.join("run"),
            },
        )
        .unwrap_err();
    assert!(format!("{err:#}").contains("pins"), "{err:#}");

    // An unfinished run is refused by rendering, and cancellation prevents a
    // fresh investigation from touching disk.
    let paused_run = cwd.join("paused-run");
    write
        .dispatch(
            PROTOCOL_VERSION,
            Request::Investigate {
                roots: vec![root.join("store")],
                pins: vec![Some(pin1.clone())],
                run: paused_run.clone(),
                input: start_path.clone(),
                step: true,
            },
        )
        .unwrap();
    let err = write
        .dispatch(
            PROTOCOL_VERSION,
            Request::RenderInvestigation {
                roots: vec![root.join("store")],
                pins: vec![Some(pin1.clone())],
                run: paused_run,
            },
        )
        .unwrap_err();
    assert!(format!("{err:#}").contains("not finished"), "{err:#}");
    let cancelled = Cancellation::new();
    cancelled.cancel();
    let never = cwd.join("never-run");
    let err = write
        .dispatch_with_cancel(
            PROTOCOL_VERSION,
            Request::Investigate {
                roots: vec![root.join("store")],
                pins: vec![Some(pin1.clone())],
                run: never.clone(),
                input: start_path,
                step: false,
            },
            &cancelled,
        )
        .unwrap_err();
    assert!(matches!(err, HostError::Cancelled), "{err:?}");
    assert!(!never.exists());
}

#[test]
fn projections_have_stable_ids_and_revision_deltas() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path();
    let root = cwd.join("store-root");
    let fields = default_fields();
    let first = [
        json!({"id":"doc-a","content":"Record A cost £10","url":"https://example.test/a","author":"Ada","thread":"t1","date":"2026-01-01","edition":"A"}),
        json!({"id":"doc-b","content":"Record B cost £20","url":"https://example.test/b","author":"Grace","thread":"t2","date":"2026-01-02","edition":"A"}),
    ];
    let (recipe, pin1) = build_root(&root, "projected", &[], &fields, &first);
    let read = reader(cwd);

    let map1 = match read
        .dispatch(
            PROTOCOL_VERSION,
            Request::Map {
                root: root.join("store"),
                at: Some(pin1.clone()),
                since: None,
                group_by: Some("thread".into()),
                time_by: Some("date".into()),
            },
        )
        .unwrap()
    {
        Reply::Map(map) => map,
        _ => panic!("expected map"),
    };
    assert_eq!(map1.at, pin1);
    assert_eq!(
        map1.documents
            .iter()
            .map(|d| d.id.as_str())
            .collect::<Vec<_>>(),
        ["document:doc-a", "document:doc-b"]
    );
    assert_eq!(map1.documents[0].time.as_deref(), Some("2026-01-01"));
    assert_eq!(map1.documents[0].group.as_deref(), Some("t1"));
    assert_eq!(
        map1.groups
            .iter()
            .map(|g| g.id.as_str())
            .collect::<Vec<_>>(),
        ["group:thread:t1", "group:thread:t2"]
    );
    assert_eq!(map1.missing, 0);
    assert!(map1.delta.is_none());

    let explore1 = match read
        .dispatch(
            PROTOCOL_VERSION,
            Request::Explore {
                root: root.join("store"),
                at: Some(pin1.clone()),
                since: None,
                fields: BTreeMap::new(),
                contains: None,
                by: Some("author".into()),
                limit: 10,
            },
        )
        .unwrap()
    {
        Reply::Explore(explore) => explore,
        _ => panic!("expected explore"),
    };
    assert_eq!(explore1.at, pin1);
    assert_eq!(explore1.total, 2);
    assert_eq!(explore1.matched, 2);
    assert_eq!(
        explore1
            .groups
            .iter()
            .map(|g| g.id.as_str())
            .collect::<Vec<_>>(),
        ["group:author:Ada", "group:author:Grace"]
    );
    assert!(
        explore1
            .fields
            .iter()
            .any(|field| field.id == "field:author")
    );
    assert_eq!(
        explore1
            .documents
            .iter()
            .map(|d| d.id.as_str())
            .collect::<Vec<_>>(),
        ["document:doc-a", "document:doc-b"]
    );

    let claims1 = match read
        .dispatch(
            PROTOCOL_VERSION,
            Request::Claims {
                root: root.join("store"),
                at: Some(pin1.clone()),
                since: None,
            },
        )
        .unwrap()
    {
        Reply::Claims(claims) => claims,
        _ => panic!("expected claims"),
    };
    assert_eq!(claims1.at, pin1);
    assert_eq!(claims1.claims.len(), 2);
    assert!(
        claims1
            .claims
            .iter()
            .all(|claim| claim.id.starts_with("claim:"))
    );
    assert!(claims1.delta.is_none());

    // Change doc-a content/metadata and doc-b metadata only, and add doc-c.
    let second = [
        json!({"id":"doc-a","content":"Record A cost £15","url":"https://example.test/a","author":"Ada","thread":"t1","date":"2026-01-01","edition":"B"}),
        json!({"id":"doc-b","content":"Record B cost £20","url":"https://example.test/b","author":"Grace","thread":"t2","date":"2026-01-02","edition":"B"}),
        json!({"id":"doc-c","content":"Record C cost £30","url":"https://example.test/c","author":"Ada","thread":"t3","date":"2026-01-03","edition":"A"}),
    ];
    let records_path = root.join("records2.jsonl");
    write_records(&records_path, &second);
    let docs = recipe.sources(&records_path).unwrap();
    let pin2 = Store::new(root.join("store"))
        .build(&recipe, docs)
        .unwrap()
        .reference()
        .clone();
    assert_ne!(pin1, pin2);

    let map2 = match read
        .dispatch(
            PROTOCOL_VERSION,
            Request::Map {
                root: root.join("store"),
                at: Some(pin2.clone()),
                since: Some(pin1.clone()),
                group_by: Some("thread".into()),
                time_by: Some("date".into()),
            },
        )
        .unwrap()
    {
        Reply::Map(map) => map,
        _ => panic!("expected map"),
    };
    let delta = map2.delta.as_ref().expect("map delta");
    assert_eq!(delta.from, pin1);
    assert_eq!(delta.to, pin2);
    assert!(delta.added.contains(&"document:doc-c".into()), "{delta:?}");
    assert!(delta.added.contains(&"group:thread:t3".into()), "{delta:?}");
    assert!(
        delta.changed.contains(&"document:doc-a".into()),
        "{delta:?}"
    );
    assert!(delta.removed.is_empty(), "{delta:?}");

    let explore2 = match read
        .dispatch(
            PROTOCOL_VERSION,
            Request::Explore {
                root: root.join("store"),
                at: Some(pin2.clone()),
                since: Some(pin1.clone()),
                fields: BTreeMap::new(),
                contains: Some("cost".into()),
                by: Some("author".into()),
                limit: 10,
            },
        )
        .unwrap()
    {
        Reply::Explore(explore) => explore,
        _ => panic!("expected explore"),
    };
    assert_eq!(explore2.total, 3);
    assert_eq!(explore2.matched, 3);
    let delta = explore2.delta.as_ref().expect("explore delta");
    assert!(delta.added.contains(&"document:doc-c".into()), "{delta:?}");
    assert!(
        delta.changed.contains(&"document:doc-a".into()),
        "{delta:?}"
    );
    assert!(
        delta.changed.contains(&"document:doc-b".into()),
        "{delta:?}"
    );

    let claims2 = match read
        .dispatch(
            PROTOCOL_VERSION,
            Request::Claims {
                root: root.join("store"),
                at: Some(pin2.clone()),
                since: Some(pin1.clone()),
            },
        )
        .unwrap()
    {
        Reply::Claims(claims) => claims,
        _ => panic!("expected claims"),
    };
    let delta = claims2.delta.as_ref().expect("claim delta");
    let old_a = claims1
        .claims
        .iter()
        .find(|claim| claim.citation.document == "doc-a")
        .unwrap();
    let new_a = claims2
        .claims
        .iter()
        .find(|claim| claim.citation.document == "doc-a")
        .unwrap();
    assert_ne!(old_a.id, new_a.id);
    assert!(delta.removed.contains(&old_a.id), "{delta:?}");
    assert!(delta.added.contains(&new_a.id), "{delta:?}");
    let old_b = claims1
        .claims
        .iter()
        .find(|claim| claim.citation.document == "doc-b")
        .unwrap();
    let new_b = claims2
        .claims
        .iter()
        .find(|claim| claim.citation.document == "doc-b")
        .unwrap();
    assert_eq!(old_b.id, new_b.id);
    assert!(delta.changed.contains(&new_b.id), "{delta:?}");
    let new_c = claims2
        .claims
        .iter()
        .find(|claim| claim.citation.document == "doc-c")
        .unwrap();
    assert!(delta.added.contains(&new_c.id), "{delta:?}");

    // Missing pins and invalid filters refuse instead of becoming empty deltas.
    let bogus = CorpusRef {
        revision: "f".repeat(64),
        ..pin1.clone()
    };
    let err = read
        .dispatch(
            PROTOCOL_VERSION,
            Request::Map {
                root: root.join("store"),
                at: Some(pin2.clone()),
                since: Some(bogus.clone()),
                group_by: None,
                time_by: None,
            },
        )
        .unwrap_err();
    assert!(matches!(err, HostError::Operation(_)), "{err:?}");
    let err = read
        .dispatch(
            PROTOCOL_VERSION,
            Request::Claims {
                root: root.join("store"),
                at: Some(bogus),
                since: None,
            },
        )
        .unwrap_err();
    assert!(matches!(err, HostError::Operation(_)), "{err:?}");
    let err = read
        .dispatch(
            PROTOCOL_VERSION,
            Request::Explore {
                root: root.join("store"),
                at: Some(pin2),
                since: None,
                fields: BTreeMap::new(),
                contains: None,
                by: None,
                limit: 0,
            },
        )
        .unwrap_err();
    assert!(matches!(err, HostError::Operation(_)), "{err:?}");
}

/// rewrite/audits/clients.md B2: the operating system follows a symlink
/// before a later `..`, so path authorization must too. `allowed/link` points
/// to `outside/deep`, and `allowed/link/../secret-root` opens
/// `outside/secret-root`.
#[cfg(unix)]
#[test]
fn parent_after_a_symlink_cannot_leave_an_allowed_root() {
    let temp = tempfile::tempdir().unwrap();
    let base = temp.path().canonicalize().unwrap();
    let allowed = base.join("allowed");
    let outside = base.join("outside");
    fs::create_dir_all(allowed.join("sub")).unwrap();
    fs::create_dir_all(outside.join("deep")).unwrap();
    let record =
        [json!({"id":"doc-a","content":"Record A cost £10","url":"https://example.test/a"})];
    build_root(
        &outside.join("secret-root"),
        "secret",
        &[],
        &default_fields(),
        &record,
    );
    let (_, inside_pin) = build_root(
        &allowed.join("inside-root"),
        "inside",
        &[],
        &default_fields(),
        &record,
    );
    std::os::unix::fs::symlink(outside.join("deep"), allowed.join("link")).unwrap();
    std::os::unix::fs::symlink(allowed.join("inside-root"), allowed.join("alias")).unwrap();
    let read = reader(&allowed);
    let progress = |root: PathBuf| read.dispatch(PROTOCOL_VERSION, Request::Progress { root });

    for escape in [
        outside.join("secret-root").join("store"),
        allowed.join("link/../secret-root/store"),
        allowed.join("link/../secret-root/./store"),
        allowed.join("sub/../link/../secret-root/store"),
    ] {
        let denied = progress(escape.clone()).unwrap_err();
        assert!(
            matches!(denied, HostError::PathDenied { .. }),
            "{escape:?}: {denied:?}"
        );
    }
    // Positive controls: a lexical `..` that stays inside, and a symlink whose
    // target is inside, are still authorized and reach the held corpus.
    for inside in [
        allowed.join("sub/../inside-root/store"),
        allowed.join("alias/store"),
        allowed.join("link/../../allowed/inside-root/store"),
    ] {
        let reply = progress(inside.clone()).unwrap_or_else(|e| panic!("{inside:?}: {e:?}"));
        assert!(
            serde_json::to_string(&reply)
                .unwrap()
                .contains(&inside_pin.revision),
            "{inside:?}"
        );
    }
}

/// rewrite/audits/clients.md B2a: a writer creates its target, so a missing
/// component checked lexically becomes real before the later `..` and symlink
/// resolve. `allowed/new/../link/../escaped-root` (new missing, link ->
/// outside/deep) would create `outside/escaped-root`, so it must be refused
/// before anything is created.
#[cfg(unix)]
#[test]
fn parent_after_a_missing_component_cannot_leave_an_allowed_root() {
    let temp = tempfile::tempdir().unwrap();
    let base = temp.path().canonicalize().unwrap();
    let allowed = base.join("allowed");
    let outside = base.join("outside");
    fs::create_dir_all(&allowed).unwrap();
    fs::create_dir_all(outside.join("deep")).unwrap();
    std::os::unix::fs::symlink(outside.join("deep"), allowed.join("link")).unwrap();
    let recipe = allowed.join("recipe.json");
    write_recipe(&recipe, "missing", &[], &default_fields());
    let source = allowed.join("records.jsonl");
    write_records(
        &source,
        &[json!({"id":"doc-a","content":"Record A cost £10","url":"https://example.test/a"})],
    );
    let host = writer(&allowed);
    let build = |root: PathBuf| {
        host.dispatch(
            PROTOCOL_VERSION,
            Request::Build {
                root,
                recipe: recipe.clone(),
                source: source.clone(),
                metadata: None,
                refresh: false,
                reader_model: None,
                local_reader_port: None,
            },
        )
    };

    for escape in [
        outside.join("escaped-root"),
        allowed.join("new/../link/../escaped-root"),
        allowed.join("new/./../link/../escaped-root"),
    ] {
        let denied = build(escape.clone()).unwrap_err();
        assert!(
            matches!(denied, HostError::PathDenied { .. }),
            "{escape:?}: {denied:?}"
        );
    }
    assert!(!outside.join("escaped-root").exists());
    assert!(!allowed.join("new").exists());
    // Positive control: missing components with no `..` are still created
    // inside the allowed root.
    let fresh = allowed.join("fresh/root");
    let reply = build(fresh.clone()).unwrap_or_else(|e| panic!("{fresh:?}: {e:?}"));
    assert!(matches!(reply, Reply::CorpusRef(_)), "{reply:?}");
    assert!(fresh.exists(), "{fresh:?}");
}

/// rewrite/audits/clients.md B1: a document that only moves off a limited
/// explore page is still held, so the revision delta must not list it as
/// removed, and the projection must say how many groups the page cut off.
#[test]
fn explore_delta_over_a_limited_page_keeps_held_documents() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path();
    let root = cwd.join("store-root");
    let record = |n: usize| {
        json!({
            "id": format!("doc-{n:02}"),
            "content": format!("Record {n} cost £{n}"),
            "url": format!("https://example.test/{n}"),
            "bucket": format!("bucket-doc-{n:02}"),
        })
    };
    let first: Vec<Value> = (1..=12).map(record).collect();
    let (recipe, pin1) = build_root(&root, "paged", &[], &default_fields(), &first);
    let second: Vec<Value> = (0..=12).map(record).collect();
    let records_path = root.join("records2.jsonl");
    write_records(&records_path, &second);
    let docs = recipe.sources(&records_path).unwrap();
    let pin2 = Store::new(root.join("store"))
        .build(&recipe, docs)
        .unwrap()
        .reference()
        .clone();

    let explore = |at: &CorpusRef, since: Option<CorpusRef>| match reader(cwd)
        .dispatch(
            PROTOCOL_VERSION,
            Request::Explore {
                root: root.join("store"),
                at: Some(at.clone()),
                since,
                fields: BTreeMap::new(),
                contains: None,
                by: Some("bucket".into()),
                limit: 10,
            },
        )
        .unwrap()
    {
        Reply::Explore(explore) => explore,
        _ => panic!("expected explore"),
    };
    let before = explore(&pin1, None);
    assert_eq!(before.groups.len(), 10);
    assert_eq!(before.total_groups, 12);
    let after = explore(&pin2, Some(pin1.clone()));
    assert_eq!((after.matched, after.documents.len()), (13, 10));
    assert_eq!((after.groups.len(), after.total_groups), (10, 13));
    assert_eq!(after.documents[0].document, "doc-00");
    let delta = after.delta.as_ref().expect("explore delta");
    assert!(delta.removed.is_empty(), "{delta:?}");
    assert!(delta.added.contains(&"document:doc-00".into()), "{delta:?}");
    assert!(
        delta.added.contains(&"group:bucket:bucket-doc-00".into()),
        "{delta:?}"
    );
    assert!(
        !delta.changed.contains(&"document:doc-10".into()),
        "{delta:?}"
    );
}

#[test]
fn typed_request_examples_cover_every_new_operation() {
    let examples = client_request_examples();
    let expected = [
        Operation::Questions,
        Operation::Survey,
        Operation::Investigate,
        Operation::ResumeInvestigation,
        Operation::Consult,
        Operation::CitationChain,
        Operation::Challenge,
        Operation::RenderInvestigation,
        Operation::Map,
        Operation::Explore,
        Operation::Claims,
    ];
    let mut seen = std::collections::BTreeSet::new();
    for (description, envelope) in &examples {
        assert!(!description.is_empty());
        assert_eq!(envelope.version, PROTOCOL_VERSION);
        let operation = envelope.request.operation();
        seen.insert(operation);
        assert!(!envelope.request.paths().is_empty(), "{description}");
        let value = serde_json::to_value(envelope).unwrap();
        let roundtrip: Envelope = serde_json::from_value(value).unwrap();
        assert_eq!(&roundtrip, envelope);
    }
    assert_eq!(seen, expected.into_iter().collect());
}

// Keep explicit type anchors so the test compiles against the documented reply
// projections even if a future refactor renames an internal helper.
#[allow(dead_code)]
fn _type_anchors(
    _: MapProjection,
    _: ExploreProjection,
    _: ClaimProjection,
    _: RevisionDelta,
    _: ExactSelector,
) {
}
