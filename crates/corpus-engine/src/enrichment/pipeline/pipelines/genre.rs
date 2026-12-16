// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai upstream/ingest/crates/corpus-engine/src/enrichment/pipeline/pipelines/genre.rs@4b029d3d0
//! `AtlasGenre` — what actually differs between one atlas pipeline and another.
//!
//! # Why this exists
//!
//! The 7-phase atlas machinery is genre-agnostic: Phases 3–7 cluster, name and
//! find tensions over whatever atoms Phase 1 produced. Their prompts are not:
//! a prompt that frames what it is shown (a novel's claims, a rule book's
//! obligations) is the genre's to give, through the methods here. A genre is
//! therefore a Phase-1 ontology, the prompts that carry a frame, and a handful
//! of strategy choices — not a pipeline.
//!
//! `configurable_atlas` already reached that conclusion and wrote it down:
//!
//! > Rather than duplicate ~26 trait-method delegations (which would silently
//! > diverge the day the atlas pipeline gains a new phase), `AtlasPipeline`
//! > carries an optional `CustomOntology` […] leaving every downstream phase
//! > identical.
//!
//! The prebuilt genres predate that realization and are wrappers instead. A
//! wrapper cannot work here, and the reason is mechanical: `compose_phase1`
//! reads its prompt through `self.phase1_system()`, so a wrapper delegating to
//! `self.inner` gets the INNER's prompt. Every method that transitively reads
//! an overridden one has to be copied verbatim to rebind `self` — which is why
//! `conversation_atlas` held a byte-identical copy of literary's
//! `compose_phase1`, and why its terse Phase-1 RETRY silently ran under the
//! literary prompt (the copy stopped one method short). That is the divergence
//! the note above predicted, observed.
//!
//! So: one `impl Pipeline`, over a small trait of what genuinely varies.
//!
//! # A frame is a genre's answer, never a default
//!
//! This trait's first shape gave every method a default reproducing the
//! literary genre, so that a genre "declares only its differences". That made
//! the literary frame the answer to every question a genre did not know it was
//! being asked: a recipe-declared Supreme Court ontology had its Phase-3
//! clusters named as "a cluster of claims the pipeline extracted from a novel"
//! with a "position family" to find (court-graph-all, 2026-11-11), and the
//! first fix (d2e7341e) added a hook with a literary default for two steps,
//! leaving the next step added to the pipeline to be literary again.
//!
//! So every prompt the pipeline sends outside Phase 1 that carries a frame —
//! the terse Phase-1 retry, the Phase-1b coverage top-ups, the Stage-1a seed,
//! Phase-3 naming, the Phase-6 classifier, Phase 8 — comes from a REQUIRED
//! method with no default body. Each genre states each choice in its own impl,
//! and a step added here does not compile until every genre answers for it.
//! The literary prompts live below as [`LiteraryGenre`]'s; a genre that keeps
//! one calls `LiteraryGenre`'s answer by name and says why. Whether a step
//! runs at all (the seed strategy, Phase 1b, the Phase-6 classifier, Phase 8)
//! is read off the same answer by the pipeline, so there is no second method
//! that could disagree.
//!
//! What still has a default carries no prompt frame: Phase 1's shape
//! (`compose_phase1` / `parse_phase1` fall back to the shared section
//! extraction under the genre's own, required, `phase1_system`), the atom
//! kinds, the tension selector, and two non-prompt literary defaults —
//! `vocabulary` and `declaration` — which feed `atlas/ontology.json`, not a
//! model.
//!
//! `CustomOntology` (recipe-driven) and the prebuilt genres are now the same
//! mechanism rather than two — ARCH §10.6, one decider.

use super::super::atlas::SeedEntities;
use super::super::exemplar_bank::Exemplar;
use super::super::types::Phase1ChapterResult;
use super::super::types::{
    AtlasCluster, ChapterInput, ChatPrompt, Facet, SketchExcerpt, Vocabulary,
};
use crate::enrichment::atlas::analysis::{CandidateContent, CorpusShape, TensionStrategy};

