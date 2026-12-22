//! Research and consultation endpoints over the versioned host API.
//!
//! This module implements the read-only projections and actions exposed
//! through [`crate::api::Request`]: bounded question planning, multi-corpus
//! surveys, local investigations and their resume/rendering, consultation over
//! a stretch of text, citation chains, challenges, and pinned map, explore and
//! claim projections with stable IDs and revision deltas.
//!
//! Every operation opens its explicit pinned snapshot (or the current one when
//! no pin is supplied) through the host's authorized roots. Nothing is inferred
//! from a missing document or revision: an absent revision, invalid citation,
//! or unavailable source is refused, and consult/challenge/survey replies name
//! their coverage, including missing documents.
//!
//! Typed request examples for client owners are returned by
//! [`client_request_examples`]. The JSON shapes are:
//!
//! ```json
//! { "operation": "questions", "root": "corpus", "at": null, "input": "question.json" }
//! { "operation": "survey", "roots": ["left", "right"], "pins": [null, null], "query": { "field": "record.cost", "subject": null, "value": null } }
//! { "operation": "investigate", "roots": ["corpus"], "pins": [null], "run": "run", "input": "start.json", "step": false }
//! { "operation": "resume_investigation", "roots": ["corpus"], "pins": [null], "run": "run", "input": "resume.json", "step": false }
//! { "operation": "consult", "root": "corpus", "at": null, "input": "consult.json" }
//! { "operation": "citation_chain", "root": "corpus", "at": null, "input": "chain.json" }
//! { "operation": "challenge", "root": "corpus", "at": null, "input": "challenge.json" }
//! { "operation": "render_investigation", "roots": ["corpus"], "pins": [null], "run": "run" }
//! { "operation": "map", "root": "corpus", "at": null, "since": null, "group_by": "thread", "time_by": "date" }
//! { "operation": "explore", "root": "corpus", "at": null, "since": null, "fields": {}, "contains": null, "by": "author", "limit": 10 }
//! { "operation": "claims", "root": "corpus", "at": null, "since": null }
//! ```
//!
//! `question.json` carries `question`, `proposal`, `budget` and optional
//! `committed`. `start.json` carries `config`, `model` (`subquestions`,
//! `drafts`) and optional `judge` (`identity`, `decisions`); `resume.json`
//! carries `model` and optional `judge`. `consult.json` carries `text`,
//! optional `stretch`, and `limit`. `chain.json` carries `citation`, `depth`
//! and `limit`. `challenge.json` carries `claim` and optional `witnesses`.

use crate::acquisition::{Acquirer, Cancellation};
use crate::api::journal::document_coverage;
use crate::api::{DocumentCoverage, Envelope, HostError, HostResult, PROTOCOL_VERSION, Request};
use crate::investigate::{
    Config as InvestigationConfig, DraftRequest, Investigation, InvestigationReport, Judge,
    LocalSource, Model, Phase,
};
use ceek_corpus::retrieval::{Passage as RetrievalPassage, SearchRequest};
use ceek_corpus::{Snapshot, Store};
use ceek_records::Cardinality;
use ceek_research::{
    Budget, CorpusSurvey, DraftClaim, Estate, EstateSurvey, EvidenceRow, JudgeDecision, Ontology,
    ProposedSubquestion, QuestionAudit, QuestionPlan, QuestionProposal, ResearchPort,
    plan_question,
};
use corpus_protocol::{
    Answer, Citation, CitationCheck, CorpusRef, Custody, Document, Fact, Passage, Query, Read,
    Refusal, Row, SemanticSupport, Status,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    path::{Path, PathBuf},
};

/// A half-open range of Unicode scalar offsets into one supplied text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextRange {
    pub start: usize,
    pub end: usize,
}

struct SnapshotPort<'a>(&'a Snapshot);

impl Read for SnapshotPort<'_> {
    fn reference(&self) -> &CorpusRef {
        self.0.reference()
    }
    fn query(&self, query: &Query) -> Result<Answer, Refusal> {
        self.0.query(query)
    }
    fn reopen(&self, citation: &Citation) -> Result<Passage, Refusal> {
        self.0.reopen(citation)
    }
}

impl ResearchPort for SnapshotPort<'_> {
    fn support(&self, claim: &Fact, passage: &Passage) -> SemanticSupport {
        ceek_evidence::support(passage, claim)
    }
}

fn open_at(store: &Store, at: &Option<CorpusRef>) -> anyhow::Result<Snapshot> {
    match at {
        Some(at) => Ok(store.open(at)?),
        None => Ok(store.current()?),
    }
}

fn check_pins(roots: &[PathBuf], pins: &[Option<CorpusRef>]) -> anyhow::Result<()> {
    if roots.is_empty() {
        anyhow::bail!("at least one corpus root is required");
    }
    if !pins.is_empty() && pins.len() != roots.len() {
        anyhow::bail!(
            "{} pins do not match {} corpus roots",
            pins.len(),
            roots.len()
        );
    }
    Ok(())
}

fn pin_at(pins: &[Option<CorpusRef>], index: usize) -> Option<CorpusRef> {
    pins.get(index).and_then(Clone::clone)
}

fn open_sources(roots: &[PathBuf], pins: &[Option<CorpusRef>]) -> anyhow::Result<Vec<Snapshot>> {
    check_pins(roots, pins)?;
    let mut snapshots = Vec::with_capacity(roots.len());
    for (index, root) in roots.iter().enumerate() {
        let store = Store::new(root);
        let snapshot = match pin_at(pins, index) {
            Some(pin) => store.open(&pin)?,
            None => store.current()?,
        };
        snapshots.push(snapshot);
    }
    Ok(snapshots)
}

fn research_ontology(snapshot: &Snapshot) -> Ontology {
    Ontology {
        fields: snapshot
            .recipe()
            .ontology
            .fields
            .iter()
            .map(|(name, cardinality)| {
                let value = match cardinality {
                    Cardinality::One => ceek_research::Cardinality::One,
                    Cardinality::Many => ceek_research::Cardinality::Many,
                };
                (name.clone(), value)
            })
            .collect(),
    }
}

fn all_rows(snapshot: &Snapshot) -> anyhow::Result<Vec<Row>> {
    let mut rows = BTreeSet::new();
    for field in snapshot.recipe().ontology.fields.keys() {
        let answer = snapshot.query(&Query::field(field))?;
        for row in answer.rows {
            rows.insert(row);
        }
    }
    Ok(rows.into_iter().collect())
}

fn all_evidence_rows(snapshot: &Snapshot) -> anyhow::Result<Vec<EvidenceRow>> {
    let mut evidence = Vec::new();
    for row in all_rows(snapshot)? {
        let passage = snapshot.reopen(&row.cite)?;
        if !passage.facts.contains(&row.fact) {
            anyhow::bail!(
                "row fact {} is not present at its cited passage",
                row.fact.field
            );
        }
        evidence.push(EvidenceRow::new(row, passage.origin, passage.text_hash));
    }
    Ok(evidence)
}

/// A typed proposal, budget and optional committed searches for planning one
/// bounded question against a pinned corpus.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuestionInput {
    pub question: String,
    pub proposal: QuestionProposal,
    pub budget: Budget,
    #[serde(default)]
    pub committed: Vec<Query>,
}

