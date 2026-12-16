// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai upstream/ingest/crates/corpus-engine/src/enrichment/pipeline/pipelines/configurable_atlas.rs@4b029d3d0
//! Recipe-driven custom atlas — author a domain ontology, feed it to chat.
//!
//! The headline "build the ontology for your specific domain" capability. A
//! domain expert (with the recipe-author agent) describes — in the domain's own
//! language — what entities / relations / events / claims matter
//! (`[enrichment.ontology] guidance = "…"`). That guidance is appended to a
//! NEUTRAL Phase-1 atlas extraction prompt and run through the SAME universal
//! 7-phase atlas machinery as the prebuilt genre pipelines, writing the same
//! `atoms.json` that `runtime/evidence_loop.rs` feeds to chat.
//!
//! ## Realization (why there is no separate `Pipeline` impl here)
//!
//! The atlas pipeline already reads its Phase-1 system prompt through
//! `self.phase1_system()` (see `AtlasPipeline::compose_phase1`). The
//! mechanics of Phases 3–7 are genre-agnostic (they cluster / name / find
//! tensions over whatever atoms Phase 1 produced), but their PROMPTS are not:
//! the literary ones name "a cluster of claims extracted from a novel" and the
//! custom classifier was written for a rule book. A declared ontology composes
//! its naming and its conflict classifier from its own declaration (the
//! `AtlasGenre` hooks below), and one that declares nothing keeps the old
//! prompts (I1). So a custom atlas is the SAME pipeline with its own prompts
//! where a prompt carries a frame — NOT a parallel re-implementation. Rather than
//! duplicate ~26 trait-method delegations (which would silently diverge the day
//! the atlas pipeline gains a new phase), [`AtlasPipeline`] carries an
//! optional [`CustomOntology`]: when present it reports `id() = "custom_atlas"`
//! and swaps the Phase-1 prompt / vocabulary, leaving every downstream phase
//! identical. This module owns the custom-specific data (spec, neutral prompt,
//! assembly) and the genre's answers; `atlas_pipeline.rs` owns the genre field
//! and asks it at each step.
//!
//! [`AtlasPipeline`]: super::atlas_pipeline::AtlasPipeline

use super::super::atlas::SeedEntities;
use super::super::exemplar_bank::Exemplar;
use super::super::types::{ChapterInput, ChatPrompt, Phase1ChapterResult, Vocabulary};
use super::literary_atlas::render_phase1_user_body;
use super::ontology_parse::parse_phase1_section_extraction;
use super::ontology_prompt::{render_declared_types, render_phase6_extras};
use super::ontology_schema::{phase1_schema_for, report_added_prompt_size};
use super::parse_policy::ParsePolicy;
use crate::enrichment::ontology::OntologyPolicies;
use crate::recipe::OntologyVocabulary;
use serde::{Deserialize, Serialize};

/// Pipeline id a recipe-customized atlas pipeline reports from `id()`. Ends in
/// `_atlas` so it passes the build's atlas gate, and is accepted by
/// `enrich init` validation + the desktop bridge allowlist.
pub const PIPELINE_ID: &str = "custom_atlas";

/// Neutral (genre-agnostic) Phase-1 atlas extraction prompt. Unlike the literary
/// base — which frames everything as "reading a literary work" with narrator
/// rules and novel examples — this carries only the universal atom-extraction
/// mechanics (the seven facets + schema + anchoring) and explicitly invites
/// domain-specific `entity_type` labels. The recipe's domain guidance is
/// appended under a "Domain focus" heading by [`CustomOntology::build`].
const NEUTRAL_PHASE1_SYSTEM: &str = include_str!("configurable_atlas_prompts/phase1_system.md");

/// Plain, serializable custom-atlas ontology. Materialized from a recipe's
/// `[enrichment.ontology]` block by `Recipe::custom_atlas_spec` in
/// `enrich init` and persisted into the enrich `config.json`
/// (`EnrichConfig.ontology`), then mapped to a live pipeline via
/// [`super::atlas_pipeline::AtlasPipeline::with_custom_ontology`].
///
/// Two generations coexist in `config.json`. A spec written before ontology
/// v1 carries `guidance` + `vocabulary` only; one written since also carries
/// `ontology_version` and `policies`. [`Self::policies`] is the one accessor:
/// it returns the recorded policies or synthesizes version-0 policies from
/// the prose, so every reader sees one shape (§10.6).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct CustomAtlasSpec {
    /// Human-facing domain label (e.g. `"medieval-numismatics"`). Used for the
    /// pipeline's `name()`; cosmetic.
    #[serde(default)]
    pub name: String,
    /// Domain-language extraction guidance, mirrored from
    /// `policies.prose.guidance` so a reader that predates `policies` still
    /// composes the same Phase-1 prompt.
    #[serde(default)]
    pub guidance: String,
    /// Legacy mirror of `policies.prose.terms`; omitted terms use generic
    /// defaults. Same type as the recipe's `OntologyVocabulary`.
    #[serde(default)]
    pub vocabulary: Option<CustomVocabulary>,
    /// The `[enrichment.ontology] version` the policies were parsed under.
    /// Recorded so a viewer can say which language produced an atlas.
    #[serde(default)]
    pub ontology_version: u32,
    /// The parsed policies — what the pipeline reads. `None` on a spec
    /// written before ontology v1; see [`Self::policies`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub policies: Option<OntologyPolicies>,
    /// What the corpus is, in its recipe's own words (`[corpus] description`),
    /// shown as "The corpus" to the prompts that frame it for a namer or a
    /// judge. Not `guidance`, which instructs the reader. Empty on a spec
    /// written before it was recorded, and when the recipe gives none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
}

/// The recipe's vocabulary type IS the spec's vocabulary type. It was a
/// field-for-field duplicate until 2026-09-01; the alias keeps every caller
/// compiling while there is one definition.
pub type CustomVocabulary = OntologyVocabulary;

impl CustomAtlasSpec {
    /// The policies this spec selects — recorded when present, otherwise
    /// version-0 policies synthesized from the prose mirror (a legacy
    /// `config.json`). One decider for "what does this corpus's ontology say".
    pub fn policies(&self) -> OntologyPolicies {
        match &self.policies {
            Some(p) => p.clone(),
            None => OntologyPolicies::from_prose(
                &self.guidance,
                self.vocabulary.clone().unwrap_or_default(),
            ),
        }
    }
}

