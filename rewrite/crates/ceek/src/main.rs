#![forbid(unsafe_code)]
// The adapter exposes a public surface for tests and later integration rows.
#[allow(dead_code)]
mod http;
use anyhow::{Context, Result, ensure};
use ceek::api::{Capability, CitationInput, ExportGrant, Host, PROTOCOL_VERSION, Reply, Request};
use ceek::sessions::{ChatToolCall, Session};
use clap::{Parser, Subcommand};
use corpus_protocol::{CorpusRef, Query};
use serde::Serialize;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

/// Local typed evidence. All paths must be explicit.
#[derive(Parser)]
struct Cli {
    /// Independent corpus root, with immutable revisions. Not needed by verify-package.
    #[arg(long)]
    root: Option<PathBuf>,
    /// Refuse every operation that writes or mutates state.
    #[arg(long)]
    read_only: bool,
    #[command(subcommand)]
    command: Operation,
}
#[derive(Subcommand)]
enum Operation {
    /// Report the host protocol version and available operations.
    Capabilities,
    /// Build or refresh from a recipe and Markdown documents or one JSONL file.
    Build {
        recipe: PathBuf,
        source: PathBuf,
        /// Optional JSON object keyed by document ID, with string-valued fields.
        /// Not allowed with a JSONL source, whose records carry their own fields.
        #[arg(long)]
        metadata: Option<PathBuf>,
        /// Re-read every eligible document, bypassing per-document checkpoints.
        #[arg(long)]
        refresh: bool,
        /// Exact served model ID. Requires a rule-free model recipe.
        #[arg(long, requires = "local_reader_port")]
        reader_model: Option<String>,
        /// Declares a model running on this machine, without forwarding.
        #[arg(long, requires = "reader_model")]
        local_reader_port: Option<u16>,
    },
    /// Recreate the current index from its layers without re-reading sources.
    Rebuild,
    /// Query the pinned graph, or answer a typed claim query with --query.
    Ask {
        /// Field for a fact query. Omit when --query is supplied.
        field: Option<String>,
        #[arg(long)]
        subject: Option<String>,
        #[arg(long)]
        value: Option<String>,
        /// Typed claim query JSON or a path to one; prints matching claim rows.
        #[arg(long, conflicts_with_all = ["field", "subject", "value"])]
        query: Option<String>,
        /// Optional JSON file holding a pinned CorpusRef for --query.
        #[arg(long, requires = "query")]
        at: Option<PathBuf>,
        /// Maximum rows returned for --query; the full match count is reported.
        #[arg(long, requires = "query")]
        limit: Option<usize>,
    },
    /// Compare a saved answer with the current revision.
    Compare { receipt: PathBuf },
    /// Reopen an exact citation from a JSON file against its own revision.
    Read { citation: PathBuf },
    /// Check a JSON row (fact and citation) against the original reading.
    Check {
        row: PathBuf,
        #[arg(long)]
        citation_only: bool,
    },
    /// Write a new local package. Save the printed reference separately.
    Pack { directory: PathBuf },
    /// Install a package against a trusted reference file.
    Install {
        directory: PathBuf,
        reference: PathBuf,
    },
    /// Run a typed local plan, optionally stopping after one durable round.
    Research {
        plan: PathBuf,
        run: PathBuf,
        #[arg(long)]
        step: bool,
    },
    /// Resume with the saved charter. If supplied, the plan must agree.
    Resume {
        run: PathBuf,
        #[arg(long)]
        plan: Option<PathBuf>,
    },
    /// Build a separate local corpus from a finished run's original sources.
    Reuse { run: PathBuf, destination: PathBuf },
    /// Select candidate documents from the current pinned revision.
    Select {
        /// Exact metadata match as KEY=VALUE; repeat for a conjunction.
        #[arg(long = "field", value_name = "KEY=VALUE")]
        fields: Vec<String>,
        /// Case-sensitive literal that must occur in the document text.
        #[arg(long)]
        contains: Option<String>,
        /// Maximum ordered IDs returned; the full total is counted first.
        #[arg(long)]
        limit: usize,
    },
    /// Verify a package against an explicit reference without creating a root.
    VerifyPackage {
        package: PathBuf,
        reference: PathBuf,
    },
    /// Verify a saved report against a separate plan at the report's pinned revision.
    VerifyRun { report: PathBuf, plan: PathBuf },
    /// Count metadata groups across every match in the current pinned revision.
    Groups {
        /// Exact metadata match as KEY=VALUE; repeat for a conjunction.
        #[arg(long = "field", value_name = "KEY=VALUE")]
        fields: Vec<String>,
        /// Case-sensitive literal that must occur in the document text.
        #[arg(long)]
        contains: Option<String>,
        /// Metadata key to group matched documents by.
        #[arg(long)]
        by: String,
        /// Number of groups to skip in key order.
        #[arg(long, default_value_t = 0)]
        offset: usize,
        /// Maximum ordered groups returned; all-match totals are counted first.
        #[arg(long)]
        limit: usize,
    },
    /// Render a finished saved report as Markdown at the report's pinned revision.
    RenderVerified { report: PathBuf, plan: PathBuf },
    /// Keep an explicit named query in the journal at the current revision.
    Keep {
        journal: PathBuf,
        name: String,
        field: String,
        #[arg(long)]
        subject: Option<String>,
        #[arg(long)]
        value: Option<String>,
    },
    /// Rerun every kept query against the current revision and update the journal.
    UpdateJournal { journal: PathBuf },
    /// Inspect the archive, verifying every finding against its pinned revision.
    Archive { journal: PathBuf },
    /// Dry-run a recipe and source without writing a root.
    RecipeTest { recipe: PathBuf, source: PathBuf },
    /// Report the current pin and document coverage of a corpus root.
    Progress,
    /// Search the current revision by words and explicit meaning vectors.
    Search { input: PathBuf },
    /// Report the resolved identity and relation rulings at a pin.
    Rulings {
        /// Optional JSON file holding a CorpusRef pin.
        #[arg(long)]
        at: Option<PathBuf>,
    },
    /// Join two corpus roots on exact metadata keys.
    #[command(alias = "links")]
    Join {
        left_root: PathBuf,
        right_root: PathBuf,
        #[arg(long)]
        left_field: String,
        #[arg(long)]
        right_field: String,
        #[arg(long, default_value_t = 0)]
        offset: usize,
        #[arg(long)]
        limit: usize,
        /// Optional JSON file holding the expected left CorpusRef.
        #[arg(long)]
        left_at: Option<PathBuf>,
        /// Optional JSON file holding the expected right CorpusRef.
        #[arg(long)]
        right_at: Option<PathBuf>,
    },
    /// Align pinned records from two roots on explicit keys and values.
    Align {
        left_root: PathBuf,
        right_root: PathBuf,
        /// JSON AlignInput: left/right records and an explicit AlignSpec.
        input: PathBuf,
        #[arg(long)]
        left_at: Option<PathBuf>,
        #[arg(long)]
        right_at: Option<PathBuf>,
    },
    /// Publish a permitted portable package with a named license and grant.
    #[command(alias = "export")]
    Publish {
        directory: PathBuf,
        #[arg(long)]
        license: String,
        /// Release grant: public or personal.
        #[arg(long)]
        grant: String,
        /// Optional JSON Embeddings file to publish.
        #[arg(long)]
        embeddings: Option<PathBuf>,
        #[arg(long)]
        at: Option<PathBuf>,
    },
    /// Assess presented statements against a pinned revision.
    Verify {
        /// JSON array of EvidenceStatement values.
        input: PathBuf,
        #[arg(long)]
        at: Option<PathBuf>,
    },
    /// Prove a holder, speaker or relation ruling at a pin.
    Prove {
        /// JSON RulingQuery.
        input: PathBuf,
        #[arg(long)]
        at: Option<PathBuf>,
    },
    /// Collect falsification records from contradicted statements.
    Falsify {
        /// JSON array of EvidenceStatement values.
        input: PathBuf,
        #[arg(long)]
        at: Option<PathBuf>,
    },
    /// Record a correction in the atomic correction journal.
    Correction {
        journal: PathBuf,
        /// JSON CorrectionInput.
        input: PathBuf,
        #[arg(long)]
        at: Option<PathBuf>,
    },
    /// Inspect a correction journal after refresh.
    Corrections { journal: PathBuf },
    /// Describe a root's corpus, scope, current pin, held revisions and absent media.
    Describe,
    /// Open one exact pinned document by at, document and record_hash.
    OpenDocument {
        /// Exact pinned CorpusRef JSON file.
        #[arg(long)]
        at: PathBuf,
        /// Exact document id.
        document: String,
        /// Exact held record hash; a mismatch is refused.
        record_hash: String,
    },
    /// Plan bounded searches and name rejected targets from a typed question input.
    Questions {
        input: PathBuf,
        #[arg(long)]
        at: Option<PathBuf>,
    },
    /// Survey explicitly pinned corpora and retain per-corpus failures.
    Survey {
        /// Corpus root directories, aligned with pins.
        #[arg(required = true)]
        roots: Vec<PathBuf>,
        /// Optional JSON array of CorpusRef pins or nulls, aligned with roots.
        #[arg(long)]
        pins: Option<PathBuf>,
        #[arg(long)]
        field: String,
        #[arg(long)]
        subject: Option<String>,
        #[arg(long)]
        value: Option<String>,
    },
    /// Start a local investigation with recorded model and judge inputs.
    Investigate {
        #[arg(required = true)]
        roots: Vec<PathBuf>,
        #[arg(long)]
        pins: Option<PathBuf>,
        #[arg(long)]
        run: PathBuf,
        #[arg(long)]
        input: PathBuf,
        #[arg(long)]
        step: bool,
    },
    /// Resume a saved local investigation from its checkpoint.
    ResumeInvestigation {
        #[arg(required = true)]
        roots: Vec<PathBuf>,
        #[arg(long)]
        pins: Option<PathBuf>,
        #[arg(long)]
        run: PathBuf,
        #[arg(long)]
        input: PathBuf,
        #[arg(long)]
        step: bool,
    },
    /// Consult grounded passages for a stretch of text and name coverage.
    Consult {
        input: PathBuf,
        #[arg(long)]
        at: Option<PathBuf>,
    },
    /// Walk a bounded citation chain from one exact pinned citation.
    CitationChain {
        input: PathBuf,
        #[arg(long)]
        at: Option<PathBuf>,
    },
    /// Challenge a typed claim against witnesses and name supporting and contradicting evidence.
    Challenge {
        input: PathBuf,
        #[arg(long)]
        at: Option<PathBuf>,
    },
    /// Render a finished investigation report after verification.
    RenderInvestigation {
        #[arg(required = true)]
        roots: Vec<PathBuf>,
        #[arg(long)]
        pins: Option<PathBuf>,
        #[arg(long)]
        run: PathBuf,
    },
    /// Project pinned documents and groups with stable ids and an optional delta.
    Map {
        #[arg(long)]
        at: Option<PathBuf>,
        #[arg(long)]
        since: Option<PathBuf>,
        #[arg(long)]
        group_by: Option<String>,
        #[arg(long)]
        time_by: Option<String>,
    },
    /// Explore matching pinned documents, fields and groups with a revision delta.
    Explore {
        #[arg(long)]
        at: Option<PathBuf>,
        #[arg(long)]
        since: Option<PathBuf>,
        #[arg(long = "field", value_name = "KEY=VALUE")]
        fields: Vec<String>,
        #[arg(long)]
        contains: Option<String>,
        #[arg(long)]
        by: Option<String>,
        #[arg(long, default_value_t = 10)]
        limit: usize,
    },
    /// Project pinned claims with stable ids and an optional revision delta.
    Claims {
        #[arg(long)]
        at: Option<PathBuf>,
        #[arg(long)]
        since: Option<PathBuf>,
    },
    /// Serve MCP stdio for the typed host. Read-only unless --write is given.
    Mcp {
        /// Allow mutating operations over MCP; default is read-only.
        #[arg(long)]
        write: bool,
    },
    /// Run recorded OpenAI-style chat tool calls from a JSON array file.
    Chat { input: PathBuf },
    /// Serve the typed host over loopback HTTP until stopped. Read-only unless --write is given.
    Serve {
        /// Loopback address to bind, for example 127.0.0.1:9842.
        #[arg(long, default_value = "127.0.0.1:9842")]
        bind: String,
        /// Allow mutating operations over HTTP; default is read-only.
        #[arg(long)]
        write: bool,
    },
}

