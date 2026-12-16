// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai shared/crates/oicp-types/src/response.rs@4b029d3d0
//! Response metadata (v0.3 §5.2) echoed on completions.

use serde::{Deserialize, Serialize};

// Campaign cut (cec-s1-1-dr-loop): the doc-only `manifest::ProviderModel`
// import — the manifest schema is cut (see `manifest.rs`).

// -----------------------------------------------------------------
// Section 5.2 — Response Metadata
// -----------------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OicpResponseMeta {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quantization: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub match_quality: Option<MatchQuality>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    /// v0.4 §6: fingerprint of the concrete model that produced this
    /// response — the same token as the resolved model's
    /// [`ProviderModel::fingerprint`]. Lets a client key model-dependent
    /// caches correctly across a model swap. Gated by the
    /// `model_fingerprint` feature; absent on v0.3 hosts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_fingerprint: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchQuality {
    Full,
    Partial,
    Degraded,
    Unmatched,
}