/// The tension selector every recipe-ontology corpus uses. Named once so the
/// genre's `tension_strategy()` and `recipe validate`'s derived-facet note
/// print the same numbers. Recipe-ontology corpora (governance rule-sets,
/// policy docs) are cross-document with uniformly-worded claims: the graph
/// signals miss the real conflicts (a later decision often resolves with no
/// `attributed_to`, so entity-overlap cannot reach it) and over-pair claims
/// sharing a broad scope entity. An embedding top-K net recalls same-topic
/// pairs and lets the classifier judge conflict-vs-compatible. k/floor were
/// measured on the Maple House governance fixture: planted conflicts sit at
/// cosine 0.60–0.76, so floor 0.5 keeps them while K bounds the fan-out.
pub const CUSTOM_TENSION_STRATEGY: crate::enrichment::atlas::analysis::TensionStrategy =
    crate::enrichment::atlas::analysis::TensionStrategy::EmbeddingTopK { k: 10, floor: 0.5 };

/// Built custom-ontology overrides held on an `AtlasPipeline` running in
/// custom mode. The identity / prompt fields are `&'static str` because the
/// `Pipeline` trait returns `&'static str`; they are leaked ONCE per build
/// process in [`CustomOntology::from_policies`] — the same bounded-leak pattern
/// as `prompts::load_or_baked`. (`pub(super)` so the sibling
/// modules' tests can read them.)
#[derive(Debug)]
pub struct CustomOntology {
    pub(super) name: &'static str,
    pub(super) phase1_system: &'static str,
    /// The raw domain guidance (trimmed), kept separately from
    /// `phase1_system` (which wraps it in the neutral Phase-1 base) so
    /// downstream phases — notably the Phase-6 `tension` classifier —
    /// can compose their own ontology-driven prompts from the same
    /// author-written guidance. Empty when the recipe gave none.
    pub(super) guidance: &'static str,
    /// What the corpus is ([`CustomAtlasSpec::description`]); empty when
    /// the recipe gave none.
    pub(super) description: &'static str,
    pub(super) vocabulary: Vocabulary,
    /// The generated Phase-1 response schema, or `None` when the ontology
    /// declares no types. `None` is what makes invariant I1 structural: the
    /// three compose/parse hooks below return `None` too, the dispatcher
    /// falls through to the shared Phase 1, and an empty version-1 block
    /// therefore composes the version-0 bytes because it runs the same code.
    pub(super) phase1_schema: Option<serde_json::Value>,
    /// What the reader enforces. `ParsePolicy::default()` when nothing is
    /// declared — the same value the generic dispatch passes.
    pub(super) parse_policy: ParsePolicy,
    /// The whole declared policy set, kept so the phases downstream of
    /// Phase 1 (the Phase-6 classifier's extras and response schema, the
    /// Phase-8 opt-in, the derived selector) read the ONE carrier rather
    /// than each caching its own projection of it. `OntologyPolicies` is
    /// small, owned and `Clone`; the leaked `&'static str`s above exist
    /// only because the `Pipeline` trait returns `&'static str`.
    pub(super) policies: OntologyPolicies,
}

impl CustomOntology {
    /// Assemble from a persisted spec — the `config.json` path. Delegates to
    /// [`Self::from_policies`] through [`CustomAtlasSpec::policies`].
    pub(super) fn build(spec: &CustomAtlasSpec) -> Self {
        Self::from_policies(&spec.name, &spec.policies()).with_description(&spec.description)
    }

    /// What the corpus is, in its recipe's words ([`CustomAtlasSpec::description`]).
    pub fn with_description(mut self, description: &str) -> Self {
        self.description = Box::leak(description.trim().to_string().into_boxed_str());
        self
    }

    /// Assemble from policies: leak the display `name` and the combined
    /// Phase-1 system prompt (neutral base + "Domain focus" guidance), and
    /// select the vocabulary. **Invariant I1:** the prompt bytes are exactly
    /// `format!("{NEUTRAL}\n\n## Domain focus\n\n{guidance}")` for any
    /// non-blank guidance and exactly the neutral base otherwise — a
    /// version-1 block with no declarations composes the same bytes as
    /// version 0 (`i1_from_policies_matches_legacy_build_bytes`).
    ///
    /// When types ARE declared, the `## Declared types` block is appended and
    /// the generated schema + [`ParsePolicy`] are cached. Both hang off
    /// `policies.shape`, so an empty shape leaves this function exactly where
    /// it was before P2.
    pub fn from_policies(name: &str, policies: &OntologyPolicies) -> Self {
        let name: &'static str = Box::leak(
            if name.trim().is_empty() {
                "custom atlas (recipe-defined)".to_string()
            } else {
                format!("custom atlas — {}", name.trim())
            }
            .into_boxed_str(),
        );

        let guidance = policies.prose.guidance.trim();
        let mut combined = if guidance.is_empty() {
            NEUTRAL_PHASE1_SYSTEM.to_string()
        } else {
            format!("{NEUTRAL_PHASE1_SYSTEM}\n\n## Domain focus\n\n{guidance}")
        };
        // Empty for every undeclared ontology, so the bytes above are the
        // whole prompt and I1 holds by construction rather than by a branch
        // someone has to remember.
        let declared = render_declared_types(policies);
        if !declared.is_empty() {
            combined.push_str("\n\n");
            combined.push_str(&declared);
        }
        let (phase1_schema, parse_policy) = if policies.has_declarations() {
            let schema = phase1_schema_for(policies);
            // The budget is the general extractor's Phase-1 prompt. A
            // declaration the document reader reads never sends that prompt
            // (`declared_phase1` composes the reader's plan instead, and the
            // window reader its own), so it is not measured against it.
            // Failing input, named: spike8's sep-debates recipe, read by the
            // document reader, warned at extract and at resolve that its
            // declarations "may overflow a fast-slot input gate".
            if policies.reads_documents() {
                tracing::debug!(
                    ontology = %name,
                    "ontology schema: the document reader reads this declaration; \
                     the Phase-1 prompt budget is not measured"
                );
            } else {
                report_added_prompt_size(name, &declared, &schema);
            }
            (Some(schema), ParsePolicy::from_policies(policies))
        } else {
            (None, ParsePolicy::default())
        };
        let phase1_system: &'static str = Box::leak(combined.into_boxed_str());
        let guidance_leaked: &'static str = Box::leak(guidance.to_string().into_boxed_str());

