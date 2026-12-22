//! Explicit kept queries and an atomic journal of previous findings.
//!
//! A kept query pins a named query's receipt to one immutable revision. On
//! every update the journal verifies each old answer against its own snapshot
//! before use, compares it with the current revision, records source and
//! answer changes separately, and archives the previous finding when the kept
//! receipt moves. Publication stages a complete journal beside the target,
//! syncs it, then replaces the target with an atomic rename.
use crate::{Change, Receipt, compare_with};
use anyhow::{Context, Result, ensure};
use ceek_corpus::{Snapshot, Store};
use corpus_protocol::{CorpusRef, Query, Read};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
};

/// How a kept receipt stands against the current revision.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum State {
    /// The receipt is pinned to the current revision and matches it.
    Current,
    /// The receipt belongs to an earlier revision, but its source and answer
    /// are unchanged, so it stays valid history.
    Archived,
    /// The receipt's source or answer changed; it needs review before current
    /// use.
    NeedsReview,
}

/// An explicit named query and its pinned receipt.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeptQuery {
    pub name: String,
    pub query: Query,
    pub receipt: Receipt,
}

/// A previous finding kept in the journal after the kept receipt moved.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Finding {
    pub name: String,
    pub receipt: Receipt,
    pub state: State,
    pub source_changed: bool,
    pub answer_changed: bool,
}

/// The durable journal: explicit kept queries and previous findings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Journal {
    pub version: u32,
    pub kept: Vec<KeptQuery>,
    pub findings: Vec<Finding>,
}

impl Default for Journal {
    fn default() -> Self {
        Self {
            version: 1,
            kept: Vec::new(),
            findings: Vec::new(),
        }
    }
}

impl Journal {
    /// Read and validate an existing journal. A missing or damaged file is an
    /// error, never an empty journal.
    pub fn load(path: &Path) -> Result<Self> {
        let data = fs::read(path).with_context(|| format!("journal {}", path.display()))?;
        let journal: Self = serde_json::from_slice(&data)
            .with_context(|| format!("invalid journal {}", path.display()))?;
        journal.validate()?;
        Ok(journal)
    }

    fn validate(&self) -> Result<()> {
        ensure!(self.version == 1, "unsupported journal version");
        let mut names = BTreeSet::new();
        for kept in &self.kept {
            ensure!(!kept.name.trim().is_empty(), "kept query needs a name");
            ensure!(
                names.insert(kept.name.as_str()),
                "duplicate kept query name {}",
                kept.name
            );
            ensure!(
                kept.query == kept.receipt.query,
                "kept query {} does not match its receipt",
                kept.name
            );
        }
        for (index, finding) in self.findings.iter().enumerate() {
            let kept = self
                .kept
                .iter()
                .find(|k| k.name == finding.name)
                .with_context(|| format!("finding names unknown kept query {}", finding.name))?;
            ensure!(
                finding.receipt.query == kept.query,
                "finding query does not match kept query {}",
                finding.name
            );
            ensure!(
                finding.state != State::Current,
                "journal finding must be archived or needs review"
            );
            ensure!(
                finding.receipt != kept.receipt,
                "finding repeats the kept receipt for {}",
                finding.name
            );
            ensure!(
                !self
                    .findings
                    .iter()
                    .enumerate()
                    .any(|(other_index, other)| {
                        other_index != index
                            && other.name == finding.name
                            && other.receipt == finding.receipt
                    }),
                "duplicate journal finding for {}",
                finding.name
            );
        }
        Ok(())
    }
}

/// Result of rerunning every kept query against the current revision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Update {
    pub at: CorpusRef,
    pub journal: Journal,
    /// Whether the published journal differs from the one on disk.
    pub changed: bool,
}

fn parent(path: &Path) -> &Path {
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}

fn lock_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".lock");
    PathBuf::from(name)
}

fn lock_journal(path: &Path) -> Result<ceek_corpus::WriterLock> {
    fs::create_dir_all(parent(path))?;
    let path = lock_path(path);
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .with_context(|| format!("journal lock {}", path.display()))?;
    ceek_corpus::WriterLock::acquire(lock).context("journal already in use")
}

