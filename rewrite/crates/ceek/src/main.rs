#![forbid(unsafe_code)]
use anyhow::{Context, Result, ensure};
use ceek::api::{Capability, CitationInput, Host, PROTOCOL_VERSION, Reply, Request};
use clap::{Parser, Subcommand};
use corpus_protocol::Query;
use serde::Serialize;
use std::{
    collections::BTreeMap,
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
    /// Query the pinned graph. Redirect stdout to keep the receipt.
    Ask {
        field: String,
        #[arg(long)]
        subject: Option<String>,
        #[arg(long)]
        value: Option<String>,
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
fn main() -> Result<()> {
    let cli = Cli::parse();
    let root = cli.root.clone();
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
        } => Request::Ask {
            root: required_root(&root)?,
            field,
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