        Self {
            name,
            phase1_system,
            guidance: guidance_leaked,
            description: "",
            vocabulary: policies.vocabulary(),
            phase1_schema,
            parse_policy,
            policies: policies.clone(),
        }
    }

    /// The Phase-1 prompt for a declared ontology, or `None` when nothing is
    /// declared. One body renderer for both variants, exactly as the generic
    /// dispatch does it — the terse retry differs only in dropping exemplars,
    /// never in the ontology it re-extracts under.
    fn declared_phase1(
        &self,
        chapter: &ChapterInput,
        exemplars: &[&Exemplar],
        seed: Option<&SeedEntities>,
        include_exemplars: bool,
        phase_id: &str,
    ) -> Option<ChatPrompt> {
        if self.policies.reads_documents() {
            return Some(super::super::document_read::compose(
                chapter,
                &self.policies,
                phase_id,
            ));
        }
        let schema = self.phase1_schema.clone()?;
        let user = render_phase1_user_body(chapter, exemplars, include_exemplars, seed);
        Some(
            ChatPrompt::new(self.phase1_system, user)
                .with_response_schema("phase1_section_extraction", schema)
                .with_phase_id(phase_id),
        )
    }
}

/// Ontology-driven Phase-6 `tension` classifier template for custom-atlas
/// (recipe-ontology) corpora. The `{tension_term}`, `{position_term}`, and
/// `{guidance}` placeholders are filled per-corpus from the recipe's
/// `CustomOntology` at compose time, so the classifier judges conflicts in
/// the domain's own terms instead of the literary frame (Macbeth/Heathcliff
/// examples are the wrong unit of analysis for rule-sets and policies). See
/// `CustomOntology::phase6_classifier`.
static CUSTOM_PHASE6_CLASSIFIER_TEMPLATE: ::std::sync::LazyLock<&'static str> =
    ::std::sync::LazyLock::new(|| {
        // The overlay key keeps its `literary_atlas/` directory although the
        // baked file moved to `configurable_atlas_prompts/`: the key is the
        // path under `$SOVEREIGN_PROMPT_DIR` (`prompts::load_or_baked`), and an
        // overlay a user already keeps there would otherwise stop loading
        // with no word said.
        crate::enrichment::pipeline::prompts::load_or_baked(
            "literary_atlas/custom_phase6_classifier_system.md",
            include_str!("configurable_atlas_prompts/custom_phase6_classifier_system.md"),
        )
    });

/// Fill the ontology-driven Phase-6 classifier template from a custom
/// atlas's recipe data: the domain `guidance`, the `tension_term`, the
/// `position_term`, and `ontology_extras` — what the DECLARED ontology adds
/// (`ontology_prompt::render_phase6_extras`), empty for every corpus that
/// declares nothing. Extracted from `CustomOntology::phase6_classifier` so the
/// "custom mode is ontology-driven, not literary" invariant is unit-testable
/// without constructing a full candidate.
fn custom_phase6_classifier_system(
    guidance: &str,
    tension_term: &str,
    position_term: &str,
    ontology_extras: &str,
) -> String {
    // `{ontology_extras}` goes in FIRST so the term placeholders inside it
    // are filled by the two replacements that follow; `{guidance}` stays
    // last so an author's prose is never re-scanned for placeholders.
    // Empty extras leave the template byte-identical, which is invariant I1
    // for this prompt (`maple_house.phase6_classifier`).
    CUSTOM_PHASE6_CLASSIFIER_TEMPLATE
        .replace("{ontology_extras}", ontology_extras)
        .replace("{tension_term}", tension_term)
        .replace("{position_term}", position_term)
        .replace("{guidance}", guidance)
}

/// Neutral user body for the ontology-driven custom-atlas Phase-6
/// classifier. Presents the two atoms plainly — no literary "shared
/// participant" framing — and asks the domain-specific question. The
/// system message (filled from the recipe ontology) carries the meaning
/// of a `{tension_term}`.
fn render_custom_phase6_classifier_user_body(
    content: &crate::enrichment::atlas::analysis::CandidateContent,
    tension_term: &str,
) -> String {
    format!(
        "# Two atoms to compare\n\n**A:** {}\n\n**B:** {}\n\nDecide whether A and B are in a genuine {} per the system message. \
         Return one JSON object. No prose, no `<think>` block, no markdown fences. Begin with `{{`.\n",
        content.source_text.trim(),
        content.target_text.trim(),
        tension_term,
    )
}

/// The ontology-driven Phase-6 classifier for a declared ontology
/// (`phase6_declared_classifier.md`), overridable like every other prompt
/// under `$SOVEREIGN_PROMPT_DIR/configurable_atlas/` (`prompts::load_or_baked`).
static PHASE6_DECLARED_TEMPLATE: std::sync::LazyLock<&'static str> =
    std::sync::LazyLock::new(|| {
        crate::enrichment::pipeline::prompts::load_or_baked(
            "configurable_atlas/phase6_declared_classifier.md",
            include_str!("configurable_atlas_prompts/phase6_declared_classifier.md"),
        )
    });

/// Fill the declared classifier: what the corpus pairs (`tension.between`,
/// each kind with its description), what it adds (`render_phase6_extras`:
/// declared non-conflicts, the deontic reading when its claims are rules,
/// the relation field), then the terms. Not the recipe's `guidance`: that
/// is the reader's extraction guidance (`ProsePolicy::guidance`), and a
/// judge given it is told how to quote (court-graph FINDINGS §23). Conflict is defined
/// generally: two statements that answer one question about one thing
/// differently. Failing input, named: court-graph-all (2026-11-11), whose
/// holdings and dissents were judged under a rule book's frame ("bind the
/// same actor", "a rule about guests does not conflict with one about
/// members").
pub(super) fn declared_phase6_classifier_system(
    policies: &OntologyPolicies,
    description: &str,
    tension_term: &str,
    position_term: &str,
) -> String {
    let between = &policies.derivation.tension.between;
    let mut pairs = String::new();
    if !between.is_empty() {
        pairs.push_str(
            "\n\n## What it pairs\n\nThe corpus looks for a {tension_term} between \
             statements of these kinds:\n",
        );
        for kind in between {
            let description = policies
                .shape
                .types
                .iter()
                .find(|t| &t.name == kind)
                .map(|t| t.description.trim())
                .filter(|d| !d.is_empty())
                .map(|d| format!(": {d}"))
                .unwrap_or_default();
            pairs.push_str(&format!("\n- `{kind}`{description}"));
        }
    }
    PHASE6_DECLARED_TEMPLATE
        .replace("{ontology_extras}", &render_phase6_extras(policies))
        .replace("{pairs}", &pairs)
        .replace("{tension_term}", tension_term)
        .replace("{position_term}", position_term)
        .replace("{corpus}", &corpus_section(description))
}

