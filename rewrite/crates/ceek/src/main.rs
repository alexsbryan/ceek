#![forbid(unsafe_code)]
mod model;
use anyhow::{Context, Result, ensure};
use ceek_corpus::{Recipe, Store};
use ceek_research::{Plan, Run};
use clap::{Parser, Subcommand};
use corpus_protocol::{Citation, CorpusRef, Query, Read, Row};
use serde::{Serialize, de::DeserializeOwned};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Local typed evidence. All paths must be explicit.
#[derive(Parser)]
struct Cli {
    /// Independent corpus root, with immutable revisions. Not needed by verify-package.
    #[arg(long)]
    root: Option<PathBuf>,
    #[command(subcommand)]
    command: Operation,
}
#[derive(Subcommand)]
enum Operation {
    /// Build or refresh from a recipe and Markdown documents or one JSONL file.
    Build {
        recipe: PathBuf,
        source: PathBuf,
        /// Optional JSON object keyed by document ID, with string-valued fields.
        /// Not allowed with a JSONL source, whose records carry their own fields.
        #[arg(long)]
        metadata: Option<PathBuf>,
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
}
fn from_file<T: DeserializeOwned>(path: &Path) -> Result<T> {
    serde_json::from_slice(&std::fs::read(path).with_context(|| path.display().to_string())?)
        .with_context(|| format!("invalid {}", path.display()))
}
fn report_and_plan(report: &Path, plan: &Path) -> Result<(Run, Plan)> {
    Ok((from_file(report)?, from_file(plan)?))
}
fn print(result: &impl Serialize) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(result)?);
    Ok(())
}
fn store(root: &Option<PathBuf>) -> Result<Store> {
    Ok(Store::new(
        root.as_ref().context("--root is required")?.clone(),
    ))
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
fn main() -> Result<()> {
    let cli = Cli::parse();
    let root = cli.root;
    match cli.command {
        Operation::VerifyPackage { package, reference } => {
            let expected: CorpusRef = from_file(&reference)?;
            print(&ceek::verify_package(&package, &expected)?)
        }
        Operation::VerifyRun { report, plan } => {
            let store = store(&root)?;
            let (run, plan) = report_and_plan(&report, &plan)?;
            print(&ceek::verify_run(&store, &run, &plan)?)
        }
        Operation::RenderVerified { report, plan } => {
            let store = store(&root)?;
            let (run, plan) = report_and_plan(&report, &plan)?;
            print!("{}", ceek::render_verified(&store, &run, &plan)?);
            Ok(())
        }
        Operation::Build {
            recipe,
            source,
            metadata,
            reader_model,
            local_reader_port,
        } => {
            let store = store(&root)?;
            let r = Recipe::load(&recipe)?;
            let mut docs = r.sources(&source)?;
            if let Some(file) = metadata {
                ensure!(
                    !source.is_file(),
                    "--metadata cannot be combined with a .jsonl source"
                );
                let mut fields: BTreeMap<String, BTreeMap<String, String>> = from_file(&file)?;
                for doc in &mut docs {
                    if let Some(values) = fields.remove(&doc.id) {
                        doc.metadata = values;
                    }
                }
                ensure!(
                    fields.is_empty(),
                    "metadata for missing documents: {:?}",
                    fields.keys()
                );
            }
            let snapshot = match (reader_model, local_reader_port) {
                (Some(name), Some(port)) => {
                    let reader = model::LocalReader::new(&r, &name, port)?;
                    store.build_with_reader(&r, docs, &reader, reader.stamp())?
                }
                (None, None) => store.build(&r, docs)?,
                _ => anyhow::bail!("provide both --reader-model and --local-reader-port"),
            };
            print(snapshot.reference())
        }
        Operation::Rebuild => {
            let store = store(&root)?;
            let at = store.head()?;
            store.rebuild(&at)?;
            print(&at)
        }
        Operation::Ask {
            field,
            subject,
            value,
        } => {
            let store = store(&root)?;
            print(&ceek::keep(
                &store.current()?,
                &Query {
                    field,
                    subject,
                    value,
                },
            )?)
        }
        Operation::Compare { receipt } => {
            let store = store(&root)?;
            print(&ceek::compare(&store, &from_file(&receipt)?)?)
        }
        Operation::Read { citation } => {
            let store = store(&root)?;
            let c: Citation = from_file(&citation)?;
            print(&store.open(&c.at)?.reopen(&c)?)
        }
        Operation::Check { row, citation_only } => {
            let store = store(&root)?;
            let r: Row = from_file(&row)?;
            print(&ceek_evidence::check(
                &store.open(&r.cite.at)?,
                &r.fact,
                &r.cite,
                !citation_only,
            ))
        }
        Operation::Pack { directory } => {
            let store = store(&root)?;
            let at = store.head()?;
            store.pack(&at, &directory)?;
            print(&at)
        }
        Operation::Install {
            directory,
            reference,
        } => {
            let store = store(&root)?;
            print(
                store
                    .install(&directory, &from_file(&reference)?)?
                    .reference(),
            )
        }
        Operation::Research { plan, run, step } => {
            let store = store(&root)?;
            print(&ceek::start(
                &store.current()?,
                &run,
                from_file(&plan)?,
                step,
            )?)
        }
        Operation::Resume { run, plan } => {
            let store = store(&root)?;
            print(&ceek::resume(
                &store,
                &run,
                plan.as_deref().map(from_file).transpose()?.as_ref(),
            )?)
        }
        Operation::Reuse { run, destination } => {
            let store = store(&root)?;
            print(ceek::reuse(&store, &run, &Store::new(destination))?.reference())
        }
        Operation::Select {
            fields,
            contains,
            limit,
        } => {
            let store = store(&root)?;
            let fields = metadata_fields(&fields)?;
            print(&ceek::select(&store, &fields, contains.as_deref(), limit)?)
        }
        Operation::Groups {
            fields,
            contains,
            by,
            offset,
            limit,
        } => {
            let store = store(&root)?;
            let fields = metadata_fields(&fields)?;
            print(&ceek::groups(
                &store,
                &fields,
                contains.as_deref(),
                &by,
                offset,
                limit,
            )?)
        }
    }
}
