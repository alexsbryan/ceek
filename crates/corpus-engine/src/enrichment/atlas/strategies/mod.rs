// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai upstream/ingest/crates/corpus-engine/src/enrichment/atlas/strategies/mod.rs@4b029d3d0
//! `AtlasIngestion` implementations.
//!
//! Each module here defines one strategy and a `register_into` hook
//! that the registry calls. Strategies stay self-contained — registry
//! itself imports nothing strategy-specific beyond the trait.

// Code-corpus branch of structure_first. Upstream gates it on the
// `treesitter` feature (walkdir + scip_graph). Campaign cut, named
// (lift-build): the code strategy IS the old code-intel vertical
// (LIVE_INVENTORY §2/E1 — "not lifted, not core"); the campaign
// corpus-engine carries no `treesitter` feature and the build crate's
// manifest drops the upstream `features = ["treesitter"]` for the same
// reason. It returns with E1's source-pack row.
// #[cfg(feature = "treesitter")]
// pub mod code_walk;
pub mod newsworthy_events;
pub mod structure_first;
