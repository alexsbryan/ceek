// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/corpus-engine/tests/main/provider_conformance.rs@4b029d3d0
//! ONE conformance suite for [`AtlasProvider`], run against BOTH backends.
//!
//! The grounding walk holds a provider behind `dyn`, so a backend that answers
//! the trait differently from its sibling is a defect the walk cannot see and
//! no per-backend test can catch: each one passes its own expectations. The
//! failure this module exists to prevent is the quiet one — wikipedia grounding
//! that works and disagrees.
//!
//! So the assertions live ONCE, in [`assert_provider_conformance`], and both
//! implementors are handed the SAME graph to answer about:
//!
//! ```text
//!   A --Involves--> B          A cites chunk "1", B cites chunk "2"
//!   (and one id that is in neither store)
//! ```
//!
//! - **atom-class:** `AtlasGraph` over a real `atoms.lance` + `edges.csr`,
//!   written by `store::write_store_blocking` into a tempdir.
//! - **wiki-class:** `WikiAtlasProvider` over a real `articles.lance` +
//!   `edges.lance`, written by the direct chunks build into a tempdir.
//!
//! Atom IDS differ between the two by construction — one is
//! `AtomId::entity_content_hash` over an extracted Entity, the other over an
//! article — so the suite takes the pair it should ask about rather than
//! hard-coding them. Everything else is identical, and any divergence in
//! behaviour fails on the same line for whichever backend drifted.

// Cut (quality/cut-tests.toml): the wiki-class half — `wiki_class`, its four
// tests (`wiki_class_backend_conforms`, `the_conformance_suite_can_fail`,
// `a_seed_table_is_reported_by_both_accessors`,
// `open_walk_provider_picks_the_class_and_names_absence`) and the imports only
// they use (`Arc`, `wiki_store`, `wikipedia_types`, `StoredChunkWithMetadata`,
// `WikiAtlasProvider`) — reaches `enrichment::atlas::wiki_store`, a source pack
// (LIVE_INVENTORY decision 2). The atom-class run stays.

use corpus_engine::enrichment::atlas::atoms::{AtomId, ChunkRef};
use corpus_engine::enrichment::atlas::context::AtlasGraph;
use corpus_engine::enrichment::atlas::edges::{Edge, EdgeId, EdgeProvenance, EdgeType};
use corpus_engine::enrichment::atlas::provider::AtlasProvider;
use corpus_engine::enrichment::atlas::store;
use corpus_engine::enrichment::atlas::{AtomEnvelope, Entity};
use corpus_engine::enrichment::pipeline::atlas::{EnrichmentDepth, EntityType};

/// What the two fixtures agree they hold, minus the ids they cannot share.
struct Subject<'a> {
    backend: &'a str,
    corpus_id: &'a str,
    /// The source atom (`A`), which cites chunk `"1"`.
    a: String,
    /// The target atom (`B`), which cites chunk `"2"`.
    b: String,
    /// A well-formed id belonging to neither store.
    absent: String,
}

