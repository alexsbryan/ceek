// SPDX-License-Identifier: AGPL-3.0-or-later
//! `research`: an open question worked through by the deep-research system
//! over one installed record (docs/UI_LAYER_SPEC.md §4 and §6), the door's
//! one tool that is not the engine's own verb.
//!
//! The DR is its own binary (`dr`, crates/sovereign-core/src/bin/dr.rs), and
//! it runs as one: this host links no DR crate, it starts `dr deep-research`
//! on a data root of the run's own, under `<data root>/research/<id>/`, whose
//! `indexes/<corpus>` is a link to the installed index and whose
//! `config.toml` names the model. The DR's own writes (its run dir, the run's
//! estate corpus) land in that root, never in the engine's indexes.
//!
//! The answer is research grade: not one of the answer words `ask` gives
//! (stated, derived, searched not found, not searched). The report is the
//! DR's, and every quote it cites in its body (a "..." or “...” span of two
//! words or more, outside its Sources, Verification, Not evaluated, Searched
//! but absent and No evidence fetched sections: scripts/flow.sh's rule) is
//! aligned against the record's stored texts here, as ceek-serve's
//! `/oicp/v1/align` does: the lexical candidates and every text holding the
//! quote's words, read by `quote_align`. An aligned quote carries the
//! engine's citation token where a pinned claim of the record's graph covers
//! the place it aligned to; an unaligned one is named so. Whether the DR's
//! sentences follow from their quotes is not judged here.
//!
//! The model is named by the caller (`--model`, `--base-url`), never
//! defaulted. The DR's judge runs on this machine, so the run declares its
//! model service on this machine only for a loopback address; any other is
//! left undeclared, and the DR refuses it by name.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Instant;

use corpus_index::index::CorpusIndex;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sovereign_enrichment_catalog::paths;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};

/// The grade every research result carries.
pub const GRADE: &str = "research";
/// What the grade means, said with every result.
pub const GRADE_NOTE: &str = "Research grade: the deep-research system's report, not an answer from the evidence graph. \
It is not stated, derived, searched-not-found or not-searched. Only its quotes are checked: each is aligned against \
the record's own text, and an aligned quote carries a [cite:...] token where the record has a pinned claim at that \
place. Its other sentences are the model's and are not held by the record.";

/// The environment variable naming the `dr` binary; unset, the `dr` beside
/// this binary.
pub const DR_BIN_ENV: &str = "CEEK_DR_BIN";

/// The report sections whose quotes are not the report's claims.
const CUT: [&str; 5] = [
    "Sources",
    "Verification",
    "Not evaluated",
    "Searched but absent",
    "No evidence fetched",
];

/// What a research run is given besides the corpus and the question.
#[derive(Clone, Debug)]
pub struct Settings {
    pub model: String,
    pub base_url: String,
    /// The service serving the index's embedding model, when the chat
    /// service at `base_url` does not (a chat-only llama-server): handed to
    /// the DR as `SOVEREIGN_DR_EMBED_URL`. `None`, the DR embeds on
    /// `base_url`, and where that serves no embeddings it degrades by name.
    pub embed_base_url: Option<String>,
    pub dr: DrCommand,
    pub max_rounds: u32,
    pub search: u32,
    pub fetch: u32,
    /// The run's model-call cap (`dr --max-calls`): once the run has made
    /// this many calls its audit judges no further claim, and the report
    /// names the cut. None, no cap.
    pub max_calls: Option<u32>,
    /// What the run searches: the record (the default) or the web.
    pub source: Source,
    /// The web search service, from the config file's `[search]`: required
    /// for a web run, never defaulted (rule 8).
    pub web: Option<WebSearch>,
}

/// What a research run searches. The DR searches one source per run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Source {
    /// The installed record's own index; nothing leaves the machine but the
    /// model calls.
    #[default]
    Record,
    /// The web, through the `[search]` service: the run's search queries,
    /// formed from the question, go to that service.
    Web,
}

impl Source {
    pub fn parse(s: &str) -> Result<Source, String> {
        match s {
            "record" => Ok(Source::Record),
            "web" => Ok(Source::Web),
            other => Err(format!("`{other}` is not a research source: record or web")),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Source::Record => "record",
            Source::Web => "web",
        }
    }
}

/// A web search service for the DR: `provider` is duckduckgo (no key),
/// brave or tavily (`api_key`), or searxng (`base_url`, a SearXNG instance
/// with its JSON format on).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebSearch {
    pub provider: String,
    pub api_key: Option<String>,
    pub base_url: Option<String>,
}

