//! Multi-corpus estate surveys, parent-bound child budgets and offline follow-ups.
use ceek_corpus::{Recipe, Snapshot, Store};
use ceek_research::{Acquisition, Budget, ChildPlan, Estate, Parent, Plan, ResearchPort, Verdict};
use corpus_protocol::{
    Answer, Citation, CorpusRef, Fact, Passage, Query, Read, Refusal, Row, SemanticSupport,
};
use serde_json::json;
use std::cell::Cell;
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::tempdir;

struct Port<'a>(&'a Snapshot);
impl Read for Port<'_> {
    fn reference(&self) -> &CorpusRef {
        self.0.reference()
    }
    fn query(&self, q: &Query) -> Result<Answer, Refusal> {
        self.0.query(q)
    }
    fn reopen(&self, pin: &Citation) -> Result<Passage, Refusal> {
        self.0.reopen(pin)
    }
}
impl ResearchPort for Port<'_> {
    fn support(&self, claim: &Fact, passage: &Passage) -> SemanticSupport {
        ceek_evidence::support(passage, claim)
    }
}

struct MissingPort {
    at: CorpusRef,
}
impl Read for MissingPort {
    fn reference(&self) -> &CorpusRef {
        &self.at
    }
    fn query(&self, _: &Query) -> Result<Answer, Refusal> {
        Err(Refusal::Invalid("corpus not held".into()))
    }
    fn reopen(&self, _: &Citation) -> Result<Passage, Refusal> {
        Err(Refusal::Invalid("corpus not held".into()))
    }
}
impl ResearchPort for MissingPort {
    fn support(&self, _: &Fact, _: &Passage) -> SemanticSupport {
        SemanticSupport::Unassessed
    }
}

struct Switch<'a> {
    a: &'a Snapshot,
    b: &'a Snapshot,
    switched: Cell<bool>,
}
impl<'a> Switch<'a> {
    fn new(a: &'a Snapshot, b: &'a Snapshot) -> Self {
        Self {
            a,
            b,
            switched: Cell::new(false),
        }
    }
    fn current(&self) -> &Snapshot {
        if self.switched.get() { self.b } else { self.a }
    }
    fn switch(&self) {
        self.switched.set(true);
    }
}
impl Read for Switch<'_> {
    fn reference(&self) -> &CorpusRef {
        self.current().reference()
    }
    fn query(&self, q: &Query) -> Result<Answer, Refusal> {
        self.current().query(q)
    }
    fn reopen(&self, pin: &Citation) -> Result<Passage, Refusal> {
        self.current().reopen(pin)
    }
}
impl ResearchPort for Switch<'_> {
    fn support(&self, claim: &Fact, passage: &Passage) -> SemanticSupport {
        ceek_evidence::support(passage, claim)
    }
}

fn build_corpus(dir: &Path, corpus: &str, records: &[(&str, &str, &str)]) -> Snapshot {
    fs::create_dir_all(dir).unwrap();
    let recipe_path = dir.join("recipe.json");
    fs::write(
        &recipe_path,
        serde_json::to_vec(&json!({
            "corpus": corpus,
            "scope": format!("Synthetic records for {corpus}"),
            "custody": "Personal",
            "split_headings": false,
            "ontology": { "fields": { "record.cost": "One" } },
            "rules": [{
                "field": "record.cost",
                "pattern": "cost (?<value>£[0-9]+)",
                "subject": "record"
            }]
        }))
        .unwrap(),
    )
    .unwrap();
    let records_path = dir.join("records.jsonl");
    let mut body = String::new();
    for (id, content, url) in records {
        let line = json!({ "id": id, "content": content, "url": url });
        body.push_str(&serde_json::to_string(&line).unwrap());
        body.push('\n');
    }
    fs::write(&records_path, body).unwrap();
    let recipe = Recipe::load(&recipe_path).unwrap();
    let docs = recipe.sources(&records_path).unwrap();
    let store = Store::new(dir.join("store"));
    store.build(&recipe, docs).unwrap()
}

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(name)
}

