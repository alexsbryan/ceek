// SPDX-License-Identifier: AGPL-3.0-or-later
//! `ceek-enrich`: the ontology layer's default path on one computer.
//!
//! The verbs are upstream's `svrn enrich …` spellings over the ported
//! capability (`sovereign-enrichment-build`); `install` is this host's own,
//! registering a recipe and ingesting it in-process so the path needs no
//! ceek-serve. The data root is `SOVEREIGN_DATA_DIR` (default the svrnmesh
//! root); `--asker replay` answers every model question from the corpus's
//! recorded answers and never reaches the model service.

/// stderr, with the program named as it was started (program.rs): `ceek` in
/// the release. It stands in for std's in every module below, so no message
/// can name a command the person does not have. stdout is not touched: it
/// carries documents and JSON.
macro_rules! eprintln {
    ($($arg:tt)*) => {
        ::std::eprintln!("{}", $crate::program::spell(&::std::format!($($arg)*)))
    };
}

mod add;
mod answer;
mod ask_text;
mod atlas_json;
mod bundle_cache;
mod bundle_history;
mod bundle_sources;
mod claims_map;
mod coverage;
mod detect;
mod disagreements;
mod door_access;
mod first_look;
mod fit;
mod full_install;
mod gather;
mod guide;
mod init;
mod invalidated;
mod kept;
mod lean_gate;
mod lifetime;
mod map;
mod mcp;
mod meaning;
mod media;
mod miniature;
mod ontology_query;
mod pdf;
mod pdf_inline;
mod pdf_marks;
mod pdf_open;
mod program;
mod receipts;
mod records;
mod research;
mod turns;
mod update;
mod windows_json;

use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;

use corpus_engine::{BatchEmbedFn, CorpusEngine, CorpusSpec, EmbedFn};
use corpus_engine_atlas_reader::context_filter::AtlasContextFilter;
use corpus_engine_atlas_reader::context_loader::{LoadAtlasError, load_atlas_context};
use corpus_engine_atlas_reader::ground::{
    Degradation, WalkSelection, ground, navigation_policy_for, select_walk,
};
use corpus_engine_atlas_reader::index_fetcher::IndexFetcher;
use corpus_engine_atlas_reader::inventory::AtlasInventory;
use corpus_engine_atlas_reader::opener::open_walk_provider;
use corpus_engine_atlas_reader::provider::AtlasProvider;
use corpus_engine_atlas_reader::resolve::resolve_evidence;
use serde_json::json;
use sovereign_enrichment_build::inference_client::DaemonInferenceClient;
use sovereign_enrichment_build::{atlas_resolve, build, extract};
use sovereign_enrichment_catalog::paths;
use understanding_vocab::ontology::QuestionKind;

/// The file, beside an archived family, holding the vocabulary
/// (`atlas/ontology.json`) its records were resolved under.
pub(crate) const ARCHIVED_VOCABULARY: &str = "atlas-ontology.json";

const USAGE: &str = "usage: ceek-enrich <verb> [args]

  guide [--json] [--models <file>]            where this machine stands on the way to a first
                                              answer, and the next command (also: no verb)
  add <folder | web address> [--id <id>]      write the recipe for a folder of your own files
                                              (notes, PDF, Word, PowerPoint, Excel, CSV, web
                                              pages, mail, code, sound and video; in it and the
                                              folders inside it), or for a video or recording
                                              on the web, fetched first: says what it found and
                                              what it will not read and why, every choice it
                                              wrote, and the install command. Refuses, writing
                                              nothing, a folder with nothing to read or an id
                                              already taken
  ask <record> <question...> [--json] [--query <typed query JSON>] [--models <file>]
                [--query-model <id> --query-base-url <url>]
                                              ask an installed record from the shell; the
                                              query model is the flags or the models file's [query]
  tool <name> ['<arguments JSON>'] [--json] [--corpus <id>]...
                                              run one of the door's tools (documents, read,
                                              check, ...; `tool list` names them) from the
                                              shell, as a chat app calls it, with no model
  validate <recipe.toml> [--param k=v]... [--param-env k=VAR]...
                                              check a recipe offline; exit 1 on errors
  install <id | recipe.toml> [--embed-model <stem>] [--embed-base-url <url>]
                [--reader-model <id>] [--reader-base-url <url>] [--models <file>]
                [--index-only] [--until documents] [--from <repo>] [--only <doc_id>]... [--only-label <value>]...
                [--param <key>=<value>]... [--param-env <key>=<ENV_VAR>]...
                                              register a recipe (a file, or an installed or
                                              shipped id), ingest its corpus and, when the
                                              document reader reads it, read, resolve and
                                              export it into a graph whose answers carry
                                              tokens; run again, it resumes where it stopped
                                              (--index-only stops after the index).
                                              Models: the flags, else the models file
                                              (--models, $CEEK_MODELS, else
                                              ~/.config/ceek/models.toml: [embed] and
                                              [reader], each `model` and `base_url`); none is
                                              defaulted. A server off this machine also needs
                                              `consent = \"personal\"` under its section, or it
                                              is sent nothing, and a hosted one `api_key_env`,
                                              the variable holding its key.
                                              A record that ships already read
                                              (wessex-hoard-read) installs from layers
                                              inside the program and needs no model named;
                                              it says who read it and what stays out of
                                              reach until one is.
                                              --param-env reads a value (a token)
                                              from the environment and never prints it
  publish <corpus> --out <dir> [--grant <class>] [--hf-repo <id>] [--upload] [--delete] [--revision <rev>]
                                              publish the open layers, card, recipe and manifest
  rebuild <corpus>                            delete the index and rebuild it from the layers
  refresh <corpus | recipe.toml> [--embed-model <stem>] [--until documents]
                [--embed-base-url <url>] [--reader-model <id>] [--reader-base-url <url>] [--models <file>]
                [--param <key>=<value>]... [--param-env <key>=<ENV_VAR>]...
                                              pull the source again into a staging dir and
                                              swap it in for the corpus; a failed pull
                                              leaves the corpus as it was
  update <recipe.toml> [--embed-model <stem>] [--embed-base-url <url>] [--reader-model <id>]
                [--reader-base-url <url>] [--models <file>] [--param <key>=<value>]...
                                              bring a corpus up to its re-pulled local_file
                                              source by the delta path: only new and changed
                                              documents are read and embedded; the old ones
                                              are kept as history
  reindex <recipe.toml> <document>... [model flags as update]
                                              read the named documents' records from the
                                              local_file source again and re-embed them,
                                              keeping the old ones as history.
                                              On a record with a graph, refresh, update and
                                              reindex then read the graph again as install
                                              does (only the windows whose words changed),
                                              models from the flags or the models file; with
                                              no reader they say the graph is behind
  export-layers <corpus> [--documents <jsonl>] [--element f32|f16] [--custody <class>]
                [--extractor <name>] [--recipe <path>] [--force]
                                              write an old index's chunks and vectors as the open layers
  ontology export <corpus> [--name atlas] [--merge <dir>]
  ontology export-atlases <corpus> --dir <dir> --pass <pass> --pass-version <version>
                --config-sha256 <hash> --model <model> [--name sep-atlas]
                                              write sibling atlases as one family, placed by quote
  ontology restore <corpus> [--name atlas]    rebuild the atlas records store from the family
  ontology ground <corpus> \"<question>\" [--kind <kind>] [--json]
                                              inspect the declared grounding walk and its evidence
  footprint <corpus> [--json]                 the bytes the corpus keeps, by part
  answer <corpus> --question <text> --text <answer.txt> [--query <query.json>] [--out <file>]
                                              record an answer (cec-answer/1): question, query and
                                              rows, snapshot, each sentence with its citations
  verify <answer.json> <package> [--json]     check an answer record against a published package:
                                              each citation reopened; exit 3 when a fault is found
  mcp [--listen <addr:port> [--token-file <path>] | --stdio] [--corpus <id>]...
                                              the evidence engine's door: corpora, grammar, ask,
                                              check and changed as MCP tools over Streamable HTTP
                                              (default 127.0.0.1:8790/mcp) or stdio; a request
                                              not from this machine needs the token file's token;
                                              `research` with --research-model/--research-base-url or [research];
                                              over HTTP its pages too: /map, /explore (any record
                                              counted over time, by a field and by words) and
                                              /claims/<corpus>/ (a claims map in its default folder)
  research <corpus> --question <text> --model <id> --base-url <url> [--embed-base-url <url>] [--max-rounds n] [--search n] [--fetch n] [--json]
                                              an open question worked through by the deep-research
                                              system (`dr`, beside this binary or CEEK_DR_BIN):
                                              research grade, each quote aligned to the record
  invalidated <corpus> <from-snapshot> <to-snapshot> [--json]
                                              what an update from one snapshot to the current
                                              one broke: each claim whose quote no longer stands,
                                              each table relation whose row changed, their edges
  keep <corpus> --question <text> (--query '<typed query JSON>' | --file <path>) [--name-match exact|loose]
                                              keep a question with its typed query and its answer;
                                              after update, reindex, refresh, resolve and build it
                                              runs again and its answer is recorded beside the old
  kept list|changed <corpus> [--json]         the kept questions; those whose answer changed since
                                              you last looked, before and now
  kept seen <corpus> [<id>]...                mark kept answers seen (all when no id is named)
  kept run <corpus>                           run the kept questions again now
  kept forget <corpus> <id>                   stop keeping one
  disagreements <corpus> --against <store-dir> [--json]
                                              compare this store's claims (reader B) with another
                                              read of the same source, recipe and windows (reader A):
                                              one disagreement record per claim only one holds,
                                              written to atlas/disagreements.jsonl; model-free
  claims-map <corpus> [--out <dir>] [--group <document field>] [--colour <claim field>]
                [--text <claim field>] [--against <field>=<value>,...] [--title <text>]
                [--answer <cec-answer.json>]...
                                              the claims as a map of meaning: claims-map.json
                                              (ceek-claims-map/2), the claims' texts and its page,
                                              index.html; places from the graph's own vectors; an
                                              answer plays as a tour of its cited claims; model-free;
                                              without --out, in the record's enrichment folder,
                                              where the door serves it at /claims/<corpus>/
  claims-map serve <dir> [--listen <addr:port>]
                                              serve a written map on this machine (default
                                              127.0.0.1:8791), as its page needs
  records <corpus> [--table t] [--where c=v]... [--min c=v]... [--max c=v]... [--group-by c] [--sum c] [--json]
                                              filter, group and sum a corpus's typed records
  atlas <corpus> --json                       the resolved atlas as cec-atlas/1: entities,
                                              claims with their readings and records
  windows <corpus> --json                     the window answers recorded so far as cec-windows/1:
                                              each answer's particulars and claims, as written
  lean-gate [--record]                        build the lean fixture; caps and recall floor
  init    <corpus> --from-corpus <id> [...]   write the chapter manifest and config.json
          [--thinking-tokens <phase>=<n>]...  a phase's thinking budget (phase_overrides)
  extract <corpus> (--full [--resume] | --chapters <id,...> | --retry-failed [--terse])
                [--asker daemon|replay|recorded|gold] [--finalize] [--dry-run]
  miniature <corpus> --chapters <id,...> [--asker daemon|replay|recorded|gold] [--scratch <dir>] [--keep]
                                              read a window sample as extract would, in a scratch
                                              copy of the store; cec-miniature/1: unjudged documents,
                                              refusals, missing required fields, calls, tokens, cost,
                                              a projection to the manifest; exit 1 when not clean
  resolve <corpus> [--phase 3a|all] [--asker daemon|replay|recorded|gold] [--no-reader]
  build   <corpus> [--full] [--skip <step>]... [--dry-run]
  version                                     this program's name and number (also: --version)

Data root: SOVEREIGN_DATA_DIR. Models: the ones the models file names (`ceek-enrich guide`
says where it is), unless --asker replay|gold answers from the corpus's answer store.";

/// The command line, on this process's arguments. `dr_verb` names the verb
/// under which this same program runs the deep-research command line, when
/// it is the bundled `ceek` (crates/ceek): `research` then starts
/// `<this program> <dr_verb> deep-research ...` as its own process. `None`
/// is the development binary, whose research starts `dr` beside it.
pub async fn run(dr_verb: Option<&'static str>) -> ExitCode {
    if let Some(verb) = dr_verb {
        let _ = research::DR_SELF_VERB.set(verb);
    }
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .with_writer(|| Scrubbed(std::io::stderr()))
        .init();

    let args: Vec<String> = std::env::args().skip(1).collect();
    // No verb: the guide, which says where this machine stands and the next
    // command; `--help` is every verb.
    let Some((verb, rest)) = args.split_first() else {
        return ExitCode::from(guide::run(&[]).await as u8);
    };
    tracing::debug!(verb, data_root = %paths::data_root().display(), "ceek-enrich: dispatch");
    let code = match verb.as_str() {
        "add" => add::run(rest),
        "validate" => validate(rest),
        "install" => install(rest).await,
        "publish" => publish(rest).await,
        "rebuild" => rebuild(rest).await,
        "refresh" => refresh(rest).await,
        "update" => update::run(rest).await,
        "reindex" => update::run_reindex(rest).await,
        "export-layers" => cmd_export_layers(rest).await,
        "ontology" => ontology(rest).await,
        "footprint" => cmd_footprint(rest).await,
        "records" => records::run(rest),
        "answer" => answer::record(rest),
        "verify" => answer::verify(rest),
        "invalidated" => invalidated::run(rest),
        "keep" => kept::run_keep(rest),
        "kept" => kept::run_kept(rest),
        "mcp" => mcp::run(rest).await,
        "ask" => mcp::ask_cli(rest).await,
        "tool" => mcp::tool_cli(rest).await,
        "guide" => guide::run(rest).await,
        "research" => research::cli(rest).await,
        "disagreements" => disagreements::run(rest),
        "claims-map" => claims_map::run(rest).await,
        "atlas" => atlas_json::run(rest),
        "windows" => windows_json::run(rest),
        "miniature" => miniature::run(rest),
        "lean-gate" => lean_gate::run(rest).await,
        "init" => init::cmd_init(rest).await,
        "extract" => extract::run_extract(rest).await,
        "resolve" | "atlas-resolve" => resolve(rest).await,
        "build" => build_atlas(rest).await,
        "help" | "-h" | "--help" => {
            println!("{}", program::spell(USAGE));
            0
        }
        // The release's own number: a bug report names it, and v0.1.0
        // answered `--version` with "unknown verb" and the whole help.
        "version" | "-V" | "--version" => {
            println!("{} {}", program::name(), env!("CARGO_PKG_VERSION"));
            0
        }
        other => {
            eprintln!("ceek-enrich: unknown verb `{other}`\n{USAGE}");
            2
        }
    };
    tracing::debug!(verb, code, "ceek-enrich: exit");
    ExitCode::from(u8::try_from(code).unwrap_or(1))
}

// ─── install parameters (operator Addition, 2026-11-07) ──────────────────

/// Values read with `--param-env`: every line this process writes through
/// [`Scrubbed`] or [`scrub`] has them replaced by `<redacted>`.
static SECRETS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

