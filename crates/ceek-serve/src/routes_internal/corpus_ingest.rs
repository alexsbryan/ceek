// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai svrn/crates/sovereign-daemon/src/routes_internal/corpus_ingest.rs@4b029d3d0
//! Local corpus ingest lifecycle endpoints.
//!
//! Campaign record (port-corpus-routes): `progress_fraction` only, which
//! the OICP progress route projects through. The internal lifecycle routes
//! (status, progress, pause, cancel, expand, the canonical stream) are not
//! mounted on ceek-serve (no internal router) and are not lifted.

pub(crate) fn progress_fraction(
    progress: &corpus_index::ingest_port::ingest_progress::IngestProgress,
) -> Option<f32> {
    use corpus_index::ingest_port::ingest_progress::IngestProgress as P;
    match progress {
        P::Downloading { percent, .. } => Some((*percent / 100.0).clamp(0.0, 1.0)),
        P::Embedding {
            chunks_embedded,
            total,
            ..
        } if *total > 0 => Some(((*chunks_embedded as f32) / (*total as f32)).clamp(0.0, 1.0)),
        P::Indexing {
            chunks_indexed,
            total,
        } if *total > 0 => Some(((*chunks_indexed as f32) / (*total as f32)).clamp(0.0, 1.0)),
        // Rebuild is one-shot — show as in-flight (0.5) so the bar
        // doesn't snap from full back to empty between Indexing and
        // Complete during an expansion.
        P::OptimizingIndex { .. } => Some(0.5),
        // Enrichment phase events surface a sub-fraction when the
        // underlying phase reports one (Phase 1b batches, clustering
        // milestone). Otherwise we leave it None — the desktop falls
        // back to the per-phase label rather than rendering a static
        // bar position.
        P::Enriching { fraction, .. } => *fraction,
        P::Complete { .. } => Some(1.0),
        _ => None,
    }
}