/// The deterministic question plan and the pinned coverage it read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuestionsReply {
    pub at: CorpusRef,
    pub plan: QuestionPlan,
    pub coverage: DocumentCoverage,
}

/// Plan bounded search intents from an untrusted typed proposal against the
/// declared ontology and available evidence at one pin.
pub fn questions(snapshot: &Snapshot, input: &QuestionInput) -> anyhow::Result<QuestionsReply> {
    let ontology = research_ontology(snapshot);
    let evidence = all_evidence_rows(snapshot)?;
    let plan = plan_question(
        &input.question,
        &input.proposal,
        &ontology,
        &evidence,
        &input.committed,
        &input.budget,
    )?;
    Ok(QuestionsReply {
        at: snapshot.reference().clone(),
        plan,
        coverage: document_coverage(snapshot),
    })
}

/// The pinned survey across explicitly named local corpora.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SurveyReply {
    pub pins: Vec<CorpusRef>,
    pub survey: EstateSurvey,
}

fn root_label(root: &Path) -> String {
    root.file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| root.display().to_string())
}

/// Survey every composed local root at its explicit pin (or current pin when
/// absent). A root that cannot be opened is retained as a named failure, never
/// silently treated as an empty answer.
pub fn survey(
    roots: &[PathBuf],
    pins: &[Option<CorpusRef>],
    query: &Query,
) -> anyhow::Result<SurveyReply> {
    check_pins(roots, pins)?;
    let mut snapshots = Vec::new();
    let mut opened = Vec::new();
    let mut failures: Vec<Option<String>> = Vec::with_capacity(roots.len());
    for (index, root) in roots.iter().enumerate() {
        let store = Store::new(root);
        let result = match pin_at(pins, index) {
            Some(pin) => store.open(&pin),
            None => store.current(),
        };
        match result {
            Ok(snapshot) => {
                opened.push(Some(snapshots.len()));
                snapshots.push(snapshot);
                failures.push(None);
            }
            Err(error) => {
                opened.push(None);
                failures.push(Some(format!("{error:#}")));
            }
        }
    }
    let ports: Vec<SnapshotPort> = snapshots.iter().map(SnapshotPort).collect();
    let ports: Vec<&dyn ResearchPort> =
        ports.iter().map(|port| port as &dyn ResearchPort).collect();
    let estate = Estate::new(ports)?;
    let survey = estate.survey(query);
    let pins_out = estate.pins();
    let mut opened_surveys = survey.corpora.into_iter();
    let mut corpora = Vec::with_capacity(roots.len());
    for (index, slot) in opened.into_iter().enumerate() {
        if slot.is_some() {
            let entry = opened_surveys
                .next()
                .ok_or_else(|| anyhow::anyhow!("survey lost an opened corpus"))?;
            corpora.push(entry);
        } else {
            corpora.push(CorpusSurvey {
                corpus: root_label(&roots[index]),
                pin: pin_at(pins, index),
                answer: None,
                failure: failures[index].clone(),
            });
        }
    }
    Ok(SurveyReply {
        pins: pins_out,
        survey: EstateSurvey {
            query: query.clone(),
            corpora,
        },
    })
}

/// The model proposal and drafts supplied to an offline investigation.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InvestigationModelInput {
    pub subquestions: Vec<ProposedSubquestion>,
    #[serde(default)]
    pub drafts: Vec<DraftClaim>,
}

/// An explicit recorded judge and its decisions.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InvestigationJudgeInput {
    pub identity: String,
    #[serde(default)]
    pub decisions: Vec<JudgeDecision>,
}

/// Input for starting a fresh local investigation.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InvestigationStart {
    pub config: InvestigationConfig,
    pub model: InvestigationModelInput,
    pub judge: Option<InvestigationJudgeInput>,
}

/// Input for resuming a paused investigation.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InvestigationResume {
    pub model: InvestigationModelInput,
    pub judge: Option<InvestigationJudgeInput>,
}

struct RecordedModel {
    input: InvestigationModelInput,
}

impl Model for RecordedModel {
    fn propose_questions(
        &self,
        _question: &str,
        _ontology: &Ontology,
    ) -> Result<Vec<ProposedSubquestion>, Refusal> {
        Ok(self.input.subquestions.clone())
    }

    fn propose_drafts(&self, _request: &DraftRequest<'_>) -> Result<Vec<DraftClaim>, Refusal> {
        Ok(self.input.drafts.clone())
    }
}

struct RecordedJudge {
    input: InvestigationJudgeInput,
}

impl Judge for RecordedJudge {
    fn identity(&self) -> &str {
        &self.input.identity
    }

    fn judge(
        &self,
        draft: &DraftClaim,
        witness: &Citation,
        _fact: &Fact,
        _passage: &Passage,
    ) -> Result<Option<SemanticSupport>, Refusal> {
        let mut found: Option<SemanticSupport> = None;
        for decision in &self.input.decisions {
            if decision.draft == draft.id && &decision.witness == witness {
                match &found {
                    Some(previous) if previous != &decision.support => {
                        return Err(Refusal::Invalid(format!(
                            "conflicting judge decisions for draft {}",
                            draft.id
                        )));
                    }
                    _ => found = Some(decision.support.clone()),
                }
            }
        }
        Ok(found)
    }
}

/// The committed state and optional verified report of an investigation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InvestigationReply {
    pub pins: Vec<CorpusRef>,
    pub finished: bool,
    pub paused: bool,
    pub phase: Phase,
    pub plan: Option<QuestionPlan>,
    pub audit: Option<QuestionAudit>,
    pub report: Option<InvestigationReport>,
}

fn local_sources<'a>(
    ports: &'a [SnapshotPort<'a>],
    snapshots: &'a [Snapshot],
) -> Vec<LocalSource<'a>> {
    ports
        .iter()
        .zip(snapshots)
        .map(|(port, snapshot)| LocalSource {
            port: port as &dyn ResearchPort,
            custody: snapshot.recipe().custody.clone(),
        })
        .collect()
}