fn publish(
    path: &Path,
    journal: &Journal,
    before_publish: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let dir = parent(path);
    fs::create_dir_all(dir)?;
    let mut staged = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer_pretty(&mut staged, journal)?;
    staged.write_all(b"\n")?;
    staged.as_file().sync_all()?;
    before_publish()?;
    staged.persist(path)?;
    File::open(dir)?.sync_all()?;
    Ok(())
}

/// Keep an explicit named query at a snapshot's pinned revision and publish
/// the journal atomically. Repeating the same name, query and receipt is
/// idempotent; reusing the name for another query or receipt is refused.
pub fn keep_query(path: &Path, s: &Snapshot, name: &str, q: &Query) -> Result<Journal> {
    ensure!(!name.trim().is_empty(), "kept query needs a name");
    let _guard = lock_journal(path)?;
    let mut journal = if path.try_exists()? {
        Journal::load(path)?
    } else {
        Journal::default()
    };
    let receipt = Receipt {
        query: q.clone(),
        answer: s.query(q)?,
    };
    if let Some(existing) = journal.kept.iter().find(|k| k.name == name) {
        ensure!(existing.query == *q, "duplicate kept query name {name}");
        ensure!(
            existing.receipt == receipt,
            "duplicate kept query name {name}"
        );
        return Ok(journal);
    }
    journal.kept.push(KeptQuery {
        name: name.to_owned(),
        query: q.clone(),
        receipt,
    });
    journal.kept.sort_by(|a, b| a.name.cmp(&b.name));
    journal.validate()?;
    publish(path, &journal, || Ok(()))?;
    Ok(journal)
}

/// Compare an archived receipt with the current revision. The old answer is
/// verified against its own pinned snapshot and every row reopened before the
/// comparison; the old revision is never rewritten.
pub fn compare_archived(store: &Store, receipt: &Receipt) -> Result<Change> {
    crate::compare(store, receipt)
}

/// Rerun every kept query against the current revision and atomically publish
/// the updated journal.
pub fn update(store: &Store, path: &Path) -> Result<Update> {
    update_with(store, path, || Ok(()))
}

/// Like [`update`], calling `before_publish` after the complete new journal is
/// staged and synced but before it replaces the previous file. Fault tests use
/// the hook to stop a writer before publication.
pub fn update_with(
    store: &Store,
    path: &Path,
    before_publish: impl FnOnce() -> Result<()>,
) -> Result<Update> {
    let _guard = lock_journal(path)?;
    let mut journal = Journal::load(path)?;
    let before = journal.clone();
    let current = store.current()?;
    let at = current.reference().clone();
    for kept in &mut journal.kept {
        // Verify the old answer and every old row before comparing or moving it.
        let change = compare_with(store, &current, &kept.receipt)?;
        let now_receipt = Receipt {
            query: kept.query.clone(),
            answer: change.now.clone(),
        };
        if now_receipt == kept.receipt {
            continue;
        }
        let old = kept.receipt.clone();
        let state = match change.state {
            State::NeedsReview => State::NeedsReview,
            State::Archived | State::Current => State::Archived,
        };
        if let Some(existing) = journal
            .findings
            .iter_mut()
            .find(|f| f.name == kept.name && f.receipt == old)
        {
            existing.state = state;
            existing.source_changed = change.source_changed;
            existing.answer_changed = change.answer_changed;
        } else {
            journal.findings.push(Finding {
                name: kept.name.clone(),
                receipt: old,
                state,
                source_changed: change.source_changed,
                answer_changed: change.answer_changed,
            });
        }
        // A restored revision is current again, not an archived duplicate.
        journal
            .findings
            .retain(|f| !(f.name == kept.name && f.receipt == now_receipt));
        kept.receipt = now_receipt;
    }
    // Refresh every archived finding's state against the current revision.
    // Each old answer is verified against its own snapshot first.
    for finding in &mut journal.findings {
        let change = compare_with(store, &current, &finding.receipt)?;
        finding.source_changed = change.source_changed;
        finding.answer_changed = change.answer_changed;
        finding.state = match change.state {
            State::NeedsReview => State::NeedsReview,
            State::Archived | State::Current => State::Archived,
        };
    }
    journal.validate()?;
    let changed = journal != before;
    if changed {
        publish(path, &journal, before_publish)?;
    }
    Ok(Update {
        at,
        journal,
        changed,
    })
}
