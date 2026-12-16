// SPDX-License-Identifier: AGPL-3.0-or-later
//! `ceek-enrich miniature <corpus> --chapters <id,...>`: a small sample of a
//! read, run exactly as `extract` runs it, before the whole read is paid for
//! (operator, 2026-12-01: no sealed hosted run starts until a miniature of it
//! is clean).
//!
//! The corpus's enrichment, index (not its atlas) and recipe are copied into a
//! scratch store, its checkpoint dropped, and this binary's own `extract
//! <corpus> --chapters <id,...> --asker <a>` runs there: the configured
//! daemon, the window settings and `SOVEREIGN_WINDOW_IN_FLIGHT` in the
//! environment, the corpus's `config.json`. Nothing is written to the
//! corpus's store. The scratch copy is removed unless `--keep`.
//!
//! What it reports, as `cec-miniature/1` on stdout:
//! - each document not judged (`not_read`, `could_not_judge`) and why, a
//!   failed chapter's documents counted by its manifest's `window_documents`;
//! - each statement refused, counted by reason (the reason with its quoted
//!   and backticked values blanked, so one rule is one row);
//! - each statement refused for a required field it did not read, by kind
//!   and field;
//! - calls, tokens and cost, per call too, from the token ledger the run
//!   wrote (`_tokens.json`): a cost only from responses that said it;
//! - a projection to the corpus's whole chapter manifest: calls, cost and
//!   wall time at the sample's rate, at the configured count in flight.
//!
//! It exits 1 when any document is unjudged (a failed chapter included), 2
//! when the sample could not run or be read, 0 when it is clean.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

use corpus_engine::enrichment::asker::Asker;
use corpus_engine::enrichment::pipeline::document_read::DocumentReadStatus;
use corpus_engine::enrichment::pipeline::{
    Phase1CheckpointEntry, read_phase1_checkpoint, window_in_flight,
};
use corpus_engine::enrichment::tokens::{TokenSpendRecord, read_token_snapshot};
use serde_json::{Map, Value, json};
use sovereign_enrichment_catalog::paths;

pub const FORMAT: &str = "cec-miniature/1";

const USAGE: &str = "usage: ceek-enrich miniature <corpus> --chapters <id,...> \
     [--asker daemon|recorded|replay|gold] [--scratch <dir>] [--keep]";

/// The prefix of the reason a window read refuses a statement missing a
/// required field with (`window.rs`, `required`).
const REQUIRED_PREFIX: &str = "its required field `";

struct Args {
    corpus: String,
    chapters: Vec<String>,
    asker: Asker,
    scratch: Option<PathBuf>,
    keep: bool,
}

fn parse(args: &[String]) -> Result<Args, String> {
    let corpus = args
        .first()
        .filter(|a| !a.starts_with("--"))
        .ok_or("a corpus id is required")?
        .clone();
    let (mut chapters, mut asker, mut scratch, mut keep) = (None, Asker::default(), None, false);
    let mut i = 1;
    while i < args.len() {
        let value = || {
            args.get(i + 1)
                .cloned()
                .ok_or(format!("{} requires a value", args[i]))
        };
        match args[i].as_str() {
            "--chapters" => {
                let list: Vec<String> = value()?
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect();
                chapters = Some(list);
                i += 2;
            }
            Asker::FLAG => {
                asker = Asker::parse(&value()?)?;
                i += 2;
            }
            "--scratch" => {
                scratch = Some(PathBuf::from(value()?));
                i += 2;
            }
            "--keep" => {
                keep = true;
                i += 1;
            }
            other => return Err(format!("unknown argument `{other}`")),
        }
    }
    let chapters = chapters
        .filter(|c| !c.is_empty())
        .ok_or("--chapters names the sample's windows; none given")?;
    Ok(Args {
        corpus,
        chapters,
        asker,
        scratch,
        keep,
    })
}

pub fn run(args: &[String]) -> i32 {
    let args = match parse(args) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("error: {e}\n{USAGE}");
            return 2;
        }
    };
    match sample(&args) {
        Ok((report, clean)) => {
            println!("{report}");
            if clean { 0 } else { 1 }
        }
        Err(e) => {
            eprintln!("error: miniature of `{}`: {e}", args.corpus);
            2
        }
    }
}