/// The providers the DR can search with.
pub const PROVIDERS: [&str; 4] = ["duckduckgo", "brave", "tavily", "searxng"];

impl WebSearch {
    /// Checked as the DR will need it: a known provider, with its key or
    /// address.
    pub fn new(
        provider: &str,
        api_key: Option<String>,
        base_url: Option<String>,
    ) -> Result<WebSearch, String> {
        let needs = match provider {
            "duckduckgo" => None,
            "brave" | "tavily" => api_key.is_none().then_some("an `api_key`"),
            "searxng" => base_url
                .is_none()
                .then_some("a `base_url` (your SearXNG instance)"),
            other => {
                return Err(format!(
                    "`{other}` is not a search provider: {}",
                    PROVIDERS.join(", ")
                ));
            }
        };
        if let Some(what) = needs {
            return Err(format!("search provider {provider} needs {what}"));
        }
        Ok(WebSearch {
            provider: provider.to_string(),
            api_key,
            base_url,
        })
    }

    /// The DR config's `[search]` section.
    fn toml(&self) -> String {
        let q = |s: &str| toml::Value::String(s.to_string()).to_string();
        let mut t = format!("[search]\nprovider = {}\n", q(&self.provider));
        if let Some(k) = &self.api_key {
            t.push_str(&format!("api_key = {}\n", q(k)));
        }
        if let Some(u) = &self.base_url {
            t.push_str(&format!("base_url = {}\n", q(u)));
        }
        t
    }
}

/// The research settings from the flags first, else the config file's
/// `[research]` and `[search]`, with the default budget. `Ok(None)`: neither
/// names a research model. A half-given model, a web source with no search
/// service, a `[search]` that does not check, or no `dr` binary is an error
/// naming it, never a run another way.
pub(crate) fn settings_from(
    view: &crate::full_install::ModelsView,
    model: Option<String>,
    base_url: Option<String>,
    embed_base_url: Option<String>,
    source: Option<Source>,
) -> Result<Option<Settings>, String> {
    let (model, base_url) = match (model, base_url) {
        (Some(m), Some(b)) => (m, b),
        (None, None) => match (&view.research.0, &view.research.1) {
            (Some(m), Some(b)) => (m.clone(), b.clone()),
            (None, None) => return Ok(None),
            _ => return Err("[research] needs both `model` and `base_url`".into()),
        },
        _ => return Err("the research model and its base URL go together".into()),
    };
    let source = source.unwrap_or(view.research_source);
    let web = match &view.search {
        Some(Ok(w)) => Some(w.clone()),
        Some(Err(e)) => return Err(e.clone()),
        None => None,
    };
    if source == Source::Web && web.is_none() {
        return Err(
            "web research needs a search service: set `provider` under [search] in the config \
             file (duckduckgo, brave, tavily or searxng)"
                .into(),
        );
    }
    Ok(Some(Settings {
        model,
        base_url,
        embed_base_url: embed_base_url.or_else(|| view.research.2.clone()),
        dr: dr_command()?,
        max_rounds: DEFAULT_MAX_ROUNDS,
        search: DEFAULT_SEARCH,
        fetch: DEFAULT_FETCH,
        max_calls: None,
        source,
        web,
    }))
}

/// Link the installed index into a run's data root: a symlink where the
/// system has them for any user; on Windows a directory symlink, which
/// needs Developer Mode or an administrator, and says so when refused.
fn link_dir(target: &Path, link: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link)
    }
    #[cfg(windows)]
    {
        std::os::windows::fs::symlink_dir(target, link).map_err(|e| {
            std::io::Error::new(
                e.kind(),
                format!(
                    "{e} (Windows allows the link with Developer Mode on, or as administrator)"
                ),
            )
        })
    }
}

/// The smallest budget the DR's flags allow a useful run: one round, two
/// searches, six fetches (scripts/dr-local.sh's run of 2026-12-06).
pub const DEFAULT_MAX_ROUNDS: u32 = 1;
pub const DEFAULT_SEARCH: u32 = 2;
pub const DEFAULT_FETCH: u32 = 6;

/// Set once by `run` in the bundled `ceek` (crates/ceek): the verb under
/// which this same program runs the DR's command line.
pub(crate) static DR_SELF_VERB: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();

/// How a research run starts the DR, always as its own process: a program
/// and the words it takes before `deep-research`.
#[derive(Clone, Debug)]
pub struct DrCommand {
    pub program: PathBuf,
    pub prefix: Vec<String>,
}

