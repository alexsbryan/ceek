// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai shared/crates/sovereign-contracts/src/types/mod.rs@4b029d3d0
//! Core contract vocabulary: identity aliases, plan/task/step types, memory and
//! document rows, and the façade re-exports of the extracted submodules
//! (`completion`, `routing`, `conversation`, `narration`, `ui`, `document`).
//!
//! Campaign record (cec-s1-1-dr-loop; PORT_INVENTORY's landing order, "the
//! contract slice"): upstream this file is a 1.8k-line god file — the
//! identity aliases, the plan/task/step/memory/document rows and the façade
//! re-exports of ~20 submodules. The DR loop reaches the inference
//! vocabulary, `Custody`/`join_custody` and (through `egress`)
//! `SearchPrivacy`; this record carries those lines verbatim. The rest —
//! every struct and enum declared here, the submodules the daemon's
//! planner, router, chat turn, narration, journals, UI and documents own,
//! and their test modules but `finish_reason_tests` (which pins the
//! re-exported `FinishReason` wire form) — is the named cut; each returns
//! with the row that lifts its consumer. The gate's judge reaches
//! `grounding_journal`'s gate-call census vocabulary only; its re-export
//! line is carved to those four types (the module is a carved record).

// ─── Inference Types ───────────────────────────────────────────

// The inference call vocabulary lives in `oicp-types` (layer 0) and is
// re-exported here at its historical path. It moved down when `oicp-client` —
// the crate whose job is to decouple the systems — turned out to depend on
// sovereign for the very types it puts on the wire (noun-convergence rung 2b).
// Sovereign's SLOT_POLICY did NOT move: see `crate::slot_policy`.
pub use crate::oicp::{
    CompletionRequest, CompletionResponse, Depth, FinishReason, PromptShape, ProviderCapabilities,
    SamplingMode, Speed, StreamFrame, StreamUsage, ToolSchema, TurnAdmission,
};

mod custody;
pub use custody::{join_custody, ChunkCustody, Custody, CUSTODY_META_KEY};
mod search_privacy;
pub use search_privacy::SearchPrivacy;
// Campaign seam (lint regime): `JudgeFailureReason::from_error` folds the
// contract errors no judge call raises into `ProviderOther` in one arm.
#[allow(clippy::wildcard_enum_match_arm)]
mod grounding_journal;
pub use grounding_journal::{GateCallMechanism, GateCallRow, JudgeFailure, JudgeFailureReason};

#[cfg(test)]
mod finish_reason_tests {
    use super::*;

    /// Pins the wire shape downstream consumers depend on: the desktop
    /// cutoff chip in `AssistantMessage.svelte` checks
    /// `provenance.finish_reason === "length"` (lowercase). Derive-default
    /// Serialize would emit `"Length"` (capitalized) and silently break
    /// the chip.
    #[test]
    fn finish_reason_serializes_as_openai_string() {
        assert_eq!(
            serde_json::to_string(&FinishReason::Stop).unwrap(),
            "\"stop\""
        );
        assert_eq!(
            serde_json::to_string(&FinishReason::Length).unwrap(),
            "\"length\""
        );
        assert_eq!(
            serde_json::to_string(&FinishReason::ToolCalls).unwrap(),
            "\"tool_calls\""
        );
        assert_eq!(
            serde_json::to_string(&FinishReason::ContentFilter).unwrap(),
            "\"content_filter\""
        );
        assert_eq!(
            serde_json::to_string(&FinishReason::Cancelled).unwrap(),
            "\"cancelled\""
        );
        assert_eq!(
            serde_json::to_string(&FinishReason::Error("oom".into())).unwrap(),
            "\"error\""
        );
    }

    /// Pins backcompat for messages persisted under the shipped
    /// `ResponseProvenance.finish_reason: Option<String>` shape — the
    /// initial Phase A iteration wrote `"length"` directly. After
    /// flipping to `Option<FinishReason>`, the on-disk JSON must still
    /// decode to the typed enum.
    #[test]
    fn finish_reason_deserialize_round_trip() {
        let cases = [
            ("\"stop\"", FinishReason::Stop),
            ("\"length\"", FinishReason::Length),
            ("\"tool_calls\"", FinishReason::ToolCalls),
            ("\"content_filter\"", FinishReason::ContentFilter),
            ("\"cancelled\"", FinishReason::Cancelled),
        ];
        for (wire, expected) in cases {
            let got: FinishReason = serde_json::from_str(wire).unwrap();
            assert_eq!(got, expected, "wire {wire} should decode to {expected:?}");
        }
        // Error decodes with empty inner — the original message is
        // not on the wire, only the variant tag.
        let err: FinishReason = serde_json::from_str("\"error\"").unwrap();
        assert!(matches!(err, FinishReason::Error(ref m) if m.is_empty()));
    }

    /// Unknown OpenAI strings must surface as an error, not a silent
    /// `Stop`. A future server bug that emits e.g. `"max_tokens"`
    /// should fail loudly rather than mask itself as a clean stop.
    #[test]
    fn finish_reason_rejects_unknown_string() {
        let r: Result<FinishReason, _> = serde_json::from_str("\"bogus\"");
        assert!(
            r.is_err(),
            "unknown finish_reason should fail to deserialize"
        );
    }
}
