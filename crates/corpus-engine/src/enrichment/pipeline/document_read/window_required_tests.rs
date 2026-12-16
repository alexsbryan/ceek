//! A statement kind's required fields (`required = ["change"]`): the
//! statement is not one without them. A read statement lacking one is refused;
//! a document that names no record a required reference could land on is not
//! offered the kind; a window where no document is offered any kind is not
//! asked at all. Failing input, named: the llama.cpp CUDA slice (2026-11-19).
//! - 215 of its 376 windows held no document naming a record of the other
//!   type, so no fix link could be grounded there, and each was read anyway,
//!   about 3.6 minutes a window on Flash.
//! - A reporter's "I can confirm it, even though I get a different error
//!   message." was read as a fix_statement with no change.
//!
//! The operator's frame act, 2026-11-19.

use serde_json::json;

use super::super::tests::{input_chapter, row, scripted};
use super::super::{parse_response, validate_and_stamp, DocumentReadStatus};
use super::read;
use crate::recipe_ontology::OntologyBlock;

const TRACKER: &str = r#"
[[types]]
name = "issue"
kind = "entity"
attributes = [{ name = "number", type = "text" }]
identity = ["number"]
source = { metadata = ["issue_number"], attributes = { number = "value" } }

[[types]]
name = "change"
kind = "entity"
attributes = [{ name = "handle", type = "text" }, { name = "name", type = "text" }]
identity = ["handle"]
source = { metadata = ["change_names"], attributes = { handle = "address", name = "display_name" } }

[[types]]
name = "fix_statement"
kind = "claim"
force = "assertive"
subject = "issue"
description = "A statement in an issue's thread that a change fixes the issue."
attributes = [{ name = "change", type = "ref", of = "change" }]
required = ["change"]
offer_where_grounded = true
"#;

/// `TRACKER` without the offering gate (`offer_where_grounded`): `required`
/// alone, as the operator's Alteration of 2026-12-01 leaves it.
fn refusing_only() -> String {
    TRACKER.replace("offer_where_grounded = true\n", "")
}

fn policies(body: &str) -> crate::enrichment::ontology::OntologyPolicies {
    OntologyBlock {
        version: 1,
        body: toml::from_str(body).unwrap(),
    }
    .policies()
    .unwrap()
}

const PR: &str = "CUDA: enable FA for Pascal.";
const CONFIRM: &str =
    "It crashes on start. I can confirm it, even though I get a different error message.";
const FIXED: &str = "Should be fixed by #9581.";

