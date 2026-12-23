//! Typed host command boundary.
//!
//! Every client sends a versioned [`Request`] to a [`Host`] and receives a
//! typed [`Reply`]. A host carries an explicit [`Capability`] and a set of
//! allowed roots. Version, capability, operation and path authorization are
//! checked before any file or corpus I/O; an exact selector is required before
//! a pinned read. The CLI is a thin mapping onto the same requests.
//!
//! Portable publication goes through [`Request::Publish`] (delegating to
//! `Store::export`) with a named license and a grant that releases every
//! document; portable
//! installs validate the same identity in the layer loader. The local v1
//! [`Request::Pack`] and [`Request::Install`] keep their explicit local
//! semantics, while `publish`/`install` never silently substitute a missing
//! license, grant, record or pin. Evidence actions return their pin, coverage
//! and typed refusal, and corrections live in one atomic journal
//! ([`journal::CorrectionJournal`]).

pub mod consult;
pub mod journal;

use crate::acquisition::Cancellation;
use crate::api::journal::{
    SnapshotRulings, document_coverage, history as correction_history, record_correction,
};
use crate::history::{self, Journal, State};
use crate::model::LocalReader;
use crate::{Change, Grouping, Receipt, Selection};
use anyhow::{Context, ensure};
use ceek_corpus::portable::ExportOptions;
use ceek_corpus::retrieval::{Embeddings, SearchRequest};
use ceek_corpus::{AttributeType, ClaimRecord, ClaimValue, Recipe, Snapshot, Store};
use ceek_evidence::sentences;
use ceek_records::query::{AttributeKind, ClaimQuery, QueryRecord, QuerySchema, QueryType};
use ceek_records::{Provenance, Record, Retained, align, links};
use ceek_research::{Plan, Run};
use corpus_protocol::{
    Citation, CorpusRef, Custody, Document, Passage, Query, Read, Row, Verification,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fmt, fs,
    path::{Component, Path, PathBuf},
};

pub use ceek_corpus::portable::Grant as ExportGrant;
pub use consult::{
    ChainRelation, ChallengeInput, ChallengeReply, ChallengeStatus, ChallengeWitness,
    CitationChainInput, CitationChainReply, CitationNode, ClaimItem, ClaimProjection,
    Consideration, ConsultInput, ConsultReply, ExploreDocument, ExploreField, ExploreGroup,
    ExploreProjection, InvestigationJudgeInput, InvestigationModelInput, InvestigationReply,
    InvestigationResume, InvestigationStart, MapDocument, MapGroup, MapProjection, QuestionInput,
    QuestionsReply, RevisionDelta, SurveyReply, TextRange, client_request_examples,
};
pub use journal::{
    AlignInput, AlignRecordInput, AlignReply, AlignSide, AlignedCandidate, CorrectionHistoryEntry,
    CorrectionHistoryReply, CorrectionInput, CorrectionJournal, CorrectionRecord, CorrectionReply,
    CorrectionState, Corroboration, DocumentCoverage, DuplicateWitness, EvidenceStatement,
    Falsification, FalsifyReply, ProgressReply, ProgressState, ProveReply, RecipeTestReply,
    RecordedCorrection, RulingCheck, RulingQuery, RulingVerdict, RulingsReply, StatementConflict,
    StatementReopening, StatementResult, Unverifiable, UnverifiablePortion, VerifyReply,
    WitnessResult,
};

/// The host command protocol version. A request with any other version is
/// refused before capabilities, paths or operations are considered.
pub const PROTOCOL_VERSION: u32 = 1;

/// What a host may do. A read-only host never mutates a root or journal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Capability {
    ReadOnly,
    Writer,
}

impl Capability {
    /// Whether this capability permits the named operation.
    pub fn allows(self, operation: Operation) -> bool {
        match self {
            Self::Writer => true,
            Self::ReadOnly => !matches!(
                operation,
                Operation::Build
                    | Operation::Refresh
                    | Operation::Rebuild
                    | Operation::Pack
                    | Operation::Publish
                    | Operation::Install
                    | Operation::Research
                    | Operation::Resume
                    | Operation::Reuse
                    | Operation::KeepQuery
                    | Operation::UpdateJournal
                    | Operation::Correction
                    | Operation::Investigate
                    | Operation::ResumeInvestigation
            ),
        }
    }

    /// The operations this capability exposes, in declaration order.
    pub fn operations(self) -> Vec<Operation> {
        ALL_OPERATIONS
            .into_iter()
            .filter(|operation| self.allows(*operation))
            .collect()
    }

    fn label(self) -> &'static str {
        match self {
            Self::ReadOnly => "read-only",
            Self::Writer => "writer",
        }
    }
}

/// A named host operation, as reported by capabilities and used in refusals.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Operation {
    Capabilities,
    Build,
    Refresh,
    Rebuild,
    Ask,
    Compare,
    Read,
    Check,
    Pack,
    Install,
    Research,
    Resume,
    Reuse,
    Select,
    VerifyPackage,
    VerifyRun,
    Groups,
    RenderVerified,
    KeepQuery,
    UpdateJournal,
    InspectArchive,
    RecipeTest,
    Progress,
    Search,
    Rulings,
    Join,
    Align,
    Publish,
    Verify,
    Prove,
    Falsify,
    Correction,
    Corrections,
    Questions,
    Survey,
    Investigate,
    ResumeInvestigation,
    Consult,
    CitationChain,
    Challenge,
    RenderInvestigation,
    Map,
    Explore,
    Claims,
    Describe,
    OpenDocument,
}

const ALL_OPERATIONS: [Operation; 46] = [
    Operation::Capabilities,
    Operation::Build,
    Operation::Refresh,
    Operation::Rebuild,
    Operation::Ask,
    Operation::Compare,
    Operation::Read,
    Operation::Check,
    Operation::Pack,
    Operation::Install,
    Operation::Research,
    Operation::Resume,
    Operation::Reuse,
    Operation::Select,
    Operation::VerifyPackage,
    Operation::VerifyRun,
    Operation::Groups,
    Operation::RenderVerified,
    Operation::KeepQuery,
    Operation::UpdateJournal,
    Operation::InspectArchive,
    Operation::RecipeTest,
    Operation::Progress,
    Operation::Search,
    Operation::Rulings,
    Operation::Join,
    Operation::Align,
    Operation::Publish,
    Operation::Verify,
    Operation::Prove,
    Operation::Falsify,
    Operation::Correction,
    Operation::Corrections,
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
    Operation::Describe,
    Operation::OpenDocument,
];

impl Operation {
    fn name(self) -> &'static str {
        match self {
            Self::Capabilities => "capabilities",
            Self::Build => "build",
            Self::Refresh => "refresh",
            Self::Rebuild => "rebuild",
            Self::Ask => "ask",
            Self::Compare => "compare",
            Self::Read => "read",
            Self::Check => "check",
            Self::Pack => "pack",
            Self::Install => "install",
            Self::Research => "research",
            Self::Resume => "resume",
            Self::Reuse => "reuse",
            Self::Select => "select",
            Self::VerifyPackage => "verify-package",
            Self::VerifyRun => "verify-run",
            Self::Groups => "groups",
            Self::RenderVerified => "render-verified",
            Self::KeepQuery => "keep-query",
            Self::UpdateJournal => "update-journal",
            Self::InspectArchive => "inspect-archive",
            Self::RecipeTest => "recipe-test",
            Self::Progress => "progress",
            Self::Search => "search",
            Self::Rulings => "rulings",
            Self::Join => "join",
            Self::Align => "align",
            Self::Publish => "publish",
            Self::Verify => "verify",
            Self::Prove => "prove",
            Self::Falsify => "falsify",
            Self::Correction => "correction",
            Self::Corrections => "corrections",
            Self::Questions => "questions",
            Self::Survey => "survey",
            Self::Investigate => "investigate",
            Self::ResumeInvestigation => "resume-investigation",
            Self::Consult => "consult",
            Self::CitationChain => "citation-chain",
            Self::Challenge => "challenge",
            Self::RenderInvestigation => "render-investigation",
            Self::Map => "map",
            Self::Explore => "explore",
            Self::Claims => "claims",
            Self::Describe => "describe",
            Self::OpenDocument => "open-document",
        }
    }
}

