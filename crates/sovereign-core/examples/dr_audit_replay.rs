// SPDX-License-Identifier: AGPL-3.0-or-later
//! Replay a finished deep-research run's report audit on its frozen inputs
//! (step two, dr-lean; new code, not lifted).
//!
//!   dr_audit_replay <run-dir> <out.json> [--limit <n>] [--only-supported]
//!
//! Reads the run's `compose-input.json` (the merged evidence window the
//! report was composed and audited over), `verdict-set.json` (the audited
//! claims, in audit order) and `charter.json` (the containment settings),
//! and judges every claim again with `assess_claim` over that window: the
//! report audit with the writer held fixed, so two audit policies are
//! compared on the same claims rather than on two drafts of a stochastic
//! writer. The model service is the run's (SOVEREIGN_DAEMON_URL,
//! SOVEREIGN_DR_EMBED_URL, SOVEREIGN_DR_MODEL_LOCUS; the models are named by
//! DR_REPLAY_MODEL and DR_REPLAY_EMBED_MODEL, never defaulted). The audit's
//! own switches (SOVEREIGN_DR_AUDIT_*) are read as in a run.
//!
//! `--witness-only` runs only the containment witness (one extraction call a
//! claim, none for a claim with an untraced figure) and writes, per claim, the
//! chunks it cites, its untraced figures, the extracted specifics, and whether
//! each specific is found in the cited chunks and in the whole window: the
//! figure trace's record, read without the judges.
//!
//! `--one-document <url>` gives every estate chunk of a run that predates
//! the locator's document fragment that document as its origin (for a record
//! known to be one document).
//!
//! `--split <composed.md>` runs only the claim splitter over that text and
//! writes the claims, one a line: no model, no run files read.
//!
//! `--handles-only` runs only the ref-required stage (citation handles and
//! the window chunks they name) over the run's claims: no model.
//!
//! `--only-supported` replays only the claims the run bound at least one
//! origin for: the ones a binder change can cost. The others are left out and
//! counted in the output, never silently.
//!
//! Writes `<out.json>`: the replayed verdict set, each claim beside the
//! verdict the run gave it, and the replay's model calls by step.

use std::path::PathBuf;

use dr_core::deep_research::audit::{
    assess_claim, resolve_handles, run_tau, split_claims, AuditChunk, SpanCache,
};
use dr_core::deep_research::call_stage;
use dr_core::deep_research::containment::{citation_handles, ContainmentConfig};
use dr_core::deep_research::icd::{ComposeInput, VerdictSet};
use dr_core::deep_research::render::final_claims;
use dr_core::oicp::ShardingPrivacy;

fn need(name: &str) -> String {
    std::env::var(name)
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| {
            eprintln!("dr_audit_replay: {name} is not set (the replay defaults no model)");
            std::process::exit(2)
        })
}

fn read<T: serde::de::DeserializeOwned>(dir: &std::path::Path, name: &str) -> T {
    let path = dir.join(name);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        eprintln!("dr_audit_replay: {}: {e}", path.display());
        std::process::exit(3)
    });
    serde_json::from_str(&text).unwrap_or_else(|e| {
        eprintln!("dr_audit_replay: {}: {e}", path.display());
        std::process::exit(3)
    })
}

