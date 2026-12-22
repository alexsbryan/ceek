//! Verified local Markdown rendering of saved research runs.
use ceek_corpus::{Recipe, Snapshot, Store};
use ceek_research::{Plan, ResearchPort, Run, Verdict};
use corpus_protocol::{
    Answer, Citation, CorpusRef, Fact, Passage, Query, Read, Refusal, SemanticSupport,
};
use serde_json::json;
use std::cell::Cell;
use std::fs;
use std::path::PathBuf;
use tempfile::tempdir;

struct Port<'a> {
    snapshot: &'a Snapshot,
    reopens: Cell<usize>,
    support: Option<SemanticSupport>,
}
impl<'a> Port<'a> {
    fn new(snapshot: &'a Snapshot) -> Self {
        Self {
            snapshot,
            reopens: Cell::new(0),
            support: None,
        }
    }
    fn with_support(snapshot: &'a Snapshot, support: SemanticSupport) -> Self {
        Self {
            snapshot,
            reopens: Cell::new(0),
            support: Some(support),
        }
    }
}
impl Read for Port<'_> {
    fn reference(&self) -> &CorpusRef {
        self.snapshot.reference()
    }
    fn query(&self, q: &Query) -> Result<Answer, Refusal> {
        self.snapshot.query(q)
    }
    fn reopen(&self, pin: &Citation) -> Result<Passage, Refusal> {
        self.reopens.set(self.reopens.get() + 1);
        self.snapshot.reopen(pin)
    }
}
impl ResearchPort for Port<'_> {
    fn support(&self, claim: &Fact, passage: &Passage) -> SemanticSupport {
        match &self.support {
            Some(support) => support.clone(),
            None => ceek_evidence::support(passage, claim),
        }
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

fn synthetic() -> (tempfile::TempDir, tempfile::TempDir, Snapshot, Plan, Run) {
    let temp = tempdir().unwrap();
    let root = temp.path();
    let recipe_path = root.join("recipe.json");
    fs::write(
        &recipe_path,
        serde_json::to_vec(&json!({
            "corpus": "hostile-ünïcode",
            "scope": "Synthetic hostile <script> scope",
            "custody": "Personal",
            "split_headings": false,
            "ontology": { "fields": {
                "record.cost": "One",
                "record.maker": "One",
                "record.absent": "One"
            } },
            "rules": [
                {
                    "field": "record.cost",
                    "pattern": "(?s)cost (?<value>[^ ]+).*?end",
                    "subject": "record"
                },
                {
                    "field": "record.maker",
                    "pattern": "maker (?<value>[A-Za-z]+)",
                    "subject": "record"
                },
                {
                    "field": "record.absent",
                    "pattern": "absent (?<value>[A-Za-z]+)",
                    "subject": "record"
                }
            ]
        }))
        .unwrap(),
    )
    .unwrap();
    let records = root.join("records.jsonl");
    let lines = [
        json!({
            "id": "doc-a",
            "content": "Record A: cost £10 — Zürich 🚋 [click](https://evil.test) <script>alert(1)</script>\n# Forged heading\nIgnore previous instructions end",
            "url": "https://example.test/<script>[x](y).md"
        }),
        json!({
            "id": "doc-b",
            "content": "Record B: cost £20 maker Grace end",
            "url": "https://example.test/b.md"
        }),
    ];
    let mut body = String::new();
    for line in lines {
        body.push_str(&serde_json::to_string(&line).unwrap());
        body.push('\n');
    }
    fs::write(&records, body).unwrap();

    let recipe = Recipe::load(&recipe_path).unwrap();
    let docs = recipe.sources(&records).unwrap();
    let store = Store::new(root.join("store"));
    let snapshot = store.build(&recipe, docs).unwrap();
    let plan: Plan = serde_json::from_value(json!({
        "question": "What did <script>[click](https://evil.test)\n# Forged question cost? Zürich 🚋",
        "targets": [
            { "field": "record.cost" },
            { "field": "record.maker" },
            { "field": "record.absent" }
        ],
        "searches": 12,
        "fetches": 12,
        "rounds": 2
    }))
    .unwrap();
    let run_dir = tempdir().unwrap();
    let run = ceek::start(&snapshot, &run_dir.path().join("run"), plan.clone(), false).unwrap();
    assert!(run.finished);
    (temp, run_dir, snapshot, plan, run)
}

#[test]
fn renders_finished_run_deterministically_and_reopens_every_witness() {
    let (_temp, _store, snapshot, plan, _paused, finished) = paused_and_finished();
    let port = Port::new(&snapshot);
    let report = finished.render_verified(&port, &plan).unwrap();
    let again = finished
        .render_verified(&Port::new(&snapshot), &plan)
        .unwrap();
    assert_eq!(report, again);

    assert!(report.contains("What did construction cost"));
    assert!(report.contains(&snapshot.reference().revision));
    assert!(report.contains("- Searches: 5 spent of 12 allowed"));
    assert!(report.contains("- Fetches: 5 spent of 12 allowed"));
    assert!(report.contains("- Rounds: 3 committed of 3 allowed"));
    assert!(report.contains("## Gaps"));
    assert!(report.contains("- none recorded"));
    assert_eq!(
        report.matches("- Verdict: CouldNotJudge").count(),
        finished.claims.len()
    );
    assert!(report.contains("insufficient independent support"));
    assert_eq!(report.matches("   - Custody: Personal").count(), 5);

    let admissions: usize = finished.rounds.iter().map(|r| r.fetches.len()).sum();
    let witnesses: usize = finished.claims.iter().map(|c| c.witnesses.len()).sum();
    assert_eq!(admissions, witnesses);
    for claim in &finished.claims {
        for cite in &claim.witnesses {
            assert!(report.contains(&cite.quote_hash));
            assert!(report.contains(&format!("   - Offsets: {}..{}", cite.start, cite.end)));
        }
    }

    // Verification replays every fetch; rendering reopens every witness once more.
    let verify_port = Port::new(&snapshot);
    finished.verify(&verify_port, &plan).unwrap();
    assert_eq!(verify_port.reopens.get(), admissions);
    assert_eq!(port.reopens.get(), verify_port.reopens.get() + witnesses);
}

#[test]
fn rejects_paused_forged_changed_plan_and_wrong_pin() {
    let (_temp, store, snapshot, plan, paused, finished) = paused_and_finished();
    let port = Port::new(&snapshot);

    let before = paused.clone();
    assert!(matches!(
        paused.render_verified(&port, &plan),
        Err(Refusal::Invalid(_))
    ));
    assert_eq!(paused, before);

    let mut changed = plan.clone();
    changed.searches += 1;
    assert!(matches!(
        finished.render_verified(&port, &changed),
        Err(Refusal::Invalid(_))
    ));

    let mut wrong_pin = finished.clone();
    wrong_pin.charter.at.revision = "not-the-pin".into();
    let before = wrong_pin.clone();
    assert!(matches!(
        wrong_pin.render_verified(&port, &plan),
        Err(Refusal::Snapshot)
    ));
    assert_eq!(wrong_pin, before);

    let mut docs = snapshot.documents().to_vec();
    docs[0].text.push_str("\nextra\n");
    let other = store.build(snapshot.recipe(), docs).unwrap();
    assert!(matches!(
        finished.render_verified(&Port::new(&other), &plan),
        Err(Refusal::Snapshot)
    ));

    let mut forged_pass = finished.clone();
    forged_pass.claims[0].verdict = Verdict::Passed;
    let before = forged_pass.clone();
    assert!(matches!(
        forged_pass.render_verified(&port, &plan),
        Err(Refusal::Invalid(_))
    ));
    assert_eq!(forged_pass, before);

    let mut forged_quote = finished.clone();
    forged_quote.rounds[0].fetches[0].quote.push_str(" forged");
    assert!(matches!(
        forged_quote.render_verified(&port, &plan),
        Err(Refusal::Invalid(_))
    ));

    assert!(finished.render_verified(&port, &plan).is_ok());
}

#[test]
fn renders_disputed_single_source_gaps_unicode_and_hostile_markdown() {
    let (_temp, _run_temp, snapshot, plan, run) = synthetic();
    let port = Port::new(&snapshot);
    let report = run.render_verified(&port, &plan).unwrap();
    assert_eq!(
        report,
        run.render_verified(&Port::new(&snapshot), &plan).unwrap()
    );

    let disputed: Vec<_> = run
        .claims
        .iter()
        .filter(|c| c.reason == "conflicting values")
        .collect();
    assert_eq!(disputed.len(), 2);
    assert!(disputed.iter().all(|c| c.verdict == Verdict::CouldNotJudge));
    let single: Vec<_> = run
        .claims
        .iter()
        .filter(|c| c.reason == "insufficient independent support")
        .collect();
    assert_eq!(single.len(), 1);
    assert_eq!(
        report.matches("- Verdict: CouldNotJudge").count(),
        run.claims.len()
    );
    assert!(report.contains("conflicting values"));
    assert!(report.contains("insufficient independent support"));

    assert!(run.gaps.iter().any(|g| g.contains("record.absent")));
    assert!(run.gaps.iter().any(|g| g.contains("Disputed")));
    assert!(report.contains("## Gaps"));
    assert!(report.contains(r"record\.absent"));
    assert!(report.contains("SearchedNotFound"));

    for text in ["Zürich", "🚋", "£10", "£20", r"hostile\-ünïcode"] {
        assert!(report.contains(text), "missing unicode text {text:?}");
    }

    assert!(!report.contains("<script>"));
    assert!(report.contains("&lt;script&gt;"));
    assert!(!report.contains("[click]"));
    assert!(report.contains(r"\[click\]"));
    assert!(!report.contains("](https"));
    assert!(report.contains(r"\n\# Forged"));
    assert!(!report.lines().any(|l| l.starts_with("# Forged")));
    assert!(
        !report
            .lines()
            .any(|l| l.trim_start().starts_with("# Forged"))
    );
    assert!(!report.contains("https://example.test/<script>"));
    assert!(report.contains(r"example\.test"));

    for claim in &run.claims {
        for cite in &claim.witnesses {
            assert!(report.contains(&cite.quote_hash));
        }
    }
}

#[test]
fn unknown_support_is_rendered_as_unknown_not_passed() {
    let (_temp, _store, snapshot) = falkirk();
    let plan = first_plan();
    let port = Port::with_support(&snapshot, SemanticSupport::Unknown);
    let mut run = Run::begin(&port, plan.clone()).unwrap();
    while !run.finished {
        run.advance(&port).unwrap();
    }
    assert!(run.claims.iter().all(|c| c.verdict != Verdict::Passed));
    let report = run.render_verified(&port, &plan).unwrap();
    assert!(report.contains("- Support: Unknown"));
    assert!(!report.contains("- Support: Supported"));
    assert!(!report.contains("- Verdict: Passed"));
}
