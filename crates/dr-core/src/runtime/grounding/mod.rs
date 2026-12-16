// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai svrn/crates/sovereign-core/src/runtime/grounding/mod.rs@4b029d3d0
//! Production grounding gate — the runtime port of the chaos-bench
//! critic (`bench_cmd/live_runner.rs::verify_grounding`), wired into
//! the KQ synthesis stream as **hold → gate → retry → abstain**.
//!
//! Mechanism (validated on two corpora, 2026-06-11): the synthesized
//! answer's single central claim is extracted (one small completion),
//! then checked per-retrieved-chunk with a forced-choice logprob pass
//! ("does THIS passage support THIS claim"); `violation_prob = 1 −
//! max(per-chunk support)`. On the contamination-free holdout bank the
//! verdicts separated cleanly: fabricated claims scored 0.96–1.00,
//! the highest-scoring CORRECT answer 0.45 — and every gated answer on
//! both banks contained genuine confabulation (zero false positives).
//!
//! Gate semantics, in order:
//!   1. `vp < τ`  → release the answer unchanged.
//!   2. `vp ≥ τ`  → ONE retry: re-synthesize with the failed claim
//!      quoted back as a constraint (minimal best-of-N — the second
//!      draft knows exactly which assertion failed verification).
//!   3. retry still `≥ τ` → release a grounded abstention instead.
//!      The user gets "your sources don't establish this" — never the
//!      confabulation.
//!
//! Long-form answers (past the profile's `longform_chars` pivot) take
//! the per-claim ladder instead: audit (each claim judged against the
//! prompt snapshot ∪ claim-conditioned sealed search) → ONE rewrite
//! fed the failed claims' corrective passages → visible verification
//! note on anything still unverified. An essay is never abstained.
//!
//! Surfaces, budgets, and the env surface (`SOVEREIGN_GROUNDING_GATE`,
//! per-surface overrides, `SOVEREIGN_GV_THRESHOLD`) live in
//! `config.rs` (`GateSurface`/`GroundingProfile`/
//! `grounding_gate_flags`); judges in `judge.rs` (prompts byte-pinned
//! to the bench critic); sealed claim search in `search.rs`.
//!
//! Scope guards (same as the bench critic): declines and explicitly
//! GK-attributed answers extract as NO_CLAIM and pass (the honest
//! OOD-caveat case must not be gated) — except on entity-anchored
//! questions, where a GK caveat cannot exempt an in-world claim.
//!
//! Campaign record, carved (cec-s1-1-dr-loop; PORT_INVENTORY's "The gate's
//! judge", decided at 59fc060): upstream this file is the record of ~22
//! grounding modules plus the daemon chat gate's orchestration — the
//! `EvidenceContext` and its builders, `GateOutcome`/`GateClaim`/
//! `GateAction` and the `ACT_*` exits, the release/abstain helpers, the
//! claim budget, the surgical ratio and the specifics-scan switches. The
//! loop's gate reaches the judge (`claim_violation_joint`,
//! `spans_supporting_claim_batched`), the config (`grounding_gate_threshold`)
//! and the value check (`value_present_in_chunks`), and through them the
//! call census, the decline zoo and its repair text, and the number reader.
//! This record declares those modules and carries their upstream
//! declaration and re-export lines verbatim; a re-export line naming a cut
//! module's items is carved to the landed ones (`search`: the trait only).
//! Cut, each with the orchestration that is its only consumer:
//! `audit_pass`, `citation`, `citation_attribution`, `native_grounding`,
//! `pipeline`, `sealed`, `specifics`, `surgical`, `gate`, `inner`,
//! `longform`, and this file's own body (upstream lines 157-1131).
//!
//! Moved in (cec-dedup-dr, L6): `replay` and `specifics` (with its
//! `specifics_{bound,spelled,tests}` files), from the live sovereign-core's
//! grounding record, where port-evidence-routes and port-corpus-routes had
//! landed them for ceek-serve's `POST /oicp/v1/verify` and sentence index.
//! Both reach the judge's private items (`replay` through `use super::*`,
//! `specifics` through `super::judge`), so they live beside the judge; their
//! declaration and re-export lines below are the live record's, verbatim.
//!
//! Campaign seam, the lint regime: upstream's workspace warns dead code and
//! these lints; this one denies them. The gate's orchestration was the
//! caller of most of the judge's surface, so until the loop lands, items it
//! alone called read as dead (allowed at `runtime`'s declaration of this
//! module). The rest of upstream's regime is named at each declaration below.

// Campaign seam (lint regime): the census records into the turn's
// task-local only when one is installed; `try_with`'s miss is discarded on
// purpose (an unscoped call has no turn to record into).
#[allow(clippy::let_underscore_must_use)]
mod call_census;
// Campaign seam (lint regime): a `|c| c == '\n' || ..` sentence-end test.
#[allow(clippy::manual_pattern_char_comparison)]
mod decline;
// `pub(crate)` so the evidence loop can reach `debug_enabled` — one reader of
// `SOVEREIGN_AGENTIC_KQ_DEBUG` for the whole crate (TOPOLOGY §10 phase 10).
// Campaign seam (lint regime): two doc list continuations unindented.
#[allow(clippy::doc_lazy_continuation)]
pub(crate) mod config;
// Campaign seam (lint regime): `judge.rs` has a blank line after a doc
// comment, `batched.rs` a lazy `bool::then`, `scan.rs` a `loop`/`match`
// that reads as `while let`, and `tests/prefix_family.rs` holds its capture
// lock over a later await in one test.
#[allow(
    clippy::empty_line_after_doc_comments,
    clippy::unnecessary_lazy_evaluations,
    clippy::while_let_loop,
    clippy::await_holding_lock
)]
mod judge;
mod number_presence;
// port-evidence-routes: the replay seam, whose `claim_chunk_support_checked`
// is the per-claim register ceek-serve's verify checker judges in.
mod replay;
mod search;
// port-corpus-routes: the sentence splitter and the specifics primitive
// (ceek-serve's sentence index splits stored texts with `sentence_ranges`).
// Campaign seam (lint regime, cec-dedup-dr): a year and a day-of-month
// branch share a body, `held`'s fold names its three remaining kinds by
// wildcard, two closures deref what auto-deref would, and the codepoint
// walk keeps its own counter.
#[allow(
    clippy::if_same_then_else,
    clippy::wildcard_enum_match_arm,
    clippy::explicit_auto_deref,
    clippy::explicit_counter_loop
)]
mod specifics;
// Campaign seam (lint regime): one doc list continuation unindented.
#[allow(clippy::doc_lazy_continuation)]
mod value_presence;