fn scrub(text: &str) -> String {
    let mut out = text.to_string();
    if let Ok(secrets) = SECRETS.lock() {
        for s in secrets.iter().filter(|s| !s.is_empty()) {
            out = out.replace(s.as_str(), "<redacted>");
        }
    }
    out
}

/// stderr for the tracing subscriber, with secret values scrubbed. The
/// formatter writes each event whole, so a value is never split across
/// writes.
struct Scrubbed(std::io::Stderr);

impl std::io::Write for Scrubbed {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let text = String::from_utf8_lossy(buf);
        self.0.write_all(scrub(&text).as_bytes())?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.0.flush()
    }
}

/// `--param key=value` and `--param-env key=VAR`, as given.
#[derive(Default)]
struct Params {
    plain: Vec<(String, String)>,
    from_env: Vec<(String, String)>,
}

impl Params {
    /// Take `--param` / `--param-env` at `args[i]`: `Some(Ok)` when taken
    /// (advance by 2), `Some(Err)` on a malformed one, `None` when not one.
    fn take(&mut self, args: &[String], i: usize) -> Option<Result<(), String>> {
        let flag = args[i].as_str();
        if flag != "--param" && flag != "--param-env" {
            return None;
        }
        let Some((key, value)) = args.get(i + 1).and_then(|a| a.split_once('=')) else {
            return Some(Err(format!("usage: {flag} <key>=<value>")));
        };
        let pair = (key.trim().to_string(), value.to_string());
        if flag == "--param" {
            self.plain.push(pair);
        } else {
            self.from_env.push(pair);
        }
        Some(Ok(()))
    }

    /// `recipe` with its parameters resolved: the given values, the
    /// environment's for `--param-env`, the recipe's defaults, and a refusal
    /// for an unknown key or a required one not given. A value read from the
    /// environment is held secret ([`corpus_engine::recipe::ResolvedParameters::mark_secret`])
    /// and scrubbed from this process's output.
    fn resolve(&self, recipe: corpus_engine::Recipe) -> Result<corpus_engine::Recipe, String> {
        // A required parameter not given is named with the flag that gives
        // it and the recipe's own words for where its value comes from (a
        // source the recipe may not ship, AGENTS rule 8).
        let missing: Vec<String> = recipe
            .parameters
            .iter()
            .filter(|(name, spec)| {
                spec.required
                    && spec.default.is_none()
                    && recipe.prebuilt.is_none()
                    && !self
                        .plain
                        .iter()
                        .chain(&self.from_env)
                        .any(|(k, _)| k == *name)
            })
            .map(|(name, spec)| {
                format!(
                    "recipe `{}` needs `--param {name}=<value>`: {}",
                    recipe.corpus.id,
                    if spec.description.is_empty() {
                        "the recipe does not say what it is"
                    } else {
                        spec.description.as_str()
                    }
                )
            })
            .collect();
        if !missing.is_empty() {
            return Err(missing.join("\nerror: "));
        }
        let mut provided = std::collections::BTreeMap::new();
        for (k, v) in &self.plain {
            provided.insert(k.clone(), toml::Value::String(v.clone()));
        }
        for (k, var) in &self.from_env {
            let value = std::env::var(var).map_err(|_| {
                format!("--param-env {k}={var}: the environment variable {var} is not set")
            })?;
            if let Ok(mut s) = SECRETS.lock() {
                s.push(value.clone());
            }
            provided.insert(k.clone(), toml::Value::String(value));
        }
        let mut resolved = recipe
            .resolve_parameters(&provided)
            .map_err(|e| scrub(&e.to_string()))?;
        for (k, _) in &self.from_env {
            resolved.mark_secret(k);
        }
        Ok(recipe.with_resolved_parameters(resolved))
    }
}

/// `path` as `install` reads it: registered (into a scratch directory, not
/// the data root) by `recipe_install::register`, the one place a relative
/// `[acquire] path` is resolved against the recipe's folder, and loaded back.
fn as_installed(path: &Path) -> Result<corpus_engine::Recipe, String> {
    let staged = tempfile::tempdir().map_err(|e| format!("a scratch directory: {e}"))?;
    let registered = corpus_engine::recipe_install::register(path, staged.path())?;
    corpus_engine::Recipe::from_file(&registered.registered_at).map_err(|e| e.to_string())
}

/// An engine for asking what an ingest would refuse ([`CorpusEngine::refusals`]):
/// the data root's directories, and an embedder that is never called.
fn checking_engine() -> CorpusEngine {
    let embed: EmbedFn = Arc::new(|_: &str| {
        Box::pin(async {
            Err(corpus_engine::Error::Embed(
                "validate embeds nothing".into(),
            ))
        })
    });
    let engine = CorpusEngine::new(paths::recipes_dir(), paths::indexes_dir(), embed);
    pdf::register(&engine);
    media::register(&engine);
    engine
}

// ported from commonwealth-ai ingest/crates/sovereign-pipeline/src/recipe_cmd.rs::cmd_validate@4b029d3d0
// Offline-only adaptation: call the same static validator directly instead
// of constructing the test harness and source-reachability probe.
/// `validate <recipe.toml>` — every static check the engine makes, with no
/// network and no model call. `--offline` is accepted because the verb is
/// always offline.
fn validate(args: &[String]) -> i32 {
    let mut path: Option<&str> = None;
    let mut params = Params::default();
    let mut i = 0;
    while i < args.len() {
        match params.take(args, i) {
            Some(Ok(())) => {
                i += 2;
                continue;
            }
            Some(Err(usage)) => {
                eprintln!("error: {usage}");
                return 2;
            }
            None => {}
        }
        match args[i].as_str() {
            "--offline" => {}
            other if path.is_none() && !other.starts_with('-') => path = Some(other),
            other => {
                eprintln!(
                    "error: unexpected argument `{other}`\nusage: ceek-enrich validate <recipe.toml> [--offline] [--param k=v]... [--param-env k=VAR]..."
                );
                return 2;
            }
        }
        i += 1;
    }
    let Some(path) = path else {
        eprintln!("usage: ceek-enrich validate <recipe.toml> [--offline]");
        return 2;
    };
    let recipe = match corpus_engine::Recipe::from_file(Path::new(path)) {
        Ok(recipe) => recipe,
        Err(e) => {
            eprintln!("error: {path} does not load: {e}");
            return 1;
        }
    };
    let mut result = corpus_engine::testing::validate_recipe_offline(&recipe);
    // What install would refuse, by install's own steps (recipe hardening,
    // 2026-11-07): the recipe as `register` writes it (a relative source
    // path read beside the recipe), the parameters it resolves, and the
    // extractor, chunker, filters, acquirer and local source it opens with.
    match as_installed(Path::new(path)).and_then(|r| params.resolve(r)) {
        Ok(recipe) => result.errors.extend(checking_engine().refusals(&recipe)),
        Err(e) => result.errors.push(e),
    }
    for error in &result.errors {
        eprintln!("error: {}", scrub(error));
    }
    for warning in &result.warnings {
        println!("warning: {warning}");
    }
    for note in &result.notes {
        println!("note: {note}");
    }
    println!(
        "{}: {} error(s), {} warning(s), {} note(s)",
        path,
        result.errors.len(),
        result.warnings.len(),
        result.notes.len()
    );
    if result.errors.is_empty() { 0 } else { 1 }
}