/// Copy the store, run the sample, read what it wrote.
fn sample(args: &Args) -> Result<(Value, bool), String> {
    let corpus = &args.corpus;
    let manifest_path = paths::chapters_manifest_path(corpus);
    let manifest: Value = std::fs::read(&manifest_path)
        .map_err(|e| e.to_string())
        .and_then(|b| serde_json::from_slice(&b).map_err(|e| e.to_string()))
        .map_err(|e| format!("the chapter manifest {}: {e}", manifest_path.display()))?;
    let known: Vec<&str> = manifest["chapters"]
        .as_array()
        .map(|cs| cs.iter().filter_map(|c| c["id"].as_str()).collect())
        .unwrap_or_default();
    let missing: Vec<&str> = args
        .chapters
        .iter()
        .map(String::as_str)
        .filter(|c| !known.contains(c))
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "chapter id(s) not in the manifest: {}",
            missing.join(", ")
        ));
    }

    let parent = args.scratch.clone().unwrap_or_else(std::env::temp_dir);
    std::fs::create_dir_all(&parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    let scratch = tempfile::Builder::new()
        .prefix("cec-miniature-")
        .tempdir_in(&parent)
        .map_err(|e| format!("a scratch store under {}: {e}", parent.display()))?;
    let data = scratch.path().join("data");
    copy_store(corpus, &data)?;

    let log = scratch.path().join("extract.log");
    let exe = std::env::current_exe().map_err(|e| format!("this binary's path: {e}"))?;
    let out = std::fs::File::create(&log).map_err(|e| e.to_string())?;
    let err = out.try_clone().map_err(|e| e.to_string())?;
    let started = Instant::now();
    let status = Command::new(exe)
        .args(["extract", corpus, "--chapters", &args.chapters.join(",")])
        .args([Asker::FLAG, args.asker.label()])
        .env("SOVEREIGN_DATA_DIR", &data)
        .env("SVRNMESH_DATA_DIR", &data)
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(err)
        .status()
        .map_err(|e| format!("running extract: {e}"))?;
    let wall_s = started.elapsed().as_secs_f64();

    let enrichment = data.join("enrichment").join(corpus);
    let entries = read_phase1_checkpoint(&enrichment.join("runs").join("_phase1_checkpoint.jsonl"))
        .map_err(|e| format!("the sample's checkpoint: {e}"))?;
    if entries.is_empty() {
        let text = std::fs::read_to_string(&log).unwrap_or_default();
        let tail: Vec<&str> = text.lines().rev().take(20).collect();
        let tail: Vec<&str> = tail.into_iter().rev().collect();
        return Err(format!(
            "extract exited {:?} and read no chapter:\n{}",
            status.code(),
            tail.join("\n")
        ));
    }
    let tokens = read_token_snapshot(&enrichment.join("_tokens.json"));
    let sample = Sample {
        corpus,
        asker: args.asker,
        asked: &args.chapters,
        in_flight: window_in_flight(),
        wall_s,
        extract_exit: status.code(),
    };
    let (mut report, clean) = report(&sample, &entries, &manifest, tokens.as_ref());
    if args.keep {
        let kept = scratch.keep();
        report["scratch"] = json!(kept.display().to_string());
    }
    Ok((report, clean))
}

/// The corpus's enrichment, its index but the atlas, and its recipe, copied
/// under `data`; the checkpoint dropped, so the sample's is its own.
fn copy_store(corpus: &str, data: &Path) -> Result<(), String> {
    let enrichment = paths::enrichment_root(corpus);
    if !enrichment.is_dir() {
        return Err(format!("no enrichment at {}", enrichment.display()));
    }
    let parts = [
        (enrichment, data.join("enrichment").join(corpus)),
        (paths::index_root(corpus), data.join("indexes").join(corpus)),
        (
            paths::recipes_dir().join(corpus),
            data.join("recipes").join(corpus),
        ),
    ];
    for (from, to) in &parts {
        if from.exists() {
            copy_tree(from, to, &|p| {
                p.parent() == Some(&parts[1].0) && p.file_name() == Some("atlas".as_ref())
            })
            .map_err(|e| format!("copying {} into the scratch store: {e}", from.display()))?;
        }
    }
    let checkpoint = data
        .join("enrichment")
        .join(corpus)
        .join("runs")
        .join("_phase1_checkpoint.jsonl");
    match std::fs::remove_file(&checkpoint) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}

