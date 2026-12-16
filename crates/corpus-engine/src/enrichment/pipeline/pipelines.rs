// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/corpus-engine/src/enrichment/pipeline/pipelines/mod.rs@4b029d3d0
//! Concrete `Pipeline` implementations — campaign module record
//! (lift-reader).
//!
//! Upstream declares the sixteen pipeline packs here; they are the v2
//! pipeline generation (the configurable/conversation/engineering/
//! philosophy/referential atlas families, `declaration`, `genre`,
//! `ontology_*`, `relation_focus`, `sketch_parse`) and are cut with it
//! (LIVE_INVENTORY drop: "the old v2 `pipeline/` 35k"). What this row
//! lands is the vocabulary the `document_read` reader reaches into:
//!
//! - [`parse_policy`] — the choice-grading policy
//!   (`validated_choice`, `ATTR_GRADE`) the reader's voice/attribute
//!   projection validates against;
//! - [`literary`] — the whole file returned with lift-build: the
//!   seven-phase `LiteraryPipeline` the enrich build's atlas pipelines
//!   compose (`literary_atlas` reaches it through `super::literary`), so
//!   its phase prompts and parsers land verbatim (the `literary_prompts/`
//!   embeds are verbatim data; provenance lives in scripts/ports.py);
//! - [`literary_atlas`] / [`sketch_parse`] — the atlas pipeline the
//!   enrich build resolves through `resolve_pipeline`
//!   (`sovereign-enrichment-build::pipeline_resolve`), with its
//!   phase-prompt embeds (`literary_atlas_prompts/`), landed with
//!   lift-build. The pipeline struct has since moved to
//!   [`atlas_pipeline`] as `AtlasPipeline`, as it runs every genre;
//!   `literary_atlas` keeps the literary genre's id and the shared
//!   phase helpers;
//! - [`ontology_schema`] — cut to `UNCLASSIFIED_RELATION` (the one name
//!   the typed-records resolution reads); the schema composition reaches
//!   `literary_atlas` and is cut with the packs.
//!
//! Still cut with the v2 pipeline generation: nothing — lift-build lands
//! the atlas generation whole, because `PipelineRegistry::builtin()`
//! names every pack and the enrich build resolves through it. What
//! remains out is per-module, named in the crate's `pipeline.rs` record
//! (`assemble`, `atlas_clustering`, `vector_clustering`, …).
//!
//! All keep their upstream paths, so the readers' `use` lines are
//! verbatim. The `*_prompts/`, `ontologies/` and `ontology_prompt/`
//! trees are verbatim data embeds (include_str!; provenance lives in
//! scripts/ports.py, like the .stderr goldens).

pub mod atlas_pipeline;
pub mod configurable_atlas;
pub mod conversation_atlas;
pub mod declaration;
pub mod engineering_atlas;
pub mod genre;
pub mod literary;
pub mod literary_atlas;
pub mod ontology_parse;
pub mod ontology_prompt;
pub mod ontology_schema;
pub mod parse_policy;
pub mod philosophy_atlas;
pub mod referential_atlas;
pub mod relation_focus;
pub mod sketch_parse;
