// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai svrn/crates/sovereign-core/src/runtime.rs@4b029d3d0
//! The runtime module record for the lift-dr slice.
//!
//! Upstream this file is the `Runtime` god object (executor, memory,
//! router, skills, session store) plus the re-export surface of the
//! `runtime/` submodules. The god object is a named cut of lift-dr — its
//! closure is the sovereign daemon core, not the loop — so this record
//! carries only the runtime submodules the row landed, with their upstream
//! `pub use` lines verbatim. The rest returns with the row that lifts the
// daemon core; its absence here is the record.

// Upstream this module is `pub(crate)` — its consumers are the runtime
// handlers/streaming paths this row cuts. Here it is `pub`: its own test
// module is what exercises it in this slice, and the Evidence line's
// verify/align paths (a later row) reach it from outside the crate.
pub mod quote_surface;

// The grounding record: the live remainder of the gate's module, the
// native grounding segmenter. The judge, its census, config, value and
// number checks, the decline zoo, the replay register and the specifics
// finder — and the number-word reader and turn admission beside them —
// moved to `dr_core::runtime` (cec-dedup-dr, L6); their callers name it.
pub mod grounding;

// The prompt/text normalization helpers the quote guard's tests (and the
// gate's lanes) share.
pub mod text_utils;

// The native grounding segmenter at its upstream `runtime::` path (its
// runtime.rs line 134); the quote surface's tests drive it.
pub use grounding::native_grounding;
