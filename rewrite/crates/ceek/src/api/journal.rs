//! Serialisable evidence action replies and the atomic correction journal.
//!
//! The evidence crate keeps its statement values in `no_std` and does not
//! depend on serde. This module mirrors those values at the host boundary,
//! delegates every decision to `ceek-evidence` and `ceek-records`, and keeps
//! corrections beside the evidence in one lock-protected, atomically replaced
//! journal. Corrections never mutate a statement or an assessment.

use anyhow::{Context, Result, ensure};
use ceek_corpus::Snapshot;
use ceek_evidence::sentences::{
    self, Conflict, Correction, Falsification as EvidenceFalsification, Portion, Reopening,
    RulingCheck as EvidenceRulingCheck, RulingVerdict as EvidenceRulingVerdict, Rulings, Statement,
    StatementResult as EvidenceStatementResult,
};
use ceek_records::{Decisions, Identity, Kinds, Retained};
use corpus_protocol::{Citation, CitationCheck, CorpusRef, Custody, Fact, Read, SemanticSupport};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
};

/// Documents a recipe reads and documents it defers at one pinned revision.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DocumentCoverage {
    pub scope: String,
    pub examined: Vec<String>,
    pub missing: Vec<String>,
}

/// The coverage of one pinned snapshot: every non-deferred document was read
/// and every deferred document is named as missing.
pub fn document_coverage(snapshot: &Snapshot) -> DocumentCoverage {
    let deferred = &snapshot.recipe().deferred;
    let mut examined = Vec::new();
    let mut missing = Vec::new();
    for doc in snapshot.documents() {
        if deferred.contains(&doc.id) {
            missing.push(doc.id.clone());
        } else {
            examined.push(doc.id.clone());
        }
    }
    DocumentCoverage {
        scope: snapshot.recipe().scope.clone(),
        examined,
        missing,
    }
}

/// The dry-run reply for one recipe and source, with no root written.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecipeTestReply {
    pub corpus: String,
    pub scope: String,
    pub at: Option<CorpusRef>,
    pub documents: usize,
    pub coverage: DocumentCoverage,
}

/// The state of a corpus root as seen by the progress action.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProgressState {
    Absent,
    Complete,
}

/// The progress reply for one root. A missing CURRENT is explicitly absent;
/// a damaged CURRENT is a refusal from opening the store.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProgressReply {
    pub at: Option<CorpusRef>,
    pub state: ProgressState,
    pub processed: usize,
    pub total: usize,
    pub coverage: Option<DocumentCoverage>,
}

/// A presented statement supplied to verify, falsify or a correction.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvidenceStatement {
    pub text: String,
    #[serde(default)]
    pub claim: Option<Fact>,
    #[serde(default)]
    pub claim_id: Option<String>,
    #[serde(default)]
    pub holder: Option<String>,
    #[serde(default)]
    pub witnesses: Vec<Citation>,
}

impl From<&EvidenceStatement> for Statement {
    fn from(value: &EvidenceStatement) -> Self {
        Statement {
            text: value.text.clone(),
            claim: value.claim.clone(),
            claim_id: value.claim_id.clone(),
            holder: value.holder.clone(),
            witnesses: value.witnesses.clone(),
        }
    }
}

/// The ruling lookup performed by the prove action.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "query", rename_all = "snake_case")]
pub enum RulingQuery {
    Holder {
        claim: String,
        claimed: String,
    },
    Speaker {
        statement: String,
        claimed: String,
    },
    Relation {
        kind: String,
        from: String,
        claimed_to: String,
    },
}

/// Serialisable mirror of the evidence crate's ruling verdict.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RulingVerdict {
    Confirmed,
    Swapped {
        claimed: String,
        actual: Vec<String>,
    },
    Absent,
    Unverifiable(String),
}

