//! Next-action planning from evidence gaps, with replay and interruption.
use ceek_corpus::{Recipe, Snapshot, Store};
use ceek_research::{
    Budget, CommittedSearch, NextAction, Plan, ResearchPort, Run, StopReason, next_action,
};
use corpus_protocol::{
    Answer, Citation, CorpusRef, Fact, Passage, Query, Read, Refusal, SemanticSupport, Status,
};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{fs, path::PathBuf};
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

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(name)
}

fn falkirk() -> (tempfile::TempDir, Store, Snapshot) {
    let temp = tempdir().unwrap();
    let store = Store::new(temp.path());
    let path = fixture("falkirk");
    let recipe = Recipe::load(&path.join("recipe.json")).unwrap();
    let docs = recipe.sources(&path.join("source")).unwrap();
    let snapshot = store.build(&recipe, docs).unwrap();
    (temp, store, snapshot)
}

fn constrained_plan() -> Plan {
    Plan {
        question: "What did construction cost?".into(),
        targets: vec![
            Query {
                field: "tram.cost".into(),
                subject: Some("Wrong subject".into()),
                value: None,
            },
            Query::field("tram.contract"),
            Query::field("tram.passengers"),
            Query::field("tram.incline"),
            Query::field("tram.conversion"),
        ],
        searches: 12,
        fetches: 12,
        rounds: 3,
    }
}

fn synthetic() -> (tempfile::TempDir, Snapshot) {
    let temp = tempdir().unwrap();
    let root = temp.path();
    let recipe_path = root.join("recipe.json");
    fs::write(
        &recipe_path,
        serde_json::to_vec(&json!({
            "corpus": "gaps-synthetic",
            "scope": "Synthetic records for gap planning",
            "custody": "Personal",
            "split_headings": false,
            "ontology": { "fields": {
                "record.cost": "Many",
                "record.absent": "One"
            } },
            "rules": [{
                "field": "record.cost",
                "pattern": "cost (?<value>£[0-9]+)",
                "subject": "record"
            }, {
                "field": "record.absent",
                "pattern": "absent (?<value>[A-Za-z]+)",
                "subject": "record"
            }]
        }))
        .unwrap(),
    )
    .unwrap();
    let records = root.join("records.jsonl");
    let mut body = String::new();
    for (id, value) in [("doc-a", "£10"), ("doc-b", "£20"), ("doc-c", "£30")] {
        let line = json!({
            "id": id,
            "content": format!("Record {id} cost {value}"),
            "url": format!("https://example.test/{id}.md")
        });
        body.push_str(&serde_json::to_string(&line).unwrap());
        body.push('\n');
    }
    fs::write(&records, body).unwrap();
    let recipe = Recipe::load(&recipe_path).unwrap();
    let docs = recipe.sources(&records).unwrap();
    let store = Store::new(root.join("store"));
    let snapshot = store.build(&recipe, docs).unwrap();
    (temp, snapshot)
}

