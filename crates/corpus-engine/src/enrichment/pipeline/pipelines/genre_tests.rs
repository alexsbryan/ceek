// SPDX-License-Identifier: AGPL-3.0-or-later
//! Where each genre's frame-carrying prompts come from, stated per genre and
//! per step, and that the pipeline sends exactly what the genre answers.
//!
//! The byte-level pins are the `*.frame_prompts.json` goldens
//! (`tests/main/ontology_prompt_snapshots.rs`); these say WHICH frame each
//! genre sends, so a genre that starts sending another genre's prompt reads
//! as a named failure rather than a moved byte.

use super::super::atlas_pipeline::AtlasPipeline;
use super::super::configurable_atlas::CustomOntology;
use super::super::conversation_atlas::ConversationGenre;
use super::super::engineering_atlas::EngineeringGenre;
use super::*;
use crate::enrichment::atlas::analysis::TensionSide;
use crate::enrichment::atlas::atoms::AtomId;
use crate::enrichment::ontology::OntologyPolicies;
use crate::enrichment::pipeline::trait_def::Pipeline;

const FACETS: [Facet; 5] = [
    Facet::Question,
    Facet::Claim,
    Facet::EntityState,
    Facet::RelationState,
    Facet::Event,
];

fn cluster(facet: Facet) -> AtlasCluster {
    AtlasCluster {
        id: format!("{}_cl_0001", facet.as_str()),
        facet,
        refs: vec![],
    }
}

fn excerpts() -> Vec<SketchExcerpt> {
    vec![SketchExcerpt {
        section_id: "sec_0001".into(),
        content: "[assert/attributed] The hoard was buried after 690.".into(),
        anchor: String::new(),
    }]
}

fn candidate() -> CandidateContent {
    CandidateContent {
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
    }
}

fn naming(genre: &dyn AtlasGenre, facet: Facet) -> ChatPrompt {
    genre
        .compose_phase3_facet(&cluster(facet), facet, &excerpts(), &[])
        .unwrap_or_else(|| panic!("{} names its {facet:?} clusters", genre.id()))
}

fn classifier(genre: &dyn AtlasGenre) -> ChatPrompt {
    genre
        .phase6_classifier()
        .map(|c| c.compose(&candidate()))
        .unwrap_or_else(|| panic!("{} classifies", genre.id()))
}

fn undeclared() -> CustomOntology {
    CustomOntology::from_policies(
        "maple",
        &OntologyPolicies::from_prose("Rules of a house.", Default::default()),
    )
}

fn declared() -> CustomOntology {
    CustomOntology::from_policies(
        "numismatics",
        &crate::recipe_templates::numismatics_policies(),
    )
}

/// The literary genre's answers are the literary prompt assets.
#[test]
fn literary_sends_the_literary_frame_at_every_step() {
    let g = LiteraryGenre;
    assert_eq!(g.phase1_terse_system(), *PHASE1_ATLAS_SYSTEM_TERSE);
    assert_eq!(
        g.phase1b_coverage_systems(),
        Some((*PHASE1B_ENTITY_COVERAGE, *PHASE1B_CONCEPT_COVERAGE))
    );
    assert_eq!(g.seed_system(), Some(*PHASE1A_SEED_SYSTEM));
    assert_eq!(g.phase8_system(), Some(*PHASE8_CONFIGURATION_SYSTEM));
    assert!(naming(&g, Facet::Claim).system.contains("position family"));
    assert_eq!(naming(&g, Facet::Event).system, *PHASE3_EVENT_NAMING);
    assert_eq!(classifier(&g).system, *PHASE6_CLASSIFIER_SYSTEM);
}

/// Conversation keeps every literary frame after Phase 1 — the terse retry,
/// 1b, the seed, Phase 8, the naming and the classifier — byte for byte.
#[test]
fn conversation_states_the_literary_frame_at_every_step() {
    let (g, lit) = (ConversationGenre, LiteraryGenre);
    assert_ne!(g.phase1_system(), lit.phase1_system(), "its own Phase 1");
    assert_eq!(g.phase1_terse_system(), lit.phase1_terse_system());
    assert_eq!(g.phase1b_coverage_systems(), lit.phase1b_coverage_systems());
    assert_eq!(g.seed_system(), lit.seed_system());
    assert_eq!(g.phase8_system(), lit.phase8_system());
    for facet in FACETS {
        assert_eq!(naming(&g, facet), naming(&lit, facet), "{facet:?}");
    }
    assert_eq!(classifier(&g), classifier(&lit));
}

/// Engineering runs no seed, no 1b and no Phase 8, retries under its own
/// Phase-1 prompt, and keeps the literary naming and classifier byte for
/// byte.
#[test]
fn engineering_states_its_steps_and_the_literary_naming_it_keeps() {
    let (g, lit) = (EngineeringGenre, LiteraryGenre);
    assert_eq!(g.phase1_terse_system(), g.phase1_system());
    assert_eq!(g.phase1b_coverage_systems(), None);
    assert_eq!(g.seed_system(), None);
    assert_eq!(g.phase8_system(), None);
    for facet in FACETS {
        assert_eq!(naming(&g, facet), naming(&lit, facet), "{facet:?}");
    }
    assert_eq!(classifier(&g), classifier(&lit));
}