/// Every member of the trait, asked of one provider. Called once per backend.
fn assert_provider_conformance(p: &dyn AtlasProvider, s: &Subject<'_>) {
    let who = s.backend;

    // ── identity + site ──────────────────────────────────────────────────
    assert_eq!(p.atlas_corpus_id(), s.corpus_id, "{who}: atlas_corpus_id");
    // Both fixtures are self-hosted (the atlas id is not `sep-<slug>`), so the
    // chunks live in the atlas's own corpus and no title filter applies.
    assert_eq!(
        p.site().chunk_corpus().as_str(),
        s.corpus_id,
        "{who}: site().chunk_corpus"
    );
    assert_eq!(
        p.site().article(),
        None,
        "{who}: self-hosted has no article"
    );
    assert_eq!(p.article_slug(), s.corpus_id, "{who}: article_slug");

    // ── atom ─────────────────────────────────────────────────────────────
    let a = p
        .atom(&s.a)
        .unwrap_or_else(|| panic!("{who}: atom(A) missing"));
    assert_eq!(a.id(), s.a, "{who}: atom(A).id round-trips");
    assert!(!a.name().is_empty(), "{who}: atom(A) has a name");
    let b = p
        .atom(&s.b)
        .unwrap_or_else(|| panic!("{who}: atom(B) missing"));
    assert_eq!(b.id(), s.b, "{who}: atom(B).id round-trips");
    // The absent id is the failing input every accessor is checked against: a
    // provider that returned something here would be inventing atoms.
    assert!(p.atom(&s.absent).is_none(), "{who}: atom(absent) is None");

    // ── atom_evidence ────────────────────────────────────────────────────
    let ev = p.atom_evidence(&s.a);
    assert_eq!(ev.len(), 1, "{who}: A cites exactly one chunk");
    assert_eq!(ev[0].chunk_id(), "1", "{who}: A's evidence anchor");
    assert_eq!(
        p.atom_evidence(&s.b)[0].chunk_id(),
        "2",
        "{who}: B's evidence anchor"
    );
    assert!(
        p.atom_evidence(&s.absent).is_empty(),
        "{who}: evidence(absent) is empty, not a panic"
    );

    // ── edges ────────────────────────────────────────────────────────────
    let out = p.edges_from(&s.a);
    assert_eq!(out.len(), 1, "{who}: A has one out-edge");
    assert_eq!(out[0].source, s.a, "{who}: out-edge source is A");
    assert_eq!(out[0].target, s.b, "{who}: out-edge target is B");
    assert_eq!(
        out[0].edge_type,
        EdgeType::Involves,
        "{who}: the kind is the closed Involves"
    );
    assert!(
        (0.0..=1.0).contains(&out[0].confidence),
        "{who}: confidence is a [0,1] value, got {}",
        out[0].confidence
    );

    // The walk reads edges backwards too, so the in-view must name the same
    // endpoints in the same order — not the reversed pair.
    let inn = p.edges_to(&s.b);
    assert_eq!(inn.len(), 1, "{who}: B has one in-edge");
    assert_eq!(inn[0].source, s.a, "{who}: in-edge source is still A");
    assert_eq!(inn[0].target, s.b, "{who}: in-edge target is still B");

    assert!(p.edges_from(&s.b).is_empty(), "{who}: B has no out-edges");
    assert!(p.edges_to(&s.a).is_empty(), "{who}: A has no in-edges");
    assert!(
        p.edges_from(&s.absent).is_empty(),
        "{who}: edges_from(absent) is empty"
    );
    assert!(
        p.edges_to(&s.absent).is_empty(),
        "{who}: edges_to(absent) is empty"
    );

    // ── seed table + ontology (the two absences the walk must NAME) ───────
    assert!(
        p.ann_seed_table().is_none(),
        "{who}: no seed table was attached"
    );
    assert!(
        !p.has_ann_seed_table(),
        "{who}: has_ann_seed_table agrees with ann_seed_table"
    );
    assert!(p.ontology().is_none(), "{who}: nothing was declared");
    // Provided member: undeclared means every declared-type path is inert,
    // rather than every subtype matching or the call panicking.
    assert!(
        !p.is_subtype_of("anything", "anything"),
        "{who}: is_subtype_of is false for an undeclared corpus"
    );
}

// ── the two fixtures ────────────────────────────────────────────────────────

fn entity(name: &str, chunk: &str, corpus: &str) -> Entity {
    Entity {
        id: AtomId::entity_content_hash(name, &EntityType::Concept, corpus),
        canonical_name: name.into(),
        aliases: Vec::new(),
        entity_type: EntityType::Concept,
        first_appearance: ChunkRef::new(chunk.to_string(), None),
        description: format!("a description of {name} long enough to be real"),
        defining_quote: None,
        salience: 0.9,
        enrichment_depth: EnrichmentDepth::Extracted,
        affiliation: None,
        role: None,
        participants: Vec::new(),
        provenance: Default::default(),
        attributes: serde_json::Map::new(),
        concept_kind: None,
    }
}

/// `AtlasGraph` over a real `atoms.lance` + `edges.csr`.
fn atom_class(dir: &std::path::Path, corpus: &str) -> (AtlasGraph, String, String) {
    let a = entity("alpha concept", "1", corpus);
    let b = entity("beta concept", "2", corpus);
    let (aid, bid) = (a.id.as_str().to_string(), b.id.as_str().to_string());
    let edges = vec![Edge {
        id: EdgeId::new(1),
        edge_type: EdgeType::Involves,
        source: a.id.clone(),
        target: b.id.clone(),
        evidence: Vec::new(),
        trigger_event: None,
        sub_question: None,
        confidence: 1.0,
        provenance: EdgeProvenance::Derived,
    }];
    let atoms = vec![AtomEnvelope::Entity(a), AtomEnvelope::Entity(b)];
    store::write_store_blocking(dir, corpus, &atoms, &edges).unwrap();
    let g = AtlasGraph::load_lance_from_disk(corpus, dir, Default::default()).unwrap();
    (g, aid, bid)
}

// ── the two runs ────────────────────────────────────────────────────────────

#[tokio::test]
async fn atom_class_backend_conforms() {
    let tmp = tempfile::tempdir().unwrap();
    let corpus = "conformance-atoms";
    let (g, a, b) = atom_class(tmp.path(), corpus);
    assert_provider_conformance(
        &g,
        &Subject {
            backend: "atom-class (AtlasGraph over atoms.lance + edges.csr)",
            corpus_id: corpus,
            a,
            b,
            absent: "entity-0000000000000000".into(),
        },
    );
}