fn export_report(
    investigation: &Investigation,
    sources: &[LocalSource<'_>],
) -> anyhow::Result<InvestigationReport> {
    let temp = tempfile::tempdir()?;
    Ok(investigation.export(sources, temp.path())?)
}

fn run_investigation(
    mut investigation: Investigation,
    sources: &[LocalSource<'_>],
    model_input: &InvestigationModelInput,
    judge_input: Option<&InvestigationJudgeInput>,
    step: bool,
    cancellation: Option<&Cancellation>,
) -> HostResult<InvestigationReply> {
    let model = RecordedModel {
        input: model_input.clone(),
    };
    let judge = judge_input.map(|input| RecordedJudge {
        input: input.clone(),
    });
    let mut acquirer = Acquirer::local_only();
    let status = investigation.run(
        sources,
        &model,
        judge.as_ref().map(|judge| judge as &dyn Judge),
        &mut acquirer,
        None,
        |_| step || cancellation.is_some_and(Cancellation::is_cancelled),
    )?;
    if cancellation.is_some_and(Cancellation::is_cancelled) {
        return Err(HostError::Cancelled);
    }
    let state = investigation.state();
    let pins = state.local_pins.clone();
    let phase = state.phase;
    let plan = state.plan.clone();
    let audit = state.audit.clone();
    let finished = status.finished;
    let report = if finished {
        Some(export_report(&investigation, sources)?)
    } else {
        None
    };
    Ok(InvestigationReply {
        pins,
        finished,
        paused: status.paused,
        phase,
        plan,
        audit,
        report,
    })
}

/// Start a fresh local-only investigation from explicitly pinned sources.
pub fn investigate(
    roots: &[PathBuf],
    pins: &[Option<CorpusRef>],
    run: &Path,
    input: &InvestigationStart,
    step: bool,
    cancellation: Option<&Cancellation>,
) -> HostResult<InvestigationReply> {
    let snapshots = open_sources(roots, pins)?;
    let ports: Vec<SnapshotPort> = snapshots.iter().map(SnapshotPort).collect();
    let sources = local_sources(&ports, &snapshots);
    let investigation = Investigation::begin(run, input.config.clone(), &sources)?;
    run_investigation(
        investigation,
        &sources,
        &input.model,
        input.judge.as_ref(),
        step,
        cancellation,
    )
}

/// Resume a saved investigation against its original local pins.
pub fn resume_investigation(
    roots: &[PathBuf],
    pins: &[Option<CorpusRef>],
    run: &Path,
    input: &InvestigationResume,
    step: bool,
    cancellation: Option<&Cancellation>,
) -> HostResult<InvestigationReply> {
    let snapshots = open_sources(roots, pins)?;
    let ports: Vec<SnapshotPort> = snapshots.iter().map(SnapshotPort).collect();
    let sources = local_sources(&ports, &snapshots);
    let investigation = Investigation::resume(run, &sources)?;
    run_investigation(
        investigation,
        &sources,
        &input.model,
        input.judge.as_ref(),
        step,
        cancellation,
    )
}

fn reopen_in(snapshots: &[Snapshot], citation: &Citation) -> anyhow::Result<Passage> {
    let snapshot = snapshots
        .iter()
        .find(|snapshot| snapshot.reference() == &citation.at)
        .ok_or_else(|| {
            anyhow::anyhow!(
                "no pinned source for {}@{}",
                citation.at.corpus,
                citation.at.revision
            )
        })?;
    Ok(snapshot.reopen(citation)?)
}

/// Replay-verify a finished investigation and render deterministic Markdown.
pub fn render_investigation(
    roots: &[PathBuf],
    pins: &[Option<CorpusRef>],
    run: &Path,
) -> anyhow::Result<String> {
    let snapshots = open_sources(roots, pins)?;
    let ports: Vec<SnapshotPort> = snapshots.iter().map(SnapshotPort).collect();
    let sources = local_sources(&ports, &snapshots);
    let investigation = Investigation::resume(run, &sources)?;
    let temp = tempfile::tempdir()?;
    let report = investigation.export(&sources, temp.path())?;
    render_report_markdown(&report, &snapshots)
}

fn escape(text: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control()
                || matches!(
                    c,
                    '\u{2028}'
                        | '\u{2029}'
                        | '\u{202A}'..='\u{202E}'
                        | '\u{2066}'..='\u{2069}'
                        | '\u{200E}'
                        | '\u{200F}'
                ) =>
            {
                let _ = write!(out, "\\u{{{:X}}}", c as u32);
            }
            c if c.is_ascii_punctuation() => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out
}

fn verdict_text(value: &ceek_research::Verdict) -> &'static str {
    use ceek_research::Verdict;
    match value {
        Verdict::Passed => "Passed",
        Verdict::Failed => "Failed",
        Verdict::CouldNotJudge => "CouldNotJudge",
        Verdict::NeverRan => "NeverRan",
    }
}

fn custody_text(value: &Custody) -> &'static str {
    match value {
        Custody::Public => "Public",
        Custody::Personal => "Personal",
    }
}

fn support_text(value: &SemanticSupport) -> &'static str {
    match value {
        SemanticSupport::Unassessed => "Unassessed",
        SemanticSupport::Supported => "Supported",
        SemanticSupport::Contradicted => "Contradicted",
        SemanticSupport::Unknown => "Unknown",
    }
}

