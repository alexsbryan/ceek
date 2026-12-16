// SPDX-License-Identifier: AGPL-3.0-or-later
//! `ceek`: the release binary. `ceek dr ...` is the deep-research system's
//! command line (sovereign_core::dr_cli); every other verb is the evidence
//! engine's (ceek_enrich::run), told that this program runs the DR under
//! `dr`, so its `research` starts `ceek dr deep-research ...` as a child
//! process. Nothing else lives here.

use std::process::ExitCode;

/// The verb the deep-research command line answers to.
const DR_VERB: &str = "dr";

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some(DR_VERB) {
        // The DR installs its own tracing subscriber, so it is dispatched
        // before the engine installs one.
        return ExitCode::from(sovereign_core::dr_cli::run(&args[1..]).await);
    }
    ceek_enrich::run(Some(DR_VERB)).await
}
