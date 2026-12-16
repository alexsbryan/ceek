// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/corpus-engine/src/enrichment/atlas/analysis/sec_facts/mod.rs@4b029d3d0
//! SEC typed-fact store. The store, its lookups, derivations and coverage are
//! the atlas-reader leaf's (`corpus_engine_atlas_reader::sec_facts`), so a read
//! path answers from it without the engine (pb-ingest-dial-tools); re-exported
//! here at the historical path. What stays is the recipe half of discovery:
//! which corpora's recipes DECLARE the store authoritative.
//!
//! Campaign cut (port-tests-restore-engine): the atlas-reader's `sec_facts`
//! store is not lifted (p3 analysis; PORT_INVENTORY `sec_facts/`), so the
//! re-export shim and the two store wrappers are cut — see `discovery`.

mod discovery;

pub use discovery::recipe_authority_tool;
