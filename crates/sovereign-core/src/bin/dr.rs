// SPDX-License-Identifier: AGPL-3.0-or-later
//! `dr deep-research "<question>" [flags]`: the DR's own binary, which is
//! `sovereign_core::dr_cli::run` (also `ceek-enrich dr`, the one the
//! release ships). The drill scripts drive this binary through
//! `SOVEREIGN_BIN` (`scripts/dr-drill.sh`).

use std::process::ExitCode;

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    ExitCode::from(sovereign_core::dr_cli::run(&args).await)
}