/// Register a recipe under the data root, ingest it in-process, and, when
/// the document reader reads it, read it into a graph (`full_install`).
///
/// `--embed-model` names the stamp `_corpus_meta.json` carries, the one
/// ceek-serve's `--embed-model` must match to serve the corpus; the engine
/// refuses an ingest without it, vectors or not.
async fn install(args: &[String]) -> i32 {
    let mut path: Option<&str> = None;
    let mut given = full_install::Given::default();
    let mut until: Option<corpus_engine::BuildUntil> = None;
    let mut from: Option<&str> = None;
    let mut index_only = false;
    let mut only: Vec<String> = Vec::new();
    let mut only_labels: Vec<String> = Vec::new();
    let mut params = Params::default();
    let mut i = 0;
    while i < args.len() {
        match params.take(args, i) {
            Some(Ok(())) => {
                i += 2;
                continue;
            }
            Some(Err(usage)) => {
                eprintln!("error: {usage}");
                return 2;
            }
            None => {}
        }
        match given.take(args, i) {
            Some(Ok(())) => {
                i += 2;
                continue;
            }
            Some(Err(e)) => {
                eprintln!("usage: ceek-enrich install <id | recipe.toml>: {e}");
                return 2;
            }
            None => {}
        }
        match args[i].as_str() {
            "--only" => {
                let Some(id) = args.get(i + 1) else {
                    eprintln!("usage: ceek-enrich install <recipe.toml> --only <doc_id>");
                    return 2;
                };
                only.push(id.clone());
                i += 2;
            }
            "--only-label" => {
                let Some(value) = args.get(i + 1) else {
                    eprintln!("usage: ceek-enrich install <recipe.toml> --only-label <value>");
                    return 2;
                };
                only_labels.push(value.clone());
                i += 2;
            }
            "--index-only" => {
                index_only = true;
                i += 1;
            }
            "--from" => {
                let Some(dir) = args.get(i + 1) else {
                    eprintln!("usage: ceek-enrich install <recipe.toml> --from <repo-dir>");
                    return 2;
                };
                from = Some(dir);
                i += 2;
            }
            "--until" => {
                let Some(layer) = args.get(i + 1) else {
                    eprintln!("usage: ceek-enrich install <recipe.toml> --until documents");
                    return 2;
                };
                match corpus_engine::BuildUntil::parse(layer) {
                    Some(v) => until = Some(v),
                    None => {
                        eprintln!(
                            "error: --until {layer}: expected documents, chunks or embeddings"
                        );
                        return 2;
                    }
                }
                i += 2;
            }
            other if path.is_none() && !other.starts_with('-') => {
                path = Some(other);
                i += 1;
            }
            other => {
                eprintln!("error: unexpected argument `{other}`");
                return 2;
            }
        }
    }
    let Some(arg) = path else {
        eprintln!("usage: ceek-enrich install <id | recipe.toml> [--embed-model <stem>] ...");
        return 2;
    };
    let path = match full_install::recipe_for(arg) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    let registered = match corpus_engine::recipe_install::register(&path, &paths::recipes_dir()) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    if let Some((before, after)) = &registered.acquire_rewrite {
        println!("  [acquire] path {before} -> {after}");
    }
    let recipe = match corpus_engine::Recipe::from_file(&registered.registered_at) {
        Ok(r) => r,
        Err(e) => {
            eprintln!(
                "error: recipe {} does not load: {e}",
                registered.registered_at.display()
            );
            return 1;
        }
    };
    // The registered recipe keeps its placeholders; the values live only in
    // this process (operator Addition, 2026-11-07).
    let recipe = match params.resolve(recipe) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    tracing::debug!(id = %registered.id, vector = recipe.index.vector, "install: recipe registered");
    // An install reads on into a graph when the document reader reads the
    // recipe and no stop layer was asked for; a recipe with a [prebuilt]
    // snapshot installs its layers as before.
    let reads = !index_only
        && until.is_none()
        && recipe.prebuilt.is_none()
        && full_install::reads_documents(&recipe);
    // -- A record that ships already read, 1 of 3: begin. Its layers are in
    // this program (`ShippedRead`), and they are the install's source unless
    // `--from` names a folder. Such an install calls no model, so it does
    // not need one named: with no embed model (flag or models file), the
    // record takes the embed space its own manifest names, and what stays
    // out of reach is said after the install (`shipped_read_lines`). With
    // one named, everything below runs as for any layer install. --
    let shipped = match (recipe.prebuilt.as_ref(), from) {
        (Some(p), None) if !p.manifest_sha256.is_empty() => {
            corpus_engine::recipe_source::default_source().shipped_read(&recipe.corpus.id)
        }
        _ => None,
    };
    let shipped_view = match shipped {
        Some(_) => match full_install::models_view_for_guide(given.models_file.as_deref()) {
            Ok(view) => Some(view),
            Err(e) => {
                for line in e.lines() {
                    eprintln!("error: {line}");
                }
                return 2;
            }
        },
        None => None,
    };
    let unnamed_space = match (shipped, &shipped_view) {
        (Some(read), Some(view)) if given.embed_model.is_none() && view.embed.0.is_none() => {
            match shipped_embed_space(read) {
                Ok(space) => Some(space),
                Err(e) => {
                    eprintln!("error: {e}");
                    return 1;
                }
            }
        }
        _ => None,
    };
    let resolved = match &unnamed_space {
        Some((model, _)) => Ok(full_install::Models {
            embed_model: model.clone(),
            embed_base_url: None,
            reader: None,
        }),
        None => full_install::resolve_models(&given, reads),
    };
    // -- A record that ships already read, 1 of 3: end --
    let models = match resolved {
        Ok(m) => m,
        Err(e) => {
            for line in e.lines() {
                eprintln!("error: {line}");
            }
            return 2;
        }
    };
    let embed_model = models.embed_model.as_str();
    let embed_base_url = models.embed_base_url.as_deref();
    // The open layers are the install when the recipe pins their manifest
    // (or names no snapshot). The index is rebuilt from them, so no model
    // call is made for any chunk; the embed space is checked before a layer
    // byte is fetched.
    if let Some(prebuilt) = recipe.prebuilt.as_ref() {
        if from.is_some() && prebuilt.manifest_sha256.is_empty() {
            eprintln!("error: --from needs the recipe's [prebuilt] manifest_sha256");
            return 2;
        }
        if !prebuilt.manifest_sha256.is_empty() || prebuilt.hf_filename.is_empty() {
            if until.is_some() {
                eprintln!("error: a layer install is complete; --until does not apply");
                return 2;
            }
            if !only.is_empty() || !only_labels.is_empty() {
                eprintln!(
                    "error: a layer install rebuilds from published layers; --only and --only-label do not apply"
                );
                return 2;
            }
            // A layer install embeds nothing, so the embed server is not
            // called; it is not refused either, because a models file names
            // one for every later search (a layer install from the Hub with
            // the models file `ceek` writes was refused, 2026-12-19).
            let quirks =
                sovereign_contracts::embed_quirks::EmbedQuirks::for_model_stem(embed_model)
                    .map(|(_, q)| q);
            let dimensions = if let Some((_, published)) = &unnamed_space {
                *published
            } else if recipe.index.embedding_dimensions > 0 {
                recipe.index.embedding_dimensions
            } else {
                quirks.as_ref().map_or(0, |q| q.output_dimensions)
            };
            if dimensions == 0 {
                eprintln!(
                    "error: the recipe declares no embedding_dimensions and {embed_model} has no declared space; cannot check the published embed space"
                );
                return 1;
            }
            let source: std::sync::Arc<dyn corpus_engine::install::LayerSource> = match (
                from, shipped,
            ) {
                (Some(dir), _) => {
                    std::sync::Arc::new(corpus_engine::install::LocalLayerSource::new(dir))
                }
                // -- A record that ships already read, 2 of 3: begin. Its
                // layers come from this program; a recipe that names no Hub
                // repo and ships none here has nowhere to install from, and
                // is refused before the Hub is asked for a repo with no name. --
                (None, Some(read)) => std::sync::Arc::new(
                    corpus_engine::install::BundledLayerSource::of(read.layers.to_vec()),
                ),
                (None, None) if prebuilt.hf_repo.trim().is_empty() => {
                    eprintln!(
                        "error: {}'s [prebuilt] names no Hub repo and this program ships no layers \
                         for it; install it from a published folder with --from <repo-dir>",
                        recipe.corpus.id
                    );
                    return 1;
                }
                // -- A record that ships already read, 2 of 3: end --
                (None, None) => std::sync::Arc::new(corpus_engine::install::HfLayerSource::new(
                    &prebuilt.hf_repo,
                    &prebuilt.revision,
                    hf_token(),
                )),
            };
            match corpus_engine::install::install_from_layers(
                corpus_engine::install::InstallOptions {
                    recipe,
                    index_dir: paths::indexes_dir(),
                    source,
                    local_model: embed_model.to_string(),
                    local_dimensions: dimensions,
                    local_quirks: quirks,
                },
            )
            .await
            {
                Ok(report) => {
                    println!(
                        "  installed {} from layers ({} chunks, {} vectors, {} ontology families, {} files)",
                        report.corpus_id,
                        report.chunks,
                        report.vectors,
                        report.ontologies,
                        report.files
                    );
                    println!("  index: {}", report.dest.display());
                    // Where its documents are named from (`layer_paths`): on
                    // this machine, relative, or as an earlier publish left
                    // them. Said, never settled in silence.
                    {
                        use corpus_engine::layer_paths::DocumentPaths;
                        let id = &report.corpus_id;
                        match &report.document_paths {
                            DocumentPaths::Here { root } => println!(
                                "  {id}: its documents are named where they are on this \
                                 machine, under {root}"
                            ),
                            DocumentPaths::Relative { name } => println!(
                                "  {id}: its documents are named relative to the source it was \
                                 read from, written `{name}`: that source is not on this machine"
                            ),
                            DocumentPaths::Absolute { first } => println!(
                                "  {id}: these layers were published in the earlier form: its \
                                 documents are named by the publisher's absolute paths (the \
                                 first: {first}), kept as published"
                            ),
                            DocumentPaths::NotLocal => {}
                        }
                    }
                    // What its answers can say of a question nothing in it
                    // answers (`corpus_engine::read_account`). Seen on
                    // wessex-hoard-read, 2026-12-20: such a question came
                    // back `searched, not found` from the store the reader
                    // built and `not searched` from its layers installed,
                    // which held the claims and not the reader's verdict on
                    // each document.
                    if report.ontologies > 0 {
                        println!(
                            "  {}: {}",
                            report.corpus_id,
                            read_account_line(report.read_account)
                        );
                    }
                    // A declared ontology's typed queries build their coverage
                    // record from the corpus's enrichment config, which a
                    // build's `init` writes and a layer install had not: the
                    // records installed and every typed query was refused,
                    // "no enrichment config" (2026-12-17). The same init a
                    // build runs, with no model call: it reads the installed
                    // documents and the recipe.
                    let id = report.corpus_id.as_str();
                    let declares =
                        match crate::init::ontology_spec_at(&crate::init::recipe_path(id)) {
                            Ok(spec) => spec.is_some(),
                            Err(e) => {
                                eprintln!("error: {e}");
                                return 1;
                            }
                        };
                    if declares && !paths::config_path(id).exists() {
                        let mut init_args: Vec<String> =
                            [id, "--from-corpus", id, "--embed-model", embed_model]
                                .map(str::to_string)
                                .to_vec();
                        if let Some(url) = embed_base_url {
                            init_args.extend(["--embed-base-url".to_string(), url.to_string()]);
                        }
                        let rc = crate::init::cmd_init(&init_args).await;
                        if rc != 0 {
                            eprintln!(
                                "error: init {id} exited {rc}: the records are installed, and typed \
                                 queries are refused until `ceek-enrich init {id} --from-corpus {id}` runs"
                            );
                            return 1;
                        }
                        println!("  {id}: ready for typed queries (init, no model call)");
                    }
                    // The ontology family restores the atlas's atoms, not the
                    // seed table a search by meaning starts from
                    // (`atlas/atoms_ann.lance`). Those vectors are this
                    // machine's embedder's, so they are built here, by the one
                    // writer a build uses, with the same raw embedder: on
                    // sep-all installed from its layers the claims map
                    // refused, "Table 'seeds' was not found" (2026-12-19).
                    let atlas_dir = report.dest.join("atlas");
                    if atlas_dir.join("atoms.json").is_file()
                        && !atlas_dir
                            .join(corpus_engine_atlas_reader::ann_store::ANN_TABLE_DIRNAME)
                            .exists()
                    {
                        // -- A record that ships already read, 3 of 3: begin.
                        // With no embed model named there is none to build
                        // the table with: its absence is said, not an error. --
                        if let Some((model, _)) = &unnamed_space {
                            println!(
                                "  {id}: no seed table: these layers carry none, and building one \
                                 takes the embedding model they were embedded with, {model}, which \
                                 no flag or models file names; the claims map and grounding are \
                                 refused until {} is deleted and installed again with it named",
                                report.dest.display()
                            );
                        } else {
                            match seed_installed_atlas(&atlas_dir, id, embed_model, embed_base_url)
                                .await
                            {
                                Ok(line) => println!("  {id}: {line}"),
                                Err(e) => {
                                    eprintln!(
                                        "error: the atlas's seed table: {e}; the records are installed, \
                                         and a search by meaning (the claims map, grounding) is refused; \
                                         with the embed server up, delete {} and install again",
                                        report.dest.display()
                                    );
                                    return 1;
                                }
                            }
                        }
                    }
                    if let (Some(read), Some(view)) = (shipped, &shipped_view) {
                        for line in
                            shipped_read_lines(read, view, unnamed_space.as_ref(), &program::name())
                        {
                            println!("  {id}: {line}");
                        }
                    }
                    // -- A record that ships already read, 3 of 3: end --
                    return 0;
                }
                Err(e) => {
                    eprintln!("error: {e}");
                    return 1;
                }
            }
        }
    }
    if from.is_some() {
        eprintln!("error: --from needs a recipe with a [prebuilt] manifest");
        return 2;
    }
    let filter = if only.is_empty() && only_labels.is_empty() {
        None
    } else {
        let label_column = if only_labels.is_empty() {
            None
        } else {
            match &recipe.extract {
                corpus_engine::recipe::ExtractorConfig::Parquet { label_column, .. } => {
                    match label_column {
                        Some(column) => Some(column.clone()),
                        None => {
                            eprintln!(
                                "error: --only-label needs a parquet extractor with `label_column`"
                            );
                            return 2;
                        }
                    }
                }
                _ => {
                    eprintln!("error: --only-label needs a parquet extractor with `label_column`");
                    return 2;
                }
            }
        };
        Some(corpus_engine::DocumentScope {
            ids: only,
            labels: only_labels,
            label_column,
        })
    };
    let id = registered.id.as_str();
    // A reading install resumes: an index this recipe already built is kept
    // (building again would append a second documents layer).
    let built = if reads {
        let sha = match std::fs::read_to_string(&registered.registered_at) {
            Ok(text) => corpus_index::corpus::recipe_sha256(&text),
            Err(e) => {
                eprintln!("error: {}: {e}", registered.registered_at.display());
                return 1;
            }
        };
        match full_install::index_built_from(id, &sha) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("error: {e}");
                return 1;
            }
        }
    } else {
        false
    };
    let enriched = recipe.enrichment.as_ref().is_some_and(|e| e.enabled);
    if built {
        println!("  {id}: index already built from this recipe");
    } else {
        if !reads && !index_only && enriched && until.is_none() {
            println!(
                "  {id}: the document reader does not read this recipe, so the install ends at the \
                 index; `init`, `extract` and `resolve` read it, and its answers will carry no token"
            );
        }
        let rc = build_into(
            recipe,
            id,
            &paths::indexes_dir(),
            embed_model,
            embed_base_url,
            until,
            filter.as_ref(),
        )
        .await;
        if rc != 0 || !reads {
            return rc;
        }
    }
    match full_install::read_into_graph(id, &models).await {
        // The graph steps resolve without the kept re-run; it runs once here.
        Ok(()) => i32::from(!kept::after_with(id, "install", &kept::Graph::Read)),
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

/// Ingest `recipe` (its parameters resolved) into `index_dir`, embedding
/// through the model service. `install` builds into the data root's
/// indexes; `refresh` into a staging directory it then swaps in.
/// The engine over `index_dir` that embeds as an ingest does: document-side,
/// the raw `/v1/embeddings` call under the model the stamp names. The chat
/// model is never asked.
fn embedding_engine(
    index_dir: &Path,
    embed_model: &str,
    embed_base_url: Option<&str>,
) -> Result<CorpusEngine, String> {
    let base =
        sovereign_contracts::setup_config::client_daemon_base().map_err(|e| e.to_string())?;
    let embed_base = embed_base_url.unwrap_or(&base);
    let (embed, batch_embed): (EmbedFn, BatchEmbedFn) =
        match DaemonInferenceClient::new(&base, "unused", embed_model) {
            Ok(client) => {
                let client = client.with_embed_base_url(embed_base);
                let (embed, batch, _chat) = client.into_closures_with_batch();
                (embed, batch)
            }
            Err(e) => return Err(format!("building the embed client for {embed_base}: {e}")),
        };
    let engine = CorpusEngine::new(paths::recipes_dir(), index_dir.to_path_buf(), embed)
        .with_embedding_model(embed_model)
        .with_batch_embed_fn(batch_embed);
    pdf::register(&engine);
    media::register(&engine);
    Ok(engine)
}

/// The Hugging Face token for a private repo, where Hugging Face's own tools
/// look: `HF_TOKEN`, else the file `HF_TOKEN_PATH` names, else
/// `$HF_HOME/token`, else `~/.cache/huggingface/token` (what `hf auth login`
/// writes). `None` reads a public repo. Never printed.
fn hf_token() -> Option<String> {
    if let Some(t) = std::env::var("HF_TOKEN")
        .ok()
        .filter(|t| !t.trim().is_empty())
    {
        return Some(t.trim().to_string());
    }
    let file = std::env::var_os("HF_TOKEN_PATH")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HF_HOME").map(|h| std::path::PathBuf::from(h).join("token")))
        .or_else(|| {
            std::env::var_os("HOME").map(|h| {
                std::path::PathBuf::from(h)
                    .join(".cache")
                    .join("huggingface")
                    .join("token")
            })
        })?;
    std::fs::read_to_string(file)
        .ok()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
}

/// What a layer install says of the reader's account its layers carried
/// or did not, as (documents, documents a reader judged).
fn read_account_line(account: Option<(usize, usize)>) -> String {
    match account {
        Some((documents, judged)) => format!(
            "its layers carry the reader's account of each document ({documents} document(s), \
             a reader judged {judged}), so a question nothing in it answers comes back \
             `searched, not found` where the record it was published from says so"
        ),
        None => format!(
            "not possible from these layers: the answer `searched, not found`. They carry no \
             reader's account of each document ({}/{}), so a question no claim answers comes \
             back `not searched`",
            corpus_engine::read_account::ACCOUNT_DIR,
            corpus_engine::read_account::ACCOUNT_FILE
        ),
    }
}

/// A published folder's `recipe.toml` and card, with the source's root
/// written as the layers write it (`corpus_engine::layer_paths`). The two
/// are outside the manifest, and the engine writes them as the publisher's
/// recipe has them, its source path included (wessex-hoard-read's published
/// recipe read `path = "/private/tmp/ceek-sample/..."`, 2026-12-20).
fn publish_recipe_and_card_from_root(
    dest: &std::path::Path,
    roots: &[String],
    root_name: &str,
) -> Result<(), String> {
    use corpus_engine::layer_paths::{Rewrite, rewrite_file};
    let from_root = Rewrite {
        from: roots,
        to: root_name,
        bounded: true,
        refuse: None,
    };
    let card = dest.join("README.md");
    if card.is_file() {
        rewrite_file(&card, &from_root).map_err(|e| format!("README.md: {e}"))?;
    }
    let recipe = dest.join("recipe.toml");
    if !recipe.is_file() {
        return Ok(());
    }
    let changed = rewrite_file(&recipe, &from_root).map_err(|e| format!("recipe.toml: {e}"))?;
    // The card and the manifest give the sha256 of the recipe the record was
    // built from, which the file beside them no longer is.
    if changed > 0 && card.is_file() {
        let note = format!(
            "\n`recipe.toml` here has its source path written from the source's root, \
             `{root_name}`. The recipe sha256 this card and the manifest give is of the \
             recipe the record was built from, with the path as it was on that machine.\n"
        );
        let mut text = std::fs::read_to_string(&card).map_err(|e| format!("README.md: {e}"))?;
        text.push_str(&note);
        std::fs::write(&card, text).map_err(|e| format!("README.md: {e}"))?;
    }
    Ok(())
}

/// The embed space a shipped record's own manifest names: the model and its
/// dimensions. An install with no embed model named stamps the record with
/// it, since those are the vectors the layers hold.
fn shipped_embed_space(
    read: &corpus_engine::recipe_source::ShippedRead,
) -> Result<(String, usize), String> {
    let manifest = read
        .layers
        .iter()
        .find(|(path, _)| *path == "cec-manifest.json")
        .ok_or_else(|| format!("this program ships no cec-manifest.json for {}", read.id))?;
    let manifest: serde_json::Value = serde_json::from_slice(manifest.1)
        .map_err(|e| format!("{}'s shipped cec-manifest.json: {e}", read.id))?;
    let space = &manifest["embed_space"];
    match (space["model"].as_str(), space["dimensions"].as_u64()) {
        (Some(model), Some(dimensions)) if dimensions > 0 => {
            Ok((model.to_string(), dimensions as usize))
        }
        _ => Err(format!(
            "{}'s shipped cec-manifest.json names no embed space",
            read.id
        )),
    }
}

/// What an install of a record that ships already read says once the record
/// is in place: who read it, and each thing this machine cannot do with it
/// yet, with what to write to get it. Nothing here is skipped in silence
/// (AGENTS rule 4): a model this machine does not name is named.
fn shipped_read_lines(
    read: &corpus_engine::recipe_source::ShippedRead,
    view: &full_install::ModelsView,
    unnamed_space: Option<&(String, usize)>,
    program: &str,
) -> Vec<String> {
    let file = view.path.as_ref().map_or_else(
        || "a models file (--models <file>)".to_string(),
        |p| p.display().to_string(),
    );
    let mut lines = vec![format!(
        "read by {} on {}, not by a model of yours, and embedded by {}; its layers came from \
         inside this program",
        read.reader, read.read_on, read.embedder
    )];
    if let Some((model, dimensions)) = unnamed_space {
        lines.push(format!(
            "no embed model is named (--embed-model, or [embed] in {file}), so the layers' embed \
             space, {model} at {dimensions} dimensions, was not checked against a model of yours"
        ));
        // Where each is read, so the line says no more than the code does:
        // `research` embeds at [embed]'s base_url unless [research] names
        // its own (full_install.rs, `models_view_as`); the door reads a name
        // by meaning only when started with its two embed flags (mcp.rs).
        lines.push(format!(
            "not possible yet: search by meaning, which embeds a question's words with the model \
             the record was embedded with. `{program} research` embeds at [embed]'s base_url; \
             the door reads a name no record carries when started as `{program} mcp \
             --embed-model {model} --embed-base-url <url>`. In {file}:\n      [embed]\n      \
             model = \"{model}\"\n      base_url = \"<the server that serves it>\""
        ));
    }
    if view.query.0.is_none() || view.query.1.is_none() {
        lines.push(format!(
            "not possible yet: a question in plain words, which a model turns into a typed query. \
             To get it, write in {file}:\n      [query]\n      model = \"<your chat model>\"\n      \
             base_url = \"<its server>\""
        ));
    }
    lines.push(format!(
        "it answers a typed query now, with no model: {}\n      {program} ask {} --query '{}'",
        read.question, read.id, read.typed_query
    ));
    lines
}

/// Build an installed atlas's seed table (`atlas/atoms_ann.lance`) through
/// the one writer (`context_loader::backfill_ann`) with the raw embedder a
/// build's resolve step hands it, so the table and the build's share a space.
async fn seed_installed_atlas(
    atlas_dir: &Path,
    corpus_id: &str,
    embed_model: &str,
    embed_base_url: Option<&str>,
) -> Result<String, String> {
    use corpus_engine::enrichment::atlas::context_loader::{BackfillOutcome, backfill_ann};
    let base =
        sovereign_contracts::setup_config::client_daemon_base().map_err(|e| e.to_string())?;
    let embed_base = embed_base_url.unwrap_or(&base);
    let client = DaemonInferenceClient::new(&base, "unused", embed_model)
        .map_err(|e| format!("building the embed client for {embed_base}: {e}"))?
        .with_embed_base_url(embed_base);
    let (embed, _chat) = client.into_closures();
    match backfill_ann(&embed, atlas_dir, corpus_id, &AtlasContextFilter::default()).await? {
        BackfillOutcome::Built(stats) => Ok(format!(
            "seed table built ({} of {} atoms embedded by {embed_model})",
            stats.resolved, stats.total
        )),
        BackfillOutcome::NoSeedableAtoms {
            min_description_chars,
        } => Ok(format!(
            "no atom passes the seed filter (descriptions of {min_description_chars}+ characters); no seed table"
        )),
    }
}

async fn build_into(
    recipe: corpus_engine::Recipe,
    id: &str,
    index_dir: &Path,
    embed_model: &str,
    embed_base_url: Option<&str>,
    until: Option<corpus_engine::BuildUntil>,
    filter: Option<&corpus_engine::DocumentScope>,
) -> i32 {
    // Capture the registered recipe before ingest. If it is edited while a
    // build runs, the resulting stamp still names the bytes the run began
    // with and a later two-corpus query refuses the mismatch.
    let registered_path = paths::recipes_dir().join(id).join("recipe.toml");
    let registered_text = match std::fs::read_to_string(&registered_path) {
        Ok(text) => text,
        Err(e) => {
            eprintln!(
                "error: registered recipe {}: {e}",
                registered_path.display()
            );
            return 1;
        }
    };
    let registered_sha = corpus_index::corpus::recipe_sha256(&registered_text);
    let engine = match embedding_engine(index_dir, embed_model, embed_base_url) {
        Ok(engine) => engine,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    // Refuse what the ingest would refuse before the embedder or the source
    // is touched: the same check `validate` makes.
    let refused = engine.refusals(&recipe);
    if !refused.is_empty() {
        for r in &refused {
            eprintln!("error: {}", scrub(r));
        }
        return 1;
    }
    let built = engine
        .ingest_until_filtered(&CorpusSpec::Inline(Box::new(recipe)), None, until, filter)
        .await;
    match built {
        Ok(result) => {
            let Some(corpus) = corpus_index::corpus::Corpus::named(index_dir, id) else {
                eprintln!("error: `{id}` is not a corpus id for recipe stamping");
                return 1;
            };
            // `ingest_until_filtered` may leave the successful install in a
            // local partition. Stamp those bytes, not an absent canonical
            // directory or an older canonical version.
            let partition = corpus.partition("local");
            let stamp_dir = if partition.is_dir() {
                partition
            } else {
                corpus.root()
            };
            if let Err(e) = corpus_index::corpus::Corpus::stamp_recipe_sha256_in(
                &stamp_dir,
                &registered_sha.to_string(),
            ) {
                eprintln!(
                    "error: stamping built corpus recipe {} into {}: {e}",
                    registered_path.display(),
                    stamp_dir.display()
                );
                return 1;
            }
            // Ready and failed told apart: a read error had been counted as
            // "1 documents" (recipe hardening, 2026-11-07).
            let failed = result
                .documents
                .iter()
                .filter(|d| {
                    matches!(
                        d.state,
                        corpus_index::ingest_port::daemon::DocumentState::Failed { .. }
                    )
                })
                .count() as u64;
            let ready = result.documents.len() as u64 - failed + result.documents_unlisted;
            match until {
                Some(until) => println!(
                    "  built {id} (stopped after the {} layer; {ready} documents, {failed} failed, {} skipped; partition left for a later build)",
                    until.as_str(),
                    result.docs_skipped
                ),
                // One line a person reads. This printed the whole result
                // with `{:?}`, every document's outcome included: 240 KB on
                // one line for a record of 1,641 documents (2026-12-20).
                None => println!(
                    "  installed {id}: {ready} documents, {failed} failed, {} skipped; {} chunks in {}s",
                    result.docs_skipped, result.chunks_created, result.duration_secs
                ),
            }
            if until.is_none() {
                match corpus_index::footprint::Footprint::measure(&index_dir.join(id)).await {
                    Ok(footprint) => print!("{}", footprint.render()),
                    Err(e) => eprintln!("  footprint: could not measure: {e}"),
                }
            }
            0
        }
        Err(e) => {
            eprintln!("error: ingesting {id}: {}", scrub(&e.to_string()));
            1
        }
    }
}

/// `refresh <corpus | recipe.toml>` (operator Addition, 2026-11-13): pull a
/// recipe's source again and replace its corpus with what the source holds
/// now. A recipe path registers that recipe first, as `install` does; a
/// corpus id rebuilds from the recipe already registered.
///
/// Why not `install` again: an installed corpus resumes its fetch journal,
/// so the pages it fetched are not asked again, and the build appends a
/// second documents layer — reproduced 2026-11-13 on sf-lobbying, whose
/// records went from 7,728 rows to 15,456 with no new fetch. `refresh`
/// builds into a fresh staging index dir (`<indexes>/_refresh/<id>`, on the
/// same filesystem so the swap is a rename) and swaps it in only when that
/// build succeeds; a failed build leaves the live corpus as it was.
async fn refresh(args: &[String]) -> i32 {
    const USAGE_REFRESH: &str = "usage: ceek-enrich refresh <corpus | recipe.toml> [--embed-model <stem>] [--embed-base-url <url>] [--reader-model <id> --reader-base-url <url>] [--models <file>] [--until documents] [--param k=v]... [--param-env k=VAR]...";
    let mut target: Option<&str> = None;
    let mut given = full_install::Given::default();
    let mut until: Option<corpus_engine::BuildUntil> = None;
    let mut params = Params::default();
    let mut i = 0;
    while i < args.len() {
        match params.take(args, i) {
            Some(Ok(())) => {
                i += 2;
                continue;
            }
            Some(Err(usage)) => {
                eprintln!("error: {usage}");
                return 2;
            }
            None => {}
        }
        match given.take(args, i) {
            Some(Ok(())) => {
                i += 2;
                continue;
            }
            Some(Err(e)) => {
                eprintln!("error: {e}\n{USAGE_REFRESH}");
                return 2;
            }
            None => {}
        }
        let value = args.get(i + 1).map(String::as_str);
        match (args[i].as_str(), value) {
            ("--until", Some(v)) => match corpus_engine::BuildUntil::parse(v) {
                Some(u) => until = Some(u),
                None => {
                    eprintln!("error: --until {v}: expected documents, chunks or embeddings");
                    return 2;
                }
            },
            (other, _) if target.is_none() && !other.starts_with('-') => {
                target = Some(other);
                i += 1;
                continue;
            }
            (other, _) => {
                eprintln!("error: unexpected argument `{other}`\n{USAGE_REFRESH}");
                return 2;
            }
        }
        i += 2;
    }
    let Some(target) = target else {
        eprintln!("{USAGE_REFRESH}");
        return 2;
    };
    // The embedder from its flag or the models file; the reader, for the
    // graph steps after the swap, is asked for only then.
    let models = match full_install::resolve_models(&given, false) {
        Ok(m) => m,
        Err(e) => {
            for line in e.lines() {
                eprintln!("error: {line}");
            }
            return 2;
        }
    };
    let (embed_model, embed_base_url) = (
        models.embed_model.as_str(),
        models.embed_base_url.as_deref(),
    );
    // A path registers the recipe (an edited recipe takes effect); an id
    // reads the one registered. Neither is guessed from the other.
    let registered_at = if Path::new(target).is_file() {
        match corpus_engine::recipe_install::register(Path::new(target), &paths::recipes_dir()) {
            Ok(r) => r.registered_at,
            Err(e) => {
                eprintln!("error: {e}");
                return 1;
            }
        }
    } else {
        let at = paths::recipes_dir().join(target).join("recipe.toml");
        if !at.is_file() {
            eprintln!(
                "error: no recipe registered for `{target}` at {}; `ceek-enrich refresh <recipe.toml>` or `install` registers one",
                at.display()
            );
            return 1;
        }
        at
    };
    let recipe = match corpus_engine::Recipe::from_file(&registered_at) {
        Ok(r) => r,
        Err(e) => {
            eprintln!(
                "error: recipe {} does not load: {e}",
                registered_at.display()
            );
            return 1;
        }
    };
    let recipe = match params.resolve(recipe) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    let id = recipe.corpus.id.clone();
    if corpus_index::corpus::Corpus::named(paths::indexes_dir(), &id).is_none() {
        eprintln!("error: `{id}` is not a corpus id");
        return 2;
    }
    if recipe
        .prebuilt
        .as_ref()
        .is_some_and(|p| !p.manifest_sha256.is_empty() || p.hf_filename.is_empty())
    {
        eprintln!(
            "error: {id} installs from published layers, which change only with the recipe's pin; `rebuild` or `install` it, refresh pulls a source"
        );
        return 2;
    }
    let indexes = paths::indexes_dir();
    let staging = indexes.join(REFRESH_DIR).join(&id);
    if staging.exists() {
        // A refresh that did not finish; nothing live points into it.
        if let Err(e) = std::fs::remove_dir_all(&staging) {
            eprintln!(
                "error: clearing the unfinished refresh at {}: {e}",
                staging.display()
            );
            return 1;
        }
    }
    if let Err(e) = std::fs::create_dir_all(&staging) {
        eprintln!("error: creating {}: {e}", staging.display());
        return 1;
    }
    // Which windows the graph was read from, before the documents change.
    if let Err(e) = full_install::note_read_windows(&id).await {
        eprintln!("error: recording the windows {id}'s graph was read from: {e}");
        return 1;
    }
    let code = build_into(
        recipe,
        &id,
        &staging,
        embed_model,
        embed_base_url,
        until,
        None,
    )
    .await;
    if code != 0 {
        let _ = std::fs::remove_dir_all(&staging);
        eprintln!("  refresh: the build failed; {id} is as it was");
        return code;
    }
    // The texts this pull no longer holds go into the new build's revisions,
    // so a citation to one still opens by its name after the swap
    // (demo/revisions.sh). Only the canonical directory carries a documents
    // layer to keep; a failure here leaves the live corpus as it was.
    let (old_root, new_root) = (indexes.join(&id), staging.join(&id));
    if old_root.is_dir() && new_root.is_dir() {
        match corpus_index::index::retain_revisions(&old_root, &new_root) {
            Ok(0) => {}
            Ok(n) => {
                println!("  refresh: {n} prior revision(s) kept, readable by their text names")
            }
            Err(e) => {
                let _ = std::fs::remove_dir_all(&staging);
                eprintln!("error: keeping {id}'s prior revisions: {e}; {id} is as it was");
                return 1;
            }
        }
        if let Err(e) = export_departing(&id, &old_root, &staging, "refresh").await {
            let _ = std::fs::remove_dir_all(&staging);
            eprintln!("error: {e}; {id} is as it was");
            return 1;
        }
        // The ontology families exported over the departing documents are
        // archived under their snapshot, unchanged (option (A), 2026-11-22;
        // demo/findings.sh); one never bound to that snapshot is named and
        // not archived.
        match corpus_index::index::history::archive_families(&old_root, &new_root) {
            Ok(report) => {
                for a in &report.archived {
                    println!(
                        "  refresh: ontology/{} archived under source snapshot {} (archive {})",
                        a.family, a.snapshot, a.archive
                    );
                    // The vocabulary the records were resolved under goes with
                    // them: the refresh drops the atlas that holds it, and a
                    // query as of the snapshot reads it (ontology_query).
                    let from = old_root.join("atlas").join("ontology.json");
                    let to = corpus_index::index::history::snapshots_dir(&new_root)
                        .join(&a.snapshot)
                        .join(&a.archive)
                        .join(ARCHIVED_VOCABULARY);
                    if a.family == "atlas" && from.is_file() && !to.exists() {
                        if let Err(e) = std::fs::copy(&from, &to) {
                            let _ = std::fs::remove_dir_all(&staging);
                            eprintln!(
                                "error: keeping {id}'s vocabulary with its archive: {e}; {id} is as it was"
                            );
                            return 1;
                        }
                    }
                }
                if !report.carried.is_empty() {
                    println!(
                        "  refresh: {} earlier archive(s) carried",
                        report.carried.len()
                    );
                }
                for c in &report.carried {
                    let at = |root: &Path| {
                        corpus_index::index::history::snapshots_dir(root)
                            .join(&c.snapshot)
                            .join(&c.archive)
                            .join(ARCHIVED_VOCABULARY)
                    };
                    let (from, to) = (at(&old_root), at(&new_root));
                    if from.is_file() && !to.exists() {
                        if let Err(e) = std::fs::copy(&from, &to) {
                            let _ = std::fs::remove_dir_all(&staging);
                            eprintln!(
                                "error: carrying {id}'s archived vocabulary: {e}; {id} is as it was"
                            );
                            return 1;
                        }
                    }
                }
                for (name, why) in &report.not_archived {
                    println!("  refresh: ontology/{name} not archived: {why}");
                }
                // The order of states, for a claim's first and last snapshot.
                if let Err(e) = corpus_index::index::history::carry_snapshot_order(
                    &old_root,
                    &new_root,
                    report.departing.as_deref(),
                ) {
                    let _ = std::fs::remove_dir_all(&staging);
                    eprintln!("error: keeping {id}'s snapshot order: {e}; {id} is as it was");
                    return 1;
                }
            }
            Err(e) => {
                let _ = std::fs::remove_dir_all(&staging);
                eprintln!("error: archiving {id}'s ontology families: {e}; {id} is as it was");
                return 1;
            }
        }
    }
    match swap_in(&staging, &indexes, &id) {
        Ok(moved) => {
            let _ = std::fs::remove_dir_all(&staging);
            // `_refresh` itself only when no other refresh is staged there.
            let _ = std::fs::remove_dir(indexes.join(REFRESH_DIR));
            println!("  refreshed {id}: {}", moved.join(", "));
            match crate::init::rewrite_window_manifest(&id).await {
                Ok(w) => {
                    println!("{}", crate::init::windows_line("refresh", &id, &w));
                    crate::receipts::report_flagged(&id, "refresh");
                    // The graph is read again, then the kept questions over it.
                    let (graph, ran) = if until.is_some() {
                        (kept::Graph::of(&id, "refresh"), true)
                    } else {
                        full_install::after_documents_changed(&id, &given, "refresh").await
                    };
                    i32::from(!(kept::after_with(&id, "refresh", &graph) && ran))
                }
                Err(e) => {
                    eprintln!(
                        "error: {id} is refreshed, but its read windows were not written again: {e}"
                    );
                    1
                }
            }
        }
        Err(e) => {
            eprintln!("error: swapping the refreshed {id} in: {e}");
            1
        }
    }
}

/// Where `refresh` stages its builds, under the indexes dir.
const REFRESH_DIR: &str = "_refresh";

/// The corpus's own entries in an indexes dir: its canonical dir, its
/// partitions and its fetch journal (`_downloads/<id>`), as paths relative
/// to that dir.
fn corpus_entries(indexes: &Path, id: &str) -> std::io::Result<Vec<std::path::PathBuf>> {
    let partition = format!("{id}-partition-");
    let mut out = Vec::new();
    if indexes.is_dir() {
        for entry in std::fs::read_dir(indexes)? {
            let name = entry?.file_name();
            let name = name.to_string_lossy();
            if name == id || name.starts_with(&partition) {
                out.push(std::path::PathBuf::from(name.as_ref()));
            }
        }
    }
    let journal = Path::new("_downloads").join(id);
    if indexes.join(&journal).exists() {
        out.push(journal);
    }
    out.sort();
    Ok(out)
}

/// Move the build in `staging` over the live corpus in `indexes`: every live
/// entry of the corpus is moved aside to `staging/_replaced`, the staged
/// ones are renamed into place, and only then is the old deleted. A live
/// entry the new build did not write (a partition from another build mode)
/// goes too, so nothing of the old pull is read beside the new. If a rename
/// into place fails, what was moved aside is moved back.
fn swap_in(staging: &Path, indexes: &Path, id: &str) -> std::io::Result<Vec<String>> {
    let new = corpus_entries(staging, id)?;
    if new.is_empty() {
        return Err(std::io::Error::other(format!(
            "the build wrote nothing for {id} under {}",
            staging.display()
        )));
    }
    let old = corpus_entries(indexes, id)?;
    let aside = staging.join("_replaced");
    let mut moved_aside = Vec::new();
    for rel in &old {
        let to = aside.join(rel);
        std::fs::create_dir_all(to.parent().unwrap_or(&aside))?;
        std::fs::rename(indexes.join(rel), &to)?;
        moved_aside.push(rel.clone());
    }
    let mut placed = Vec::new();
    for rel in &new {
        let to = indexes.join(rel);
        let result = to
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::rename(staging.join(rel), &to));
        if let Err(e) = result {
            for p in &placed {
                let _ = std::fs::remove_dir_all(indexes.join(p));
            }
            for rel in &moved_aside {
                let _ = std::fs::rename(aside.join(rel), indexes.join(rel));
            }
            return Err(e);
        }
        placed.push(rel.clone());
    }
    std::fs::remove_dir_all(&aside).or_else(|e| match e.kind() {
        std::io::ErrorKind::NotFound => Ok(()),
        _ => Err(e),
    })?;
    Ok(new.iter().map(|p| p.display().to_string()).collect())
}

/// `rebuild <corpus>` — delete the corpus's index and rebuild it from its
/// open layers (the unit 10 function, in place).
async fn rebuild(args: &[String]) -> i32 {
    let [corpus] = args else {
        eprintln!("usage: ceek-enrich rebuild <corpus>");
        return 2;
    };
    let Some(corpus) = corpus_index::corpus::Corpus::named(paths::indexes_dir(), corpus) else {
        eprintln!("error: `{corpus}` is not a corpus id");
        return 2;
    };
    let root = corpus.root();
    if !root.is_dir() {
        eprintln!("error: no corpus at {}", root.display());
        return 1;
    }
    match corpus_engine::rebuild::rebuild_in_place(&root).await {
        Ok(report) => {
            println!(
                "  rebuilt {} from its layers ({} chunks, {} vectors, {} text bytes)",
                report.corpus_id, report.chunks, report.vectors, report.text_bytes
            );
            println!("  index: {}", report.dest.display());
            0
        }
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

/// `publish <corpus> --out <dir> [--grant <class>] [--hf-repo <id>]` — the
/// documents layer, card, recipe and manifest (docs/OPEN_LAYERS.md §9). The
/// Hub upload and the chunks/embeddings layers are unit 12; with an hf-repo
/// and no `--out` the repo is staged under `<data root>/published/<corpus>`.
async fn publish(args: &[String]) -> i32 {
    let mut corpus: Option<&str> = None;
    let mut out: Option<&str> = None;
    let mut hf_repo: Option<String> = None;
    let mut grant = kernel_types::Custody::PublicWeb;
    let mut upload = false;
    let mut delete = false;
    let mut snapshot = true;
    let mut revision = "main".to_string();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out" => {
                let Some(dir) = args.get(i + 1) else {
                    eprintln!(
                        "usage: ceek-enrich publish <corpus> --out <dir> [--grant <class>] [--hf-repo <id>]"
                    );
                    return 2;
                };
                out = Some(dir);
                i += 2;
            }
            "--hf-repo" => {
                let Some(repo) = args.get(i + 1) else {
                    eprintln!("usage: ceek-enrich publish <corpus> --out <dir> [--hf-repo <id>]");
                    return 2;
                };
                hf_repo = Some(repo.clone());
                i += 2;
            }
            "--upload" => {
                upload = true;
                i += 1;
            }
            "--delete" => {
                delete = true;
                i += 1;
            }
            "--no-snapshot" => {
                snapshot = false;
                i += 1;
            }
            "--revision" => {
                let Some(rev) = args.get(i + 1) else {
                    eprintln!("usage: ceek-enrich publish <corpus> --revision <rev>");
                    return 2;
                };
                revision = rev.clone();
                i += 2;
            }
            "--grant" => {
                let Some(class) = args.get(i + 1) else {
                    eprintln!("usage: ceek-enrich publish <corpus> --out <dir> [--grant <class>]");
                    return 2;
                };
                let Some(parsed) = kernel_types::Custody::parse_wire(class) else {
                    eprintln!("error: --grant {class}: expected public-web, peer or personal");
                    return 2;
                };
                if parsed == kernel_types::Custody::Unknown {
                    eprintln!("error: --grant unknown releases nothing");
                    return 2;
                }
                grant = parsed;
                i += 2;
            }
            other if corpus.is_none() => {
                corpus = Some(other);
                i += 1;
            }
            other if hf_repo.is_none() => {
                hf_repo = Some(other.to_string());
                i += 1;
            }
            other => {
                eprintln!("error: unexpected argument `{other}`");
                return 2;
            }
        }
    }
    let Some(corpus) = corpus else {
        eprintln!(
            "usage: ceek-enrich publish <corpus> --out <dir> [--grant <class>] [--hf-repo <id>]"
        );
        return 2;
    };
    let Some(corpus) = corpus_index::corpus::Corpus::named(paths::indexes_dir(), corpus) else {
        eprintln!("error: `{corpus}` is not a corpus id");
        return 2;
    };
    let root = corpus.root();
    if !root.is_dir() {
        eprintln!("error: no corpus at {}", root.display());
        return 1;
    }
    let recipe_path =
        corpus_engine::recipe_install::recipe_path_in(&paths::recipes_dir(), corpus.id().as_str());
    if !recipe_path.is_file() {
        eprintln!(
            "error: publish refused: no local recipe at {}; publish needs the recipe the corpus was built from",
            recipe_path.display()
        );
        return 1;
    }
    let dest = match (out, &hf_repo) {
        (Some(dir), _) => std::path::PathBuf::from(dir),
        (None, Some(_)) => paths::data_root()
            .join("published")
            .join(corpus.id().as_str()),
        (None, None) => {
            eprintln!(
                "usage: ceek-enrich publish <corpus> --out <dir> [--grant <class>] [--hf-repo <id>]"
            );
            return 2;
        }
    };
    if delete && !upload {
        eprintln!("error: --delete needs --upload and a verified upload");
        return 2;
    }
    let enrichment_dir = paths::data_root()
        .join("enrichment")
        .join(corpus.id().as_str());
    // The source's folder, for the two files of the published folder the
    // engine writes as they are (below).
    let source_roots = corpus_engine::Recipe::from_file(&recipe_path)
        .map(|r| corpus_engine::layer_paths::acquire_roots(&r, recipe_path.parent()))
        .unwrap_or_default();
    let options = corpus_engine::publish::PublishOptions {
        corpus_root: root.clone(),
        recipe_path,
        dest: dest.clone(),
        grant,
        hf_repo: hf_repo.clone(),
        enrichment_dir: enrichment_dir.is_dir().then_some(enrichment_dir),
        snapshot,
    };
    match corpus_engine::publish::publish_corpus(options).await {
        Ok(report) => {
            let layer_rows = |layer: &str| {
                report
                    .files
                    .iter()
                    .filter(|f| f.layer == layer)
                    .map(|f| f.rows)
                    .sum::<u64>()
            };
            println!(
                "  published {} -> {} ({} documents, {} chunks, {} vectors, {} files, {} bytes)",
                report.corpus_id,
                report.dest.display(),
                layer_rows("documents"),
                layer_rows("chunks"),
                layer_rows("embeddings"),
                report.files.len(),
                report.published_bytes
            );
            let ontology_rows = layer_rows("ontology");
            if ontology_rows > 0 {
                let families = report
                    .files
                    .iter()
                    .filter(|f| f.layer == "ontology")
                    .filter_map(|f| f.ontology.as_deref())
                    .collect::<std::collections::BTreeSet<_>>()
                    .len();
                println!(
                    "  ontology: {ontology_rows} records in {families} family(ies), {} bytes",
                    report.ontology_bytes
                );
            }
            match report.published_footprint {
                Some(f) => println!(
                    "  text bytes: {}; published corpus footprint: {f:.3}x",
                    report.text_bytes
                ),
                None => println!(
                    "  text bytes: {}; published corpus footprint: could not judge",
                    report.text_bytes
                ),
            }
            if report.ontology_bytes > 0 {
                let ratio = (report.text_bytes > 0)
                    .then(|| report.ontology_bytes as f64 / report.text_bytes as f64);
                match ratio {
                    Some(f) => println!(
                        "  ontology footprint: {f:.3}x (reported separately, outside the corpus footprint)"
                    ),
                    None => println!("  ontology footprint: could not judge (no text bytes)"),
                }
            }
            println!("  card: {}/README.md", report.dest.display());
            println!("  manifest: {}/cec-manifest.json", report.dest.display());
            if let Some(name) = &report.source_root_name {
                println!(
                    "  documents: named from the source's root, written `{name}`, in {} \
                     cell(s) and file(s); no layer carries their path on this machine",
                    report.source_root_cells
                );
                if let Err(e) = publish_recipe_and_card_from_root(&report.dest, &source_roots, name)
                {
                    eprintln!("error: {e}");
                    return 1;
                }
                if report.snapshot.is_some() {
                    println!(
                        "  warning: the snapshot archive is the index as it was built, and names \
                         the documents by their paths on this machine; publish with \
                         --no-snapshot to leave it out"
                    );
                }
            }
            if let Some(snapshot) = &report.snapshot {
                println!(
                    "  snapshot: {}/{} ({} bytes)",
                    report.dest.display(),
                    snapshot.file,
                    snapshot.bytes
                );
            }
            if report.custody_grant != kernel_types::Custody::PublicWeb {
                println!("  custody grant: {}", report.custody_grant.as_str());
            }
            let repo = hf_repo.as_deref().unwrap_or("<hf-repo>");
            println!();
            print!(
                "{}",
                corpus_engine::publish::prebuilt_block(&report, repo, &revision)
            );
            if upload {
                let Some(repo) = hf_repo.as_deref() else {
                    eprintln!("error: --upload needs --hf-repo");
                    return 2;
                };
                println!("  uploading {} to {repo} ...", report.dest.display());
                let status = std::process::Command::new("hf")
                    .args([
                        "upload",
                        repo,
                        report.dest.to_str().unwrap_or_default(),
                        "--repo-type=dataset",
                        "--revision",
                        &revision,
                    ])
                    .status();
                match status {
                    Ok(status) if status.success() => {}
                    Ok(status) => {
                        eprintln!("error: hf upload exited {status}");
                        return 1;
                    }
                    Err(e) => {
                        eprintln!("error: running `hf upload`: {e}");
                        return 1;
                    }
                }
                let source =
                    corpus_engine::install::HfLayerSource::new(repo, revision.clone(), hf_token());
                let manifest =
                    match corpus_engine::install::LayerSource::get(&source, "cec-manifest.json")
                        .await
                    {
                        Ok(bytes) => bytes,
                        Err(e) => {
                            eprintln!("error: verifying the upload: {e}");
                            return 1;
                        }
                    };
                let got = kernel_types::Sha256Hash::of(&manifest).to_hex();
                if got != report.manifest_sha256 {
                    eprintln!(
                        "error: the uploaded manifest hashes to {got}, the local one to {}",
                        report.manifest_sha256
                    );
                    return 1;
                }
                println!("  upload verified: the manifest sha256 reads back");
                if delete {
                    match corpus_engine::publish::delete_local_layers(&root) {
                        Ok(()) => println!("  local chunks and embeddings layers deleted"),
                        Err(e) => {
                            eprintln!("error: deleting the local layers: {e}");
                            return 1;
                        }
                    }
                } else {
                    println!(
                        "  offer: the local chunks and embeddings layers at {} can be deleted with --delete",
                        root.display()
                    );
                }
            } else if out.is_none() {
                println!("  the repo is staged locally; use --upload to publish it");
            }
            0
        }
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

/// `export-layers <corpus> [--documents <jsonl>] [--element f32|f16]
/// [--custody <class>] [--extractor <name>] [--recipe <path>] [--force]` —
/// an index built before the open layers to the layers.
async fn cmd_export_layers(args: &[String]) -> i32 {
    let mut corpus: Option<&str> = None;
    let mut documents: Option<String> = None;
    let mut element = corpus_index::index::VectorElement::F32;
    let mut custody: Option<String> = None;
    let mut extractor: Option<String> = None;
    let mut recipe: Option<String> = None;
    let mut force = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--documents" => {
                let Some(path) = args.get(i + 1) else {
                    eprintln!("usage: ceek-enrich export-layers <corpus> --documents <jsonl>");
                    return 2;
                };
                documents = Some(path.clone());
                i += 2;
            }
            "--element" => {
                let Some(value) = args.get(i + 1) else {
                    eprintln!("usage: ceek-enrich export-layers <corpus> --element f32|f16");
                    return 2;
                };
                element = match value.as_str() {
                    "f32" => corpus_index::index::VectorElement::F32,
                    "f16" => corpus_index::index::VectorElement::F16,
                    other => {
                        eprintln!("error: --element {other}: expected f32 or f16");
                        return 2;
                    }
                };
                i += 2;
            }
            "--custody" => {
                let Some(class) = args.get(i + 1) else {
                    eprintln!("usage: ceek-enrich export-layers <corpus> --custody <class>");
                    return 2;
                };
                let Some(parsed) = kernel_types::Custody::parse_wire(class) else {
                    eprintln!("error: --custody {class}: expected public-web, peer or personal");
                    return 2;
                };
                if parsed == kernel_types::Custody::Unknown {
                    eprintln!("error: --custody unknown releases nothing");
                    return 2;
                }
                custody = Some(parsed.as_str().to_string());
                i += 2;
            }
            "--extractor" => {
                let Some(name) = args.get(i + 1) else {
                    eprintln!("usage: ceek-enrich export-layers <corpus> --extractor <name>");
                    return 2;
                };
                extractor = Some(name.clone());
                i += 2;
            }
            "--recipe" => {
                let Some(path) = args.get(i + 1) else {
                    eprintln!("usage: ceek-enrich export-layers <corpus> --recipe <path>");
                    return 2;
                };
                recipe = Some(path.clone());
                i += 2;
            }
            "--force" => {
                force = true;
                i += 1;
            }
            other if corpus.is_none() => {
                corpus = Some(other);
                i += 1;
            }
            other => {
                eprintln!("error: unexpected argument `{other}`");
                return 2;
            }
        }
    }
    let Some(corpus) = corpus else {
        eprintln!(
            "usage: ceek-enrich export-layers <corpus> [--documents <jsonl>] [--element f32|f16] \
             [--custody <class>] [--extractor <name>] [--recipe <path>] [--force]"
        );
        return 2;
    };
    let Some(corpus) = corpus_index::corpus::Corpus::named(paths::indexes_dir(), corpus) else {
        eprintln!("error: `{corpus}` is not a corpus id");
        return 2;
    };
    let root = corpus.root();
    if !root.is_dir() {
        eprintln!("error: no corpus at {}", root.display());
        return 1;
    }
    let recipe = recipe.map(std::path::PathBuf::from).or_else(|| {
        let path = paths::recipes_dir()
            .join(corpus.id().as_str())
            .join("recipe.toml");
        path.is_file().then_some(path)
    });
    let options = corpus_engine::migrate::ExportLayersOptions {
        corpus_root: root.clone(),
        documents: documents.map(std::path::PathBuf::from),
        element,
        custody,
        extractor,
        recipe,
        force,
    };
    match corpus_engine::migrate::export_layers(options).await {
        Ok(report) => {
            println!(
                "  exported {} documents, {} chunks and {} vectors ({} placed, {} unplaced)",
                report.documents, report.chunks, report.embeddings, report.placed, report.unplaced
            );
            println!(
                "  text bytes: {}; layers: {}/documents, {}/chunks, {}/embeddings",
                report.text_bytes,
                root.display(),
                root.display(),
                root.display()
            );
            0
        }
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

/// Before an update (`refresh` or `update`) replaces corpus `id` at `root`,
/// make its `ontology/atlas` the departing records store, so the update
/// archives it as history even when no one exported it. Why: cityhall's
/// nightly refreshes ran no export, so each night dropped the last night's
/// claims with no archive (promise 2's no-export plant). An existing family
/// counts only when it is bound to the departing snapshot AND its records
/// equal the store's (an export made before a later resolve is not the
/// departing store). Otherwise it is moved into `aside_dir`, out of the way
/// (`ontology export` appends a shard, it does not replace), and the store
/// is exported as `ontology export` would, with that verb's key. On an error
/// the family is put back and the corpus is as it was.
async fn export_departing(
    id: &str,
    root: &Path,
    aside_dir: &Path,
    verb: &str,
) -> Result<(), String> {
    if !root.join("atlas").join("atoms.json").is_file() {
        return Ok(());
    }
    let departing = corpus_index::index::history::source_snapshot(root)
        .map_err(|e| format!("reading {id}'s source snapshot: {e}"))?;
    let Some(departing) = departing else {
        return Ok(());
    };
    let family = root.join("ontology").join("atlas");
    let current = match corpus_index::index::history::bound_snapshot(root, "atlas") {
        Ok(Some(b)) if b == departing => export_is_store(root),
        Ok(_) => Ok(false),
        Err(e) => Err(e.to_string()),
    }
    .map_err(|e| format!("comparing {id}'s ontology/atlas with its records store: {e}"))?;
    if current {
        return Ok(());
    }
    let aside = aside_dir.join(format!("{id}.departing-ontology-atlas"));
    if family.exists() {
        println!("  {verb}: ontology/atlas is not the departing records store; set aside");
        std::fs::create_dir_all(aside_dir).map_err(|e| format!("{}: {e}", aside_dir.display()))?;
        std::fs::rename(&family, &aside)
            .map_err(|e| format!("setting {id}'s ontology/atlas aside: {e}"))?;
    }
    println!("  {verb}: exporting the departing records store");
    if Box::pin(ontology(&["export".to_string(), id.to_string()])).await != 0 {
        let _ = std::fs::remove_dir_all(&family);
        if aside.exists() {
            let _ = std::fs::rename(&aside, &family);
        }
        return Err(format!("exporting {id}'s records store before the {verb}"));
    }
    Ok(())
}

/// Whether `root`'s ontology/atlas family holds exactly the records of its
/// records store (`atlas/atoms.json` and `atlas/edges.json`): restored into a
/// scratch directory and compared as sets of canonical JSON, so row order does
/// not count and any added, dropped or changed atom or edge does.
fn export_is_store(root: &Path) -> Result<bool, String> {
    let scratch = tempfile::tempdir().map_err(|e| format!("scratch directory: {e}"))?;
    corpus_engine::ontology::restore_atlas(root, "atlas", scratch.path())
        .map_err(|e| e.to_string())?;
    let records = |dir: &Path| -> Result<Vec<String>, String> {
        let atoms = understanding_vocab::read::read_atlas_atoms(dir).map_err(|e| e.to_string())?;
        let edges = understanding_vocab::read::read_atlas_edges(dir).map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for a in atoms.atoms() {
            out.push(serde_json::to_value(a).map_err(|e| e.to_string())?);
        }
        for e in &edges.edges {
            out.push(serde_json::to_value(e).map_err(|e| e.to_string())?);
        }
        let mut out: Vec<String> = out
            .iter()
            .map(corpus_index::index::history::canonical_json)
            .collect();
        out.sort();
        Ok(out)
    };
    Ok(records(scratch.path())? == records(&root.join("atlas"))?)
}

/// Bind an exported family to the source snapshot of the documents it was
/// exported over, so a later refresh archives it as that build's
/// (`corpus_index::index::history`). A corpus with no documents layer has no
/// snapshot: the export stands, unbound, and says so, and a refresh will not
/// archive it.
fn bind_exported_family(root: &Path, name: &str) -> i32 {
    match corpus_index::index::history::bind_family(root, name) {
        Ok(snapshot) => {
            println!("  bound to source snapshot {snapshot}");
            0
        }
        Err(corpus_index::Error::InvalidInput(why)) => {
            println!("  not bound: {why}; a refresh will not archive it");
            0
        }
        Err(e) => {
            eprintln!("error: binding ontology/{name} to its source snapshot: {e}");
            1
        }
    }
}

/// `ontology export|export-atlases|restore <corpus>` — the ontology layer
/// family (docs/ONTOLOGY_LAYERS.md, docs/SEP_EVAL_PLAN.md step 4).
async fn ontology(args: &[String]) -> i32 {
    let Some((verb, rest)) = args.split_first() else {
        eprintln!(
            "usage: ceek-enrich ontology export|export-atlases|restore|ground|bundle|query|grammar|table|coverage|prompts <corpus> [args]"
        );
        return 2;
    };
    if verb == "ground" {
        return ontology_ground(rest).await;
    }
    if verb == "bundle" {
        return ontology_bundle(rest);
    }
    if verb == "query" {
        return ontology_query::query(rest);
    }
    if verb == "grammar" {
        return ontology_query::grammar(rest);
    }
    if verb == "table" {
        return ontology_query::table(rest);
    }
    if verb == "coverage" {
        return coverage::reopen(rest);
    }
    if verb == "prompts" {
        return ontology_prompts(rest);
    }
    let mut corpus: Option<&str> = None;
    let mut name = "atlas".to_string();
    let mut merge: Option<&str> = None;
    let mut dir: Option<&str> = None;
    let mut pass: Option<&str> = None;
    let mut pass_version: Option<&str> = None;
    let mut config_sha256: Option<&str> = None;
    let mut model: Option<&str> = None;
    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "--name" => {
                let Some(value) = rest.get(i + 1) else {
                    eprintln!("usage: ceek-enrich ontology {verb} <corpus> [--name atlas]");
                    return 2;
                };
                name = value.clone();
                i += 2;
            }
            "--merge" => {
                let Some(value) = rest.get(i + 1) else {
                    eprintln!("usage: ceek-enrich ontology export <corpus> --merge <dir>");
                    return 2;
                };
                merge = Some(value);
                i += 2;
            }
            "--dir" => {
                let Some(value) = rest.get(i + 1) else {
                    eprintln!("usage: ceek-enrich ontology export-atlases <corpus> --dir <dir>");
                    return 2;
                };
                dir = Some(value);
                i += 2;
            }
            "--pass" => {
                let Some(value) = rest.get(i + 1) else {
                    eprintln!("usage: ceek-enrich ontology {verb} <corpus> --pass <pass>");
                    return 2;
                };
                pass = Some(value);
                i += 2;
            }
            "--pass-version" => {
                let Some(value) = rest.get(i + 1) else {
                    eprintln!(
                        "usage: ceek-enrich ontology {verb} <corpus> --pass-version <version>"
                    );
                    return 2;
                };
                pass_version = Some(value);
                i += 2;
            }
            "--config-sha256" => {
                let Some(value) = rest.get(i + 1) else {
                    eprintln!("usage: ceek-enrich ontology {verb} <corpus> --config-sha256 <hash>");
                    return 2;
                };
                config_sha256 = Some(value);
                i += 2;
            }
            "--model" => {
                let Some(value) = rest.get(i + 1) else {
                    eprintln!("usage: ceek-enrich ontology {verb} <corpus> --model <model>");
                    return 2;
                };
                model = Some(value);
                i += 2;
            }
            other if corpus.is_none() => {
                corpus = Some(other);
                i += 1;
            }
            other => {
                eprintln!("error: unexpected argument `{other}`");
                return 2;
            }
        }
    }
    let Some(corpus) = corpus else {
        eprintln!("usage: ceek-enrich ontology {verb} <corpus> [--name atlas]");
        return 2;
    };
    let Some(corpus) = corpus_index::corpus::Corpus::named(paths::indexes_dir(), corpus) else {
        eprintln!("error: `{corpus}` is not a corpus id");
        return 2;
    };
    let root = corpus.root();
    if !root.is_dir() {
        eprintln!("error: no corpus at {}", root.display());
        return 1;
    }
    match verb.as_str() {
        "export" | "export-atlases" => {
            if verb == "export-atlases" && dir.is_none() {
                eprintln!(
                    "usage: ceek-enrich ontology export-atlases <corpus> --dir <dir> [--name sep-atlas]"
                );
                return 2;
            }
            if merge.is_some() && dir.is_some() {
                eprintln!("error: pass one of --merge or --dir");
                return 2;
            }
            let siblings = dir.or(merge);
            let atlas = root.join("atlas");
            if siblings.is_none() && !atlas.join("atoms.json").is_file() {
                eprintln!("error: no atlas at {}", atlas.display());
                return 1;
            }
            let index = match corpus_index::index::CorpusIndex::open(&root).await {
                Ok(index) => index,
                Err(e) => {
                    eprintln!("error: {e}");
                    return 1;
                }
            };
            let dirs = match siblings {
                Some(siblings) => match atlas_dirs_in(std::path::Path::new(siblings)) {
                    Ok(dirs) if !dirs.is_empty() => dirs,
                    Ok(_) => {
                        eprintln!("error: no <name>/atlas/atoms.json under {siblings}");
                        return 1;
                    }
                    Err(e) => {
                        eprintln!("error: reading {siblings}: {e}");
                        return 1;
                    }
                },
                None => Vec::new(),
            };
            let ontology_version = match siblings {
                Some(_) => match dirs.iter().find_map(|dir| {
                    corpus_engine::ontology::atlas_schema_version(dir)
                        .ok()
                        .filter(|version| version == "2.0")
                }) {
                    Some(version) => version,
                    None => {
                        eprintln!(
                            "error: no atlas at schema 2.0 under {}",
                            siblings.unwrap_or_default()
                        );
                        return 1;
                    }
                },
                None => match corpus_engine::ontology::atlas_schema_version(&atlas) {
                    Ok(version) => version,
                    Err(e) => {
                        eprintln!("error: {e}");
                        return 1;
                    }
                },
            };
            let key = match (pass, pass_version, config_sha256, model) {
                (Some(pass), Some(pass_version), Some(config_sha256), Some(model)) => {
                    corpus_index::index::OntologyKey {
                        ontology_version,
                        pass: pass.to_string(),
                        pass_version: pass_version.to_string(),
                        config_sha256: config_sha256.to_string(),
                        model: model.to_string(),
                        input_fingerprint: String::new(),
                    }
                }
                (None, None, None, None) if siblings.is_none() => {
                    let recipe = match corpus_engine::Recipe::from_file(
                        &corpus_engine::recipe_install::recipe_path_in(
                            &paths::recipes_dir(),
                            corpus.id().as_str(),
                        ),
                    ) {
                        Ok(recipe) => recipe,
                        Err(e) => {
                            eprintln!("error: reading the recipe: {e}");
                            return 1;
                        }
                    };
                    let config = serde_json::to_string(&recipe.enrichment).unwrap_or_default();
                    corpus_index::index::OntologyKey {
                        ontology_version,
                        pass: "atlas".into(),
                        pass_version: env!("CARGO_PKG_VERSION").into(),
                        config_sha256: kernel_types::ContentHash::of_str(&config).to_hex(),
                        model: index.embedding_model().to_string(),
                        input_fingerprint: String::new(),
                    }
                }
                _ => {
                    eprintln!(
                        "error: a sibling-atlas export names its key: --pass, --pass-version, \
                         --config-sha256 and --model"
                    );
                    return 2;
                }
            };
            let evidence: Box<dyn corpus_engine::ontology::ChunkEvidence> =
                match corpus_index::index::read_chunks_layer(&root) {
                    Ok(chunks) if !chunks.is_empty() => {
                        Box::new(corpus_engine::ontology::LayerEvidence::new(&root).unwrap())
                    }
                    _ => match corpus_engine::ontology::IndexEvidence::new(&index).await {
                        Ok(evidence) => Box::new(evidence),
                        Err(e) => {
                            eprintln!("error: {e}");
                            return 1;
                        }
                    },
                };
            if siblings.is_some() {
                match corpus_engine::ontology::export_atlases(
                    &root,
                    &dirs,
                    &name,
                    key,
                    evidence.as_ref(),
                ) {
                    Ok(report) => {
                        println!("  exported ontology/{name}: {} records", report.records);
                        println!(
                            "  placed: {}, unplaced: {}",
                            report.placed,
                            report.unplaced_total()
                        );
                        println!("  unplaced: {}", report.unplaced_summary());
                        if !report.excluded.is_empty() {
                            let names = report
                                .excluded
                                .iter()
                                .map(|(atlas, version)| format!("{atlas} ({version})"))
                                .collect::<Vec<_>>()
                                .join(", ");
                            println!("  excluded {} atlases: {names}", report.excluded.len());
                        }
                        println!("  family: {}", root.join("ontology").join(&name).display());
                        bind_exported_family(&root, &name)
                    }
                    Err(e) => {
                        eprintln!("error: {e}");
                        1
                    }
                }
            } else {
                match corpus_engine::ontology::export_atlas(
                    &root,
                    &atlas,
                    &name,
                    key,
                    evidence.as_ref(),
                ) {
                    Ok(rows) => {
                        println!("  exported ontology/{name}: {rows} records");
                        println!("  family: {}", root.join("ontology").join(&name).display());
                        bind_exported_family(&root, &name)
                    }
                    Err(e) => {
                        eprintln!("error: {e}");
                        1
                    }
                }
            }
        }
        "restore" => {
            match corpus_engine::ontology::restore_atlas(&root, &name, &root.join("atlas")) {
                Ok(rows) => {
                    println!(
                        "  restored the atlas records store from ontology/{name}: {rows} records"
                    );
                    0
                }
                Err(e) => {
                    eprintln!("error: {e}");
                    1
                }
            }
        }
        other => {
            eprintln!("error: ontology {other}: expected export, export-atlases or restore");
            2
        }
    }
}