fn render_report_markdown(
    report: &InvestigationReport,
    snapshots: &[Snapshot],
) -> anyhow::Result<String> {
    use std::fmt::Write as _;
    let mut numbers: BTreeMap<(Fact, Citation), usize> = BTreeMap::new();
    let mut witnesses: Vec<(usize, Fact, Citation, Passage)> = Vec::new();
    let mut claim_refs: Vec<Vec<usize>> = Vec::new();
    for audited in &report.parent.claims {
        let fact = &audited.claim.row.fact;
        let mut refs = Vec::new();
        for citation in &audited.claim.witnesses {
            let key = (fact.clone(), citation.clone());
            let number = match numbers.get(&key) {
                Some(number) => *number,
                None => {
                    let passage = reopen_in(snapshots, citation)?;
                    if !passage.facts.contains(fact) {
                        anyhow::bail!("claim witness does not support its fact at its pin");
                    }
                    let number = witnesses.len() + 1;
                    numbers.insert(key, number);
                    witnesses.push((number, fact.clone(), citation.clone(), passage));
                    number
                }
            };
            if !refs.contains(&number) {
                refs.push(number);
            }
        }
        claim_refs.push(refs);
    }

    let mut out = String::new();
    let _ = writeln!(out, "# Audited investigation");
    let _ = writeln!(out);
    let _ = writeln!(out, "## Question");
    let _ = writeln!(out);
    let _ = writeln!(out, "{}", escape(&report.parent.question));
    let _ = writeln!(out);
    let _ = writeln!(out, "## Pins");
    let _ = writeln!(out);
    if report.parent.pins.is_empty() {
        let _ = writeln!(out, "- none recorded");
    } else {
        for pin in &report.parent.pins {
            let _ = writeln!(
                out,
                "- {} version {} revision {}",
                escape(&pin.corpus),
                pin.version,
                escape(&pin.revision)
            );
        }
    }
    let _ = writeln!(out);
    let _ = writeln!(out, "## Budgets");
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "- Searches: {} spent of {} allowed",
        report
            .parent
            .budget
            .searches
            .saturating_sub(report.parent.remaining.searches),
        report.parent.budget.searches
    );
    let _ = writeln!(
        out,
        "- Fetches: {} spent of {} allowed",
        report
            .parent
            .budget
            .fetches
            .saturating_sub(report.parent.remaining.fetches),
        report.parent.budget.fetches
    );
    let _ = writeln!(
        out,
        "- Rounds: {} spent of {} allowed",
        report
            .parent
            .budget
            .rounds
            .saturating_sub(report.parent.remaining.rounds),
        report.parent.budget.rounds
    );
    let _ = writeln!(
        out,
        "- External searches: {} spent of {} allowed",
        report.parent.acquisition_spent.searches, report.parent.acquisition_budget.searches
    );
    let _ = writeln!(
        out,
        "- External fetches: {} spent of {} allowed",
        report.parent.acquisition_spent.fetches, report.parent.acquisition_budget.fetches
    );
    let _ = writeln!(out, "- Release: {:?}", report.parent.release);
    let _ = writeln!(out);
    let _ = writeln!(out, "## Judge");
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "- {}",
        report
            .parent
            .judge
            .as_deref()
            .map(escape)
            .unwrap_or_else(|| "none declared".into())
    );
    let _ = writeln!(out);
    let _ = writeln!(out, "## Gaps");
    let _ = writeln!(out);
    if report.parent.gaps.is_empty() {
        let _ = writeln!(out, "- none recorded");
    } else {
        for gap in &report.parent.gaps {
            let _ = writeln!(out, "- {}", escape(gap));
        }
    }
    let _ = writeln!(out);
    let _ = writeln!(out, "## Unresolved");
    let _ = writeln!(out);
    if report.parent.unresolved.is_empty() {
        let _ = writeln!(out, "- none recorded");
    } else {
        for item in &report.parent.unresolved {
            let _ = writeln!(out, "- {}", escape(item));
        }
    }
    let _ = writeln!(out);
    let _ = writeln!(out, "## Subquestions");
    let _ = writeln!(out);
    if report.parent.subquestions.is_empty() {
        let _ = writeln!(out, "- none recorded");
    } else {
        for subquestion in &report.parent.subquestions {
            let _ = writeln!(
                out,
                "- {} (resolved: {}): {}",
                escape(&subquestion.id),
                subquestion.resolved,
                escape(&subquestion.text)
            );
            if let Some(gap) = &subquestion.gap {
                let _ = writeln!(out, "  - Gap: {}", escape(gap));
            }
        }
    }
    let _ = writeln!(out);
    let _ = writeln!(out, "## Rejected targets");
    let _ = writeln!(out);
    if report.parent.rejected_targets.is_empty() {
        let _ = writeln!(out, "- none recorded");
    } else {
        for rejected in &report.parent.rejected_targets {
            let _ = writeln!(
                out,
                "- {} / {}: {}",
                escape(&rejected.subquestion),
                escape(&rejected.query.field),
                escape(&rejected.reason)
            );
        }
    }
    let _ = writeln!(out);
    let _ = writeln!(out, "## Rejected drafts");
    let _ = writeln!(out);
    if report.parent.rejected_drafts.is_empty() {
        let _ = writeln!(out, "- none recorded");
    } else {
        for rejected in &report.parent.rejected_drafts {
            let _ = writeln!(
                out,
                "- {}: {}",
                escape(&rejected.id),
                escape(&rejected.reason)
            );
        }
    }
    let _ = writeln!(out);
    let _ = writeln!(out, "## Claims");
    let _ = writeln!(out);
    if report.parent.claims.is_empty() {
        let _ = writeln!(out, "- none recorded");
    } else {
        for (index, audited) in report.parent.claims.iter().enumerate() {
            let claim = &audited.claim;
            let _ = writeln!(out, "### Claim {}", index + 1);
            let _ = writeln!(out);
            let _ = writeln!(out, "- Draft: {}", escape(&audited.draft));
            let _ = writeln!(out, "- Subquestion: {}", escape(&audited.subquestion));
            let _ = writeln!(out, "- Subject: {}", escape(&claim.row.fact.subject));
            let _ = writeln!(out, "- Field: {}", escape(&claim.row.fact.field));
            let _ = writeln!(out, "- Value: {}", escape(&claim.row.fact.value));
            let _ = writeln!(out, "- Verdict: {}", verdict_text(&claim.verdict));
            let _ = writeln!(out, "- Reason: {}", escape(&claim.reason));
            let refs = &claim_refs[index];
            if refs.is_empty() {
                let _ = writeln!(out, "- Witnesses: none recorded");
            } else {
                let list: Vec<String> = refs.iter().map(|number| format!("[{number}]")).collect();
                let _ = writeln!(out, "- Witnesses: {}", list.join(", "));
            }
            let _ = writeln!(out);
        }
    }
    let _ = writeln!(out, "## Children");
    let _ = writeln!(out);
    if report.children.is_empty() {
        let _ = writeln!(out, "- none recorded");
    } else {
        for (index, child) in report.children.iter().enumerate() {
            let _ = writeln!(out, "### Child {}", index + 1);
            let _ = writeln!(out);
            let _ = writeln!(out, "- Question: {}", escape(&child.plan.question));
            let _ = writeln!(
                out,
                "- External acquisition requested: {}",
                child.acquisition_requested
            );
            let _ = writeln!(
                out,
                "- Committed external searches: {}; fetches: {}",
                child.searches.len(),
                child.fetches.len()
            );
            for gap in &child.gaps {
                let _ = writeln!(out, "- Gap: {}", escape(gap));
            }
            for survey in &child.surveys {
                for corpus in &survey.corpora {
                    if let Some(failure) = &corpus.failure {
                        let _ = writeln!(
                            out,
                            "- Survey {} failed: {}",
                            escape(&corpus.corpus),
                            escape(failure)
                        );
                    }
                    if let Some(answer) = &corpus.answer {
                        let _ = writeln!(
                            out,
                            "- Survey {}: {:?}, examined {}, missing {}",
                            escape(&corpus.corpus),
                            answer.status,
                            answer.coverage.examined.len(),
                            answer.coverage.missing.len()
                        );
                    }
                }
            }
            let _ = writeln!(out);
        }
    }
    let _ = writeln!(out, "## Citations");
    let _ = writeln!(out);
    if witnesses.is_empty() {
        let _ = writeln!(out, "- none recorded");
    } else {
        for (number, fact, citation, passage) in &witnesses {
            let _ = writeln!(out, "{number}. Document {}", escape(&citation.document));
            let _ = writeln!(out, "   - Offsets: {}..{}", citation.start, citation.end);
            let _ = writeln!(
                out,
                "   - At: {} version {} revision {}",
                escape(&citation.at.corpus),
                citation.at.version,
                escape(&citation.at.revision)
            );
            let _ = writeln!(
                out,
                "   - Fact: {} / {} = {}",
                escape(&fact.subject),
                escape(&fact.field),
                escape(&fact.value)
            );
            let _ = writeln!(out, "   - Record hash: {}", escape(&citation.record_hash));
            let _ = writeln!(out, "   - Quote hash: {}", escape(&citation.quote_hash));
            let _ = writeln!(out, "   - Text hash: {}", escape(&passage.text_hash));
            let _ = writeln!(out, "   - Origin: {}", escape(&passage.origin));
            let _ = writeln!(out, "   - Custody: {}", custody_text(&passage.custody));
            let _ = writeln!(
                out,
                "   - Support: {}",
                support_text(&ceek_evidence::support(passage, fact))
            );
            let _ = writeln!(out, "   - Quote: {}", escape(&passage.quote));
            let _ = writeln!(out);
        }
    }
    Ok(out)
}

/// Input for consulting one stretch of a writer's text against a pinned corpus.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConsultInput {
    pub text: String,
    #[serde(default)]
    pub stretch: Option<TextRange>,
    pub limit: usize,
}

/// One corpus passage that bears on a step of the consulted stretch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Consideration {
    pub id: String,
    pub step: TextRange,
    pub step_text: String,
    pub document: String,
    pub passage_id: String,
    pub span: TextRange,
    pub quote: String,
    pub text_hash: String,
    pub origin: String,
    pub custody: Custody,
    pub rows: Vec<Row>,
}