/// A custom ontology that declares nothing: its own ontology on the retry,
/// no seed and no 1b, the rule-book classifier (never the literary one), and
/// the literary naming and Phase 8 (I1).
#[test]
fn undeclared_custom_ontology_keeps_its_version_0_frames() {
    let (g, lit) = (undeclared(), LiteraryGenre);
    assert_eq!(g.phase1_terse_system(), g.phase1_system());
    assert!(!g.phase1_terse_system().contains("literary work"));
    assert_eq!(g.phase1b_coverage_systems(), None);
    assert_eq!(g.seed_system(), None);
    assert_eq!(
        g.phase8_system(),
        lit.phase8_system(),
        "opted in by default"
    );
    for facet in FACETS {
        assert_eq!(naming(&g, facet), naming(&lit, facet), "{facet:?}");
    }
    let judged = classifier(&g).system;
    assert_ne!(judged, classifier(&lit).system);
    assert!(
        judged.contains("bind the same actor"),
        "the rule-book frame"
    );
    assert!(!judged.contains("Macbeth"));
}

/// A declared ontology names and judges in its own terms; Phase 8 runs only
/// on the author's opt-in, and then under the literary prompt, stated.
#[test]
fn declared_custom_ontology_names_and_judges_in_its_own_terms() {
    let (g, lit) = (declared(), LiteraryGenre);
    assert_eq!(g.phase1_terse_system(), g.phase1_system());
    assert_eq!(g.phase1b_coverage_systems(), None);
    assert_eq!(g.seed_system(), None);
    for facet in FACETS {
        let named = naming(&g, facet).system;
        assert!(named.contains("- `coin` (entity"), "{facet:?}: {named}");
        for literary in ["novel", "position family", "narrator"] {
            assert!(
                !named.contains(literary),
                "{facet:?}: {literary:?} in {named}"
            );
        }
    }
    let judged = classifier(&g).system;
    for frame in ["Macbeth", "bind the same actor"] {
        assert!(!judged.contains(frame), "{frame:?} in {judged}");
    }

    assert_eq!(
        g.phase8_system(),
        None,
        "a declared corpus that did not ask"
    );
    let mut asked = crate::recipe_templates::numismatics_policies();
    asked.derivation.configurations = true;
    assert_eq!(
        CustomOntology::from_policies("n", &asked).phase8_system(),
        lit.phase8_system(),
        "an author who asks gets the literary Phase 8"
    );
}

/// The pipeline sends what the genre answers and nothing else: the same
/// naming, classifier, 1b, seed, classifier-run and Phase-8 decision, for
/// every genre.
#[test]
fn the_pipeline_sends_exactly_the_genres_answer() {
    let genres: Vec<std::sync::Arc<dyn AtlasGenre>> = vec![
        std::sync::Arc::new(LiteraryGenre),
        std::sync::Arc::new(ConversationGenre),
        std::sync::Arc::new(EngineeringGenre),
        std::sync::Arc::new(undeclared()),
        std::sync::Arc::new(declared()),
    ];
    for genre in genres {
        let pipeline = AtlasPipeline::with_genre(genre.clone());
        for facet in FACETS {
            assert_eq!(
                pipeline.compose_phase3_facet(&cluster(facet), facet, &excerpts(), &[]),
                genre.compose_phase3_facet(&cluster(facet), facet, &excerpts(), &[]),
                "{} {facet:?}",
                genre.id()
            );
        }
        assert_eq!(
            pipeline.compose_phase6_atlas_classifier(&candidate()),
            genre.phase6_classifier().map(|c| c.compose(&candidate())),
            "{}",
            genre.id()
        );
        assert_eq!(
            pipeline.runs_phase6_atlas_classifier(),
            genre.phase6_classifier().is_some(),
            "{}",
            genre.id()
        );
        let chapter = crate::enrichment::pipeline::types::ChapterInput {
            chapter_id: "sec_0001".into(),
            title: "Series R".into(),
            approx_tokens: 12,
            text: "A Series R sceatta of 1.29 g, struck at Hamwic.".into(),
            metadata: Default::default(),
            source_documents: Vec::new(),
        };
        let existing = crate::enrichment::pipeline::atlas::SectionExtraction::default();
        assert_eq!(
            pipeline
                .compose_phase1b_entity_coverage(&chapter, &existing)
                .map(|p| p.system),
            genre.phase1b_coverage_systems().map(|(e, _)| e.to_string()),
            "{}",
            genre.id()
        );
        assert_eq!(
            pipeline
                .compose_phase1b_concept_coverage(&chapter, &existing)
                .map(|p| p.system),
            genre.phase1b_coverage_systems().map(|(_, c)| c.to_string()),
            "{}",
            genre.id()
        );
        assert_eq!(
            pipeline.compose_seed_prompt(&chapter).map(|p| p.system),
            genre.seed_system().map(str::to_string),
            "{}",
            genre.id()
        );
        assert_eq!(
            pipeline.runs_configuration_phase(),
            genre.phase8_system().is_some(),
            "{}",
            genre.id()
        );
    }
}