impl std::fmt::Display for DrCommand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.program.display())?;
        for word in &self.prefix {
            write!(f, " {word}")?;
        }
        Ok(())
    }
}

/// The DR: `CEEK_DR_BIN`; else, in the bundled `ceek`, this program under
/// its DR verb; else the `dr` binary beside this one (a development build).
/// Absent is an error naming where it was looked for.
pub fn dr_command() -> Result<DrCommand, String> {
    let here = || std::env::current_exe().map_err(|e| format!("this binary's path: {e}"));
    let (program, prefix) = match std::env::var_os(DR_BIN_ENV).filter(|v| !v.is_empty()) {
        Some(p) => (PathBuf::from(p), Vec::new()),
        None => match DR_SELF_VERB.get() {
            Some(verb) => (here()?, vec![(*verb).to_string()]),
            None => (
                here()?.with_file_name(format!("dr{}", std::env::consts::EXE_SUFFIX)),
                Vec::new(),
            ),
        },
    };
    if program.is_file() {
        Ok(DrCommand { program, prefix })
    } else {
        Err(format!(
            "no deep-research binary at {} (build it: cargo build -p sovereign-core --bin dr; or set {DR_BIN_ENV})",
            program.display()
        ))
    }
}

/// Whether `url` names this machine.
fn loopback(url: &str) -> bool {
    let rest = url.split("://").nth(1).unwrap_or(url);
    let host = rest.split('/').next().unwrap_or("");
    let host = match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or(""),
        None => host.rsplit_once(':').map_or(host, |(h, _)| h),
    };
    matches!(host, "127.0.0.1" | "localhost" | "::1")
}

