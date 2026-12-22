//! Host-driven investigation over pinned local corpora and consented
//! acquisition.
//!
//! An investigation composes the pure question planner, an explicitly pinned
//! [`Estate`] survey, the consent-bound [`Acquirer`] and explicit model and
//! judge adapters. Every committed step is written to `checkpoint.json` with a
//! digest, every local and external debit is recorded once, and fetched
//! originals are admitted into an immutable local corpus pin before any row is
//! reported. Parent and child reports are exported only after the committed
//! steps replay against their pins and every citation reopens at its own pin.
//! Reuse copies the pinned admitted originals into a new local corpus so a
//! follow-up stays offline after the original sources move away.
use crate::acquisition::{
    Acquirer, AcquisitionError, Budget as AcquisitionBudget, FetchPort, FetchRequest, Original,
    Provenance, ReleaseClass, SearchPort, SearchRequest,
};
use ceek_corpus::{Recipe, Snapshot, Store};
use ceek_records::Reader;
use ceek_research::{
    Acquisition, AuditedClaim, Budget, ChildPlan, Claim, DraftClaim, Estate, EstateOutcome,
    EstateSurvey, EvidenceRow, JudgeDecision, Ontology, Parent, Plan, ProposedSubquestion,
    QuestionAudit, QuestionPlan, QuestionProposal, RejectedDraft, RejectedTarget, ResearchPort,
    SubquestionPlan, Verdict, audit_drafts, plan_question,
};
use corpus_protocol::{
    Answer, Citation, CorpusRef, Custody, Document, Fact, Passage, Query, Read, Refusal, Row,
    SemanticSupport,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
};

/// The checkpoint file written inside an investigation directory.
pub const CHECKPOINT_FILE: &str = "checkpoint.json";
const ADMITTED_DIR: &str = "admitted";
const CHECKPOINT_VERSION: u32 = 1;

/// A pinned local read port and the highest custody it holds. A Personal
/// source prevents a constrained query from leaving as PublicWeb.
pub struct LocalSource<'a> {
    pub port: &'a dyn ResearchPort,
    pub custody: Custody,
}

/// An explicit reader for model-read admitted documents. Rule recipes need
/// none; a model recipe requires the reader and its declared stamp.
#[derive(Clone, Copy)]
pub struct AdmittedReader<'a> {
    pub reader: &'a dyn Reader,
    pub stamp: &'a str,
}

/// The untrusted model boundary: it proposes typed subquestions and drafts,
/// never truth. Drafts are checked against reopened evidence before audit.
pub trait Model {
    fn propose_questions(
        &self,
        question: &str,
        ontology: &Ontology,
    ) -> Result<Vec<ProposedSubquestion>, Refusal>;
    fn propose_drafts(&self, request: &DraftRequest<'_>) -> Result<Vec<DraftClaim>, Refusal>;
}

/// What the model sees when proposing drafts: the question, ontology,
/// accepted subquestion plan and evidence rebuilt from reopened passages.
pub struct DraftRequest<'a> {
    pub question: &'a str,
    pub ontology: &'a Ontology,
    pub subquestions: &'a [SubquestionPlan],
    pub evidence: &'a [EvidenceRow],
}

/// The explicit judge adapter. Its identity must be nonblank; `None` means no
/// decision, which can never pass a claim.
pub trait Judge {
    fn identity(&self) -> &str;
    fn judge(
        &self,
        draft: &DraftClaim,
        witness: &Citation,
        fact: &Fact,
        passage: &Passage,
    ) -> Result<Option<SemanticSupport>, Refusal>;
}

/// Investigation limits, scope and admitted-corpus reading recipe.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub question: String,
    pub ontology: Ontology,
    pub recipe: Recipe,
    pub budget: Budget,
    pub acquisition_budget: AcquisitionBudget,
    pub scope: String,
    pub release: ReleaseClass,
    pub admitted_corpus: String,
    pub search_limit: usize,
    pub hits_per_search: usize,
}

impl Config {
    /// Build a config from the recipe whose ontology and rules read admitted
    /// material. External acquisition starts local-only with zero debits.
    pub fn new(question: impl Into<String>, recipe: Recipe, budget: Budget) -> Self {
        let ontology = ontology_from_recipe(&recipe);
        Self {
            question: question.into(),
            ontology,
            recipe,
            budget,
            acquisition_budget: AcquisitionBudget::default(),
            scope: "investigation".into(),
            release: ReleaseClass::PublicWeb,
            admitted_corpus: "admitted".into(),
            search_limit: 5,
            hits_per_search: 1,
        }
    }
}

/// A committed step after which a caller may pause. The checkpoint already
/// contains the step and its debit when the pause closure sees it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Step {
    Proposed,
    Planned {
        round: usize,
        targets: usize,
    },
    Searched {
        round: usize,
        target: usize,
        hits: usize,
    },
    Fetched {
        round: usize,
        target: usize,
        origin: String,
        pin: CorpusRef,
    },
    AcquisitionDone {
        round: usize,
    },
    Drafted {
        drafts: usize,
    },
    Judged {
        draft: String,
        witness: String,
        support: Option<SemanticSupport>,
    },
    Audited {
        claims: usize,
        rejected: usize,
    },
    Finished,
}

/// Result of one run or resume pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunStatus {
    pub finished: bool,
    pub paused: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    Propose,
    Rounds,
    Draft,
    Judge,
    Audit,
    Done,
}

/// An admitted original and the immutable corpus revision that holds it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdmittedSource {
    pub document: Document,
    pub provenance: Provenance,
    pub pin: CorpusRef,
}

/// One committed external search and its hit URLs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommittedSearch {
    pub round: usize,
    pub target: usize,
    pub query: Query,
    pub hits: Vec<String>,
}

/// One committed external fetch, its admitted original and its pinned rows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommittedFetch {
    pub round: usize,
    pub target: usize,
    pub url: String,
    pub origin: String,
    pub sha256: String,
    pub length: usize,
    pub document_id: String,
    pub pin: CorpusRef,
    pub rows: Vec<Row>,
}

/// Cursor of the stepwise external acquisition of one child plan.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AcquisitionCursor {
    pub target_index: usize,
    pub external_searches: usize,
    pub external_fetches: usize,
    pub hits: Vec<String>,
    pub hit_index: usize,
    pub done: bool,
}

/// One parent-bound child round and everything it committed.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChildState {
    pub outcome: EstateOutcome,
    pub acquisition: Option<AcquisitionCursor>,
    pub searches: Vec<CommittedSearch>,
    pub fetches: Vec<CommittedFetch>,
    pub done: bool,
}