impl From<&EvidenceRulingVerdict> for RulingVerdict {
    fn from(value: &EvidenceRulingVerdict) -> Self {
        match value {
            EvidenceRulingVerdict::Confirmed => Self::Confirmed,
            EvidenceRulingVerdict::Swapped { claimed, actual } => Self::Swapped {
                claimed: claimed.clone(),
                actual: actual.clone(),
            },
            EvidenceRulingVerdict::Absent => Self::Absent,
            EvidenceRulingVerdict::Unverifiable(reason) => Self::Unverifiable(reason.clone()),
        }
    }
}

/// One ruling check with the documents read and missing at its pin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RulingCheck {
    pub verdict: RulingVerdict,
    pub documents_read: Vec<String>,
    pub missing_documents: Vec<String>,
}

impl From<&EvidenceRulingCheck> for RulingCheck {
    fn from(value: &EvidenceRulingCheck) -> Self {
        Self {
            verdict: RulingVerdict::from(&value.verdict),
            documents_read: value.documents_read.clone(),
            missing_documents: value.missing_documents.clone(),
        }
    }
}

/// The resolved identity and relation rulings at one pin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RulingsReply {
    pub at: CorpusRef,
    pub graph_recorded: bool,
    pub identity: Identity,
    pub decisions: Decisions,
    pub kinds: Kinds,
    pub coverage: DocumentCoverage,
}

/// The result of proving one holder, speaker or relation ruling.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProveReply {
    pub at: CorpusRef,
    pub graph_recorded: bool,
    pub verdict: RulingVerdict,
    pub documents_read: Vec<String>,
    pub missing_documents: Vec<String>,
    pub coverage: DocumentCoverage,
}

/// Serialisable mirror of one statement's reopening outcome.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatementReopening {
    Reopened,
    Partial { reopened: usize, total: usize },
    Failed { total: usize },
    NoWitnesses,
}

impl From<&Reopening> for StatementReopening {
    fn from(value: &Reopening) -> Self {
        match value {
            Reopening::Reopened => Self::Reopened,
            Reopening::Partial { reopened, total } => Self::Partial {
                reopened: *reopened,
                total: *total,
            },
            Reopening::Failed { total } => Self::Failed { total: *total },
            Reopening::NoWitnesses => Self::NoWitnesses,
        }
    }
}

/// One witness result with its reopened quote and independent-origin flag.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WitnessResult {
    pub locator: Citation,
    pub citation: CitationCheck,
    pub quote: Option<String>,
    pub origin: Option<String>,
    pub text_hash: Option<String>,
    pub custody: Option<Custody>,
    pub support: SemanticSupport,
    pub independent: bool,
    pub duplicate_of: Option<usize>,
}

/// One conflict found while assessing a statement.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatementConflict {
    CitationInvalid {
        witness: usize,
        reason: String,
    },
    ValueContradicted {
        witness: usize,
        asserted: Fact,
        found: Vec<Fact>,
    },
    WitnessesDisagree {
        supporting: Vec<usize>,
        contradicting: Vec<usize>,
    },
    HolderMismatch {
        claimed: String,
        actual: Vec<String>,
    },
    HolderAbsent {
        claimed: String,
    },
}

impl From<&Conflict> for StatementConflict {
    fn from(value: &Conflict) -> Self {
        match value {
            Conflict::CitationInvalid { witness, reason } => Self::CitationInvalid {
                witness: *witness,
                reason: reason.clone(),
            },
            Conflict::ValueContradicted {
                witness,
                asserted,
                found,
            } => Self::ValueContradicted {
                witness: *witness,
                asserted: asserted.clone(),
                found: found.clone(),
            },
            Conflict::WitnessesDisagree {
                supporting,
                contradicting,
            } => Self::WitnessesDisagree {
                supporting: supporting.clone(),
                contradicting: contradicting.clone(),
            },
            Conflict::HolderMismatch { claimed, actual } => Self::HolderMismatch {
                claimed: claimed.clone(),
                actual: actual.clone(),
            },
            Conflict::HolderAbsent { claimed } => Self::HolderAbsent {
                claimed: claimed.clone(),
            },
        }
    }
}