fn child_plan(question: &str, searches: usize, fetches: usize, rounds: usize) -> Plan {
    Plan {
        question: question.into(),
        targets: vec![Query::field("record.cost")],
        searches,
        fetches,
        rounds,
    }
}

struct CountingAcquisition {
    calls: usize,
    gaps: Vec<String>,
}
impl Acquisition for CountingAcquisition {
    fn acquire(&mut self, _child: &ChildPlan, gaps: &[String]) -> Result<Vec<Row>, Refusal> {
        self.calls += 1;
        self.gaps = gaps.to_vec();
        Ok(Vec::new())
    }
}

#[test]
fn two_corpora_survey_and_route_reopens() {
    let temp = tempdir().unwrap();
    let alpha = build_corpus(
        &temp.path().join("alpha"),
        "alpha",
        &[(
            "a1",
            "Record alpha cost £10",
            "https://example.test/alpha/a1",
        )],
    );
    let beta = build_corpus(
        &temp.path().join("beta"),
        "beta",
        &[("b1", "Record beta cost £10", "https://example.test/beta/b1")],
    );
    let pa = Port(&alpha);
    let pb = Port(&beta);
    let estate = Estate::new(vec![&pa, &pb]).unwrap();
    assert_eq!(
        estate.pins(),
        vec![alpha.reference().clone(), beta.reference().clone()]
    );
    let survey = estate.survey(&Query::field("record.cost"));
    assert!(survey.failures().is_empty());
    assert_eq!(survey.corpora.len(), 2);
    assert_eq!(survey.corpora[0].corpus, "alpha");
    assert_eq!(survey.corpora[1].corpus, "beta");
    let rows = survey.rows();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].cite.at, *alpha.reference());
    assert_eq!(rows[1].cite.at, *beta.reference());
    assert_eq!(rows[0].fact.value, "£10");
    assert_eq!(rows[1].fact.value, "£10");

    let opened_a = estate.reopen(&rows[0].cite).unwrap();
    assert_eq!(opened_a.origin, "https://example.test/alpha/a1");
    let opened_b = estate.reopen(&rows[1].cite).unwrap();
    assert_eq!(opened_b.origin, "https://example.test/beta/b1");

    let claims = estate.claims(&rows).unwrap();
    assert_eq!(claims.len(), 1);
    assert_eq!(claims[0].verdict, Verdict::Passed);
    assert_eq!(claims[0].witnesses.len(), 2);
    assert_eq!(claims[0].row.fact.value, "£10");
}

#[test]
fn duplicated_witness_never_credits_corroboration() {
    let temp = tempdir().unwrap();
    let cases = [
        (
            "copied-both",
            ("x", "Record cost £10", "https://example.test/shared"),
            ("x", "Record cost £10", "https://example.test/shared"),
        ),
        (
            "shared-origin",
            ("x", "Record cost £10", "https://example.test/shared"),
            (
                "y",
                "Another record cost £10",
                "https://example.test/shared",
            ),
        ),
        (
            "copied-text",
            ("x", "Record cost £10", "https://example.test/left"),
            ("y", "Record cost £10", "https://example.test/right"),
        ),
    ];
    for (label, left, right) in cases {
        let a_name = format!("{label}-a");
        let b_name = format!("{label}-b");
        let a = build_corpus(&temp.path().join(&a_name), &a_name, &[left]);
        let b = build_corpus(&temp.path().join(&b_name), &b_name, &[right]);
        let pa = Port(&a);
        let pb = Port(&b);
        let estate = Estate::new(vec![&pa, &pb]).unwrap();
        let rows = estate.survey(&Query::field("record.cost")).rows();
        assert_eq!(rows.len(), 2, "{label}");
        let claims = estate.claims(&rows).unwrap();
        assert_eq!(claims.len(), 1, "{label}");
        assert_eq!(claims[0].verdict, Verdict::CouldNotJudge, "{label}");
        assert_eq!(claims[0].witnesses.len(), 1, "{label}");
        assert_eq!(
            claims[0].reason, "insufficient independent support",
            "{label}"
        );
    }
}

