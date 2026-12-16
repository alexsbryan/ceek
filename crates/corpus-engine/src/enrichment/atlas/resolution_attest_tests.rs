// SPDX-License-Identifier: AGPL-3.0-or-later
//! Attestation over a mail corpus: an employment table, and statements read
//! from the messages about who works where.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use super::*;
use crate::enrichment::atlas::resolution_tables::{project_table_sources, TableAtoms};
use crate::index::EnrichmentChunkRow;
use crate::recipe_ontology::OntologyBlock;

const DECLARATION: &str = r#"
[[types]]
name = "person"
kind = "entity"
attributes = [{ name = "address", type = "text" }, { name = "name", type = "text" }]
identity = ["address"]
source = { metadata = ["from"], attributes = { address = "address", name = "display_name" } }

[[types]]
name = "company"
kind = "entity"
attributes = [{ name = "domain", type = "text" }]
identity = ["domain"]
source = { file = "registry.csv", attributes = { domain = "domain" } }

[[types]]
name = "employs"
kind = "relation"
from = "company"
to = "person"
attributes = [{ name = "role", type = "text" }]
source = { file = "staff.csv", from = "domain", to = "address", attributes = { role = "role" } }

[[types]]
name = "works_at"
kind = "claim"
force = "assertive"
subject = "person"
attributes = [
  { name = "employer", type = "ref", of = "company" },
  { name = "role", type = "text" },
]
"#;

fn policies() -> OntologyPolicies {
    OntologyBlock {
        version: 1,
        body: toml::from_str(DECLARATION).unwrap(),
    }
    .policies()
    .unwrap()
}

/// The pairing is read off the declarations: `works_at` is about a person
/// (the relation's `to`) and its `employer` names a company (the `from`).
#[test]
fn which_claims_state_a_relation_is_read_off_the_declarations() {
    assert_eq!(
        statings(&policies(), "employs"),
        [Stating {
            kind: "works_at".into(),
            attr: "employer".into(),
            subject_end: "to",
            shared: vec!["role".into()],
            stance: None,
        }]
    );
    assert!(statings(&policies(), "person").is_empty());
}

/// The document reader may state a relation directly, rather than restate it
/// as a separate claim kind. That statement must attest the same table row.
#[test]
fn a_read_relation_statement_can_attest_a_table_and_disagree_on_an_attribute() {
    let declaration = DECLARATION.replace(
        "source = { file = \"registry.csv\", attributes = { domain = \"domain\" } }",
        "source = { metadata = [\"company\"], attributes = { domain = \"value\" } }",
    );
    let mut p = OntologyBlock {
        version: 1,
        body: toml::from_str(&declaration).unwrap(),
    }
    .policies()
    .unwrap();
    let mut mentions = p
        .shape
        .types
        .iter()
        .find(|t| t.name == "employs")
        .unwrap()
        .clone();
    mentions.name = "mentions".into();
    mentions.source = None;
    p.shape.types.push(mentions);
    let claims: Vec<Claim> = serde_json::from_value(json!([{
        "id": "claim-relation", "content": "Ann works as a contractor", "discourse_act": "assert",
        "epistemic_status": "attributed", "scope": "universal", "subject": "company-1",
        "claim_kind": "employs", "enrichment_depth": "extracted",
        "attributes": { "to": "person-1", "role": "contractor" }
    }]))
    .unwrap();
    let mut relations: Vec<Relation> = serde_json::from_value(json!([{
        "id": "relation-1", "label": "Ann employed", "participants": ["company-1", "person-1"],
        "relation_type": "employs", "section_range": { "start": "s1", "end": "s1" },
        "enrichment_depth": "structural", "attributes": { "role": "employee",
            "__table_source": { "file": "staff.csv", "sha256": "ab", "rows": [1] } }
    }]))
    .unwrap();
    let mut unrelated = claims[0].clone();
    unrelated.claim_kind = Some("mentions".into());
    let unrelated_report = attest_table_relations(
        &p,
        &[unrelated],
        &mut relations,
        None,
        &Participants::new(),
        &ReadDocuments::default(),
    );
    assert_eq!(
        unrelated_report.types["employs"].stated, 0,
        "matching endpoints do not make another typed relation an employment assertion"
    );
    let report = attest_table_relations(
        &p,
        &claims,
        &mut relations,
        None,
        &Participants::new(),
        &ReadDocuments::default(),
    );
    assert_eq!(report.types["employs"].stated, 1);
    assert_eq!(
        relations[0].attributes[ATTESTATION_ATTRIBUTE]["by"],
        json!(["claim-relation"])
    );
    assert_eq!(report.types["employs"].differ["role"], 1);
}

