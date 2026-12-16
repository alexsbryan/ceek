// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai svrn/crates/sovereign-core/src/runtime/prompts.rs@4b029d3d0
//! Synthesis prompt constants + builders, retrieval/merge budget
//! constants, refusal detection, and conversation-history budgets —
//! the pure data-and-policy layer of the runtime (ARCH §6: prompts and
//! tunable tables are data). Extracted verbatim from `runtime.rs` in
//! the 2026-06-10 decomposition; every item keeps its original
//! `pub(crate)` visibility via the glob re-export in `runtime.rs`, so
//! all `super::*`-style consumers are unchanged.
//!
//! Campaign record, carved (cec-s1-1-dr-loop; PORT_INVENTORY's "The gate's
//! judge"): the gate's decline/repair text strips the canonical
//! general-knowledge caveat (`runtime::grounding::repair::strip_gk_caveat`),
//! so this record carries `GK_CAVEAT_PREFIX` and its doc verbatim
//! (upstream lines 693-700). The synthesis prompts, budgets, refusal
//! detection and history budgets are the named cut: they are the daemon
//! chat turn's, which the loop does not run.

/// The canonical provenance caveat, structurally committed via
/// `assistant_prefix` when a turn is topically foreign to every
/// enabled corpus and two retrieval rounds found nothing (see the
/// agentic loop's `question_is_corpus_anchored`). This is the
/// "evidence-conditioned structural prefix" follow-up the directive's
/// doc anticipates — instruction compliance measured ~60% on the fast
/// slot (3/5 OOD caveat omissions on the 2026-06-11 holdout run).
pub(crate) const GK_CAVEAT_PREFIX: &str = "Not in your sources — from general knowledge: ";
