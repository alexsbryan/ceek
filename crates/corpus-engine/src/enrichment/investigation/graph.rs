// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/corpus-engine/src/enrichment/investigation/graph.rs@4b029d3d0
//! The investigation graph data model and its JSON persistence — moved to the
//! `corpus-engine-atlas-reader` leaf by fp-67 so read paths reach it without
//! linking the engine.

pub use corpus_engine_atlas_reader::investigation_graph::*; // shim: moved by fp-67
