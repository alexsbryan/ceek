// SPDX-License-Identifier: AGPL-3.0-or-later
//! The voices pass over 3b's real output: a read claim whose voice named no
//! Phase-3a entity, then the record RESOLVE makes for it.

use serde_json::{Map, Value};

use super::super::atoms::{AtomId, ChunkRef, Entity};
use super::super::resolution::{
    build_name_index, build_token_index, resolve_entity_id_with_salience, resolve_step_3b,
};
use super::*;
use crate::enrichment::pipeline::atlas::{
    ClaimSketch, DiscourseAct, EnrichmentDepth, EntityType, EpistemicStatus,
};
use crate::enrichment::pipeline::SectionExtraction;

fn entity(id: &str, name: &str, aliases: &[&str]) -> Entity {
    Entity {
        id: AtomId::from_raw(id.to_string()),
        canonical_name: name.into(),
        aliases: aliases.iter().map(|a| a.to_string()).collect(),
        entity_type: EntityType::Person,
        first_appearance: ChunkRef::new("sec_00001", None),
        description: name.into(),
        salience: 1.0,
        enrichment_depth: EnrichmentDepth::Extracted,
        affiliation: None,
        role: None,
        participants: Vec::new(),
        defining_quote: None,
        provenance: Default::default(),
        attributes: Map::new(),
        concept_kind: None,
    }
}

/// A claim as the window reader projects it: its voice both on the sketch
/// (what 3b resolves) and in `SAID_BY_ATTRIBUTE` (what the atom keeps).
fn read_claim(content: &str, voice: &str) -> ClaimSketch {
    let mut attributes = Map::new();
    attributes.insert(SAID_BY_ATTRIBUTE.into(), Value::String(voice.into()));
    ClaimSketch {
        attributes,
        claim_kind: None,
        subject: None,
        scope: None,
        content: content.into(),
        discourse_act: DiscourseAct::Assert,
        epistemic_status: EpistemicStatus::Attributed,
        attributed_to: Some(voice.into()),
        anchor: content.into(),
        quotable_excerpt: Some(content.into()),
    }
}

fn section(claims: Vec<ClaimSketch>) -> SectionExtraction {
    SectionExtraction {
        section_id: "sec_00001".into(),
        enrichment_depth: EnrichmentDepth::Extracted,
        claims,
        ..Default::default()
    }
}

fn attribution_failures(failures: &[PhaseFailure]) -> Vec<&str> {
    failures
        .iter()
        .filter(|f| f.kind == PhaseFailureKind::UnresolvedClaimAttribution)
        .map(|f| f.reason.as_str())
        .collect()
}

/// spike8 run 1's shape. Phase 3a holds no `person` (RESOLVE decides it), so
/// 3b leaves every voice unattributed and records each. RESOLVE then makes
/// "van Inwagen" and "Lewis" (alias "David Lewis"); a voice naming either is
/// attributed to it, with its `Involves` edge, and its failure retracted. A
/// voice naming no entity ("compatibilists") keeps both its absence and its
/// failure.
#[test]
fn a_voice_naming_a_record_resolve_made_is_attributed_and_its_failure_retracted() {
    let sections = vec![section(vec![
        read_claim("The Consequence Argument is valid.", "van Inwagen"),
        read_claim("Rule Beta fails.", "David Lewis"),
        read_claim(
            "Free will is compatible with determinism.",
            "compatibilists",
        ),
    ])];
    let mut out = resolve_step_3b(&sections, &[], &[]).unwrap();
    assert!(out.claims.iter().all(|c| c.attributed_to.is_none()));
    assert_eq!(
        attribution_failures(&out.failures).len(),
        3,
        "{:?}",
        out.failures
    );

    let records = vec![
        entity("entity-aaaa", "van Inwagen", &[]),
        entity("entity-bbbb", "Lewis", &["D. Lewis", "David Lewis"]),
    ];
    let mut failures = out.failures.clone();
    let report = attribute_read_voices(&mut out.claims, &records, &mut out.edges, &mut failures);

    let attributed: Vec<Option<&str>> = out
        .claims
        .iter()
        .map(|c| c.attributed_to.as_ref().map(AtomId::as_str))
        .collect();
    assert_eq!(attributed, [Some("entity-aaaa"), Some("entity-bbbb"), None]);
    assert_eq!(
        report,
        VoicesReport {
            unattributed: 3,
            attributed: 2,
            ambiguous: 0,
            ..Default::default()
        }
    );
    assert_eq!(
        attribution_failures(&failures),
        [unresolved_attribution_reason(
            "compatibilists",
            "Free will is compatible with determinism."
        )],
    );
    for (claim, target) in [("claim-0001", "entity-aaaa"), ("claim-0002", "entity-bbbb")] {
        assert!(
            out.edges.iter().any(|e| e.edge_type == EdgeType::Involves
                && e.source.as_str() == claim
                && e.target.as_str() == target),
            "no Involves {claim} -> {target}"
        );
    }
    let mut ids: Vec<&str> = out.edges.iter().map(|e| e.id.as_str()).collect();
    let n = ids.len();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), n, "edge ids are unique");
}

