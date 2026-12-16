// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai svrn/crates/sovereign-core/src/runtime/retrieval_pipeline.rs@4b029d3d0
//! The retrieval-injection pipeline: ONE declarative, traced runner for
//! the chunk-gathering orchestration that was previously duplicated
//! inline across two ~600-line functions
//! (`handlers/knowledge_query.rs::prepare_knowledge_query_plan` and
//! `retrieval.rs::prepare_knowledge_context`).
//!
//! Campaign record, carved (cec-s1-1-dr-loop; PORT_INVENTORY's "The gate's
//! judge", `retrieval_pipeline::EnvFlag`): the gate's config registry
//! (`runtime::grounding::config::grounding_gate_flags`) names its flags as
//! `EnvFlag`s, so this record carries the struct verbatim (upstream lines
//! 151-160). The pipeline itself — the runner, the steps, the two step
//! lists, the flag registry `retrieval_pipeline_flags`, the ledger
//! re-exports and their tests — is the named cut: it is the daemon chat
//! turn's retrieval, which the loop does not run.

/// A `SOVEREIGN_*` env knob that gates or tunes a pipeline step.
/// The registry ([`retrieval_pipeline_flags`]) is the single place
/// that enumerates them — the SSOT for "what retrieval knobs exist".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnvFlag {
    pub name: &'static str,
    /// Human-readable default ("on", "off", a number…), not a parse.
    pub default: &'static str,
    pub purpose: &'static str,
}