fn pin_file(path: Option<&PathBuf>) -> Result<Option<CorpusRef>> {
    match path {
        Some(path) => Ok(Some(serde_json::from_slice(
            &fs::read(path).with_context(|| format!("pin {}", path.display()))?,
        )?)),
        None => Ok(None),
    }
}

fn pin_list(path: Option<&PathBuf>) -> Result<Vec<Option<CorpusRef>>> {
    match path {
        Some(path) => Ok(serde_json::from_slice(
            &fs::read(path).with_context(|| format!("pins {}", path.display()))?,
        )?),
        None => Ok(Vec::new()),
    }
}

fn serve_assets() -> http::Assets {
    let index = include_str!("../../../ui/index.html");
    let app = include_str!("../../../ui/app.js");
    let port = include_str!("../../../ui/port.js");
    let style = include_str!("../../../ui/style.css");
    let mut assets = http::Assets::new();
    for path in ["/", "/index.html", "/map", "/explore", "/claims"] {
        assets.allow(path, "text/html; charset=utf-8", index);
    }
    assets.allow("/app.js", "text/javascript; charset=utf-8", app);
    assets.allow("/port.js", "text/javascript; charset=utf-8", port);
    assets.allow("/style.css", "text/css; charset=utf-8", style);
    assets
}

