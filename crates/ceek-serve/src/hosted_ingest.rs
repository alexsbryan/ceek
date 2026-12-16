// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai svrn/crates/sovereign-daemon/src/hosted_ingest.rs@4b029d3d0
//! The ingest program's faces, composed into this process by a distribution
//! (pb-ingest-dial-tools-close, pb-ingest-dial-daemon; FIVE_PROGRAMS §2c).
//!
//! Campaign record (port-corpus-routes): `NO_INGEST` only, the refusal the
//! corpus routes answer when no engine is held. ceek-serve is handed its
//! engine at start (`state::AppState::assemble`); upstream's `IngestHost`,
//! `IngestMount` and `HostedIngest` compose one into the daemon and are not
//! lifted.

/// Why an ingest route refuses on svrn alone. The prefix is the one these
/// routes answered with before ingest left the daemon, so a caller matching
/// it still does; the rest names the program (pb-ingest-dial-daemon).
pub const NO_INGEST: &str = "no corpus engine available on this node: no ingest program is \
                             composed in this process (the stock binary, `svrn daemon`, composes it)";