/// The bounded considerations and the coverage they were found under.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConsultReply {
    pub at: CorpusRef,
    pub searched: bool,
    pub limit: usize,
    pub truncated: bool,
    pub steps: usize,
    pub considerations: Vec<Consideration>,
    pub coverage: DocumentCoverage,
}

fn split_steps(text: &str, range: TextRange) -> anyhow::Result<Vec<TextRange>> {
    let chars: Vec<char> = text.chars().collect();
    if range.start >= range.end || range.end > chars.len() {
        anyhow::bail!(
            "stretch {}..{} is outside the text of {} characters",
            range.start,
            range.end,
            chars.len()
        );
    }
    let mut steps = Vec::new();
    let mut start = range.start;
    let mut index = range.start;
    while index < range.end {
        let ch = chars[index];
        let boundary = ch == '\n'
            || (matches!(ch, '.' | '!' | '?')
                && (index + 1 == range.end || chars[index + 1].is_whitespace()));
        if boundary {
            let mut s = start;
            let mut e = index + 1;
            while s < e && chars[s].is_whitespace() {
                s += 1;
            }
            while e > s && chars[e - 1].is_whitespace() {
                e -= 1;
            }
            if s < e {
                steps.push(TextRange { start: s, end: e });
            }
            start = index + 1;
        }
        index += 1;
    }
    let mut s = start;
    let mut e = range.end;
    while s < e && chars[s].is_whitespace() {
        s += 1;
    }
    while e > s && chars[e - 1].is_whitespace() {
        e -= 1;
    }
    if s < e {
        steps.push(TextRange { start: s, end: e });
    }
    Ok(steps)
}

/// Consult one stretch of `input.text` against a pinned corpus. Each step is
/// searched by words over the stored passages; every returned consideration
/// carries its exact passage span and any reading rows inside that passage.
/// The reply always names its pinned coverage, including unread documents.
pub fn consult(snapshot: &Snapshot, input: &ConsultInput) -> anyhow::Result<ConsultReply> {
    if input.text.trim().is_empty() {
        anyhow::bail!("consult text is required");
    }
    if input.limit == 0 {
        anyhow::bail!("consult limit must be greater than zero");
    }
    let chars: Vec<char> = input.text.chars().collect();
    let range = input.stretch.unwrap_or(TextRange {
        start: 0,
        end: chars.len(),
    });
    let steps = split_steps(&input.text, range)?;
    let passages = snapshot.passages();
    let passage_by_id: BTreeMap<&str, &RetrievalPassage> = passages
        .iter()
        .map(|passage| (passage.passage_id.as_str(), passage))
        .collect();
    let documents: BTreeMap<&str, &Document> = snapshot
        .documents()
        .iter()
        .map(|document| (document.id.as_str(), document))
        .collect();
    let rows = all_rows(snapshot)?;
    let mut considerations = Vec::new();
    let mut truncated = false;
    for (index, step) in steps.iter().enumerate() {
        if considerations.len() >= input.limit {
            truncated = true;
            break;
        }
        let step_text: String = chars[step.start..step.end].iter().collect();
        let remaining = input.limit - considerations.len();
        let result = snapshot.search(&SearchRequest {
            words: Some(step_text.clone()),
            meaning: None,
            embeddings: None,
            limit: remaining,
        })?;
        if result.word.total_hits > result.word.hits.len() {
            truncated = true;
        }
        for hit in result.word.hits {
            let passage = passage_by_id
                .get(hit.passage_id.as_str())
                .ok_or_else(|| anyhow::anyhow!("unknown passage id {}", hit.passage_id))?;
            let document = documents
                .get(passage.document_id.as_str())
                .ok_or_else(|| anyhow::anyhow!("unknown document {}", passage.document_id))?;
            let text_hash = format!("{:x}", Sha256::digest(document.text.as_bytes()));
            let passage_rows: Vec<Row> = rows
                .iter()
                .filter(|row| {
                    row.cite.document == passage.document_id
                        && row.cite.start >= passage.start
                        && row.cite.end <= passage.end
                })
                .cloned()
                .collect();
            considerations.push(Consideration {
                id: format!("consideration:{}:{}", index + 1, passage.passage_id),
                step: *step,
                step_text: step_text.clone(),
                document: passage.document_id.clone(),
                passage_id: passage.passage_id.clone(),
                span: TextRange {
                    start: passage.start,
                    end: passage.end,
                },
                quote: passage.text.clone(),
                text_hash,
                origin: document.origin.clone(),
                custody: document.custody.clone(),
                rows: passage_rows,
            });
        }
    }
    Ok(ConsultReply {
        at: snapshot.reference().clone(),
        searched: !snapshot.documents().is_empty(),
        limit: input.limit,
        truncated,
        steps: steps.len(),
        considerations,
        coverage: document_coverage(snapshot),
    })
}

/// Input for walking a citation chain from one exact citation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CitationChainInput {
    pub citation: Citation,
    pub depth: usize,
    pub limit: usize,
}

/// Why a chain node is linked to its parent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChainRelation {
    Start,
    SameSubject,
    SameValue,
    SameSubjectAndValue,
}

/// One exact citation in a bounded chain.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CitationNode {
    pub id: String,
    pub citation: Citation,
    pub fact: Fact,
    pub quote: String,
    pub origin: String,
    pub custody: Custody,
    pub text_hash: String,
    pub depth: usize,
    pub parent: Option<String>,
    pub relation: ChainRelation,
}

/// A bounded citation chain and the coverage of its pin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CitationChainReply {
    pub at: CorpusRef,
    pub nodes: Vec<CitationNode>,
    pub truncated: bool,
    pub coverage: DocumentCoverage,
}

fn node_id(fact: &Fact, citation: &Citation) -> String {
    format!(
        "node:{}:{}:{}:{}:{}:{}",
        citation.document, citation.start, citation.end, fact.field, fact.subject, fact.value
    )
}

