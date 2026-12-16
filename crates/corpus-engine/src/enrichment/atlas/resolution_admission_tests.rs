// SPDX-License-Identifier: AGPL-3.0-or-later
//! A council's decisions are what its minutes record; an agenda proposes.

use serde_json::json;

use super::*;
use crate::enrichment::pipeline::atlas::{ClaimSketch, DiscourseAct, EpistemicStatus};
use crate::index::EnrichmentChunkRow;
use crate::recipe_ontology::OntologyBlock;

fn policies(documents: &str) -> OntologyPolicies {
    let declaration = format!(
        r#"
[[types]]
name = "decision"
kind = "claim"
force = "assertive"
documents = {documents}

[[types]]
name = "remark"
kind = "claim"
force = "assertive"
"#
    );
    OntologyBlock {
        version: 1,
        body: toml::from_str(&declaration).unwrap(),
    }
    .policies()
    .unwrap()
}

fn doc(i: u64, kind: &str, status: Option<&str>) -> EnrichmentChunkRow {
    let mut meta = json!({ "kind": kind });
    if let Some(s) = status {
        meta["status"] = json!(s);
    }
    EnrichmentChunkRow {
        id: i,
        content: format!("Paper {i}."),
        title: None,
        url: None,
        metadata_raw: Some(meta.to_string()),
        source_doc_id: Some(format!("d{i}")),
    }
}

fn claim(kind: &str, document: &str) -> ClaimSketch {
    let content = format!("{kind} in {document}");
    let mut attributes = serde_json::Map::new();
    attributes.insert(SOURCE_DOCUMENT_ATTRIBUTE.into(), json!(document));
    ClaimSketch {
        attributes,
        claim_kind: Some(kind.into()),
        subject: None,
        scope: None,
        content: content.clone(),
        discourse_act: DiscourseAct::Assert,
        epistemic_status: EpistemicStatus::Attributed,
        attributed_to: None,
        anchor: content.clone(),
        quotable_excerpt: Some(content),
    }
}

fn run(documents: &str) -> (Vec<String>, AdmissionReport, Vec<PhaseFailure>) {
    let rows = [
        doc(1, "minutes", Some("approved")),
        doc(2, "agenda", None),
        doc(3, "minutes", Some("draft")),
    ];
    let docs = SectionDocuments::from_chunk_rows([("s1", &[1u64, 2, 3][..])], &rows);
    let mut sections = vec![SectionExtraction {
        section_id: "s1".into(),
        claims: vec![
            claim("decision", "d1"),
            claim("decision", "d2"),
            claim("decision", "d3"),
            claim("decision", "d9"),
            claim("remark", "d2"),
        ],
        ..Default::default()
    }];
    let mut failures = Vec::new();
    let report =
        admit_claims_by_document(&mut sections, &docs, &policies(documents), &mut failures);
    let kept = sections[0]
        .claims
        .iter()
        .map(|c| c.content.clone())
        .collect();
    (kept, report, failures)
}

/// One map: every field must hold an accepted value. A claim from another
/// document is refused with a named failure; one whose document is not found
/// is kept and counted; a kind declaring nothing is untouched.
#[test]
fn a_claim_from_a_document_its_kind_does_not_admit_is_refused_and_named() {
    let (kept, report, failures) = run(r#"{ kind = ["minutes"], status = ["approved"] }"#);
    assert_eq!(kept, ["decision in d1", "decision in d9", "remark in d2"]);
    assert_eq!(report.kinds["decision"], (1, 2, 1));
    assert_eq!(failures.len(), 2);
    assert!(failures
        .iter()
        .all(|f| f.kind == PhaseFailureKind::ClaimDocumentNotAdmitted
            && f.phase == PipelinePhase::Resolve));
    assert!(
        failures[0].reason.contains("`d2`"),
        "{}",
        failures[0].reason
    );
}

/// A list: any one map admits, so a document lacking one map's field can
/// still be admitted by another.
#[test]
fn alternatives_admit_a_document_any_one_of_them_admits() {
    let (kept, report, _) = run(r#"[{ kind = ["agenda"] }, { status = ["approved"] }]"#);
    assert_eq!(
        kept,
        [
            "decision in d1",
            "decision in d2",
            "decision in d9",
            "remark in d2"
        ]
    );
    assert_eq!(report.kinds["decision"], (2, 1, 1));
}
