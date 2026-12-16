// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai svrn/crates/sovereign-daemon/src/routes_internal/mod.rs@4b029d3d0
//! Internal API surface (port 9742, peer-reachable). Façade module — handlers
//! live in endpoint-scoped submodules; this file re-exports them so
//! `server.rs` and the integration tests keep their existing import
//! paths.
//!
//! Campaign record (port-corpus-routes): the install path the OICP routes
//! share — `corpus_attempt`, `corpus_install` and `corpus_ingest`'s
//! `progress_fraction` — and `ErrorBody`. The port mounts no internal
//! router (docs/LIFT_PLAN.md §0): the other submodules (atlas and
//! enrichment status, client tokens, collaborate, grants, queue, sync,
//! replay, knowledge fan-out, mesh admin, newsworthy, peer preference,
//! pause, scheduling) and the partition wire types are the mesh's and the
//! desktop's, and are not lifted.

use serde::Serialize;

mod corpus_attempt;
mod corpus_ingest;
mod corpus_install;

pub use corpus_install::{
    corpus_install, install_status, spawn_corpus_install, spawn_install, InstallRequest,
    InstallResponse, InstallSource,
};
// Crate-internal: the OICP ingest routes (`routes_oicp_ingest`) reuse the
// same progress→fraction projection so the two surfaces can't diverge.
pub(crate) use corpus_ingest::progress_fraction;

#[derive(Debug, Serialize)]
pub struct ErrorBody {
    pub error: String,
}