/// A voice that is the name of two entities stays unattributed, and so does
/// one RESOLVE's retire took an attribution from; neither guesses.
#[test]
fn a_voice_naming_several_entities_stays_unattributed_and_recorded() {
    let sections = vec![section(vec![read_claim("Agents cause.", "Kane")])];
    let mut out = resolve_step_3b(&sections, &[], &[]).unwrap();
    let records = vec![
        entity("entity-aaaa", "Kane", &[]),
        entity("entity-bbbb", "Robert Kane", &["Kane"]),
    ];
    let mut failures = out.failures.clone();
    let report = attribute_read_voices(&mut out.claims, &records, &mut out.edges, &mut failures);
    assert_eq!(report.ambiguous, 1);
    assert!(out.claims[0].attributed_to.is_none());
    assert_eq!(attribution_failures(&failures).len(), 1);
}

/// RESOLVE's retire records a dropped attribution under the claim's own id;
/// a voice that then names the record that replaced it retracts that one.
#[test]
fn a_retired_attribution_is_restored_to_the_record_that_replaced_it() {
    let sections = vec![section(vec![read_claim("Rule Beta fails.", "Lewis")])];
    let phase_1 = vec![entity("entity-0001", "Lewis", &[])];
    let mut out = resolve_step_3b(&sections, &phase_1, &[]).unwrap();
    assert_eq!(
        out.claims[0].attributed_to.as_ref().map(AtomId::as_str),
        Some("entity-0001")
    );
    // What `resolution_records::retire` does to it.
    out.claims[0].attributed_to = None;
    let mut failures = vec![PhaseFailure {
        phase: crate::enrichment::pipeline::PipelinePhase::Questions,
        subject: "atom:claim-0001".into(),
        kind: PhaseFailureKind::UnresolvedClaimAttribution,
        reason: "names `person` atom entity-0001, retired".into(),
        raw_response_head: None,
    }];
    let records = vec![entity("entity-cccc", "Lewis", &["David Lewis"])];
    attribute_read_voices(&mut out.claims, &records, &mut out.edges, &mut failures);
    assert_eq!(
        out.claims[0].attributed_to.as_ref().map(AtomId::as_str),
        Some("entity-cccc")
    );
    assert!(failures.is_empty(), "{failures:?}");
}