fn copy_tree(from: &Path, to: &Path, skip: &dyn Fn(&Path) -> bool) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let path = entry.path();
        if skip(&path) {
            continue;
        }
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&path, &target, skip)?;
        } else {
            std::fs::copy(&path, &target)?;
        }
    }
    Ok(())
}

/// What the sample was.
pub(crate) struct Sample<'a> {
    pub corpus: &'a str,
    pub asker: Asker,
    pub asked: &'a [String],
    pub in_flight: usize,
    pub wall_s: f64,
    pub extract_exit: Option<i32>,
}

/// A refusal reason with its quoted values blanked: one rule, one row.
fn reason_rule(reason: &str) -> String {
    let mut out = String::with_capacity(reason.len());
    let mut open: Option<char> = None;
    for c in reason.chars() {
        match open {
            Some(close) if c == close => {
                out.push('_');
                out.push(c);
                open = None;
            }
            Some(_) => {}
            None if c == '`' || c == '"' => {
                out.push(c);
                open = Some(c);
            }
            None => out.push(c),
        }
    }
    if let Some(close) = open {
        out.push('_');
        out.push(close);
    }
    out
}

fn ratio(n: f64, d: f64) -> Option<f64> {
    (d > 0.0).then(|| n / d)
}

/// The report of a sample from its checkpoint, the corpus's manifest and its
/// token ledger, and whether it is clean (every document judged).
pub(crate) fn report(
    sample: &Sample<'_>,
    entries: &[Phase1CheckpointEntry],
    manifest: &Value,
    tokens: Option<&TokenSpendRecord>,
) -> (Value, bool) {
    let chapters_in_manifest = manifest["chapters"].as_array().map_or(0, Vec::len);
    let window_documents = |id: &str| -> Option<u64> {
        manifest["chapters"]
            .as_array()?
            .iter()
            .find(|c| c["id"] == id)?
            .pointer("/metadata/window_documents")?
            .as_str()?
            .parse()
            .ok()
    };

    let mut failed = Vec::new();
    let mut unjudged = Vec::new();
    let (mut documents, mut judged, mut read_chapters) = (0u64, 0u64, 0u64);
    let mut refused: std::collections::BTreeMap<String, u64> = Default::default();
    let mut required: std::collections::BTreeMap<(String, String), u64> = Default::default();
    let mut refused_total = 0u64;
    for entry in entries {
        match entry {
            Phase1CheckpointEntry::Failure {
                chapter_id,
                failure,
            } => {
                let n = window_documents(chapter_id);
                documents += n.unwrap_or(0);
                failed.push(json!({
                    "chapter": chapter_id,
                    "kind": failure.failure_kind,
                    "reason": failure.reason,
                    "documents": n,
                }));
                unjudged.push(json!({
                    "chapter": chapter_id,
                    "documents": n,
                    "status": "chapter_failed",
                    "reason": failure.reason,
                }));
            }
            Phase1CheckpointEntry::Success {
                chapter_id,
                extracted,
            } => {
                read_chapters += 1;
                let read = extracted
                    .section_extraction
                    .as_ref()
                    .and_then(|s| s.document_read.as_ref());
                let Some(read) = read else {
                    continue;
                };
                for o in &read.documents {
                    documents += 1;
                    match o.status {
                        DocumentReadStatus::NotRead | DocumentReadStatus::CouldNotJudge => {
                            unjudged.push(json!({
                                "chapter": chapter_id,
                                "document": o.document_id,
                                "status": o.status,
                                "reason": o.reason,
                            }));
                        }
                        _ => judged += 1,
                    }
                    for r in &o.refused {
                        refused_total += 1;
                        *refused.entry(reason_rule(&r.reason)).or_default() += 1;
                        if let Some(rest) = r.reason.strip_prefix(REQUIRED_PREFIX) {
                            let field = rest.split('`').next().unwrap_or_default();
                            *required
                                .entry((r.kind.clone(), field.to_string()))
                                .or_default() += 1;
                        }
                    }
                }
            }
        }
    }
    let asked: Vec<&str> = sample.asked.iter().map(String::as_str).collect();
    let answered: Vec<&str> = entries
        .iter()
        .map(Phase1CheckpointEntry::chapter_id)
        .collect();
    let unanswered: Vec<&&str> = asked.iter().filter(|c| !answered.contains(c)).collect();
    for c in &unanswered {
        let n = window_documents(c);
        documents += n.unwrap_or(0);
        unjudged.push(json!({
            "chapter": c, "documents": n, "status": "chapter_not_reached",
            "reason": "the sample's extract ended before this chapter's turn",
        }));
    }

    let mut by_status: Map<String, Value> = Map::new();
    for u in &unjudged {
        let key = u["status"].as_str().unwrap_or("?").to_string();
        let n = u["documents"].as_u64().unwrap_or(1);
        let slot = by_status.entry(key).or_insert(json!(0));
        *slot = json!(slot.as_u64().unwrap_or(0) + n);
    }
    let unjudged_documents: u64 = by_status.values().filter_map(Value::as_u64).sum();

    let windows = asked.len() as f64;
    let total = chapters_in_manifest as f64;
    let calls = tokens.map_or(0, |t| t.calls) as f64;
    let cost = tokens.and_then(|t| t.cost_usd);
    let per_call = |n: u64| ratio(n as f64, calls);
    let projection = json!({
        "chapters": chapters_in_manifest,
        "in_flight": sample.in_flight,
        "calls": ratio(calls * total, windows).map(f64::round),
        "cost_usd": cost.and_then(|c| ratio(c * total, windows)),
        "wall_s": ratio(sample.wall_s * total, windows),
        "basis": "the sample's rate per window (its calls, cost and wall time over its windows) \
                  times the manifest's chapters; the wall time is the sample's own at this count \
                  in flight, so a sample smaller than the count in flight under-uses it",
    });
    let clean = unjudged.is_empty();
    let report = json!({
        "format": FORMAT,
        "corpus": sample.corpus,
        "asker": sample.asker.label(),
        "in_flight": sample.in_flight,
        "chapters": {
            "asked": asked.len(),
            "read": read_chapters,
            "failed": failed,
        },
        "documents": {
            "total": documents,
            "judged": judged,
            "unjudged": unjudged_documents,
            "unjudged_by_status": by_status,
            "unjudged_list": unjudged,
        },
        "refused": {
            "total": refused_total,
            "by_reason": refused.iter().map(|(r, n)| json!({"reason": r, "count": n})).collect::<Vec<_>>(),
        },
        "missing_required": {
            "total": required.values().sum::<u64>(),
            "by_field": required.iter().map(|((k, f), n)| json!({"kind": k, "field": f, "count": n})).collect::<Vec<_>>(),
        },
        "calls": match tokens {
            Some(t) => json!({
                "calls": t.calls,
                "prompt_tokens": t.prompt_tokens,
                "completion_tokens": t.completion_tokens,
                "total_tokens": t.total_tokens,
                "calls_with_cost": t.calls_with_cost,
                "cost_usd": t.cost_usd,
                "per_call": {
                    "prompt_tokens": per_call(t.prompt_tokens),
                    "completion_tokens": per_call(t.completion_tokens),
                    "cost_usd": t.cost_usd.and_then(|c| ratio(c, t.calls_with_cost as f64)),
                },
            }),
            None => json!({"calls": 0, "absent": "the sample wrote no token ledger"}),
        },
        "wall_s": sample.wall_s,
        "projection": projection,
        "extract_exit": sample.extract_exit,
        "clean": clean,
    });
    (report, clean)
}

#[cfg(test)]
#[path = "miniature_tests.rs"]
mod tests;