/// The capability manifest returned by [`Request::Capabilities`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Capabilities {
    pub version: u32,
    pub capability: Capability,
    pub read_only: bool,
    pub operations: Vec<Operation>,
}

/// An exact citation selector. Every field is required; a missing field is a
/// refusal before any snapshot is opened, never a digest-only fallback.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExactSelector {
    pub at: Option<CorpusRef>,
    pub document: Option<String>,
    pub record_hash: Option<String>,
    pub start: Option<usize>,
    pub end: Option<usize>,
    pub quote_hash: Option<String>,
}

impl ExactSelector {
    /// Build a complete selector from an issued citation.
    pub fn from_citation(citation: &Citation) -> Self {
        Self {
            at: Some(citation.at.clone()),
            document: Some(citation.document.clone()),
            record_hash: Some(citation.record_hash.clone()),
            start: Some(citation.start),
            end: Some(citation.end),
            quote_hash: Some(citation.quote_hash.clone()),
        }
    }

    /// Require every exact field before I/O and return the citation.
    pub fn require(&self) -> HostResult<Citation> {
        let at = self.at.clone().ok_or(HostError::MissingSelector("at"))?;
        let document = self
            .document
            .clone()
            .filter(|value| !value.is_empty())
            .ok_or(HostError::MissingSelector("document"))?;
        let record_hash = self
            .record_hash
            .clone()
            .filter(|value| !value.is_empty())
            .ok_or(HostError::MissingSelector("record_hash"))?;
        let start = self.start.ok_or(HostError::MissingSelector("start"))?;
        let end = self.end.ok_or(HostError::MissingSelector("end"))?;
        let quote_hash = self
            .quote_hash
            .clone()
            .filter(|value| !value.is_empty())
            .ok_or(HostError::MissingSelector("quote_hash"))?;
        Ok(Citation {
            at,
            document,
            record_hash,
            start,
            end,
            quote_hash,
        })
    }
}

/// A citation supplied either as an exact selector or as a JSON file path.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum CitationInput {
    Exact(ExactSelector),
    File(PathBuf),
}

/// A typed host request. The operation is the serialized tag.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case")]
pub enum Request {
    Capabilities,
    Build {
        root: PathBuf,
        recipe: PathBuf,
        source: PathBuf,
        metadata: Option<PathBuf>,
        refresh: bool,
        reader_model: Option<String>,
        local_reader_port: Option<u16>,
    },
    Rebuild {
        root: PathBuf,
    },
    Ask {
        root: PathBuf,
        field: String,
        subject: Option<String>,
        value: Option<String>,
    },
    Compare {
        root: PathBuf,
        receipt: PathBuf,
    },
    Read {
        root: PathBuf,
        citation: CitationInput,
    },
    Check {
        root: PathBuf,
        row: PathBuf,
        citation_only: bool,
    },
    Pack {
        root: PathBuf,
        directory: PathBuf,
    },
    Install {
        root: PathBuf,
        directory: PathBuf,
        reference: PathBuf,
    },
    Research {
        root: PathBuf,
        plan: PathBuf,
        run: PathBuf,
        step: bool,
    },
    Resume {
        root: PathBuf,
        run: PathBuf,
        plan: Option<PathBuf>,
    },
    Reuse {
        root: PathBuf,
        run: PathBuf,
        destination: PathBuf,
    },
    Select {
        root: PathBuf,
        fields: BTreeMap<String, String>,
        contains: Option<String>,
        limit: usize,
    },
    VerifyPackage {
        package: PathBuf,
        reference: PathBuf,
    },
    VerifyRun {
        root: PathBuf,
        report: PathBuf,
        plan: PathBuf,
    },
    Groups {
        root: PathBuf,
        fields: BTreeMap<String, String>,
        contains: Option<String>,
        by: String,
        offset: usize,
        limit: usize,
    },
    RenderVerified {
        root: PathBuf,
        report: PathBuf,
        plan: PathBuf,
    },
    KeepQuery {
        root: PathBuf,
        journal: PathBuf,
        name: String,
        query: Query,
    },
    UpdateJournal {
        root: PathBuf,
        journal: PathBuf,
    },
    InspectArchive {
        root: PathBuf,
        journal: PathBuf,
    },
    RecipeTest {
        recipe: PathBuf,
        source: PathBuf,
    },
    Progress {
        root: PathBuf,
    },
    Search {
        root: PathBuf,
        input: PathBuf,
    },
    Rulings {
        root: PathBuf,
        at: Option<CorpusRef>,
    },
    Join {
        left_root: PathBuf,
        right_root: PathBuf,
        left_at: Option<CorpusRef>,
        right_at: Option<CorpusRef>,
        left_field: String,
        right_field: String,
        offset: usize,
        limit: usize,
    },
    Align {
        left_root: PathBuf,
        right_root: PathBuf,
        left_at: Option<CorpusRef>,
        right_at: Option<CorpusRef>,
        input: PathBuf,
    },
    Publish {
        root: PathBuf,
        at: Option<CorpusRef>,
        directory: PathBuf,
        license: String,
        grant: ExportGrant,
        embeddings: Option<PathBuf>,
    },
    Verify {
        root: PathBuf,
        at: Option<CorpusRef>,
        input: PathBuf,
    },
    Prove {
        root: PathBuf,
        at: Option<CorpusRef>,
        input: PathBuf,
    },
    Falsify {
        root: PathBuf,
        at: Option<CorpusRef>,
        input: PathBuf,
    },
    Correction {
        root: PathBuf,
        journal: PathBuf,
        at: Option<CorpusRef>,
        input: PathBuf,
    },
    Corrections {
        root: PathBuf,
        journal: PathBuf,
    },
    Questions {
        root: PathBuf,
        at: Option<CorpusRef>,
        input: PathBuf,
    },
    Survey {
        roots: Vec<PathBuf>,
        pins: Vec<Option<CorpusRef>>,
        query: Query,
    },
    Investigate {
        roots: Vec<PathBuf>,
        pins: Vec<Option<CorpusRef>>,
        run: PathBuf,
        input: PathBuf,
        step: bool,
    },
    ResumeInvestigation {
        roots: Vec<PathBuf>,
        pins: Vec<Option<CorpusRef>>,
        run: PathBuf,
        input: PathBuf,
        step: bool,
    },
    Consult {
        root: PathBuf,
        at: Option<CorpusRef>,
        input: PathBuf,
    },
    CitationChain {
        root: PathBuf,
        at: Option<CorpusRef>,
        input: PathBuf,
    },
    Challenge {
        root: PathBuf,
        at: Option<CorpusRef>,
        input: PathBuf,
    },
    RenderInvestigation {
        roots: Vec<PathBuf>,
        pins: Vec<Option<CorpusRef>>,
        run: PathBuf,
    },
    Map {
        root: PathBuf,
        at: Option<CorpusRef>,
        since: Option<CorpusRef>,
        group_by: Option<String>,
        time_by: Option<String>,
    },
    Explore {
        root: PathBuf,
        at: Option<CorpusRef>,
        since: Option<CorpusRef>,
        fields: BTreeMap<String, String>,
        contains: Option<String>,
        by: Option<String>,
        limit: usize,
    },
    Claims {
        root: PathBuf,
        at: Option<CorpusRef>,
        since: Option<CorpusRef>,
    },
    Describe {
        root: PathBuf,
    },
    OpenDocument {
        root: PathBuf,
        at: Option<CorpusRef>,
        document: Option<String>,
        record_hash: Option<String>,
    },
}

