// SPDX-License-Identifier: AGPL-3.0-or-later
//! `AtlasPipeline` — the one atlas pipeline every genre runs through.
//!
//! The struct and its `impl Pipeline` were `AtlasPipeline` in
//! `literary_atlas.rs` (whose provenance line names the upstream file they
//! came from), named for the genre the pipeline began as. It hosts every genre — literary,
//! conversation, engineering and a recipe's custom ontology — and holds no
//! prompt of its own: what frames a prompt is the genre's answer
//! ([`super::genre::AtlasGenre`]). The literary genre keeps its name and id
//! (`LiteraryGenre`, `literary_atlas::PIPELINE_ID = "literary_atlas"`).
//!
//! The shared helpers the phases below call (the Phase-1 user body and
//! schema, the seed and 1b schemas and parsers, the Phase-8 tolerant parser)
//! still live in `literary_atlas.rs` beside the tests that pin them, where the
//! philosophy and referential pipelines import them from too.

use super::super::atlas::{
    EntitySketch, EntityType, SectionExtraction, SeedEntities, SeedEntity, SeedStrategy,
};
use super::super::exemplar_bank::Exemplar;
use super::super::trait_def::Pipeline;
use super::super::types::*;
use super::literary::{prepare_phase_json, LiteraryPipeline};
use super::literary_atlas::{
    parse_phase1b_coverage_response, parse_phase8_configuration_tolerant,
    phase1_section_extraction_schema, phase1a_seed_schema, phase3_metadata_value_to_string,
    render_phase1_user_body, render_phase1b_user_body,
};
use crate::enrichment::domain::ClusteringConfig;
use crate::error::{Error, Result};

/// The atlas pipeline, for every genre: literary, conversation, engineering
/// and a recipe's custom ontology run through this one struct, and the
/// philosophy and referential pipelines wrap it. Extracts the atlas atom
/// graph in Phase 1 and composes every later frame-carrying prompt from its
/// genre; only the unreached concern/position flow
/// (`compose_phase3`/`5`/`6`/`7`) still delegates to `LiteraryPipeline`.
pub struct AtlasPipeline {
    inner: LiteraryPipeline,
    /// Which genre this pipeline runs. `id`/`name`/`vocabulary`, the Phase-1
    /// extraction prompt, every frame-carrying prompt after it (terse retry,
    /// 1b coverage, seed, Phase-3 naming, Phase-6 classifier, Phase 8) and a
    /// handful of strategy choices come from here; the mechanics of Phases
    /// 2–8 are identical for every genre, because a genre is an ontology and
    /// its frames, not a pipeline. See [`super::genre::AtlasGenre`].
    genre: std::sync::Arc<dyn super::genre::AtlasGenre>,
}

impl AtlasPipeline {
    /// The atlas pipeline under the literary genre (`literary_atlas`): what
    /// the registry builds for that id, and what the philosophy and
    /// referential wrappers hold as `inner`.
    pub fn new() -> Self {
        Self::with_genre(std::sync::Arc::new(super::genre::LiteraryGenre))
    }

    /// Build the atlas pipeline for one genre. The ONE constructor every genre
    /// goes through, prebuilt or recipe-driven — there is no second path that
    /// could acquire a different set of downstream phases.
    pub fn with_genre(genre: std::sync::Arc<dyn super::genre::AtlasGenre>) -> Self {
        Self {
            inner: LiteraryPipeline::new(),
            genre,
        }
    }

    /// Build a recipe-customized atlas pipeline from a custom ontology spec.
    /// Reports `id() = "custom_atlas"` and extracts Phase-1 atoms under the
    /// recipe's domain guidance (a neutral base prompt + the domain focus);
    /// downstream phases (3–7) are identical to every other genre.
    pub fn with_custom_ontology(spec: &super::configurable_atlas::CustomAtlasSpec) -> Self {
        Self::with_genre(std::sync::Arc::new(
            super::configurable_atlas::CustomOntology::build(spec),
        ))
    }
}