/// What one atlas genre changes about the shared 7-phase machinery.
///
/// Every frame-carrying prompt is a required method (see the module note):
/// a genre answers for each one in its own impl. The defaulted methods carry
/// no prompt frame.
pub trait AtlasGenre: Send + Sync + std::fmt::Debug + 'static {
    /// Pipeline id as the registry and the recipe validator see it.
    fn id(&self) -> &'static str;

    /// Human-facing pipeline name.
    fn name(&self) -> &'static str;

    /// Phase-1 extraction system prompt — the ontology. What a genre IS.
    fn phase1_system(&self) -> &'static str;

    /// System prompt for the shared terse Phase-1 retry after a failed
    /// chapter, used when [`compose_phase1_terse`](Self::compose_phase1_terse)
    /// leaves the retry to the shared body. The retry re-extracts under some
    /// ontology, and which one is the genre's to say: `conversation` got the
    /// literary one by omission (the module note) and keeps it, now stated.
    fn phase1_terse_system(&self) -> &'static str;

    /// The Phase-1b coverage top-up's system prompts, `(entity, concept)`, or
    /// `None` when the genre does not run the step. The pipeline runs 1b
    /// exactly when this is `Some`.
    fn phase1b_coverage_systems(&self) -> Option<(&'static str, &'static str)>;

    /// The Stage-1a seed pass's system prompt, or `None` for no seed pass.
    /// The pipeline's `seed_strategy` is `Llm` exactly when this is `Some`
    /// and `None` otherwise: `AtlasPipeline` has no structural seed
    /// extractor, so `Structural` is not a choice a genre here can make.
    fn seed_system(&self) -> Option<&'static str>;

    /// Phase 8's (interpretive configurations) system prompt, or `None` when
    /// the genre does not run Phase 8. The pipeline's
    /// `runs_configuration_phase` is exactly `is_some()`.
    fn phase8_system(&self) -> Option<&'static str>;

    /// The genre's Phase-3 naming of one atlas cluster. `None` means the
    /// genre does not name clusters, which the build refuses
    /// (`atlas_phase_cmd`: "does not implement compose_phase3_facet"), so
    /// every genre here answers `Some`.
    fn compose_phase3_facet(
        &self,
        cluster: &AtlasCluster,
        facet: Facet,
        excerpts: &[SketchExcerpt],
        exemplars: &[&Exemplar],
    ) -> Option<ChatPrompt>;

    /// The genre's Phase-6 conflict classifier, or `None` when the genre does
    /// not classify candidate pairs. The pipeline's
    /// `runs_phase6_atlas_classifier` is exactly `is_some()`, and each
    /// candidate's prompt is [`Phase6Classifier::compose`] of this answer.
    fn phase6_classifier(&self) -> Option<Phase6Classifier>;

    /// Genre vocabulary, or `None` to inherit the literary pipeline's. Not a
    /// prompt: the terms reach `atlas/ontology.json`
    /// (`Pipeline::declared_ontology`), not a model.
    fn vocabulary(&self) -> Option<&Vocabulary> {
        None
    }

    /// See `Pipeline::default_claim_scope`. Only the literary genre reads
    /// an unscoped claim as fiction.
    fn default_claim_scope(&self) -> crate::enrichment::pipeline::atlas::ClaimScope {
        crate::enrichment::pipeline::atlas::ClaimScope::Universal
    }

    /// What the genre declares for `atlas/ontology.json` — see
    /// `Pipeline::declaration`. Defaults to the literary genre's map
    /// (`ontologies/literary_atlas.toml`), which is what every genre's
    /// Phase 1 emits unless it says otherwise.
    fn declaration(&self) -> crate::enrichment::ontology::OntologyPolicies {
        super::declaration::LITERARY.clone()
    }

    /// What this genre's Phase 1 emits — see `Pipeline::phase1_atom_kinds`.
    /// Default: the shared section-extraction schema, which every genre but
    /// engineering uses.
    fn phase1_atom_kinds(&self) -> std::collections::BTreeSet<crate::enrichment::atlas::AtomType> {
        crate::enrichment::atlas::inventory::section_extraction_kinds()
    }

    /// How Phase-6 finds candidate tension pairs.
    fn tension_strategy(&self) -> TensionStrategy {
        TensionStrategy::Graph
    }

    /// The same question, asked of a corpus whose shape has been measured.
    ///
    /// The selector is a DERIVED facet, not a declared one
    /// (ONTOLOGY_PRIMITIVES §2 axis 5), so the genre gets the corpus's
    /// shape and returns what it wants to run. The default ignores the
    /// shape and answers [`tension_strategy`](Self::tension_strategy) — a
    /// prebuilt genre's selector is a property of the genre, not of the
    /// material it was pointed at, and I2 says a genre that declares
    /// nothing behaves as it did.
    fn derive_tension_strategy(&self, _shape: &CorpusShape) -> TensionStrategy {
        self.tension_strategy()
    }

    /// Compose the genre's own Phase-1 prompt. `None` — the default — uses the
    /// shared atlas Phase 1 (the section-extraction schema under this genre's
    /// [`phase1_system`](Self::phase1_system)), which is what a genre that
    /// differs only in ontology wants.
    ///
    /// Override when the genre's Phase 1 emits a DIFFERENT SHAPE, not just a
    /// different ontology — `engineering` extracts a flat claims envelope, so
    /// it brings its own body, schema and [`parse_phase1`](Self::parse_phase1).
    fn compose_phase1(
        &self,
        _chapter: &ChapterInput,
        _exemplars: &[&Exemplar],
        _seed: Option<&SeedEntities>,
    ) -> Option<ChatPrompt> {
        None
    }

    /// Compose the genre's terse Phase-1 retry. `None` uses the shared retry
    /// under [`phase1_terse_system`](Self::phase1_terse_system).
    fn compose_phase1_terse(&self, _chapter: &ChapterInput) -> Option<ChatPrompt> {
        None
    }

    /// Parse a Phase-1 response under the genre's own schema. `None` uses the
    /// shared section-extraction parse. A genre that overrides
    /// [`compose_phase1`](Self::compose_phase1) with a different schema MUST
    /// override this too, or it will parse its own output with the wrong reader.
    fn parse_phase1(&self, _response: &str) -> Option<crate::error::Result<Phase1ChapterResult>> {
        None
    }
}