impl Request {
    /// The operation named by this request.
    pub fn operation(&self) -> Operation {
        match self {
            Self::Capabilities => Operation::Capabilities,
            Self::Build { refresh: true, .. } => Operation::Refresh,
            Self::Build { refresh: false, .. } => Operation::Build,
            Self::Rebuild { .. } => Operation::Rebuild,
            Self::Ask { .. } => Operation::Ask,
            Self::Compare { .. } => Operation::Compare,
            Self::Read { .. } => Operation::Read,
            Self::Check { .. } => Operation::Check,
            Self::Pack { .. } => Operation::Pack,
            Self::Install { .. } => Operation::Install,
            Self::Research { .. } => Operation::Research,
            Self::Resume { .. } => Operation::Resume,
            Self::Reuse { .. } => Operation::Reuse,
            Self::Select { .. } => Operation::Select,
            Self::VerifyPackage { .. } => Operation::VerifyPackage,
            Self::VerifyRun { .. } => Operation::VerifyRun,
            Self::Groups { .. } => Operation::Groups,
            Self::RenderVerified { .. } => Operation::RenderVerified,
            Self::KeepQuery { .. } => Operation::KeepQuery,
            Self::UpdateJournal { .. } => Operation::UpdateJournal,
            Self::InspectArchive { .. } => Operation::InspectArchive,
            Self::RecipeTest { .. } => Operation::RecipeTest,
            Self::Progress { .. } => Operation::Progress,
            Self::Search { .. } => Operation::Search,
            Self::Rulings { .. } => Operation::Rulings,
            Self::Join { .. } => Operation::Join,
            Self::Align { .. } => Operation::Align,
            Self::Publish { .. } => Operation::Publish,
            Self::Verify { .. } => Operation::Verify,
            Self::Prove { .. } => Operation::Prove,
            Self::Falsify { .. } => Operation::Falsify,
            Self::Correction { .. } => Operation::Correction,
            Self::Corrections { .. } => Operation::Corrections,
            Self::Questions { .. } => Operation::Questions,
            Self::Survey { .. } => Operation::Survey,
            Self::Investigate { .. } => Operation::Investigate,
            Self::ResumeInvestigation { .. } => Operation::ResumeInvestigation,
            Self::Consult { .. } => Operation::Consult,
            Self::CitationChain { .. } => Operation::CitationChain,
            Self::Challenge { .. } => Operation::Challenge,
            Self::RenderInvestigation { .. } => Operation::RenderInvestigation,
            Self::Map { .. } => Operation::Map,
            Self::Explore { .. } => Operation::Explore,
            Self::Claims { .. } => Operation::Claims,
            Self::Describe { .. } => Operation::Describe,
            Self::OpenDocument { .. } => Operation::OpenDocument,
        }
    }

    /// Every filesystem path named by this request, for root authorization
    /// before any I/O.
    pub fn paths(&self) -> Vec<&Path> {
        let mut paths = Vec::new();
        fn add<'a>(paths: &mut Vec<&'a Path>, path: &'a Path) {
            paths.push(path);
        }
        match self {
            Self::Capabilities => {}
            Self::Build {
                root,
                recipe,
                source,
                metadata,
                ..
            } => {
                add(&mut paths, root);
                add(&mut paths, recipe);
                add(&mut paths, source);
                if let Some(metadata) = metadata {
                    add(&mut paths, metadata);
                }
            }
            Self::Rebuild { root }
            | Self::Ask { root, .. }
            | Self::Select { root, .. }
            | Self::Groups { root, .. } => add(&mut paths, root),
            Self::Compare { root, receipt } => {
                add(&mut paths, root);
                add(&mut paths, receipt);
            }
            Self::Read { root, citation } => {
                add(&mut paths, root);
                if let CitationInput::File(path) = citation {
                    add(&mut paths, path);
                }
            }
            Self::Check { root, row, .. } => {
                add(&mut paths, root);
                add(&mut paths, row);
            }
            Self::Pack { root, directory } => {
                add(&mut paths, root);
                add(&mut paths, directory);
            }
            Self::Install {
                root,
                directory,
                reference,
            } => {
                add(&mut paths, root);
                add(&mut paths, directory);
                add(&mut paths, reference);
            }
            Self::Research {
                root, plan, run, ..
            } => {
                add(&mut paths, root);
                add(&mut paths, plan);
                add(&mut paths, run);
            }
            Self::Resume { root, run, plan } => {
                add(&mut paths, root);
                add(&mut paths, run);
                if let Some(plan) = plan {
                    add(&mut paths, plan);
                }
            }
            Self::Reuse {
                root,
                run,
                destination,
            } => {
                add(&mut paths, root);
                add(&mut paths, run);
                add(&mut paths, destination);
            }
            Self::VerifyPackage { package, reference } => {
                add(&mut paths, package);
                add(&mut paths, reference);
            }
            Self::VerifyRun { root, report, plan }
            | Self::RenderVerified { root, report, plan } => {
                add(&mut paths, root);
                add(&mut paths, report);
                add(&mut paths, plan);
            }
            Self::KeepQuery { root, journal, .. }
            | Self::UpdateJournal { root, journal }
            | Self::InspectArchive { root, journal } => {
                add(&mut paths, root);
                add(&mut paths, journal);
            }
            Self::RecipeTest { recipe, source } => {
                add(&mut paths, recipe);
                add(&mut paths, source);
            }
            Self::Progress { root } | Self::Rulings { root, .. } => add(&mut paths, root),
            Self::Search { root, input } => {
                add(&mut paths, root);
                add(&mut paths, input);
            }
            Self::Join {
                left_root,
                right_root,
                ..
            } => {
                add(&mut paths, left_root);
                add(&mut paths, right_root);
            }
            Self::Align {
                left_root,
                right_root,
                input,
                ..
            } => {
                add(&mut paths, left_root);
                add(&mut paths, right_root);
                add(&mut paths, input);
            }
            Self::Publish {
                root,
                directory,
                embeddings,
                ..
            } => {
                add(&mut paths, root);
                add(&mut paths, directory);
                if let Some(embeddings) = embeddings {
                    add(&mut paths, embeddings);
                }
            }
            Self::Verify { root, input, .. }
            | Self::Prove { root, input, .. }
            | Self::Falsify { root, input, .. } => {
                add(&mut paths, root);
                add(&mut paths, input);
            }
            Self::Correction {
                root,
                journal,
                input,
                ..
            } => {
                add(&mut paths, root);
                add(&mut paths, journal);
                add(&mut paths, input);
            }
            Self::Corrections { root, journal } => {
                add(&mut paths, root);
                add(&mut paths, journal);
            }
            Self::Questions { root, input, .. }
            | Self::Consult { root, input, .. }
            | Self::CitationChain { root, input, .. }
            | Self::Challenge { root, input, .. } => {
                add(&mut paths, root);
                add(&mut paths, input);
            }
            Self::Survey { roots, .. } => {
                for root in roots {
                    add(&mut paths, root);
                }
            }
            Self::Investigate {
                roots, run, input, ..
            }
            | Self::ResumeInvestigation {
                roots, run, input, ..
            } => {
                for root in roots {
                    add(&mut paths, root);
                }
                add(&mut paths, run);
                add(&mut paths, input);
            }
            Self::RenderInvestigation { roots, run, .. } => {
                for root in roots {
                    add(&mut paths, root);
                }
                add(&mut paths, run);
            }
            Self::Map { root, .. }
            | Self::Explore { root, .. }
            | Self::Claims { root, .. }
            | Self::Describe { root }
            | Self::OpenDocument { root, .. } => add(&mut paths, root),
        }
        paths
    }
}

/// A versioned request envelope for clients that send both fields together.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Envelope {
    pub version: u32,
    pub request: Request,
}