#[test]
fn missing_corpus_and_per_corpus_failures_are_retained() {
    let temp = tempdir().unwrap();
    let alpha = build_corpus(
        &temp.path().join("alpha"),
        "alpha",
        &[("a1", "Record alpha cost £10", "https://example.test/a")],
    );
    let pa = Port(&alpha);
    let missing = MissingPort {
        at: CorpusRef {
            version: 1,
            corpus: "missing".into(),
            revision: "rev-missing".into(),
        },
    };
    let estate = Estate::new(vec![&pa, &missing]).unwrap();
    let survey = estate.survey_corpora(
        &[
            "alpha".to_string(),
            "missing".to_string(),
            "absent".to_string(),
        ],
        &Query::field("record.cost"),
    );
    assert_eq!(survey.corpora.len(), 3);
    assert_eq!(survey.corpora[0].corpus, "alpha");
    assert!(survey.corpora[0].answer.is_some());
    assert!(survey.corpora[0].failure.is_none());
    assert_eq!(survey.corpora[1].corpus, "missing");
    assert_eq!(survey.corpora[1].pin.as_ref().unwrap().corpus, "missing");
    assert!(survey.corpora[1].answer.is_none());
    assert!(
        survey.corpora[1]
            .failure
            .as_deref()
            .unwrap()
            .contains("corpus not held")
    );
    assert_eq!(survey.corpora[2].corpus, "absent");
    assert!(survey.corpora[2].pin.is_none());
    assert_eq!(
        survey.corpora[2].failure.as_deref(),
        Some("corpus not composed")
    );
    assert_eq!(survey.rows().len(), 1);
    let failures = survey.failures();
    assert_eq!(failures.len(), 2);
    assert_eq!(failures[0].0, "missing");
    assert_eq!(failures[1].0, "absent");
}

#[test]
fn changed_pin_is_refused_and_named_by_survey() {
    let temp = tempdir().unwrap();
    let a = build_corpus(
        &temp.path().join("a"),
        "alpha",
        &[("a1", "Record alpha cost £10", "https://example.test/a")],
    );
    let b = build_corpus(
        &temp.path().join("b"),
        "alpha",
        &[("a1", "Record alpha cost £20", "https://example.test/a")],
    );
    assert_ne!(a.reference(), b.reference());
    let switch = Switch::new(&a, &b);
    let estate = Estate::new(vec![&switch]).unwrap();
    let survey = estate.survey(&Query::field("record.cost"));
    let rows = survey.rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].fact.value, "£10");
    assert_eq!(rows[0].cite.at, *a.reference());
    estate.reopen(&rows[0].cite).unwrap();

    switch.switch();
    assert!(matches!(
        estate.reopen(&rows[0].cite),
        Err(Refusal::Snapshot)
    ));
    let after = estate.survey(&Query::field("record.cost"));
    assert!(after.rows().is_empty());
    assert_eq!(
        after.corpora[0].failure.as_deref(),
        Some("snapshot mismatch")
    );
    assert_eq!(after.corpora[0].pin.as_ref(), Some(a.reference()));

    // A citation pinned to the moved revision is refused, not silently routed.
    let moved = b.query(&Query::field("record.cost")).unwrap();
    assert!(matches!(
        estate.reopen(&moved.rows[0].cite),
        Err(Refusal::Snapshot)
    ));

    let pa = Port(&a);
    let pb = Port(&b);
    assert!(matches!(
        Estate::new(vec![&pa, &pb]),
        Err(Refusal::Invalid(_))
    ));
}

