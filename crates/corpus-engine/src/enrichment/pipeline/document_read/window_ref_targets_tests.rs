//! A type a reference targets that nothing else records is decided by name
// ported from commonwealth-ai ingest/crates/corpus-engine/src/enrichment/pipeline/document_read/window_ref_targets_tests.rs@4b029d3d0
//! (`recipe_ontology::resolve_defaults`): the window names its particulars
//! and sends each to RESOLVE as a statement of its own.

use serde_json::json;

use super::super::tests::{input_chapter, row, scripted};
use super::super::{parse_response, validate_and_stamp, DocumentReadField};
use super::read;
use crate::recipe_ontology::OntologyBlock;

/// 02-contracts n1: `owner` refers to the base kind `person`, undeclared.
const CONTRACTS: &str = r#"
[[types]]
name = "contract"
kind = "entity"
description = "An agreement with a counterparty."
identity_criterion = "Two mentions are one contract when they name the same agreement."

[[types]]
name = "signed"
kind = "claim"
force = "assertive"
subject = "contract"
description = "A contract is signed."
attributes = [{ name = "owner", type = "ref", of = "person", description = "Who owns it on our side." }]
"#;

const LINE: &str = "Dana Reyes signed the MSA for us.";

/// Failing input, named: 02-contracts n1. The window named Dana Reyes as a
/// `person` and dropped her ("no statement kind is about this type"), so
/// `owner` named no record. With `person` decided by name, the prompt lists
/// it with the default criterion, and she is sent to RESOLVE on the line that
/// names her.
#[tokio::test]
async fn a_referenced_person_is_named_and_sent_to_resolve() {
    let policies = OntologyBlock {
        version: 1,
        body: toml::from_str(CONTRACTS).unwrap(),
    }
    .policies()
    .unwrap();
    let chapter = input_chapter(&[row(1, "doc-a", LINE, r#"{"author":"ana"}"#)]);
    let answer = json!({
        "particulars": [
            {"ref": "p1", "type": "contract", "name": "the MSA", "fields": {}},
            {"ref": "p2", "type": "person", "name": "Dana Reyes", "fields": {}}],
        "claims": [{"kind": "signed", "about": "p1", "document": "d1", "quote": LINE,
                    "fields": {"owner": "p2"}}]});
    let (infer, seen) = scripted(vec![answer]);
    let raw = read(&chapter, &policies, &Default::default(), &infer)
        .await
        .unwrap();
    let mut extraction = parse_response(&raw, &policies)
        .unwrap()
        .section_extraction
        .unwrap();
    validate_and_stamp(&chapter, &policies, &mut extraction).unwrap();

    let prompt = &seen.lock().unwrap()[0];
    assert!(
        prompt.user.contains(
            "- person: A person the statements refer to.\n  Same person when: Two mentions are \
             one person when they name the same person, however the name is written."
        ),
        "{}",
        prompt.user
    );
    let read = extraction.document_read.as_ref().unwrap();
    let [a] = read.documents.as_slice() else {
        panic!("one outcome: {:?}", read.documents)
    };
    assert!(
        matches!(&a.claims[0].fields["owner"], DocumentReadField::Supported { value, .. } if value == "Dana Reyes"),
        "{:?}",
        a.claims[0].fields
    );
    let [dana] = a.particulars.as_slice() else {
        panic!("one particular sent: {:?}", a.particulars)
    };
    assert_eq!(
        (dana.subject_type.as_str(), dana.subject_name.as_str()),
        ("person", "Dana Reyes")
    );
    assert_eq!(dana.evidence, LINE);
}

/// A reference field is grounded only by its claim's own passage. The llama.cpp
/// slice read "fixed by change 3" from "- with `your patch` merged with ...":
/// the `3` was a declared name the document carried (a gdb frame, `#3 0x...`),
/// so its evidence lay in metadata, not in the sentence. The field is refused
/// (unknown, with the reason) and the claim stands; a reference the passage
/// does name is kept. As in that read, the value is a name only the document's
/// metadata declares (`people`), not a particular's label: a label reads with
/// the quote as its evidence, as a pronoun the reader resolves must. The
/// operator's rule, 2026-11-18.
#[tokio::test]
async fn a_reference_the_passage_does_not_name_is_refused_and_the_claim_stands() {
    let policies = OntologyBlock {
        version: 1,
        body: toml::from_str(CONTRACTS).unwrap(),
    }
    .policies()
    .unwrap();
    let body = "We signed the MSA. Dana Reyes signed the NDA.";
    let chapter = input_chapter(&[row(
        1,
        "doc-a",
        body,
        r#"{"author":"ana","people":["Lee Park"]}"#,
    )]);
    let answer = json!({
        "particulars": [
            {"ref": "p1", "type": "contract", "name": "the MSA", "fields": {}},
            {"ref": "p2", "type": "person", "name": "Lee Park", "fields": {}},
            {"ref": "p3", "type": "contract", "name": "the NDA", "fields": {}},
            {"ref": "p4", "type": "person", "name": "Dana Reyes", "fields": {}}],
        "claims": [
            {"kind": "signed", "about": "p1", "document": "d1", "quote": "We signed the MSA.",
             "fields": {"owner": "Lee Park"}},
            {"kind": "signed", "about": "p3", "document": "d1", "quote": "Dana Reyes signed the NDA.",
             "fields": {"owner": "p4"}}]});
    let (infer, _seen) = scripted(vec![answer]);
    let raw = read(&chapter, &policies, &Default::default(), &infer)
        .await
        .unwrap();
    let mut extraction = parse_response(&raw, &policies)
        .unwrap()
        .section_extraction
        .unwrap();
    validate_and_stamp(&chapter, &policies, &mut extraction).unwrap();
    let read = extraction.document_read.as_ref().unwrap();
    let [a] = read.documents.as_slice() else {
        panic!("one outcome: {:?}", read.documents)
    };
    let owner = |quote: &str| {
        a.claims
            .iter()
            .find(|c| c.evidence == quote)
            .unwrap_or_else(|| panic!("the claim on {quote:?} stands: {:?}", a.claims))
            .fields["owner"]
            .clone()
    };
    assert!(
        matches!(owner("We signed the MSA."), DocumentReadField::Unknown { ref reason } if reason.contains("not named in the claim's quote")),
        "a reference only metadata carries is refused: {:?}",
        owner("We signed the MSA.")
    );
    assert!(
        matches!(owner("Dana Reyes signed the NDA."), DocumentReadField::Supported { ref value, .. } if value == "Dana Reyes"),
        "a reference the passage names is kept: {:?}",
        owner("Dana Reyes signed the NDA.")
    );
}

/// The fourth case (oc-gjdisu): a quote that names a DIFFERENT record of the
/// referenced type does not ground the reference. "Bayside quoted the job."
/// names the firm Bayside; a reading of `party` as Away Corp, through the
/// sender the document declares, has its evidence outside the quote and none
/// of Away Corp's names in it, so it is refused, however many firms the quote
/// names.
#[tokio::test]
async fn a_quote_naming_another_record_of_the_type_does_not_ground_the_reference() {
    let ontology = crate::recipe_ontology::OntologyBlock {
        version: 1,
        body: toml::from_str(
            r#"
[[types]]
name = "firm"
kind = "entity"
identity_criterion = "same firm"

[[types]]
name = "job"
kind = "entity"
identity_criterion = "same job"

[[types]]
name = "note"
kind = "claim"
force = "assertive"
subject = "job"
attributes = [{ name = "party", type = "ref", of = "firm" }]
"#,
        )
        .unwrap(),
    };
    let policies = ontology.policies().unwrap();
    let chapter = input_chapter(&[row(
        1,
        "doc-a",
        "Bayside quoted the job.",
        r#"{"sender": "Ann <ann@away.example>"}"#,
    )]);
    let answer = json!({
        "particulars": [
            {"ref": "p1", "type": "job", "name": "the job", "fields": {}},
            {"ref": "p2", "type": "firm", "name": "Away Corp", "other_names": ["Ann"], "fields": {}},
            {"ref": "p3", "type": "firm", "name": "Bayside", "fields": {}}],
        "claims": [
            {"kind": "note", "about": "p1", "document": "d1", "quote": "Bayside quoted the job.",
             "fields": {"party": "Away Corp"}}]});
    let (infer, _seen) = scripted(vec![answer]);
    let raw = read(&chapter, &policies, &Default::default(), &infer)
        .await
        .unwrap();
    let mut extraction = parse_response(&raw, &policies)
        .unwrap()
        .section_extraction
        .unwrap();
    validate_and_stamp(&chapter, &policies, &mut extraction).unwrap();
    let read = extraction.document_read.as_ref().unwrap();
    let party = &read.documents[0].claims[0].fields["party"];
    assert!(
        matches!(party, DocumentReadField::Unknown { reason } if reason.contains("not named in the claim's quote")),
        "a co-typed name in the quote does not ground a reading of another firm: {party:?}"
    );
}

/// A quote names a person by family name: "MS. PARK signed the MSA." grounds a
/// reference to Lee Park, as "MR. JUSTICE STEWART delivered the opinion"
/// grounds one to Potter Stewart. Court's reader writes its justices that way
/// (365 vote readings checked in isolation: the whole name alone would have
/// refused 216, most of them plainly grounded).
#[tokio::test]
async fn a_family_name_in_the_quote_grounds_the_reference() {
    let policies = OntologyBlock {
        version: 1,
        body: toml::from_str(CONTRACTS).unwrap(),
    }
    .policies()
    .unwrap();
    let body = "MS. PARK signed the MSA.";
    let chapter = input_chapter(&[row(
        1,
        "doc-a",
        body,
        r#"{"author":"ana","people":["Lee Park"]}"#,
    )]);
    let answer = json!({
        "particulars": [{"ref": "p1", "type": "contract", "name": "the MSA", "fields": {}}],
        "claims": [{"kind": "signed", "about": "p1", "document": "d1", "quote": body,
                    "fields": {"owner": "Lee Park"}}]});
    let (infer, _seen) = scripted(vec![answer]);
    let raw = read(&chapter, &policies, &Default::default(), &infer)
        .await
        .unwrap();
    let mut extraction = parse_response(&raw, &policies)
        .unwrap()
        .section_extraction
        .unwrap();
    validate_and_stamp(&chapter, &policies, &mut extraction).unwrap();
    let owner = &extraction.document_read.as_ref().unwrap().documents[0].claims[0].fields["owner"];
    assert!(
        matches!(owner, DocumentReadField::Supported { value, .. } if value == "Lee Park"),
        "the family name in the quote grounds it: {owner:?}"
    );
}

/// A name the document itself declares for the same record grounds the
/// reference. The paper names Burger "The Chief Justice" (its `people` give
/// that name to warren.e.burger@..., by the case's term), and "MR. JUSTICE
/// WHITE, with whom THE CHIEF JUSTICE ... join, dissenting." grounds a
/// reading of Burger though the quote never says "Burger". 11 of court's true
/// votes were refused without it (FINDINGS §42).
#[tokio::test]
async fn a_name_the_document_declares_for_the_record_grounds_the_reference() {
    let ontology = crate::recipe_ontology::OntologyBlock {
        version: 1,
        body: toml::from_str(
            r#"
[[types]]
name = "person"
kind = "entity"
attributes = [{ name = "handle", type = "text" }, { name = "name", type = "text" }]
identity = ["handle"]
source = { metadata = ["people"], attributes = { handle = "address", name = "display_name" } }

[[types]]
name = "case"
kind = "entity"
identity_criterion = "same case"

[[types]]
name = "vote"
kind = "claim"
force = "assertive"
subject = "case"
attributes = [{ name = "justice", type = "ref", of = "person" }]
"#,
        )
        .unwrap(),
    };
    let policies = ontology.policies().unwrap();
    let line = "MR. JUSTICE WHITE, with whom THE CHIEF JUSTICE joins, dissenting.";
    // Burger first: the reference must be grounded by Burger's own names, not
    // by whoever the field lists first.
    let people = r#""Warren E. Burger" <warren.e.burger@justice.example>, "The Chief Justice" <warren.e.burger@justice.example>, "Byron R. White" <byron.r.white@justice.example>"#;
    let meta = json!({"author": "", "people": people}).to_string();
    let chapter = input_chapter(&[row(1, "doc-a", line, &meta)]);
    let answer = json!({
        "particulars": [{"ref": "p1", "type": "case", "name": "the case", "fields": {}}],
        "claims": [{"kind": "vote", "about": "p1", "document": "d1", "quote": line,
                    "fields": {"justice": "Warren E. Burger"}}]});
    let (infer, _seen) = scripted(vec![answer]);
    let raw = read(&chapter, &policies, &Default::default(), &infer)
        .await
        .unwrap();
    let mut extraction = parse_response(&raw, &policies)
        .unwrap()
        .section_extraction
        .unwrap();
    validate_and_stamp(&chapter, &policies, &mut extraction).unwrap();
    let justice =
        &extraction.document_read.as_ref().unwrap().documents[0].claims[0].fields["justice"];
    assert!(
        matches!(justice, DocumentReadField::Supported { value, .. } if value.as_str().is_some_and(|v| v.contains("burger"))),
        "the document's own name for Burger grounds it: {justice:?}"
    );
}

/// Another person's name in the quote does not ground the reference. Court's
/// person evidence is the document's whole `people` field, so a check that
/// took its first name grounded a reading of Burger by "WHITE", the first
/// person listed. Only the names the field gives the reference's own address
/// count.
#[tokio::test]
async fn another_persons_name_in_the_field_does_not_ground_the_reference() {
    let ontology = crate::recipe_ontology::OntologyBlock {
        version: 1,
        body: toml::from_str(
            r#"
[[types]]
name = "person"
kind = "entity"
attributes = [{ name = "handle", type = "text" }, { name = "name", type = "text" }]
identity = ["handle"]
source = { metadata = ["people"], attributes = { handle = "address", name = "display_name" } }

[[types]]
name = "case"
kind = "entity"
identity_criterion = "same case"

[[types]]
name = "vote"
kind = "claim"
force = "assertive"
subject = "case"
attributes = [{ name = "justice", type = "ref", of = "person" }]
"#,
        )
        .unwrap(),
    };
    let policies = ontology.policies().unwrap();
    let line = "MR. JUSTICE WHITE dissents.";
    let people = r#""Byron R. White" <byron.r.white@justice.example>, "Warren E. Burger" <warren.e.burger@justice.example>"#;
    let meta = json!({"author": "", "people": people}).to_string();
    let chapter = input_chapter(&[row(1, "doc-a", line, &meta)]);
    let answer = json!({
        "particulars": [{"ref": "p1", "type": "case", "name": "the case", "fields": {}}],
        "claims": [{"kind": "vote", "about": "p1", "document": "d1", "quote": line,
                    "fields": {"justice": "Warren E. Burger"}}]});
    let (infer, _seen) = scripted(vec![answer]);
    let raw = read(&chapter, &policies, &Default::default(), &infer)
        .await
        .unwrap();
    let mut extraction = parse_response(&raw, &policies)
        .unwrap()
        .section_extraction
        .unwrap();
    validate_and_stamp(&chapter, &policies, &mut extraction).unwrap();
    let justice =
        &extraction.document_read.as_ref().unwrap().documents[0].claims[0].fields["justice"];
    assert!(
        matches!(justice, DocumentReadField::Unknown { reason } if reason.contains("not named in the claim's quote")),
        "White's name does not ground a reading of Burger: {justice:?}"
    );
}

/// An identity's token is spelled by joined words only within a sentence:
/// "... at Birch. Hall was ..." does not mint "birchhall" across the stop, as
/// a gdb frame once minted a change name (oc-gjdisu). And it is matched by
/// spelling, not identity: birchhall.example and birchhall.co.uk both spell
/// "Birch Hall", a known imprecision recorded in FINDINGS §42.
#[test]
fn an_identity_is_spelled_by_words_within_a_sentence_only() {
    use super::{identity_tokens, spelled_by_words};
    assert_eq!(
        identity_tokens("birchhall.example"),
        vec!["birchhall".to_string()]
    );
    assert_eq!(
        identity_tokens("birchhall.co.uk"),
        vec!["birchhall".to_string()]
    );
    assert!(identity_tokens("3@changes.llama.invalid").is_empty());
    assert!(spelled_by_words(
        "the reading room at birch hall, the same",
        "birchhall"
    ));
    assert!(!spelled_by_words(
        "we ordered from birch. hall was closed",
        "birchhall"
    ));
    assert!(!spelled_by_words("ask birch; hall said no", "birchhall"));
}

/// A recipe may declare where a reference rests besides its quote
/// (`rests_on`): "We signed the MSA." names no owner, and a message's sole
/// addressee is the one its `to` field lists, so the reading stands. A `to`
/// of two people with words that name neither is refused, never guessed. The
/// same reading without `rests_on` is refused as the quote rule refuses it
/// (`a_reference_the_passage_does_not_name_is_refused_and_the_claim_stands`).
#[tokio::test]
async fn a_reference_may_rest_on_a_declared_document_field() {
    let recipe = CONTRACTS.replace(
        r#"description = "Who owns it on our side." }"#,
        r#"description = "Who owns it on our side.", rests_on = ["quote", "to"] }"#,
    );
    assert_ne!(recipe, CONTRACTS, "the fixture declares rests_on");
    let policies = OntologyBlock {
        version: 1,
        body: toml::from_str(&recipe).unwrap(),
    }
    .policies()
    .unwrap();
    let owner_for = |to: &'static str| {
        let policies = policies.clone();
        async move {
            let body = "We signed the MSA.";
            let meta = json!({"author": "ana", "people": ["Lee Park"], "to": to}).to_string();
            let chapter = input_chapter(&[row(1, "doc-a", body, &meta)]);
            let answer = json!({
                "particulars": [
                    {"ref": "p1", "type": "contract", "name": "the MSA", "fields": {}},
                    {"ref": "p2", "type": "person", "name": "Lee Park", "fields": {}}],
                "claims": [{"kind": "signed", "about": "p1", "document": "d1", "quote": body,
                            "fields": {"owner": "Lee Park"}}]});
            let (infer, _seen) = scripted(vec![answer]);
            let raw = read(&chapter, &policies, &Default::default(), &infer)
                .await
                .unwrap();
            let mut extraction = parse_response(&raw, &policies)
                .unwrap()
                .section_extraction
                .unwrap();
            validate_and_stamp(&chapter, &policies, &mut extraction).unwrap();
            extraction.document_read.as_ref().unwrap().documents[0].claims[0].fields["owner"]
                .clone()
        }
    };
    let one = owner_for("lee.park@example.org").await;
    assert!(
        matches!(&one, DocumentReadField::Supported { value, .. } if value == "Lee Park"),
        "the sole addressee grounds the owner: {one:?}"
    );
    let two = owner_for("lee.park@example.org, sam.ortiz@example.org").await;
    assert!(
        matches!(&two, DocumentReadField::Unknown { reason } if reason.contains("lists 2 people")),
        "two addressees and words naming neither are refused: {two:?}"
    );
}