/// A typed host reply. Serialized without a wrapper so the CLI output stays
/// backward compatible with each operation's existing JSON shape.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Reply {
    Capabilities(Capabilities),
    CorpusRef(CorpusRef),
    Receipt(Receipt),
    Change(Change),
    Passage(Passage),
    Verification(Verification),
    Run(Run),
    Selection(Selection),
    Grouping(Grouping),
    Journal(Journal),
    Update(UpdateReply),
    Archive(Archive),
    RecipeTest(RecipeTestReply),
    Progress(ProgressReply),
    Search(ceek_corpus::retrieval::SearchResult),
    Rulings(RulingsReply),
    Join(ceek_records::Links),
    Align(AlignReply),
    Verify(VerifyReply),
    Prove(ProveReply),
    Falsify(FalsifyReply),
    Correction(CorrectionReply),
    Corrections(CorrectionHistoryReply),
    Questions(QuestionsReply),
    Survey(SurveyReply),
    Investigation(InvestigationReply),
    Consult(ConsultReply),
    CitationChain(CitationChainReply),
    Challenge(ChallengeReply),
    Map(MapProjection),
    Explore(ExploreProjection),
    Claims(ClaimProjection),
    Describe(DescribeReply),
    Document(DocumentReply),
    Text(String),
}

/// The read-only description of one corpus root for the live viewer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DescribeReply {
    pub corpus: String,
    pub scope: String,
    pub current: Option<CorpusRef>,
    pub revisions: Vec<CorpusRef>,
    /// v1 stores hold no media layer. The absence is named, never omitted.
    pub missing_media: String,
}

/// One exact pinned document read. The record hash is required and checked
/// against the held document, so a stale or mismatched hash is refused rather
/// than falling back to a digest-only or current-revision read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DocumentReply {
    pub at: CorpusRef,
    pub document: String,
    pub origin: String,
    pub custody: Custody,
    pub record_hash: String,
    pub text_hash: String,
    pub text: String,
    pub metadata: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub citation: Option<Citation>,
}

/// The reply to a typed claim query: the pinned revision, the count of every
/// match before the limit, and the ordered limited rows with ids, attributes
/// and citations.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClaimQueryReply {
    pub at: CorpusRef,
    pub total: usize,
    pub rows: Vec<ceek_records::QueryRow>,
}

/// Evaluate one typed claim query over the claim and entity records of a
/// pinned snapshot (or the current snapshot when `at` is absent).
pub fn claim_query(
    root: &Path,
    at: &Option<CorpusRef>,
    query: &ClaimQuery,
    limit: usize,
) -> anyhow::Result<ClaimQueryReply> {
    let store = Store::new(root);
    let snapshot = open_snapshot(&store, at)?;
    let schema = query_schema(&snapshot);
    let records = snapshot
        .claims()
        .iter()
        .map(query_record)
        .collect::<anyhow::Result<Vec<_>>>()?;
    let result = ceek_records::query::evaluate(&schema, &records, query, limit)?;
    Ok(ClaimQueryReply {
        at: snapshot.reference().clone(),
        total: result.total,
        rows: result.rows,
    })
}

fn query_schema(snapshot: &Snapshot) -> QuerySchema {
    let mut types = BTreeMap::new();
    for decl in &snapshot.recipe().types {
        let attributes = decl
            .attributes
            .iter()
            .map(|attribute| {
                let kind = match attribute.kind {
                    AttributeType::Text => AttributeKind::Text,
                    AttributeType::Quantity => AttributeKind::Quantity,
                    AttributeType::Ref => {
                        AttributeKind::Ref(attribute.of.clone().unwrap_or_default())
                    }
                };
                (attribute.name.clone(), kind)
            })
            .collect();
        types.insert(decl.name.clone(), QueryType { attributes });
    }
    QuerySchema { types }
}

fn query_record(record: &ClaimRecord) -> anyhow::Result<QueryRecord> {
    let mut attributes = BTreeMap::new();
    for (name, value) in &record.attributes {
        let value = match value {
            ClaimValue::Text(text) => ceek_records::QueryValue::Text(text.clone()),
            ClaimValue::Number(number) => {
                let quantity = ceek_records::Quantity::parse(&number.to_string())
                    .map_err(|e| anyhow::anyhow!("claim {} attribute {name}: {e}", record.id))?;
                ceek_records::QueryValue::Number(quantity)
            }
        };
        attributes.insert(name.clone(), value);
    }
    Ok(QueryRecord {
        id: record.id.clone(),
        r#type: record.r#type.clone(),
        attributes,
        citations: record.citations.clone(),
        entity: record.entity,
        identity: record.identity.clone(),
    })
}

/// The reply to a journal update, carrying the new pin, journal and change
/// flag without exposing the history module's non-serializable wrapper.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateReply {
    pub at: CorpusRef,
    pub journal: Journal,
    pub changed: bool,
}

/// The reply to archive inspection: the current pin and the journal with each
/// finding's state, source change and answer change verified and recomputed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Archive {
    pub at: CorpusRef,
    pub journal: Journal,
}

/// A typed refusal from the host boundary.
#[derive(Debug)]
pub enum HostError {
    UnsupportedVersion {
        requested: u32,
        supported: u32,
    },
    CapabilityDenied {
        capability: Capability,
        operation: Operation,
    },
    PathDenied {
        path: PathBuf,
    },
    MissingSelector(&'static str),
    StalePin {
        side: &'static str,
        expected: Box<CorpusRef>,
        current: Box<CorpusRef>,
    },
    Cancelled,
    Operation(anyhow::Error),
}

impl fmt::Display for HostError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedVersion {
                requested,
                supported,
            } => write!(
                f,
                "unsupported host version {requested}; supported version is {supported}"
            ),
            Self::CapabilityDenied {
                capability,
                operation,
            } => write!(
                f,
                "{} capability cannot perform {}",
                capability.label(),
                operation.name()
            ),
            Self::PathDenied { path } => {
                write!(f, "path {} is outside allowed roots", path.display())
            }
            Self::MissingSelector(field) => write!(f, "missing exact selector: {field}"),
            Self::StalePin {
                side,
                expected,
                current,
            } => write!(
                f,
                "stale {side} pin {}@{}; current is {}@{}",
                expected.corpus, expected.revision, current.corpus, current.revision
            ),
            Self::Cancelled => write!(f, "operation cancelled"),
            Self::Operation(error) => write!(f, "{error:#}"),
        }
    }
}

impl std::error::Error for HostError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Operation(error) => Some(error.as_ref()),
            _ => None,
        }
    }
}

impl From<anyhow::Error> for HostError {
    fn from(error: anyhow::Error) -> Self {
        Self::Operation(error)
    }
}

impl From<corpus_protocol::Refusal> for HostError {
    fn from(refusal: corpus_protocol::Refusal) -> Self {
        Self::Operation(anyhow::Error::new(refusal))
    }
}

/// Result type for the typed host boundary.
pub type HostResult<T> = Result<T, HostError>;

/// A host with explicit capability and allowed roots.
#[derive(Clone, Debug)]
pub struct Host {
    capability: Capability,
    allowed_roots: Vec<PathBuf>,
}

impl Host {
    /// Create a host with no allowed roots; every path-bearing request is
    /// refused until a root is allowed.
    pub fn new(capability: Capability) -> Self {
        Self {
            capability,
            allowed_roots: Vec::new(),
        }
    }

    /// Allow a root directory or explicit path for this host.
    pub fn allow_root(&mut self, root: impl Into<PathBuf>) {
        self.allowed_roots.push(root.into());
    }

    /// Builder form of [`Host::allow_root`].
    pub fn allowing(mut self, root: impl Into<PathBuf>) -> Self {
        self.allow_root(root);
        self
    }

    /// The capability this host carries.
    pub fn capability(&self) -> Capability {
        self.capability
    }

    /// The roots this host allows.
    pub fn allowed_roots(&self) -> &[PathBuf] {
        &self.allowed_roots
    }