#[tokio::main]
async fn main() {
    // The audit's own lines (the binder's per-claim record) are the replay's
    // evidence: RUST_LOG, else the audit's target at info, on stderr.
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "warn,deep_research=info".into()),
        )
        .with_target(false)
        .with_writer(std::io::stderr)
        .try_init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 2 {
        eprintln!("usage: dr_audit_replay <run-dir> <out.json> [--limit <n>]");
        std::process::exit(2);
    }
    let dir = PathBuf::from(&args[0]);
    let out = PathBuf::from(&args[1]);
    let limit = args
        .iter()
        .position(|a| a == "--limit")
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse::<usize>().ok());
    let only_supported = args.iter().any(|a| a == "--only-supported");
    // `--split <composed.md>`: the claim splitter alone, no model. Writes the
    // claims the report audit would judge from that text, one a line, so a
    // splitter change is measured on a run's own composed report.
    if let Some(md) = args
        .iter()
        .position(|a| a == "--split")
        .and_then(|i| args.get(i + 1))
    {
        let text = std::fs::read_to_string(md).unwrap_or_else(|e| {
            eprintln!("dr_audit_replay: {md}: {e}");
            std::process::exit(3)
        });
        let claims = split_claims(&text);
        let lines: Vec<String> = claims.iter().map(|c| c.replace('\n', " ")).collect();
        std::fs::write(&out, lines.join("\n") + "\n")
            .unwrap_or_else(|e| eprintln!("dr_audit_replay: {}: {e}", out.display()));
        eprintln!("dr_audit_replay: {} claims split from {md}", claims.len());
        return;
    }
    let compose: ComposeInput = read(&dir, "compose-input.json");
    let verdicts: VerdictSet = read(&dir, "verdict-set.json");
    let charter: serde_json::Value = read(&dir, "charter.json");
    let containment = ContainmentConfig {
        extraction_max_tokens: charter["charter"]["containment"]["extraction_max_tokens"]
            .as_u64()
            .expect("charter names extraction_max_tokens") as u32,
        specifics_max: charter["charter"]["containment"]["specifics_max"]
            .as_u64()
            .expect("charter names specifics_max") as usize,
    };
    // `--one-document <url>`: a run that predates the locator's document
    // fragment (`estate:<corpus>:<chunk>#<document>`) gives each estate chunk
    // that document, so the audit counts origins by document as a run now
    // does. Only for a record known to be one document (checked against its
    // documents table); the replay names the substitution in its output.
    let one_document = args
        .iter()
        .position(|a| a == "--one-document")
        .and_then(|i| args.get(i + 1))
        .cloned();
    let window = compose.window;
    // As the controller's `audit_chunks`.
    let chunks: Vec<AuditChunk> = window
        .chunks
        .iter()
        .map(|c| AuditChunk {
            id: c.id.clone(),
            content: c.content.clone(),
            custody_known: c.provenance_class == "known",
            source_url: match &one_document {
                Some(doc) if c.source_url.starts_with("estate:") && !c.source_url.contains('#') => {
                    format!("{}#{doc}", c.source_url)
                }
                _ => c.source_url.clone(),
            },
        })
        .collect();

    if args.iter().any(|a| a == "--handles-only") {
        handles_only(&verdicts, &chunks, &out);
        return;
    }
    let model = need("DR_REPLAY_MODEL");
    let embed_model = need("DR_REPLAY_EMBED_MODEL");
    let endpoint = sovereign_core::deep_research::launch::daemon_endpoint().unwrap_or_else(|e| {
        eprintln!("dr_audit_replay: {e}");
        std::process::exit(2)
    });
    let provider =
        sovereign_core::deep_research::launch::judged_provider(&endpoint, &model, &embed_model)
            .unwrap_or_else(|e| {
                eprintln!("dr_audit_replay: {e}");
                std::process::exit(2)
            });

    if args.iter().any(|a| a == "--witness-only") {
        witness_only(&provider, &verdicts, &chunks, &containment, &out, limit).await;
        return;
    }
    let tau = run_tau();
    let spans = SpanCache::default();
    let claims: Vec<_> = verdicts
        .claims
        .iter()
        .filter(|c| {
            !only_supported
                || c.corroboration
                    .as_ref()
                    .is_some_and(|k| !k.origins.is_empty())
        })
        .take(limit.unwrap_or(usize::MAX))
        .collect();
    let left_out = verdicts.claims.len() - claims.len();
    let started = std::time::Instant::now();
    let mut audits = Vec::with_capacity(claims.len());
    for c in &claims {
        let a = call_stage::scope(
            "report_audit",
            assess_claim(
                &provider,
                &c.text,
                &chunks,
                &containment,
                ShardingPrivacy::LocalOnly,
                tau,
                &spans,
            ),
        )
        .await;
        audits.push(a);
    }
    let replayed = final_claims(&audits, &window);
    let rows: Vec<serde_json::Value> = replayed
        .iter()
        .zip(&claims)
        .zip(&audits)
        .map(|((r, was), a)| {
            serde_json::json!({
                "text": r.text,
                "run_status": was.status,
                "status": r.status,
                "run_citations": was.citations.len(),
                "citations": r.citations.len(),
                "reason": a.reason,
                "origins": a.corroboration.as_ref().map(|k| k.origins.clone()),
            })
        })
        .collect();
    let changed = rows
        .iter()
        .filter(|r| r["run_status"] != r["status"])
        .count();
    let calls = sovereign_core::dr_provider::meter::snapshot();
    let report = serde_json::json!({
        "run_dir": dir,
        "claims": rows.len(),
        "left_out": left_out,
        "only_supported": only_supported,
        "one_document": one_document,
        "status_changed": changed,
        "wall_s": started.elapsed().as_secs_f64(),
        "model_calls": calls,
        "rows": rows,
    });
    std::fs::write(
        &out,
        serde_json::to_string_pretty(&report).unwrap_or_default(),
    )
    .unwrap_or_else(|e| eprintln!("dr_audit_replay: {}: {e}", out.display()));
    eprintln!(
        "dr_audit_replay: {} claims, {} changed status, {:.0}s; model calls {}",
        rows.len(),
        changed,
        started.elapsed().as_secs_f64(),
        serde_json::to_string(&calls).unwrap_or_default()
    );
}