#[test]
fn second_round_follow_up_is_derived_from_a_miss() {
    let (_temp, store, snapshot) = falkirk();
    let port = Port(&snapshot);
    let plan = constrained_plan();
    let dir = tempdir().unwrap();
    let run_dir = dir.path().join("run");
    let paused = ceek::start(&snapshot, &run_dir, plan.clone(), true).unwrap();
    assert_eq!(paused.rounds.len(), 1);
    assert!(!paused.finished);
    assert_eq!(paused.spent(), (5, 2));
    assert!(paused.rounds[0].followups.is_empty());
    let trigger = paused.gaps[0].clone();
    assert_eq!(trigger, "tram.cost: SearchedNotFound, 0 unread");
    assert_eq!(
        paused.rounds[0].searches[0].status,
        Status::SearchedNotFound
    );
    paused.verify(&port, &plan).unwrap();

    let finished = ceek::resume(&store, &run_dir, Some(&plan)).unwrap();
    assert!(finished.finished);
    assert_eq!(finished.rounds.len(), 3);
    assert_eq!(finished.spent(), (6, 5));
    let followups: Vec<_> = finished
        .rounds
        .iter()
        .flat_map(|round| &round.followups)
        .collect();
    assert_eq!(followups.len(), 1);
    let followup = followups[0];
    assert_eq!(followup.trigger, trigger);
    assert_eq!(followup.order, 1);
    assert_eq!(followup.limit, 7);
    assert_eq!(followup.query, Query::field("tram.cost"));
    assert_eq!(followup.result.status, Status::Stated);
    assert_eq!(followup.result.at, *snapshot.reference());
    assert_eq!(followup.result.rows.len(), 1);
    assert_eq!(followup.result.rows[0].fact.value, "£223,400");
    let cost = finished
        .claims
        .iter()
        .find(|claim| claim.row.fact.field == "tram.cost")
        .unwrap();
    assert_eq!(cost.row.fact.value, "£223,400");
    assert_eq!(cost.witnesses, vec![followup.result.rows[0].cite.clone()]);
    // The broader rows answer `tram.cost`, not the constrained target, so the
    // target's own miss stays a gap that names its subject and the follow-up.
    let constrained: Vec<_> = finished
        .gaps
        .iter()
        .filter(|gap| gap.contains("tram.cost"))
        .collect();
    assert_eq!(
        constrained,
        [
            "tram.cost subject \"Wrong subject\": SearchedNotFound, 0 unread; \
             broadened tram.cost returned 1 row(s)"
        ]
    );
    assert!(finished.rounds[2].followups.is_empty());
    assert_eq!(finished.rounds[1].followups[0], *followup);

    let before = finished.clone();
    finished.verify(&port, &plan).unwrap();
    assert_eq!(finished, before);

    // A value constraint that misses keeps its gap the same way.
    let mut valued = constrained_plan();
    valued.targets[0] = Query {
        field: "tram.cost".into(),
        subject: None,
        value: Some("£999".into()),
    };
    let dir = tempdir().unwrap();
    let run = ceek::start(&snapshot, &dir.path().join("run"), valued.clone(), false).unwrap();
    assert!(run.finished);
    assert!(run.gaps.iter().any(|gap| gap
        == "tram.cost value \"£999\": SearchedNotFound, 0 unread; \
            broadened tram.cost returned 1 row(s)"));
    run.verify(&port, &valued).unwrap();
}

#[test]
fn stops_without_progress_and_does_not_invent_a_query() {
    let (_temp, snapshot) = synthetic();
    let port = Port(&snapshot);
    let plan = Plan {
        question: "What is absent?".into(),
        targets: vec![Query::field("record.absent"), Query::field("record.cost")],
        searches: 12,
        fetches: 12,
        rounds: 3,
    };
    let dir = tempdir().unwrap();
    let run = ceek::start(&snapshot, &dir.path().join("run"), plan.clone(), false).unwrap();
    assert!(run.finished);
    assert_eq!(run.spent(), (2, 3));
    assert!(run.rounds.iter().all(|round| round.followups.is_empty()));
    assert!(
        run.gaps
            .iter()
            .any(|gap| gap.contains("record.absent") && gap.contains("SearchedNotFound"))
    );
    assert!(!run.gaps.iter().any(|gap| gap.contains("record.cost")));
    run.verify(&port, &plan).unwrap();

    let target = Query::field("record.absent");
    let answer = snapshot.query(&target).unwrap();
    let committed = vec![CommittedSearch {
        query: target.clone(),
        answer,
    }];
    let budget = Budget {
        searches: 5,
        fetches: 5,
        rounds: 2,
    };
    assert_eq!(
        next_action(&committed, std::slice::from_ref(&target), &budget).unwrap(),
        NextAction::Stop(StopReason::NoDistinctFollowUp)
    );
    assert_eq!(
        next_action(&committed, &[], &budget).unwrap(),
        NextAction::Stop(StopReason::NoUnresolvedTargets)
    );
}