    /// Evaluate a typed claim query against one pinned snapshot. The root is
    /// authorized before any snapshot or record I/O; a query is read-only.
    pub fn query_claims(
        &self,
        root: &Path,
        at: Option<CorpusRef>,
        query: &ClaimQuery,
        limit: usize,
    ) -> HostResult<ClaimQueryReply> {
        self.authorize(root)?;
        Ok(claim_query(root, &at, query, limit)?)
    }

    /// Dispatch a versioned envelope.
    pub fn call(&self, envelope: &Envelope) -> HostResult<Reply> {
        self.dispatch(envelope.version, envelope.request.clone())
    }

    /// Dispatch a versioned envelope with an explicit cancellation handle.
    pub fn call_with_cancel(
        &self,
        envelope: &Envelope,
        cancellation: &Cancellation,
    ) -> HostResult<Reply> {
        self.dispatch_with_cancel(envelope.version, envelope.request.clone(), cancellation)
    }

    /// Validate version, capability, paths and exact selectors before any
    /// operation I/O, then execute the request.
    pub fn dispatch(&self, version: u32, request: Request) -> HostResult<Reply> {
        self.dispatch_inner(version, request, None)
    }

    /// The same boundary checks as [`Host::dispatch`], plus a cancellation
    /// handle checked before execution and between committed investigation
    /// steps. Authority checks run first and are identical to `dispatch`.
    pub fn dispatch_with_cancel(
        &self,
        version: u32,
        request: Request,
        cancellation: &Cancellation,
    ) -> HostResult<Reply> {
        self.dispatch_inner(version, request, Some(cancellation))
    }

    fn dispatch_inner(
        &self,
        version: u32,
        request: Request,
        cancellation: Option<&Cancellation>,
    ) -> HostResult<Reply> {
        if version != PROTOCOL_VERSION {
            return Err(HostError::UnsupportedVersion {
                requested: version,
                supported: PROTOCOL_VERSION,
            });
        }
        let operation = request.operation();
        if !self.capability.allows(operation) {
            return Err(HostError::CapabilityDenied {
                capability: self.capability,
                operation,
            });
        }
        for path in request.paths() {
            self.authorize(path)?;
        }
        if let Request::Read {
            citation: CitationInput::Exact(selector),
            ..
        } = &request
        {
            selector.require()?;
        }
        if let Request::OpenDocument {
            at,
            document,
            record_hash,
            ..
        } = &request
        {
            if at.is_none() {
                return Err(HostError::MissingSelector("at"));
            }
            if document.as_deref().is_none_or(str::is_empty) {
                return Err(HostError::MissingSelector("document"));
            }
            if record_hash.as_deref().is_none_or(str::is_empty) {
                return Err(HostError::MissingSelector("record_hash"));
            }
        }
        if cancellation.is_some_and(Cancellation::is_cancelled) {
            return Err(HostError::Cancelled);
        }
        self.execute(request, cancellation)
    }

    fn authorize(&self, path: &Path) -> HostResult<()> {
        let candidate = normalized(path)?;
        for root in &self.allowed_roots {
            let root = normalized(root)?;
            if candidate == root || candidate.starts_with(&root) {
                return Ok(());
            }
        }
        Err(HostError::PathDenied {
            path: path.to_path_buf(),
        })
    }