/// Why the pass uses the exact rule and not 3b's fallbacks: over the records
/// of spike8 run 1, the token fallback snaps two voices that name no person
/// to the one position or objection that shares a word with them.
#[test]
fn the_fuzzy_rule_would_snap_a_voice_to_a_record_that_shares_a_word() {
    let records = vec![
        entity("entity-pos", "defense attorney's conclusion", &[]),
        entity("entity-obj", "fatalist response", &[]),
        entity("entity-van", "van Inwagen", &[]),
    ];
    let names = build_name_index(&records);
    let tokens = build_token_index(&records);
    let fuzzy = |voice: &str| {
        resolve_entity_id_with_salience(voice, &records, &names, &tokens)
            .map(|id| id.as_str().to_string())
    };
    assert_eq!(fuzzy("the defense attorney").as_deref(), Some("entity-pos"));
    assert_eq!(fuzzy("the fatalist").as_deref(), Some("entity-obj"));

    let sections = vec![section(vec![
        read_claim(
            "The defendant could not have done otherwise.",
            "the defense attorney",
        ),
        read_claim("Whatever will be, will be.", "the fatalist"),
    ])];
    let mut out = resolve_step_3b(&sections, &[], &[]).unwrap();
    let mut failures = out.failures.clone();
    let report = attribute_read_voices(&mut out.claims, &records, &mut out.edges, &mut failures);
    assert_eq!(report.attributed, 0);
    assert_eq!(attribution_failures(&failures).len(), 2);
}

/// A voice is asked of its own document first. Two threads each call a
/// different address "Bob"; the name is neither's alias, so the corpus-wide
/// rule finds no one, and each thread's "Bob" is its own Bob.
#[test]
fn a_voice_is_the_one_its_own_document_gives_that_name() {
    use crate::enrichment::atlas::resolution_documents::SectionDocuments;
    use crate::index::EnrichmentChunkRow;
    use crate::recipe_ontology::OntologyBlock;

    let p = OntologyBlock {
        version: 1,
        body: toml::from_str(
            r#"
[[types]]
name = "person"
kind = "entity"
attributes = [{ name = "address", type = "text" }, { name = "name", type = "text" }]
identity = ["address"]
source = { metadata = ["from"], attributes = { address = "address", name = "display_name" } }
"#,
        )
        .unwrap(),
    }
    .policies()
    .unwrap();
    let row = |i: u64, from: &str, text: &str| EnrichmentChunkRow {
        id: i,
        content: text.into(),
        title: None,
        url: None,
        metadata_raw: Some(serde_json::json!({ "from": from }).to_string()),
        source_doc_id: Some(format!("m{i}")),
    };
    let rows = [
        row(1, "Bob <bob@a.org>", "We ship on Friday."),
        row(2, "Bob <bob@b.org>", "The audit is late."),
    ];
    let docs = SectionDocuments::from_chunk_rows([("sec_00001", &[1u64, 2][..])], &rows);
    let projection = crate::enrichment::atlas::project_source_atoms(&docs, &p, "c").unwrap();
    let id_of = |address: &str| {
        projection
            .atoms
            .iter()
            .find(|e| e.attributes.get("address").and_then(Value::as_str) == Some(address))
            .unwrap()
            .id
            .clone()
    };
    let sections = vec![section(vec![
        read_claim("We ship on Friday.", "Bob"),
        read_claim("The audit is late.", "Bob"),
    ])];

    let mut out = resolve_step_3b(&sections, &[], &[]).unwrap();
    let mut failures = out.failures.clone();
    let report = attribute_read_voices(
        &mut out.claims,
        &projection.atoms,
        &mut out.edges,
        &mut failures,
    );
    assert_eq!(report.attributed, 0, "corpus-wide, no one is Bob");

    let mut out = resolve_step_3b(&sections, &[], &[]).unwrap();
    let mut failures = out.failures.clone();
    let report = attribute_read_voices_in(
        &mut out.claims,
        &projection.atoms,
        &mut out.edges,
        &mut failures,
        Some((&docs, &projection.participants)),
        &Authors::default(),
    );
    assert_eq!(report.attributed, 2, "{report:?}");
    assert_eq!(out.claims[0].attributed_to, Some(id_of("bob@a.org")));
    assert_eq!(out.claims[1].attributed_to, Some(id_of("bob@b.org")));
    assert!(attribution_failures(&failures).is_empty(), "{failures:?}");
}