/// "The corpus", from the recipe's description of it, filled last so its prose
/// is never re-scanned for a placeholder; nothing when it gives none.
fn corpus_section(description: &str) -> String {
    let d = description.trim();
    if d.is_empty() {
        String::new()
    } else {
        format!("\n\n## The corpus\n\n{d}")
    }
}

/// The ontology-driven Phase-3 naming prompt (`phase3_naming.md`),
/// overridable as the classifier is.
static PHASE3_NAMING_TEMPLATE: std::sync::LazyLock<&'static str> = std::sync::LazyLock::new(|| {
    crate::enrichment::pipeline::prompts::load_or_baked(
        "configurable_atlas/phase3_naming.md",
        include_str!("configurable_atlas_prompts/phase3_naming.md"),
    )
});

/// Fill the naming template: what the members are (by facet), and each
/// declared type with its kind, what a statement kind is about, and its
/// description. Not the recipe's `guidance`, the reader's extraction
/// guidance (`ProsePolicy::guidance`): a namer given it is told how to
/// quote (court-graph FINDINGS §23).
pub(super) fn phase3_naming_system(
    policies: &OntologyPolicies,
    description: &str,
    facet: super::super::types::Facet,
) -> String {
    use super::super::types::Facet;
    let members = match facet {
        Facet::Claim => "statements",
        Facet::Question => "questions",
        Facet::Event => "events",
        Facet::EntityState => "states of one thing",
        Facet::RelationState => "states of one relation",
    };
    let mut declared = String::new();
    for t in &policies.shape.types {
        let kind = format!("{:?}", t.kind).to_lowercase();
        let about = t
            .subject
            .as_deref()
            .map(|s| format!(", about a `{s}`"))
            .or_else(|| {
                t.from
                    .as_deref()
                    .zip(t.to.as_deref())
                    .map(|(f, to)| format!(", from a `{f}` to a `{to}`"))
            })
            .unwrap_or_default();
        let description = t.description.trim();
        declared.push_str(&format!(
            "- `{}` ({kind}{about}){}\n",
            t.name,
            if description.is_empty() {
                String::new()
            } else {
                format!(": {description}")
            }
        ));
    }
    PHASE3_NAMING_TEMPLATE
        .replace("{facet}", members)
        .replace("{declared}", declared.trim_end())
        .replace("{corpus}", &corpus_section(description))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipe::Recipe;

    #[test]
    fn custom_phase6_classifier_is_ontology_driven_not_literary() {
        let s = custom_phase6_classifier_system(
            "Rules about overnight guests, quiet hours, and chores.",
            "conflict",
            "rule",
            "",
        );
        // The domain's own term + guidance are present…
        assert!(s.contains("conflict"), "tension_term not filled");
        assert!(
            s.contains("Rules about overnight guests"),
            "guidance not injected"
        );
        // …no unfilled placeholders…
        assert!(!s.contains("{tension_term}"), "unfilled tension_term");
        assert!(!s.contains("{guidance}"), "unfilled guidance");
        assert!(!s.contains("{ontology_extras}"), "unfilled ontology_extras");
        // …and it is NOT the literary frame.
        assert!(!s.contains("Macbeth"), "leaked the literary classifier");
        // The literary classifier system, by contrast, IS character-framed —
        // proving the two paths are genuinely different prompts.
        assert!(super::super::genre::PHASE6_CLASSIFIER_SYSTEM.contains("Macbeth"));
    }

    /// The maple-house recipe from the recipes data crate — the governance
    /// fixture whose Phase-1 bytes I1 pins.
    fn maple_house() -> &'static str {
        crate::recipe_source::bundled::uncataloged_toml("maple-house").expect("maple-house bundled")
    }

    fn spec(name: &str, guidance: &str, vocabulary: Option<CustomVocabulary>) -> CustomAtlasSpec {
        CustomAtlasSpec {
            name: name.into(),
            guidance: guidance.into(),
            vocabulary,
            ..Default::default()
        }
    }

    #[test]
    fn build_appends_guidance_to_neutral_base_not_literary() {
        let ont = CustomOntology::build(&spec(
            "medieval-numismatics",
            "Extract coins (mint, ruler, denomination) and hoards.",
            None,
        ));
        // Carries the universal mechanics from the neutral base…
        assert!(ont.phase1_system.contains("seven facets"));
        // …plus the domain focus…
        assert!(ont.phase1_system.contains("## Domain focus"));
        assert!(ont.phase1_system.contains("Extract coins"));
        // …and NOT the literary framing.
        assert!(
            !ont.phase1_system.contains("literary work"),
            "custom atlas must not inherit the literary base prompt"
        );
        assert!(ont.name.contains("medieval-numismatics"));
    }

    #[test]
    fn vocabulary_overrides_apply_and_blanks_default() {
        let ont = CustomOntology::build(&spec(
            "",
            "x",
            Some(CustomVocabulary {
                concern_term: Some("research question".into()),
                position_term: Some("   ".into()), // blank → default
                ..Default::default()
            }),
        ));
        assert_eq!(ont.vocabulary.canonical_concern_term, "research question");
        assert_eq!(ont.vocabulary.position_term, "position"); // blank fell back
        assert_eq!(ont.vocabulary.evidence_term, "passage"); // omitted fell back
        assert_eq!(ont.name, "custom atlas (recipe-defined)"); // blank name default
    }

    #[test]
    fn empty_guidance_yields_plain_neutral_base() {
        let ont = CustomOntology::build(&spec("d", "   ", None));
        assert!(!ont.phase1_system.contains("## Domain focus"));
        assert!(ont.phase1_system.contains("seven facets"));
    }

    /// I1. Three specs for the same maple-house ontology — a legacy
    /// `config.json` (prose only, no `policies`), the version-0 recipe, and the
    /// same recipe migrated to `version = 1` with nothing else changed — must
    /// compose byte-identical Phase-1 prompts and select the same vocabulary,
    /// and those bytes must be exactly the documented `## Domain focus`
    /// format. Until P2's snapshot module lands this is the pin.
    #[test]
    fn i1_from_policies_matches_legacy_build_bytes() {
        let v0_recipe = Recipe::from_toml(maple_house()).expect("maple-house parses");
        let v0 = v0_recipe
            .custom_atlas_spec()
            .expect("maple-house is a custom ontology");
        assert_eq!(v0.ontology_version, 0);
        assert!(v0.policies.is_some());

        let legacy = CustomAtlasSpec {
            policies: None,
            ontology_version: 0,
            ..v0.clone()
        };

        let migrated = Recipe::migrate_ontology_version(maple_house(), 1)
            .expect("migration yields a loadable recipe")
            .expect("maple-house is version 0, so there is a change");
        let v1 = Recipe::from_toml(&migrated)
            .expect("migrated maple-house parses")
            .custom_atlas_spec()
            .expect("still a custom ontology");
        assert_eq!(v1.ontology_version, 1);

        let a = CustomOntology::build(&legacy);
        let b = CustomOntology::build(&v0);
        let c = CustomOntology::build(&v1);
        assert_eq!(
            a.phase1_system, b.phase1_system,
            "legacy config.json vs v0 recipe"
        );
        assert_eq!(
            b.phase1_system, c.phase1_system,
            "v0 recipe vs version = 1 migration"
        );
        assert_eq!(
            a.phase1_system,
            format!(
                "{NEUTRAL_PHASE1_SYSTEM}\n\n## Domain focus\n\n{}",
                v0.guidance.trim()
            ),
            "the Domain focus bytes are the contract"
        );
        assert_eq!(a.guidance, c.guidance);
        for ont in [&a, &b, &c] {
            assert_eq!(ont.vocabulary.position_term, "rule");
            assert_eq!(ont.vocabulary.tension_term, "conflict");
            assert_eq!(ont.vocabulary.canonical_concern_term, "house question");
            assert_eq!(ont.vocabulary.evidence_term, "passage");
            assert_eq!(ont.vocabulary.absence_term, "gap");
        }
    }

    use crate::recipe_templates::numismatics_policies as numismatics;

    fn chapter() -> ChapterInput {
        ChapterInput {
            chapter_id: "sec_0001".into(),
            title: "Series R".into(),
            approx_tokens: 12,
            text: "A Series R sceatta of 1.29 g, struck at Hamwic.".into(),
            metadata: Default::default(),
            source_documents: Vec::new(),
        }
    }

    /// I1, as control flow. An ontology that declares nothing returns `None`
    /// from all three hooks, so the dispatcher composes and parses today's
    /// Phase 1 — there is no second code path that could drift.
    #[test]
    fn undeclared_compose_and_parse_fall_through() {
        use super::super::genre::AtlasGenre;
        let ont = CustomOntology::from_policies(
            "maple",
            &OntologyPolicies::from_prose("Rules of a house.", Default::default()),
        );
        assert!(ont.phase1_schema.is_none());
        assert!(ont.parse_policy.is_empty());
        assert!(ont.compose_phase1(&chapter(), &[], None).is_none());
        assert!(ont.compose_phase1_terse(&chapter()).is_none());
        assert!(ont.parse_phase1("{}").is_none());
        // …and the prompt bytes are still exactly the documented format.
        assert!(!ont.phase1_system.contains("## Declared types"));
    }

    /// A declared ontology composes its own prompt + schema, and both
    /// variants send the same ontology — the terse retry differs only in
    /// dropping exemplars.
    #[test]
    fn declared_ontology_composes_its_own_prompt_and_schema() {
        use super::super::genre::AtlasGenre;
        let ont = CustomOntology::from_policies("numismatics", &numismatics());
        assert!(ont.phase1_system.contains("## Domain focus"));
        assert!(ont.phase1_system.contains("## Declared types"));
        assert!(ont.phase1_system.contains("**coin**"));

        let full = ont
            .compose_phase1(&chapter(), &[], None)
            .expect("declared ontology composes Phase 1");
        let terse = ont
            .compose_phase1_terse(&chapter())
            .expect("declared ontology composes the terse retry");
        assert_eq!(full.system, terse.system, "same ontology on the retry");
        assert_eq!(full.response_schema, terse.response_schema);
        assert_eq!(full.phase_id.as_deref(), Some("phase1"));
        assert_eq!(terse.phase_id.as_deref(), Some("phase1_terse"));
        let schema = full
            .response_schema
            .expect("a generated schema is attached");
        let enum_values = schema["$defs"]["entity_sketch"]["properties"]["entity_type"]["enum"]
            .as_array()
            .expect("entity_type is an enum");
        assert!(enum_values.contains(&serde_json::Value::String("coin".into())));
        assert!(
            ont.parse_phase1("{}").is_some(),
            "and it reads its own output"
        );
    }

    /// Today's defaults, pinned: the five generic terms, the neutral prompt
    /// when nothing is declared, and the measured tension selector.
    #[test]
    fn defaults_reproduce_today() {
        use super::super::genre::AtlasGenre;
        let ont = CustomOntology::from_policies("d", &OntologyPolicies::default());
        assert_eq!(ont.phase1_system, NEUTRAL_PHASE1_SYSTEM);
        assert_eq!(ont.vocabulary.canonical_concern_term, "concern");
        assert_eq!(ont.vocabulary.position_term, "position");
        assert_eq!(ont.vocabulary.tension_term, "tension");
        assert_eq!(ont.vocabulary.absence_term, "gap");
        assert_eq!(ont.vocabulary.evidence_term, "passage");
        assert!(matches!(
            ont.tension_strategy(),
            crate::enrichment::atlas::analysis::TensionStrategy::EmbeddingTopK { k: 10, floor }
                if (floor - 0.5).abs() < f32::EPSILON
        ));
        let p = OntologyPolicies::default();
        assert!(p.derivation.configurations);
        assert!(!p.derivation.arguments);
        assert!(p.is_empty());
    }

    /// P4 item 7: Phase 8 is a genre opt-in, and the opt-in is asymmetric.
    /// A corpus that declares nothing keeps today's `true` (invariant I1);
    /// a corpus that declares its OWN types gets Phase 8 only if its author
    /// asked, because the Phase-8 prompt is written in the literary frame.
    #[test]
    fn phase8_is_off_for_a_declared_corpus_that_did_not_ask() {
        use super::super::genre::AtlasGenre;

        let undeclared = CustomOntology::from_policies("d", &OntologyPolicies::default());
        assert!(
            undeclared.phase8_system().is_some(),
            "no declaration, today's behaviour"
        );

        // The shipped numismatics template declares types and no
        // `derive.configurations`.
        let declared = numismatics();
        assert!(declared.has_declarations());
        assert!(
            !declared.derivation.configurations,
            "a declared corpus does not get the literary rollups by default"
        );
        assert!(CustomOntology::from_policies("n", &declared)
            .phase8_system()
            .is_none());

        // …and an author who asks for them gets them.
        let mut asked = declared.clone();
        asked.derivation.configurations = true;
        assert!(CustomOntology::from_policies("n", &asked)
            .phase8_system()
            .is_some());
    }

    /// P4 item 5: the selector is derived, but an UNDECLARED corpus never
    /// reaches the derivation — it keeps the measured constant whatever
    /// shape it happens to have. That is what protects the v0 maple-house
    /// detector from a change meant for declared corpora.
    #[test]
    fn undeclared_ontology_keeps_the_measured_selector_whatever_the_shape() {
        use super::super::genre::AtlasGenre;
        use crate::enrichment::atlas::analysis::CorpusShape;

        let ont = CustomOntology::from_policies("d", &OntologyPolicies::default());
        // The shape that WOULD select Graph for a declared corpus.
        let one_dense_unit = CorpusShape {
            claims: 9,
            doc_count: 1,
            attributed_ratio: 0.9,
        };
        assert_eq!(
            ont.derive_tension_strategy(&one_dense_unit),
            CUSTOM_TENSION_STRATEGY
        );
    }

    /// A declared corpus DOES reach the derivation, and a cross-document
    /// one still lands on the measured constant.
    #[test]
    fn declared_ontology_derives_and_still_lands_on_the_measured_selector() {
        use super::super::genre::AtlasGenre;
        use crate::enrichment::atlas::analysis::CorpusShape;

        let ont = CustomOntology::from_policies("n", &numismatics());
        let catalogue = CorpusShape {
            claims: 7,
            doc_count: 7,
            attributed_ratio: 1.0,
        };
        assert_eq!(
            ont.derive_tension_strategy(&catalogue),
            CUSTOM_TENSION_STRATEGY,
            "cross-document material keeps the embedding net"
        );
    }

    /// P4 items 2 + 3, at the compose seam: a DECLARED corpus's Phase-6
    /// classifier carries the extras and the schema that admits
    /// `relation`; an undeclared one carries neither. The undeclared half
    /// is also pinned byte-for-byte by `maple_house.phase6_classifier`.
    #[test]
    fn phase6_classifier_gains_extras_and_the_relation_schema_only_when_declared() {
        use super::super::genre::AtlasGenre;
        use crate::enrichment::atlas::analysis::{CandidateContent, TensionSide};
        use crate::enrichment::atlas::atoms::AtomId;

        let content = CandidateContent {
            candidate_id: "cand-0001".into(),
            source_atom: AtomId::from_raw("claim-0001"),
            source_kind: TensionSide::Claim,
            source_text: "A".into(),
            target_atom: AtomId::from_raw("claim-0002"),
            target_kind: TensionSide::Claim,
            target_text: "B".into(),
            shared_entity_name: None,
            shared_entity_id: None,
            evidence: Vec::new(),
        };

        let undeclared = CustomOntology::from_policies("d", &OntologyPolicies::default())
            .phase6_classifier()
            .map(|c| c.compose(&content))
            .expect("custom atlas composes its own Phase 6 classifier");
        assert!(
            !undeclared.system.contains("## Relation"),
            "no declaration, no extras"
        );
        let schema = undeclared
            .response_schema
            .as_ref()
            .expect("the classifier is schema-constrained");
        assert!(
            schema["properties"].get("relation").is_none(),
            "no declaration, no relation field"
        );

        let declared = CustomOntology::from_policies("n", &numismatics())
            .phase6_classifier()
            .map(|c| c.compose(&content))
            .expect("composes");
        assert!(declared.system.contains("## Relation"));
        assert!(
            !declared.system.contains("{tension_term}"),
            "the extras' placeholders are filled"
        );
        assert!(
            declared.response_schema.as_ref().expect("schema")["properties"]
                .get("relation")
                .is_some()
        );
    }

    /// A legacy `config.json` has no `policies`; the accessor synthesizes
    /// version-0 policies from the prose mirror, and a spec that carries
    /// policies round-trips them through JSON unchanged.
    #[test]
    fn custom_atlas_spec_legacy_json_synthesizes_policies() {
        let legacy_json = r#"{"name":"maple","guidance":"Rules of a house.","vocabulary":{"position_term":"rule"}}"#;
        let legacy: CustomAtlasSpec = serde_json::from_str(legacy_json).expect("legacy loads");
        assert!(legacy.policies.is_none());
        assert_eq!(legacy.ontology_version, 0);
        let p = legacy.policies();
        assert_eq!(p.prose.guidance, "Rules of a house.");
        assert_eq!(p.prose.terms.position_term.as_deref(), Some("rule"));
        assert!(!p.has_declarations());

        let with = CustomAtlasSpec {
            policies: Some(p.clone()),
            ontology_version: 1,
            ..legacy.clone()
        };
        let json = serde_json::to_string(&with).expect("serializes");
        let back: CustomAtlasSpec = serde_json::from_str(&json).expect("round-trips");
        assert_eq!(back, with);
        assert_eq!(back.policies(), p);
    }

    /// A declared ontology names its clusters in its own terms: the prompt
    /// carries its declared types and descriptions, not the reader's guidance,
    /// asks for the shared proposition, and is schema-constrained; nothing of
    /// the literary prompt ("from a novel", "position family") reaches it. One
    /// that declares nothing keeps the literary prompt (I1), which its impl
    /// asks `LiteraryGenre` for by name.
    #[test]
    fn a_declared_ontology_names_clusters_in_its_own_terms() {
        use super::super::genre::AtlasGenre;
        use crate::enrichment::pipeline::types::{AtlasCluster, Facet, SketchExcerpt};
        let cluster = AtlasCluster {
            id: "claim_cl_0001".into(),
            facet: Facet::Claim,
            refs: vec![],
        };
        let excerpts = vec![SketchExcerpt {
            section_id: "sec_0001".into(),
            content: "[assert/attributed] The hoard was buried after 690.".into(),
            anchor: String::new(),
        }];
        let ont = CustomOntology::from_policies("numismatics", &numismatics());
        let p = ont
            .compose_phase3_facet(&cluster, Facet::Claim, &excerpts, &[])
            .expect("a declared ontology names its own clusters");
        assert!(p.system.contains("cluster of statements"), "{}", p.system);
        assert!(p.system.contains("- `coin` (entity"), "{}", p.system);
        for literary in ["novel", "position family", "Zosima", "narrator"] {
            assert!(
                !p.system.contains(literary),
                "{literary:?} in:\n{}",
                p.system
            );
        }
        assert!(!p.system.contains('{') || !p.system.contains("{declared}"));
        assert_eq!(p.response_schema_name.as_deref(), Some("phase3_label"));
        assert_eq!(p.phase_id.as_deref(), Some("phase3_facet"));
        assert!(p.user.contains("The hoard was buried after 690."));
        let guidance = numismatics().prose.guidance;
        let first = guidance.lines().next().unwrap_or_default().trim();
        assert!(
            !first.is_empty() && !p.system.contains(first),
            "the reader's guidance is not the namer's:\n{}",
            p.system
        );
        assert!(
            !p.system.contains("## The corpus"),
            "no description, no section"
        );
        let described = CustomOntology::from_policies("numismatics", &numismatics())
            .with_description("Coin catalogues and hoard reports.")
            .compose_phase3_facet(&cluster, Facet::Claim, &excerpts, &[])
            .unwrap();
        assert!(
            described
                .system
                .contains("## The corpus\n\nCoin catalogues and hoard reports.\n\n## What the corpus declares"),
            "{}",
            described.system
        );

        let undeclared = CustomOntology::from_policies("d", &OntologyPolicies::default())
            .compose_phase3_facet(&cluster, Facet::Claim, &excerpts, &[])
            .expect("an undeclared ontology names too");
        assert_eq!(
            undeclared,
            super::super::genre::LiteraryGenre
                .compose_phase3_facet(&cluster, Facet::Claim, &excerpts, &[])
                .expect("the literary genre names"),
            "I1: the literary naming, byte for byte"
        );

        // Through the pipeline the build runs: a declared spec's naming is the
        // genre's, an undeclared spec's the literary prompt.
        use crate::enrichment::pipeline::trait_def::Pipeline;
        let declared_spec = CustomAtlasSpec {
            name: "numismatics".into(),
            ontology_version: 1,
            policies: Some(numismatics()),
            ..Default::default()
        };
        let pipeline =
            super::super::atlas_pipeline::AtlasPipeline::with_custom_ontology(&declared_spec);
        let named = pipeline
            .compose_phase3_facet(&cluster, Facet::Claim, &excerpts, &[])
            .expect("composes");
        assert_eq!(
            named.system, p.system,
            "the pipeline names under the genre's prompt"
        );
        let legacy = super::super::atlas_pipeline::AtlasPipeline::with_custom_ontology(&spec(
            "d",
            "Guidance only.",
            None,
        ));
        let named = legacy
            .compose_phase3_facet(&cluster, Facet::Claim, &excerpts, &[])
            .expect("composes");
        assert!(
            named.system.contains("position family"),
            "I1: version 0 does not move"
        );
    }

    /// A declared ontology's conflicts are judged by its declaration: what it
    /// pairs, each kind with its description, and a general test (one
    /// question the two answer differently); the rule book's frame of the
    /// undeclared template ("bind the same actor", guests and members) does
    /// not reach it, and the declared extras (relation, non-conflicts) do.
    #[test]
    fn a_declared_ontology_judges_conflict_by_its_own_declaration() {
        let mut policies = numismatics();
        let claim = policies
            .shape
            .types
            .iter()
            .find(|t| t.kind == crate::enrichment::ontology::TypeKind::Claim)
            .expect("the fixture declares a claim type")
            .name
            .clone();
        policies.derivation.tension.between = vec![claim.clone()];
        let s = declared_phase6_classifier_system(
            &policies,
            "Coin catalogues and hoard reports.",
            "conflict",
            "reading",
        );
        assert!(s.contains("## What it pairs"), "{s}");
        assert!(s.contains(&format!("- `{claim}`")), "{s}");
        assert!(s.contains("name the one question A and B answer differently"));
        assert!(s.contains("## Relation"), "the declared extras are kept");
        for frame in ["bind the same actor", "guests", "members", "guidance about"] {
            assert!(!s.contains(frame), "{frame:?} in:\n{s}");
        }
        assert!(
            !s.contains("{tension_term}") && !s.contains("{pairs}"),
            "{s}"
        );
        assert!(
            s.contains("## The corpus\n\nCoin catalogues and hoard reports."),
            "the corpus's description frames the judge: {s}"
        );

        // And it is what the genre sends.
        use super::super::genre::AtlasGenre;
        use crate::enrichment::atlas::analysis::{CandidateContent, TensionSide};
        use crate::enrichment::atlas::atoms::AtomId;
        let content = CandidateContent {
            candidate_id: "cand-0001".into(),
            source_atom: AtomId::from_raw("claim-0001"),
            source_kind: TensionSide::Claim,
            source_text: "A".into(),
            target_atom: AtomId::from_raw("claim-0002"),
            target_kind: TensionSide::Claim,
            target_text: "B".into(),
            shared_entity_name: None,
            shared_entity_id: None,
            evidence: Vec::new(),
        };
        let sent = CustomOntology::from_policies("n", &policies)
            .phase6_classifier()
            .map(|c| c.compose(&content))
            .expect("composes");
        assert!(sent.system.contains("## What it pairs"), "{}", sent.system);
        assert!(!sent.system.contains("bind the same actor"));
    }
}