// The gold-free groundedness primitive: the gate consumes it to DECIDE, the
// chaos scorer consumes it to MEASURE `blatant_confab_rate`. Re-exported up to
// `sovereign_core::runtime` (see runtime.rs) so the bench shares one
// implementation rather than re-deriving the check.
#[allow(unused_imports)]
pub use specifics::{
    differing_specifics, sentence_ranges, sentence_specifics, without_citations, FigureBound,
    Specific, SpecificKind,
};
// The one sentence grammar's abbreviation rule, read by the deep-research
// claim splitter as well as by `sentence_ranges`.
pub(crate) use specifics::abbreviation_stop;
pub use value_presence::{assess_asserted_value, value_present_in_chunks, AssertedValue};

// The one funnel every gate model call goes through — see the module docs
// for why a call site that reaches `inference.complete` directly is a
// defect, not a shortcut.
pub(crate) use call_census::{gate_call, CallCensus};

pub(crate) use config::{dbg, grounding_gate_enabled, GateSurface, GroundingProfile};
// Registry export: consumed by the config-module coverage test today;
// the docs flag table renders from it (same contract as
// `retrieval_pipeline_flags`).
#[allow(unused_imports)]
pub use config::{grounding_gate_flags, grounding_gate_threshold};
#[allow(unused_imports)]
pub(crate) use judge::{verify_grounding, GateVerdict};
// THE CALIBRATED FORCED-CHOICE REGISTER, exported for the bench critic
// (`sovereign-cli-bench/src/bench_cmd/live_runner.rs`). This module's header
// claims the two are byte-identical so that tau=0.9's calibration transfers;
// before this export that identity was two copies of a literal in two crates,
// kept in step by hand. Sharing the renderer is what makes the claim
// structural (ARCH §10.6) — and it means a future change to the register
// moves BOTH sides, instead of leaving the calibration instrument behind.
pub use judge::{chunk_judge_prompt, CHUNK_JUDGE_PASSAGE_CHARS, CHUNK_JUDGE_SYSTEM};
// THE forced-choice primitive. Public because the bench critic and the
// mechanism-fidelity harness are judge-side callers in other crates, and the
// alternative — each building its own `x_forced_choice` body — is what made
// two thirds of this system's judge traffic invisible to `call_census`
// (`cargo xtask judge-funnel-gate` holds it at one).
pub use call_census::JudgeCall;
pub use judge::{claim_extraction_prompt, CLAIM_EXTRACTION_SYSTEM};
pub use judge::{forced_choice_ab, JudgeRouting};
// The FR-6 decorrelation driver (order deep-research-t0b, `tests/fr6_decorrelation.rs`)
// measures these two strings against the labeled bank as a genuine out-of-crate
// consumer; visibility per directives 13efc5dc + e39f87b2. Import-block addition only.
pub use judge::{
    claim_violation_joint, scan_unsupported_specifics, spans_supporting_claim_batched,
};
// Campaign seam (lint regime): `strip_gk_caveat` nests an `if let` in an
// `if let`.
#[allow(clippy::collapsible_if)]
mod repair;
// Repair text and the replay harness keep their `grounding::` paths via
// these re-exports; `FailedClaim` and the note builders are consumed by
// the gate modules through `super::*`.
pub use repair::LONGFORM_REWRITE_PREFIX;
pub(crate) use repair::{
    append_note, grounded_abstention, retry_system_note, rewrite_system_note, strip_gk_caveat,
    verification_note, FailedClaim,
};
// Decline detection keeps its historical `grounding::` paths: the gate
// modules (`use super::*`), `runtime.rs`'s re-export up, and the moved tests
// all reach these through this façade.
pub(crate) use decline::{abstention_action, declines_asked_fact};
pub use decline::{answer_declines, released_pure_decline};
// `ClaimSearcher` is constructed via `Runtime::claim_searcher`; the
// type re-exports are for call sites that name them.
#[allow(unused_imports)]
pub(crate) use search::SealedEvidenceSearch;

// `claim_violation_joint` + `scan_unsupported_specifics` are bound via the
// `pub use` above (directive e39f87b2); this private import carries the rest.
use judge::unwrap_unverified_excerpts;

// port-evidence-routes: what `replay` reaches through `use super::*`
// (upstream's lines here).
use std::sync::Arc;

use crate::traits::InferenceProvider;

pub use replay::{
    claim_chunk_support, claim_chunk_support_checked, extract_claim_list,
    replay_claim_violation_joint, replay_claims_support_batched, replay_judge_system_turn,
    replay_render_batched_claims_prompt, replay_render_claim_prompt,
    replay_scan_unsupported_specifics,
};

#[cfg(test)]
mod tests;
