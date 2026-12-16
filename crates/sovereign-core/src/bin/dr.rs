// SPDX-License-Identifier: AGPL-3.0-or-later
//! `dr deep-research "<question>" [flags]` — the DR's own binary over
//! `sovereign_core::deep_research_cmd::cmd_deep_research` (port-dr).
//!
//! New host code, not a lifted file: upstream's verb lives in the svrn
//! dispatcher (`svrn/crates/sovereign-cli/src/main.rs`, the `"deep-research"`
//! arm, lines 1006-1029@4b029d3d0). This main is that arm alone: the same
//! verb name, the same default tracing filter (with `sovereign_cli`, the
//! dispatcher's own target, replaced by this binary's), the same exit code.
//! The verb name is kept so upstream's drill scripts drive this binary
//! through `SOVEREIGN_BIN` unchanged (`scripts/dr-drill.sh`). Any other verb
//! is refused, never routed.

use std::process::ExitCode;

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("deep-research") => {
            init_tracing("dr=info,sovereign_core::egress=debug");
            let code = sovereign_core::deep_research_cmd::cmd_deep_research(&args[1..]).await;
            // Step two: the run's own model cost, one line a caller (the
            // door's `research`, scripts/dr-local.sh) reads off stderr.
            let calls = sovereign_core::dr_provider::meter::snapshot();
            eprintln!(
                "dr: model calls {}",
                serde_json::to_string(&calls).unwrap_or_default()
            );
            ExitCode::from(u8::try_from(code).unwrap_or(1))
        }
        Some(other) => {
            eprintln!("dr: unknown verb {other:?}; the one verb is `deep-research` (dr deep-research --help)");
            ExitCode::from(2)
        }
        None => {
            eprintln!("usage: dr deep-research \"<question>\" [flags] (dr deep-research --help)");
            ExitCode::from(2)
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
