#![forbid(unsafe_code)]
mod model;
use anyhow::{Context, Result, ensure};
use ceek_corpus::{Recipe, Store};
use clap::{Parser, Subcommand};
use corpus_protocol::{Citation, Query, Read, Row};
use serde::{Serialize, de::DeserializeOwned};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Local typed evidence. All paths must be explicit.
#[derive(Parser)]
struct Cli {
    /// Independent corpus root, with immutable revisions.
    #[arg(long)]
    root: PathBuf,
    #[command(subcommand)]
    command: Operation,
}
#[derive(Subcommand)]
enum Operation {
    /// Build or refresh from a recipe and a directory of Markdown documents.
    Build {
        recipe: PathBuf,
        source: PathBuf,
        /// Optional JSON object keyed by document ID, with string-valued fields.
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
}
fn from_file<T: DeserializeOwned>(path: &Path) -> Result<T> {
    serde_json::from_slice(&std::fs::read(path).with_context(|| path.display().to_string())?)
        .with_context(|| format!("invalid {}", path.display()))
}
fn print(result: &impl Serialize) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(result)?);
    Ok(())
}
fn main() -> Result<()> {
    let cli = Cli::parse();
    let store = Store::new(cli.root);
    match cli.command {
        Operation::Build {
            recipe,
            source,
            metadata,
            reader_model,
            local_reader_port,
        } => {
            let r = Recipe::load(&recipe)?;
            let mut docs = r.sources(&source)?;
            if let Some(file) = metadata {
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
            let at = store.head()?;
            store.rebuild(&at)?;
            print(&at)
        }
        Operation::Ask {
            field,
            subject,
            value,
        } => print(&ceek::keep(
            &store.current()?,
            &Query {
                field,
                subject,
                value,
            },
        )?),
        Operation::Compare { receipt } => print(&ceek::compare(&store, &from_file(&receipt)?)?),
        Operation::Read { citation } => {
            let c: Citation = from_file(&citation)?;
            print(&store.open(&c.at)?.reopen(&c)?)
        }
        Operation::Check { row, citation_only } => {
            let r: Row = from_file(&row)?;
            print(&ceek_evidence::check(
                &store.open(&r.cite.at)?,
                &r.fact,
                &r.cite,
                !citation_only,
            ))
        }
        Operation::Pack { directory } => {
            let at = store.head()?;
            store.pack(&at, &directory)?;
            print(&at)
        }
        Operation::Install {
            directory,
            reference,
        } => print(
            store
                .install(&directory, &from_file(&reference)?)?
                .reference(),
        ),
        Operation::Research { plan, run, step } => print(&ceek::start(
            &store.current()?,
            &run,
            from_file(&plan)?,
            step,
        )?),
        Operation::Resume { run, plan } => print(&ceek::resume(
            &store,
            &run,
            plan.as_deref().map(from_file).transpose()?.as_ref(),
        )?),
        Operation::Reuse { run, destination } => {
            print(ceek::reuse(&store, &run, &Store::new(destination))?.reference())
        }
    }
}
