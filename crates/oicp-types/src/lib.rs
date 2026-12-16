// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai shared/crates/oicp-types/src/lib.rs@4b029d3d0
//! The OICP evidence slice (the lift-evidence row) and the loop's slice
//! (lift-dr): the modules the verify/align wire contract and the DR loop's
//! closure name — `evidence` (v0.5 §2), `verify` (v0.6 §2), `knowledge`
//! (verify's `RequestPriority`; the module rides whole), the two leaf
//! record types `evidence`'s `Document` and `Span` carry (`record`,
//! `locator`), and — lift-dr — `completion` (the completion vocabulary the
//! contract types re-export), `requirements` (the custody policy's
//! `ShardingPrivacy`), `capability`/`scoring`/`manifest`/`ingest` (their
//! closure), `error` (the contract `Error`'s `InferenceError`), `version`.
//!
//! One module here is NOT upstream OICP protocol: `embed_quirks` is the
//! sovereign-contracts embed-input table, landed in this crate because the
//! contracts leaf is not a campaign crate (the module's own campaign note
//! names the row that restores its historical path).
//!
//! `transcript` rides whole (lift-engine, the recipe-hub slice): the
//! recipe family's `[[document]]` `format = "transcript"` rule, whose
//! closure is `locator` alone. Upstream it is read by corpus-engine's
//! `recipe_documents`; the corpus-engine edge returns with the engine's
//! ingest slice.
//!
//! Upstream `lib.rs` declares ~40 modules of the protocol; this record
//! keeps the lifted modules and their crate-root re-exports verbatim. The
//! rest of the protocol (activity, job, jsonrpc,
//! model_aliases, tenant, work, …) is not in
//! the slice and is named in the crate manifest.
//!
//! Landed (lift-reader): [`tool_calls`] — the OICP tool-call vocabulary
//! and the one JSON-block extractor (`extract_json_block`) the engine's
//! `pipeline::text_helpers` re-exports at its historical path; the
//! reader's phase parsers run it on every model response.
#![warn(missing_docs)]

pub mod capability;
pub mod chat_turn;
pub mod completion;
pub mod consult;
pub mod embed_quirks;
pub mod error;
pub mod evidence;
pub mod forced_choice;
pub mod inference_service;
pub mod ingest;
// Landed (ui-door, 2026-12-03): the JSON-RPC envelope and the MCP wire
// vocabulary the MCP dispatcher (host-kit `mcp`) speaks; the door is
// docs/UI_LAYER_SPEC.md's.
pub mod jsonrpc;
pub mod knowledge;
pub mod locator;
pub mod manifest;
pub mod mcp;
pub mod openai_types;
pub mod origin;
pub mod record;
pub mod requirements;
pub mod response;
pub mod scoring;
pub mod slot;
pub mod tool;
pub mod tool_calls;
pub mod transcript;
pub mod verify;
pub mod version;
// lift-dr: the capabilities wire the daemon's rails_status read carries
// (upstream `oicp_types::capabilities`; distinct from `capability`).
pub mod capabilities;

