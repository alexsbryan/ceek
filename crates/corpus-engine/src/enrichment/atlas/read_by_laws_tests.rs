// SPDX-License-Identifier: AGPL-3.0-or-later
//! A kind read only by its rules (`read_by = "rules"`, spec/ONTOLOGY.md 4.4).
//! Council minutes record each ballot in a fixed form ("Ayes: Ann, Bob and
//! Cy. Nays: Dee."), read exactly by a rule; the window reader read the same
//! sentence again and named no member ("the ayes carried it"), an unknown that
//! would block a closed world over the members. Failing input, named: on the
//! court floor the reader's readings capped the derivable coalitions at 40 to
//! 47 of 60 over two reads (floor-p3-v1, tenure-read).

use serde_json::json;

use super::refuse_reader_claims_of_rule_kinds;
use crate::enrichment::atlas::resolution_documents::SectionDocuments;
use crate::enrichment::atlas::resolution_rules::{rule_sketches, RULE_ATTRIBUTE};
use crate::enrichment::ontology::{validate_block, OntologyPolicies};
use crate::enrichment::pipeline::atlas::{ClaimSketch, DiscourseAct, EpistemicStatus};
use crate::enrichment::pipeline::document_read::SOURCE_DOCUMENT_ATTRIBUTE;
use crate::enrichment::pipeline::types::{PhaseFailureKind, PipelinePhase};
use crate::enrichment::pipeline::SectionExtraction;
use crate::index::EnrichmentChunkRow;
use crate::recipe_ontology::OntologyBlock;

const DECLARATION: &str = r#"
[[types]]
name = "meeting"
kind = "entity"
attributes = [{ name = "meeting_id", type = "text" }]
identity = ["meeting_id"]
source = { metadata = ["meeting"], attributes = { meeting_id = "value" } }

[[types]]
name = "member"
kind = "entity"
attributes = [{ name = "address", type = "text" }, { name = "name", type = "text" }]
identity = ["address"]
source = { metadata = ["attendees"], attributes = { address = "address", name = "display_name" } }

[[types]]
name = "ballot"
kind = "claim"
force = "assertive"
subject = "meeting"
read_by = "rules"
attributes = [
  { name = "member", type = "ref", of = "member" },
  { name = "cast", type = "text", values = ["aye", "nay"] },
]
rules = [
  { id = "ayes", pattern = 'Ayes:\s*(?P<ayes>[^.]+)\.', each = { group = "ayes", field = "member", item = '(?P<value>[A-Z][a-z]+)' }, fields = { cast = "aye" } },
  { id = "nays", pattern = 'Nays:\s*(?P<member>[A-Z][a-z]+)\.', fields = { cast = "nay" } },
]

[[types]]
name = "remark"
kind = "claim"
force = "assertive"
subject = "meeting"
"#;

fn block(declaration: &str) -> OntologyBlock {
    OntologyBlock {
        version: 1,
        body: toml::from_str(declaration).unwrap(),
    }
}

fn policies(declaration: &str) -> OntologyPolicies {
    block(declaration).policies().unwrap()
}

const MINUTES: &str = "Motion to adopt. Ayes: Ann, Bob and Cy. Nays: Dee.";

fn minutes() -> EnrichmentChunkRow {
    EnrichmentChunkRow {
        id: 1,
        content: MINUTES.into(),
        title: None,
        url: None,
        metadata_raw: Some(
            json!({
                "meeting": "2026-01",
                "attendees": "Ann <ann@council.org>, Bob <bob@council.org>, Cy <cy@council.org>, Dee <dee@council.org>",
            })
            .to_string(),
        ),
        source_doc_id: Some("m1".into()),
    }
}

/// A claim as the window reader writes it: no rule attribute.
fn read(kind: &str, words: &str) -> ClaimSketch {
    let mut attributes = serde_json::Map::new();
    attributes.insert(SOURCE_DOCUMENT_ATTRIBUTE.into(), json!("m1"));
    ClaimSketch {
        attributes,
        claim_kind: Some(kind.into()),
        subject: None,
        scope: None,
        content: words.into(),
        discourse_act: DiscourseAct::Assert,
        epistemic_status: EpistemicStatus::Attributed,
        attributed_to: None,
        anchor: words.into(),
        quotable_excerpt: Some(words.into()),
    }
}