    fn execute(&self, request: Request, cancellation: Option<&Cancellation>) -> HostResult<Reply> {
        match request {
            Request::Capabilities => Ok(Reply::Capabilities(Capabilities {
                version: PROTOCOL_VERSION,
                capability: self.capability,
                read_only: self.capability == Capability::ReadOnly,
                operations: self.capability.operations(),
            })),
            Request::Build {
                root,
                recipe,
                source,
                metadata,
                refresh,
                reader_model,
                local_reader_port,
            } => {
                let store = Store::new(root);
                let recipe = Recipe::load(&recipe)?;
                let mut docs = recipe.sources(&source)?;
                if let Some(file) = metadata {
                    if source.is_file() {
                        return Err(anyhow::anyhow!(
                            "--metadata cannot be combined with a .jsonl source"
                        )
                        .into());
                    }
                    let mut fields: BTreeMap<String, BTreeMap<String, String>> = from_file(&file)?;
                    for doc in &mut docs {
                        if let Some(values) = fields.remove(&doc.id) {
                            doc.metadata = values;
                        }
                    }
                    if !fields.is_empty() {
                        return Err(anyhow::anyhow!(
                            "metadata for missing documents: {:?}",
                            fields.keys()
                        )
                        .into());
                    }
                }
                let snapshot = match (reader_model, local_reader_port) {
                    (Some(name), Some(port)) => {
                        let reader = LocalReader::new(&recipe, &name, port)?;
                        if refresh {
                            store.refresh_with_reader(&recipe, docs, &reader, reader.stamp())?
                        } else {
                            store.build_with_reader(&recipe, docs, &reader, reader.stamp())?
                        }
                    }
                    (None, None) => {
                        if refresh {
                            store.refresh(&recipe, docs)?
                        } else {
                            store.build(&recipe, docs)?
                        }
                    }
                    _ => {
                        return Err(anyhow::anyhow!(
                            "provide both --reader-model and --local-reader-port"
                        )
                        .into());
                    }
                };
                Ok(Reply::CorpusRef(snapshot.reference().clone()))
            }
            Request::Rebuild { root } => {
                let store = Store::new(root);
                let at = store.head()?;
                store.rebuild(&at)?;
                Ok(Reply::CorpusRef(at))
            }
            Request::Ask {
                root,
                field,
                subject,
                value,
            } => {
                let store = Store::new(root);
                let receipt = crate::keep(
                    &store.current()?,
                    &Query {
                        field,
                        subject,
                        value,
                    },
                )?;
                Ok(Reply::Receipt(receipt))
            }
            Request::Compare { root, receipt } => {
                let store = Store::new(root);
                let receipt: Receipt = from_file(&receipt)?;
                Ok(Reply::Change(crate::compare(&store, &receipt)?))
            }
            Request::Read { root, citation } => {
                let citation = match citation {
                    CitationInput::Exact(selector) => selector.require()?,
                    CitationInput::File(path) => {
                        let citation: Citation = from_file(&path)?;
                        ExactSelector::from_citation(&citation).require()?
                    }
                };
                let store = Store::new(root);
                Ok(Reply::Passage(store.open(&citation.at)?.reopen(&citation)?))
            }
            Request::Check {
                root,
                row,
                citation_only,
            } => {
                let store = Store::new(root);
                let row: Row = from_file(&row)?;
                Ok(Reply::Verification(ceek_evidence::check(
                    &store.open(&row.cite.at)?,
                    &row.fact,
                    &row.cite,
                    !citation_only,
                )))
            }
            Request::Pack { root, directory } => {
                let store = Store::new(root);
                let at = store.head()?;
                store.pack(&at, &directory)?;
                Ok(Reply::CorpusRef(at))
            }
            Request::Install {
                root,
                directory,
                reference,
            } => {
                let store = Store::new(root);
                let expected: CorpusRef = from_file(&reference)?;
                Ok(Reply::CorpusRef(
                    store.install(&directory, &expected)?.reference().clone(),
                ))
            }
            Request::Research {
                root,
                plan,
                run,
                step,
            } => {
                let store = Store::new(root);
                let plan: Plan = from_file(&plan)?;
                Ok(Reply::Run(crate::start(
                    &store.current()?,
                    &run,
                    plan,
                    step,
                )?))
            }
            Request::Resume { root, run, plan } => {
                let store = Store::new(root);
                let plan: Option<Plan> = plan.as_deref().map(from_file).transpose()?;
                Ok(Reply::Run(crate::resume(&store, &run, plan.as_ref())?))
            }
            Request::Reuse {
                root,
                run,
                destination,
            } => {
                let store = Store::new(root);
                let destination = Store::new(destination);
                Ok(Reply::CorpusRef(
                    crate::reuse(&store, &run, &destination)?
                        .reference()
                        .clone(),
                ))
            }
            Request::Select {
                root,
                fields,
                contains,
                limit,
            } => {
                let store = Store::new(root);
                Ok(Reply::Selection(crate::select(
                    &store,
                    &fields,
                    contains.as_deref(),
                    limit,
                )?))
            }
            Request::VerifyPackage { package, reference } => {
                let expected: CorpusRef = from_file(&reference)?;
                crate::verify_package(&package, &expected)?;
                Ok(Reply::CorpusRef(expected))
            }
            Request::VerifyRun { root, report, plan } => {
                let store = Store::new(root);
                let (run, plan) = report_and_plan(&report, &plan)?;
                Ok(Reply::Run(crate::verify_run(&store, &run, &plan)?))
            }
            Request::Groups {
                root,
                fields,
                contains,
                by,
                offset,
                limit,
            } => {
                let store = Store::new(root);
                Ok(Reply::Grouping(crate::groups(
                    &store,
                    &fields,
                    contains.as_deref(),
                    &by,
                    offset,
                    limit,
                )?))
            }
            Request::RenderVerified { root, report, plan } => {
                let store = Store::new(root);
                let (run, plan) = report_and_plan(&report, &plan)?;
                Ok(Reply::Text(crate::render_verified(&store, &run, &plan)?))
            }
            Request::KeepQuery {
                root,
                journal,
                name,
                query,
            } => {
                let store = Store::new(root);
                let snapshot = store.current()?;
                let journal = history::keep_query(&journal, &snapshot, &name, &query)?;
                Ok(Reply::Journal(journal))
            }
            Request::UpdateJournal { root, journal } => {
                let store = Store::new(root);
                let update = history::update(&store, &journal)?;
                Ok(Reply::Update(UpdateReply {
                    at: update.at,
                    journal: update.journal,
                    changed: update.changed,
                }))
            }
            Request::InspectArchive { root, journal } => {
                let store = Store::new(root);
                let current = store.current()?;
                let mut journal = Journal::load(&journal)?;
                // Inspection is evidence, not a trusted read of stored states:
                // verify every receipt against its own pin before reporting.
                for kept in &journal.kept {
                    crate::compare_with(&store, &current, &kept.receipt)?;
                }
                for finding in &mut journal.findings {
                    let change = crate::compare_with(&store, &current, &finding.receipt)?;
                    finding.source_changed = change.source_changed;
                    finding.answer_changed = change.answer_changed;
                    finding.state = match change.state {
                        State::NeedsReview => State::NeedsReview,
                        State::Archived | State::Current => State::Archived,
                    };
                }
                Ok(Reply::Archive(Archive {
                    at: current.reference().clone(),
                    journal,
                }))
            }
            Request::RecipeTest { recipe, source } => {
                Ok(Reply::RecipeTest(recipe_test(&recipe, &source)?))
            }
            Request::Progress { root } => {
                let store = Store::new(&root);
                if !root
                    .join("CURRENT")
                    .try_exists()
                    .with_context(|| format!("CURRENT under {}", root.display()))?
                {
                    return Ok(Reply::Progress(ProgressReply {
                        at: None,
                        state: ProgressState::Absent,
                        processed: 0,
                        total: 0,
                        coverage: None,
                    }));
                }
                let snapshot = store.current()?;
                let total = snapshot.documents().len();
                Ok(Reply::Progress(ProgressReply {
                    at: Some(snapshot.reference().clone()),
                    state: ProgressState::Complete,
                    processed: total,
                    total,
                    coverage: Some(document_coverage(&snapshot)),
                }))
            }
            Request::Search { root, input } => {
                let store = Store::new(root);
                let snapshot = store.current()?;
                let request: SearchRequest = from_file(&input)?;
                Ok(Reply::Search(snapshot.search_restored(&request)?))
            }
            Request::Rulings { root, at } => {
                let store = Store::new(&root);
                let snapshot = open_snapshot(&store, &at)?;
                let graph = graph_recorded(&root, snapshot.reference())?;
                let coverage = document_coverage(&snapshot);
                Ok(Reply::Rulings(RulingsReply {
                    at: snapshot.reference().clone(),
                    graph_recorded: graph,
                    identity: snapshot.identity().clone(),
                    decisions: snapshot.decisions().clone(),
                    kinds: snapshot.kinds().clone(),
                    coverage,
                }))
            }
            Request::Join {
                left_root,
                right_root,
                left_at,
                right_at,
                left_field,
                right_field,
                offset,
                limit,
            } => {
                let left_store = Store::new(left_root);
                let right_store = Store::new(right_root);
                let left = open_pinned_current(&left_store, &left_at, "left")?;
                let right = open_pinned_current(&right_store, &right_at, "right")?;
                Ok(Reply::Join(links(
                    left.reference(),
                    left.documents(),
                    right.reference(),
                    right.documents(),
                    &left_field,
                    &right_field,
                    offset,
                    limit,
                )?))
            }
            Request::Align {
                left_root,
                right_root,
                left_at,
                right_at,
                input,
            } => {
                let input: AlignInput = from_file(&input)?;
                let left_store = Store::new(left_root);
                let right_store = Store::new(right_root);
                let left = open_pinned_current(&left_store, &left_at, "left")?;
                let right = open_pinned_current(&right_store, &right_at, "right")?;
                let left_records = build_align_records(&left, &input.left)?;
                let right_records = build_align_records(&right, &input.right)?;
                let alignment = align(&left_records, &right_records, &input.spec)?;
                let mut candidates = Vec::with_capacity(alignment.candidates.len());
                for candidate in alignment.candidates {
                    let left_side = candidate
                        .left
                        .as_ref()
                        .map(|retained| aligned_side(&left, retained))
                        .transpose()?;
                    let right_side = candidate
                        .right
                        .as_ref()
                        .map(|retained| aligned_side(&right, retained))
                        .transpose()?;
                    candidates.push(AlignedCandidate {
                        classification: candidate.classification,
                        left: left_side,
                        right: right_side,
                        differences: candidate.differences,
                        reason: candidate.reason,
                    });
                }
                Ok(Reply::Align(AlignReply {
                    left_at: left.reference().clone(),
                    right_at: right.reference().clone(),
                    candidates,
                }))
            }
            Request::Publish {
                root,
                at,
                directory,
                license,
                grant,
                embeddings,
            } => {
                let store = Store::new(root);
                let at = match at {
                    Some(at) => {
                        store.open(&at)?;
                        at
                    }
                    None => store.head()?,
                };
                let embeddings = match embeddings {
                    Some(path) => Some(from_file::<Embeddings>(&path)?),
                    None => None,
                };
                let exported = store.export(
                    &at,
                    &ExportOptions {
                        license,
                        grant,
                        embeddings,
                    },
                    &directory,
                )?;
                Ok(Reply::CorpusRef(exported))
            }
            Request::Verify { root, at, input } => {
                let store = Store::new(&root);
                let snapshot = open_snapshot(&store, &at)?;
                let graph = graph_recorded(&root, snapshot.reference())?;
                let inputs: Vec<EvidenceStatement> = from_file(&input)?;
                let statements: Vec<sentences::Statement> =
                    inputs.iter().map(sentences::Statement::from).collect();
                let rulings = SnapshotRulings::new(&snapshot, graph);
                let assessment = sentences::assess(&snapshot, &rulings, &statements);
                Ok(Reply::Verify(VerifyReply {
                    at: assessment.at.clone(),
                    graph_recorded: graph,
                    statements: assessment
                        .statements
                        .iter()
                        .map(StatementResult::from)
                        .collect(),
                    missing_coverage: assessment.missing_coverage.clone(),
                    coverage: document_coverage(&snapshot),
                }))
            }
            Request::Prove { root, at, input } => {
                let query: RulingQuery = from_file(&input)?;
                let store = Store::new(&root);
                let snapshot = open_snapshot(&store, &at)?;
                let graph = graph_recorded(&root, snapshot.reference())?;
                let rulings = SnapshotRulings::new(&snapshot, graph);
                let check = match &query {
                    RulingQuery::Holder { claim, claimed } => {
                        sentences::check_holder(&rulings, claim, claimed)
                    }
                    RulingQuery::Speaker { statement, claimed } => {
                        sentences::check_speaker(&rulings, statement, claimed)
                    }
                    RulingQuery::Relation {
                        kind,
                        from,
                        claimed_to,
                    } => sentences::check_relation(&rulings, kind, from, claimed_to)?,
                };
                let check = RulingCheck::from(&check);
                Ok(Reply::Prove(ProveReply {
                    at: snapshot.reference().clone(),
                    graph_recorded: graph,
                    verdict: check.verdict,
                    documents_read: check.documents_read,
                    missing_documents: check.missing_documents,
                    coverage: document_coverage(&snapshot),
                }))
            }
            Request::Falsify { root, at, input } => {
                let store = Store::new(&root);
                let snapshot = open_snapshot(&store, &at)?;
                let graph = graph_recorded(&root, snapshot.reference())?;
                let inputs: Vec<EvidenceStatement> = from_file(&input)?;
                let statements: Vec<sentences::Statement> =
                    inputs.iter().map(sentences::Statement::from).collect();
                let rulings = SnapshotRulings::new(&snapshot, graph);
                let assessment = sentences::assess(&snapshot, &rulings, &statements);
                let records = sentences::falsifications(&assessment);
                Ok(Reply::Falsify(FalsifyReply {
                    at: assessment.at.clone(),
                    graph_recorded: graph,
                    falsifications: records.iter().map(Falsification::from).collect(),
                    missing_coverage: assessment.missing_coverage.clone(),
                    coverage: document_coverage(&snapshot),
                }))
            }
            Request::Correction {
                root,
                journal: journal_path,
                at,
                input,
            } => {
                let store = Store::new(root);
                let snapshot = open_snapshot(&store, &at)?;
                let input: CorrectionInput = from_file(&input)?;
                Ok(Reply::Correction(record_correction(
                    &journal_path,
                    &snapshot,
                    input,
                )?))
            }
            Request::Corrections {
                root,
                journal: journal_path,
            } => {
                let store = Store::new(root);
                Ok(Reply::Corrections(correction_history(
                    &store,
                    &journal_path,
                )?))
            }
            Request::Questions { root, at, input } => {
                let store = Store::new(root);
                let snapshot = open_snapshot(&store, &at)?;
                let input: QuestionInput = from_file(&input)?;
                Ok(Reply::Questions(consult::questions(&snapshot, &input)?))
            }
            Request::Survey { roots, pins, query } => {
                Ok(Reply::Survey(consult::survey(&roots, &pins, &query)?))
            }
            Request::Investigate {
                roots,
                pins,
                run,
                input,
                step,
            } => {
                let input: InvestigationStart = from_file(&input)?;
                Ok(Reply::Investigation(consult::investigate(
                    &roots,
                    &pins,
                    &run,
                    &input,
                    step,
                    cancellation,
                )?))
            }
            Request::ResumeInvestigation {
                roots,
                pins,
                run,
                input,
                step,
            } => {
                let input: InvestigationResume = from_file(&input)?;
                Ok(Reply::Investigation(consult::resume_investigation(
                    &roots,
                    &pins,
                    &run,
                    &input,
                    step,
                    cancellation,
                )?))
            }
            Request::Consult { root, at, input } => {
                let store = Store::new(root);
                let snapshot = open_snapshot(&store, &at)?;
                let input: ConsultInput = from_file(&input)?;
                Ok(Reply::Consult(consult::consult(&snapshot, &input)?))
            }
            Request::CitationChain { root, at, input } => {
                let store = Store::new(root);
                let input: CitationChainInput = from_file(&input)?;
                let pin = at.unwrap_or_else(|| input.citation.at.clone());
                let snapshot = store.open(&pin)?;
                Ok(Reply::CitationChain(consult::citation_chain(
                    &snapshot, &input,
                )?))
            }
            Request::Challenge { root, at, input } => {
                let store = Store::new(root);
                let snapshot = open_snapshot(&store, &at)?;
                let input: ChallengeInput = from_file(&input)?;
                Ok(Reply::Challenge(consult::challenge(&snapshot, &input)?))
            }
            Request::RenderInvestigation { roots, pins, run } => Ok(Reply::Text(
                consult::render_investigation(&roots, &pins, &run)?,
            )),
            Request::Map {
                root,
                at,
                since,
                group_by,
                time_by,
            } => Ok(Reply::Map(consult::map_projection(
                &root,
                &at,
                &since,
                group_by.as_deref(),
                time_by.as_deref(),
            )?)),
            Request::Explore {
                root,
                at,
                since,
                fields,
                contains,
                by,
                limit,
            } => Ok(Reply::Explore(consult::explore_projection(
                &root,
                &at,
                &since,
                &fields,
                contains.as_deref(),
                by.as_deref(),
                limit,
            )?)),
            Request::Claims { root, at, since } => Ok(Reply::Claims(consult::claim_projection(
                &root, &at, &since,
            )?)),
            Request::Describe { root } => Ok(Reply::Describe(describe_root(&root)?)),
            Request::OpenDocument {
                root,
                at,
                document,
                record_hash,
            } => {
                let at = at.ok_or(HostError::MissingSelector("at"))?;
                let document = document
                    .filter(|value| !value.is_empty())
                    .ok_or(HostError::MissingSelector("document"))?;
                let record_hash = record_hash
                    .filter(|value| !value.is_empty())
                    .ok_or(HostError::MissingSelector("record_hash"))?;
                let store = Store::new(root);
                let snapshot = store.open(&at)?;
                let held = snapshot
                    .documents()
                    .iter()
                    .find(|doc| doc.id == document)
                    .ok_or_else(|| {
                        anyhow::anyhow!(
                            "document {document} not held at {}@{}",
                            snapshot.reference().corpus,
                            snapshot.reference().revision
                        )
                    })?;
                let digest = format!(
                    "{:x}",
                    Sha256::digest(serde_json::to_vec(held).map_err(anyhow::Error::from)?)
                );
                if digest != record_hash {
                    return Err(anyhow::anyhow!(
                        "record hash mismatch for {document} at {}@{}: held {digest}, requested {record_hash}",
                        snapshot.reference().corpus,
                        snapshot.reference().revision
                    )
                    .into());
                }
                let first = first_document_row(&snapshot, &document)?;
                let (quote, start, end, citation) = match first {
                    Some(row) => {
                        let passage = snapshot.reopen(&row.cite)?;
                        (
                            Some(passage.quote),
                            Some(row.cite.start),
                            Some(row.cite.end),
                            Some(row.cite),
                        )
                    }
                    None => (None, None, None, None),
                };
                Ok(Reply::Document(DocumentReply {
                    at: snapshot.reference().clone(),
                    document: held.id.clone(),
                    origin: held.origin.clone(),
                    custody: held.custody.clone(),
                    record_hash: digest,
                    text_hash: format!("{:x}", Sha256::digest(held.text.as_bytes())),
                    text: held.text.clone(),
                    metadata: held.metadata.clone(),
                    quote,
                    start,
                    end,
                    citation,
                }))
            }
        }
    }
}

