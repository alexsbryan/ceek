// SPDX-License-Identifier: AGPL-3.0-or-later
//! The live remainder of the grounding module: the native grounding
//! segmenter.
//!
//! Seam record (cec-dedup-dr, L6): the gate's judge and the slices beside
//! it (`call_census`, `config`, `decline`, `judge`, `number_presence`,
//! `repair`, `replay`, `search`, `specifics`, `value_presence`, the test
//! support and fixtures) live in `dr_core::runtime::grounding`, their one
//! home. `native_grounding` stays: it reaches `crate::quote_verification`,
//! the quote-align crate's guard, which dr-core does not link. It reads
//! the value check from dr-core (`span_resolver`'s one import).

// The native grounding segmenter — the Evidence line's quote-surface tests
// drive `segments_for_display`, and the loop's render path reads it.
pub mod native_grounding;
