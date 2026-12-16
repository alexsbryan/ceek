// SPDX-License-Identifier: AGPL-3.0-or-later
//! Campaign record (lift-dr): the `sovereign-tools-base` slice the DR's
//! port reaches — `web::search` (the orchestrator, the backend trait and
//! registry, the configured-backend derivation, the concrete backends and
//! the asset search) and `web::extract` (the capped fetch+extract the
//! loop's fetch leg calls). Upstream the crate is the pure workflow-tool
//! leaf (shell, file/json/csv/zip, rag, MCP client); the rest of those
//! modules are the row's named cut, each returning with the row that lifts
//! its consumer. The inventory's rule for this family is "lift the slices,
//! not the crates" (LIVE_INVENTORY §2).
//!
//! cec-rc1-reach adds `local_corpus::extract_stage`'s text half, forward
//! from upstream `sovereign-tools` (the operator placed it in this crate
//! rather than a new one): the per-format readers ceek-serve registers as
//! the engine's `pdf`, `epub` and `docx` custom extractors.

pub mod local_corpus {
    //! Upstream's `local_corpus` is the watched-folder manager; only its
    //! extraction stage is here.
    pub mod extract_stage;
}
pub mod web;