/// The minutes' section as RESOLVE holds it once the rules have read it: the
/// reader's claims, then the rules'.
fn section(p: &OntologyPolicies) -> (SectionExtraction, usize) {
    let rows = [minutes()];
    let docs = SectionDocuments::from_chunk_rows([("s1", &[1u64][..])], &rows);
    let projection = crate::enrichment::atlas::project_source_atoms(&docs, p, "c").unwrap();
    let (mut ruled, _) =
        rule_sketches(p, Some(&docs), &projection.participants, &projection.atoms).unwrap();
    let ruled = ruled.remove("s1").unwrap_or_default();
    let n_ruled = ruled.len();
    let mut claims = vec![
        read("ballot", "Ayes: Ann, Bob and Cy."),
        read("ballot", "the ayes carried it"),
        read("remark", "Motion to adopt."),
    ];
    claims.extend(ruled);
    (
        SectionExtraction {
            section_id: "s1".into(),
            claims,
            ..Default::default()
        },
        n_ruled,
    )
}

/// R1. A kind read only by its rules holds no claim the reader read, and every
/// such claim the reader wrote is recorded as refused, never dropped silently.
/// The rules' claims of it are kept, and a kind the reader reads is untouched.
#[test]
fn r1_a_kind_read_only_by_its_rules_holds_no_reader_claim_and_records_each_refusal() {
    let p = policies(DECLARATION);
    let (s, n_ruled) = section(&p);
    assert_eq!(n_ruled, 4, "the rules read Ann, Bob, Cy and Dee");
    let mut sections = vec![s];
    let mut failures = Vec::new();
    let refused = refuse_reader_claims_of_rule_kinds(&mut sections, &p, &mut failures);

    let kept = &sections[0].claims;
    // No ballot the reader read is held; every rule's ballot is.
    assert!(kept
        .iter()
        .filter(|c| c.claim_kind.as_deref() == Some("ballot"))
        .all(|c| c.attributes.contains_key(RULE_ATTRIBUTE)));
    assert_eq!(
        kept.iter()
            .filter(|c| c.claim_kind.as_deref() == Some("ballot"))
            .count(),
        n_ruled
    );
    // The reader's remark stands.
    assert!(kept
        .iter()
        .any(|c| c.claim_kind.as_deref() == Some("remark")));
    // Each refusal recorded, with its kind, document and words.
    assert_eq!(refused["ballot"], 2);
    assert_eq!(failures.len(), 2, "{failures:?}");
    for (f, words) in failures
        .iter()
        .zip(["Ayes: Ann, Bob and Cy.", "the ayes carried it"])
    {
        assert_eq!(f.kind, PhaseFailureKind::ClaimKindReadByRules);
        assert_eq!(f.phase, PipelinePhase::Resolve);
        assert_eq!(f.subject, "sketch:claim:s1@m1");
        assert!(f.reason.contains("`ballot`"), "{}", f.reason);
        assert!(f.reason.contains("`m1`"), "{}", f.reason);
        assert!(f.reason.contains(words), "{}", f.reason);
    }
    // The same declaration without `read_by` keeps the reader's ballots.
    let open = policies(&DECLARATION.replace("read_by = \"rules\"\n", ""));
    let (s, _) = section(&open);
    let before = s.claims.len();
    let mut sections = vec![s];
    let mut failures = Vec::new();
    let refused = refuse_reader_claims_of_rule_kinds(&mut sections, &open, &mut failures);
    assert!(refused.is_empty() && failures.is_empty());
    assert_eq!(sections[0].claims.len(), before);
}

/// The key reads one value: any other is refused at load. It belongs on a
/// claim type that declares rules; anywhere else nothing would read the kind.
#[test]
fn read_by_takes_rules_only_on_a_claim_type_with_rules() {
    assert!(validate_block(&block(DECLARATION)).errors.is_empty());

    let other = validate_block(&block(
        &DECLARATION.replace("read_by = \"rules\"", "read_by = \"reader\""),
    ));
    assert!(
        other
            .errors
            .iter()
            .any(|e| e.contains("unknown variant `reader`")),
        "{:?}",
        other.errors
    );

    let no_rules = DECLARATION.replace(
        "name = \"remark\"\nkind = \"claim\"\nforce = \"assertive\"\nsubject = \"meeting\"\n",
        "name = \"remark\"\nkind = \"claim\"\nforce = \"assertive\"\nsubject = \"meeting\"\nread_by = \"rules\"\n",
    );
    let v = validate_block(&block(&no_rules));
    assert!(
        v.errors
            .iter()
            .any(|e| e.contains("`remark`") && e.contains("no `rules`")),
        "{:?}",
        v.errors
    );

    let entity = DECLARATION.replace(
        "name = \"meeting\"\nkind = \"entity\"\n",
        "name = \"meeting\"\nkind = \"entity\"\nread_by = \"rules\"\n",
    );
    let v = validate_block(&block(&entity));
    assert!(
        v.errors
            .iter()
            .any(|e| e.contains("`meeting`") && e.contains("only a claim type takes")),
        "{:?}",
        v.errors
    );
}