/// Three rows of the employment table, three messages, one per person. A
/// statement read from Ann's message states her row, with the role the table
/// gives; one from Bob's states his with another role, which is kept as a
/// difference, not chosen between. No statement is about Cy: her message was
/// read, so her row was searched and not found. Dee's message was in a
/// section the build did not read: not searched.
#[test]
fn a_table_relation_is_stated_differs_or_was_searched_and_not_found() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("registry.csv"), "domain\nacme.com\n").unwrap();
    std::fs::write(
        dir.path().join("staff.csv"),
        "domain,address,role\nacme.com,ann@acme.com,engineer\nacme.com,bob@acme.com,clerk\n\
         acme.com,cy@acme.com,clerk\nacme.com,dee@acme.com,clerk\n",
    )
    .unwrap();
    let row = |i: u64, from: &str| EnrichmentChunkRow {
        id: i,
        content: format!("Message {i}."),
        title: None,
        url: None,
        metadata_raw: Some(json!({ "from": from }).to_string()),
        source_doc_id: Some(format!("m{i}")),
    };
    let rows = [
        row(1, "Ann <ann@acme.com>"),
        row(2, "Bob <bob@acme.com>"),
        row(3, "Cy <cy@acme.com>"),
        row(4, "Dee <dee@acme.com>"),
    ];
    let docs =
        SectionDocuments::from_chunk_rows([("s1", &[1u64, 2, 3][..]), ("s2", &[4u64][..])], &rows);
    let p = policies();
    let projection = crate::enrichment::atlas::project_source_atoms(&docs, &p, "c").unwrap();
    let mut entities = projection.atoms.clone();
    let (mut relations, mut edges, mut failures) = (Vec::new(), Vec::new(), Vec::new());
    project_table_sources(
        &p,
        Some(dir.path()),
        "c",
        TableAtoms {
            entities: &mut entities,
            relations: &mut relations,
            edges: &mut edges,
            failures: &mut failures,
        },
    )
    .unwrap();
    let id = |pred: &dyn Fn(&crate::enrichment::atlas::atoms::Entity) -> bool| {
        entities
            .iter()
            .find(|e| pred(e))
            .unwrap()
            .id
            .as_str()
            .to_string()
    };
    let acme = id(&|e| e.entity_type.as_str_repr() == "company");
    let person = |a: &str| id(&|e| e.attributes.get("address") == Some(&json!(a)));
    let claim = |cid: &str, about: &str, role: &str| -> Claim {
        serde_json::from_value(json!({
            "id": cid, "content": "works at", "discourse_act": "assert",
            "epistemic_status": "attributed", "scope": "universal", "subject": about,
            "claim_kind": "works_at", "enrichment_depth": "extracted",
            "attributes": { "employer": acme, "role": role },
        }))
        .unwrap()
    };
    let claims = vec![
        claim("claim-1", &person("ann@acme.com"), "Engineer"),
        claim("claim-2", &person("bob@acme.com"), "manager"),
    ];
    let read = ReadDocuments::whole_sections(["s1".to_string()].into());
    let report = attest_table_relations(
        &p,
        &claims,
        &mut relations,
        Some(&docs),
        &projection.participants,
        &read,
    );
    let r = &report.types["employs"];
    assert_eq!(
        (r.relations, r.stated, r.searched_not_found, r.not_searched),
        (4, 2, 1, 1),
        "{r:?}"
    );
    assert_eq!(r.agree.get("role"), Some(&1));
    assert_eq!(r.differ.get("role"), Some(&1));
    let att = |i: usize| relations[i].attributes[ATTESTATION_ATTRIBUTE].clone();
    assert_eq!(att(0)["by"], json!(["claim-1"]));
    assert_eq!(
        att(0)["agree"]["role"],
        json!(["claim-1"]),
        "folded: Engineer is engineer"
    );
    assert_eq!(
        att(1)["differ"]["role"],
        json!([{ "claim": "claim-2", "value": "manager" }]),
        "the table's clerk and the read's manager both stand"
    );
    assert_eq!(att(2)["status"], json!("not stated"));
    assert_eq!(att(2)["searched"], json!({ "documents": 1, "read": 1 }));
    assert_eq!(att(3)["searched"], json!({ "documents": 1, "read": 0 }));
    assert_eq!(att(3)["by"], Value::Array(vec![]));

    // Every record carries the same count, table row or none: a view's
    // absence then states its search. Ann's message was read, Dee's was not;
    // no document's fields name the company (it comes from the registry).
    let (ann, dee) = (person("ann@acme.com"), person("dee@acme.com"));
    let scope = ReadScope::new(Some(&docs), &projection.participants, &read);
    // Ann, Bob and Cy fully judged (s1 read), Dee not judged (s2 unread), the
    // company named by no document.
    let counts = stamp_read_coverage(&mut entities, &scope);
    assert_eq!(
        (
            counts.fully_judged,
            counts.partly_judged,
            counts.not_judged,
            counts.named_by_none
        ),
        (3, 0, 1, 1),
        "{counts:?}"
    );
    let coverage = |e: &str| {
        entities
            .iter()
            .find(|x| x.id.as_str() == e)
            .unwrap()
            .attributes[READ_COVERAGE_ATTRIBUTE]
            .clone()
    };
    assert_eq!(coverage(&ann), json!({ "documents": 1, "read": 1 }));
    assert_eq!(coverage(&dee), json!({ "documents": 1, "read": 0 }));
    assert_eq!(coverage(&acme), json!({ "documents": 0, "read": 0 }));
}

