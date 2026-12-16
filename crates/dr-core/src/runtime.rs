// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai svrn/crates/sovereign-core/src/runtime.rs@4b029d3d0
//! The runtime module record for the DR loop's reached slices.
//!
//! Campaign record (cec-s1-1-dr-loop): upstream this file is the `Runtime`
//! god object plus the record of ~60 `runtime/` submodules. The god object
//! is a named cut (PORT_INVENTORY, "The gate's judge"); this record carries
//! only the submodules the row has landed, with their upstream declaration
//! lines verbatim. `grounding` is itself a carved record (the gate's judge);
//! `prompts` and `retrieval_pipeline` are carved records of the one item
//! each the judge reaches.

// Numbers written in words, read to their values: one reader for deep
// research's figure tokens and the verify specifics finder.
pub(crate) mod number_words;

// Prompt constants/builders + retrieval budgets + refusal detection —
// the pure policy layer, decomposed 2026-06-10 (see prompts.rs).
//
// Campaign seam: its one item (`GK_CAVEAT_PREFIX`) is read by
// `grounding::repair`, whose callers are the cut gate orchestration, not
// the loop; the lint would read the cut as dead code.
#[allow(dead_code)]
mod prompts;

/// The turn's ADMISSION — the foreground lease as the token that says
/// "this host already accepted this turn", so the model-slot queue parks a
/// continuation instead of shedding it. Nothing branches on it but that.
//
// Campaign seam: the judge's only caller here is the loop, and the loop
// reaches four of its calls (`claim_violation_joint`,
// `spans_supporting_claim_batched`, `grounding_gate_threshold`,
// `value_present_in_chunks`). The rest of the landed slice - the config
// flags, the decline zoo, the census scope, the admission stamp - serves the
// gate orchestration and the chat gate, which are cut; the files land whole,
// so the lint would read the cut as dead code. `grounding`'s lifted files
// also carry upstream's unused imports (`judge/{batched,prompts,scan}.rs`
// copy one import block each) and its record re-exports items for the
// loop; upstream's workspace warns both.
#[allow(dead_code)]
mod admission;
// cec-dedup-dr: `pub`, as the live sovereign-core declared it — the live
// callers of the judge (ceek-serve's verify route, the DR's live port and
// the native grounding segmenter) now reach it here.
#[allow(dead_code, unused_imports)]
pub mod grounding;
/// Public (doc-hidden) so the integration-test harness can drive the
/// runner with mocked steps against a real `Runtime` — the in-crate
/// unit-test route is blocked by the sovereign-store circular dev-dep
/// (two `sovereign_core` identities). Not a supported external API.
#[doc(hidden)]
pub mod retrieval_pipeline;

// The gate items upstream re-exports up to `sovereign_core::runtime` (its
// runtime.rs lines 134/176), carried from the live sovereign-core's record
// (cec-dedup-dr): `span_resolver` names `crate::runtime::
// value_present_in_chunks`, and the bench shares the value-presence
// primitive rather than re-deriving it.
pub use grounding::{assess_asserted_value, value_present_in_chunks, AssertedValue};
// A text's sentences and their specifics by kind, found without a model,
// what a passage states otherwise, and a sentence less its citations (what
// the checker is shown): `POST /oicp/v1/verify` reads them (the daemon's
// `routes_oicp_verify`, OICP v0.6 §2.15). port-corpus-routes: ceek-serve's
// sentence index reads `sentence_ranges` (upstream runtime.rs line 182).
pub use grounding::{
    differing_specifics, sentence_ranges, sentence_specifics, without_citations, FigureBound,
    Specific, SpecificKind,
};
// The per-claim register ceek-serve's `POST /oicp/v1/verify` checker judges
// in (upstream runtime.rs line 161; port-evidence-routes).
pub use grounding::{claim_chunk_support, claim_chunk_support_checked};
