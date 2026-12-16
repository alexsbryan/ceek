// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/corpus-engine/src/enrichment/atlas/analysis/mod.rs@4b029d3d0
//! Post-resolution atlas analysis passes — campaign module record
//! (lift-build).
//!
//! These run after Phases 3a/3b populate atoms and structural edges.
//! They read the resolved atlas, surface relationships the resolver
//! left implicit, and write their output to the atlas directory
//! alongside the atoms/edges files.
//!
//! Upstream `mod.rs` declares twelve children. This row lands the seven
//! the atlas pipelines and the enrich build reach — [`tensions`] (the
//! candidate selector + `TensionStrategy` the recipe-ontology corpora
//! declare), [`tension_policy`], [`tension_classifier`] (the Phase-6
//! LLM classifier the `Pipeline` trait's hooks carry),
//! [`holistic_classifier`], [`tension_shape`], [`tension_fields`] and
//! [`configuration`] (the Phase-8 parse/summary vocabulary, whose
//! `AtlasSummary`/`Phase8ParseItem` the trait hooks and the build's
//! schema review read). The re-export block below is upstream's,
//! restricted to the landed children.
//!
//! Still cut, each named: `gaps`, `parcel_analytics`, `patterns_adapter`
//! (reaches the dropped `investigation/` vertical), `sec_facts` and
//! `starter_questions` — the p3 analysis apps and their adapters
//! (LIVE_INVENTORY decision 4, "analysis stays p3"); they return beside
//! the rows that land their consumers. `sec_facts` came back with
//! port-tests-restore-engine as its recipe half only (the engine's
//! `CorpusReadPort::declared_authority_tool` reads it); its store half is
//! named in `sec_facts/mod.rs`. The lift-reader interim record
//! (a single `analysis.rs` spliced from `tensions.rs` +
//! `tension_policy.rs` down to the recipe-declared vocabulary) is
//! superseded by the whole files.

pub mod configuration;
pub mod gaps;
pub mod holistic_classifier;
pub mod patterns_adapter;
pub mod sec_facts;
pub mod tension_classifier;
pub mod tension_fields;
pub mod tension_policy;
pub mod tension_shape;
pub mod tensions;

pub use configuration::{
    parse_configurations, summarise_atlas, AtlasSummary, AtlasSummaryParams, ClaimSynopsis,
    ConfigurationsOutput, EntitySynopsis, EventSynopsis, Phase8ParseItem, QuestionSynopsis,
    RelationSynopsis, TrajectorySynopsis,
};
pub use holistic_classifier::{
    parse_holistic_response, render_holistic_user_body, HolisticTension,
};
pub use tension_classifier::{
    classification_to_edge, classification_to_same_as_claim, merge_same_as_claims,
    next_claim_ordinal, parse_phase6_classifier_response, phase6_classifier_response_schema,
    phase6_classifier_response_schema_with_relation, resolve_candidate_content, AtomIndex,
    CandidateContent, Phase6Classification, Phase6Relation, Phase6Verdict, TensionSide,
    SAME_AS_CLAIM_KIND, SAME_AS_GRADE_CLASSIFIER, SAME_AS_GRADE_KEY, SAME_AS_MERGED_KEY,
};
pub use tension_policy::{
    drop_non_comparable_pairs, restrict_claims_to_types, BetweenOutcome, ComparabilityReport,
    SAME_FIELD_CLOCK, SAME_FIELD_SUBJECT,
};
pub use tension_shape::{derive_declared_strategy, CorpusShape};
pub use tensions::{
    select_candidates, select_embedding_topk, CandidateSource, TensionCandidate,
    TensionCandidatesOutput, TensionStrategy,
};