#[test]
fn per_operation_limits_and_double_debits_are_refused() {
    let (_temp, _store, snapshot) = falkirk();
    let port = Port(&snapshot);
    let target = Query {
        field: "tram.cost".into(),
        subject: Some("Wrong subject".into()),
        value: None,
    };
    let answer = snapshot.query(&target).unwrap();
    assert_eq!(answer.status, Status::SearchedNotFound);
    let committed = vec![CommittedSearch {
        query: target.clone(),
        answer,
    }];
    let budget = Budget {
        searches: 2,
        fetches: 3,
        rounds: 1,
    };
    let NextAction::Search(planned) =
        next_action(&committed, std::slice::from_ref(&target), &budget).unwrap()
    else {
        panic!("expected a follow-up search");
    };
    assert_eq!(planned.order, 1);
    assert_eq!(planned.limit, 2);
    assert_eq!(planned.query, Query::field("tram.cost"));
    assert_eq!(planned.trigger, "tram.cost: SearchedNotFound, 0 unread");

    for (remaining, needle) in [
        (
            Budget {
                searches: 0,
                fetches: 1,
                rounds: 1,
            },
            "search budget",
        ),
        (
            Budget {
                searches: 1,
                fetches: 0,
                rounds: 1,
            },
            "fetch budget",
        ),
        (
            Budget {
                searches: 1,
                fetches: 1,
                rounds: 0,
            },
            "round budget",
        ),
    ] {
        let error = next_action(&committed, std::slice::from_ref(&target), &remaining).unwrap_err();
        assert!(matches!(error, Refusal::Invalid(_)));
        assert!(error.to_string().contains(needle));
    }
    let duplicate = vec![committed[0].clone(), committed[0].clone()];
    let error = next_action(&duplicate, std::slice::from_ref(&target), &budget).unwrap_err();
    assert!(error.to_string().contains("debited twice"));

    let both = Query {
        field: "tram.cost".into(),
        subject: Some("Wrong".into()),
        value: Some("£1".into()),
    };
    let miss = snapshot.query(&both).unwrap();
    let committed = vec![CommittedSearch {
        query: both.clone(),
        answer: miss,
    }];
    let NextAction::Search(first) =
        next_action(&committed, std::slice::from_ref(&both), &budget).unwrap()
    else {
        panic!("expected first broadening");
    };
    assert_eq!(
        first.query,
        Query {
            field: "tram.cost".into(),
            subject: Some("Wrong".into()),
            value: None,
        }
    );
    let first_miss = snapshot.query(&first.query).unwrap();
    assert!(first_miss.rows.is_empty());
    let committed = vec![
        committed[0].clone(),
        CommittedSearch {
            query: first.query.clone(),
            answer: first_miss,
        },
    ];
    let NextAction::Search(second) =
        next_action(&committed, std::slice::from_ref(&both), &budget).unwrap()
    else {
        panic!("expected second broadening");
    };
    assert_eq!(
        second.query,
        Query {
            field: "tram.cost".into(),
            subject: None,
            value: Some("£1".into()),
        }
    );
    assert_ne!(second.query, first.query);
    assert_eq!(second.limit, 2);

    // The run's search budget bounds the follow-up as well.
    let mut capped = constrained_plan();
    capped.searches = 5;
    let dir = tempdir().unwrap();
    let run = ceek::start(&snapshot, &dir.path().join("run"), capped.clone(), false).unwrap();
    assert!(run.finished);
    assert_eq!(run.spent(), (5, 4));
    assert!(run.rounds.iter().all(|round| round.followups.is_empty()));
    assert!(run.gaps.iter().any(|gap| gap.contains("tram.cost")));
    run.verify(&port, &capped).unwrap();
}