/// `--handles-only`: the ref-required stage alone, no model. Per claim, the
/// handles the audit now reads in it and the window chunks they name, beside
/// the run's flag, so a change to the citation grammar is counted on a run's
/// own claims.
fn handles_only(verdicts: &VerdictSet, chunks: &[AuditChunk], out: &std::path::Path) {
    let (mut none, mut unresolved, mut resolved) = (0usize, 0usize, 0usize);
    let mut rows = Vec::new();
    for c in &verdicts.claims {
        let handles = citation_handles(&c.text);
        let (referenced, missing) = resolve_handles(&handles, chunks);
        let now = if handles.is_empty() {
            none += 1;
            "no handle"
        } else if !missing.is_empty() {
            unresolved += 1;
            "unresolved"
        } else {
            resolved += 1;
            "resolved"
        };
        rows.push(serde_json::json!({
            "text": c.text,
            "run_flag": c.flag,
            "now": now,
            "handles": handles,
            "referenced": referenced,
            "unresolved": missing,
        }));
    }
    let report = serde_json::json!({
        "claims": rows.len(),
        "no_handle": none,
        "unresolved": unresolved,
        "resolved": resolved,
        "rows": rows,
    });
    std::fs::write(
        out,
        serde_json::to_string_pretty(&report).unwrap_or_default(),
    )
    .unwrap_or_else(|e| eprintln!("dr_audit_replay: {}: {e}", out.display()));
    eprintln!(
        "dr_audit_replay: {} claims: {resolved} resolved, {unresolved} unresolved, {none} with no handle",
        rows.len()
    );
}

async fn witness_only(
    provider: &std::sync::Arc<dyn dr_core::traits::InferenceProvider>,
    verdicts: &VerdictSet,
    chunks: &[AuditChunk],
    containment: &ContainmentConfig,
    out: &std::path::Path,
    limit: Option<usize>,
) {
    use dr_core::deep_research::containment as c;
    let all: Vec<String> = chunks.iter().map(|k| k.content.clone()).collect();
    let mut rows = Vec::new();
    for v in verdicts.claims.iter().take(limit.unwrap_or(usize::MAX)) {
        let handles = c::citation_handles(&v.text);
        let cited: Vec<&AuditChunk> = chunks
            .iter()
            .filter(|k| handles.iter().any(|h| h == &k.id || h == &k.source_url))
            .collect();
        let ref_texts: Vec<String> = cited.iter().map(|k| k.content.clone()).collect();
        let untraced = c::missing_claim_figures(&v.text, &ref_texts);
        let untraced_window = c::missing_claim_figures(&v.text, &all);
        let w = if ref_texts.is_empty() || !untraced.is_empty() {
            None
        } else {
            Some(
                call_stage::scope(
                    "witness_only",
                    c::containment_witness(
                        provider,
                        &v.text,
                        &ref_texts,
                        containment,
                        ShardingPrivacy::LocalOnly,
                    ),
                )
                .await,
            )
        };
        let specifics: Vec<serde_json::Value> = w
            .as_ref()
            .map(|w| {
                w.specifics
                    .iter()
                    .map(|s| {
                        serde_json::json!({
                            "specific": s,
                            "in_cited": c::witness_presence(std::slice::from_ref(s), &ref_texts),
                            "in_window": c::witness_presence(std::slice::from_ref(s), &all),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        rows.push(serde_json::json!({
            "text": v.text,
            "run_status": v.status,
            "flag": v.flag,
            "cited": cited.iter().map(|k| k.id.clone()).collect::<Vec<_>>(),
            "untraced": untraced,
            "untraced_in_window": untraced_window,
            "witness_ran": w.as_ref().map(|w| w.ran),
            "all_absent": w.as_ref().map(|w| w.all_absent),
            "witness_reason": w.as_ref().and_then(|w| w.reason.clone()),
            "specifics": specifics,
        }));
    }
    let calls = sovereign_core::dr_provider::meter::snapshot();
    let report = serde_json::json!({ "claims": rows.len(), "model_calls": calls, "rows": rows });
    std::fs::write(
        out,
        serde_json::to_string_pretty(&report).unwrap_or_default(),
    )
    .unwrap_or_else(|e| eprintln!("dr_audit_replay: {}: {e}", out.display()));
    eprintln!("dr_audit_replay: witness-only, {} claims", rows.len());
}
