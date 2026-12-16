// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai shared/crates/sovereign-contracts/src/types/grounding_journal.rs@4b029d3d0
//! The grounding journal — local, metadata-only evidence about what the
//! grounding gate decided on real turns (`VERIFIER_V0.md` §6.1, phase 0).
//!
//! Campaign record, carved (cec-s1-1-dr-loop; PORT_INVENTORY's "The gate's
//! judge"): upstream this file is the grounding journal stream — the
//! decision and correction lines, the stats, the `JournalStream` append and
//! read, and the verify-witness re-export — over the gate-call census's
//! vocabulary. The judge reaches only the census vocabulary:
//! `GateCallMechanism`, `GateCallRow`, `JudgeFailureReason` and
//! `JudgeFailure` (`runtime::grounding::call_census`). This record carries
//! those four types verbatim (upstream lines 159-425); the stream (the
//! module doc's "why", `GROUNDING_STREAM`, `GROUNDING_JOURNAL_SCHEMA`,
//! `GroundingLine`, `GroundingCorrectionLine`, `SpecificsTally`,
//! `GateJudgeVerdict`, `EvidenceRef`, `GroundingDecisionLine`, `read_all`,
//! `append`, `GroundingStats`, `stats`) is the named cut: it writes the
//! daemon chat gate's journal, which the loop does not keep.

use serde::{Deserialize, Serialize};

/// Which gate mechanism issued one model call.
///
/// **Closed set, so it is an enum** (ARCH §2, smell-table row one). The
/// point of this type is that no gate model call may be anonymous: before
/// it existed, a per-call census reconstructed from the daemon's routing
/// log could see a 17.8-second call emitting four characters and could not
/// say which mechanism paid for it (note 221b3b71, FINDING 3). A new
/// mechanism that issues a call has to be named HERE, in the contract,
/// before it can be recorded — which is the property that makes the census
/// exhaustive rather than best-effort.
///
/// One variant per call SITE, not per stage: [`super::StageMechanism`] is
/// the stage-level vocabulary and stays that (a stage row is one row for
/// many calls; these are the calls). The two are deliberately separate
/// types — collapsing them would put per-call rows into the stage ledger,
/// whose residual arithmetic (`stage_ledger::gate_close`) is
/// `gate_ms - sum(rows)` and would silently double-count.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GateCallMechanism {
    /// The short path's single-claim extractor (`judge::verify_grounding`).
    ClaimExtraction,
    /// The value-presence veto's extractor
    /// (`value_presence::extract_answer_value`): one 24-token call naming the
    /// specific an answer or claim asserts, before the substring veto runs.
    ValueExtraction,
    /// The long-form path's multi-claim extractor
    /// (`judge::extract_claim_list`).
    ClaimList,
    /// One forced-choice A/B support pass over the shared evidence window
    /// (`judge::claim_violation_joint`). The fan-out's unit of cost.
    PerClaimJudge,
    /// One forced-choice A/B support pass over a SINGLE passage
    /// (`judge::claim_chunk_support`) — the bench-facing per-chunk form.
    ChunkJudge,
    /// The holistic unsupported-specifics scan over the whole evidence
    /// window (`judge::scan_unsupported_specifics`). Highest prefill of any
    /// gate call: the full evidence plus the whole answer, for an output
    /// that is usually the four characters `NONE`.
    SpecificsScan,
    /// The study-only batched support pre-pass
    /// (`judge::claims_support_batched`, `SOVEREIGN_GATE_BATCH_VERIFY`).
    BatchedSupport,
    /// The deep-research audit's LOCATED-SPAN triage — ONE generation that
    /// scores every candidate span of a single claim
    /// (`judge::spans_supporting_claim_batched`,
    /// `SOVEREIGN_DR_AUDIT_BATCH_LOCATE`).
    ///
    /// The TRANSPOSE of [`Self::BatchedSupport`]: that register asks N claims
    /// against one window, this asks one claim against N passages. It is
    /// TRIAGE ONLY and can never be the released verdict — every span it
    /// admits is re-judged by the calibrated [`Self::PerClaimJudge`] register
    /// against `SUPPORT_FLOOR` before it may bind as support. Its own name
    /// exists so the census can price the triage separately from the
    /// confirmations it saves; sharing `BatchedSupport` would have made the
    /// two indistinguishable, which is the blindness this type ended.
    LocatedSpanTriage,
    /// One surgical span edit (`surgical::edit_sentence`). N per repair
    /// pass, one prefill each.
    Surgery,
    /// The long-form path's full re-synthesis repair (`gate_longform`).
    Rewrite,
    /// The short path's re-synthesis after a violation-probability failure
    /// (`gate_answer_inner`).
    Retry,
    /// The short path's re-synthesis after the specifics guard flagged
    /// (`short_specifics_guard`).
    ShortGuardRetry,
    /// The quote-then-answer citation rehearsal
    /// (`citation::citation_grounded_answer`).
    Citation,
    /// One forced-choice pass asking whether the retrieved passages contain
    /// the facts the question needs
    /// (`runtime::evidence_loop::judge_evidence_sufficiency`) — the retrieval
    /// loop's own judge, and the reason this type's scope is "judge call"
    /// rather than "call the gate made". It was invisible to every census
    /// until 2026-09-12 because it built its own request body.
    ///
    /// Like [`Self::SentenceSweep`] it structurally cannot appear in a turn's
    /// `calls` vec: the evidence loop runs during RETRIEVAL, before
    /// `gate_answer` opens the census window. It is named so its calls carry a
    /// mechanism in the `grounding_gate` trace and so that widening the census
    /// window would pick them up for free instead of re-opening the blindness.
    EvidenceSufficiency,
    /// One fast-slot per-sentence support check from the streaming pipeline
    /// scaffold (`pipeline::verify_sentence`, `SOVEREIGN_GATE_PIPELINE`,
    /// default off).
    ///
    /// **This variant is named but structurally cannot appear in a turn's
    /// `calls` vec, and that is correct rather than a gap.** The sweep runs
    /// DURING synthesis, before the gate window opens, and on
    /// `tokio::spawn`ed tasks that do not inherit the census task-local. It
    /// is named anyway so its calls carry a mechanism in the `grounding_gate`
    /// debug trace, and so that wiring the scaffold into the gate (the
    /// increment its module docs describe) inherits the census for free
    /// instead of re-opening this blindness.
    SentenceSweep,
}