/// The other direction: a statement naming an end the table does not pair
/// its subject with is kept beside the row (`also_read`) and counted, not
/// folded into silence. Ann's row is with Acme; one message says she works at
/// Globex, which no row pairs her with. Eve has no row at all, and her
/// statement is counted in the report though no row carries it. A statement
/// the table holds (Ann at Acme) is not reported.
#[test]
fn a_read_pair_no_table_row_holds_is_reported_beside_the_row() {
    let claim = |cid: &str, about: &str, employer: &str| -> Claim {
        serde_json::from_value(json!({
            "id": cid, "content": "works at", "discourse_act": "assert",
            "epistemic_status": "attributed", "scope": "universal", "subject": about,
            "claim_kind": "works_at", "enrichment_depth": "extracted",
            "attributes": { "employer": employer },
        }))
        .unwrap()
    };
    let claims = vec![
        claim("claim-acme", "person-ann", "company-acme"),
        claim("claim-globex", "person-ann", "company-globex"),
        claim("claim-eve", "person-eve", "company-globex"),
    ];
    let mut relations: Vec<Relation> = serde_json::from_value(json!([{
        "id": "relation-1", "label": "Ann employed", "participants": ["company-acme", "person-ann"],
        "relation_type": "employs", "section_range": { "start": "s1", "end": "s1" },
        "enrichment_depth": "structural", "attributes": {
            "__table_source": { "file": "staff.csv", "sha256": "ab", "rows": [1] } }
    }]))
    .unwrap();
    let report = attest_table_relations(
        &policies(),
        &claims,
        &mut relations,
        None,
        &Participants::new(),
        &ReadDocuments::default(),
    );
    let r = &report.types["employs"];
    assert_eq!(r.stated, 1);
    assert_eq!((r.read_not_in_table, r.pairs_not_in_table), (2, 2), "{r:?}");
    let att = &relations[0].attributes[ATTESTATION_ATTRIBUTE];
    assert_eq!(att["by"], json!(["claim-acme"]));
    assert_eq!(
        att["also_read"],
        json!([{ "claim": "claim-globex", "names": "company-globex" }]),
        "the read's other employer stands beside the table's"
    );
    assert!(
        report.summary_lines()[0].contains("read but in no table row: 2 claim(s) on 2 pair(s)"),
        "{:?}",
        report.summary_lines()
    );
}