impl Default for AtlasPipeline {
    fn default() -> Self {
        Self::new()
    }
}

impl Pipeline for AtlasPipeline {
    fn id(&self) -> &'static str {
        self.genre.id()
    }

    fn name(&self) -> &'static str {
        self.genre.name()
    }

    fn vocabulary(&self) -> &Vocabulary {
        match self.genre.vocabulary() {
            Some(v) => v,
            None => self.inner.vocabulary(),
        }
    }

    fn declaration(&self) -> crate::enrichment::ontology::OntologyPolicies {
        self.genre.declaration()
    }

    // ── Phase system preambles ────────────────────────────────
    //
    // `phase3_system`..`phase7_system` and `compose_phase3`/`5`/`6`/`7`
    // below delegate to the plain `literary` pipeline's concern/position
    // flow, and no atlas build reaches them: their only caller is
    // `PhaseRunner::phase_{3,5,6,7}_*`, reached only through
    // `PhaseRunner::cascade`, which nothing outside `corpus-engine`'s own
    // tests calls (`grep -rn '\.cascade(' crates`, 2026-11-11). An atlas
    // build names through `compose_phase3_facet`, classifies through
    // `compose_phase6_atlas_classifier` and rolls up through
    // `compose_phase8_configuration`, all of which ask the genre. Were the
    // cascade ever pointed at an atlas pipeline these would send the
    // literary concern/position prompts for every genre; route them
    // through `AtlasGenre` before that.

    fn phase1_system(&self) -> &'static str {
        self.genre.phase1_system()
    }

    fn phase3_system(&self) -> &'static str {
        self.inner.phase3_system()
    }

    fn phase5_system(&self) -> &'static str {
        self.inner.phase5_system()
    }

    fn phase6_system(&self) -> &'static str {
        self.inner.phase6_system()
    }

    fn phase7_system(&self) -> &'static str {
        self.inner.phase7_system()
    }

    // ── Phase 1 — atlas extraction ────────────────────────────

    fn compose_phase1(&self, chapter: &ChapterInput, exemplars: &[&Exemplar]) -> ChatPrompt {
        if let Some(p) = self.genre.compose_phase1(chapter, exemplars, None) {
            return p;
        }
        // Delegate to the seed-aware variant with no seed so the
        // seed-aware rendering path has a single call site. When a
        // seed is available the runner calls `compose_phase1_with_seed`
        // directly and gets the same body + an extra "known canonical
        // names" block at the top.
        let user = render_phase1_user_body(
            chapter, exemplars, /*include_exemplars=*/ true, /*seed=*/ None,
        );
        ChatPrompt::new(self.phase1_system(), user)
            .with_response_schema(
                "phase1_section_extraction",
                phase1_section_extraction_schema(),
            )
            .with_phase_id("phase1")
    }

    /// Terse Phase 1 variant. Dispatched by the runner when a
    /// default-pass failure is classified as
    /// `PhaseFailureKind::ThinkTruncated`. Swaps the system preamble
    /// and drops the exemplar block to save tokens on a chapter that
    /// already blew past the output budget. Parser is shared with
    /// the default variant.
    fn compose_phase1_terse(&self, chapter: &ChapterInput) -> Option<ChatPrompt> {
        if let Some(p) = self.genre.compose_phase1_terse(chapter) {
            return Some(p);
        }
        let user = render_phase1_user_body(
            chapter,
            /*exemplars=*/ &[],
            /*include_exemplars=*/ false,
            /*seed=*/ None,
        );
        // The genre names the ontology the retry re-extracts under (a custom
        // atlas its own, the literary genre its terse prompt).
        let system = self.genre.phase1_terse_system();
        Some(
            ChatPrompt::new(system, user)
                .with_response_schema(
                    "phase1_section_extraction",
                    phase1_section_extraction_schema(),
                )
                .with_phase_id("phase1_terse"),
        )
    }

    // ── Phase 1b coverage check ────────────────────────────────

    fn compose_phase1b_entity_coverage(
        &self,
        chapter: &ChapterInput,
        existing: &SectionExtraction,
    ) -> Option<ChatPrompt> {
        // The genre gives the 1b prompts or says the step does not run.
        let (entity, _) = self.genre.phase1b_coverage_systems()?;
        let user = render_phase1b_user_body(chapter, existing);
        Some(
            ChatPrompt::new(entity, user)
                .with_phase_id("phase1b_entity")
                .with_max_output_tokens(512),
        )
    }

    fn compose_phase1b_concept_coverage(
        &self,
        chapter: &ChapterInput,
        existing: &SectionExtraction,
    ) -> Option<ChatPrompt> {
        let (_, concept) = self.genre.phase1b_coverage_systems()?;
        let user = render_phase1b_user_body(chapter, existing);
        Some(
            ChatPrompt::new(concept, user)
                .with_phase_id("phase1b_concept")
                .with_max_output_tokens(512),
        )
    }

    fn parse_phase1b_coverage(&self, response: &str) -> Result<Vec<EntitySketch>> {
        parse_phase1b_coverage_response(response)
    }

    // ── Stage 1a — seed extraction ─────────────────────────────

    /// An LLM seed pass exactly when the genre gives a seed prompt: one
    /// answer, so the strategy and the prompt cannot disagree.
    fn seed_strategy(&self) -> SeedStrategy {
        match self.genre.seed_system() {
            Some(_) => SeedStrategy::Llm,
            None => SeedStrategy::None,
        }
    }

    fn compose_seed_prompt(&self, first_section: &ChapterInput) -> Option<ChatPrompt> {
        let system = self.genre.seed_system()?;
        let mut user = String::new();
        user.push_str("# Opening section\n\n");
        user.push_str(&format!("**Title:** {}\n", first_section.title));
        if let Some(ord) = first_section.metadata.get("ordinal") {
            user.push_str(&format!("**Position:** chapter {ord}\n"));
        }
        user.push_str("\n**Body:**\n\n");
        user.push_str(&first_section.text);
        user.push_str("\n\n---\n\n");
        user.push_str(
            "Respond with a single JSON object per the schema in the system \
             message. Entities only. No prose, no <think> block.",
        );
        Some(
            ChatPrompt::new(system, user)
                .with_phase_id("phase1_seed")
                // GRAMMAR, NOT A REQUEST. The user turn above asks for "a
                // single JSON object per the schema in the system message"
                // and, unconstrained, that is a hope: `enrich build
                // chaos-secret-agent` died on 2026-09-08 at
                // `stage 1a (seed) response is not valid JSON: expected `:`
                // at line 28 column 15`, taking all ten steps with it, on a
                // dense opening chapter. `phase1a_seed_schema()` is defined
                // IN THIS FILE (below) and `philosophy_atlas` has applied it
                // to this very stage all along, recording the same failure —
                // "without a schema produce prose-prefixed or truncated JSON
                // that fails to parse". The schema was exported to a sibling
                // and never applied at home (ARCH §7.6: never ask a model to
                // guarantee what code can enforce).
                .with_response_schema("phase1a_seed", phase1a_seed_schema())
                // Same headroom as the sibling: a seed list can run 30+
                // entities on a dense opening, and a truncated response is
                // the other way this stage produces unparseable JSON.
                .with_max_output_tokens(4096),
        )
    }

    fn parse_seed_response(&self, response: &str) -> Result<Vec<SeedEntity>> {
        let cleaned = prepare_phase_json(response, "stage 1a (seed)")?;

        #[derive(serde::Deserialize)]
        struct Raw {
            #[serde(default)]
            entries: Vec<Option<RawSeedEntry>>,
        }
        #[derive(serde::Deserialize, Default)]
        #[serde(default)]
        struct RawSeedEntry {
            canonical_name: String,
            aliases: Vec<Option<String>>,
            entity_type: Option<EntityType>,
            description: String,
        }

        let raw: Raw = serde_json::from_str(&cleaned).map_err(|e| {
            Error::Serialization(format!("stage 1a (seed) response is not valid JSON: {e}"))
        })?;

        let mut entries: Vec<SeedEntity> = Vec::with_capacity(raw.entries.len());
        for item in raw.entries.into_iter().flatten() {
            let canonical = item.canonical_name.trim().to_string();
            if canonical.is_empty() || is_placeholder_literal(&canonical) {
                continue;
            }
            let description = item.description.trim().to_string();
            let description = if is_placeholder_literal(&description) {
                String::new()
            } else {
                description
            };
            let aliases: Vec<String> = item
                .aliases
                .into_iter()
                .flatten()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty() && !is_placeholder_literal(s))
                .collect();
            entries.push(SeedEntity {
                canonical_name: canonical,
                aliases,
                entity_type: item
                    .entity_type
                    .unwrap_or_else(|| EntityType::Other("unspecified".into())),
                description,
            });
        }
        if entries.is_empty() {
            return Err(Error::Serialization(
                "stage 1a (seed) response contained no valid entity entries — \
                 re-run the seed prompt; if the opening section genuinely has \
                 no named entities, declare SeedStrategy::None on the pipeline \
                 instead"
                    .into(),
            ));
        }
        Ok(entries)
    }

    fn compose_phase1_with_seed(
        &self,
        chapter: &ChapterInput,
        exemplars: &[&Exemplar],
        seed: Option<&SeedEntities>,
    ) -> ChatPrompt {
        if let Some(p) = self.genre.compose_phase1(chapter, exemplars, seed) {
            return p;
        }
        let user =
            render_phase1_user_body(chapter, exemplars, /*include_exemplars=*/ true, seed);
        ChatPrompt::new(self.phase1_system(), user)
            .with_response_schema(
                "phase1_section_extraction",
                phase1_section_extraction_schema(),
            )
            .with_phase_id("phase1")
    }

    fn parse_phase1(&self, response: &str) -> Result<Phase1ChapterResult> {
        if let Some(r) = self.genre.parse_phase1(response) {
            return r;
        }
        super::ontology_parse::parse_phase1_section_extraction(
            response,
            &super::parse_policy::ParsePolicy::default(),
        )
    }

    // ── Phase 3 — delegate legacy path + atlas facet override ─

    fn compose_phase3(
        &self,
        cluster: &QuestionCluster,
        chapter_excerpts: &[&ChapterInput],
        exemplars: &[&Exemplar],
    ) -> ChatPrompt {
        self.inner
            .compose_phase3(cluster, chapter_excerpts, exemplars)
            .with_phase_id("phase3")
            .with_max_output_tokens(1024)
    }

    fn parse_phase3(&self, response: &str) -> Result<Phase3ParseResult> {
        self.inner.parse_phase3(response)
    }

    fn compose_phase3_facet(
        &self,
        cluster: &AtlasCluster,
        facet: Facet,
        excerpts: &[SketchExcerpt],
        exemplars: &[&Exemplar],
    ) -> Option<ChatPrompt> {
        // The genre names: a novel's claims for the literary genre, a
        // declared ontology's in its own terms.
        self.genre
            .compose_phase3_facet(cluster, facet, excerpts, exemplars)
    }

    fn parse_phase3_facet(&self, _facet: Facet, response: &str) -> Result<Phase3FacetParseResult> {
        let cleaned = prepare_phase_json(response, "phase 3 (atlas)")?;

        // Accept arbitrary JSON values inside `metadata` because the
        // per-facet prompts legitimately ask for arrays in some slots
        // (e.g. `participants: ["entity_a", "entity_b"]` in the
        // relation_state preamble). Flattening is centralised in
        // `phase3_metadata_value_to_string` so every facet shares the
        // same coercion rules — no facet-specific surprises.
        #[derive(serde::Deserialize)]
        struct Raw {
            label: Option<String>,
            #[serde(default)]
            metadata: Option<std::collections::HashMap<String, serde_json::Value>>,
        }
        let raw: Raw = serde_json::from_str(&cleaned)
            .map_err(|e| Error::Serialization(format!("phase 3 (atlas) JSON parse error: {e}")))?;
        let label = raw
            .label
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && !is_placeholder_literal(s))
            .ok_or_else(|| {
                Error::Serialization("phase 3 (atlas) response missing non-empty `label`".into())
            })?;
        let metadata: std::collections::HashMap<String, String> = raw
            .metadata
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(k, v)| {
                let s = phase3_metadata_value_to_string(v)?;
                let s = s.trim().to_string();
                if s.is_empty() || is_placeholder_literal(&s) {
                    None
                } else {
                    Some((k, s))
                }
            })
            .collect();
        Ok(Phase3FacetParseResult { label, metadata })
    }

    // ── Phase 5 — delegate ────────────────────────────────────

    fn compose_phase5(
        &self,
        concern: &CanonicalConcern,
        cluster: &ChunkCluster,
        cluster_chunk_texts: &[(u64, String)],
        exemplars: &[&Exemplar],
    ) -> ChatPrompt {
        self.inner
            .compose_phase5(concern, cluster, cluster_chunk_texts, exemplars)
            .with_phase_id("phase5")
            .with_max_output_tokens(1024)
    }

    fn parse_phase5(&self, response: &str) -> Result<Phase5ParseResult> {
        self.inner.parse_phase5(response)
    }

    // ── Phase 6 — delegate ────────────────────────────────────

    fn compose_phase6(
        &self,
        pos_a: &Position,
        pos_b: &Position,
        exemplars: &[&Exemplar],
    ) -> ChatPrompt {
        self.inner
            .compose_phase6(pos_a, pos_b, exemplars)
            .with_phase_id("phase6")
            .with_max_output_tokens(512)
    }

    fn parse_phase6(&self, response: &str) -> Result<Option<Phase6ParseResult>> {
        self.inner.parse_phase6(response)
    }

    // ── Phase 7 — delegate ────────────────────────────────────

    fn compose_phase7(
        &self,
        concerns: &[CanonicalConcern],
        positions: &[Position],
        chapter_titles: &[String],
        exemplars: &[&Exemplar],
    ) -> ChatPrompt {
        self.inner
            .compose_phase7(concerns, positions, chapter_titles, exemplars)
            .with_phase_id("phase7")
    }

    fn parse_phase7(&self, response: &str) -> Result<Vec<Phase7ParseItem>> {
        self.inner.parse_phase7(response)
    }

    // ── Clustering tuning — delegate ──────────────────────────

    fn question_clustering_config(&self) -> ClusteringConfig {
        self.inner.question_clustering_config()
    }

    fn chunk_clustering_config(&self) -> ClusteringConfig {
        self.inner.chunk_clustering_config()
    }

    // ── Phase 8 (Configuration) — opt in ──────────────────────

    /// Phase 8 runs exactly when the genre gives its prompt.
    fn runs_configuration_phase(&self) -> bool {
        self.genre.phase8_system().is_some()
    }

    fn default_claim_scope(&self) -> crate::enrichment::pipeline::atlas::ClaimScope {
        self.genre.default_claim_scope()
    }

    fn phase1_atom_kinds(&self) -> std::collections::BTreeSet<crate::enrichment::atlas::AtomType> {
        self.genre.phase1_atom_kinds()
    }

    fn compose_phase8_configuration(
        &self,
        atlas_summary: &crate::enrichment::atlas::analysis::AtlasSummary,
        _exemplars: &[&Exemplar],
    ) -> Option<ChatPrompt> {
        let system = self.genre.phase8_system()?;
        let mut user = String::new();
        user.push_str("Atlas synopsis — structural view of the resolved atoms.\n");
        user.push_str("Use this to identify 0–3 configurations per the system prompt.\n\n");
        user.push_str(&format!("Sections: {}\n\n", atlas_summary.section_count));

        if !atlas_summary.entities.is_empty() {
            user.push_str("## Entities (by salience)\n\n");
            for e in &atlas_summary.entities {
                user.push_str(&format!(
                    "- `{}` **{}** (salience {:.2}) — {}\n",
                    e.id, e.canonical_name, e.salience, e.description
                ));
            }
            user.push('\n');
        }

        if !atlas_summary.relations.is_empty() {
            user.push_str("## Relations\n\n");
            for r in &atlas_summary.relations {
                user.push_str(&format!(
                    "- `{}` **{}** — between {}\n",
                    r.id,
                    r.label,
                    r.participants.join(" × ")
                ));
            }
            user.push('\n');
        }

        if !atlas_summary.trajectories.is_empty() {
            user.push_str("## Character trajectories (state chains in section order)\n\n");
            for t in &atlas_summary.trajectories {
                user.push_str(&format!(
                    "- `{}` **{}** — {}\n",
                    t.entity_id,
                    t.canonical_name,
                    t.state_labels.join(" → ")
                ));
            }
            user.push('\n');
        }

        if !atlas_summary.top_claims.is_empty() {
            user.push_str("## Top claims (by confidence)\n\n");
            for c in &atlas_summary.top_claims {
                let attrib = c
                    .attributed_to
                    .as_deref()
                    .map(|a| format!(" [attributed to **{a}**]"))
                    .unwrap_or_default();
                user.push_str(&format!(
                    "- `{}` ({}){} — {}\n",
                    c.id, c.discourse_act, attrib, c.content
                ));
            }
            user.push('\n');
        }

        if !atlas_summary.open_questions.is_empty() {
            user.push_str("## Open questions (unresolved by any claim)\n\n");
            for q in &atlas_summary.open_questions {
                user.push_str(&format!("- `{}` — {}\n", q.id, q.content));
            }
            user.push('\n');
        }

        if !atlas_summary.key_events.is_empty() {
            user.push_str("## Key events\n\n");
            for ev in &atlas_summary.key_events {
                user.push_str(&format!(
                    "- `{}` — {} (participants: {})\n",
                    ev.id,
                    ev.description,
                    ev.participants.join(", ")
                ));
            }
            user.push('\n');
        }

        user.push_str("\nReturn 0–3 configurations as strict JSON per the system prompt.");

        Some(ChatPrompt::new(system, user).with_phase_id("phase8_configuration"))
    }

    fn parse_phase8_configuration(
        &self,
        response: &str,
    ) -> Result<Vec<crate::enrichment::atlas::analysis::Phase8ParseItem>> {
        parse_phase8_configuration_tolerant(response)
    }

    // ── Phase 6 atlas Tension classifier ─────────────────────────

    /// The classifier runs exactly when the genre gives one.
    fn runs_phase6_atlas_classifier(&self) -> bool {
        self.genre.phase6_classifier().is_some()
    }

    fn tension_strategy(&self) -> crate::enrichment::atlas::analysis::TensionStrategy {
        self.genre.tension_strategy()
    }

    fn derive_tension_strategy(
        &self,
        shape: &crate::enrichment::atlas::analysis::CorpusShape,
    ) -> crate::enrichment::atlas::analysis::TensionStrategy {
        self.genre.derive_tension_strategy(shape)
    }

    fn compose_phase6_atlas_classifier(
        &self,
        content: &crate::enrichment::atlas::analysis::CandidateContent,
    ) -> Option<ChatPrompt> {
        // The genre judges: narrative tension between characters for the
        // literary genre, a rule-set's or a declaration's conflicts for a
        // custom ontology.
        Some(self.genre.phase6_classifier()?.compose(content))
    }
}
