// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/understanding-atlas/src/lib.rs@4b029d3d0
//! Arithmetic over the language — the typed-query slice.
//!
//! Campaign record (lift-atlas; queue.toml `lift_atlas`): the crate's live
//! slice is the typed query — `atlas_traversal::{classifier,engine,typed*,
//! spans,brief}` — and the pure `enrichment::{atlas,ontology}` surface those
//! files reach (`brief` rides as closure: the atlas reader's
//! `render_call_chain_brief` reaches `brief::depth_frame_records`). Cut with
//! the row: `meta_atlas/` (the old meta atlas — LIVE_INVENTORY §2).
//!
//! Upstream `lib.rs` re-exported four engine-leaf shims (`corpus_index::
//! {error,types}`, `::oplog`, `understanding_vocab::canonical as
//! atlas_canonical`, `articulation`) so batch-moved pure files reached them
//! at `crate::` paths. No kept module reaches those four — the grep is in the
//! row's ports.py comment — so the only shim the record carries is the one
//! the kept files DO name: the atom-kind taxonomy.

// The atom-kind taxonomy (`EnrichmentDepth`, `EntityType`, …). The pure files
// historically reached it through `crate::enrichment::pipeline::atlas`, a
// corpus-engine module that merely re-exports the language; the batch rows
// repoint those reaches here (`crate::taxonomy::*`) so the pure tier names the
// language directly. `dm-understanding-pure-1`, ralph/DECISIONS.md.
pub use understanding_vocab::taxonomy;

pub mod atlas_traversal;
pub mod enrichment;

#[cfg(test)]
mod tests {
    /// The record is a claim: the shim resolves and the pure surfaces
    /// re-export what the kept files reach. Failing input: a shim renamed
    /// away or a `understanding-vocab` re-export that no longer exists.
    /// (Upstream's `engine_leaf_shims_resolve` asserted the four
    /// engine-leaf shims; those are cut here — see the module doc.)
    #[test]
    fn record_shims_resolve() {
        let _atom: Option<crate::enrichment::atlas::AtomEnvelope> = None;
        let _depth: Option<crate::taxonomy::EnrichmentDepth> = None;
        let _fold: fn(&str) -> String = crate::enrichment::atlas::fold;
    }
}