/// A statement read in its document's own voice (no `said_by`) is said by the
/// document's author: the one record of a declared voice type the document's
/// fields name under that name. Two members' floor speeches each say
/// "We will always fight for Medicaid."; each is its own author's.
/// Undeclared voice types attribute nothing, and nor does a claim the
/// document reader did not read.
#[test]
fn a_statement_in_its_documents_own_voice_is_its_authors() {
    use crate::enrichment::atlas::resolution_documents::SectionDocuments;
    use crate::index::EnrichmentChunkRow;
    use crate::recipe_ontology::OntologyBlock;

    let p = OntologyBlock {
        version: 1,
        body: toml::from_str(
            r#"
[change.document]
author = "author"

[voices]
attributed_to = ["member"]

[[types]]
name = "member"
kind = "entity"
attributes = [{ name = "bioguide", type = "text" }]
identity = ["bioguide"]
source = { metadata = ["member_id"], names = ["author"], attributes = { bioguide = "value" } }
"#,
        )
        .unwrap(),
    }
    .policies()
    .unwrap();
    let row = |i: u64, id: &str, author: &str| EnrichmentChunkRow {
        id: i,
        content: "We will always fight for Medicaid.".into(),
        title: None,
        url: None,
        metadata_raw: Some(serde_json::json!({ "member_id": id, "author": author }).to_string()),
        source_doc_id: Some(format!("s{i}")),
    };
    let rows = [
        row(1, "P000197", "Nancy Pelosi"),
        row(2, "L000560", "Rick Larsen"),
    ];
    let docs = SectionDocuments::from_chunk_rows(
        [("sec_00001", &[1u64][..]), ("sec_00002", &[2u64][..])],
        &rows,
    );
    let projection = crate::enrichment::atlas::project_source_atoms(&docs, &p, "c").unwrap();
    let id_of = |b: &str| {
        projection
            .atoms
            .iter()
            .find(|e| e.attributes.get("bioguide").and_then(Value::as_str) == Some(b))
            .unwrap()
            .id
            .clone()
    };
    let own_voice = |read: bool| {
        let mut attributes = Map::new();
        if read {
            attributes.insert(
                crate::enrichment::atlas::resolution_rules::PIN_ATTRIBUTE.into(),
                serde_json::json!({ "matching": "verbatim" }),
            );
        }
        ClaimSketch {
            attributes,
            claim_kind: None,
            subject: None,
            scope: None,
            content: "We will always fight for Medicaid.".into(),
            discourse_act: DiscourseAct::Assert,
            epistemic_status: EpistemicStatus::Attributed,
            attributed_to: None,
            anchor: "We will always fight for Medicaid.".into(),
            quotable_excerpt: Some("We will always fight for Medicaid.".into()),
        }
    };
    let sections = |read: bool| {
        ["sec_00001", "sec_00002"]
            .into_iter()
            .map(|id| SectionExtraction {
                section_id: id.into(),
                ..section(vec![own_voice(read)])
            })
            .collect::<Vec<_>>()
    };
    let declared = Authors {
        field: Some("author"),
        voice_types: &p.assertion.voices.attributed_to,
    };

    let mut out = resolve_step_3b(&sections(true), &[], &[]).unwrap();
    let mut failures = out.failures.clone();
    let report = attribute_read_voices_in(
        &mut out.claims,
        &projection.atoms,
        &mut out.edges,
        &mut failures,
        Some((&docs, &projection.participants)),
        &declared,
    );
    assert_eq!(
        (report.authored, report.authored_attributed),
        (2, 2),
        "{report:?}"
    );
    assert_eq!(out.claims[0].attributed_to, Some(id_of("P000197")));
    assert_eq!(out.claims[1].attributed_to, Some(id_of("L000560")));

    let none: Vec<String> = Vec::new();
    for (authors, read) in [
        (
            Authors {
                field: Some("author"),
                voice_types: &none,
            },
            true,
        ),
        (declared.clone(), false),
    ] {
        let mut out = resolve_step_3b(&sections(read), &[], &[]).unwrap();
        let mut failures = out.failures.clone();
        let report = attribute_read_voices_in(
            &mut out.claims,
            &projection.atoms,
            &mut out.edges,
            &mut failures,
            Some((&docs, &projection.participants)),
            &authors,
        );
        assert_eq!(report.authored_attributed, 0, "{report:?}");
        assert!(out.claims.iter().all(|c| c.attributed_to.is_none()));
    }
}

