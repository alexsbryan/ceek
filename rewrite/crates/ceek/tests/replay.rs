use ceek_corpus::{Recipe, Snapshot, Store};
use ceek_research::{Plan, ResearchPort, Run, Verdict};
use corpus_protocol::{
    Answer, Citation, CorpusRef, Fact, Passage, Query, Read, Refusal, SemanticSupport,
};
use std::path::PathBuf;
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

fn first_plan() -> Plan {
    serde_json::from_str(include_str!("../../../fixtures/falkirk/first.json")).unwrap()
}

fn paused_and_finished() -> (tempfile::TempDir, Store, Snapshot, Plan, Run, Run) {
    let (temp, store, snapshot) = falkirk();
    let plan = first_plan();
    let run_dir = tempdir().unwrap();
    let paused = ceek::start(&snapshot, &run_dir.path().join("run"), plan.clone(), true).unwrap();
    assert!(!paused.finished);
    let finished = ceek::resume(&store, &run_dir.path().join("run"), None).unwrap();
    assert!(finished.finished);
    (temp, store, snapshot, plan, paused, finished)
}

#[test]
fn accepts_paused_and_finished_run() {
    let (_temp, _store, snapshot, plan, paused, finished) = paused_and_finished();
    let port = Port(&snapshot);

    let before = paused.clone();
    paused.verify(&port, &plan).unwrap();
    assert_eq!(paused, before);

    let before = finished.clone();
    finished.verify(&port, &plan).unwrap();
    assert_eq!(finished, before);
}

#[test]
fn rejects_wrong_pin() {
    let (_temp, store, snapshot, plan, paused, _finished) = paused_and_finished();
    let port = Port(&snapshot);

    let mut wrong_run_pin = paused.clone();
    wrong_run_pin.charter.at.revision = "not-the-pin".into();
    let before = wrong_run_pin.clone();
    assert!(matches!(
        wrong_run_pin.verify(&port, &plan),
        Err(Refusal::Snapshot)
    ));
    assert_eq!(wrong_run_pin, before);

    let mut docs = snapshot.documents().to_vec();
    docs[0].text.push_str("\nextra\n");
    let other = store.build(snapshot.recipe(), docs).unwrap();
    let before = paused.clone();
    assert!(matches!(
        paused.verify(&Port(&other), &plan),
        Err(Refusal::Snapshot)
    ));
    assert_eq!(paused, before);
}

#[test]
fn rejects_changed_plan() {
    let (_temp, _store, snapshot, plan, paused, _finished) = paused_and_finished();
    let port = Port(&snapshot);
    let mut changed = plan.clone();
    changed.searches += 1;
    let before = paused.clone();
    assert!(matches!(
        paused.verify(&port, &changed),
        Err(Refusal::Invalid(_))
    ));
    assert_eq!(paused, before);
}

#[test]
fn rejects_fabricated_quote() {
    let (_temp, _store, snapshot, plan, paused, _finished) = paused_and_finished();
    let port = Port(&snapshot);
    let mut forged = paused.clone();
    assert!(!forged.rounds[0].fetches.is_empty());
    forged.rounds[0].fetches[0].quote.push_str(" fabricated");
    let before = forged.clone();
    assert!(matches!(
        forged.verify(&port, &plan),
        Err(Refusal::Invalid(_))
    ));
    assert_eq!(forged, before);
    assert!(paused.verify(&port, &plan).is_ok());
}

#[test]
fn rejects_extra_round() {
    let (_temp, _store, snapshot, plan, _paused, finished) = paused_and_finished();
    let port = Port(&snapshot);
    let mut extra = finished.clone();
    let mut round = extra.rounds.last().unwrap().clone();
    round.number += 1;
    extra.rounds.push(round);
    let before = extra.clone();
    assert!(matches!(
        extra.verify(&port, &plan),
        Err(Refusal::Invalid(_))
    ));
    assert_eq!(extra, before);
    assert!(finished.verify(&port, &plan).is_ok());
}

#[test]
fn rejects_forged_pass() {
    let (_temp, _store, snapshot, plan, _paused, finished) = paused_and_finished();
    let port = Port(&snapshot);
    let mut forged = finished.clone();
    assert!(!forged.claims.is_empty());
    assert_ne!(forged.claims[0].verdict, Verdict::Passed);
    forged.claims[0].verdict = Verdict::Passed;
    let before = forged.clone();
    assert!(matches!(
        forged.verify(&port, &plan),
        Err(Refusal::Invalid(_))
    ));
    assert_eq!(forged, before);
    assert!(finished.verify(&port, &plan).is_ok());
}