fn local_host(cli: &Cli, write: bool) -> Result<Host> {
    let capability = if cli.read_only || !write {
        Capability::ReadOnly
    } else {
        Capability::Writer
    };
    let mut host = Host::new(capability);
    host.allow_root(std::env::current_dir().context("current directory")?);
    if let Some(root) = &cli.root {
        host.allow_root(root);
    }
    Ok(host)
}

fn parse_grant(raw: &str) -> Result<ExportGrant> {
    match raw.to_ascii_lowercase().as_str() {
        "public" => Ok(ExportGrant::Public),
        "personal" => Ok(ExportGrant::Personal),
        _ => anyhow::bail!("grant must be public or personal: {raw}"),
    }
}
fn metadata_fields(raw: &[String]) -> Result<BTreeMap<String, String>> {
    let mut fields = BTreeMap::new();
    for item in raw {
        let (key, value) = item
            .split_once('=')
            .with_context(|| format!("metadata filter must be KEY=VALUE: {item}"))?;
        ensure!(!key.is_empty(), "metadata filter key must not be empty");
        ensure!(
            fields.insert(key.to_owned(), value.to_owned()).is_none(),
            "duplicate metadata filter {key}"
        );
    }
    Ok(fields)
}
fn print(result: &impl Serialize) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(result)?);
    Ok(())
}
fn required_root(root: &Option<PathBuf>) -> Result<PathBuf> {
    root.clone().context("--root is required")
}
fn load_claim_query(raw: &str) -> Result<ceek_records::ClaimQuery> {
    let trimmed = raw.trim_start();
    let text = if trimmed.starts_with('{') {
        raw.to_owned()
    } else {
        fs::read_to_string(raw).with_context(|| format!("claim query {raw}"))?
    };
    serde_json::from_str(&text).with_context(|| format!("invalid claim query {raw}"))
}
fn main() -> Result<()> {
    let cli = Cli::parse();
    if let Operation::Serve { bind, write } = &cli.command {
        let addr: std::net::SocketAddr = bind
            .parse()
            .with_context(|| format!("bind address must be HOST:PORT: {bind}"))?;
        let options = http::ServerOptions {
            assets: serve_assets(),
            ..http::ServerOptions::default()
        };
        let server = http::LoopbackServer::bind(addr, local_host(&cli, *write)?, options)
            .context("bind loopback HTTP")?;
        server.serve(&http::Cancellation::new())?;
        return Ok(());
    }
    if let Operation::Mcp { write } = &cli.command {
        ceek::sessions::serve_mcp_stdio(local_host(&cli, *write)?)?;
        return Ok(());
    }
    if let Operation::Chat { input } = &cli.command {
        let calls: Vec<ChatToolCall> = serde_json::from_slice(
            &fs::read(input).with_context(|| format!("chat calls {}", input.display()))?,
        )
        .with_context(|| format!("invalid chat calls {}", input.display()))?;
        let mut session = Session::new(local_host(&cli, true)?);
        let results: Vec<_> = calls.iter().map(|call| session.chat_call(call)).collect();
        print(&results)?;
        return Ok(());
    }
    let root = cli.root.clone();
    if let Operation::Ask {
        query: Some(raw),
        at,
        limit,
        ..
    } = &cli.command
    {
        let root = required_root(&root)?;
        let query = load_claim_query(raw)?;
        let at = pin_file(at.as_ref())?;
        let mut host = Host::new(Capability::ReadOnly);
        host.allow_root(std::env::current_dir().context("current directory")?);
        host.allow_root(&root);
        let reply = host.query_claims(&root, at, &query, limit.unwrap_or(usize::MAX))?;
        print(&reply)?;
        return Ok(());
    }
    let request = match cli.command {
        Operation::Capabilities => Request::Capabilities,
        Operation::VerifyPackage { package, reference } => {
            Request::VerifyPackage { package, reference }
        }
        Operation::VerifyRun { report, plan } => Request::VerifyRun {
            root: required_root(&root)?,
            report,
            plan,
        },
        Operation::RenderVerified { report, plan } => Request::RenderVerified {
            root: required_root(&root)?,
            report,
            plan,
        },
        Operation::Build {
            recipe,
            source,
            metadata,
            refresh,
            reader_model,
            local_reader_port,
        } => Request::Build {
            root: required_root(&root)?,
            recipe,
            source,
            metadata,
            refresh,
            reader_model,
            local_reader_port,
        },
        Operation::Rebuild => Request::Rebuild {
            root: required_root(&root)?,
        },
        Operation::Ask {
            field,
            subject,
            value,
            ..
        } => Request::Ask {
            root: required_root(&root)?,
            field: field.context("ask needs a field or --query")?,
            subject,
            value,
        },
        Operation::Compare { receipt } => Request::Compare {
            root: required_root(&root)?,
            receipt,
        },
        Operation::Read { citation } => Request::Read {
            root: required_root(&root)?,
            citation: CitationInput::File(citation),
        },
        Operation::Check { row, citation_only } => Request::Check {
            root: required_root(&root)?,
            row,
            citation_only,
        },
        Operation::Pack { directory } => Request::Pack {
            root: required_root(&root)?,
            directory,
        },
        Operation::Install {
            directory,
            reference,
        } => Request::Install {
            root: required_root(&root)?,
            directory,
            reference,
        },
        Operation::Research { plan, run, step } => Request::Research {
            root: required_root(&root)?,
            plan,
            run,
            step,
        },
        Operation::Resume { run, plan } => Request::Resume {
            root: required_root(&root)?,
            run,
            plan,
        },
        Operation::Reuse { run, destination } => Request::Reuse {
            root: required_root(&root)?,
            run,
            destination,
        },
        Operation::Select {
            fields,
            contains,
            limit,
        } => Request::Select {
            root: required_root(&root)?,
            fields: metadata_fields(&fields)?,
            contains,
            limit,
        },
        Operation::Groups {
            fields,
            contains,
            by,
            offset,
            limit,
        } => Request::Groups {
            root: required_root(&root)?,
            fields: metadata_fields(&fields)?,
            contains,
            by,
            offset,
            limit,
        },
        Operation::Keep {
            journal,
            name,
            field,
            subject,
            value,
        } => Request::KeepQuery {
            root: required_root(&root)?,
            journal,
            name,
            query: Query {
                field,
                subject,
                value,
            },
        },
        Operation::UpdateJournal { journal } => Request::UpdateJournal {
            root: required_root(&root)?,
            journal,
        },
        Operation::Archive { journal } => Request::InspectArchive {
            root: required_root(&root)?,
            journal,
        },
        Operation::RecipeTest { recipe, source } => Request::RecipeTest { recipe, source },
        Operation::Progress => Request::Progress {
            root: required_root(&root)?,
        },
        Operation::Search { input } => Request::Search {
            root: required_root(&root)?,
            input,
        },
        Operation::Rulings { at } => Request::Rulings {
            root: required_root(&root)?,
            at: pin_file(at.as_ref())?,
        },
        Operation::Join {
            left_root,
            right_root,
            left_field,
            right_field,
            offset,
            limit,
            left_at,
            right_at,
        } => Request::Join {
            left_root,
            right_root,
            left_at: pin_file(left_at.as_ref())?,
            right_at: pin_file(right_at.as_ref())?,
            left_field,
            right_field,
            offset,
            limit,
        },
        Operation::Align {
            left_root,
            right_root,
            input,
            left_at,
            right_at,
        } => Request::Align {
            left_root,
            right_root,
            left_at: pin_file(left_at.as_ref())?,
            right_at: pin_file(right_at.as_ref())?,
            input,
        },
        Operation::Publish {
            directory,
            license,
            grant,
            embeddings,
            at,
        } => Request::Publish {
            root: required_root(&root)?,
            at: pin_file(at.as_ref())?,
            directory,
            license,
            grant: parse_grant(&grant)?,
            embeddings,
        },
        Operation::Verify { input, at } => Request::Verify {
            root: required_root(&root)?,
            at: pin_file(at.as_ref())?,
            input,
        },
        Operation::Prove { input, at } => Request::Prove {
            root: required_root(&root)?,
            at: pin_file(at.as_ref())?,
            input,
        },
        Operation::Falsify { input, at } => Request::Falsify {
            root: required_root(&root)?,
            at: pin_file(at.as_ref())?,
            input,
        },
        Operation::Correction { journal, input, at } => Request::Correction {
            root: required_root(&root)?,
            journal,
            at: pin_file(at.as_ref())?,
            input,
        },
        Operation::Corrections { journal } => Request::Corrections {
            root: required_root(&root)?,
            journal,
        },
        Operation::Describe => Request::Describe {
            root: required_root(&root)?,
        },
        Operation::OpenDocument {
            at,
            document,
            record_hash,
        } => Request::OpenDocument {
            root: required_root(&root)?,
            at: pin_file(Some(&at))?,
            document: Some(document),
            record_hash: Some(record_hash),
        },
        Operation::Questions { input, at } => Request::Questions {
            root: required_root(&root)?,
            at: pin_file(at.as_ref())?,
            input,
        },
        Operation::Survey {
            roots,
            pins,
            field,
            subject,
            value,
        } => Request::Survey {
            roots,
            pins: pin_list(pins.as_ref())?,
            query: Query {
                field,
                subject,
                value,
            },
        },
        Operation::Investigate {
            roots,
            pins,
            run,
            input,
            step,
        } => Request::Investigate {
            roots,
            pins: pin_list(pins.as_ref())?,
            run,
            input,
            step,
        },
        Operation::ResumeInvestigation {
            roots,
            pins,
            run,
            input,
            step,
        } => Request::ResumeInvestigation {
            roots,
            pins: pin_list(pins.as_ref())?,
            run,
            input,
            step,
        },
        Operation::Consult { input, at } => Request::Consult {
            root: required_root(&root)?,
            at: pin_file(at.as_ref())?,
            input,
        },
        Operation::CitationChain { input, at } => Request::CitationChain {
            root: required_root(&root)?,
            at: pin_file(at.as_ref())?,
            input,
        },
        Operation::Challenge { input, at } => Request::Challenge {
            root: required_root(&root)?,
            at: pin_file(at.as_ref())?,
            input,
        },
        Operation::RenderInvestigation { roots, pins, run } => Request::RenderInvestigation {
            roots,
            pins: pin_list(pins.as_ref())?,
            run,
        },
        Operation::Map {
            at,
            since,
            group_by,
            time_by,
        } => Request::Map {
            root: required_root(&root)?,
            at: pin_file(at.as_ref())?,
            since: pin_file(since.as_ref())?,
            group_by,
            time_by,
        },
        Operation::Explore {
            at,
            since,
            fields,
            contains,
            by,
            limit,
        } => Request::Explore {
            root: required_root(&root)?,
            at: pin_file(at.as_ref())?,
            since: pin_file(since.as_ref())?,
            fields: metadata_fields(&fields)?,
            contains,
            by,
            limit,
        },
        Operation::Claims { at, since } => Request::Claims {
            root: required_root(&root)?,
            at: pin_file(at.as_ref())?,
            since: pin_file(since.as_ref())?,
        },
        Operation::Mcp { .. } | Operation::Chat { .. } | Operation::Serve { .. } => {
            unreachable!("local server commands handled before request construction")
        }
    };
    let capability = if cli.read_only {
        Capability::ReadOnly
    } else {
        Capability::Writer
    };
    let mut host = Host::new(capability);
    host.allow_root(std::env::current_dir().context("current directory")?);
    if let Some(root) = &root {
        host.allow_root(root);
    }
    let paths: Vec<PathBuf> = request.paths().into_iter().map(Path::to_path_buf).collect();
    for path in paths {
        host.allow_root(path);
    }
    match host.dispatch(PROTOCOL_VERSION, request)? {
        Reply::Text(text) => print!("{text}"),
        reply => print(&reply)?,
    }
    Ok(())
}