/// A genre's Phase-6 conflict classifier, asked without a candidate: the
/// system message that frames the question, the schema the verdict is held
/// to, and how one candidate pair is shown. Only `render_user` reads the
/// candidate, so whether the step runs is the genre's answer, not a flag
/// beside it.
pub struct Phase6Classifier {
    /// The system message.
    pub system: String,
    /// The JSON Schema the verdict is constrained to.
    pub response_schema: serde_json::Value,
    /// The user message for one candidate pair.
    pub render_user: Box<dyn Fn(&CandidateContent) -> String + Send + Sync>,
}

impl Phase6Classifier {
    /// The prompt for one candidate pair; the envelope (schema name, phase
    /// id, output budget) is the same for every genre.
    pub fn compose(self, content: &CandidateContent) -> ChatPrompt {
        let user = (self.render_user)(content);
        ChatPrompt::new(self.system, user)
            .with_response_schema("phase6_classifier_response", self.response_schema)
            .with_phase_id("phase6_classifier")
            .with_max_output_tokens(256)
    }
}

// ── The literary genre's prompts ─────────────────────────────────────────
//
// These were the atlas pipeline's own statics (when it was still
// `LiteraryAtlasPipeline`, named for this genre), which is how they
// became every genre's default. They are the literary genre's: a genre that
// sends one asks `LiteraryGenre` for it by name.

pub(super) static PHASE1_ATLAS_SYSTEM: ::std::sync::LazyLock<&'static str> =
    ::std::sync::LazyLock::new(|| {
        crate::enrichment::pipeline::prompts::load_or_baked(
            "literary_atlas/phase1_system.md",
            include_str!("literary_atlas_prompts/phase1_system.md"),
        )
    });