impl GateCallMechanism {
    /// The word the reader sees. One name per mechanism (ARCH §10.6) —
    /// the census, the strip and any future report read this, never a
    /// literal.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            GateCallMechanism::ClaimExtraction => "claim_extraction",
            GateCallMechanism::ValueExtraction => "value_extraction",
            GateCallMechanism::ClaimList => "claim_list",
            GateCallMechanism::PerClaimJudge => "per_claim_judge",
            GateCallMechanism::ChunkJudge => "chunk_judge",
            GateCallMechanism::SpecificsScan => "specifics_scan",
            GateCallMechanism::BatchedSupport => "batched_support",
            GateCallMechanism::LocatedSpanTriage => "located_span_triage",
            GateCallMechanism::Surgery => "surgery",
            GateCallMechanism::Rewrite => "rewrite",
            GateCallMechanism::Retry => "retry",
            GateCallMechanism::ShortGuardRetry => "short_guard_retry",
            GateCallMechanism::Citation => "citation",
            GateCallMechanism::SentenceSweep => "sentence_sweep",
            GateCallMechanism::EvidenceSufficiency => "evidence_sufficiency",
        }
    }
}

/// One model call the gate issued, named and costed.
///
/// **Counts, never text.** This struct is inside the metadata-only journal
/// line and obeys the same rule as everything else on it: `prompt_chars`
/// and `out_chars` are lengths, `mechanism` is a closed-set token. There is
/// deliberately no field a prompt, a claim, or an answer can travel
/// through — see the module docs and
/// `no_content_bearing_field_can_reach_a_line`.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct GateCallRow {
    /// Which mechanism issued this call.
    pub mechanism: GateCallMechanism,
    /// Milliseconds from request to response, measured at the gate's own
    /// call site — so it includes queueing and transport, which is what
    /// the turn actually paid.
    pub ms: u64,
    /// `prompt.chars().count()` of the request. The prefill proxy.
    pub prompt_chars: usize,
    /// `response.text.chars().count()`, or 0 on an error return. Paired
    /// with `ok` so "the call failed" and "the model said nothing" stay
    /// distinguishable (ARCH §18.3).
    pub out_chars: usize,
    /// Whether the provider returned `Ok`. A failed call still gets a row:
    /// it burned wall time, and a mechanism whose calls are failing is a
    /// finding, not an absence.
    pub ok: bool,
    /// `CompletionRequest::stable_prefix_len`, when the call declared one
    /// — the prefix-cache alignment the engine may exploit. `None` means
    /// the call declared nothing, i.e. a guaranteed full prefill.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stable_prefix_bytes: Option<usize>,
    /// Milliseconds from the start of the gate window to the start of this
    /// call. Lets a reader lay the calls on a timeline and see the gate's
    /// serial structure without joining to any other stream.
    pub start_offset_ms: u64,
}