/// Which part of a statement could not be verified.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnverifiablePortion {
    Witness(usize),
    Support,
    Holder,
    Statement,
}

impl From<&Portion> for UnverifiablePortion {
    fn from(value: &Portion) -> Self {
        match value {
            Portion::Witness(index) => Self::Witness(*index),
            Portion::Support => Self::Support,
            Portion::Holder => Self::Holder,
            Portion::Statement => Self::Statement,
        }
    }
}

/// One portion that could not be verified and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Unverifiable {
    pub portion: UnverifiablePortion,
    pub reason: String,
}

/// One witness that repeated an earlier origin or text hash.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DuplicateWitness {
    pub witness: usize,
    pub of: usize,
    pub origin: String,
}

/// Independent origins credited for one statement.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Corroboration {
    pub independent: usize,
    pub origins: Vec<String>,
    pub duplicates: Vec<DuplicateWitness>,
}

/// The full check of one presented statement.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatementResult {
    pub text: String,
    pub claim: Option<Fact>,
    pub holder_claimed: Option<String>,
    pub locators: Vec<Citation>,
    pub witnesses: Vec<WitnessResult>,
    pub reopening: StatementReopening,
    pub support: SemanticSupport,
    pub holder: Option<RulingCheck>,
    pub conflicts: Vec<StatementConflict>,
    pub unverifiable: Vec<Unverifiable>,
    pub missing_coverage: Vec<String>,
    pub corroboration: Corroboration,
}

impl From<&EvidenceStatementResult> for StatementResult {
    fn from(value: &EvidenceStatementResult) -> Self {
        Self {
            text: value.text.clone(),
            claim: value.claim.clone(),
            holder_claimed: value.holder_claimed.clone(),
            locators: value.locators.clone(),
            witnesses: value
                .witnesses
                .iter()
                .map(|witness| WitnessResult {
                    locator: witness.locator.clone(),
                    citation: witness.citation.clone(),
                    quote: witness.quote.clone(),
                    origin: witness.origin.clone(),
                    text_hash: witness.text_hash.clone(),
                    custody: witness.custody.clone(),
                    support: witness.support.clone(),
                    independent: witness.independent,
                    duplicate_of: witness.duplicate_of,
                })
                .collect(),
            reopening: StatementReopening::from(&value.reopening),
            support: value.support.clone(),
            holder: value.holder.as_ref().map(RulingCheck::from),
            conflicts: value
                .conflicts
                .iter()
                .map(StatementConflict::from)
                .collect(),
            unverifiable: value
                .unverifiable
                .iter()
                .map(|item| Unverifiable {
                    portion: UnverifiablePortion::from(&item.portion),
                    reason: item.reason.clone(),
                })
                .collect(),
            missing_coverage: value.missing_coverage.clone(),
            corroboration: Corroboration {
                independent: value.corroboration.independent,
                origins: value.corroboration.origins.clone(),
                duplicates: value
                    .corroboration
                    .duplicates
                    .iter()
                    .map(|duplicate| DuplicateWitness {
                        witness: duplicate.witness,
                        of: duplicate.of,
                        origin: duplicate.origin.clone(),
                    })
                    .collect(),
            },
        }
    }
}

/// The assessment of a sequence of statements at one pin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VerifyReply {
    pub at: CorpusRef,
    pub graph_recorded: bool,
    pub statements: Vec<StatementResult>,
    pub missing_coverage: Vec<String>,
    pub coverage: DocumentCoverage,
}

/// One statement value contradicted by a reopened witness.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Falsification {
    pub statement: usize,
    pub text: String,
    pub witness: Citation,
    pub quote: String,
    pub asserted: Fact,
    pub found: Vec<Fact>,
    pub reason: String,
}

impl From<&EvidenceFalsification> for Falsification {
    fn from(value: &EvidenceFalsification) -> Self {
        Self {
            statement: value.statement,
            text: value.text.clone(),
            witness: value.witness.clone(),
            quote: value.quote.clone(),
            asserted: value.asserted.clone(),
            found: value.found.clone(),
            reason: value.reason.clone(),
        }
    }
}

