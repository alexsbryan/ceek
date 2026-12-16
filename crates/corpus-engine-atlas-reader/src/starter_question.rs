// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai shared/crates/sovereign-contracts/src/daemon_wire/enrich.rs@4b029d3d0 (the home moved — see the campaign note below)
//! The starter-question wire shape, re-homed out of `sovereign-contracts`.
//!
//! # Campaign note (lift-atlas)
//!
//! Upstream's host is `sovereign-contracts`, which the campaign does not lift
//! as a crate of its own (LIVE_INVENTORY §2: lift the slices, not the
//! crates). The slice's one contract reach was `ports.rs`'s
//! `AtlasPort::starter_questions` return row; the same re-home reasoning as
//! lift-engine's `embed_quirks` (to `oicp-types`) and lift-index's
//! `IngestProgress` (to its consumer crate) puts the shape beside its only
//! consumer. `EnrichedCorpusSummary`, the file's other struct, has no
//! consumer in the slice — its absence here is the record. The line's wire
//! crate is the re-home row (LIFT_PLAN L2).

use serde::{Deserialize, Serialize};

/// One starter question mined from a corpus's Question atoms by
/// `corpus_engine::enrichment::atlas::analysis::starter_questions`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StarterQuestion {
    /// The question text, normalised to end in `?`.
    pub text: String,
    /// The Question atom it came from.
    pub atom_id: String,
    /// The section (`raised_at[0].chunk_id`) it was raised in, when known.
    pub source_section: Option<String>,
    /// `thematic` | `interpretive` | `open` | `factual` | `rhetorical` | …
    pub question_type: String,
}
