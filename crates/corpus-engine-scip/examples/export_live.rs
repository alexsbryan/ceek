// SPDX-License-Identifier: AGPL-3.0-or-later
//! Run the crate's one writer protocol, [`ScipGraph::export_to_live`], over a
//! repository from the command line. This is the same path the daemon's
//! reindexer and `project refresh --local` take upstream: lock, export
//! every available exporter into a staging db, wipe guard, stamp
//! `scip_meta` with the git HEAD, then rename over the live db.
//! (corpus-engine-core, 2026-12-04: not upstream; upstream reaches it only
//! through the daemon and CLI, which are not lifted.)
//!
//! Usage: `export_live <repo-root> <live-db-path> <corpus-id>`
//!
//! The exporters' scratch goes to `tempfile::tempdir()`, so set `TMPDIR` to
//! a directory on disk when `/tmp` is RAM.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::ExitCode;

use corpus_engine_scip::descriptor_kind;
use corpus_engine_scip::scip_export::{check_exporters, ScipProgress};
use corpus_engine_scip::scip_graph::ScipGraph;

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [repo_root, live_path, corpus_id] = args.as_slice() else {
        eprintln!("usage: export_live <repo-root> <live-db-path> <corpus-id>");
        return ExitCode::from(2);
    };
    let repo_root = PathBuf::from(repo_root);
    let live_path = PathBuf::from(live_path);
    // A language with files here but no exporter on PATH reaches only a
    // tracing warning inside export_all; name it on stdout, so the absence
    // is in the run's own record.
    let check = check_exporters(std::slice::from_ref(&repo_root));
    for missing in &check.missing {
        println!(
            "missing {} ({} not found): {}",
            missing.language_id, missing.command, missing.install_hint
        );
    }
    let started = std::time::Instant::now();
    let progress = |event: ScipProgress<'_>| match event {
        ScipProgress::Exporting { language } => eprintln!("exporting {language}"),
        ScipProgress::Ingested {
            language,
            symbols,
            refs,
        } => eprintln!("ingested {language}: {symbols} symbols, {refs} refs"),
        ScipProgress::Skipped { language, reason } => eprintln!("skipped {language}: {reason}"),
    };
    let outcome = ScipGraph::export_to_live(
        &repo_root, None, &live_path, corpus_id, "manual", 0, &progress,
    )
    .await;
    let seconds = started.elapsed().as_secs_f64();
    match outcome {
        Ok(live) => {
            println!(
                "head {}",
                live.head.as_deref().unwrap_or("(not a git root)")
            );
            println!("exported {:?}", live.summary.languages_exported);
            println!(
                "symbols {} refs {}",
                live.summary.total_symbols, live.summary.total_refs
            );
            for skipped in &live.summary.languages_skipped {
                println!("skipped {}: {}", skipped.language, skipped.reason);
            }
            println!("wall {seconds:.1} s");
            match stored_record(&live_path) {
                Ok((omissions, kinds)) => {
                    println!("left out {}", omissions.as_deref().unwrap_or("nothing"));
                    for line in coverage_record(&live_path).unwrap_or_default() {
                        println!("{line}");
                    }
                    for (kind, n) in kinds {
                        println!("kind {kind} {n}");
                    }
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("could not read the stored graph back: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        Err(error) => {
            eprintln!("export failed after {seconds:.1} s: {error}");
            ExitCode::FAILURE
        }
    }
}

/// The stored graph's record of rows left out (`scip_meta`) and its symbols
/// counted by the kind `descriptor_kind` derives from each qualified name.
fn stored_record(
    live_path: &std::path::Path,
) -> rusqlite::Result<(Option<String>, BTreeMap<String, usize>)> {
    let conn = rusqlite::Connection::open_with_flags(
        live_path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?;
    let omissions = conn
        .query_row(
            "SELECT value FROM scip_meta WHERE key = 'last_export_omissions'",
            [],
            |row| row.get::<_, String>(0),
        )
        .ok();
    let mut kinds = BTreeMap::new();
    let mut stmt = conn.prepare("SELECT language, qualified_name FROM symbols")?;
    let rows = stmt.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    for row in rows {
        let (language, name) = row?;
        let kind = format!("{language} {:?}", descriptor_kind(&name));
        *kinds.entry(kind).or_insert(0) += 1;
    }
    Ok((omissions, kinds))
}

/// The stored graph's coverage record: each configuration, and how many
/// tracked files no configuration compiled.
fn coverage_record(live_path: &std::path::Path) -> rusqlite::Result<Vec<String>> {
    let conn = rusqlite::Connection::open_with_flags(
        live_path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?;
    let meta = |key: &str| {
        conn.query_row("SELECT value FROM scip_meta WHERE key = ?", [key], |row| {
            row.get::<_, String>(0)
        })
        .ok()
    };
    let mut lines = Vec::new();
    if let Some(json) = meta("configurations") {
        let configurations: Vec<serde_json::Value> =
            serde_json::from_str(&json).unwrap_or_default();
        for c in configurations {
            lines.push(format!("configuration {c}"));
        }
    }
    if let Some(json) = meta("uncovered_files") {
        let uncovered: Vec<String> = serde_json::from_str(&json).unwrap_or_default();
        lines.push(format!("uncovered tracked files {}", uncovered.len()));
    }
    if let Some(error) = meta("uncovered_files_error") {
        lines.push(format!("uncovered files not listed: {error}"));
    }
    Ok(lines)
}