/// Falsification records beside the pin and coverage that produced them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FalsifyReply {
    pub at: CorpusRef,
    pub graph_recorded: bool,
    pub falsifications: Vec<Falsification>,
    pub missing_coverage: Vec<String>,
    pub coverage: DocumentCoverage,
}

/// A correction supplied by a client. Every witness must reopen at the pin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CorrectionInput {
    pub statement_index: usize,
    pub statement: EvidenceStatement,
    pub corrected: String,
    pub reason: String,
    pub witnesses: Vec<Citation>,
}

/// Serialisable mirror of the evidence crate's correction value.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CorrectionRecord {
    pub statement: usize,
    pub previous: String,
    pub corrected: String,
    pub reason: String,
    pub witnesses: Vec<Citation>,
}

impl From<&Correction> for CorrectionRecord {
    fn from(value: &Correction) -> Self {
        Self {
            statement: value.statement,
            previous: value.previous.clone(),
            corrected: value.corrected.clone(),
            reason: value.reason.clone(),
            witnesses: value.witnesses.clone(),
        }
    }
}

/// One correction kept with its pinned original statement.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecordedCorrection {
    pub at: CorpusRef,
    pub statement_index: usize,
    pub statement: EvidenceStatement,
    pub correction: CorrectionRecord,
}

/// The single atomic correction journal.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CorrectionJournal {
    pub version: u32,
    pub entries: Vec<RecordedCorrection>,
}

impl Default for CorrectionJournal {
    fn default() -> Self {
        Self {
            version: 1,
            entries: Vec::new(),
        }
    }
}

impl CorrectionJournal {
    /// Read and validate an existing journal. Missing or damaged files are
    /// errors, never an empty journal.
    pub fn load(path: &Path) -> Result<Self> {
        let data =
            fs::read(path).with_context(|| format!("correction journal {}", path.display()))?;
        let journal: Self = serde_json::from_slice(&data)
            .with_context(|| format!("invalid correction journal {}", path.display()))?;
        journal.validate()?;
        Ok(journal)
    }

    /// Check the journal version, every entry's pin and its witnesses.
    pub fn validate(&self) -> Result<()> {
        ensure!(self.version == 1, "unsupported correction journal version");
        for entry in &self.entries {
            validate_entry(entry)?;
        }
        Ok(())
    }

    /// Append one entry under a journal lock and atomically replace the file.
    pub fn record(path: &Path, entry: RecordedCorrection) -> Result<Self> {
        validate_entry(&entry)?;
        let _guard = lock_journal(path)?;
        let mut journal = if path.try_exists()? {
            Self::load(path)?
        } else {
            Self::default()
        };
        journal.entries.push(entry);
        journal.validate()?;
        publish(path, &journal)?;
        Ok(journal)
    }
}

fn validate_entry(entry: &RecordedCorrection) -> Result<()> {
    ensure!(
        entry.correction.statement == entry.statement_index,
        "correction statement index does not match its statement"
    );
    ensure!(
        entry.correction.previous == entry.statement.text,
        "correction previous text does not match its statement"
    );
    ensure!(
        !entry.correction.reason.trim().is_empty(),
        "correction needs a reason"
    );
    ensure!(
        !entry.correction.witnesses.is_empty(),
        "correction needs at least one witness"
    );
    for witness in entry
        .statement
        .witnesses
        .iter()
        .chain(entry.correction.witnesses.iter())
    {
        ensure!(
            witness.at == entry.at,
            "correction witness is pinned to {}@{} instead of {}@{}",
            witness.at.corpus,
            witness.at.revision,
            entry.at.corpus,
            entry.at.revision
        );
    }
    Ok(())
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
        .with_context(|| format!("correction journal lock {}", path.display()))?;
    ceek_corpus::WriterLock::acquire(lock).context("correction journal already in use")
}