fn describe_root(root: &Path) -> anyhow::Result<DescribeReply> {
    let store = Store::new(root);
    let revisions = store.revisions()?;
    let current = if root.join("CURRENT").try_exists()? {
        Some(store.head()?)
    } else {
        None
    };
    let (corpus, scope) = match current.as_ref().or(revisions.last()) {
        Some(at) => {
            let snapshot = store.open(at)?;
            (
                snapshot.recipe().corpus.clone(),
                snapshot.recipe().scope.clone(),
            )
        }
        None => (String::new(), String::new()),
    };
    Ok(DescribeReply {
        corpus,
        scope,
        current,
        revisions,
        missing_media: "absent".into(),
    })
}

/// The first reading row in one document, ordered by span then fact, so a
/// live map edge can open a highlighted exact receipt.
fn first_document_row(snapshot: &Snapshot, document: &str) -> anyhow::Result<Option<Row>> {
    let mut first: Option<Row> = None;
    for field in snapshot.recipe().ontology.fields.keys() {
        for row in snapshot.query(&Query::field(field))?.rows {
            if row.cite.document != document {
                continue;
            }
            if first.as_ref().is_none_or(|best| row < *best) {
                first = Some(row);
            }
        }
    }
    Ok(first)
}

fn recipe_test(recipe_path: &Path, source: &Path) -> anyhow::Result<RecipeTestReply> {
    let recipe = Recipe::load(recipe_path)?;
    let docs = recipe.sources(source)?;
    recipe.ontology.validate().map_err(anyhow::Error::new)?;
    ensure!(
        !recipe.corpus.trim().is_empty() && !recipe.scope.trim().is_empty(),
        "missing corpus or scope"
    );
    let at = if recipe.descriptions.is_empty() {
        let temp = tempfile::tempdir()?;
        let snapshot = Store::new(temp.path()).build(&recipe, docs.clone())?;
        Some(snapshot.reference().clone())
    } else {
        ensure!(recipe.rules.is_empty(), "a model reader cannot use rules");
        ensure!(
            recipe.descriptions.keys().eq(recipe.ontology.fields.keys())
                && recipe.descriptions.values().all(|s| !s.trim().is_empty()),
            "describe every declared field"
        );
        let names: std::collections::BTreeSet<&str> =
            docs.iter().map(|doc| doc.id.as_str()).collect();
        for name in &recipe.deferred {
            ensure!(
                names.contains(name.as_str()),
                "missing deferred source {name}"
            );
        }
        for doc in &docs {
            ensure!(
                !doc.id.is_empty() && !doc.origin.is_empty() && !doc.text.is_empty(),
                "missing document identity, origin or text"
            );
            ensure!(
                doc.custody == recipe.custody,
                "custody mismatch for {}",
                doc.id
            );
        }
        None
    };
    let mut examined = Vec::new();
    let mut missing = Vec::new();
    for doc in &docs {
        if recipe.deferred.contains(&doc.id) {
            missing.push(doc.id.clone());
        } else {
            examined.push(doc.id.clone());
        }
    }
    Ok(RecipeTestReply {
        corpus: recipe.corpus.clone(),
        scope: recipe.scope.clone(),
        at,
        documents: docs.len(),
        coverage: DocumentCoverage {
            scope: recipe.scope.clone(),
            examined,
            missing,
        },
    })
}