fn pr() -> corpus_index::index::EnrichmentChunkRow {
    row(
        1,
        "change-9581",
        PR,
        r#"{"change_names":["9581 <9581@changes.test>"]}"#,
    )
}
fn confirm() -> corpus_index::index::EnrichmentChunkRow {
    row(2, "issue-9580-c1", CONFIRM, r#"{"issue_number":"9580"}"#)
}
fn fixed() -> corpus_index::index::EnrichmentChunkRow {
    row(3, "issue-9580-c2", FIXED, r#"{"issue_number":"9580"}"#)
}

/// A statement written without its required field is refused, with the field
/// named; one that has it stands.
#[tokio::test]
async fn a_statement_without_its_required_field_is_refused() {
    let policies = policies(TRACKER);
    let chapter = input_chapter(&[pr(), confirm(), fixed()]);
    let answer = json!({
        "particulars": [
            {"ref": "i1", "type": "issue", "name": "9580", "fields": {}},
            {"ref": "c1", "type": "change", "name": "9581", "fields": {}}],
        "claims": [
            {"kind": "fix_statement", "about": "i1", "document": "d2",
             "quote": "I can confirm it, even though I get a different error message.", "fields": {}},
            {"kind": "fix_statement", "about": "i1", "document": "d3", "quote": FIXED,
             "fields": {"change": "c1"}}]});
    let (infer, _) = scripted(vec![answer]);
    let raw = read(&chapter, &policies, &Default::default(), &infer)
        .await
        .unwrap();
    let mut extraction = parse_response(&raw, &policies)
        .unwrap()
        .section_extraction
        .unwrap();
    validate_and_stamp(&chapter, &policies, &mut extraction).unwrap();
    let read = extraction.document_read.as_ref().unwrap();
    let confirm = read
        .documents
        .iter()
        .find(|d| d.document_id.contains("c1"))
        .unwrap();
    assert!(confirm.claims.is_empty(), "{confirm:?}");
    assert!(
        confirm
            .refused
            .iter()
            .any(|r| r.reason.contains("required field `change`")),
        "{:?}",
        confirm.refused
    );
    let fixed = read
        .documents
        .iter()
        .find(|d| d.document_id.contains("c2"))
        .unwrap();
    assert_eq!(fixed.claims.len(), 1, "{fixed:?}");
}

/// A document that names no record its required reference could land on is
/// not offered the kind; one whose text names one is.
#[tokio::test]
async fn a_kind_is_offered_only_where_its_required_reference_can_land() {
    let policies = policies(TRACKER);
    let chapter = input_chapter(&[pr(), confirm(), fixed()]);
    let (infer, seen) = scripted(vec![json!({"particulars": [], "claims": []})]);
    read(&chapter, &policies, &Default::default(), &infer)
        .await
        .unwrap();
    let prompt = &seen.lock().unwrap()[0].user;
    let block = |text: &str| {
        let at = prompt
            .find(text)
            .unwrap_or_else(|| panic!("{text:?} not shown:\n{prompt}"));
        let start = prompt[..at].rfind("=== ").unwrap();
        prompt[start..at].to_string()
    };
    assert!(
        block("I can confirm it").contains("States only: none of the statement kinds"),
        "{prompt}"
    );
    assert!(!block(FIXED).contains("States only: none"), "{prompt}");
}

/// A window where no document names a record any required reference could
/// land on is not asked: the model is never called, and each document is
/// reported as not read, with why.
#[tokio::test]
async fn a_window_with_nothing_to_ground_is_not_asked() {
    let policies = policies(TRACKER);
    let chapter = input_chapter(&[confirm()]);
    let (infer, seen) = scripted(vec![]);
    let raw = read(&chapter, &policies, &Default::default(), &infer)
        .await
        .unwrap();
    assert!(seen.lock().unwrap().is_empty(), "the model was asked");
    let mut extraction = parse_response(&raw, &policies)
        .unwrap()
        .section_extraction
        .unwrap();
    validate_and_stamp(&chapter, &policies, &mut extraction).unwrap();
    let read = extraction.document_read.as_ref().unwrap();
    let [d] = read.documents.as_slice() else {
        panic!("{:?}", read.documents)
    };
    assert_eq!(d.status, DocumentReadStatus::NotRead, "{d:?}");
    assert!(
        d.reason.as_deref().unwrap_or_default().contains("required"),
        "{d:?}"
    );
}

/// Without `offer_where_grounded`, `required` only refuses (the operator's
/// Alteration of 2026-12-01): a window where no document names a record the
/// required reference could land on is asked all the same, every document is
/// offered the kind, and a statement read without its required field is still
/// refused. Gated, rung 8 attempt 4's registration found about 120 of 376
/// windows would go unasked, their documents not read against a coverage cap
/// of 12.
#[tokio::test]
async fn without_the_offering_gate_required_only_refuses() {
    let policies = policies(&refusing_only());
    let chapter = input_chapter(&[confirm()]);
    let answer = json!({
        "particulars": [{"ref": "i1", "type": "issue", "name": "9580", "fields": {}}],
        "claims": [{"kind": "fix_statement", "about": "i1", "document": "d1",
                    "quote": "I can confirm it, even though I get a different error message.",
                    "fields": {}}]});
    let (infer, seen) = scripted(vec![answer]);
    let raw = read(&chapter, &policies, &Default::default(), &infer)
        .await
        .unwrap();
    let prompt = &seen.lock().unwrap()[0].user;
    assert!(!prompt.contains("States only: none"), "{prompt}");
    let mut extraction = parse_response(&raw, &policies)
        .unwrap()
        .section_extraction
        .unwrap();
    validate_and_stamp(&chapter, &policies, &mut extraction).unwrap();
    let read = extraction.document_read.as_ref().unwrap();
    let [d] = read.documents.as_slice() else {
        panic!("{:?}", read.documents)
    };
    assert_ne!(d.status, DocumentReadStatus::NotRead, "{d:?}");
    assert!(d.claims.is_empty(), "{d:?}");
    assert!(
        d.refused
            .iter()
            .any(|r| r.reason.contains("required field `change`")),
        "{:?}",
        d.refused
    );
}

/// `offer_where_grounded` gates on the required references, so a kind that
/// declares it with no `required` is refused at load.
#[test]
fn the_offering_gate_without_required_is_refused_at_load() {
    let body = TRACKER.replace("required = [\"change\"]\n", "");
    let v = crate::enrichment::ontology::validate_block(&OntologyBlock {
        version: 1,
        body: toml::from_str(&body).unwrap(),
    });
    assert!(
        v.errors.iter().any(|e| e.contains("offer_where_grounded")),
        "{:?}",
        v.errors
    );
}

/// A required field must be one of the kind's attributes.
#[test]
fn a_required_field_the_kind_does_not_declare_is_refused_at_load() {
    let body = TRACKER.replace(r#"required = ["change"]"#, r#"required = ["fix"]"#);
    let v = crate::enrichment::ontology::validate_block(&OntologyBlock {
        version: 1,
        body: toml::from_str(&body).unwrap(),
    });
    assert!(
        v.errors
            .iter()
            .any(|e| e.contains("required") && e.contains("`fix`")),
        "{:?}",
        v.errors
    );
    let ok = crate::enrichment::ontology::validate_block(&OntologyBlock {
        version: 1,
        body: toml::from_str(TRACKER).unwrap(),
    });
    assert!(
        !ok.errors.iter().any(|e| e.contains("required")),
        "{:?}",
        ok.errors
    );
}

/// A recipe that declares no required field serializes as before: the atlas's
/// recorded ontology is byte-identical.
#[test]
fn no_required_field_writes_no_key() {
    let body = refusing_only().replace(r#"required = ["change"]"#, "");
    let p = policies(&body);
    let v = serde_json::to_value(&p.shape.types).unwrap();
    assert!(!v.to_string().contains("\"required\""), "{v}");
}

/// A name most documents use as a word evidences nothing: a change named
/// `3` does not make "Step 3 failed again." name it. Over a run of 25
/// documents, 24 say "3", so the comment's window is not asked. In the
/// llama.cpp slice, issues 1, 2 and 4 were named as words in 916, 711 and 671
/// of its 2,695 documents, and change names minted from prose ("3", "20") in
/// 576 and 276: the gate skipped 10 of 376 windows where a reference by a
/// distinctive name skips about 120, with every text-stated key link still
/// offered (2026-11-19).
#[tokio::test]
async fn a_name_most_documents_say_grounds_nothing() {
    let policies = policies(TRACKER);
    let mut rows = vec![row(
        1,
        "change-3",
        "Refactor the loader.",
        r#"{"change_names":["3 <3@changes.test>"]}"#,
    )];
    for n in 2..=25u64 {
        rows.push(row(
            n,
            &format!("issue-9580-c{n}"),
            "Step 3 failed again.",
            r#"{"issue_number":"9580"}"#,
        ));
    }
    let all = input_chapter(&rows);
    let classes = super::super::LineClasses::of(all.source_documents.iter(), &policies);
    let chapter = input_chapter(&rows[1..2]);
    let (infer, seen) = scripted(vec![json!({"particulars": [], "claims": []})]);
    read(&chapter, &policies, &classes, &infer).await.unwrap();
    assert!(
        seen.lock().unwrap().is_empty(),
        "a window whose only name is one most documents say was asked"
    );
}

/// A key a type declares that the declaration does not read is named at
/// load, as an unknown block key is (a warning: it is ignored): before `required` existed, `required = ["change"]` loaded and
/// did nothing (2026-11-19), and so would any misspelt key (`requried`).
#[test]
fn a_key_the_declaration_does_not_read_is_refused_at_load() {
    let body = TRACKER.replace("required = ", "requried = ");
    let v = crate::enrichment::ontology::validate_block(&OntologyBlock {
        version: 1,
        body: toml::from_str(&body).unwrap(),
    });
    assert!(
        v.warnings.iter().any(|e| e.contains(".requried`")),
        "{:?}",
        v.warnings
    );
    let ok = crate::enrichment::ontology::validate_block(&OntologyBlock {
        version: 1,
        body: toml::from_str(TRACKER).unwrap(),
    });
    assert!(
        !ok.warnings.iter().any(|e| e.contains("does not read")),
        "{:?}",
        ok.warnings
    );
}

/// The gate reads a spaced name within one sentence, as the grounding rule
/// does (2013ca01): "Birch. Hall" names no "Birch Hall", so a window whose
/// only such words cross a full stop is not asked. Joined across it, the gate
/// paid for reads the grounding rule then refused (oc-gjdisu, 2026-11-19).
#[tokio::test]
async fn a_spaced_name_is_read_within_one_sentence() {
    let policies = policies(TRACKER);
    let rows = [
        row(
            1,
            "change-bh",
            "Refactor the loader.",
            r#"{"change_names":["Birch Hall <bh@changes.test>"]}"#,
        ),
        row(
            2,
            "issue-9580-c1",
            "We ordered from Birch. Hall was closed.",
            r#"{"issue_number":"9580"}"#,
        ),
    ];
    let all = input_chapter(&rows);
    let classes = super::super::LineClasses::of(all.source_documents.iter(), &policies);
    let chapter = input_chapter(&rows[1..]);
    let (infer, seen) = scripted(vec![json!({"particulars": [], "claims": []})]);
    read(&chapter, &policies, &classes, &infer).await.unwrap();
    assert!(
        seen.lock().unwrap().is_empty(),
        "a name joined across a full stop opened the window"
    );
    // Within one sentence it does.
    let rows2 = [
        rows[0].clone(),
        row(
            3,
            "issue-9580-c2",
            "Birch Hall fixed it for us.",
            r#"{"issue_number":"9580"}"#,
        ),
    ];
    let all2 = input_chapter(&rows2);
    let classes2 = super::super::LineClasses::of(all2.source_documents.iter(), &policies);
    let chapter2 = input_chapter(&rows2[1..]);
    let (infer2, seen2) = scripted(vec![json!({"particulars": [], "claims": []})]);
    read(&chapter2, &policies, &classes2, &infer2)
        .await
        .unwrap();
    assert_eq!(
        seen2.lock().unwrap().len(),
        1,
        "a name within a sentence did not open the window"
    );
}

/// An attribute's key the declaration does not read is named too: a
/// misspelt `descripton` is not a description.
#[test]
fn an_attribute_key_the_declaration_does_not_read_is_named() {
    let body = TRACKER.replace(
        r#"{ name = "change", type = "ref", of = "change" }"#,
        r#"{ name = "change", type = "ref", of = "change", descripton = "the fix" }"#,
    );
    assert!(body.contains("descripton"));
    let v = crate::enrichment::ontology::validate_block(&OntologyBlock {
        version: 1,
        body: toml::from_str(&body).unwrap(),
    });
    assert!(
        v.warnings.iter().any(|e| e.contains(".descripton`")),
        "{:?}",
        v.warnings
    );
}

/// A statement about a record its document's fields name needs no particular:
/// `about` may give the candidate's name. In chunk 0 of the llama.cpp slice,
/// all 20 particulars of its first three windows were copies of records named
/// beside their documents, 61% of the answers' characters (2026-11-19).
#[tokio::test]
async fn a_statement_about_a_named_record_needs_no_particular() {
    let policies = policies(TRACKER);
    let chapter = input_chapter(&[pr(), fixed()]);
    let answer = json!({
        "particulars": [],
        "claims": [{"kind": "fix_statement", "about": "9580", "document": "d2", "quote": FIXED,
                    "fields": {"change": "9581"}}]});
    let (infer, _) = scripted(vec![answer]);
    let raw = read(&chapter, &policies, &Default::default(), &infer)
        .await
        .unwrap();
    let mut extraction = parse_response(&raw, &policies)
        .unwrap()
        .section_extraction
        .unwrap();
    validate_and_stamp(&chapter, &policies, &mut extraction).unwrap();
    let read = extraction.document_read.as_ref().unwrap();
    let fixed = read
        .documents
        .iter()
        .find(|d| d.document_id.contains("c2"))
        .unwrap();
    let [claim] = fixed.claims.as_slice() else {
        panic!("one claim kept: {fixed:?}")
    };
    assert_eq!(claim.subject_name, "9580", "{claim:?}");
    assert!(
        matches!(&claim.fields["change"], super::super::DocumentReadField::Supported { value, .. } if value.to_string().contains("9581")),
        "{:?}",
        claim.fields
    );
}

/// The reader is told once that a record named beside a document needs no
/// particular, however many types are named there (oc-gjdisu: one place, one
/// test).
#[tokio::test]
async fn the_named_record_rule_is_stated_once() {
    let body = format!(
        "{TRACKER}\n[[types]]\nname = \"closes\"\nkind = \"claim\"\nforce = \"assertive\"\n\
         subject = \"change\"\ndescription = \"A pull request says it fixes an issue.\"\n\
         attributes = [{{ name = \"issue\", type = \"ref\", of = \"issue\" }}]\n"
    );
    let policies = policies(&body);
    let chapter = input_chapter(&[pr(), fixed()]);
    let (infer, seen) = scripted(vec![json!({"particulars": [], "claims": []})]);
    read(&chapter, &policies, &Default::default(), &infer)
        .await
        .unwrap();
    let prompt = &seen.lock().unwrap()[0].user;
    assert_eq!(
        prompt
            .matches("need not be written in `particulars`")
            .count(),
        1,
        "{prompt}"
    );
}

/// A particular of a metadata-sourced type whose identity field gives a
/// candidate's name, not its identity, is the candidate: the reader wrote
/// change 18433 as `handle: "18433"` beside "Named here: change
/// 18433@changes.llama.invalid (18433)", RESOLVE matched no record, and both
/// of the change's closes statements lost their subject (chunk 0b, llama.cpp
/// slice, 2026-11-19). A reference field already lands on a candidate by name
/// (`window_refs`); a particular's identity now does too.
#[tokio::test]
async fn a_particular_named_by_its_candidates_name_is_the_candidate() {
    let body = format!(
        "{TRACKER}\n[[types]]\nname = \"closes\"\nkind = \"claim\"\nforce = \"assertive\"\n\
         subject = \"change\"\ndescription = \"A pull request says it fixes an issue.\"\n\
         attributes = [{{ name = \"issue\", type = \"ref\", of = \"issue\" }}]\n"
    );
    let policies = policies(&body);
    let text = "This PR fixes #9580.";
    let chapter = input_chapter(&[row(
        1,
        "change-9581",
        text,
        r#"{"change_names":["9581 <9581@changes.test>"],"issue_number":"9580"}"#,
    )]);
    let answer = json!({
        "particulars": [
            {"ref": "c1", "type": "change", "name": "9581",
             "fields": {"handle": [{"value": "9581", "quote": "change 9581@changes.test (9581)"}]}}],
        "claims": [{"kind": "closes", "about": "c1", "document": "d1", "quote": text,
                    "fields": {"issue": "9580"}}]});
    let (infer, _) = scripted(vec![answer]);
    let raw = read(&chapter, &policies, &Default::default(), &infer)
        .await
        .unwrap();
    let mut extraction = parse_response(&raw, &policies)
        .unwrap()
        .section_extraction
        .unwrap();
    validate_and_stamp(&chapter, &policies, &mut extraction).unwrap();
    let read = extraction.document_read.as_ref().unwrap();
    let [d] = read.documents.as_slice() else {
        panic!("{:?}", read.documents)
    };
    let [claim] = d.claims.as_slice() else {
        panic!("one claim: {d:?}")
    };
    assert!(
        matches!(&claim.subject_fields.get("handle"), Some(super::super::DocumentReadField::Supported { value, .. }) if value.to_string().contains("9581@changes.test")),
        "{:?}",
        claim.subject_fields
    );
}

/// A key the declaration does not read is named wherever it sits in the
/// block, not only on a type or an attribute: a misspelt key of the `change`
/// table (`documnet`) loads silently otherwise, and the reader then runs
/// without the document fields it declares.
#[test]
fn a_block_table_key_the_declaration_does_not_read_is_named() {
    let body = format!("{TRACKER}\n[change]\ndocumnet = {{ id = \"id\" }}\n");
    let v = crate::enrichment::ontology::validate_block(&OntologyBlock {
        version: 1,
        body: toml::from_str(&body).unwrap(),
    });
    assert!(
        v.warnings.iter().any(|e| e.contains("change.documnet`")),
        "{:?}",
        v.warnings
    );
}

/// A window whose every document its kinds' `documents` filters refuse is not
/// asked either, though no kind declares a required reference: a kind read
/// only by its rules is not the reader's, so a window of rule-read lines
/// alone costs no call (congress-trades-119, 2026-12-08: 878 of 2,430
/// windows). A window with one admitted document is asked.
#[tokio::test]
async fn a_window_its_filters_admit_nothing_of_is_not_asked() {
    let policies = policies(
        r#"
[[types]]
name = "issue"
kind = "entity"
identity_criterion = "The same issue."

[[types]]
name = "remark"
kind = "claim"
force = "assertive"
subject = "issue"
documents = { kind = ["speech"] }
"#,
    );
    let trade = row(
        1,
        "t1",
        "A purchase of NVIDIA, line 1.",
        r#"{"kind":"trade"}"#,
    );
    let (infer, seen) = scripted(vec![]);
    let raw = read(
        &input_chapter(&[trade.clone()]),
        &policies,
        &Default::default(),
        &infer,
    )
    .await
    .unwrap();
    assert!(seen.lock().unwrap().is_empty(), "the model was asked");
    let mut extraction = parse_response(&raw, &policies)
        .unwrap()
        .section_extraction
        .unwrap();
    validate_and_stamp(&input_chapter(&[trade.clone()]), &policies, &mut extraction).unwrap();
    let [d] = extraction
        .document_read
        .as_ref()
        .unwrap()
        .documents
        .as_slice()
    else {
        panic!("{raw}")
    };
    // A document no kind admits has nothing applicable: judged, not unread.
    assert_eq!(d.status, DocumentReadStatus::NothingApplicable, "{d:?}");
    let speech = row(2, "s1", "Medicaid saves lives.", r#"{"kind":"speech"}"#);
    let (infer, seen) = scripted(vec![json!({"particulars": [], "claims": []})]);
    read(
        &input_chapter(&[trade, speech]),
        &policies,
        &Default::default(),
        &infer,
    )
    .await
    .unwrap();
    assert_eq!(
        seen.lock().unwrap().len(),
        1,
        "a window with an admitted document is asked"
    );
}