#[test]
fn interruption_keeps_the_follow_up_and_each_debit_once() {
    let (_temp, store, snapshot) = falkirk();
    let port = Port(&snapshot);
    let plan = constrained_plan();
    let dir = tempdir().unwrap();
    let run_dir = dir.path().join("run");
    let paused = ceek::start_with(&snapshot, &run_dir, plan.clone(), |run| {
        run.rounds.len() == 2
    })
    .unwrap();
    assert_eq!(paused.rounds.len(), 2);
    assert!(!paused.finished);
    assert_eq!(paused.spent(), (6, 4));
    assert_eq!(paused.rounds[1].followups.len(), 1);
    let followup = paused.rounds[1].followups[0].clone();
    paused.verify(&port, &plan).unwrap();

    let resumed = ceek::resume(&store, &run_dir, Some(&plan)).unwrap();
    let control = ceek::start(&snapshot, &dir.path().join("control"), plan.clone(), false).unwrap();
    assert_eq!(resumed, control);
    assert_eq!(resumed.rounds[1], paused.rounds[1]);
    assert_eq!(resumed.rounds[1].followups[0], followup);
    assert_eq!(resumed.spent(), (6, 5));
    assert_eq!(
        ceek::resume(&store, &run_dir, Some(&plan)).unwrap(),
        resumed
    );
    resumed.verify(&port, &plan).unwrap();
}

#[test]
fn tampered_follow_up_checkpoint_refuses_resume_without_report() {
    let (_temp, store, snapshot) = falkirk();
    let plan = constrained_plan();
    let dir = tempdir().unwrap();
    let run_dir = dir.path().join("run");
    let paused = ceek::start_with(&snapshot, &run_dir, plan.clone(), |run| {
        run.rounds.len() == 2
    })
    .unwrap();
    assert_eq!(paused.rounds[1].followups.len(), 1);
    let path = run_dir.join("checkpoint.json");
    let mut checkpoint: serde_json::Value =
        serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let mut run: Run = serde_json::from_value(checkpoint["run"].clone()).unwrap();
    run.rounds[1].followups[0].trigger = "forged trigger".into();
    let checksum = format!("{:x}", Sha256::digest(serde_json::to_vec(&run).unwrap()));
    checkpoint["run"] = serde_json::to_value(&run).unwrap();
    checkpoint["checksum"] = json!(checksum);
    fs::write(&path, serde_json::to_vec(&checkpoint).unwrap()).unwrap();
    let before = fs::read(&path).unwrap();
    assert!(ceek::resume(&store, &run_dir, Some(&plan)).is_err());
    assert!(!run_dir.join("report.json").exists());
    assert_eq!(fs::read(&path).unwrap(), before);
}

#[test]
fn replay_rejects_each_follow_up_tamper_and_nested_unknown_fields() {
    let (_temp, _store, snapshot) = falkirk();
    let port = Port(&snapshot);
    let plan = constrained_plan();
    let dir = tempdir().unwrap();
    let run = ceek::start(&snapshot, &dir.path().join("run"), plan.clone(), false).unwrap();
    run.verify(&port, &plan).unwrap();
    assert_eq!(run.rounds[1].followups.len(), 1);

    let tamper = |change: &dyn Fn(&mut Run)| {
        let mut forged = run.clone();
        change(&mut forged);
        let before = forged.clone();
        assert!(matches!(
            forged.verify(&port, &plan),
            Err(Refusal::Invalid(_))
        ));
        assert_eq!(forged, before);
    };
    tamper(&|r| r.rounds[1].followups[0].trigger.push_str(" changed"));
    tamper(&|r| r.rounds[1].followups[0].order = 2);
    tamper(&|r| r.rounds[1].followups[0].limit += 1);
    tamper(&|r| r.rounds[1].followups[0].query = Query::field("tram.engineer"));
    tamper(&|r| {
        r.rounds[1].followups[0].result.rows[0].fact.value = "£223,401".into();
    });
    tamper(&|r| {
        let duplicate = r.rounds[1].followups[0].clone();
        r.rounds[1].followups.push(duplicate);
    });
    run.verify(&port, &plan).unwrap();

    let mut value = serde_json::to_value(&run).unwrap();
    value["charter"]["note"] = json!("injected");
    assert!(serde_json::from_value::<Run>(value).is_err());
    let mut value = serde_json::to_value(&run).unwrap();
    value["claims"][0]["note"] = json!("injected");
    assert!(serde_json::from_value::<Run>(value).is_err());
    let mut value = serde_json::to_value(&run).unwrap();
    value["rounds"][1]["followups"][0]["note"] = json!("injected");
    assert!(serde_json::from_value::<Run>(value).is_err());
}