static PHASE1B_ENTITY_COVERAGE: ::std::sync::LazyLock<&'static str> =
    ::std::sync::LazyLock::new(|| {
        crate::enrichment::pipeline::prompts::load_or_baked(
            "literary_atlas/phase1b_entity_coverage.md",
            include_str!("literary_atlas_prompts/phase1b_entity_coverage.md"),
        )
    });

static PHASE1B_CONCEPT_COVERAGE: ::std::sync::LazyLock<&'static str> =
    ::std::sync::LazyLock::new(|| {
        crate::enrichment::pipeline::prompts::load_or_baked(
            "literary_atlas/phase1b_concept_coverage.md",
            include_str!("literary_atlas_prompts/phase1b_concept_coverage.md"),
        )
    });

/// Terse Phase 1 preamble used when a default run failed with
/// `PhaseFailureKind::ThinkTruncated`. The asset drops the shape
/// example and prepends a "no reasoning trace" directive so the
/// model emits JSON directly instead of burning its output budget
/// on reflection.
pub(super) static PHASE1_ATLAS_SYSTEM_TERSE: ::std::sync::LazyLock<&'static str> =
    ::std::sync::LazyLock::new(|| {
        crate::enrichment::pipeline::prompts::load_or_baked(
            "literary_atlas/phase1_system_terse.md",
            include_str!("literary_atlas_prompts/phase1_system_terse.md"),
        )
    });

// Per-facet Phase 3 naming preambles, selected by facet. Each targets the
// naming convention from spec §5.3 — question → thematic concern, claim →
// position family, entity-state → trajectory arc, relation-state →
// relational dynamic, event → narrative thread.
pub(super) static PHASE3_QUESTION_NAMING: ::std::sync::LazyLock<&'static str> =
    ::std::sync::LazyLock::new(|| {
        crate::enrichment::pipeline::prompts::load_or_baked(
            "literary_atlas/phase3_question_naming.md",
            include_str!("literary_atlas_prompts/phase3_question_naming.md"),
        )
    });
pub(super) static PHASE3_CLAIM_NAMING: ::std::sync::LazyLock<&'static str> =
    ::std::sync::LazyLock::new(|| {
        crate::enrichment::pipeline::prompts::load_or_baked(
            "literary_atlas/phase3_claim_naming.md",
            include_str!("literary_atlas_prompts/phase3_claim_naming.md"),
        )
    });
pub(super) static PHASE3_ENTITY_STATE_NAMING: ::std::sync::LazyLock<&'static str> =
    ::std::sync::LazyLock::new(|| {
        crate::enrichment::pipeline::prompts::load_or_baked(
            "literary_atlas/phase3_entity_state_trajectory_naming.md",
            include_str!("literary_atlas_prompts/phase3_entity_state_trajectory_naming.md"),
        )
    });
pub(super) static PHASE3_RELATION_STATE_NAMING: ::std::sync::LazyLock<&'static str> =
    ::std::sync::LazyLock::new(|| {
        crate::enrichment::pipeline::prompts::load_or_baked(
            "literary_atlas/phase3_relation_state_trajectory_naming.md",
            include_str!("literary_atlas_prompts/phase3_relation_state_trajectory_naming.md"),
        )
    });
pub(super) static PHASE3_EVENT_NAMING: ::std::sync::LazyLock<&'static str> =
    ::std::sync::LazyLock::new(|| {
        crate::enrichment::pipeline::prompts::load_or_baked(
            "literary_atlas/phase3_event_thread_naming.md",
            include_str!("literary_atlas_prompts/phase3_event_thread_naming.md"),
        )
    });

pub(super) static PHASE1A_SEED_SYSTEM: ::std::sync::LazyLock<&'static str> =
    ::std::sync::LazyLock::new(|| {
        crate::enrichment::pipeline::prompts::load_or_baked(
            "literary_atlas/phase1a_seed_system.md",
            include_str!("literary_atlas_prompts/phase1a_seed_system.md"),
        )
    });