/// Run one research question over `corpus`, in `work` (made if absent).
/// `progress` is handed each line the DR writes to stderr. `Err` is a run
/// that gave no report, with why.
pub async fn run(
    corpus: &str,
    question: &str,
    settings: &Settings,
    work: &Path,
    progress: &(dyn Fn(&str) + Send + Sync),
) -> Result<Value, String> {
    if question.trim().is_empty() {
        return Err("`question` is required".into());
    }
    let index = paths::index_root(corpus);
    let meta: Value = std::fs::read_to_string(index.join("_corpus_meta.json"))
        .map_err(|e| {
            format!("{corpus} keeps no corpus index here ({e}), so the DR cannot search it")
        })
        .and_then(|t| serde_json::from_str(&t).map_err(|e| format!("{corpus}'s meta: {e}")))?;
    let embed = meta["embedding_model"]
        .as_str()
        .filter(|m| !m.is_empty())
        .ok_or_else(|| format!("{corpus}'s meta names no embedding model"))?;
    let index = std::fs::canonicalize(&index).map_err(|e| format!("{}: {e}", index.display()))?;

    let data = work.join("data");
    let runs = work.join("runs");
    std::fs::create_dir_all(data.join("indexes")).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&runs).map_err(|e| e.to_string())?;
    let link = data.join("indexes").join(corpus);
    if !link.exists() {
        link_dir(&index, &link)
            .map_err(|e| format!("linking {} into the run's data root: {e}", index.display()))?;
    }
    let daemon = settings
        .base_url
        .trim_end_matches('/')
        .trim_end_matches("/v1")
        .to_string();
    let port = daemon
        .rsplit_once(':')
        .and_then(|(_, p)| p.parse::<u16>().ok())
        .ok_or_else(|| format!("the model base url {} names no port", settings.base_url))?;
    let web = match (settings.source, &settings.web) {
        (Source::Web, Some(w)) => w.toml(),
        (Source::Web, None) => {
            return Err(
                "a web run needs a search service: set `provider` under [search] in the config \
                 file (duckduckgo, brave, tavily or searxng)"
                    .into(),
            );
        }
        (Source::Record, _) => String::new(),
    };
    // The DR names its models by file stem (launch.rs `daemon_targets`), and
    // reads its web search service from `[search]`.
    std::fs::write(
        data.join("config.toml"),
        format!(
            "mcp_servers = []\n\n[models]\nprimary = \"/research/{}.gguf\"\nembed = \"/research/{embed}.gguf\"\n\n[daemon]\nloopback = \"owner\"\nclient_port = {port}\n\n{web}",
            settings.model
        ),
    )
    .map_err(|e| e.to_string())?;

    let started = Instant::now();
    let mut cmd = tokio::process::Command::new(&settings.dr.program);
    cmd.args(&settings.dr.prefix)
        .arg("deep-research")
        .arg(question)
        .args([
            "--search-source",
            match settings.source {
                Source::Record => "corpus",
                Source::Web => "web",
            },
        ])
        .args(["--corpora", corpus])
        // A web run's queries leave for the search service. The DR marks them
        // personal (formed from the question), and only a personal grant
        // releases those (dr-core egress `release`); the person who named the
        // service in [search] and asked for a web run gave it, and the DR
        // records the grant in the run's manifest.
        .args(match settings.source {
            Source::Web => vec!["--consent", "personal"],
            Source::Record => vec![],
        })
        .arg("--run-dir")
        .arg(&runs)
        .args(["--max-rounds", &settings.max_rounds.to_string()])
        .args(["--search", &settings.search.to_string()])
        .args(["--fetch", &settings.fetch.to_string()])
        .args(
            settings
                .max_calls
                .map(|n| vec!["--max-calls".to_string(), n.to_string()])
                .unwrap_or_default(),
        )
        .env("SVRNMESH_DATA_DIR", &data)
        .env("SOVEREIGN_DATA_DIR", &data)
        .env("SOVEREIGN_DAEMON_URL", &daemon)
        .env("RUST_LOG", "warn,dr=info,deep_research=info")
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    // The DR's own variable (sovereign-core launch.rs `EMBED_URL_ENV`); never
    // inherited from the door's environment, so a run embeds where its
    // settings say.
    match settings.embed_base_url.as_deref() {
        Some(url) => cmd.env("SOVEREIGN_DR_EMBED_URL", url),
        None => cmd.env_remove("SOVEREIGN_DR_EMBED_URL"),
    };
    if loopback(&daemon) {
        cmd.env("SOVEREIGN_DR_MODEL_LOCUS", "on_this_machine");
    } else {
        cmd.env_remove("SOVEREIGN_DR_MODEL_LOCUS");
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("starting {}: {e}", settings.dr))?;
    let mut stdout = child.stdout.take().ok_or("the DR's stdout")?;
    let stderr = child.stderr.take().ok_or("the DR's stderr")?;
    let out_task = tokio::spawn(async move {
        let mut s = String::new();
        let _ = stdout.read_to_string(&mut s).await;
        s
    });
    let mut log = String::new();
    let mut lines = BufReader::new(stderr).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let line = strip_ansi(&line);
        progress(&line);
        log.push_str(&line);
        log.push('\n');
    }
    let status = child.wait().await.map_err(|e| format!("the DR: {e}"))?;
    let out = out_task.await.unwrap_or_default();
    let wall_s = started.elapsed().as_secs_f64();
    let _ = std::fs::write(work.join("dr.log"), &log);
    let _ = std::fs::write(work.join("dr.out"), &out);

    let model_calls = log
        .lines()
        .rev()
        .find_map(|l| l.strip_prefix("dr: model calls "))
        .and_then(|j| serde_json::from_str::<Value>(j).ok())
        .unwrap_or(Value::Null);
    let report_path = out
        .lines()
        .find_map(|l| l.strip_prefix("report: "))
        .map(PathBuf::from)
        .or_else(|| newest_report(&runs));
    let Some(report_path) = report_path.filter(|p| p.is_file()) else {
        let tail: Vec<&str> = log.lines().rev().take(8).collect();
        let tail: Vec<&str> = tail.into_iter().rev().collect();
        return Err(format!(
            "the deep-research run exited {} with no report:\n{}",
            status
                .code()
                .map_or("by a signal".into(), |c| c.to_string()),
            tail.join("\n")
        ));
    };
    let report = std::fs::read_to_string(&report_path)
        .map_err(|e| format!("{}: {e}", report_path.display()))?;
    let checked = check_quotes(corpus, &report).await?;
    let aligned = checked.iter().filter(|q| q["status"] == "aligned").count();
    let cited = checked.iter().filter(|q| q["cite"].is_string()).count();
    Ok(json!({
        "grade": GRADE,
        "grade_note": GRADE_NOTE,
        "corpus": corpus,
        "question": question,
        "report": report,
        "report_path": report_path,
        "quotes": checked,
        "quote_counts": { "quoted": checked.len(), "aligned": aligned, "unaligned": checked.len() - aligned, "cited": cited },
        "dr_exit": status.code(),
        "wall_s": (wall_s * 10.0).round() / 10.0,
        "model": settings.model,
        "model_calls": model_calls,
        "budget": { "max_rounds": settings.max_rounds, "search": settings.search, "fetch": settings.fetch, "max_calls": settings.max_calls },
        "work": work,
    }))
}