#[test]
fn shared_budget_is_tied_to_parent_and_exhausts() {
    let temp = tempdir().unwrap();
    let alpha = build_corpus(
        &temp.path().join("alpha"),
        "alpha",
        &[("a1", "Record alpha cost £10", "https://example.test/a")],
    );
    let pa = Port(&alpha);
    let estate = Estate::new(vec![&pa]).unwrap();
    let mut parent = Parent::new(
        &estate,
        "parent question",
        Budget {
            searches: 3,
            fetches: 4,
            rounds: 2,
        },
    )
    .unwrap();
    assert_eq!(parent.pins, estate.pins());

    let first = parent.child(child_plan("child one", 2, 2, 1)).unwrap();
    assert_eq!(first.parent, "parent question");
    assert_eq!(first.pins, estate.pins());
    assert!(parent.owns(&first));
    assert_eq!(
        parent.budget,
        Budget {
            searches: 1,
            fetches: 2,
            rounds: 1
        }
    );

    let before = parent.clone();
    let error = parent.child(child_plan("too wide", 2, 1, 1)).unwrap_err();
    assert!(matches!(error, Refusal::Invalid(_)));
    assert!(error.to_string().contains("search budget"), "{error}");
    assert_eq!(parent, before);
    let error = parent
        .child(child_plan("too many fetches", 1, 3, 1))
        .unwrap_err();
    assert!(error.to_string().contains("fetch budget"), "{error}");
    assert_eq!(parent, before);
    let error = parent
        .child(child_plan("too many rounds", 1, 1, 2))
        .unwrap_err();
    assert!(error.to_string().contains("round budget"), "{error}");
    assert_eq!(parent, before);

    let second = parent.child(child_plan("child two", 1, 2, 1)).unwrap();
    assert!(parent.owns(&second));
    assert_eq!(
        parent.budget,
        Budget {
            searches: 0,
            fetches: 0,
            rounds: 0
        }
    );
    let error = parent
        .child(child_plan("child three", 1, 1, 1))
        .unwrap_err();
    assert!(error.to_string().contains("search budget"), "{error}");
    assert_eq!(
        parent.budget,
        Budget {
            searches: 0,
            fetches: 0,
            rounds: 0
        }
    );

    let other = Parent::new(
        &estate,
        "other parent",
        Budget {
            searches: 1,
            fetches: 1,
            rounds: 1,
        },
    )
    .unwrap();
    assert!(!other.owns(&first));
}

