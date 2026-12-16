// SPDX-License-Identifier: AGPL-3.0-or-later
//! The `ceek-enrich` development binary: the library's command line. The
//! release ships `ceek` (crates/ceek), the same command line with the
//! deep-research system's bundled beside it.

use std::process::ExitCode;

#[tokio::main]
async fn main() -> ExitCode {
    ceek_enrich::run(None).await
}