fn newest_report(runs: &Path) -> Option<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(runs)
        .ok()?
        .flatten()
        .map(|e| e.path().join("report.md"))
        .filter(|p| p.is_file())
        .collect();
    found.sort();
    found.pop()
}

fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' && chars.peek() == Some(&'[') {
            for d in chars.by_ref() {
                if d.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// The quotes a report cites in its body, each once, with the paragraph it
/// stands in. A comma or stop the writer put inside the marks is not the
/// quote's (the live run of 2026-12-06 cited one passage twice, once with a
/// trailing comma).
pub fn quotes(report: &str) -> Vec<(String, String)> {
    let mut keep = true;
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for (i, line) in report.lines().enumerate() {
        if let Some(head) = line.strip_prefix("## ") {
            keep = !CUT.contains(&head.trim());
        }
        if !keep || i == 0 {
            continue;
        }
        for (open, close) in [('"', '"'), ('“', '”')] {
            let mut rest = line;
            while let Some(a) = rest.find(open) {
                let after = &rest[a + open.len_utf8()..];
                let Some(b) = after.find(close) else { break };
                let q = after[..b]
                    .trim()
                    .trim_end_matches([',', '.', ';', ':'])
                    .trim_end();
                if q.split_whitespace().count() >= 2 && seen.insert(q.to_string()) {
                    out.push((q.to_string(), line.trim().to_string()));
                }
                rest = &after[b + close.len_utf8()..];
            }
        }
    }
    out
}

/// A pinned claim of the record's graph: its id, its text and span.
struct Pin {
    claim: String,
    text: String,
    start: u64,
    end: u64,
    quote: String,
}

/// The graph's citation digest and its pinned claims, or why there are none.
fn pins(corpus: &str) -> Result<(String, Vec<Pin>), String> {
    let atoms = paths::index_root(corpus).join("atlas").join("atoms.json");
    let bytes = std::fs::read(&atoms).map_err(|_| format!("{corpus} has no evidence graph"))?;
    let digest = format!("{:x}", Sha256::digest(&bytes));
    let v: Value =
        serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", atoms.display()))?;
    let pin_key = corpus_engine::enrichment::atlas::resolution_rules::PIN_ATTRIBUTE;
    let mut out = Vec::new();
    for a in v["atoms"].as_array().into_iter().flatten() {
        if a["atom_type"] != "Claim" {
            continue;
        }
        let d = &a["data"];
        let p = &d["attributes"][pin_key];
        if let (Some(id), Some(text), Some(start), Some(end)) = (
            d["id"].as_str(),
            p["text_sha256"].as_str(),
            p["start"].as_u64(),
            p["end"].as_u64(),
        ) {
            out.push(Pin {
                claim: id.to_string(),
                text: text.to_string(),
                start,
                end,
                quote: d["quotable_excerpt"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            });
        }
    }
    Ok((digest, out))
}

/// Each quote of `report`, aligned against `corpus`'s stored texts.
pub async fn check_quotes(corpus: &str, report: &str) -> Result<Vec<Value>, String> {
    let quoted = quotes(report);
    if quoted.is_empty() {
        return Ok(Vec::new());
    }
    let cfg = quote_align::AlignConfig::shipped().map_err(|e| e.to_string())?;
    let index = CorpusIndex::open(&paths::index_root(corpus))
        .await
        .map_err(|e| format!("opening {corpus}: {e}"))?;
    let graph = pins(corpus);
    let mut out = Vec::new();
    for (quote, paragraph) in quoted {
        let mut names: Vec<kernel_types::Sha256Hash> = Vec::new();
        let hits = index
            .search(&[], &quote, cfg.candidate_k as usize)
            .await
            .map_err(|e| format!("lexical search of {corpus}: {e}"))?;
        let ids: Vec<u64> = hits.iter().filter_map(|h| h.chunk_id).collect();
        let by_chunk = index
            .chunk_text_sha256s(&ids)
            .await
            .map_err(|e| e.to_string())?;
        for id in &ids {
            if let Some(n) = by_chunk.get(id)
                && !names.contains(n)
            {
                names.push(*n);
            }
        }
        if let Ok(Ok(holding)) = index
            .texts_holding(|t| quote_align::holds_words(t, &quote))
            .await
        {
            for n in holding {
                if !names.contains(&n) {
                    names.push(n);
                }
            }
        }
        let mut texts: Vec<(String, String, String)> = Vec::new();
        for n in &names {
            if let Ok(Ok(stored)) = index.text(n).await {
                let doc = stored
                    .documents
                    .first()
                    .map(|d| d.source_id.clone())
                    .unwrap_or_default();
                texts.push((n.to_hex(), stored.text, doc));
            }
        }
        let read: Vec<&str> = texts.iter().map(|(_, t, _)| t.as_str()).collect();
        let aligned = quote_align::align(&quote, &read, &cfg);
        let Some(best) = aligned.alignments.first() else {
            out.push(json!({
                "quote": quote, "paragraph": paragraph, "status": "unaligned",
                "why": format!("no place in {corpus}'s text holds these words ({} text(s) read)", texts.len()),
                "cite": Value::Null,
            }));
            continue;
        };
        let (text_name, text, document) = &texts[best.text];
        let (s, e) = (best.source.start as u64, best.source.end as u64);
        let words = quote_align::code_point_slice(text, best.source.clone()).unwrap_or_default();
        let differences: Vec<Value> = best
            .edits
            .iter()
            .map(|d| json!({ "kind": format!("{:?}", d.kind).to_lowercase(), "quote": [d.quote.start, d.quote.end], "source": [d.source.start, d.source.end] }))
            .collect();
        let mut entry = json!({
            "quote": quote, "paragraph": paragraph, "status": "aligned",
            "document": document, "text_sha256": text_name, "span": [s, e],
            "source_words": words, "differences": differences,
            "coverage": best.coverage,
        });
        match &graph {
            Ok((digest, pins)) => {
                // The claim whose pinned span holds the aligned place, else the
                // one overlapping it most.
                let best_pin = pins
                    .iter()
                    .filter(|p| p.text == *text_name && p.start < e && s < p.end)
                    .max_by_key(|p| {
                        let within = p.start <= s && e <= p.end;
                        let overlap = p.end.min(e) - p.start.max(s);
                        (within, overlap, u64::MAX - (p.end - p.start))
                    });
                match best_pin {
                    Some(p) => {
                        entry["cite"] = json!(format!("cite:{corpus}:atlas:{digest}:{}", p.claim));
                        entry["cite_covers"] = json!(if p.start <= s && e <= p.end {
                            "the whole quote"
                        } else {
                            "part of the quote"
                        });
                        entry["cite_quote"] = json!(p.quote);
                    }
                    None => {
                        entry["cite"] = Value::Null;
                        entry["why_no_cite"] =
                            json!("no pinned claim of the record's graph is at this place");
                    }
                }
            }
            Err(why) => {
                entry["cite"] = Value::Null;
                entry["why_no_cite"] = json!(why);
            }
        }
        out.push(entry);
    }
    Ok(out)
}

/// The result as a reader is handed it: the grade, each quote's standing,
/// then the report, cut to `budget` tokens (four characters a token) with
/// the cut named.
pub fn render(out: &Value, budget: u64) -> String {
    let mut t = format!("{}\n\n", out["grade_note"].as_str().unwrap_or(GRADE_NOTE));
    let c = &out["quote_counts"];
    t.push_str(&format!(
        "Quotes: {} cited, {} aligned to the record's text, {} not aligned, {} carrying a citation token.\n",
        c["quoted"], c["aligned"], c["unaligned"], c["cited"]
    ));
    for q in out["quotes"].as_array().into_iter().flatten() {
        let quote = q["quote"].as_str().unwrap_or_default();
        match (q["status"].as_str(), q["cite"].as_str()) {
            (Some("aligned"), Some(tok)) => t.push_str(&format!(
                "- aligned \"{quote}\" [{tok}] (the token's claim covers {})\n",
                q["cite_covers"].as_str().unwrap_or("it")
            )),
            (Some("aligned"), None) => t.push_str(&format!(
                "- aligned \"{quote}\" (no token: {})\n",
                q["why_no_cite"].as_str().unwrap_or("none")
            )),
            _ => t.push_str(&format!("- UNALIGNED \"{quote}\": not the record's text\n")),
        }
    }
    let calls = &out["model_calls"];
    t.push_str(&format!(
        "Run: {} s, {} model call(s) to {} ({} prompt + {} completion tokens), DR exit {}.\n\n",
        out["wall_s"],
        calls["chat_calls"],
        out["model"].as_str().unwrap_or_default(),
        calls["prompt_tokens"],
        calls["completion_tokens"],
        out["dr_exit"]
    ));
    let report = out["report"].as_str().unwrap_or_default();
    let room = (budget as usize).saturating_mul(4).saturating_sub(t.len());
    if report.len() <= room {
        t.push_str(report);
    } else {
        let mut cut = room;
        while !report.is_char_boundary(cut) {
            cut -= 1;
        }
        t.push_str(&report[..cut]);
        t.push_str(&format!(
            "\n\n[the report is cut here to fit the result budget: {} of {} characters shown; the whole report is in the structured result and at {}]\n",
            cut,
            report.len(),
            out["report_path"].as_str().unwrap_or_default()
        ));
    }
    t
}

/// Runs the door has started, by id, so a client can poll them: a run takes
/// minutes, longer than a host waits on one tool call.
#[derive(Default)]
pub(crate) struct Tasks {
    runs: std::sync::Mutex<HashMap<String, Task>>,
}

pub(crate) struct Task {
    pub corpus: String,
    pub question: String,
    pub started: Instant,
    pub last: String,
    pub lines: u64,
    pub outcome: Option<Result<Value, String>>,
}

impl Tasks {
    pub(crate) fn start(
        self: &std::sync::Arc<Self>,
        corpus: &str,
        question: &str,
        settings: Settings,
    ) -> Result<String, String> {
        let id = crate::door_access::random_hex(8).map_err(|e| e.to_string())?;
        let work = paths::data_root().join("research").join(&id);
        self.runs.lock().map_err(|e| e.to_string())?.insert(
            id.clone(),
            Task {
                corpus: corpus.into(),
                question: question.into(),
                started: Instant::now(),
                last: String::new(),
                lines: 0,
                outcome: None,
            },
        );
        let tasks = self.clone();
        let (tid, corpus, question) = (id.clone(), corpus.to_string(), question.to_string());
        tokio::spawn(async move {
            let t2 = tasks.clone();
            let id2 = tid.clone();
            let progress = move |line: &str| {
                if let Ok(mut runs) = t2.runs.lock()
                    && let Some(t) = runs.get_mut(&id2)
                {
                    t.lines += 1;
                    if !line.trim().is_empty() && !line.starts_with("dr: model calls") {
                        t.last = line.chars().take(300).collect();
                    }
                }
            };
            let outcome = run(&corpus, &question, &settings, &work, &progress).await;
            if let Ok(mut runs) = tasks.runs.lock()
                && let Some(t) = runs.get_mut(&tid)
            {
                t.outcome = Some(outcome);
            }
        });
        Ok(id)
    }

    /// The task's state: `Ok(None)` while it runs (with its progress), the
    /// result when done.
    pub(crate) fn poll(&self, id: &str) -> Result<(String, Value), String> {
        let runs = self.runs.lock().map_err(|e| e.to_string())?;
        let t = runs.get(id).ok_or_else(|| {
            format!("no research task `{id}` on this door (tasks last while the door runs)")
        })?;
        let elapsed = t.started.elapsed().as_secs();
        match &t.outcome {
            None => Ok((
                format!(
                    "Research task {id} is running ({elapsed} s so far; {} progress line(s)). Last: {}\nCall `research` again with this `task` to collect the result.",
                    t.lines,
                    if t.last.is_empty() {
                        "starting"
                    } else {
                        &t.last
                    }
                ),
                json!({ "task": id, "state": "running", "corpus": t.corpus, "question": t.question,
                        "elapsed_s": elapsed, "progress_lines": t.lines, "last": t.last, "grade": GRADE }),
            )),
            Some(Ok(v)) => {
                let mut v = v.clone();
                v["task"] = json!(id);
                v["state"] = json!("done");
                Ok((String::new(), v))
            }
            Some(Err(why)) => Err(format!("research task {id} gave no report: {why}")),
        }
    }
}

const USAGE: &str = "usage: ceek-enrich research <corpus> --question <text> [--source record|web] \
[--model <id> --base-url <url>] [--embed-base-url <url>] [--models <file>] \
[--max-rounds <n>] [--search <n>] [--fetch <n>] [--max-calls <n>] [--json]\n\
  the model is the flags, else [research] in the config file; a web run searches with its [search]";

/// `ceek-enrich research`: one run, waited on, its progress on stderr.
pub async fn cli(args: &[String]) -> i32 {
    let mut corpus = None;
    let (mut question, mut model, mut base) = (None, None, None);
    let (mut rounds, mut search, mut fetch) = (DEFAULT_MAX_ROUNDS, DEFAULT_SEARCH, DEFAULT_FETCH);
    let mut as_json = false;
    let mut embed_base = None;
    let mut max_calls = None;
    let mut source = None;
    let mut models = None;
    let mut i = 0;
    while i < args.len() {
        let v = args.get(i + 1);
        match (args[i].as_str(), v) {
            ("--json", _) => {
                as_json = true;
                i += 1;
                continue;
            }
            ("--source", Some(v)) => match Source::parse(v) {
                Ok(s) => source = Some(s),
                Err(e) => {
                    eprintln!("error: {e}\n{USAGE}");
                    return 2;
                }
            },
            ("--models", Some(v)) => models = Some(v.clone()),
            ("--question", Some(v)) => question = Some(v.clone()),
            ("--model", Some(v)) => model = Some(v.clone()),
            ("--base-url", Some(v)) => base = Some(v.clone()),
            ("--embed-base-url", Some(v)) => embed_base = Some(v.clone()),
            ("--max-calls", Some(v)) => {
                let Ok(n) = v.parse::<u32>() else {
                    eprintln!("error: --max-calls takes a count\n{USAGE}");
                    return 2;
                };
                max_calls = Some(n);
            }
            ("--max-rounds" | "--search" | "--fetch", Some(v)) => {
                let Ok(n) = v.parse::<u32>() else {
                    eprintln!("error: {} takes a count\n{USAGE}", args[i]);
                    return 2;
                };
                match args[i].as_str() {
                    "--max-rounds" => rounds = n,
                    "--search" => search = n,
                    _ => fetch = n,
                }
            }
            (a, _) if !a.starts_with("--") && corpus.is_none() => {
                corpus = Some(a.to_string());
                i += 1;
                continue;
            }
            _ => {
                eprintln!("{USAGE}");
                return 2;
            }
        }
        i += 2;
    }
    let (Some(corpus), Some(question)) = (corpus, question) else {
        eprintln!("{USAGE}");
        return 2;
    };
    let view = match crate::full_install::models_view(models.as_deref()) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("error: {e}");
            return 2;
        }
    };
    let mut settings = match settings_from(&view, model, base, embed_base, source) {
        Ok(Some(s)) => s,
        Ok(None) => {
            eprintln!(
                "error: no research model: pass --model and --base-url, or set `model` and `base_url` \
                 under [research] in {}\n{USAGE}",
                view.path.map_or_else(
                    || "the config file".to_string(),
                    |p| p.display().to_string()
                )
            );
            return 2;
        }
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    settings.max_rounds = rounds;
    settings.max_calls = max_calls;
    settings.search = search;
    settings.fetch = fetch;
    if let (Source::Web, Some(w)) = (settings.source, &settings.web) {
        eprintln!(
            "research: searching the web with {}: the run's search queries, formed from the question, go to it",
            w.provider
        );
    }
    let id = crate::door_access::random_hex(8).unwrap_or_else(|_| "cli".into());
    let work = paths::data_root().join("research").join(id);
    eprintln!("research: {corpus}: running the DR in {}", work.display());
    let progress = |line: &str| eprintln!("  dr: {line}");
    match run(&corpus, &question, &settings, &work, &progress).await {
        Ok(out) => {
            if as_json {
                println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
            } else {
                print!("{}", render(&out, u64::MAX / 8));
            }
            0
        }
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_are_the_body_s_two_word_spans_once() {
        let r = "# Title \"not this one\"\n\nThe catalogue says \"struck at Eoforwic\" and “a pellet-in-annulet within”.\nAgain \"struck at Eoforwic,\" and \"one\".\n## Sources\n\"cut section quote\"\n## Findings\n\"after the cut\"\n";
        let q: Vec<String> = quotes(r).into_iter().map(|(q, _)| q).collect();
        assert_eq!(
            q,
            vec![
                "struck at Eoforwic",
                "a pellet-in-annulet within",
                "after the cut"
            ]
        );
    }

    #[test]
    fn only_a_loopback_service_is_this_machine() {
        assert!(loopback("http://127.0.0.1:28081"));
        assert!(loopback("http://localhost:9741/v1"));
        assert!(loopback("http://[::1]:80"));
        assert!(!loopback("http://10.0.0.2:28081"));
        assert!(!loopback("https://api.example.com/v1"));
    }

    #[test]
    fn ansi_colour_is_stripped() {
        assert_eq!(strip_ansi("\u{1b}[2mts\u{1b}[0m WARN x"), "ts WARN x");
    }
}