/// `ceek-enrich ontology prompts <corpus> [--candidate <id>]...`: what this
/// corpus's pipeline sends a model, as JSON. With no candidate, which frame
/// steps run and the naming and conflict-classifier prompts its genre composes
/// (system message, schema, limits). With `--candidate` (ids from
/// `atlas/tension_candidates.json`), the exact classifier prompt for each,
/// its content resolved from the atlas as the tension step resolves it
/// (`resolve_candidate_content`), one JSON object a line, for probing a
/// judgement repeatedly. No model call. Per-phase overrides (thinking budget)
/// are the corpus config's `phase_overrides`, applied by the inference
/// client, and are not folded in here.
fn ontology_prompts(args: &[String]) -> i32 {
    use corpus_engine::enrichment::atlas::analysis::{
        AtomIndex, CandidateContent, TensionSide, resolve_candidate_content,
    };
    use corpus_engine::enrichment::atlas::atoms::AtomId;
    use corpus_engine::enrichment::atlas::{read_atlas_atoms, read_tension_candidates};
    use corpus_engine::enrichment::pipeline::types::{AtlasCluster, Facet};
    let usage = "usage: ceek-enrich ontology prompts <corpus> [--candidate <id>]...";
    let mut corpus: Option<&str> = None;
    let mut wanted: Vec<&str> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--candidate" => match args.get(i + 1) {
                Some(id) => {
                    wanted.push(id);
                    i += 2;
                }
                None => {
                    eprintln!("{usage}");
                    return 2;
                }
            },
            other if other.starts_with("--") => {
                eprintln!("error: unexpected argument `{other}`\n{usage}");
                return 2;
            }
            other if corpus.is_none() => {
                corpus = Some(other);
                i += 1;
            }
            other => {
                eprintln!("error: unexpected argument `{other}`\n{usage}");
                return 2;
            }
        }
    }
    let Some(corpus) = corpus else {
        eprintln!("{usage}");
        return 2;
    };
    let cfg = match sovereign_enrichment_catalog::config::EnrichConfig::require(corpus) {
        Ok(cfg) => cfg,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    let Some(pipeline) = sovereign_enrichment_build::pipeline_resolve::resolve_pipeline(&cfg)
    else {
        eprintln!("error: no pipeline `{}` for `{corpus}`", cfg.pipeline_id);
        return 1;
    };
    let print = |v: serde_json::Value| match serde_json::to_string(&v) {
        Ok(s) => {
            println!("{s}");
            0
        }
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    };
    if wanted.is_empty() {
        let cluster = AtlasCluster {
            id: "claim_cl_0000".into(),
            facet: Facet::Claim,
            refs: vec![],
        };
        let placeholder = CandidateContent {
            candidate_id: "cand-0000".into(),
            source_atom: AtomId::from_raw("claim-a"),
            source_kind: TensionSide::Claim,
            source_text: "A".into(),
            target_atom: AtomId::from_raw("claim-b"),
            target_kind: TensionSide::Claim,
            target_text: "B".into(),
            shared_entity_name: None,
            shared_entity_id: None,
            evidence: Vec::new(),
        };
        return print(serde_json::json!({
            "corpus": corpus,
            "pipeline": pipeline.id(),
            "runs": {
                "seed": format!("{:?}", pipeline.seed_strategy()),
                "phase6_atlas_classifier": pipeline.runs_phase6_atlas_classifier(),
                "configuration_phase": pipeline.runs_configuration_phase(),
            },
            "phase3_facet.claim": pipeline.compose_phase3_facet(&cluster, Facet::Claim, &[], &[]),
            "phase6_classifier": pipeline.compose_phase6_atlas_classifier(&placeholder),
            "phase_overrides": cfg.phase_overrides,
        }));
    }
    let atlas_dir = paths::index_root(corpus).join("atlas");
    let candidates = match read_tension_candidates(&atlas_dir) {
        Ok(c) => c,
        Err(e) => {
            eprintln!(
                "error: {}/tension_candidates.json: {e}",
                atlas_dir.display()
            );
            return 1;
        }
    };
    let atoms = match read_atlas_atoms(&atlas_dir) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("error: {}/atoms.json: {e}", atlas_dir.display());
            return 1;
        }
    };
    let index = AtomIndex::build(&atoms);
    let mut rc = 0;
    for id in wanted {
        let Some(candidate) = candidates.candidates.iter().find(|c| c.id == id) else {
            eprintln!("error: no candidate `{id}` in tension_candidates.json");
            rc = 1;
            continue;
        };
        let Some(content) = resolve_candidate_content(candidate, &index) else {
            eprintln!("error: candidate `{id}` names an atom atoms.json does not hold");
            rc = 1;
            continue;
        };
        rc |= print(serde_json::json!({
            "candidate": id,
            "source_atom": candidate.source_atom.as_str(),
            "target_atom": candidate.target_atom.as_str(),
            "prompt": pipeline.compose_phase6_atlas_classifier(&content),
            "phase_overrides": cfg.phase_overrides,
        }));
    }
    rc
}

