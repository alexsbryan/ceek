//! Typed host command boundary.
//!
//! Every client sends a versioned [`Request`] to a [`Host`] and receives a
//! typed [`Reply`]. A host carries an explicit [`Capability`] and a set of
//! allowed roots. Version, capability, operation and path authorization are
//! checked before any file or corpus I/O; an exact selector is required before
//! a pinned read. The CLI is a thin mapping onto the same requests.

use crate::history::{self, Journal, State};
use crate::model::LocalReader;
use crate::{Change, Grouping, Receipt, Selection};
use anyhow::Context;
use ceek_corpus::{Recipe, Store};
use ceek_research::{Plan, Run};
use corpus_protocol::{Citation, CorpusRef, Passage, Query, Read, Row, Verification};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::BTreeMap,
    fmt, fs,
    path::{Component, Path, PathBuf},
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
                    | Operation::Install
                    | Operation::Research
                    | Operation::Resume
                    | Operation::Reuse
                    | Operation::KeepQuery
                    | Operation::UpdateJournal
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
}

const ALL_OPERATIONS: [Operation; 21] = [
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
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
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
    Text(String),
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

    /// Dispatch a versioned envelope.
    pub fn call(&self, envelope: &Envelope) -> HostResult<Reply> {
        self.dispatch(envelope.version, envelope.request.clone())
    }

    /// Validate version, capability, paths and exact selectors before any
    /// operation I/O, then execute the request.
    pub fn dispatch(&self, version: u32, request: Request) -> HostResult<Reply> {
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
        self.execute(request)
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

    fn execute(&self, request: Request) -> HostResult<Reply> {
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
        }
    }
}

fn from_file<T: DeserializeOwned>(path: &Path) -> anyhow::Result<T> {
    serde_json::from_slice(&fs::read(path).with_context(|| path.display().to_string())?)
        .with_context(|| format!("invalid {}", path.display()))
}

fn report_and_plan(report: &Path, plan: &Path) -> anyhow::Result<(Run, Plan)> {
    Ok((from_file(report)?, from_file(plan)?))
}

/// Resolve a path lexically and through its nearest existing ancestor so a
/// symlink or `..` cannot leave an allowed root.
fn normalized(path: &Path) -> HostResult<PathBuf> {
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .context("current directory")?
            .join(path)
    };
    let mut lexical = PathBuf::new();
    for component in joined.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                lexical.pop();
            }
            _ => lexical.push(component.as_os_str()),
        }
    }
    let mut current = lexical.clone();
    let mut suffix = Vec::new();
    loop {
        if let Ok(canonical) = fs::canonicalize(&current) {
            let mut resolved = canonical;
            for part in suffix.iter().rev() {
                resolved.push(part);
            }
            return Ok(resolved);
        }
        match (
            current.file_name().map(|name| name.to_os_string()),
            current.parent(),
        ) {
            (Some(name), Some(parent)) if !parent.as_os_str().is_empty() => {
                suffix.push(name);
                current = parent.to_path_buf();
            }
            _ => return Ok(lexical),
        }
    }
}