pub use capability::{
    infer_hint_from_profile, proficiency, Capability, CapabilityClaim, CapabilityHint,
    CapabilityProfile, InvalidCapabilityHint, LatencyClass, ProficiencyLevel,
};
pub use completion::{
    latency_to_speed, speed_to_latency, CompletionRequest, CompletionResponse, Depth, FinishReason,
    PromptShape, ProviderCapabilities, SamplingMode, Speed, StreamFrame, StreamUsage, ToolSchema,
    TurnAdmission,
};
pub use embed_quirks::{classifier_input, EmbedQuirks, CLASSIFIER_INSTRUCTION};
pub use error::{InferenceError, InferenceResult};
pub use evidence::{
    AlignRequest, AlignResponse, Alignment, CorpusTexts, Difference, DifferenceKind, Document,
    DocumentUnavailable, EvidenceEndpoints, Excluded, IdentityQuery, IdentityReport, Locus,
    LocusRefusal, PrivacyEnvelope, ReplyIdentity, ServedSlot, SourceRef, Span, TextSlice,
    TierVerifier, Unavailable,
};
pub use inference_service::{
    EditSlotStatus, FimCompletionRequest, FimStreamStart, LocalInferenceError,
};
pub use ingest::{
    CorpusIngestProgress, CorpusInstallRequest, CorpusInstallResponse, CorpusProgressResponse,
    IngestDocument, IngestDocumentState, IngestEndpoints, IngestPhase, RecipeStageReport,
    RecipeTestOptions, RecipeTestReport, RecipeTestRequest,
};
pub use knowledge::{
    ChunkRange, CorpusShardInfo, Granularity, IndexPlace, KnowledgeResult, KnowledgeSearchRequest,
    KnowledgeSearchResponse, LandscapeDigestEntry, LandscapeDigestRequest, LandscapeDigestResponse,
    QueuedCorpus, RequestPriority, Scorer, SentencePlace, SentenceRoute, SentenceScorer, Truncated,
};
pub use locator::{HeadingOutline, SpanLocator};
pub use manifest::{
    features, CorpusDescriptor, EmbedModelInfo, FederatedMeshDescriptor, FederationManifest,
    KnowledgeManifest, ModelStatus, NormalizationStrategy, PoolingStrategy, ProviderInfo,
    ProviderManifest, ProviderModel, ProviderType,
};
pub use origin::OriginKind;
pub use record::{LookupOutcome, MergedRecord, RecordLookup};
pub use requirements::{InferenceRequirements, PrivacyRequirements, ShardingPrivacy};
pub use response::{MatchQuality, OicpResponseMeta};
pub use scoring::{
    apply_throughput_observation, best_claim_for_request, cold_start_weight, effective_affinity,
    hint_match_score, latency_match_score, load_penalty, locality_bonus, pick_better,
    score_claim_for_request, score_with_adjustments, throughput_factor, throughput_factor_source,
    BenchmarkResult, NodeLocality, NodeObservations, ScoreBreakdown, ScoredClaim,
    COLD_START_MIN_WEIGHT, COLD_START_SAMPLES, CONFIDENCE_SAMPLES, HINT_GENERAL_FALLBACK_SCORE,
    LATENCY_ADJACENT_SCORE, LATENCY_TWO_CLASS_SCORE, LOAD_COEFFICIENT, LOCALITY_FAR_BONUS,
    LOCALITY_LOCAL_BONUS, LOCALITY_NEAR_BONUS, SCORING_EPSILON, THROUGHPUT_EWMA_ALPHA,
    THROUGHPUT_FLOOR, THROUGHPUT_OBSERVATION_THRESHOLD, THROUGHPUT_REFERENCE_TG_TOK_S,
};
/// Landed (lift-build): the tool-descriptor vocabulary — `Effect`,
/// `Idempotency`, `Latency`, `Scope`, `ToolDescriptor`, `ToolExample` — the
/// enrichment build's `DeclaredTool` descriptors compile against; upstream
/// re-exports it at the same line of its own `lib.rs`. `slot` rides the same
/// row: `InferenceProvider`'s slot introspection (`ResidentSlot`,
/// `SlotDecodeEvidence`, `ComputeChildStatus`) names it, and
/// `oicp-client`'s provider surface carries those methods.
pub use slot::{
    ComputeChildStatus, ResidentSlot, SlotDecodeEvidence, SlotPlacement, WorkerPlacement,
};
pub use tool::{Effect, Idempotency, Latency, Scope, ToolDescriptor, ToolExample};
pub use transcript::{DocumentFormat, TranscriptShape, TurnOutline, TurnStart};
pub use verify::{ClaimSpecific, ClaimSpecificKind, DifferingSpecific};
pub use version::OICP_VERSION;
