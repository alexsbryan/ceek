//! Host composition. Only this package can see both the run and the corpus.
#![forbid(unsafe_code)]
pub mod acquisition;
pub mod api;
pub mod history;
pub mod investigate;
pub mod model;
pub mod sessions;
use anyhow::{Context, Result, ensure};
use ceek_corpus::{Snapshot, Store};
use ceek_research::{Plan, ResearchPort, Run};
use corpus_protocol::{
    Answer, Citation, CorpusRef, Fact, Passage, Query, Read, Refusal, SemanticSupport,
};
pub use history::{
    Finding, Journal, KeptQuery, State, Update, compare_archived, keep_query, update, update_with,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::Write,
    path::Path,
};

struct Local<'a>(&'a Snapshot);
impl Read for Local<'_> {
    fn reference(&self) -> &CorpusRef {
        self.0.reference()
    }
    fn query(&self, q: &Query) -> Result<Answer, Refusal> {
        self.0.query(q)
    }
    fn reopen(&self, c: &Citation) -> Result<Passage, Refusal> {
        self.0.reopen(c)
    }
}
impl ResearchPort for Local<'_> {
    fn support(&self, claim: &Fact, passage: &Passage) -> SemanticSupport {
        ceek_evidence::support(passage, claim)
    }
}

fn hash(data: &impl Serialize) -> Result<String> {
    Ok(format!("{:x}", Sha256::digest(serde_json::to_vec(data)?)))
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Checkpoint {
    version: u32,
    checksum: String,
    run: Run,
}

fn lock(dir: &Path) -> Result<ceek_corpus::WriterLock> {
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("run.lock"))?;
    ceek_corpus::WriterLock::acquire(lock).context("run already in use")
}
fn load(dir: &Path) -> Result<Run> {
    let cp: Checkpoint = serde_json::from_slice(
        &fs::read(dir.join("checkpoint.json")).context("missing checkpoint")?,
    )?;
    ensure!(
        cp.version == 1 && cp.checksum == hash(&cp.run)?,
        "unsupported or damaged checkpoint"
    );
    Ok(cp.run)
}
fn save(dir: &Path, file: &str, data: &impl Serialize) -> Result<()> {
    let mut f = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer_pretty(&mut f, data)?;
    f.write_all(b"\n")?;
    f.as_file().sync_all()?;
    f.persist(dir.join(file))?;
    File::open(dir)?.sync_all()?;
    Ok(())
}
fn drive(
    s: &Snapshot,
    dir: &Path,
    mut run: Run,
    mut pause: impl FnMut(&Run) -> bool,
) -> Result<Run> {
    while !run.finished {
        run.advance(&Local(s))?;
        save(
            dir,
            "checkpoint.json",
            &Checkpoint {
                version: 1,
                checksum: hash(&run)?,
                run: run.clone(),
            },
        )?;
        if pause(&run) {
            break;
        }
    }
    if run.finished {
        save(dir, "report.json", &run)?;
    }
    Ok(run)
}
pub fn start(s: &Snapshot, dir: &Path, plan: Plan, step: bool) -> Result<Run> {
    start_with(s, dir, plan, |_| step)
}

/// The observer sees only committed rounds, while the run lock is still held.
pub fn start_with(
    s: &Snapshot,
    dir: &Path,
    plan: Plan,
    pause: impl FnMut(&Run) -> bool,
) -> Result<Run> {
    let run = Run::begin(&Local(s), plan)?;
    fs::create_dir(dir).context("a new run requires a fresh directory")?;
    let _guard = lock(dir)?;
    drive(s, dir, run, pause)
}
pub fn resume(store: &Store, dir: &Path, plan: Option<&Plan>) -> Result<Run> {
    let _guard = lock(dir)?;
    let run = load(dir)?;
    ensure!(
        plan.is_none_or(|p| p == &run.charter.plan),
        "resume plan mismatch"
    );
    let snapshot = store.open(&run.charter.at)?;
    let expected = plan.unwrap_or(&run.charter.plan);
    run.verify(&Local(&snapshot), expected)?;
    drive(&snapshot, dir, run, |_| false)
}

/// Local reuse preserves custody. Reopen the pinned sources, never report text.
pub fn reuse(store: &Store, dir: &Path, dest: &Store) -> Result<Snapshot> {
    let _guard = lock(dir)?;
    let run = load(dir)?;
    ensure!(run.finished, "run has not closed");
    let s = store.open(&run.charter.at)?;
    run.verify(&Local(&s), &run.charter.plan)?;
    let mut docs = BTreeMap::new();
    for a in run.rounds.iter().flat_map(|r| &r.fetches) {
        let d = s.original(&a.row.cite)?;
        ensure!(
            d.origin == a.origin && s.reopen(&a.row.cite)?.facts.contains(&a.row.fact),
            "admission mismatch"
        );
        docs.insert(d.id.clone(), d.clone());
    }
    ensure!(!docs.is_empty(), "no admitted sources");
    dest.subset(
        &s,
        format!("saved-{}", hash(&run)?),
        docs.into_values().collect(),
    )
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub at: CorpusRef,
    pub total: usize,
    pub ids: Vec<String>,
}