fn open_snapshot(store: &Store, at: &Option<CorpusRef>) -> anyhow::Result<Snapshot> {
    match at {
        Some(at) => store.open(at),
        None => store.current(),
    }
}

fn open_pinned_current(
    store: &Store,
    expected: &Option<CorpusRef>,
    side: &'static str,
) -> HostResult<Snapshot> {
    let head = store.head()?;
    if let Some(expected) = expected
        && expected != &head
    {
        return Err(HostError::StalePin {
            side,
            expected: Box::new(expected.clone()),
            current: Box::new(head),
        });
    }
    Ok(store.open(&head)?)
}

fn graph_recorded(root: &Path, at: &CorpusRef) -> anyhow::Result<bool> {
    let path = root.join(&at.revision).join("manifest.json");
    let value: serde_json::Value = serde_json::from_slice(
        &fs::read(&path).with_context(|| format!("manifest {}", path.display()))?,
    )?;
    Ok(value.get("graph").is_some_and(|graph| !graph.is_null()))
}

fn document_citation(
    snapshot: &Snapshot,
    doc: &Document,
    anchor: &ceek_records::TextAnchor,
) -> anyhow::Result<Citation> {
    let record_hash = format!("{:x}", Sha256::digest(serde_json::to_vec(doc)?));
    let quote_hash = format!("{:x}", Sha256::digest(anchor.quote.as_bytes()));
    let citation = Citation {
        at: snapshot.reference().clone(),
        document: doc.id.clone(),
        record_hash,
        start: anchor.start,
        end: anchor.end,
        quote_hash,
    };
    snapshot.reopen(&citation).map_err(|error| {
        anyhow::anyhow!("alignment anchor for {} does not reopen: {error}", doc.id)
    })?;
    Ok(citation)
}

fn build_align_records(
    snapshot: &Snapshot,
    inputs: &[AlignRecordInput],
) -> anyhow::Result<Vec<Record>> {
    let mut records = Vec::with_capacity(inputs.len());
    for input in inputs {
        let doc = snapshot
            .documents()
            .iter()
            .find(|doc| doc.id == input.document)
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "document {} not held at {}@{}",
                    input.document,
                    snapshot.reference().corpus,
                    snapshot.reference().revision
                )
            })?;
        if let Some(anchor) = &input.anchor {
            document_citation(snapshot, doc, anchor)?;
        }
        records.push(Record {
            provenance: Provenance {
                at: snapshot.reference().clone(),
                document: doc.id.clone(),
                origin: doc.origin.clone(),
                custody: doc.custody.clone(),
            },
            fields: input.fields.clone(),
            text: doc.text.clone(),
            anchor: input.anchor.clone(),
        });
    }
    Ok(records)
}

fn aligned_side(snapshot: &Snapshot, retained: &Retained) -> anyhow::Result<AlignSide> {
    let doc = snapshot
        .documents()
        .iter()
        .find(|doc| doc.id == retained.provenance.document)
        .ok_or_else(|| {
            anyhow::anyhow!(
                "document {} not held at {}@{}",
                retained.provenance.document,
                snapshot.reference().corpus,
                snapshot.reference().revision
            )
        })?;
    let citation = match &retained.anchor {
        Some(anchor) => Some(document_citation(snapshot, doc, anchor)?),
        None => None,
    };
    Ok(AlignSide::from_retained(retained, citation))
}

fn from_file<T: DeserializeOwned>(path: &Path) -> anyhow::Result<T> {
    serde_json::from_slice(&fs::read(path).with_context(|| path.display().to_string())?)
        .with_context(|| format!("invalid {}", path.display()))
}

fn report_and_plan(report: &Path, plan: &Path) -> anyhow::Result<(Run, Plan)> {
    Ok((from_file(report)?, from_file(plan)?))
}

/// Resolve a path the way the operating system will open it, so a symlink
/// or `..` cannot leave an allowed root. Components are taken left to right
/// and each existing prefix is canonicalized, so a symlink is followed before
/// a later `..` applies: `allowed/link/..` is the parent of the link's target,
/// not `allowed` (rewrite/audits/clients.md B2). Past the first missing
/// component no symlink can exist yet, so the rest is resolved lexically,
/// except that a `..` there is refused: a writer creates the missing
/// component, and the operating system then resolves the later `..` and
/// any symlink for real (rewrite/audits/clients.md B2a).
fn normalized(path: &Path) -> HostResult<PathBuf> {
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .context("current directory")?
            .join(path)
    };
    let mut resolved = PathBuf::new();
    let mut exists = true;
    for component in joined.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir if !exists => {
                return Err(HostError::PathDenied {
                    path: path.to_path_buf(),
                });
            }
            Component::ParentDir => {
                resolved.pop();
            }
            _ => {
                resolved.push(component.as_os_str());
                if exists {
                    match fs::canonicalize(&resolved) {
                        Ok(canonical) => resolved = canonical,
                        Err(_) => exists = false,
                    }
                }
            }
        }
    }
    Ok(resolved)
}