fn publish(path: &Path, journal: &CorrectionJournal) -> Result<()> {
    let dir = parent(path);
    fs::create_dir_all(dir)?;
    let mut staged = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer_pretty(&mut staged, journal)?;
    staged.write_all(b"\n")?;
    staged.as_file().sync_all()?;
    staged.persist(path)?;
    File::open(dir)?.sync_all()?;
    Ok(())
}

/// How a recorded correction stands against the current revision.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CorrectionState {
    Current,
    Archived,
    NeedsReview,
}

/// One correction in the history, with its state against CURRENT.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CorrectionHistoryEntry {
    pub index: usize,
    pub recorded: RecordedCorrection,
    pub state: CorrectionState,
    pub source_changed: bool,
}

/// The verified correction journal at the current pin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CorrectionHistoryReply {
    pub at: CorpusRef,
    pub entries: Vec<CorrectionHistoryEntry>,
    pub coverage: DocumentCoverage,
}

/// The reply to recording one correction.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CorrectionReply {
    pub at: CorpusRef,
    pub entry: RecordedCorrection,
    pub journal: CorrectionJournal,
    pub coverage: DocumentCoverage,
}

/// Record one correction against an already opened pinned snapshot. Every
/// witness is reopened before the journal is atomically replaced.
pub fn record_correction(
    path: &Path,
    snapshot: &Snapshot,
    input: CorrectionInput,
) -> Result<CorrectionReply> {
    ensure!(!input.reason.trim().is_empty(), "correction needs a reason");
    ensure!(
        !input.witnesses.is_empty(),
        "correction needs at least one witness"
    );
    let at = snapshot.reference().clone();
    for witness in input
        .statement
        .witnesses
        .iter()
        .chain(input.witnesses.iter())
    {
        ensure!(
            witness.at == at,
            "correction witness is pinned to {}@{} instead of {}@{}",
            witness.at.corpus,
            witness.at.revision,
            at.corpus,
            at.revision
        );
        snapshot.reopen(witness).map_err(|error| {
            anyhow::anyhow!("correction witness does not reopen at its pin: {error}")
        })?;
    }
    let statement = Statement::from(&input.statement);
    let correction = sentences::correction(
        input.statement_index,
        &statement,
        input.corrected,
        input.reason,
        input.witnesses,
    );
    let entry = RecordedCorrection {
        at: at.clone(),
        statement_index: input.statement_index,
        statement: input.statement,
        correction: CorrectionRecord::from(&correction),
    };
    let journal = CorrectionJournal::record(path, entry.clone())?;
    Ok(CorrectionReply {
        at,
        entry,
        journal,
        coverage: document_coverage(snapshot),
    })
}

fn verify_recorded(store: &ceek_corpus::Store, entry: &RecordedCorrection) -> Result<()> {
    let snapshot = store.open(&entry.at)?;
    for witness in entry
        .statement
        .witnesses
        .iter()
        .chain(entry.correction.witnesses.iter())
    {
        snapshot.reopen(witness).map_err(|error| {
            anyhow::anyhow!(
                "correction does not match its pin {}@{}: {error}",
                entry.at.corpus,
                entry.at.revision
            )
        })?;
    }
    Ok(())
}

/// Verify every recorded correction against its own pin, then classify it
/// against CURRENT. A forged journal entry is refused before any use.
pub fn history(store: &ceek_corpus::Store, path: &Path) -> Result<CorrectionHistoryReply> {
    let journal = CorrectionJournal::load(path)?;
    let current = store.current()?;
    let at = current.reference().clone();
    let mut entries = Vec::with_capacity(journal.entries.len());
    for (index, recorded) in journal.entries.into_iter().enumerate() {
        verify_recorded(store, &recorded)?;
        let source_changed = recorded
            .statement
            .witnesses
            .iter()
            .chain(recorded.correction.witnesses.iter())
            .any(|witness| {
                let mut repinned = witness.clone();
                repinned.at = at.clone();
                current.reopen(&repinned).is_err()
            });
        let state = if recorded.at == at {
            CorrectionState::Current
        } else if source_changed {
            CorrectionState::NeedsReview
        } else {
            CorrectionState::Archived
        };
        entries.push(CorrectionHistoryEntry {
            index,
            recorded,
            state,
            source_changed,
        });
    }
    Ok(CorrectionHistoryReply {
        at,
        entries,
        coverage: document_coverage(&current),
    })
}