/// WHY a gate turn ended without a judge verdict.
///
/// **A closed set derived from a closed set** (ARCH §2.1). Every variant
/// but the last two is one `sovereign_contracts::Error` variant, matched
/// on the ENUM — not sniffed out of a message string, which would be the
/// §2.4 keyword classifier this repo keeps deleting. The last two are
/// arithmetic over the turn's own call census and cannot come from an
/// error at all.
///
/// # Why the reason and not just the count
///
/// `judge_failed_open` released turns under load and the ledger said only
/// that it had happened. The three candidate causes — the admission queue
/// shed the call, the slot was mid-restart, the verdict came back
/// unreadable — take three different fixes, so "how often" was never
/// enough to act on and tuning without naming the owner is the
/// mole-whacking ARCH §0 forbids.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JudgeFailureReason {
    /// The host refused the call rather than queue it (`Error::QueueShed`)
    /// — the load case, and the only one a priority or a retry can fix.
    QueueShed,
    /// A compute slot was unreachable: warming, mid-restart, or gone
    /// (`Error::ComputeUnavailable`).
    ComputeUnavailable,
    /// The judge's model was not resident (`Error::ModelNotLoaded`).
    ModelNotLoaded,
    /// No slot or peer could be selected at all (`Error::Routing`).
    Routing,
    /// The backend failed mid-request (`Error::Inference`) — transport,
    /// HTTP status, a dropped connection.
    Inference,
    /// The provider returned some other error. Named rather than folded
    /// into `Inference`, so a new failure class shows up as itself.
    ProviderOther,
    /// EVERY judge call came back `Ok` and the verdict still could not be
    /// read — a parse gap, not an availability failure. Derived from the
    /// census: `calls_answered == calls_attempted > 0`.
    VerdictUnparseable,
    /// The exit fell open without any judging call being attempted at all
    /// (`calls_attempted == 0`).
    NoJudgeCall,
}

impl JudgeFailureReason {
    /// Classify one provider failure by the error's VARIANT.
    ///
    /// The match is exhaustive over the shapes a judge call can return, so
    /// a new `Error` variant that starts reaching the gate lands in
    /// `ProviderOther` and is visible as itself rather than being silently
    /// absorbed into a neighbour (ARCH §18.3).
    #[must_use]
    pub fn from_error(e: &crate::error::Error) -> Self {
        use crate::error::Error;
        match e {
            Error::QueueShed { .. } => JudgeFailureReason::QueueShed,
            Error::ComputeUnavailable { .. } => JudgeFailureReason::ComputeUnavailable,
            Error::ModelNotLoaded(_) => JudgeFailureReason::ModelNotLoaded,
            Error::Routing(_) => JudgeFailureReason::Routing,
            // A context overflow was an `Inference` error until it was typed.
            Error::Inference(_) | Error::ContextExceeded { .. } => JudgeFailureReason::Inference,
            _ => JudgeFailureReason::ProviderOther,
        }
    }

    /// The word the reader sees. One name per reason (ARCH §10.6).
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            JudgeFailureReason::QueueShed => "queue_shed",
            JudgeFailureReason::ComputeUnavailable => "compute_unavailable",
            JudgeFailureReason::ModelNotLoaded => "model_not_loaded",
            JudgeFailureReason::Routing => "routing",
            JudgeFailureReason::Inference => "inference",
            JudgeFailureReason::ProviderOther => "provider_other",
            JudgeFailureReason::VerdictUnparseable => "verdict_unparseable",
            JudgeFailureReason::NoJudgeCall => "no_judge_call",
        }
    }
}

/// Why a `judge_failed_open` turn shipped unverified, with the two counts
/// that make the reason checkable rather than asserted.
///
/// **Counts and a closed-set token, like everything else on this line.**
/// The provider's own message is deliberately NOT here: it is free text
/// from a subsystem this struct does not control, and this line is
/// metadata-only by construction. The message goes to the
/// `grounding_gate` tracing event at the call site instead.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct JudgeFailure {
    /// Which of the closed reasons this turn hit. When several calls
    /// failed for different reasons, the FIRST failure's reason — the one
    /// that started the cascade.
    pub reason: JudgeFailureReason,
    /// Judging calls this turn issued (extraction, per-claim, chunk,
    /// scan, batched). Retry/rewrite/surgery calls are synthesis, not
    /// judgement, and are excluded.
    pub calls_attempted: u32,
    /// How many of those returned `Ok`. `attempted - answered` is the
    /// number the provider refused; equality with a non-zero attempted
    /// count is what makes `VerdictUnparseable` derivable.
    pub calls_answered: u32,
}

#[cfg(test)]
#[path = "grounding_journal_tests.rs"]
mod tests;