/// Walk exact citations connected by shared fact subject or value, bounded by
/// `depth` and `limit`. The start citation must reopen at this pin.
pub fn citation_chain(
    snapshot: &Snapshot,
    input: &CitationChainInput,
) -> anyhow::Result<CitationChainReply> {
    if input.depth == 0 {
        anyhow::bail!("citation chain depth must be greater than zero");
    }
    if input.limit == 0 {
        anyhow::bail!("citation chain limit must be greater than zero");
    }
    if &input.citation.at != snapshot.reference() {
        anyhow::bail!(
            "citation pin {}@{} does not match {}@{}",
            input.citation.at.corpus,
            input.citation.at.revision,
            snapshot.reference().corpus,
            snapshot.reference().revision
        );
    }
    let start = snapshot.reopen(&input.citation)?;
    let rows = all_rows(snapshot)?;
    let mut nodes = Vec::new();
    let mut seen = BTreeSet::new();
    let mut queue = VecDeque::new();
    let mut start_facts = start.facts.clone();
    start_facts.sort();
    for fact in start_facts {
        let id = node_id(&fact, &input.citation);
        if !seen.insert(id.clone()) {
            continue;
        }
        if nodes.len() >= input.limit {
            return Ok(CitationChainReply {
                at: snapshot.reference().clone(),
                nodes,
                truncated: true,
                coverage: document_coverage(snapshot),
            });
        }
        nodes.push(CitationNode {
            id: id.clone(),
            citation: input.citation.clone(),
            fact: fact.clone(),
            quote: start.quote.clone(),
            origin: start.origin.clone(),
            custody: start.custody.clone(),
            text_hash: start.text_hash.clone(),
            depth: 0,
            parent: None,
            relation: ChainRelation::Start,
        });
        queue.push_back((0usize, fact, input.citation.clone(), id));
    }
    let mut truncated = false;
    'walk: while let Some((depth, fact, citation, parent)) = queue.pop_front() {
        if depth >= input.depth {
            continue;
        }
        for row in &rows {
            if row.cite == citation && row.fact == fact {
                continue;
            }
            let same_subject = row.fact.subject == fact.subject;
            let same_value = row.fact.value == fact.value;
            if !same_subject && !same_value {
                continue;
            }
            let id = node_id(&row.fact, &row.cite);
            if !seen.insert(id.clone()) {
                continue;
            }
            if nodes.len() >= input.limit {
                truncated = true;
                break 'walk;
            }
            let passage = snapshot.reopen(&row.cite)?;
            if !passage.facts.contains(&row.fact) {
                anyhow::bail!("chain row does not match its cited passage");
            }
            let relation = match (same_subject, same_value) {
                (true, true) => ChainRelation::SameSubjectAndValue,
                (true, false) => ChainRelation::SameSubject,
                (false, true) => ChainRelation::SameValue,
                (false, false) => unreachable!(),
            };
            nodes.push(CitationNode {
                id: id.clone(),
                citation: row.cite.clone(),
                fact: row.fact.clone(),
                quote: passage.quote,
                origin: passage.origin,
                custody: passage.custody,
                text_hash: passage.text_hash,
                depth: depth + 1,
                parent: Some(parent.clone()),
                relation,
            });
            queue.push_back((depth + 1, row.fact.clone(), row.cite.clone(), id));
        }
    }
    Ok(CitationChainReply {
        at: snapshot.reference().clone(),
        nodes,
        truncated,
        coverage: document_coverage(snapshot),
    })
}

/// Input for challenging one asserted typed fact against a pinned corpus.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChallengeInput {
    pub claim: Fact,
    #[serde(default)]
    pub witnesses: Vec<Citation>,
}

/// How a challenged claim stands against the pinned corpus.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChallengeStatus {
    Supported,
    Contradicted,
    Unconfirmed,
    NotSearched,
}

/// One supplied witness reopened against the challenged claim.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChallengeWitness {
    pub locator: Citation,
    pub citation: CitationCheck,
    pub quote: Option<String>,
    pub support: SemanticSupport,
}

/// The challenged claim, supporting and contradicting rows, witness checks,
/// named gaps and pinned coverage.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChallengeReply {
    pub at: CorpusRef,
    pub claim: Fact,
    pub status: ChallengeStatus,
    pub supporting: Vec<Row>,
    pub contradicting: Vec<Row>,
    pub witnesses: Vec<ChallengeWitness>,
    pub gaps: Vec<String>,
    pub coverage: DocumentCoverage,
}

/// Challenge one claim against a pinned corpus, keeping supporting and
/// contradicting evidence separate and naming unread coverage.
pub fn challenge(snapshot: &Snapshot, input: &ChallengeInput) -> anyhow::Result<ChallengeReply> {
    let answer = snapshot.query(&Query {
        field: input.claim.field.clone(),
        subject: Some(input.claim.subject.clone()),
        value: None,
    })?;
    let single_valued =
        snapshot.recipe().ontology.fields.get(&input.claim.field) == Some(&Cardinality::One);
    let mut supporting = Vec::new();
    let mut contradicting = Vec::new();
    for row in answer.rows {
        let passage = snapshot.reopen(&row.cite)?;
        if !passage.facts.contains(&row.fact) {
            anyhow::bail!("challenge row does not match its cited passage");
        }
        if row.fact == input.claim {
            supporting.push(row);
        } else if single_valued
            && row.fact.subject == input.claim.subject
            && row.fact.field == input.claim.field
            && row.fact.value != input.claim.value
        {
            contradicting.push(row);
        }
    }
    let mut witnesses = Vec::new();
    for locator in &input.witnesses {
        match snapshot.reopen(locator) {
            Ok(passage) => witnesses.push(ChallengeWitness {
                locator: locator.clone(),
                citation: CitationCheck::Reopened,
                quote: Some(passage.quote.clone()),
                support: ceek_evidence::support(&passage, &input.claim),
            }),
            Err(error) => witnesses.push(ChallengeWitness {
                locator: locator.clone(),
                citation: CitationCheck::Invalid(error.to_string()),
                quote: None,
                support: SemanticSupport::Unassessed,
            }),
        }
    }
    let coverage = document_coverage(snapshot);
    let mut gaps = Vec::new();
    if !coverage.missing.is_empty() {
        gaps.push(format!("unread documents: {}", coverage.missing.join(", ")));
    }
    if answer.status == Status::NotSearched {
        gaps.push(format!("field {} was not searched", input.claim.field));
    }
    let status = if !contradicting.is_empty() {
        ChallengeStatus::Contradicted
    } else if !supporting.is_empty() {
        ChallengeStatus::Supported
    } else if answer.status == Status::SearchedNotFound {
        ChallengeStatus::Unconfirmed
    } else {
        ChallengeStatus::NotSearched
    };
    Ok(ChallengeReply {
        at: snapshot.reference().clone(),
        claim: input.claim.clone(),
        status,
        supporting,
        contradicting,
        witnesses,
        gaps,
        coverage,
    })
}

/// Stable IDs added, removed or changed between two pinned projections.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RevisionDelta {
    pub from: CorpusRef,
    pub to: CorpusRef,
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub changed: Vec<String>,
}

fn diff_fingerprints(
    from: &CorpusRef,
    to: &CorpusRef,
    old: BTreeMap<String, serde_json::Value>,
    new: BTreeMap<String, serde_json::Value>,
) -> RevisionDelta {
    let mut keys: BTreeSet<String> = old.keys().cloned().collect();
    keys.extend(new.keys().cloned());
    let mut added = Vec::new();
    let mut removed = Vec::new();
    let mut changed = Vec::new();
    for key in keys {
        match (old.get(&key), new.get(&key)) {
            (None, Some(_)) => added.push(key),
            (Some(_), None) => removed.push(key),
            (Some(a), Some(b)) if a != b => changed.push(key),
            _ => {}
        }
    }
    RevisionDelta {
        from: from.clone(),
        to: to.clone(),
        added,
        removed,
        changed,
    }
}

fn record_hash(document: &Document) -> anyhow::Result<String> {
    Ok(format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(document)?)
    ))
}

/// One document placed in the pinned map projection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MapDocument {
    pub id: String,
    pub document: String,
    pub origin: String,
    pub custody: Custody,
    pub record_hash: String,
    pub time: Option<String>,
    pub group: Option<String>,
}

/// One conversation or group value in the pinned map projection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MapGroup {
    pub id: String,
    pub value: String,
    pub documents: Vec<String>,
}

