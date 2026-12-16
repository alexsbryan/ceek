// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/corpus-engine/src/enrichment/pipeline/mod.rs@4b029d3d0
//! The v2 enrichment pipeline — campaign module record (lift-engine, the
//! recipe-hub slice; extended by lift-build).
//!
//! Upstream this is `enrichment/pipeline/mod.rs`, the module record over
//! the v2 pipeline generation. The lift-engine recipe-hub slice landed
//! it as the `CustomAtlasSpec` record (the struct cut from
//! `pipelines/configurable_atlas.rs`, which `Recipe::custom_atlas_spec`
//! constructs and `tests/main/recipe_back_compat.rs` round-trips
//! through serde). lift-build lands the build/resolve closure, so the
//! struct is back in its own file and this record re-exports it the way
//! upstream's `mod.rs` line 66 does; the reader's
//! `crate::enrichment::pipeline::CustomAtlasSpec` paths stand.
//
// The pipeline vocabulary landed at the historical
// `enrichment::pipeline::<item>` paths (the `pipeline.rs` + `pipeline/`
// pair follows the crate's flat-record pattern; upstream declared these
// under `pipeline/mod.rs`):
//
// - [`atlas`] / [`atlas_extensions`] — the sketch/extraction vocabulary
//   (`ChapterInput`'s section shapes, `ClaimSketch`, the relation/state
//   enums) the reader's projection and RESOLVE's record builders share;
// - [`types`] — the phase vocabulary (`ChatPrompt` re-export,
//   `ChapterInput`, `PhaseFailure`, `PipelinePhase`, …);
// - [`text_helpers`] — the model-output framing helpers;
// - [`runner`] — cut to the phase-1 checkpoint ledger the reader caches
//   through (module record);
// - [`pipelines`] — the pipeline packs; lift-build lands the atlas
//   generation whole (`literary`, `literary_atlas`, `sketch_parse`,
//   `parse_policy` whole, the nine further packs and their prompt/
//   ontology data dirs) because `PipelineRegistry::builtin()` names
//   them and `resolve_pipeline` runs the build through it — module
//   record;
// - [`document_read`] — the reader itself (LIVE_INVENTORY "Reader" row);
// - lift-build's build-crate closure: [`chapter_manifest`],
//   [`exemplar_bank`], [`phase_cache`], [`progress`], [`prompts`],
//   [`registry`], [`trait_def`] — the pipeline vocabulary the enrich
//   build/resolve/config reads through (`resolve_pipeline`, the catalog's
//   `EnrichConfig::phase_cache`, the orchestrator's `EnrichProgress`).
//   [`progress`] is the re-homed sovereign-contracts wire module (see
//   the module's own note); upstream's six-line shim over it is not
//   carried.
//
// Cut with the v2 pipeline generation, still out: `assemble`,
// `atlas_clustering`, `atom_normalizer` (the atlas-reader leaf carries
// one), `run_output`, the runner body, `section_classifier`,
// `section_join`, `typed_schemas`, `validation`, `vector_clustering`
// (the LIVE_INVENTORY drop list) — none is reached by a landed file;
// the compiler names them if that changes.
pub mod atlas;
pub mod atlas_clustering;
pub mod atlas_extensions;
pub mod atom_normalizer;
pub mod chapter_manifest;
pub mod document_read;
pub mod exemplar_bank;
pub mod phase_cache;
pub mod pipelines;
pub mod progress;
pub mod prompts;
pub mod registry;
pub mod run_output;
pub mod runner;
pub mod text_helpers;
pub mod trait_def;
pub mod types;
pub mod vector_clustering;

pub use exemplar_bank::{Exemplar, ExemplarBank, ExemplarKind, ExemplarLint};
// Landed (lift-build): the catalog's `EnrichConfig::phase_cache` names
// `PhaseCache` at the pipeline root, as upstream's own re-export line does.
pub use phase_cache::{CacheModelIdentity, PhaseCache, PhaseCacheMeta, PhaseCacheStatus};
// Landed (lift-build): the remaining root re-exports the enrichment build's
// drivers name — the atlas vocabulary, the chapter manifest, the
// document_read outcome row, the progress wire, the registry, the
// runner/checkpoint surface and the per-phase output types — verbatim from
// upstream's pipeline mod, which re-exports them at the same lines.
pub use atlas::{
    ClaimScope, ClaimSketch, DiscourseAct, EnrichmentDepth, EntitySketch, EntityStateSketch,
    EntityType, EpistemicStatus, EventSketch, EventType, QuestionSketch, QuestionType,
    RelationSketch, RelationStateSketch, RelationType, SectionExtraction, SeedEntities, SeedEntity,
    SeedOrigin, SeedStrategy, StateType,
};
pub use atlas_clustering::{cluster_all_facets, cluster_facet, FacetClusterResult};
pub use chapter_manifest::{
    is_paratext, ChapterEntry, ChapterManifest, ChapterManifestWrite, VOICE_KEY,
};
pub use document_read::{
    DocumentRead, DocumentReadClaim, DocumentReadField, DocumentReadOutcome, DocumentReadStatus,
};
pub use pipelines::configurable_atlas::CUSTOM_TENSION_STRATEGY;
pub use pipelines::configurable_atlas::{CustomAtlasSpec, CustomVocabulary};
pub use progress::{BuildStep, EnrichProgress, EnrichProgressFn};
pub use registry::PipelineRegistry;
pub use run_output::RunOutputWriter;
pub use runner::{
    begin_phase1_checkpoint, checkpoint_processed_ids, collapse_phase1_checkpoint,
    read_phase1_checkpoint, window_in_flight, CascadeResult, CascadeStep, ChapterSelection,
    Phase1CheckpointEntry, Phase1Progress, Phase1RunResult, Phase2AtlasRunResult, Phase2RunResult,
    Phase3RunResult, Phase4RunResult, Phase5RunResult, Phase6RunResult, Phase7RunResult,
    PhaseFailure, PhaseRunResult, PhaseRunner, IN_FLIGHT_ENV as WINDOW_IN_FLIGHT_ENV,
    WINDOW_IN_FLIGHT,
};
pub use trait_def::Pipeline;
pub use types::{
    extract_json_block, is_placeholder_literal, is_truncated_thinking_response,
    strip_reasoning_tags, Atlas, AtlasCluster, CanonicalConcern, ChapterInput, ChatPrompt,
    ChunkCluster, ChunkRecord, CorpusContext, ExtractedGap, ExtractedQuestion, Facet, Grounding,
    InferenceFn, NamedCluster, Phase1ChapterResult, Phase1Failure, Phase1Output, Phase2AtlasOutput,
    Phase2Output, Phase3AtlasOutput, Phase3FacetParseResult, Phase3Output, Phase3ParseResult,
    Phase4Output, Phase5Output, Phase5ParseResult, Phase6Output, Phase6ParseResult, Phase7Output,
    Phase7ParseItem, PhaseFailureKind, PipelinePhase, Position, QuestionCluster, QuestionRef,
    RetryMode, SketchExcerpt, SketchRef, Tension, Vocabulary,
};
pub use vector_clustering::{cluster_vectors, VectorClusterResult};