#[cfg(test)]
#[path = "configurable_atlas_budget_tests.rs"]
mod budget_tests;

/// The recipe-driven genre. Every prebuilt genre and this one now reach the
/// atlas machinery through the same trait, so "custom" is not a second mode
/// with its own branch points — it is one more genre (ARCH §10.6).
impl super::genre::AtlasGenre for CustomOntology {
    fn id(&self) -> &'static str {
        PIPELINE_ID
    }

    fn name(&self) -> &'static str {
        self.name
    }

    fn phase1_system(&self) -> &'static str {
        self.phase1_system
    }

    /// The terse RETRY re-extracts under the SAME domain ontology (just a
    /// lighter body), never under the literary terse prompt — a failed chapter
    /// must not come back classified by the wrong frame.
    fn phase1_terse_system(&self) -> &'static str {
        self.phase1_system
    }

    fn vocabulary(&self) -> Option<&super::super::types::Vocabulary> {
        Some(&self.vocabulary)
    }

    /// The recipe's own policies, unchanged: an author-declared map is what
    /// the author wrote. Terms are filled by `Pipeline::declared_ontology`
    /// from `vocabulary()`, which derives from these same policies.
    fn declaration(&self) -> OntologyPolicies {
        self.policies.clone()
    }

    /// `None` when the ontology declares no types — the dispatcher then
    /// composes today's Phase 1 under this genre's system prompt, which is
    /// invariant I1 expressed as control flow.
    fn compose_phase1(
        &self,
        chapter: &ChapterInput,
        exemplars: &[&Exemplar],
        seed: Option<&SeedEntities>,
    ) -> Option<ChatPrompt> {
        self.declared_phase1(chapter, exemplars, seed, true, "phase1")
    }

    fn compose_phase1_terse(&self, chapter: &ChapterInput) -> Option<ChatPrompt> {
        self.declared_phase1(chapter, &[], None, false, "phase1_terse")
    }

    /// Overriding `compose_phase1` with a different schema obliges this
    /// (`AtlasGenre::parse_phase1` doc). The schema differs only by the
    /// declared slots, so the reader is the SAME one — parameterised by the
    /// policy those slots were generated from.
    fn parse_phase1(&self, response: &str) -> Option<crate::error::Result<Phase1ChapterResult>> {
        if self.policies.reads_documents() {
            let parsed = super::super::document_read::parse_response(response, &self.policies);
            if let Err(error) = &parsed {
                tracing::warn!(error = %error, "phase1.document_read_parse_failed");
            }
            return Some(parsed);
        }
        if self.phase1_schema.is_none() {
            return None;
        }
        Some(parse_phase1_section_extraction(
            response,
            &self.parse_policy,
        ))
    }

    /// v1: a recipe ontology skips the literary-framed 1b coverage top-up.
    fn phase1b_coverage_systems(&self) -> Option<(&'static str, &'static str)> {
        None
    }

    /// v1: skips the literary seed pass (its seed prompt is literary-specific);
    /// Phase 1 extracts directly under the ontology.
    fn seed_system(&self) -> Option<&'static str> {
        None
    }

    /// See [`CUSTOM_TENSION_STRATEGY`] for why and for the measured k/floor.
    fn tension_strategy(&self) -> crate::enrichment::atlas::analysis::TensionStrategy {
        CUSTOM_TENSION_STRATEGY
    }

    /// Judge conflicts in the domain's own terms: fill the ontology-driven
    /// template: from a declared ontology's declaration and vocabulary, or,
    /// for one that declares nothing, the recipe's guidance and vocabulary.
    /// Never the literary classifier, declared or not.
    fn phase6_classifier(&self) -> Option<super::genre::Phase6Classifier> {
        // A declared ontology is judged by its own declaration (what it pairs,
        // what it says is no conflict); the template below it was written for
        // a rule book (maple-house: "guidance", "bind the same actor", guests
        // and members), and is kept, byte for byte, for a corpus that declares
        // nothing (I1).
        let system = if self.policies.has_declarations() {
            declared_phase6_classifier_system(
                &self.policies,
                self.description,
                &self.vocabulary.tension_term,
                &self.vocabulary.position_term,
            )
        } else {
            custom_phase6_classifier_system(
                self.guidance,
                &self.vocabulary.tension_term,
                &self.vocabulary.position_term,
                &render_phase6_extras(&self.policies),
            )
        };
        // A declared corpus is asked for the `relation` field as well, and
        // gets the schema that admits it. An undeclared one is handed the
        // same schema it always was — `render_phase6_extras` is empty
        // there too, so BOTH halves of this prompt are byte-identical to
        // what version 0 sent (invariant I1,
        // `maple_house.phase6_classifier`).
        let schema = if self.policies.has_declarations() {
            crate::enrichment::atlas::analysis::phase6_classifier_response_schema_with_relation()
        } else {
            crate::enrichment::atlas::analysis::phase6_classifier_response_schema()
        };
        let tension_term = self.vocabulary.tension_term.to_string();
        Some(super::genre::Phase6Classifier {
            system,
            response_schema: schema,
            render_user: Box::new(move |content| {
                render_custom_phase6_classifier_user_body(content, &tension_term)
            }),
        })
    }

    /// Name a cluster in the corpus's own terms: the declared types, their
    /// descriptions frame it, where the literary
    /// prompt tells the model it is reading a novel's claims and asks for a
    /// "position family" (court-graph-all 2026-11-11: every cluster of Supreme
    /// Court holdings, votes and argument was named under that prompt). Only
    /// a declared ontology: one that declares nothing keeps today's prompt,
    /// which is invariant I1.
    fn compose_phase3_facet(
        &self,
        cluster: &super::super::types::AtlasCluster,
        facet: super::super::types::Facet,
        excerpts: &[super::super::types::SketchExcerpt],
        exemplars: &[&Exemplar],
    ) -> Option<super::super::types::ChatPrompt> {
        if !self.policies.has_declarations() {
            // I1: an ontology that declares nothing has always been named
            // under the literary prompts, and still is, by name.
            return super::genre::LiteraryGenre
                .compose_phase3_facet(cluster, facet, excerpts, exemplars);
        }
        Some(
            super::super::types::ChatPrompt::new(
                phase3_naming_system(&self.policies, self.description, facet),
                super::literary_atlas::render_phase3_facet_user(
                    cluster, facet, excerpts, exemplars,
                ),
            )
            .with_response_schema("phase3_label", super::literary_atlas::phase3_label_schema())
            .with_phase_id("phase3_facet")
            .with_max_output_tokens(512),
        )
    }

    /// The selector, derived from the corpus's measured shape rather than
    /// pinned to the constant. Undeclared corpora keep
    /// [`CUSTOM_TENSION_STRATEGY`] whatever their shape — that is the
    /// measured setting and invariant I1 — so only a declared ontology
    /// reaches the derivation.
    fn derive_tension_strategy(
        &self,
        shape: &crate::enrichment::atlas::analysis::CorpusShape,
    ) -> crate::enrichment::atlas::analysis::TensionStrategy {
        if !self.policies.has_declarations() {
            return CUSTOM_TENSION_STRATEGY;
        }
        crate::enrichment::atlas::analysis::derive_declared_strategy(shape, CUSTOM_TENSION_STRATEGY)
    }

    /// Phase 8 is a genre opt-in (ONTOLOGY_MIGRATION §P4). A corpus that
    /// declares types gets the interpretive-configuration rollups only when
    /// its author asked for them: the Phase-8 prompt is written in the
    /// literary frame, and running it over coins or clauses produces
    /// confident nonsense. A corpus that declares nothing keeps today's
    /// `true` — that is what version 0 does, and I1 says version 0 does not
    /// move.
    ///
    /// When it runs, the prompt is the LITERARY one (a literary work's
    /// interpretive configurations, read off the atlas synopsis), for a
    /// declared corpus as for an undeclared one: there is no Phase-8 prompt
    /// composed from a declaration yet. An author who opts in gets that frame.
    fn phase8_system(&self) -> Option<&'static str> {
        if self.policies.derivation.configurations {
            super::genre::LiteraryGenre.phase8_system()
        } else {
            None
        }
    }
}