/// A document is read when a reader judged it: a section the rules only
/// traversed (structural, no reading) reads nothing; a section read whole
/// reads all it holds; a section read document by document reads those whose
/// outcome is read or nothing applicable, not one the reader could not judge.
#[test]
fn only_a_document_a_reader_judged_counts_as_read() {
    use crate::enrichment::pipeline::atlas::{EnrichmentDepth, SectionExtraction};
    use crate::enrichment::pipeline::document_read::{DocumentRead, DocumentReadStatus};
    let outcome = |doc: &str, status: DocumentReadStatus| -> Value {
        json!({ "document_id": doc, "status": status })
    };
    let read: DocumentRead = serde_json::from_value(json!({
        "contract_fingerprint": "c", "context_fingerprint": "x",
        "documents": [
            outcome("m1", DocumentReadStatus::Read),
            outcome("m2", DocumentReadStatus::NothingApplicable),
            outcome("m3", DocumentReadStatus::CouldNotJudge),
        ],
    }))
    .unwrap_or_else(|e| panic!("a DocumentRead from JSON: {e}"));
    let sections = vec![
        SectionExtraction {
            section_id: "by-document".into(),
            enrichment_depth: EnrichmentDepth::Extracted,
            document_read: Some(read),
            ..Default::default()
        },
        SectionExtraction {
            section_id: "whole".into(),
            enrichment_depth: EnrichmentDepth::Extracted,
            ..Default::default()
        },
        SectionExtraction {
            section_id: "rules-only".into(),
            enrichment_depth: EnrichmentDepth::Structural,
            ..Default::default()
        },
    ];
    let r = ReadDocuments::from_sections(&sections);
    assert!(r.reads("by-document", "m1"));
    assert!(r.reads("by-document", "m2"));
    assert!(!r.reads("by-document", "m3"), "could not judge is no read");
    assert!(
        !r.reads("by-document", "m4"),
        "a document the reader was not given"
    );
    assert!(r.reads("whole", "m5"));
    assert!(
        !r.reads("rules-only", "m6"),
        "the rules' traversal is no read"
    );
}

/// A record no document's fields name (one a reader found in the text) was
/// searched in every document when the document reader read the corpus: it
/// looked for every declared kind in every window. Each counts as judged only
/// where the document reader judged it, so an unread or unjudged document
/// keeps the absence "not searched". With no document reader (a section read
/// whole by a reader that answers questions) it was searched nowhere.
#[test]
fn a_record_no_field_names_is_searched_wherever_the_document_reader_read() {
    use crate::enrichment::pipeline::atlas::{EnrichmentDepth, SectionExtraction};
    use crate::enrichment::pipeline::document_read::{DocumentRead, DocumentReadStatus};
    let row = |i: u64| EnrichmentChunkRow {
        id: i,
        content: format!("Passage {i}."),
        title: None,
        url: None,
        metadata_raw: None,
        source_doc_id: Some(format!("m{i}")),
    };
    let rows = [row(1), row(2), row(3), row(4)];
    let docs =
        SectionDocuments::from_chunk_rows([("s1", &[1u64, 2, 3][..]), ("s2", &[4u64][..])], &rows);
    let named = crate::enrichment::atlas::Participants::new();
    let read: DocumentRead = serde_json::from_value(json!({
        "contract_fingerprint": "c", "context_fingerprint": "x",
        "documents": [
            { "document_id": "m1", "status": DocumentReadStatus::Read },
            { "document_id": "m2", "status": DocumentReadStatus::NothingApplicable },
            { "document_id": "m3", "status": DocumentReadStatus::CouldNotJudge },
        ],
    }))
    .unwrap();
    let sections = vec![
        SectionExtraction {
            section_id: "s1".into(),
            enrichment_depth: EnrichmentDepth::Extracted,
            document_read: Some(read),
            ..Default::default()
        },
        // s2's window never came back: m4 is no read, and still searched for.
        SectionExtraction {
            section_id: "s2".into(),
            enrichment_depth: EnrichmentDepth::Structural,
            ..Default::default()
        },
    ];
    let scope = ReadScope::new(
        Some(&docs),
        &named,
        &ReadDocuments::from_sections(&sections),
    );
    let want: Vec<(String, bool)> = [("m1", true), ("m2", true), ("m3", false), ("m4", false)]
        .iter()
        .map(|(d, r)| (d.to_string(), *r))
        .collect();
    assert_eq!(scope.documents_of("hume"), want);
    assert_eq!(scope.searched(["hume", "chalmers"]), (4, 2));

    let question_reader = ReadDocuments::whole_sections(["s1".into(), "s2".into()].into());
    let scope = ReadScope::new(Some(&docs), &named, &question_reader);
    assert!(scope.documents_of("hume").is_empty());
    assert_eq!(scope.searched(["hume"]), (0, 0));
}

