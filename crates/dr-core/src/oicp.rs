// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai shared/crates/oicp-types/src/lib.rs@4b029d3d0
//! OICP — the inference call vocabulary the DR loop reaches.
//!
//! Campaign record (cec-s1-1-dr-loop; PORT_INVENTORY's landing order, "oicp's
//! completion vocabulary"): upstream this file is the oicp-types crate root
//! over ~45 modules. dr-core may name no path crate but the protocol and the
//! wire (quality/ROLES.toml), so the slice lands here as modules: the
//! completion vocabulary (`completion`, its stream frames), the custody
//! policy's `ShardingPrivacy` (`requirements`) and their closure
//! (`capability`, `forced_choice`, `response`, `error`, `version`, and
//! `manifest`'s `features` block — see that file's record). The other
//! modules (the manifest schema, scoring, evidence, ingest, knowledge, job,
//! slot, tool, ... — the routing scorer and the host/mesh planes) are the
//! named cut; their absence here is the record. The module and re-export
//! lines below are upstream's for the modules kept (the re-export lists
//! trimmed to the items those modules carry, in this workspace's rustfmt
//! order).
//!
//! Seam: upstream's files name their crate root as `crate::`; here the root
//! is `crate::oicp::`, and that path prefix is the one edit in each file.

pub mod capability;
pub mod completion;
pub mod error;
pub mod forced_choice;
pub mod manifest;
pub mod requirements;
pub mod response;
pub mod version;

pub use completion::{
    latency_to_speed, speed_to_latency, CompletionRequest, CompletionResponse, Depth, FinishReason,
    PromptShape, ProviderCapabilities, SamplingMode, Speed, StreamFrame, StreamUsage, ToolSchema,
    TurnAdmission,
};
pub use error::{InferenceError, InferenceResult};

pub use capability::{
    infer_hint_from_profile, proficiency, Capability, CapabilityClaim, CapabilityHint,
    CapabilityProfile, InvalidCapabilityHint, LatencyClass, ProficiencyLevel,
};
pub use manifest::features;
pub use requirements::{InferenceRequirements, PrivacyRequirements, ShardingPrivacy};
pub use response::{MatchQuality, OicpResponseMeta};
pub use version::OICP_VERSION;