#[test]
fn follow_up_with_zero_network_requests_when_reuse_suffices() {
    let temp = tempdir().unwrap();
    let store = Store::new(temp.path().join("original"));
    let path = fixture("falkirk");
    let recipe = Recipe::load(&path.join("recipe.json")).unwrap();
    let docs = recipe.sources(&path.join("source")).unwrap();
    let snapshot = store.build(&recipe, docs).unwrap();
    let plan: Plan = serde_json::from_slice(&fs::read(path.join("first.json")).unwrap()).unwrap();
    let run_dir = temp.path().join("run");
    let first = ceek::start(&snapshot, &run_dir, plan, false).unwrap();
    assert!(first.finished);
    let saved_store = Store::new(temp.path().join("saved"));
    let saved = ceek::reuse(&store, &run_dir, &saved_store).unwrap();
    fs::rename(temp.path().join("original"), temp.path().join("offline")).unwrap();

    let port = Port(&saved);
    let estate = Estate::new(vec![&port]).unwrap();
    let mut parent = Parent::new(
        &estate,
        "What were the follow-up facts?",
        Budget {
            searches: 8,
            fetches: 8,
            rounds: 2,
        },
    )
    .unwrap();
    let followup = Plan {
        question: "What were the follow-up facts?".into(),
        targets: vec![
            Query::field("tram.cost"),
            Query::field("tram.passengers"),
            Query::field("tram.engineer"),
            Query::field("tram.electric"),
        ],
        searches: 4,
        fetches: 4,
        rounds: 1,
    };
    let mut acquisition = CountingAcquisition {
        calls: 0,
        gaps: Vec::new(),
    };
    let outcome = estate
        .follow_up(&mut parent, followup.clone(), &mut acquisition)
        .unwrap();
    assert!(!outcome.acquisition_requested);
    assert_eq!(acquisition.calls, 0);
    assert!(acquisition.gaps.is_empty());
    assert!(outcome.gaps.is_empty(), "{:?}", outcome.gaps);
    assert_eq!(outcome.child.parent, "What were the follow-up facts?");
    assert_eq!(outcome.child.pins, estate.pins());
    assert!(parent.owns(&outcome.child));
    assert_eq!(outcome.child.plan, followup);
    assert_eq!(outcome.surveys.len(), 4);
    assert_eq!(
        parent.budget,
        Budget {
            searches: 4,
            fetches: 4,
            rounds: 1
        }
    );
    let rows: Vec<Row> = outcome.surveys.iter().flat_map(|s| s.rows()).collect();
    assert_eq!(rows.len(), 4);
    let values: Vec<&str> = rows.iter().map(|r| r.fact.value.as_str()).collect();
    assert!(values.contains(&"£223,400"));
    assert!(values.contains(&"2,314,807"));
    assert!(values.contains(&"Amelia Voss"));
    assert!(values.contains(&"£88,500"));
    let claims = estate.claims(&rows).unwrap();
    assert_eq!(claims.len(), 4);
    assert!(claims.iter().all(|c| c.verdict == Verdict::CouldNotJudge));
    for row in &rows {
        estate.reopen(&row.cite).unwrap();
    }

    // A target missing from the local estate does reach the acquisition hook.
    let mut parent = Parent::new(
        &estate,
        "Second parent",
        Budget {
            searches: 1,
            fetches: 1,
            rounds: 1,
        },
    )
    .unwrap();
    let missing = Plan {
        question: "What did the wrong subject contract cost?".into(),
        targets: vec![Query {
            field: "tram.contract".into(),
            subject: Some("Wrong subject".into()),
            value: None,
        }],
        searches: 1,
        fetches: 1,
        rounds: 1,
    };
    let mut acquisition = CountingAcquisition {
        calls: 0,
        gaps: Vec::new(),
    };
    let outcome = estate
        .follow_up(&mut parent, missing, &mut acquisition)
        .unwrap();
    assert!(outcome.acquisition_requested);
    assert_eq!(acquisition.calls, 1);
    assert!(!acquisition.gaps.is_empty());
    assert_eq!(outcome.surveys.len(), 1);
    assert!(outcome.gaps.iter().any(|gap| gap.contains("tram.contract")));
    assert_eq!(
        parent.budget,
        Budget {
            searches: 0,
            fetches: 0,
            rounds: 0
        }
    );
}

#[test]
fn follow_up_gaps_name_each_target_constraint() {
    let temp = tempdir().unwrap();
    let path = fixture("falkirk");
    let recipe = Recipe::load(&path.join("recipe.json")).unwrap();
    let docs = recipe.sources(&path.join("source")).unwrap();
    let snapshot = Store::new(temp.path().join("store"))
        .build(&recipe, docs)
        .unwrap();
    let port = Port(&snapshot);
    let estate = Estate::new(vec![&port]).unwrap();
    let mut parent = Parent::new(
        &estate,
        "Which constrained facts are missing?",
        Budget {
            searches: 3,
            fetches: 3,
            rounds: 1,
        },
    )
    .unwrap();
    let plan = Plan {
        question: "Which constrained facts are missing?".into(),
        targets: vec![
            Query {
                subject: Some("Wrong subject".into()),
                ..Query::field("tram.cost")
            },
            Query {
                value: Some("£999".into()),
                ..Query::field("tram.cost")
            },
            Query::field("tram.contract"),
        ],
        searches: 2,
        fetches: 3,
        rounds: 1,
    };
    let mut acquisition = CountingAcquisition {
        calls: 0,
        gaps: Vec::new(),
    };
    let outcome = estate
        .follow_up(&mut parent, plan, &mut acquisition)
        .unwrap();
    // Two targets on one field stay distinct, in the outcome and in what
    // acquisition receives.
    let expected = [
        "tram.cost subject \"Wrong subject\": SearchedNotFound, 0 unread",
        "tram.cost value \"£999\": SearchedNotFound, 0 unread",
        "tram.contract: search budget exhausted",
    ];
    assert_eq!(outcome.gaps, expected);
    assert_eq!(acquisition.gaps, expected);
}