/// Stances kept apart (spec/ONTOLOGY.md 4.11): a kind read pair by pair may
/// declare which of its answer's values state the relation. A statement that
/// Ann works there states her row; one reporting she was offered the job and
/// turned it down, or quoting a rumour, keeps its stance on the claim and
/// states nothing: the row is not stated by it, and a pair no row holds is not
/// reported as read.
#[test]
fn only_a_stance_the_kind_declares_stating_states_a_relation() {
    let declaration = DECLARATION
        .replace(
            r#"  { name = "role", type = "text" },
]
"#,
            r#"  { name = "role", type = "text" },
  { name = "stance", type = "text", values = ["stated", "denied", "quoted"] },
]
pairs = { other = "employer", answer = "stance", states = ["stated"] }
"#,
        )
        .replace(
            "source = { file = \"registry.csv\", attributes = { domain = \"domain\" } }",
            "source = { metadata = [\"company\"], attributes = { domain = \"value\" } }",
        );
    let p = OntologyBlock {
        version: 1,
        body: toml::from_str(&declaration).unwrap(),
    }
    .policies()
    .unwrap();
    assert_eq!(
        statings(&p, "employs")
            .into_iter()
            .find(|s| s.kind == "works_at")
            .and_then(|s| s.stance),
        Some(("stance".into(), vec!["stated".into()]))
    );
    let claim = |id: &str, about: &str, at: &str, stance: &str| -> Claim {
        serde_json::from_value(json!({
            "id": id, "content": "Ann and the company", "discourse_act": "assert",
            "epistemic_status": "attributed", "scope": "universal", "subject": about,
            "claim_kind": "works_at", "enrichment_depth": "extracted",
            "attributes": { "employer": at, "stance": stance }
        }))
        .unwrap()
    };
    let relation = || -> Vec<Relation> {
        serde_json::from_value(json!([{
            "id": "relation-1", "label": "Ann employed", "participants": ["company-1", "person-1"],
            "relation_type": "employs", "section_range": { "start": "s1", "end": "s1" },
            "enrichment_depth": "structural", "attributes": {
                "__table_source": { "file": "staff.csv", "sha256": "ab", "rows": [1] } }
        }]))
        .unwrap()
    };
    let attest = |claims: &[Claim], relations: &mut Vec<Relation>| {
        attest_table_relations(
            &p,
            claims,
            relations,
            None,
            &Participants::new(),
            &ReadDocuments::default(),
        )
    };
    let mut kept_apart = relation();
    let report = attest(
        &[
            claim("denied", "person-1", "company-1", "denied"),
            claim("quoted", "person-1", "company-1", "quoted"),
            claim("elsewhere", "person-1", "company-2", "denied"),
        ],
        &mut kept_apart,
    );
    let r = &report.types["employs"];
    assert_eq!((r.stated, r.read_not_in_table, r.apart), (0, 0, 3));
    assert_eq!(
        kept_apart[0].attributes[ATTESTATION_ATTRIBUTE]["by"],
        json!([])
    );
    let mut stated = relation();
    let report = attest(
        &[
            claim("stated", "person-1", "company-1", "stated"),
            claim("denied", "person-1", "company-1", "denied"),
        ],
        &mut stated,
    );
    assert_eq!(report.types["employs"].stated, 1);
    assert_eq!(
        stated[0].attributes[ATTESTATION_ATTRIBUTE]["by"],
        json!(["stated"])
    );
}