/// A mail author field is an address list of one mailbox: its address or
/// display name names the author. A message embedded in another gives its
/// sender by name only ("From: Davis, Pete"), which makes no participant of
/// that document; the one person record carrying exactly that name is its
/// author (work-mail miniature, 2026-12-09: 8 of 10 voiceless statements).
#[test]
fn a_mail_author_is_named_by_address_or_display_name_and_an_embedded_one_by_name() {
    use crate::enrichment::atlas::resolution_documents::SectionDocuments;
    use crate::index::EnrichmentChunkRow;
    use crate::recipe_ontology::OntologyBlock;

    let p = OntologyBlock {
        version: 1,
        body: toml::from_str(
            r#"
[change.document]
author = "from"

[voices]
attributed_to = ["person"]

[[types]]
name = "person"
kind = "entity"
attributes = [{ name = "email", type = "text" }, { name = "full_name", type = "text" }]
identity = ["email"]
source = { metadata = ["from"], attributes = { email = "address", full_name = "display_name" } }
"#,
        )
        .unwrap(),
    }
    .policies()
    .unwrap();
    let row = |i: u64, from: &str| EnrichmentChunkRow {
        id: i,
        content: "I will send the plan on Friday.".into(),
        title: None,
        url: None,
        metadata_raw: Some(serde_json::json!({ "from": from }).to_string()),
        source_doc_id: Some(format!("m{i}")),
    };
    let rows = [
        row(1, r#""Davis, Pete" <pete.davis@x.com>"#),
        row(2, "Davis, Pete"),
    ];
    let docs = SectionDocuments::from_chunk_rows(
        [("sec_00001", &[1u64][..]), ("sec_00002", &[2u64][..])],
        &rows,
    );
    let projection = crate::enrichment::atlas::project_source_atoms(&docs, &p, "c").unwrap();
    let pete = projection
        .atoms
        .iter()
        .find(|e| e.attributes.get("email").and_then(Value::as_str) == Some("pete.davis@x.com"))
        .expect("pete's header record")
        .id
        .clone();
    let own_voice = || {
        let mut attributes = Map::new();
        attributes.insert(
            crate::enrichment::atlas::resolution_rules::PIN_ATTRIBUTE.into(),
            serde_json::json!({ "matching": "verbatim" }),
        );
        ClaimSketch {
            attributes,
            claim_kind: None,
            subject: None,
            scope: None,
            content: "I will send the plan on Friday.".into(),
            discourse_act: DiscourseAct::Assert,
            epistemic_status: EpistemicStatus::Attributed,
            attributed_to: None,
            anchor: "I will send the plan on Friday.".into(),
            quotable_excerpt: Some("I will send the plan on Friday.".into()),
        }
    };
    let sections: Vec<SectionExtraction> = ["sec_00001", "sec_00002"]
        .into_iter()
        .map(|id| SectionExtraction {
            section_id: id.into(),
            ..section(vec![own_voice()])
        })
        .collect();
    let authors = Authors {
        field: Some("from"),
        voice_types: &p.assertion.voices.attributed_to,
    };
    let mut out = resolve_step_3b(&sections, &[], &[]).unwrap();
    let mut failures = out.failures.clone();
    let report = attribute_read_voices_in(
        &mut out.claims,
        &projection.atoms,
        &mut out.edges,
        &mut failures,
        Some((&docs, &projection.participants)),
        &authors,
    );
    assert_eq!(
        (report.authored, report.authored_attributed),
        (2, 2),
        "{report:?}"
    );
    assert_eq!(out.claims[0].attributed_to, Some(pete.clone()));
    assert_eq!(out.claims[1].attributed_to, Some(pete));
}
