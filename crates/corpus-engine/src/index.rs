// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/corpus-engine/src/index/mod.rs@4b029d3d0
//! `index` — the retrieval read-port surface, DEFINED in the `corpus-index`
//! leaf and re-exported here at its historical `crate::index::*` paths
//! (upstream's own shim line, verbatim).
//!
//! Upstream this module also carries `field_skeleton` (JSON IO over an index
//! directory) and `raptor` (the RAPTOR summary ANN table, which names
//! `crate::enrichment`/`crate::atlas_context`). `field_skeleton` landed with
//! port-tests-restore-engine (parquet_ingest_e2e reads through it); `raptor`
//! lands with the row that reaches it — every absent module is the record.

pub mod field_skeleton;

pub use corpus_index::index::*; // shim: moved by domains REVIEW-build-index-read-port
