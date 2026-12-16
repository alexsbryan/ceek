// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai svrn/crates/sovereign-core/src/runtime/grounding/search.rs@4b029d3d0
//! Claim-conditioned search inside a sealed evidence universe.
//!
//! `SealedEvidenceSearch` is the one-method capability the gate's
//! audit uses to widen verification from the prompt snapshot to the
//! turn's sealed evidence universe. Contract (every impl): widen the
//! EVIDENCE, never the scope; return empty on ANY failure — the audit
//! degrades to the prompt snapshot, never aborts, never worse than
//! pre-feature behavior.
//!
//! Campaign record, carved (cec-s1-1-dr-loop; PORT_INVENTORY's "The gate's
//! judge", decided at 59fc060): the trait only (upstream lines 91-95). Cut:
//! `ClaimSearcher` and the `impl Runtime` block that constructs it (the
//! daemon chat gate's; the only `Runtime` weld in the judge's slice),
//! `AttachedAssetSearcher`, the `SealedIndexSource`/`SealedIndex`/
//! `SealedIndexRef` seam over `corpus_index` (the U's store, DR-9), the
//! conversation-evidence helpers, and their tests. The loop's own searcher
//! implements this trait where it lands.

/// Claim-conditioned search inside ONE sealed evidence universe.
#[async_trait::async_trait]
pub(crate) trait SealedEvidenceSearch: Send + Sync {
    async fn search(&self, claim: &str) -> Vec<String>;
}