/// Durable investigation state. The checkpoint stores this value with a
/// digest of its serialized bytes.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct State {
    pub config: Config,
    pub local_pins: Vec<CorpusRef>,
    pub proposal: Option<QuestionProposal>,
    pub plan: Option<QuestionPlan>,
    pub parent: Parent,
    pub children: Vec<ChildState>,
    pub admitted: Vec<AdmittedSource>,
    pub admitted_pin: Option<CorpusRef>,
    pub acquisition_spent: AcquisitionBudget,
    pub judge: Option<String>,
    pub decisions: Vec<JudgeDecision>,
    pub audit: Option<QuestionAudit>,
    pub phase: Phase,
    pub judge_cursor: usize,
    pub failure: Option<String>,
    pub finished: bool,
}

/// A compact admitted-origin record in the exported parent report.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdmittedSummary {
    pub document: String,
    pub origin: String,
    pub custody: Custody,
    pub sha256: String,
    pub length: usize,
    pub pin: CorpusRef,
}

/// The exported parent report, built only from replay-verified values.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParentReport {
    pub question: String,
    pub pins: Vec<CorpusRef>,
    pub budget: Budget,
    pub remaining: Budget,
    pub acquisition_budget: AcquisitionBudget,
    pub acquisition_spent: AcquisitionBudget,
    pub release: ReleaseClass,
    pub admitted: Vec<AdmittedSummary>,
    pub claims: Vec<AuditedClaim>,
    pub gaps: Vec<String>,
    pub unresolved: Vec<String>,
    pub rejected_targets: Vec<RejectedTarget>,
    pub rejected_drafts: Vec<RejectedDraft>,
    pub subquestions: Vec<SubquestionPlan>,
    pub judge: Option<String>,
}

/// One child round's report, carrying its own plan, surveys and committed
/// acquisition steps.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChildReport {
    pub plan: Plan,
    pub parent: String,
    pub pins: Vec<CorpusRef>,
    pub surveys: Vec<EstateSurvey>,
    pub gaps: Vec<String>,
    pub acquisition_requested: bool,
    pub acquired: Vec<Row>,
    pub searches: Vec<CommittedSearch>,
    pub fetches: Vec<CommittedFetch>,
}

/// Parent and child reports exported together after verification.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InvestigationReport {
    pub parent: ParentReport,
    pub children: Vec<ChildReport>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Checkpoint {
    version: u32,
    checksum: String,
    state: State,
}

/// A live investigation holding its directory lock and durable state.
pub struct Investigation {
    dir: PathBuf,
    state: State,
    _lock: ceek_corpus::WriterLock,
}

struct SnapshotPort<'a>(&'a Snapshot);
impl Read for SnapshotPort<'_> {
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
impl ResearchPort for SnapshotPort<'_> {
    fn support(&self, claim: &Fact, passage: &Passage) -> SemanticSupport {
        ceek_evidence::support(passage, claim)
    }
}

struct DynReader<'a>(&'a dyn Reader);
impl Reader for DynReader<'_> {
    fn read(&self, doc: &Document) -> Result<Vec<ceek_records::Finding>, Refusal> {
        self.0.read(doc)
    }
}

struct NoAcquisition;
impl Acquisition for NoAcquisition {
    fn acquire(&mut self, _child: &ChildPlan, _gaps: &[String]) -> Result<Vec<Row>, Refusal> {
        Ok(Vec::new())
    }
}

struct RecordedAcquisition {
    rows: Vec<Row>,
    calls: usize,
}
impl Acquisition for RecordedAcquisition {
    fn acquire(&mut self, _child: &ChildPlan, _gaps: &[String]) -> Result<Vec<Row>, Refusal> {
        self.calls += 1;
        Ok(self.rows.clone())
    }
}

fn invalid(message: impl Into<String>) -> Refusal {
    Refusal::Invalid(message.into())
}

fn io_err(context: &str, error: impl std::fmt::Display) -> Refusal {
    invalid(format!("{context}: {error}"))
}

fn ontology_from_recipe(recipe: &Recipe) -> Ontology {
    Ontology {
        fields: recipe
            .ontology
            .fields
            .iter()
            .map(|(name, cardinality)| {
                let value = match cardinality {
                    ceek_records::Cardinality::One => ceek_research::Cardinality::One,
                    ceek_records::Cardinality::Many => ceek_research::Cardinality::Many,
                };
                (name.clone(), value)
            })
            .collect(),
    }
}

fn validate_config(config: &Config, sources: &[LocalSource<'_>]) -> Result<(), Refusal> {
    if config.question.trim().is_empty() {
        return Err(invalid("a question is required"));
    }
    if config.ontology.fields.is_empty() {
        return Err(invalid("the ontology declares no fields"));
    }
    if config.ontology != ontology_from_recipe(&config.recipe) {
        return Err(invalid(
            "the config ontology does not match the admitted reading recipe",
        ));
    }
    if config.budget.rounds == 0 {
        return Err(invalid("at least one round is required"));
    }
    if config.scope.trim().is_empty() {
        return Err(invalid("an acquisition scope is required"));
    }
    if config.admitted_corpus.trim().is_empty() {
        return Err(invalid("an admitted corpus name is required"));
    }
    if matches!(config.release, ReleaseClass::Unknown) {
        return Err(invalid("unknown release class never releases"));
    }
    if config.search_limit == 0 || config.hits_per_search == 0 {
        return Err(invalid("search limits must be positive"));
    }
    let mut names = BTreeSet::new();
    for source in sources {
        let pin = source.port.reference();
        if pin.corpus.trim().is_empty() {
            return Err(invalid("corpus has no name"));
        }
        if !names.insert(pin.corpus.clone()) {
            return Err(invalid(format!("duplicate corpus {}", pin.corpus)));
        }
        if pin.corpus == config.admitted_corpus {
            return Err(invalid(format!(
                "admitted corpus name {} collides with a local source",
                config.admitted_corpus
            )));
        }
    }
    Ok(())
}

fn digest_state(state: &State) -> Result<String, Refusal> {
    let bytes = serde_json::to_vec(state).map_err(|e| io_err("encode state", e))?;
    Ok(format!("{:x}", Sha256::digest(&bytes)))
}

fn save_checkpoint(dir: &Path, state: &State) -> Result<(), Refusal> {
    let checkpoint = Checkpoint {
        version: CHECKPOINT_VERSION,
        checksum: digest_state(state)?,
        state: state.clone(),
    };
    let mut file =
        tempfile::NamedTempFile::new_in(dir).map_err(|e| io_err("checkpoint temp", e))?;
    serde_json::to_writer_pretty(&mut file, &checkpoint)
        .map_err(|e| io_err("write checkpoint", e))?;
    file.write_all(b"\n")
        .map_err(|e| io_err("write checkpoint", e))?;
    file.as_file()
        .sync_all()
        .map_err(|e| io_err("sync checkpoint", e))?;
    file.persist(dir.join(CHECKPOINT_FILE))
        .map_err(|e| io_err("publish checkpoint", e))?;
    File::open(dir)
        .and_then(|dir| dir.sync_all())
        .map_err(|e| io_err("sync investigation directory", e))?;
    Ok(())
}

fn load_checkpoint(dir: &Path) -> Result<State, Refusal> {
    let bytes = fs::read(dir.join(CHECKPOINT_FILE))
        .map_err(|e| io_err("missing investigation checkpoint", e))?;
    let checkpoint: Checkpoint = serde_json::from_slice(&bytes)
        .map_err(|e| io_err("invalid investigation checkpoint", e))?;
    if checkpoint.version != CHECKPOINT_VERSION
        || checkpoint.checksum != digest_state(&checkpoint.state)?
    {
        return Err(invalid("unsupported or damaged investigation checkpoint"));
    }
    Ok(checkpoint.state)
}

fn lock_dir(dir: &Path) -> Result<ceek_corpus::WriterLock, Refusal> {
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("run.lock"))
        .map_err(|e| io_err("investigation lock", e))?;
    ceek_corpus::WriterLock::acquire(file).map_err(|_| invalid("investigation already in use"))
}

