// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai svrn/crates/sovereign-core/src/runtime/grounding/native_grounding/mod.rs@4b029d3d0
//! Native grounding — the decode-rooted stack that replaces the judge
//! ladder, landing one stage at a time. Default ON since 2026-08-11;
//! `SOVEREIGN_NATIVE_GROUNDING=0` is the opt-out.
//!
//! Spec: `svrn/docs/specs/NATIVE_GROUNDING.md` (skunkworks). The
//! architectural contract the operator pinned for this integration:
//! **each stage does ONE job and hands TYPED, clean output to the next**,
//! so downstream stages stop re-checking upstream work.
//!
//! What is here today, and what is deliberately not:
//!
//! | Stage | Status |
//! |---|---|
//! | H1 admission ([`admission`]) | landed; DISPLAY-only, default ON since 2026-08-11 (operator directive `7aa64f29`) |
//! | H2b evidence-assembly checker | **not built, and will not be** — measured +0.0010 over the margin it would sit next to; the margin already carries the applicability signal (`bench/calibration/h2b/FINDINGS.md`) |
//! | H4 verification | **not built** — 0.7674 vs a 0.7955 naive ceiling; the incumbent judge ladder keeps per-claim verification, and span resolution is DISPLAY only |
//!
//! The flag is read in exactly one place — [`admission::native_grounding_enabled`]
//! — so "is the native path on?" has one answer and one log line
//! (ARCH §10.6, one decider one name).
//!
//! Campaign record (lift-dr): [`admission`] — the H1 display stage — is cut
//! with its closure: `runtime::stage_ledger`, the calibration data files and
//! the handlers this stage reports into are the daemon gate path this row
//! does not land. It returns with the row that lifts the native gate;
//! `segments`/`span_resolver` (the display segmenter the Evidence line's
//! quote-surface tests drive) stay.

pub mod segments;
pub mod span_resolver;