/// `ceek-enrich ontology bundle <corpus> <record> [--json]`: one record's
/// evidence as the graph holds it (`corpus_engine_atlas_reader::bundle`), each
/// claim about it numbered with its quote, document, voice and reader, the
/// declared kinds no claim states, each table relation naming it with what
/// the read says of it, and its tensions. No model call. The record is named
/// by id, name, alias or identity value. The host joins source metadata and
/// document-read outcomes, stamps their input versions, and caches the view
/// under enrichment/<corpus>/evidence-cache; it never writes the atlas.
fn ontology_bundle(args: &[String]) -> i32 {
    let usage = "usage: ceek-enrich ontology bundle <corpus> <record> [--json]";
    let json_out = args.iter().any(|a| a == "--json");
    let positional: Vec<&str> = args
        .iter()
        .map(String::as_str)
        .filter(|a| *a != "--json")
        .collect();
    if let Some(other) = positional.iter().find(|a| a.starts_with("--")) {
        eprintln!("error: unexpected argument `{other}`\n{usage}");
        return 2;
    }
    let (Some(corpus), record) = (
        positional.first(),
        positional[1.min(positional.len())..].join(" "),
    ) else {
        eprintln!("{usage}");
        return 2;
    };
    if record.trim().is_empty() {
        eprintln!("{usage}");
        return 2;
    }
    let atlas_dir = paths::index_root(corpus).join("atlas");
    let cache = paths::enrichment_root(corpus).join("evidence-cache");
    match bundle_cache::read_or_build(&atlas_dir, &cache, &record) {
        Ok((b, hit)) if json_out => {
            eprintln!(
                "  evidence cache: {}; snapshot {}",
                if hit { "hit" } else { "miss" },
                b.snapshot
            );
            match serde_json::to_string_pretty(&b.json) {
                Ok(s) => {
                    println!("{s}");
                    0
                }
                Err(e) => {
                    eprintln!("error: {e}");
                    1
                }
            }
        }
        Ok((b, hit)) => {
            eprintln!(
                "  evidence cache: {}; snapshot {}",
                if hit { "hit" } else { "miss" },
                b.snapshot
            );
            print!("{}", b.text);
            0
        }
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

/// `ontology ground <corpus> "<question>" [--kind <k>] [--json]` — run the
/// system's own grounding walk (`corpus-engine-atlas-reader::ground`) over an
/// installed atlas and print the row it chose, the seeds, the walked atoms
/// with their evidence, and the passages the walk resolved.
async fn ontology_ground(args: &[String]) -> i32 {
    let mut positional: Vec<&str> = Vec::new();
    let mut kind: Option<QuestionKind> = None;
    let mut json_out = false;
    let max_seeds = 12usize;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => {
                json_out = true;
                i += 1;
            }
            "--kind" => {
                let Some(value) = args.get(i + 1) else {
                    eprintln!(
                        "usage: ceek-enrich ontology ground <corpus> \"<question>\" [--kind <k>] [--json]"
                    );
                    return 2;
                };
                match QuestionKind::ALL
                    .iter()
                    .find(|k| k.as_str() == value.as_str())
                {
                    Some(k) => kind = Some(*k),
                    None => {
                        let names = QuestionKind::ALL
                            .iter()
                            .map(|k| k.as_str())
                            .collect::<Vec<_>>()
                            .join(", ");
                        eprintln!("error: --kind {value}: expected one of {names}");
                        return 2;
                    }
                }
                i += 2;
            }
            other if other.starts_with("--") => {
                eprintln!("error: unexpected argument `{other}`");
                return 2;
            }
            other => {
                positional.push(other);
                i += 1;
            }
        }
    }
    let Some(corpus) = positional.first().copied() else {
        eprintln!(
            "usage: ceek-enrich ontology ground <corpus> \"<question>\" [--kind <k>] [--json]"
        );
        return 2;
    };
    let question = positional[1..].join(" ");
    if question.trim().is_empty() {
        eprintln!(
            "usage: ceek-enrich ontology ground <corpus> \"<question>\" [--kind <k>] [--json]"
        );
        return 2;
    }
    if corpus_index::corpus::Corpus::named(paths::indexes_dir(), corpus).is_none() {
        eprintln!("error: `{corpus}` is not a corpus id");
        return 2;
    }
    let cfg = match sovereign_enrichment_catalog::config::EnrichConfig::require(corpus) {
        Ok(cfg) => cfg,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    let atlas_dir = paths::index_root(corpus).join("atlas");
    if !atlas_dir.is_dir() {
        eprintln!("error: no atlas at {}", atlas_dir.display());
        return 1;
    }
    let graph = match open_walk_provider(&paths::indexes_dir(), corpus).await {
        Ok(graph) => graph,
        Err(e) => {
            eprintln!("error: opening the atlas at {}: {e}", atlas_dir.display());
            return 1;
        }
    };
    let client = match DaemonInferenceClient::new(&cfg.base_url, "unused", &cfg.embed_model) {
        Ok(client) => client.with_embed_base_url(cfg.embed_base()),
        Err(e) => {
            eprintln!("error: building the embed client: {e}");
            return 1;
        }
    };
    let (raw_embed, _chat) = client.into_closures();
    let quirks = sovereign_contracts::embed_quirks::EmbedQuirks::for_model_stem(&cfg.embed_model)
        .map(|(_, quirks)| quirks);
    if quirks.is_none() {
        eprintln!(
            "warning: no declared embedding preparation for {}; using raw input",
            cfg.embed_model
        );
    }
    let document_embed = prepared_embed(raw_embed.clone(), quirks.clone(), false);
    let query_embed = prepared_embed(raw_embed, quirks, true);
    // Why there is no bag, when the bag was read and the filter admitted none
    // of it: the walk's own line ("no atom bag loaded") would name the wrong
    // cause (pilot 1's Marshall question; rule 8).
    let mut bag_filtered: Option<String> = None;
    let bag = if graph.provider_class() == "atom-class" {
        match load_atlas_context(
            &query_embed,
            &atlas_dir,
            corpus,
            max_seeds,
            &AtlasContextFilter::default(),
        )
        .await
        {
            Ok(bag) => Some(bag),
            Err(e @ LoadAtlasError::FilterExcludedAll { .. }) => {
                bag_filtered = Some(e.to_string());
                None
            }
            Err(e) => {
                eprintln!("error: {e}");
                return 1;
            }
        }
    } else {
        None
    };
    let degradation_line = |d: &Degradation| match (d, &bag_filtered) {
        (Degradation::NoAtomBag, Some(why)) => format!(
            "the atom bag was read and its retrieval filter admitted none of it ({why}; this verb \
             reads SOVEREIGN_ATLAS_INCLUDE_DEPTHS and SOVEREIGN_ATLAS_INCLUDE_CLAIMS) — \
             name-match seeding was unavailable and the walk seeded from the ANN table alone"
        ),
        _ => d.sentence(),
    };
    let provider: &dyn AtlasProvider = graph.as_ref();
    let inventory = AtlasInventory::of(&[provider]);
    let (policy, source) = navigation_policy_for(&[provider]);
    let selection = match kind {
        Some(kind) => WalkSelection::named(kind, &policy, source),
        None => {
            select_walk(
                &question,
                &policy,
                source,
                &inventory,
                Some(&document_embed),
            )
            .await
        }
    };
    let question_embedding = match query_embed(&question).await {
        Ok(embedding) => embedding,
        Err(e) => {
            eprintln!("error: embedding the question: {e}");
            return 1;
        }
    };
    let bags: Vec<_> = bag.iter().collect();
    let grounding = ground(
        &question,
        &question_embedding,
        &bags,
        &[provider],
        &selection,
        max_seeds,
    )
    .await;
    let fetcher = IndexFetcher::new(paths::indexes_dir(), query_embed);
    let (chunks, resolve_ledger) =
        resolve_evidence(&grounding.requests, grounding.budget, None, &fetcher).await;
    if json_out {
        let map: Vec<serde_json::Value> = grounding
            .map
            .nodes
            .iter()
            .map(|node| {
                let evidence: Vec<serde_json::Value> = graph
                    .atom_evidence(&node.atom_id)
                    .into_iter()
                    .map(|e| {
                        json!({
                            "chunk_id": e.raw().cited_id(),
                            "index_chunk": e.raw().index_chunk,
                            "quote": e.passage_preview(),
                        })
                    })
                    .collect();
                json!({
                    "atlas": node.atlas,
                    "atom_id": node.atom_id,
                    "name": node.name,
                    "kind": node.kind.label(),
                    "subtype": node.subtype,
                    "hop": node.hop,
                    "via": node.via.map(|e| format!("{e:?}")),
                    "from": node.from,
                    "score": node.score,
                    "evidence": evidence,
                })
            })
            .collect();
        let chunks: Vec<serde_json::Value> = chunks
            .iter()
            .map(|c| {
                json!({
                    "chunk_id": c.chunk.chunk_id,
                    "title": c.chunk.title,
                    "score": c.chunk.score,
                    "walk_score": c.walk_score,
                    "motivating_atoms": c.motivating_atoms,
                    "content": c.chunk.content,
                })
            })
            .collect();
        let out = json!({
            "corpus": corpus,
            "question": question,
            "kind": grounding.kind.as_str(),
            "kind_source": grounding.kind_source.as_str(),
            "policy_source": grounding.policy_source.label(),
            "ledger": {
                "graphs": grounding.ledger.graphs,
                "graphs_with_ann": grounding.ledger.graphs_with_ann,
                "bags": grounding.ledger.bags,
                "seed_candidates": grounding.ledger.seed_candidates,
                "seeds": grounding.ledger.seeds,
                "dropped_seed_kind": grounding.ledger.dropped_seed_kind,
                "seed_kinds_unseen": grounding.ledger.seed_kinds_unseen.iter().map(|k| k.label()).collect::<Vec<_>>(),
                "edges_followed": grounding.ledger.edges_followed,
                "nodes_reached": grounding.ledger.nodes_reached,
                "requests": grounding.ledger.requests,
                "atoms_without_evidence": grounding.ledger.atoms_without_evidence,
                "budget": grounding.budget,
            },
            "map": map,
            "chunks": chunks,
            "resolve": {
                "considered": resolve_ledger.considered,
                "added": resolve_ledger.added,
                "unresolvable": resolve_ledger.unresolvable,
                "duplicate": resolve_ledger.duplicate,
                "unattempted": resolve_ledger.unattempted,
            },
            "degradations": grounding.degradations.iter().map(degradation_line).collect::<Vec<_>>(),
        });
        println!("{out}");
        return 0;
    }
    println!("question: {question}");
    println!(
        "kind: {} ({}, {})",
        grounding.kind.as_str(),
        grounding.kind_source.as_str(),
        grounding.policy_source.label()
    );
    println!(
        "seeds: {} of {} candidates; nodes: {}; requests: {}; budget: {}",
        grounding.ledger.seeds,
        grounding.ledger.seed_candidates,
        grounding.ledger.nodes_reached,
        grounding.ledger.requests,
        grounding.budget
    );
    if !grounding.degradations.is_empty() {
        println!("degradations:");
        for d in &grounding.degradations {
            println!("  - {}", degradation_line(d));
        }
    }
    println!("map:");
    for node in &grounding.map.nodes {
        println!(
            "  - [{}] {} (hop {}, score {:.3})",
            node.kind.label(),
            node.name,
            node.hop,
            node.score
        );
        for e in graph.atom_evidence(&node.atom_id) {
            println!(
                "      evidence chunk {} (index {}){}",
                e.raw().cited_id(),
                e.raw()
                    .index_chunk
                    .map(|id| id.to_string())
                    .unwrap_or_else(|| "-".into()),
                if e.passage_preview().is_empty() {
                    String::new()
                } else {
                    format!(": {}", e.passage_preview())
                }
            );
        }
    }
    println!("passages:");
    for (n, c) in chunks.iter().enumerate() {
        println!(
            "  [{}] chunk {} score {:.3} (walk {:.3})",
            n + 1,
            c.chunk
                .chunk_id
                .map(|id| id.to_string())
                .unwrap_or_else(|| "-".into()),
            c.chunk.score,
            c.walk_score
        );
        println!("      {}", c.chunk.content.replace('\n', " "));
    }
    println!(
        "resolve: {} considered, {} added, {} unresolvable, {} duplicate, {} unattempted",
        resolve_ledger.considered,
        resolve_ledger.added,
        resolve_ledger.unresolvable,
        resolve_ledger.duplicate,
        resolve_ledger.unattempted
    );
    0
}

/// Reuse the model family's two input constructors; the classifier receives
/// the document surface while the walk and fallback search receive queries.
fn prepared_embed(
    raw: EmbedFn,
    quirks: Option<sovereign_contracts::embed_quirks::EmbedQuirks>,
    query: bool,
) -> EmbedFn {
    Arc::new(move |text| {
        let input = match &quirks {
            Some(q) if query => q.prepare_query(text),
            Some(q) => q.prepare_document(text),
            None => text.to_string(),
        };
        let raw = raw.clone();
        Box::pin(async move { raw(&input).await })
    })
}

/// Every `<entry>/atlas` with an `atoms.json`, sorted by path.
fn atlas_dirs_in(dir: &std::path::Path) -> std::io::Result<Vec<std::path::PathBuf>> {
    let mut dirs = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let candidate = entry.path().join("atlas");
        if candidate.join("atoms.json").is_file() {
            dirs.push(candidate);
        }
    }
    dirs.sort();
    Ok(dirs)
}