/// Select candidates from the current pinned snapshot over its full document
/// set. The pin, the full match count and the limited ordered IDs are returned.
pub fn select(
    store: &Store,
    fields: &BTreeMap<String, String>,
    contains: Option<&str>,
    limit: usize,
) -> Result<Selection> {
    let snapshot = store.current()?;
    let chosen = ceek_records::select(snapshot.documents(), fields, contains, limit)?;
    Ok(Selection {
        at: snapshot.reference().clone(),
        total: chosen.total,
        ids: chosen.ids,
    })
}

/// Grouped metadata counts from the current pinned snapshot over its full
/// document set. The pin, all-match totals and the ordered group page are
/// returned together.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grouping {
    pub at: CorpusRef,
    pub matched: usize,
    pub missing: usize,
    pub total_groups: usize,
    pub counts: Vec<(String, usize)>,
}

/// Count metadata groups across every match in the current pinned snapshot.
/// Missing keys differ from present empty values, and paging never changes the
/// totals. Keys are validated against the full pinned document set.
pub fn groups(
    store: &Store,
    fields: &BTreeMap<String, String>,
    contains: Option<&str>,
    by: &str,
    offset: usize,
    limit: usize,
) -> Result<Grouping> {
    let snapshot = store.current()?;
    let grouped = ceek_records::groups(snapshot.documents(), fields, contains, by, offset, limit)?;
    Ok(Grouping {
        at: snapshot.reference().clone(),
        matched: grouped.matched,
        missing: grouped.missing,
        total_groups: grouped.total_groups,
        counts: grouped.counts,
    })
}

/// Verify a package read-only against an explicit reference without a root.
pub fn verify_package(package: &Path, expected: &CorpusRef) -> Result<CorpusRef> {
    Store::verify_package(package, expected)?;
    Ok(expected.clone())
}

/// Open the revision pinned by the report, never the current revision.
fn pinned(store: &Store, run: &Run) -> Result<Snapshot> {
    store.open(&run.charter.at)
}

/// Verify a saved report against a separate plan at the report's pinned revision.
/// An unfinished run is refused; it is a checkpoint, not a final report.
pub fn verify_run(store: &Store, run: &Run, plan: &Plan) -> Result<Run> {
    ensure!(run.finished, "run is not finished");
    let snapshot = pinned(store, run)?;
    run.verify(&Local(&snapshot), plan)?;
    Ok(run.clone())
}

/// Render a finished, replay-verified report at the report's pinned revision.
pub fn render_verified(store: &Store, run: &Run, plan: &Plan) -> Result<String> {
    let snapshot = pinned(store, run)?;
    Ok(run.render_verified(&Local(&snapshot), plan)?)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    pub query: Query,
    pub answer: Answer,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Change {
    pub flagged: bool,
    pub source_changed: bool,
    pub answer_changed: bool,
    pub state: State,
    pub now: Answer,
}
pub fn keep(s: &Snapshot, q: &Query) -> Result<Receipt> {
    Ok(Receipt {
        query: q.clone(),
        answer: s.query(q)?,
    })
}

/// Reopen a receipt's own pinned revision and check that its answer still
/// matches that snapshot, including every cited row. Old answers are verified
/// before any comparison or journal update uses them.
pub(crate) fn verify_receipt(store: &Store, receipt: &Receipt) -> Result<Snapshot> {
    let before = store.open(&receipt.answer.at)?;
    ensure!(
        before.query(&receipt.query)? == receipt.answer,
        "receipt does not match its snapshot"
    );
    for row in &receipt.answer.rows {
        ensure!(
            row.cite.at == receipt.answer.at,
            "receipt row pin does not match its snapshot"
        );
        before.reopen(&row.cite)?;
    }
    Ok(before)
}

/// Compare a verified receipt with an already opened current snapshot. Source
/// and answer changes are recorded separately, and the state distinguishes a
/// current finding from an unaffected archived one and a needs-review one.
pub(crate) fn compare_with(store: &Store, current: &Snapshot, receipt: &Receipt) -> Result<Change> {
    let old = &receipt.answer;
    let before = verify_receipt(store, receipt)?;
    let now = current.query(&receipt.query)?;
    let facts = |a: &Answer| a.rows.iter().map(|r| r.fact.clone()).collect::<Vec<_>>();
    let answer_changed = old.status != now.status || facts(old) != facts(&now);
    let source_changed = old.rows.iter().any(|r| {
        let mut pin = r.cite.clone();
        pin.at = now.at.clone();
        current.reopen(&pin).is_err()
    });
    let moved = old.at != now.at;
    let flagged = source_changed
        || answer_changed
        || hash(before.recipe())? != hash(current.recipe())?
        || (old.rows.is_empty() && moved);
    let state = if flagged {
        State::NeedsReview
    } else if moved {
        State::Archived
    } else {
        State::Current
    };
    Ok(Change {
        flagged,
        source_changed,
        answer_changed,
        state,
        now,
    })
}

pub fn compare(store: &Store, receipt: &Receipt) -> Result<Change> {
    let current = store.current()?;
    compare_with(store, &current, receipt)
}