/// The production `Rulings` view over one pinned snapshot. `graph_recorded`
/// comes from the revision manifest, so a v1 package with no graph layer is
/// never mistaken for an empty ruling set.
pub struct SnapshotRulings<'a> {
    snapshot: &'a Snapshot,
    graph_recorded: bool,
}

impl<'a> SnapshotRulings<'a> {
    pub fn new(snapshot: &'a Snapshot, graph_recorded: bool) -> Self {
        Self {
            snapshot,
            graph_recorded,
        }
    }
}

impl Rulings for SnapshotRulings<'_> {
    fn graph_recorded(&self) -> bool {
        self.graph_recorded
    }

    fn declares_relation(&self, kind: &str) -> bool {
        self.snapshot.kinds().relations.contains(kind)
    }

    fn read_documents(&self) -> Vec<String> {
        self.snapshot
            .documents()
            .iter()
            .filter(|doc| !self.snapshot.recipe().deferred.contains(&doc.id))
            .map(|doc| doc.id.clone())
            .collect()
    }

    fn missing_documents(&self) -> Vec<String> {
        self.snapshot
            .documents()
            .iter()
            .filter(|doc| self.snapshot.recipe().deferred.contains(&doc.id))
            .map(|doc| doc.id.clone())
            .collect()
    }

    fn holders_of(&self, claim: &str) -> Vec<String> {
        self.snapshot
            .identity()
            .holders_of(claim)
            .into_iter()
            .map(String::from)
            .collect()
    }

    fn speakers_of(&self, statement: &str) -> Vec<String> {
        self.snapshot
            .identity()
            .speakers_of(statement)
            .into_iter()
            .map(String::from)
            .collect()
    }

    fn edges_from(&self, kind: &str, from: &str) -> Vec<String> {
        self.snapshot
            .identity()
            .edges_from(kind, from)
            .into_iter()
            .map(|relation| relation.edge.to.clone())
            .collect()
    }
}

/// One record offered to alignment, bound to a pinned document by the host.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AlignRecordInput {
    pub document: String,
    #[serde(default)]
    pub fields: BTreeMap<String, ceek_records::Value>,
    #[serde(default)]
    pub anchor: Option<ceek_records::TextAnchor>,
}

/// The two pinned record lists and the explicit alignment specification.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AlignInput {
    pub left: Vec<AlignRecordInput>,
    pub right: Vec<AlignRecordInput>,
    pub spec: ceek_records::AlignSpec,
}

/// One aligned side retaining its provenance, fields, anchor and exact
/// citation. Field-only sides have no anchor and therefore no citation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AlignSide {
    pub provenance: ceek_records::Provenance,
    pub fields: BTreeMap<String, ceek_records::Value>,
    pub anchor: Option<ceek_records::TextAnchor>,
    pub citation: Option<Citation>,
}

impl AlignSide {
    pub fn from_retained(retained: &Retained, citation: Option<Citation>) -> Self {
        Self {
            provenance: retained.provenance.clone(),
            fields: retained.fields.clone(),
            anchor: retained.anchor.clone(),
            citation,
        }
    }
}

/// One alignment candidate with its exact reopenable sides.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AlignedCandidate {
    pub classification: ceek_records::Classification,
    pub left: Option<AlignSide>,
    pub right: Option<AlignSide>,
    pub differences: Vec<ceek_records::Difference>,
    pub reason: Option<String>,
}

/// Alignment over two pinned revisions, returning both pins and every side's
/// exact citation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AlignReply {
    pub left_at: CorpusRef,
    pub right_at: CorpusRef,
    pub candidates: Vec<AlignedCandidate>,
}