/// `footprint <corpus> [--json]` — the bytes the corpus keeps, by part
/// (docs/OPEN_LAYERS.md §5). The ratio is could-not-judge on a corpus built
/// before `text_bytes` was recorded; the bytes are listed either way.
async fn cmd_footprint(args: &[String]) -> i32 {
    let (corpus, json) = match args {
        [corpus] => (corpus.as_str(), false),
        [corpus, flag] if flag == "--json" => (corpus.as_str(), true),
        [flag, corpus] if flag == "--json" => (corpus.as_str(), true),
        _ => {
            eprintln!("usage: ceek-enrich footprint <corpus> [--json]");
            return 2;
        }
    };
    let Some(corpus) = corpus_index::corpus::Corpus::named(paths::indexes_dir(), corpus) else {
        eprintln!("error: `{corpus}` is not a corpus id");
        return 2;
    };
    let root = corpus.root();
    if !root.is_dir() {
        eprintln!("error: no corpus at {}", root.display());
        return 1;
    }
    match corpus_index::footprint::Footprint::measure(&root).await {
        Ok(footprint) if json => match footprint.to_json_string() {
            Ok(s) => {
                println!("{s}");
                0
            }
            Err(e) => {
                eprintln!("error: {e}");
                1
            }
        },
        Ok(footprint) => {
            print!("{}", footprint.render());
            0
        }
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

async fn resolve(args: &[String]) -> i32 {
    match resolve_quietly(args).await {
        // The graph is read again: so are the kept questions over it.
        Ok(corpus) => i32::from(!kept::after(&corpus, "resolve")),
        Err(code) => code,
    }
}

/// `resolve` without the kept re-run, for the graph steps (full_install.rs),
/// whose verb runs the kept questions once, after the export. The flags it
/// ran with are recorded, so a verb that changes the documents resolves the
/// graph again the same way. `Ok` is the corpus id; `Err` the exit code.
pub(crate) async fn resolve_quietly(args: &[String]) -> Result<String, i32> {
    let parsed = match atlas_resolve::parse_args(args) {
        Ok(p) => p,
        Err(msg) => {
            eprintln!("error: {msg}\n{USAGE}");
            return Err(2);
        }
    };
    if let Err(msg) = atlas_resolve::run(&parsed).await {
        eprintln!("error: {msg}");
        return Err(1);
    }
    let id = parsed.corpus_id;
    let mut flags: Vec<String> = args.to_vec();
    if let Some(at) = flags.iter().position(|a| *a == id) {
        flags.remove(at);
    }
    if let Err(e) = full_install::record_resolve(&id, flags) {
        eprintln!("error: {id} is resolved, but how was not recorded: {e}");
        return Err(1);
    }
    Ok(id)
}

/// `build`, with progress as the `@progress` wire lines. Backfill is refused
/// rather than run: upstream embedded its seed table QUERY-side through a
/// provider session, and the only embedder this host has (`embed_one`) is
/// raw, which would land the seeds in the wrong space.
async fn build_atlas(args: &[String]) -> i32 {
    use corpus_engine::enrichment::pipeline::progress::wire;
    let parsed = match build::parse_args(args) {
        Ok(p) => p,
        Err(msg) => {
            eprintln!("error: {msg}\n{USAGE}");
            return 2;
        }
    };
    match parsed.needs_backfill_embedder() {
        Ok(false) => {}
        Ok(true) => {
            eprintln!(
                "error: backfill needs a query-side embedder this host does not carry; \
                 pass --skip backfill"
            );
            return 2;
        }
        Err((code, msg)) => {
            eprintln!("error: {msg}");
            return code;
        }
    }
    let progress: corpus_engine::enrichment::pipeline::EnrichProgressFn =
        Arc::new(|evt| println!("{}", wire::encode(&evt)));
    let code = sovereign_enrichment_build::build_with_progress_with_embedder(
        &parsed,
        Some(progress),
        None,
        None,
    )
    .await;
    if code == 0 && !kept::after(&parsed.corpus_id, "build") {
        return 1;
    }
    code
}

#[cfg(test)]
mod refresh_tests {
    use super::{corpus_entries, swap_in};
    use std::fs;
    use std::path::Path;

    fn put(root: &Path, rel: &str, text: &str) {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    fn read(root: &Path, rel: &str) -> String {
        fs::read_to_string(root.join(rel)).unwrap()
    }

    /// The staged build replaces the live partition and fetch journal; the
    /// old pull's records are gone, not appended beside the new; another
    /// corpus whose id shares the prefix is not touched.
    #[test]
    fn swap_in_replaces_the_corpus_and_only_it() {
        let dir = tempfile::tempdir().unwrap();
        let indexes = dir.path().join("indexes");
        let staging = indexes.join("_refresh").join("sf");
        put(
            &indexes,
            "sf-partition-local/records/records.parquet",
            "old",
        );
        put(
            &indexes,
            "sf-partition-local/documents/part-00001.parquet",
            "old dup",
        );
        put(&indexes, "_downloads/sf/_progress.json", "old journal");
        put(
            &indexes,
            "sf-x-partition-local/records/records.parquet",
            "other corpus",
        );
        put(
            &staging,
            "sf-partition-local/records/records.parquet",
            "new",
        );
        put(&staging, "_downloads/sf/_progress.json", "new journal");

        let moved = swap_in(&staging, &indexes, "sf").unwrap();
        assert_eq!(moved, ["_downloads/sf", "sf-partition-local"]);
        assert_eq!(
            read(&indexes, "sf-partition-local/records/records.parquet"),
            "new"
        );
        assert!(!indexes.join("sf-partition-local/documents").exists());
        assert_eq!(
            read(&indexes, "_downloads/sf/_progress.json"),
            "new journal"
        );
        assert_eq!(
            read(&indexes, "sf-x-partition-local/records/records.parquet"),
            "other corpus"
        );
        assert!(!staging.join("_replaced").exists());
    }

    /// A live entry the new build did not write (a canonical dir from a full
    /// install, refreshed `--until documents`) is removed, not left beside.
    #[test]
    fn swap_in_removes_an_old_entry_the_build_did_not_write() {
        let dir = tempfile::tempdir().unwrap();
        let indexes = dir.path().join("indexes");
        let staging = indexes.join("_refresh").join("sf");
        put(&indexes, "sf/_corpus_meta.json", "old canonical");
        put(&staging, "sf-partition-local/_corpus_meta.json", "new");
        swap_in(&staging, &indexes, "sf").unwrap();
        assert!(!indexes.join("sf").exists());
        assert_eq!(
            read(&indexes, "sf-partition-local/_corpus_meta.json"),
            "new"
        );
    }

    /// A build that wrote nothing is refused and the live corpus kept.
    #[test]
    fn swap_in_refuses_an_empty_build() {
        let dir = tempfile::tempdir().unwrap();
        let indexes = dir.path().join("indexes");
        let staging = indexes.join("_refresh").join("sf");
        fs::create_dir_all(&staging).unwrap();
        put(&indexes, "sf-partition-local/x", "live");
        let err = swap_in(&staging, &indexes, "sf").unwrap_err();
        assert!(err.to_string().contains("wrote nothing"), "{err}");
        assert_eq!(read(&indexes, "sf-partition-local/x"), "live");
    }

    #[test]
    fn corpus_entries_lists_partitions_canonical_and_journal() {
        let dir = tempfile::tempdir().unwrap();
        put(dir.path(), "sf/a", "");
        put(dir.path(), "sf-partition-n1/a", "");
        put(dir.path(), "sfx/a", "");
        put(dir.path(), "_downloads/sf/a", "");
        let got: Vec<String> = corpus_entries(dir.path(), "sf")
            .unwrap()
            .iter()
            .map(|p| p.display().to_string())
            .collect();
        assert_eq!(got, ["_downloads/sf", "sf", "sf-partition-n1"]);
    }
}

#[cfg(test)]
mod publish_paths_tests {
    use super::publish_recipe_and_card_from_root;

    #[test]
    fn a_published_recipe_and_card_do_not_name_the_source_folder() {
        let dir = tempfile::tempdir().unwrap();
        let recipe = "[acquire]\ntype = \"local_file\"\npath = \"/home/ana/notes/a.md\"\n";
        let card = "# Notes\n\nSource: /home/ana/notes/a.md (see /home/ana/notes-old)\n";
        std::fs::write(dir.path().join("recipe.toml"), recipe).unwrap();
        std::fs::write(dir.path().join("README.md"), card).unwrap();
        publish_recipe_and_card_from_root(dir.path(), &["/home/ana/notes".to_string()], "{source}")
            .unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.path().join("recipe.toml")).unwrap(),
            "[acquire]\ntype = \"local_file\"\npath = \"{source}/a.md\"\n"
        );
        // Another folder that begins with the same letters is not the root.
        assert_eq!(
            std::fs::read_to_string(dir.path().join("README.md")).unwrap(),
            "# Notes\n\nSource: {source}/a.md (see /home/ana/notes-old)\n\n\
             `recipe.toml` here has its source path written from the source's root, `{source}`. \
             The recipe sha256 this card and the manifest give is of the recipe the record was \
             built from, with the path as it was on that machine.\n"
        );
    }
}

#[cfg(test)]
mod read_account_line_tests {
    use super::read_account_line;

    #[test]
    fn an_install_says_whether_its_layers_carry_the_readers_account() {
        let carried = read_account_line(Some((20, 19)));
        assert!(
            carried.contains("(20 document(s), a reader judged 19)")
                && carried.contains("`searched, not found`"),
            "{carried}"
        );
        assert!(!carried.contains("not possible"), "{carried}");
        // Layers published without it say so, and name the file.
        let none = read_account_line(None);
        assert!(
            none.starts_with("not possible from these layers: the answer `searched, not found`")
                && none.contains("ontology/account/read-account.json")
                && none.contains("`not searched`"),
            "{none}"
        );
    }
}