/// Phase 8 configuration-detection preamble. The LLM reads the
/// atlas summary (not raw text) and emits 0–3 Configuration atoms
/// per spec §2.7, each with an `interpretive_note` articulating
/// alternative readings (the Ricoeur constraint per spec §1.2).
pub(super) static PHASE8_CONFIGURATION_SYSTEM: ::std::sync::LazyLock<&'static str> =
    ::std::sync::LazyLock::new(|| {
        crate::enrichment::pipeline::prompts::load_or_baked(
            "literary_atlas/phase8_configuration.md",
            include_str!("literary_atlas_prompts/phase8_configuration.md"),
        )
    });

/// Phase 6 atlas Tension classifier preamble. The LLM reads one
/// resolved candidate (a claim+state pair sharing an entity) and
/// returns a verdict on whether they are in genuine structural
/// tension. Yes-verdicts promote to `EdgeType::Tension` records on
/// `edges.json` via `analysis::tension_classifier::classification_to_edge`.
pub(super) static PHASE6_CLASSIFIER_SYSTEM: ::std::sync::LazyLock<&'static str> =
    ::std::sync::LazyLock::new(|| {
        crate::enrichment::pipeline::prompts::load_or_baked(
            "literary_atlas/phase6_classifier_system.md",
            include_str!("literary_atlas_prompts/phase6_classifier_system.md"),
        )
    });

/// The baked literary genre. It is the reference genre, not the default
/// one: every answer below is the literary frame, stated.
#[derive(Debug, Clone, Copy, Default)]
pub struct LiteraryGenre;

impl AtlasGenre for LiteraryGenre {
    fn id(&self) -> &'static str {
        super::literary_atlas::PIPELINE_ID
    }

    fn default_claim_scope(&self) -> crate::enrichment::pipeline::atlas::ClaimScope {
        crate::enrichment::pipeline::atlas::ClaimScope::Fictional
    }

    fn name(&self) -> &'static str {
        "Literary — atlas atom graph"
    }

    fn phase1_system(&self) -> &'static str {
        *PHASE1_ATLAS_SYSTEM
    }

    fn phase1_terse_system(&self) -> &'static str {
        *PHASE1_ATLAS_SYSTEM_TERSE
    }

    fn phase1b_coverage_systems(&self) -> Option<(&'static str, &'static str)> {
        Some((*PHASE1B_ENTITY_COVERAGE, *PHASE1B_CONCEPT_COVERAGE))
    }

    fn seed_system(&self) -> Option<&'static str> {
        Some(*PHASE1A_SEED_SYSTEM)
    }

    fn phase8_system(&self) -> Option<&'static str> {
        Some(*PHASE8_CONFIGURATION_SYSTEM)
    }

    /// Name a cluster as a novel's: thematic concern, position family,
    /// trajectory arc, relational dynamic, narrative thread.
    fn compose_phase3_facet(
        &self,
        cluster: &AtlasCluster,
        facet: Facet,
        excerpts: &[SketchExcerpt],
        exemplars: &[&Exemplar],
    ) -> Option<ChatPrompt> {
        let system = match facet {
            Facet::Question => *PHASE3_QUESTION_NAMING,
            Facet::Claim => *PHASE3_CLAIM_NAMING,
            Facet::EntityState => *PHASE3_ENTITY_STATE_NAMING,
            Facet::RelationState => *PHASE3_RELATION_STATE_NAMING,
            Facet::Event => *PHASE3_EVENT_NAMING,
        };
        let user =
            super::literary_atlas::render_phase3_facet_user(cluster, facet, excerpts, exemplars);
        Some(
            ChatPrompt::new(system, user)
                .with_response_schema("phase3_label", super::literary_atlas::phase3_label_schema())
                .with_phase_id("phase3_facet")
                .with_max_output_tokens(512),
        )
    }

    /// Judge a candidate as narrative tension between characters.
    fn phase6_classifier(&self) -> Option<Phase6Classifier> {
        Some(Phase6Classifier {
            system: PHASE6_CLASSIFIER_SYSTEM.to_string(),
            response_schema: crate::enrichment::atlas::analysis::phase6_classifier_response_schema(
            ),
            render_user: Box::new(super::literary_atlas::render_phase6_classifier_user_body),
        })
    }
}

#[cfg(test)]
#[path = "genre_tests.rs"]
mod tests;
