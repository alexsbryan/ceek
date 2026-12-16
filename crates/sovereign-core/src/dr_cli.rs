// SPDX-License-Identifier: AGPL-3.0-or-later
//! `dr deep-research "<question>" [flags]`: the DR's command line, over
//! `deep_research_cmd::cmd_deep_research` (port-dr). The `dr` binary
//! (`src/bin/dr.rs`) is this function, and so is `ceek-enrich dr`, which ships
//! the DR inside the one release binary (operator, 2026-12-16) while a
//! research run still runs as its own process: `ceek-enrich research` starts
//! `ceek-enrich dr deep-research ...` as a child, as it started `dr` before.
//!
//! New host code, not a lifted file: upstream's verb lives in the svrn
//! dispatcher (`svrn/crates/sovereign-cli/src/main.rs`, the `"deep-research"`
//! arm, lines 1006-1029@4b029d3d0). This is that arm alone: the same verb
//! name, the same default tracing filter (with `sovereign_cli`, the
//! dispatcher's own target, replaced by this binary's), the same exit code.
//! The verb name is kept so upstream's drill scripts drive the `dr` binary
//! through `SOVEREIGN_BIN` unchanged (`scripts/dr-drill.sh`). Any other verb
//! is refused, never routed.

/// Run the DR command line on `args` (the words after `dr`) and return its
/// exit code. Installs the process's tracing subscriber, so a caller that
/// installs its own must not call this in the same process after it.
pub async fn run(args: &[String]) -> u8 {
    match args.first().map(String::as_str) {
        Some("deep-research") => {
            init_tracing("dr=info,sovereign_core::egress=debug");
            let code = crate::deep_research_cmd::cmd_deep_research(&args[1..]).await;
            // Step two: the run's own model cost, one line a caller (the
            // door's `research`, scripts/dr-local.sh) reads off stderr.
            let calls = crate::dr_provider::meter::snapshot();
            eprintln!(
                "dr: model calls {}",
                serde_json::to_string(&calls).unwrap_or_default()
            );
            u8::try_from(code).unwrap_or(1)
        }
        Some(other) => {
            eprintln!(
                "dr: unknown verb {other:?}; the one verb is `deep-research` (dr deep-research --help)"
            );
            2
        }
        None => {
            eprintln!("usage: dr deep-research \"<question>\" [flags] (dr deep-research --help)");
            2
        }
    }
}

/// Upstream's subscriber (`shared/crates/sovereign-cli-base/src/tracing_init.rs`
/// @4b029d3d0): `RUST_LOG` wins, else the default filter; lance's
/// per-open INFO event held at WARN; no target prefix; stderr, so a verb's
/// stdout stays clean.
fn init_tracing(default_filter: &str) {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| default_filter.into())
        .add_directive(
            "lance::dataset_events=warn"
                .parse()
                .expect("static lance directive parses"),
        );
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .with_writer(std::io::stderr)
        .try_init();
}