fn verify_local_pins(state: &State, sources: &[LocalSource<'_>]) -> Result<(), Refusal> {
    let pins: Vec<CorpusRef> = sources
        .iter()
        .map(|source| source.port.reference().clone())
        .collect();
    if pins != state.local_pins {
        return Err(invalid("local source pins do not match the investigation"));
    }
    Ok(())
}

impl Investigation {
    /// Start a fresh investigation directory from explicitly pinned local
    /// sources. The initial checkpoint is durable before the first model call.
    pub fn begin(dir: &Path, config: Config, sources: &[LocalSource<'_>]) -> Result<Self, Refusal> {
        validate_config(&config, sources)?;
        let local_pins: Vec<CorpusRef> = sources
            .iter()
            .map(|source| source.port.reference().clone())
            .collect();
        fs::create_dir(dir)
            .map_err(|_| invalid("a new investigation requires a fresh directory"))?;
        let lock = lock_dir(dir)?;
        let state = State {
            parent: question_parent(&config.question, &local_pins, &config.budget),
            config,
            local_pins,
            proposal: None,
            plan: None,
            children: Vec::new(),
            admitted: Vec::new(),
            admitted_pin: None,
            acquisition_spent: AcquisitionBudget::default(),
            judge: None,
            decisions: Vec::new(),
            audit: None,
            phase: Phase::Propose,
            judge_cursor: 0,
            failure: None,
            finished: false,
        };
        save_checkpoint(dir, &state)?;
        Ok(Self {
            dir: dir.to_path_buf(),
            state,
            _lock: lock,
        })
    }

    /// Reopen a saved investigation after an interruption. The supplied local
    /// pins must match the committed ones exactly.
    pub fn resume(dir: &Path, sources: &[LocalSource<'_>]) -> Result<Self, Refusal> {
        let lock = lock_dir(dir)?;
        let state = load_checkpoint(dir)?;
        verify_local_pins(&state, sources)?;
        Ok(Self {
            dir: dir.to_path_buf(),
            state,
            _lock: lock,
        })
    }

    /// The committed state, including budgets, admitted pins and steps.
    pub fn state(&self) -> &State {
        &self.state
    }

    /// Run committed steps until finished or `pause` returns true after a
    /// committed step. Every step is persisted before the pause is observed.
    #[allow(clippy::too_many_arguments)]
    pub fn run(
        &mut self,
        sources: &[LocalSource<'_>],
        model: &dyn Model,
        judge: Option<&dyn Judge>,
        acquirer: &mut Acquirer,
        reader: Option<AdmittedReader<'_>>,
        mut pause: impl FnMut(&Step) -> bool,
    ) -> Result<RunStatus, Refusal> {
        verify_local_pins(&self.state, sources)?;
        if let Some(failure) = &self.state.failure {
            return Err(invalid(failure.clone()));
        }
        loop {
            match advance(
                &mut self.state,
                &self.dir,
                sources,
                model,
                judge,
                acquirer,
                reader,
            ) {
                Ok(None) => {
                    return Ok(RunStatus {
                        finished: self.state.finished,
                        paused: false,
                    });
                }
                Ok(Some(step)) => {
                    save_checkpoint(&self.dir, &self.state)?;
                    let finished = self.state.finished;
                    if pause(&step) {
                        return Ok(RunStatus {
                            finished,
                            paused: true,
                        });
                    }
                    if finished {
                        return Ok(RunStatus {
                            finished: true,
                            paused: false,
                        });
                    }
                }
                Err(error) => {
                    let _ = save_checkpoint(&self.dir, &self.state);
                    return Err(error);
                }
            }
        }
    }

    /// Replay the finished investigation against its pins, admitted originals
    /// and reopened citations without any network or model call.
    pub fn verify(&self, sources: &[LocalSource<'_>]) -> Result<(), Refusal> {
        verify_local_pins(&self.state, sources)?;
        verify_state(&self.state, &self.dir, sources)
    }

    /// Export the parent and each child report after replay and citation
    /// checks. Writes `parent-report.json`, `child-NN-report.json` and the
    /// combined `report.json` atomically.
    pub fn export(
        &self,
        sources: &[LocalSource<'_>],
        out: &Path,
    ) -> Result<InvestigationReport, Refusal> {
        self.verify(sources)?;
        let report = build_report(&self.state)?;
        fs::create_dir_all(out).map_err(|e| io_err("report directory", e))?;
        save_json(&out.join("parent-report.json"), &report.parent)?;
        for (index, child) in report.children.iter().enumerate() {
            save_json(
                &out.join(format!("child-{:02}-report.json", index + 1)),
                child,
            )?;
        }
        save_json(&out.join("report.json"), &report)?;
        Ok(report)
    }

    /// Verify a previously exported or received report against this finished
    /// investigation's replay and citations.
    pub fn verify_report(
        &self,
        sources: &[LocalSource<'_>],
        report: &InvestigationReport,
    ) -> Result<(), Refusal> {
        self.verify(sources)?;
        let expected = build_report(&self.state)?;
        if report != &expected {
            return Err(invalid("report does not match the verified investigation"));
        }
        Ok(())
    }

    /// Copy the pinned admitted originals into a new local corpus after replay
    /// and citation checks. A follow-up over the copy needs no original source
    /// and makes no web call when the admitted material suffices.
    pub fn reuse(&self, sources: &[LocalSource<'_>], dest: &Store) -> Result<Snapshot, Refusal> {
        self.verify(sources)?;
        let pin = self
            .state
            .admitted_pin
            .as_ref()
            .ok_or_else(|| invalid("no admitted sources"))?;
        let snapshot = Store::new(self.dir.join(ADMITTED_DIR))
            .open(pin)
            .map_err(|e| io_err("admitted snapshot", e))?;
        if snapshot.documents().is_empty() {
            return Err(invalid("no admitted sources"));
        }
        let docs = snapshot.documents().to_vec();
        let name = format!("saved-{}", digest_state(&self.state)?);
        dest.subset(&snapshot, name, docs)
            .map_err(|e| io_err("saved corpus", e))
    }
}

#[allow(clippy::too_many_arguments)]
fn question_parent(question: &str, pins: &[CorpusRef], budget: &Budget) -> Parent {
    Parent {
        question: question.to_string(),
        pins: pins.to_vec(),
        budget: budget.clone(),
    }
}

fn save_json(path: &Path, value: &impl Serialize) -> Result<(), Refusal> {
    let parent = path
        .parent()
        .ok_or_else(|| invalid("report path has no parent"))?;
    let mut file = tempfile::NamedTempFile::new_in(parent).map_err(|e| io_err("report temp", e))?;
    serde_json::to_writer_pretty(&mut file, value).map_err(|e| io_err("write report", e))?;
    file.write_all(b"\n")
        .map_err(|e| io_err("write report", e))?;
    file.as_file()
        .sync_all()
        .map_err(|e| io_err("sync report", e))?;
    file.persist(path)
        .map_err(|e| io_err("publish report", e))?;
    File::open(parent)
        .and_then(|dir| dir.sync_all())
        .map_err(|e| io_err("sync report directory", e))?;
    Ok(())
}

fn advance(
    state: &mut State,
    dir: &Path,
    sources: &[LocalSource<'_>],
    model: &dyn Model,
    judge: Option<&dyn Judge>,
    acquirer: &mut Acquirer,
    reader: Option<AdmittedReader<'_>>,
) -> Result<Option<Step>, Refusal> {
    loop {
        match state.phase {
            Phase::Propose => {
                let subquestions =
                    model.propose_questions(&state.config.question, &state.config.ontology)?;
                state.proposal = Some(QuestionProposal {
                    subquestions,
                    drafts: Vec::new(),
                });
                state.phase = Phase::Rounds;
                return Ok(Some(Step::Proposed));
            }
            Phase::Rounds => {
                if let Some(index) = state.children.len().checked_sub(1)
                    && !state.children[index].done
                {
                    if state.children[index].acquisition.is_none() {
                        if state.children[index].outcome.gaps.is_empty() {
                            state.children[index].done = true;
                            update_parent_pins(state);
                            continue;
                        }
                        let plan = &state.children[index].outcome.child.plan;
                        let surveyed = plan.searches.min(plan.targets.len());
                        state.children[index].acquisition = Some(AcquisitionCursor {
                            target_index: 0,
                            external_searches: plan.searches.saturating_sub(surveyed),
                            external_fetches: plan.fetches,
                            hits: Vec::new(),
                            hit_index: 0,
                            done: false,
                        });
                        continue;
                    }
                    if state.children[index]
                        .acquisition
                        .as_ref()
                        .is_some_and(|cursor| cursor.done)
                    {
                        state.children[index].done = true;
                        update_parent_pins(state);
                        continue;
                    }
                    let step = acquisition_step(state, dir, sources, acquirer, reader, index)?;
                    return Ok(Some(step));
                }
                match plan_round(state, dir, sources)? {
                    Some(step) => return Ok(Some(step)),
                    None => continue,
                }
            }
            Phase::Draft => {
                let subquestions = state
                    .plan
                    .as_ref()
                    .map(|plan| plan.subquestions.clone())
                    .unwrap_or_default();
                let evidence = collect_evidence(state, dir, sources)?;
                let drafts = model.propose_drafts(&DraftRequest {
                    question: &state.config.question,
                    ontology: &state.config.ontology,
                    subquestions: &subquestions,
                    evidence: &evidence,
                })?;
                let count = drafts.len();
                if let Some(proposal) = state.proposal.as_mut() {
                    proposal.drafts = drafts;
                }
                state.phase = Phase::Judge;
                state.judge_cursor = 0;
                return Ok(Some(Step::Drafted { drafts: count }));
            }
            Phase::Judge => {
                if let Some(judge) = judge {
                    let identity = judge.identity();
                    if identity.trim().is_empty() {
                        return Err(invalid("undeclared judge"));
                    }
                    if let Some(existing) = &state.judge
                        && existing != identity
                    {
                        return Err(invalid("judge identity changed during investigation"));
                    }
                    if state.judge.is_none() {
                        state.judge = Some(identity.to_string());
                    }
                }
                let pairs = witness_pairs(state);
                if judge.is_none() || state.judge_cursor >= pairs.len() {
                    state.phase = Phase::Audit;
                    continue;
                }
                let (draft_index, witness) = pairs[state.judge_cursor].clone();
                let draft = state
                    .proposal
                    .as_ref()
                    .and_then(|proposal| proposal.drafts.get(draft_index))
                    .cloned()
                    .ok_or_else(|| invalid("draft cursor outside proposal"))?;
                let evidence = collect_evidence(state, dir, sources)?;
                let support = if let Some(adapter) = judge {
                    if evidence
                        .iter()
                        .any(|entry| entry.row.cite == witness && entry.row.fact == draft.fact)
                    {
                        let passage = reopen_citation(state, dir, sources, &witness)?;
                        adapter.judge(&draft, &witness, &draft.fact, &passage)?
                    } else {
                        None
                    }
                } else {
                    None
                };
                if let Some(value) = support.clone() {
                    state.decisions.push(JudgeDecision {
                        draft: draft.id.clone(),
                        witness: witness.clone(),
                        support: value,
                    });
                }
                state.judge_cursor += 1;
                return Ok(Some(Step::Judged {
                    draft: draft.id,
                    witness: witness.document,
                    support,
                }));
            }
            Phase::Audit => {
                let evidence = collect_evidence(state, dir, sources)?;
                let audit = audit_state(state, &evidence)?;
                let claims = audit.claims.len();
                let rejected = audit.rejected.len();
                state.audit = Some(audit);
                state.phase = Phase::Done;
                return Ok(Some(Step::Audited { claims, rejected }));
            }
            Phase::Done => {
                if state.finished {
                    return Ok(None);
                }
                state.finished = true;
                return Ok(Some(Step::Finished));
            }
        }
    }
}

fn witness_pairs(state: &State) -> Vec<(usize, Citation)> {
    let mut seen = BTreeSet::new();
    let mut pairs = Vec::new();
    if let Some(proposal) = &state.proposal {
        for (index, draft) in proposal.drafts.iter().enumerate() {
            for witness in &draft.witnesses {
                if seen.insert((draft.id.clone(), witness.clone())) {
                    pairs.push((index, witness.clone()));
                }
            }
        }
    }
    pairs
}

fn update_parent_pins(state: &mut State) {
    let mut pins = state.local_pins.clone();
    if let Some(pin) = &state.admitted_pin {
        pins.push(pin.clone());
    }
    state.parent.pins = pins;
}

fn plan_round(
    state: &mut State,
    dir: &Path,
    sources: &[LocalSource<'_>],
) -> Result<Option<Step>, Refusal> {
    let admitted_pin = state.admitted_pin.clone();
    let store_snapshot = match &admitted_pin {
        Some(pin) => Some(
            Store::new(dir.join(ADMITTED_DIR))
                .open(pin)
                .map_err(|e| io_err("admitted snapshot", e))?,
        ),
        None => None,
    };
    let outcome = {
        let admitted_port = store_snapshot.as_ref().map(SnapshotPort);
        let mut ports: Vec<&dyn ResearchPort> = sources.iter().map(|source| source.port).collect();
        if let Some(port) = admitted_port.as_ref() {
            ports.push(port);
        }
        let estate = Estate::new(ports)?;
        if estate.pins() != state.parent.pins {
            state.parent.pins = estate.pins();
        }
        let evidence = collect_evidence(state, dir, sources)?;
        let committed: Vec<Query> = state
            .children
            .iter()
            .flat_map(|child| child.outcome.child.plan.targets.iter().cloned())
            .collect();
        let proposal = state
            .proposal
            .clone()
            .ok_or_else(|| invalid("missing proposal"))?;
        let plan = plan_question(
            &state.config.question,
            &proposal,
            &state.config.ontology,
            &evidence,
            &committed,
            &state.parent.budget,
        )?;
        let mut queries = Vec::new();
        for intent in &plan.intents {
            if !queries.contains(&intent.query) {
                queries.push(intent.query.clone());
            }
        }
        state.plan = Some(plan);
        if queries.is_empty()
            || state.parent.budget.rounds == 0
            || state.parent.budget.searches == 0
            || state.parent.budget.fetches == 0
        {
            state.phase = Phase::Draft;
            return Ok(None);
        }
        for query in &queries {
            check_release(state, query, sources)?;
        }
        let base = queries.len();
        let remaining = state.parent.budget.clone();
        let searches = if remaining.rounds <= 1 {
            remaining.searches
        } else {
            remaining
                .searches
                .div_ceil(remaining.rounds)
                .max(base)
                .min(remaining.searches)
        };
        let fetches = if remaining.rounds <= 1 {
            remaining.fetches
        } else {
            remaining
                .fetches
                .div_ceil(remaining.rounds)
                .max(1)
                .min(remaining.fetches)
        };
        let child_plan = Plan {
            question: state.config.question.clone(),
            targets: queries,
            searches,
            fetches,
            rounds: 1,
        };
        let mut no_acquisition = NoAcquisition;
        let outcome = estate.follow_up(&mut state.parent, child_plan, &mut no_acquisition)?;
        (outcome, base)
    };
    let (outcome, base) = outcome;
    state.children.push(ChildState {
        outcome,
        acquisition: None,
        searches: Vec::new(),
        fetches: Vec::new(),
        done: false,
    });
    Ok(Some(Step::Planned {
        round: state.children.len(),
        targets: base,
    }))
}

fn check_release(
    state: &State,
    target: &Query,
    sources: &[LocalSource<'_>],
) -> Result<(), Refusal> {
    if target.subject.is_some() || target.value.is_some() {
        let personal = sources
            .iter()
            .any(|source| matches!(source.custody, Custody::Personal))
            || state
                .admitted
                .iter()
                .any(|source| matches!(source.document.custody, Custody::Personal));
        if personal && !matches!(state.config.release, ReleaseClass::Personal) {
            return Err(invalid(
                "a constrained target from a Personal source requires a Personal release floor",
            ));
        }
    }
    Ok(())
}

fn query_text(target: &Query) -> String {
    let mut out = target.field.clone();
    if let Some(subject) = &target.subject {
        out.push_str(&format!(" subject {subject}"));
    }
    if let Some(value) = &target.value {
        out.push_str(&format!(" value {value}"));
    }
    out
}

fn add_spent(spent: &mut AcquisitionBudget, before: AcquisitionBudget, after: AcquisitionBudget) {
    spent.searches += after.searches.saturating_sub(before.searches);
    spent.fetches += after.fetches.saturating_sub(before.fetches);
}

fn acquisition_step(
    state: &mut State,
    dir: &Path,
    sources: &[LocalSource<'_>],
    acquirer: &mut Acquirer,
    reader: Option<AdmittedReader<'_>>,
    index: usize,
) -> Result<Step, Refusal> {
    let round = index + 1;
    let scope = state.config.scope.clone();
    let release = state.config.release;
    let search_limit = state.config.search_limit;
    let hits_per_search = state.config.hits_per_search;
    let acquisition_budget = state.config.acquisition_budget;
    let mut cursor = state.children[index]
        .acquisition
        .clone()
        .ok_or_else(|| invalid("missing acquisition cursor"))?;
    let targets = state.children[index].outcome.child.plan.targets.clone();
    let gaps = state.children[index].outcome.gaps.clone();
    let plan = state.children[index].outcome.child.plan.clone();
    let surveyed = plan.searches.min(plan.targets.len());

    loop {
        let can_fetch = !cursor.hits.is_empty()
            && cursor.hit_index < cursor.hits.len()
            && cursor.hit_index < hits_per_search
            && cursor.external_fetches > 0;
        if can_fetch {
            let url = cursor.hits[cursor.hit_index].clone();
            let target = targets
                .get(cursor.target_index)
                .cloned()
                .ok_or_else(|| invalid("acquisition target out of range"))?;
            check_release(state, &target, sources)?;
            if state.acquisition_spent.fetches >= acquisition_budget.fetches
                || acquirer.remaining().fetches == 0
            {
                let error = invalid("acquisition fetch budget exhausted");
                state.failure = Some(error.to_string());
                state.children[index].acquisition = Some(cursor);
                return Err(error);
            }
            let before = acquirer.spent();
            let result = acquirer.fetch(&FetchRequest {
                scope: scope.clone(),
                url: url.clone(),
                release,
            });
            let after = acquirer.spent();
            add_spent(&mut state.acquisition_spent, before, after);
            match result {
                Ok(original) => {
                    let (pin, rows, document_id) =
                        match admit_original(state, dir, &original, &target, reader) {
                            Ok(value) => value,
                            Err(error) => {
                                state.failure = Some(error.to_string());
                                state.children[index].acquisition = Some(cursor);
                                return Err(error);
                            }
                        };
                    cursor.hit_index += 1;
                    cursor.external_fetches -= 1;
                    let fetch = CommittedFetch {
                        round,
                        target: cursor.target_index,
                        url: url.clone(),
                        origin: original.provenance.origin.clone(),
                        sha256: original.provenance.sha256.clone(),
                        length: original.provenance.length,
                        document_id,
                        pin: pin.clone(),
                        rows: rows.clone(),
                    };
                    for row in rows {
                        if !state.children[index]
                            .outcome
                            .acquired
                            .iter()
                            .any(|existing| existing == &row)
                        {
                            state.children[index].outcome.acquired.push(row);
                        }
                    }
                    state.children[index].fetches.push(fetch);
                    state.children[index].acquisition = Some(cursor);
                    return Ok(Step::Fetched {
                        round,
                        target: state.children[index]
                            .fetches
                            .last()
                            .map_or(0, |fetch| fetch.target),
                        origin: original.provenance.origin,
                        pin,
                    });
                }
                Err(error) => {
                    let refusal = acquisition_error(error);
                    state.failure = Some(refusal.to_string());
                    state.children[index].acquisition = Some(cursor);
                    return Err(refusal);
                }
            }
        }
        if !cursor.hits.is_empty() {
            cursor.hits.clear();
            cursor.hit_index = 0;
            cursor.target_index += 1;
            continue;
        }
        let can_search = cursor.external_searches > 0 && cursor.target_index < targets.len();
        if can_search {
            let skip = cursor.target_index >= surveyed
                || !searchable_gap(&targets[cursor.target_index], &gaps);
            if skip {
                cursor.target_index += 1;
                continue;
            }
            let target = targets[cursor.target_index].clone();
            check_release(state, &target, sources)?;
            if state.acquisition_spent.searches >= acquisition_budget.searches {
                let error = invalid("acquisition search budget exhausted");
                state.failure = Some(error.to_string());
                state.children[index].acquisition = Some(cursor);
                return Err(error);
            }
            let before = acquirer.spent();
            let result = acquirer.search(&SearchRequest {
                scope: scope.clone(),
                query: query_text(&target),
                release,
                limit: search_limit,
            });
            let after = acquirer.spent();
            add_spent(&mut state.acquisition_spent, before, after);
            match result {
                Ok(response) => {
                    let hits: Vec<String> = response.hits.into_iter().map(|hit| hit.url).collect();
                    cursor.external_searches -= 1;
                    cursor.hits = hits.clone();
                    cursor.hit_index = 0;
                    state.children[index].searches.push(CommittedSearch {
                        round,
                        target: cursor.target_index,
                        query: target,
                        hits: hits.clone(),
                    });
                    state.children[index].acquisition = Some(cursor);
                    return Ok(Step::Searched {
                        round,
                        target: state.children[index]
                            .searches
                            .last()
                            .map_or(0, |search| search.target),
                        hits: hits.len(),
                    });
                }
                Err(error) => {
                    let refusal = acquisition_error(error);
                    state.failure = Some(refusal.to_string());
                    state.children[index].acquisition = Some(cursor);
                    return Err(refusal);
                }
            }
        }
        cursor.done = true;
        state.children[index].acquisition = Some(cursor);
        state.children[index].done = true;
        update_parent_pins(state);
        return Ok(Step::AcquisitionDone { round });
    }
}

/// Whether `Estate::follow_up` left `target` with a gap a web search may
/// close. `follow_up` lists gaps only for unresolved targets, so the gap is
/// found by the target's scope, never by its position in the plan (audit
/// REVIEW-audit-research, finding B1). The prefix follows the crate-private
/// `ceek_research::gaps::scope`: the field, then ` subject {s:?}`, then
/// ` value {v:?}`, then `:`. If that format changes, no gap matches and
/// `web_search_goes_to_the_gap_not_the_target_at_its_position` fails.
fn searchable_gap(target: &Query, gaps: &[String]) -> bool {
    let mut key = target.field.clone();
    if let Some(subject) = &target.subject {
        key.push_str(&format!(" subject {subject:?}"));
    }
    if let Some(value) = &target.value {
        key.push_str(&format!(" value {value:?}"));
    }
    key.push(':');
    gaps.iter()
        .find(|gap| gap.starts_with(&key))
        .is_some_and(|gap| !gap.contains("search budget exhausted"))
}

fn acquisition_error(error: AcquisitionError) -> Refusal {
    invalid(error.to_string())
}

fn admit_original(
    state: &mut State,
    dir: &Path,
    original: &Original,
    target: &Query,
    reader: Option<AdmittedReader<'_>>,
) -> Result<(CorpusRef, Vec<Row>, String), Refusal> {
    original.verify().map_err(acquisition_error)?;
    let origin_hash = Sha256::digest(original.provenance.origin.as_bytes());
    let id = format!(
        "admitted-{}-{:x}",
        &original.provenance.sha256[..16],
        origin_hash
    );
    let document = original.document(&id).map_err(acquisition_error)?;
    if let Some(existing) = state
        .admitted
        .iter()
        .find(|source| source.document.id == document.id)
    {
        if existing.document != document || existing.provenance != original.provenance {
            return Err(invalid("conflicting admitted original for one document id"));
        }
    } else if let Some(existing) = state.admitted.first()
        && existing.document.custody != document.custody
    {
        return Err(invalid("mixed custody in the admitted corpus"));
    }
    let mut recipe = state.config.recipe.clone();
    recipe.corpus = state.config.admitted_corpus.clone();
    recipe.custody = document.custody.clone();
    recipe.deferred.clear();
    let mut docs: Vec<Document> = state
        .admitted
        .iter()
        .map(|source| source.document.clone())
        .collect();
    if !docs.iter().any(|existing| existing.id == document.id) {
        docs.push(document.clone());
    }
    let store = Store::new(dir.join(ADMITTED_DIR));
    let snapshot = if recipe.descriptions.is_empty() {
        store
            .build(&recipe, docs)
            .map_err(|e| io_err("admitted corpus", e))?
    } else {
        let reader = reader.ok_or_else(|| invalid("model recipe requires an admitted reader"))?;
        if reader.stamp.trim().is_empty() {
            return Err(invalid("admitted reader needs a declared stamp"));
        }
        store
            .build_with_reader(
                &recipe,
                docs,
                &DynReader(reader.reader),
                reader.stamp.to_string(),
            )
            .map_err(|e| io_err("admitted corpus", e))?
    };
    let pin = snapshot.reference().clone();
    if !state
        .admitted
        .iter()
        .any(|source| source.document.id == document.id)
    {
        state.admitted.push(AdmittedSource {
            document: document.clone(),
            provenance: original.provenance.clone(),
            pin: pin.clone(),
        });
    }
    state.admitted_pin = Some(pin.clone());
    let answer = snapshot.query(target)?;
    if answer.rows.iter().any(|row| row.cite.at != pin) {
        return Err(invalid("admitted row pin mismatch"));
    }
    Ok((pin, answer.rows, id))
}

fn reopen_citation(
    state: &State,
    dir: &Path,
    sources: &[LocalSource<'_>],
    cite: &Citation,
) -> Result<Passage, Refusal> {
    if let Some(source) = sources
        .iter()
        .find(|source| source.port.reference() == &cite.at)
    {
        return source.port.reopen(cite);
    }
    if cite.at.corpus == state.config.admitted_corpus {
        let snapshot = Store::new(dir.join(ADMITTED_DIR))
            .open(&cite.at)
            .map_err(|e| io_err("admitted snapshot", e))?;
        return snapshot.reopen(cite);
    }
    Err(Refusal::Citation(format!(
        "no pinned source for {}",
        cite.at.corpus
    )))
}

fn collect_evidence(
    state: &State,
    dir: &Path,
    sources: &[LocalSource<'_>],
) -> Result<Vec<EvidenceRow>, Refusal> {
    let mut seen = BTreeSet::new();
    let mut evidence = Vec::new();
    let mut add = |row: &Row| -> Result<(), Refusal> {
        if !seen.insert((row.fact.clone(), row.cite.clone())) {
            return Ok(());
        }
        let passage = reopen_citation(state, dir, sources, &row.cite)?;
        if !passage.facts.contains(&row.fact) {
            return Err(Refusal::Citation(format!(
                "row fact {} is not present at its cited passage",
                row.fact.field
            )));
        }
        evidence.push(EvidenceRow::new(
            row.clone(),
            passage.origin,
            passage.text_hash,
        ));
        Ok(())
    };
    for child in &state.children {
        for survey in &child.outcome.surveys {
            for row in survey.rows() {
                add(&row)?;
            }
        }
        for row in &child.outcome.acquired {
            add(row)?;
        }
    }
    Ok(evidence)
}

fn draft_relevant(draft: &DraftClaim, subquestions: &[SubquestionPlan]) -> bool {
    let Some(subquestion) = subquestions
        .iter()
        .find(|subquestion| subquestion.id == draft.subquestion)
    else {
        // Unknown subquestions stay for `audit_drafts` to reject by name.
        return true;
    };
    subquestion.targets.iter().any(|target| {
        target.field == draft.fact.field
            && target
                .subject
                .as_ref()
                .is_none_or(|subject| subject == &draft.fact.subject)
            && target
                .value
                .as_ref()
                .is_none_or(|value| value == &draft.fact.value)
    })
}

fn audit_state(state: &State, evidence: &[EvidenceRow]) -> Result<QuestionAudit, Refusal> {
    let proposal = state
        .proposal
        .as_ref()
        .ok_or_else(|| invalid("missing proposal"))?;
    let subquestions = state
        .plan
        .as_ref()
        .map(|plan| plan.subquestions.clone())
        .unwrap_or_default();
    let mut kept = Vec::new();
    let mut rejected = Vec::new();
    for draft in &proposal.drafts {
        if draft_relevant(draft, &subquestions) {
            kept.push(draft.clone());
        } else {
            rejected.push(RejectedDraft {
                id: draft.id.clone(),
                reason: "irrelevant to subquestion".into(),
            });
        }
    }
    let filtered = QuestionProposal {
        subquestions: proposal.subquestions.clone(),
        drafts: kept,
    };
    let mut audit = audit_drafts(
        &filtered,
        &state.config.ontology,
        evidence,
        &state.decisions,
    )?;
    audit.rejected.extend(rejected);
    Ok(audit)
}

fn build_report(state: &State) -> Result<InvestigationReport, Refusal> {
    let plan = state.plan.as_ref().ok_or_else(|| invalid("missing plan"))?;
    let audit = state
        .audit
        .as_ref()
        .ok_or_else(|| invalid("missing audit"))?;
    let admitted = state
        .admitted
        .iter()
        .map(|source| AdmittedSummary {
            document: source.document.id.clone(),
            origin: source.document.origin.clone(),
            custody: source.document.custody.clone(),
            sha256: source.provenance.sha256.clone(),
            length: source.provenance.length,
            pin: source.pin.clone(),
        })
        .collect();
    let gaps = state
        .children
        .iter()
        .flat_map(|child| child.outcome.gaps.iter().cloned())
        .collect();
    let parent = ParentReport {
        question: state.config.question.clone(),
        pins: state.parent.pins.clone(),
        budget: state.config.budget.clone(),
        remaining: state.parent.budget.clone(),
        acquisition_budget: state.config.acquisition_budget,
        acquisition_spent: state.acquisition_spent,
        release: state.config.release,
        admitted,
        claims: audit.claims.clone(),
        gaps,
        unresolved: audit.unresolved.clone(),
        rejected_targets: plan.rejected_targets.clone(),
        rejected_drafts: audit.rejected.clone(),
        subquestions: plan.subquestions.clone(),
        judge: state.judge.clone(),
    };
    let children = state
        .children
        .iter()
        .map(|child| ChildReport {
            plan: child.outcome.child.plan.clone(),
            parent: child.outcome.child.parent.clone(),
            pins: child.outcome.child.pins.clone(),
            surveys: child.outcome.surveys.clone(),
            gaps: child.outcome.gaps.clone(),
            acquisition_requested: child.outcome.acquisition_requested,
            acquired: child.outcome.acquired.clone(),
            searches: child.searches.clone(),
            fetches: child.fetches.clone(),
        })
        .collect();
    Ok(InvestigationReport { parent, children })
}

fn verify_state(state: &State, dir: &Path, sources: &[LocalSource<'_>]) -> Result<(), Refusal> {
    if !state.finished || state.phase != Phase::Done {
        return Err(invalid("investigation is not finished"));
    }
    if let Some(failure) = &state.failure {
        return Err(invalid(format!(
            "investigation recorded failure: {failure}"
        )));
    }
    if let Some(judge) = &state.judge
        && judge.trim().is_empty()
    {
        return Err(invalid("undeclared judge"));
    }
    if !state.decisions.is_empty() && state.judge.is_none() {
        return Err(invalid("judge decisions without a declared judge"));
    }
    let admitted_store = Store::new(dir.join(ADMITTED_DIR));
    for source in &state.admitted {
        let bytes = source.document.text.as_bytes();
        if bytes.len() != source.provenance.length
            || format!("{:x}", Sha256::digest(bytes)) != source.provenance.sha256
        {
            return Err(invalid(
                "admitted original does not match its provenance digest",
            ));
        }
        if source.document.origin != source.provenance.origin
            || source.document.custody != source.provenance.custody
        {
            return Err(invalid("admitted original does not match its provenance"));
        }
        let snapshot = admitted_store
            .open(&source.pin)
            .map_err(|e| io_err("admitted snapshot", e))?;
        if !snapshot.documents().contains(&source.document) {
            return Err(invalid(
                "admitted document is missing from its pinned corpus",
            ));
        }
    }
    if let Some(pin) = &state.admitted_pin {
        let snapshot = admitted_store
            .open(pin)
            .map_err(|e| io_err("admitted snapshot", e))?;
        for source in &state.admitted {
            if !snapshot.documents().contains(&source.document) {
                return Err(invalid("admitted document is missing from the latest pin"));
            }
        }
    } else if !state.admitted.is_empty() {
        return Err(invalid("admitted sources without a pinned corpus"));
    }

    let mut total_searches = 0usize;
    let mut total_fetches = 0usize;
    let mut parent = question_parent(
        &state.config.question,
        &state.local_pins,
        &state.config.budget,
    );
    let mut admitted_after: Option<CorpusRef> = None;
    for (index, child) in state.children.iter().enumerate() {
        let mut expected_pins = state.local_pins.clone();
        if let Some(pin) = &admitted_after {
            expected_pins.push(pin.clone());
        }
        if parent.pins != expected_pins {
            return Err(invalid(format!(
                "parent pins do not match round {}",
                index + 1
            )));
        }
        let outcome = {
            let store_snapshot = match &admitted_after {
                Some(pin) => Some(
                    admitted_store
                        .open(pin)
                        .map_err(|e| io_err("admitted snapshot", e))?,
                ),
                None => None,
            };
            let admitted_port = store_snapshot.as_ref().map(SnapshotPort);
            let mut ports: Vec<&dyn ResearchPort> =
                sources.iter().map(|source| source.port).collect();
            if let Some(port) = admitted_port.as_ref() {
                ports.push(port);
            }
            let estate = Estate::new(ports)?;
            if estate.pins() != parent.pins {
                return Err(invalid(format!(
                    "estate pins do not match round {}",
                    index + 1
                )));
            }
            let mut recorded = RecordedAcquisition {
                rows: child.outcome.acquired.clone(),
                calls: 0,
            };
            estate.follow_up(&mut parent, child.outcome.child.plan.clone(), &mut recorded)?
        };
        if outcome != child.outcome {
            return Err(invalid(format!(
                "round {} does not match replay",
                index + 1
            )));
        }
        let plan = &child.outcome.child.plan;
        let surveyed = plan.searches.min(plan.targets.len());
        if child.searches.len() > plan.searches.saturating_sub(surveyed) {
            return Err(invalid(format!(
                "round {} exceeded its external search allowance",
                index + 1
            )));
        }
        if child.fetches.len() > plan.fetches {
            return Err(invalid(format!(
                "round {} exceeded its fetch allowance",
                index + 1
            )));
        }
        for search in &child.searches {
            let target = plan
                .targets
                .get(search.target)
                .ok_or_else(|| invalid("committed search target out of range"))?;
            if &search.query != target || search.hits.len() > state.config.search_limit {
                return Err(invalid("committed search does not match its plan target"));
            }
            if !searchable_gap(target, &child.outcome.gaps) {
                return Err(invalid("committed search target had no gap"));
            }
            total_searches += 1;
        }
        for fetch in &child.fetches {
            let source = state
                .admitted
                .iter()
                .find(|source| source.document.id == fetch.document_id)
                .ok_or_else(|| invalid("committed fetch has no admitted source"))?;
            if source.provenance.origin != fetch.origin
                || source.provenance.sha256 != fetch.sha256
                || source.provenance.length != fetch.length
            {
                return Err(invalid(
                    "committed fetch does not match its admitted source",
                ));
            }
            let snapshot = admitted_store
                .open(&fetch.pin)
                .map_err(|e| io_err("admitted snapshot", e))?;
            if !snapshot.documents().contains(&source.document) {
                return Err(invalid("fetched document is missing from its pin"));
            }
            for row in &fetch.rows {
                let passage = snapshot.reopen(&row.cite)?;
                if !passage.facts.contains(&row.fact) {
                    return Err(invalid("fetched row does not match its cited passage"));
                }
                if !child
                    .outcome
                    .acquired
                    .iter()
                    .any(|acquired| acquired == row)
                {
                    return Err(invalid("fetched row is missing from the child outcome"));
                }
            }
            total_fetches += 1;
        }
        if !child.fetches.is_empty() {
            admitted_after = child.fetches.last().map(|fetch| fetch.pin.clone());
        }
        let mut pins = state.local_pins.clone();
        if let Some(pin) = &admitted_after {
            pins.push(pin.clone());
        }
        parent.pins = pins;
    }
    if parent != state.parent {
        return Err(invalid("parent budget or pins do not match replay"));
    }
    if admitted_after != state.admitted_pin {
        return Err(invalid("admitted pin does not match replay"));
    }
    if state.acquisition_spent
        != (AcquisitionBudget {
            searches: total_searches,
            fetches: total_fetches,
        })
    {
        return Err(invalid("acquisition debits do not match committed steps"));
    }

    let evidence = collect_evidence(state, dir, sources)?;
    let audit = audit_state(state, &evidence)?;
    if state.audit.as_ref() != Some(&audit) {
        return Err(invalid("audit does not match replay"));
    }
    for claim in &audit.claims {
        for witness in &claim.claim.witnesses {
            let passage = reopen_citation(state, dir, sources, witness)?;
            if !passage.facts.contains(&claim.claim.row.fact) {
                return Err(invalid(
                    "claim witness does not support its fact at its pin",
                ));
            }
        }
    }
    Ok(())
}

#[allow(dead_code)]
fn _claim_type_anchor(_: &Claim) {}
#[allow(dead_code)]
fn _verdict_type_anchor(_: &Verdict) {}