/// A pinned map projection with stable IDs and an optional revision delta.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MapProjection {
    pub at: CorpusRef,
    pub since: Option<CorpusRef>,
    pub documents: Vec<MapDocument>,
    pub groups: Vec<MapGroup>,
    pub missing: usize,
    pub delta: Option<RevisionDelta>,
}

fn map_parts(
    snapshot: &Snapshot,
    group_by: Option<&str>,
    time_by: Option<&str>,
) -> anyhow::Result<(Vec<MapDocument>, Vec<MapGroup>, usize)> {
    let mut documents = Vec::new();
    let mut grouped: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut missing = 0;
    for document in snapshot.documents() {
        let group = group_by
            .and_then(|field| document.metadata.get(field))
            .cloned();
        let time = time_by
            .and_then(|field| document.metadata.get(field))
            .cloned();
        if group_by.is_some() {
            match &group {
                Some(value) => grouped
                    .entry(value.clone())
                    .or_default()
                    .push(document.id.clone()),
                None => missing += 1,
            }
        }
        documents.push(MapDocument {
            id: format!("document:{}", document.id),
            document: document.id.clone(),
            origin: document.origin.clone(),
            custody: document.custody.clone(),
            record_hash: record_hash(document)?,
            time,
            group,
        });
    }
    let field = group_by.unwrap_or("");
    let groups = grouped
        .into_iter()
        .map(|(value, mut documents)| {
            documents.sort();
            documents.dedup();
            MapGroup {
                id: format!("group:{field}:{value}"),
                value,
                documents,
            }
        })
        .collect();
    Ok((documents, groups, missing))
}

fn map_fingerprints(
    documents: &[MapDocument],
    groups: &[MapGroup],
) -> anyhow::Result<BTreeMap<String, serde_json::Value>> {
    let mut map = BTreeMap::new();
    for document in documents {
        map.insert(document.id.clone(), serde_json::to_value(document)?);
    }
    for group in groups {
        map.insert(group.id.clone(), serde_json::to_value(group)?);
    }
    Ok(map)
}

/// Build a pinned map projection and, when `since` is supplied, the stable-ID
/// delta from that revision to the target revision.
pub fn map_projection(
    root: &Path,
    at: &Option<CorpusRef>,
    since: &Option<CorpusRef>,
    group_by: Option<&str>,
    time_by: Option<&str>,
) -> anyhow::Result<MapProjection> {
    let store = Store::new(root);
    let target = open_at(&store, at)?;
    let (documents, groups, missing) = map_parts(&target, group_by, time_by)?;
    let delta = match since {
        Some(from) => {
            let old = store.open(from)?;
            let (old_docs, old_groups, _) = map_parts(&old, group_by, time_by)?;
            Some(diff_fingerprints(
                from,
                target.reference(),
                map_fingerprints(&old_docs, &old_groups)?,
                map_fingerprints(&documents, &groups)?,
            ))
        }
        None => None,
    };
    Ok(MapProjection {
        at: target.reference().clone(),
        since: since.clone(),
        documents,
        groups,
        missing,
        delta,
    })
}

/// One metadata key and how many pinned documents carry it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExploreField {
    pub id: String,
    pub field: String,
    pub documents: usize,
}

/// One value count in the pinned explore projection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExploreGroup {
    pub id: String,
    pub value: String,
    pub documents: usize,
}

/// One pinned document summary in the explore projection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExploreDocument {
    pub id: String,
    pub document: String,
    pub origin: String,
    pub custody: Custody,
    pub record_hash: String,
}

/// A pinned explore projection with stable IDs and an optional revision delta.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExploreProjection {
    pub at: CorpusRef,
    pub since: Option<CorpusRef>,
    pub total: usize,
    pub matched: usize,
    pub missing: usize,
    pub fields: Vec<ExploreField>,
    /// Every distinct group before `limit`; `groups` may be shorter. Zero
    /// when no `by` field was asked for.
    pub total_groups: usize,
    pub groups: Vec<ExploreGroup>,
    pub documents: Vec<ExploreDocument>,
    pub delta: Option<RevisionDelta>,
}

struct ExploreParts {
    total: usize,
    matched: usize,
    missing: usize,
    fields: Vec<ExploreField>,
    total_groups: usize,
    groups: Vec<ExploreGroup>,
    documents: Vec<ExploreDocument>,
}

fn explore_parts(
    snapshot: &Snapshot,
    fields: &BTreeMap<String, String>,
    contains: Option<&str>,
    by: Option<&str>,
    limit: usize,
) -> anyhow::Result<ExploreParts> {
    let selection = ceek_records::select(snapshot.documents(), fields, contains, limit)?;
    let grouped = match by {
        Some(by) => Some(ceek_records::groups(
            snapshot.documents(),
            fields,
            contains,
            by,
            0,
            limit,
        )?),
        None => None,
    };
    let mut field_counts: BTreeMap<String, usize> = BTreeMap::new();
    for document in snapshot.documents() {
        for key in document.metadata.keys() {
            *field_counts.entry(key.clone()).or_insert(0) += 1;
        }
    }
    let fields_out = field_counts
        .into_iter()
        .map(|(field, documents)| ExploreField {
            id: format!("field:{field}"),
            field,
            documents,
        })
        .collect();
    let (matched, missing, total_groups, groups) = match grouped {
        Some(grouped) => (
            grouped.matched,
            grouped.missing,
            grouped.total_groups,
            grouped
                .counts
                .into_iter()
                .map(|(value, documents)| ExploreGroup {
                    id: format!("group:{}:{value}", by.unwrap_or("")),
                    value,
                    documents,
                })
                .collect(),
        ),
        None => (selection.total, 0, 0, Vec::new()),
    };
    let by_id: BTreeMap<&str, &Document> = snapshot
        .documents()
        .iter()
        .map(|document| (document.id.as_str(), document))
        .collect();
    let mut documents = Vec::with_capacity(selection.ids.len());
    for id in selection.ids {
        let document = by_id
            .get(id.as_str())
            .ok_or_else(|| anyhow::anyhow!("selected document {id} is not held"))?;
        documents.push(ExploreDocument {
            id: format!("document:{}", document.id),
            document: document.id.clone(),
            origin: document.origin.clone(),
            custody: document.custody.clone(),
            record_hash: record_hash(document)?,
        });
    }
    Ok(ExploreParts {
        total: snapshot.documents().len(),
        matched,
        missing,
        fields: fields_out,
        total_groups,
        groups,
        documents,
    })
}

fn explore_fingerprints(
    parts: &ExploreParts,
) -> anyhow::Result<BTreeMap<String, serde_json::Value>> {
    let mut map = BTreeMap::new();
    for field in &parts.fields {
        map.insert(field.id.clone(), serde_json::to_value(field)?);
    }
    for group in &parts.groups {
        map.insert(group.id.clone(), serde_json::to_value(group)?);
    }
    for document in &parts.documents {
        map.insert(document.id.clone(), serde_json::to_value(document)?);
    }
    Ok(map)
}

/// Build a pinned explore projection over exact metadata filters and an
/// optional literal text match, with an optional stable-ID revision delta.
pub fn explore_projection(
    root: &Path,
    at: &Option<CorpusRef>,
    since: &Option<CorpusRef>,
    fields: &BTreeMap<String, String>,
    contains: Option<&str>,
    by: Option<&str>,
    limit: usize,
) -> anyhow::Result<ExploreProjection> {
    if limit == 0 {
        anyhow::bail!("explore limit must be greater than zero");
    }
    let store = Store::new(root);
    let target = open_at(&store, at)?;
    let parts = explore_parts(&target, fields, contains, by, limit)?;
    // The delta compares every match and every group, never two pages: an ID
    // that only moved past `limit` is still held, and a limited view cannot
    // prove its absence (rewrite/audits/clients.md B1).
    let delta = match since {
        Some(from) => {
            let old = store.open(from)?;
            let old_all = explore_parts(&old, fields, contains, by, usize::MAX)?;
            let new_all = explore_parts(&target, fields, contains, by, usize::MAX)?;
            Some(diff_fingerprints(
                from,
                target.reference(),
                explore_fingerprints(&old_all)?,
                explore_fingerprints(&new_all)?,
            ))
        }
        None => None,
    };
    Ok(ExploreProjection {
        at: target.reference().clone(),
        since: since.clone(),
        total: parts.total,
        matched: parts.matched,
        missing: parts.missing,
        fields: parts.fields,
        total_groups: parts.total_groups,
        groups: parts.groups,
        documents: parts.documents,
        delta,
    })
}

/// One claim row in the pinned claims projection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClaimItem {
    pub id: String,
    pub fact: Fact,
    pub citation: Citation,
    pub quote: String,
    pub origin: String,
    pub custody: Custody,
    pub text_hash: String,
}

/// A pinned claims projection with stable IDs and an optional revision delta.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClaimProjection {
    pub at: CorpusRef,
    pub since: Option<CorpusRef>,
    pub claims: Vec<ClaimItem>,
    pub delta: Option<RevisionDelta>,
}

fn claim_parts(snapshot: &Snapshot) -> anyhow::Result<Vec<ClaimItem>> {
    let mut claims = Vec::new();
    for row in all_rows(snapshot)? {
        let passage = snapshot.reopen(&row.cite)?;
        if !passage.facts.contains(&row.fact) {
            anyhow::bail!("claim row does not match its cited passage");
        }
        let id = format!(
            "claim:{}:{}:{}:{}:{}:{}",
            row.cite.document,
            row.cite.start,
            row.cite.end,
            row.fact.field,
            row.fact.subject,
            row.fact.value
        );
        claims.push(ClaimItem {
            id,
            fact: row.fact,
            citation: row.cite,
            quote: passage.quote,
            origin: passage.origin,
            custody: passage.custody,
            text_hash: passage.text_hash,
        });
    }
    claims.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(claims)
}

fn claim_fingerprints(claims: &[ClaimItem]) -> anyhow::Result<BTreeMap<String, serde_json::Value>> {
    #[derive(Serialize)]
    struct Fingerprint<'a> {
        id: &'a str,
        fact: &'a Fact,
        document: &'a str,
        record_hash: &'a str,
        start: usize,
        end: usize,
        quote_hash: &'a str,
        quote: &'a str,
        origin: &'a str,
        custody: &'a Custody,
        text_hash: &'a str,
    }
    let mut map = BTreeMap::new();
    for claim in claims {
        let value = serde_json::to_value(Fingerprint {
            id: &claim.id,
            fact: &claim.fact,
            document: &claim.citation.document,
            record_hash: &claim.citation.record_hash,
            start: claim.citation.start,
            end: claim.citation.end,
            quote_hash: &claim.citation.quote_hash,
            quote: &claim.quote,
            origin: &claim.origin,
            custody: &claim.custody,
            text_hash: &claim.text_hash,
        })?;
        map.insert(claim.id.clone(), value);
    }
    Ok(map)
}

/// Build a pinned claims projection and, when `since` is supplied, the stable
/// ID delta that ignores the pin inside each citation.
pub fn claim_projection(
    root: &Path,
    at: &Option<CorpusRef>,
    since: &Option<CorpusRef>,
) -> anyhow::Result<ClaimProjection> {
    let store = Store::new(root);
    let target = open_at(&store, at)?;
    let claims = claim_parts(&target)?;
    let delta = match since {
        Some(from) => {
            let old = store.open(from)?;
            let old_claims = claim_parts(&old)?;
            Some(diff_fingerprints(
                from,
                target.reference(),
                claim_fingerprints(&old_claims)?,
                claim_fingerprints(&claims)?,
            ))
        }
        None => None,
    };
    Ok(ClaimProjection {
        at: target.reference().clone(),
        since: since.clone(),
        claims,
        delta,
    })
}

/// Typed request examples for every endpoint added by this row, for client
/// owners to mirror in their own transport layers.
pub fn client_request_examples() -> Vec<(&'static str, Envelope)> {
    let pin = CorpusRef {
        version: 1,
        corpus: "example".into(),
        revision: "0".repeat(64),
    };
    let envelope = |request: Request| Envelope {
        version: PROTOCOL_VERSION,
        request,
    };
    vec![
        (
            "plan bounded question",
            envelope(Request::Questions {
                root: "corpus".into(),
                at: Some(pin.clone()),
                input: "question.json".into(),
            }),
        ),
        (
            "survey pinned corpora",
            envelope(Request::Survey {
                roots: vec!["left".into(), "right".into()],
                pins: vec![Some(pin.clone()), None],
                query: Query::field("record.cost"),
            }),
        ),
        (
            "start local investigation",
            envelope(Request::Investigate {
                roots: vec!["corpus".into()],
                pins: vec![Some(pin.clone())],
                run: "run".into(),
                input: "start.json".into(),
                step: false,
            }),
        ),
        (
            "resume local investigation",
            envelope(Request::ResumeInvestigation {
                roots: vec!["corpus".into()],
                pins: vec![Some(pin.clone())],
                run: "run".into(),
                input: "resume.json".into(),
                step: false,
            }),
        ),
        (
            "consult a stretch",
            envelope(Request::Consult {
                root: "corpus".into(),
                at: Some(pin.clone()),
                input: "consult.json".into(),
            }),
        ),
        (
            "walk citation chain",
            envelope(Request::CitationChain {
                root: "corpus".into(),
                at: Some(pin.clone()),
                input: "chain.json".into(),
            }),
        ),
        (
            "challenge a claim",
            envelope(Request::Challenge {
                root: "corpus".into(),
                at: Some(pin.clone()),
                input: "challenge.json".into(),
            }),
        ),
        (
            "render audited investigation",
            envelope(Request::RenderInvestigation {
                roots: vec!["corpus".into()],
                pins: vec![Some(pin.clone())],
                run: "run".into(),
            }),
        ),
        (
            "pinned map projection",
            envelope(Request::Map {
                root: "corpus".into(),
                at: Some(pin.clone()),
                since: None,
                group_by: Some("thread".into()),
                time_by: Some("date".into()),
            }),
        ),
        (
            "pinned explore projection",
            envelope(Request::Explore {
                root: "corpus".into(),
                at: Some(pin.clone()),
                since: None,
                fields: BTreeMap::new(),
                contains: None,
                by: Some("author".into()),
                limit: 10,
            }),
        ),
        (
            "pinned claim projection",
            envelope(Request::Claims {
                root: "corpus".into(),
                at: Some(pin),
                since: None,
            }),
        ),
    ]
}
