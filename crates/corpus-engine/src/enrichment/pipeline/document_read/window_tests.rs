use serde_json::{json, Value};
// ported from commonwealth-ai ingest/crates/corpus-engine/src/enrichment/pipeline/document_read/window_tests.rs@4b029d3d0

use super::super::tests::{input_chapter, policies, row, scripted};
use super::super::{
    parse_response, validate_and_stamp, DocumentReadField, DocumentReadStatus, SubjectScope,
    ABOUT_ATTRIBUTE, CHAPTER_SUBJECT_ATTRIBUTE, SAID_BY_ATTRIBUTE,
};
use super::{read, WINDOW_PHASE};

pub(super) fn value(field: &DocumentReadField) -> Option<&Value> {
    match field {
        DocumentReadField::Supported { value, .. } => Some(value),
        DocumentReadField::Unknown { .. } => None,
    }
}

/// Two documents of one window: an issue opened in uv, then closed.
pub(super) fn window() -> crate::enrichment::pipeline::types::ChapterInput {
    input_chapter(&[
        row(1, "doc-a", "Issue 42 in uv is open.", r#"{"author":"ana"}"#),
        row(2, "doc-b", "Issue 42 is now closed.", r#"{"author":"bo"}"#),
    ])
}

/// One particular read across two documents reaches the envelope as one
/// chapter-wide reference on both claims, survives parse and validation, and
/// each field is supported only by what its claim's own document holds.
#[tokio::test]
async fn one_particular_across_a_window_is_one_chapter_subject() {
    let policies = policies();
    let chapter = window();
    let answer = json!({
        "particulars": [{"ref": "p1", "type": "case", "name": "issue 42", "fields": {
            "number": {"value": "42", "document": "d1", "quote": "Issue 42"},
            "project": {"value": "UV", "document": "d1", "quote": "in uv"}}}],
        "claims": [
            {"kind": "membership", "about": "p1", "document": "d1", "quote": "Issue 42 in uv is open.", "fields": {}},
            {"kind": "reported_status", "about": "p1", "document": "d2", "quote": "Issue 42 is now closed.",
             "fields": {"status": "Closed"}}]});
    let (infer, seen) = scripted(vec![answer]);
    let raw = read(&chapter, &policies, &Default::default(), &infer)
        .await
        .unwrap();
    let mut extraction = parse_response(&raw, &policies)
        .unwrap()
        .section_extraction
        .unwrap();
    validate_and_stamp(&chapter, &policies, &mut extraction).unwrap();

    let read = extraction.document_read.as_ref().unwrap();
    assert_eq!(read.subjects, SubjectScope::Chapter);
    let [a, b] = read.documents.as_slice() else {
        panic!("one outcome per document: {:?}", read.documents)
    };
    assert_eq!((a.claims.len(), b.claims.len()), (1, 1));
    assert_eq!(a.claims[0].subject_local_ref, "sec_1/p1");
    assert_eq!(b.claims[0].subject_local_ref, "sec_1/p1");
    let closed = &b.claims[0];
    assert_eq!(
        value(&closed.fields["status"]),
        Some(&json!("closed")),
        "a declared value, as declared"
    );
    assert_eq!(
        value(&closed.subject_fields["number"]),
        Some(&json!("42")),
        "its words are in d2"
    );
    assert_eq!(
        value(&closed.subject_fields["project"]),
        None,
        "read in d1 only"
    );
    assert_eq!(
        value(&a.claims[0].subject_fields["project"]),
        Some(&json!("uv"))
    );
    assert!(extraction
        .claims
        .iter()
        .all(|c| c.attributes[CHAPTER_SUBJECT_ATTRIBUTE] == json!("sec_1/p1")));

    let prompt = &seen.lock().unwrap()[0];
    assert_eq!(prompt.phase_id.as_deref(), Some(WINDOW_PHASE));
    assert!(
        prompt.user.contains("=== d2 ===\nauthor: bo\n"),
        "{}",
        prompt.user
    );
    assert!(prompt.user.contains("Same case when: same issue number"));
    assert!(prompt.user.contains("One of: open | closed."));
}

/// What the model wrote that the contract cannot hold is refused by name or
/// Failing input, named: both reads of a window wrote a particular with ref
/// `case_1981-041` and name `1981-041`, and every claim `about: "1981-041"`;
/// all were refused (court-graph-all sec_00008, 2026-11-10). A claim about a
/// particular's name is about that particular when exactly one goes by it.
#[tokio::test]
async fn a_claim_about_a_particulars_name_is_about_that_particular() {
    let policies = policies();
    let chapter = window();
    let answer = json!({
        "particulars": [{"ref": "case_42", "type": "case", "name": "issue 42", "fields": {}}],
        "claims": [
            {"kind": "reported_status", "about": "issue 42", "document": "d2", "quote": "Issue 42 is now closed.",
             "fields": {"status": "Closed"}},
            {"kind": "reported_status", "about": "issue 43", "document": "d2", "quote": "Issue 42 is now closed.",
             "fields": {"status": "Closed"}}]});
    let (infer, _) = scripted(vec![answer]);
    let raw = read(&chapter, &policies, &Default::default(), &infer)
        .await
        .unwrap();
    let mut extraction = parse_response(&raw, &policies)
        .unwrap()
        .section_extraction
        .unwrap();
    validate_and_stamp(&chapter, &policies, &mut extraction).unwrap();
    let b = &extraction.document_read.as_ref().unwrap().documents[1];
    assert_eq!(b.claims.len(), 1, "{:?}", b.refused);
    assert_eq!(b.claims[0].subject_local_ref, "sec_1/case_42");
    assert!(
        b.refused
            .iter()
            .any(|r| r.reason.contains("`issue 43`, which names no particular")),
        "{:?}",
        b.refused
    );
}

/// Failing input, named: a quote that began word for word and drifted ("the
/// link then ensures that all SSI recipients" for "the link then assures that
/// all SSI people") was refused at validation, 122 of 1,471 quotes over 59
/// court-graph-all windows. It is anchored to the sentence its opening run of
/// at least eight words is found in, and the evidence is that sentence; a
/// drift inside the first eight words still finds nothing.
#[tokio::test]
async fn a_drifting_quote_is_anchored_at_the_sentence_it_began_in() {
    let policies = policies();
    let chapter = input_chapter(&[row(
        1,
        "doc-a",
        "Issue 42 in uv is open again after the last release broke the start. It fails on start.",
        r#"{"author":"ana"}"#,
    )]);
    let answer = json!({
        "particulars": [{"ref": "p1", "type": "case", "name": "issue 42", "fields": {}}],
        "claims": [
            {"kind": "membership", "about": "p1", "document": "d1",
             "quote": "Issue 42 in uv is open again after the newest release broke everything"},
            {"kind": "membership", "about": "p1", "document": "d1",
             "quote": "Issue 42 in uv was reopened after the last release broke the start"}]});
    let (infer, _) = scripted(vec![answer]);
    let raw = read(&chapter, &policies, &Default::default(), &infer)
        .await
        .unwrap();
    let mut extraction = parse_response(&raw, &policies)
        .unwrap()
        .section_extraction
        .unwrap();
    validate_and_stamp(&chapter, &policies, &mut extraction).unwrap();
    let a = &extraction.document_read.as_ref().unwrap().documents[0];
    assert_eq!(a.claims.len(), 1, "{:?}", a.refused);
    assert_eq!(
        a.claims[0].evidence,
        "Issue 42 in uv is open again after the last release broke the start."
    );
}

/// Failing input, named: about a third of court-graph-all's refused quotes
/// were mostly another turn's words; the label slipped, not the quote
/// (2026-11-10). A quote its labelled document does not hold, and exactly one
/// other document holds word for word, moves to that document; a quote no
/// document holds stays where it was written and is refused there.
#[tokio::test]
async fn a_quote_under_another_documents_label_moves_to_the_document_that_holds_it() {
    let policies = policies();
    let chapter = window();
    let answer = json!({
        "particulars": [{"ref": "p1", "type": "case", "name": "issue 42", "fields": {}}],
        "claims": [
            {"kind": "reported_status", "about": "p1", "document": "d1", "quote": "Issue 42 is now closed.",
             "fields": {"status": "Closed"}},
            {"kind": "membership", "about": "p1", "document": "d2", "quote": "Issue 42 was never filed."}]});
    let (infer, _) = scripted(vec![answer]);
    let raw = read(&chapter, &policies, &Default::default(), &infer)
        .await
        .unwrap();
    let mut extraction = parse_response(&raw, &policies)
        .unwrap()
        .section_extraction
        .unwrap();
    validate_and_stamp(&chapter, &policies, &mut extraction).unwrap();
    let docs = &extraction.document_read.as_ref().unwrap().documents;
    assert!(
        docs[0].claims.is_empty(),
        "nothing stays under d1: {:?}",
        docs[0].claims
    );
    assert_eq!(docs[1].claims.len(), 1, "{:?}", docs[1].refused);
    assert_eq!(docs[1].claims[0].evidence, "Issue 42 is now closed.");
}

/// left unknown with a reason, never projected and never defaulted.
#[tokio::test]
async fn what_the_contract_cannot_hold_is_refused_or_unknown_by_name() {
    let policies = policies();
    let chapter = window();
    let answer = json!({
        "particulars": [{"ref": "p1", "type": "case", "name": "issue 42", "fields": {}}],
        "claims": [
            {"kind": "reported_status", "about": "p9", "document": "d1", "quote": "Issue 42 in uv is open."},
            {"kind": "guess", "about": "p1", "document": "d1", "quote": "Issue 42 in uv is open."},
            {"kind": "membership", "about": "p1", "document": "d7", "quote": "Issue 42 was never filed."},
            {"kind": "reported_status", "about": "p1", "document": "d2", "quote": "Issue 42 is now closed.",
             "fields": {"status": "maybe"}}]});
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
    let [a, b] = read.documents.as_slice() else {
        panic!("{:?}", read.documents)
    };
    assert_eq!(a.status, DocumentReadStatus::CouldNotJudge);
    let reasons: Vec<&str> = a.refused.iter().map(|r| r.reason.as_str()).collect();
    assert!(
        reasons
            .iter()
            .any(|r| r.contains("`p9`, which names no particular")),
        "{reasons:?}"
    );
    assert!(
        reasons
            .iter()
            .any(|r| r.contains("`guess` is not a statement kind")),
        "{reasons:?}"
    );
    assert_eq!(b.status, DocumentReadStatus::Read);
    assert!(
        matches!(&b.claims[0].fields["status"], DocumentReadField::Unknown { reason } if reason.contains("none of the declared values")),
        "{:?}",
        b.claims[0].fields
    );
}

/// Failing input, named: world-s4's January reply quotes October's "gone with
/// another supplier", and a window that shows the quote reads the deal lost in
/// January. Each document shows only its own lines (`line_classes.rs`).
#[tokio::test]
async fn a_reply_shows_only_its_own_lines_not_the_message_it_quotes() {
    let mut policies = policies();
    policies.change.document = Some(crate::enrichment::ontology::DocumentFieldsDecl {
        date: Some("date".into()),
        thread: None,
        id: None,
        author: None,
    });
    let chapter = input_chapter(&[
        row(
            1,
            "doc-a",
            "Issue 42 in uv is open.\nIt fails on start.",
            r#"{"date":"Mon, 14 May 2001 09:00:00 -0700"}"#,
        ),
        row(
            2,
            "doc-b",
            "Issue 42 is now closed.\n> Issue 42 in uv is open.\n> It fails on start.",
            r#"{"date":"Tue, 15 May 2001 09:00:00 -0700"}"#,
        ),
    ]);
    let empty = json!({"particulars": [], "claims": []});
    let shown = |classes: super::super::LineClasses| {
        let (policies, chapter, empty) = (policies.clone(), chapter.clone(), empty.clone());
        async move {
            let (infer, seen) = scripted(vec![empty]);
            read(&chapter, &policies, &classes, &infer).await.unwrap();
            let user = seen.lock().unwrap()[0].user.clone();
            user[user.find("=== d2 ===").unwrap()..].to_string()
        }
    };
    let control = shown(Default::default()).await;
    assert!(
        control.contains("> Issue 42 in uv is open."),
        "control: no classes, the quote is shown"
    );
    let d2 = shown(super::super::LineClasses::of(
        &chapter.source_documents,
        &policies,
    ))
    .await;
    assert!(d2.contains("Issue 42 is now closed."), "{d2}");
    assert!(
        !d2.contains("in uv is open"),
        "the carried lines are not shown: {d2}"
    );
}

/// The reader asks the model to reason first, and reads the answer that
/// follows the reasoning: a reasoning engine opens its answer with a
/// `<think>` block, as every window read now does.
#[tokio::test]
async fn a_window_read_reasons_first_and_reads_what_follows_the_reasoning() {
    use std::sync::{Arc, Mutex};
    let policies = policies();
    let chapter = window();
    let answer = json!({
        "particulars": [{"ref": "p1", "type": "case", "name": "issue 42", "fields": {}}],
        "claims": [{"kind": "reported_status", "about": "p1", "document": "d2",
                    "quote": "Issue 42 is now closed.", "fields": {"status": "Closed"}}]});
    let raw = format!(
        "<think>\nd2 says issue 42 is closed. {{\"not\": \"the answer\"}}\n</think>\n\n{answer}"
    );
    let seen = Arc::new(Mutex::new(Vec::new()));
    let kept = seen.clone();
    let infer: crate::InferenceFn = Arc::new(
        move |p: &crate::enrichment::pipeline::types::ChatPrompt, _| {
            kept.lock().unwrap().push(p.clone());
            let raw = raw.clone();
            Box::pin(async move { Ok(raw) })
        },
    );
    let out = read(&chapter, &policies, &Default::default(), &infer)
        .await
        .unwrap();
    let mut extraction = parse_response(&out, &policies)
        .unwrap()
        .section_extraction
        .unwrap();
    validate_and_stamp(&chapter, &policies, &mut extraction).unwrap();
    let read = extraction.document_read.as_ref().unwrap();
    assert_eq!(read.documents[1].claims.len(), 1, "{:?}", read.documents);

    let prompt = &seen.lock().unwrap()[0];
    let thinking = prompt
        .thinking_tokens
        .expect("the reader sets its reasoning budget");
    let answer_cap = prompt
        .max_output_tokens
        .expect("the reader sets its answer cap");
    assert!(thinking > 0, "the reader reasons");
    assert!(
        answer_cap >= thinking + 16_000,
        "the reasoning leaves the JSON room: {thinking} of {answer_cap}"
    );
}

/// A particular no statement of the window is about goes to RESOLVE as one
/// of its own, on each document whose own lines name it; one no line
/// names is dropped. Failing input, named: saltgrass (2026-10-14), nine
/// characters named, four records.
#[tokio::test]
async fn an_unstated_particular_is_sent_on_the_line_that_names_it() {
    let policies = policies();
    let chapter = window();
    let answer = json!({
        "particulars": [
            {"ref": "p1", "type": "case", "name": "issue 42", "fields": {}},
            {"ref": "p2", "type": "case", "name": "in uv", "fields": {}},
            {"ref": "p3", "type": "case", "name": "issue 99", "fields": {}}],
        "claims": [{"kind": "reported_status", "about": "p1", "document": "d2",
                    "quote": "Issue 42 is now closed.", "fields": {"status": "Closed"}}]});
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
    let [a, b] = read.documents.as_slice() else {
        panic!("one outcome per document: {:?}", read.documents)
    };
    assert_eq!(a.particulars.len(), 1, "{:?}", a.particulars);
    assert_eq!(a.particulars[0].subject_local_ref, "sec_1/p2");
    assert_eq!(a.particulars[0].evidence, "Issue 42 in uv is open.");
    assert!(
        b.particulars.is_empty(),
        "p1 has a statement; p3 is named by no line"
    );
}

/// A particular no statement is about, named in two documents of one window,
/// carries the window's reference on both of its statements as their chapter
/// subject, as a claim's subject does, so RESOLVE links them by key and asks
/// nothing. Failing input, named: wessex-hoard-read (2026-12-20), one window,
/// whose rulers, mints and people no statement is about: each was asked of
/// the model again in every document naming it, and two reads held two
/// records named Aldfrith and three named Eoforwic.
#[tokio::test]
async fn an_unstated_particular_is_one_chapter_subject_across_its_documents() {
    let policies = policies();
    let chapter = window();
    let answer = json!({
        "particulars": [
            {"ref": "p1", "type": "case", "name": "issue 42", "fields": {}},
            {"ref": "p2", "type": "case", "name": "uv", "fields": {}}],
        "claims": [{"kind": "membership", "about": "p2", "document": "d1",
                    "quote": "Issue 42 in uv is open.", "fields": {}}]});
    let (infer, _) = scripted(vec![answer]);
    let raw = read(&chapter, &policies, &Default::default(), &infer)
        .await
        .unwrap();
    let mut extraction = parse_response(&raw, &policies)
        .unwrap()
        .section_extraction
        .unwrap();
    validate_and_stamp(&chapter, &policies, &mut extraction).unwrap();
    let of_the_particular: Vec<_> = extraction
        .claims
        .iter()
        .filter(|c| c.attributes.contains_key(ABOUT_ATTRIBUTE))
        .collect();
    assert_eq!(
        of_the_particular.len(),
        2,
        "issue 42 is named in both documents: {:?}",
        extraction.claims
    );
    for claim in of_the_particular {
        assert_eq!(
            claim.attributes.get(CHAPTER_SUBJECT_ATTRIBUTE),
            Some(&json!("sec_1/p1")),
            "the reader wrote it once for the window: {:?}",
            claim.attributes
        );
    }
}

/// The window names particulars of every type RESOLVE decides, a statement
/// kind about it or not, after the kinds' subjects; the prompt shows each.
#[test]
fn the_window_names_every_decided_type_a_statement_is_about_or_not() {
    let mut p = policies();
    p.shape
        .types
        .push(crate::enrichment::ontology::OntologyTypeDecl {
            name: "person".into(),
            kind: crate::enrichment::ontology::TypeKind::Entity,
            description: "Someone.".into(),
            identity_criterion: Some("the same name".into()),
            ..Default::default()
        });
    for t in p.shape.types.iter_mut() {
        if t.subject.as_deref() == Some("case") {
            t.subject = Some("person".into());
        }
    }
    let contract = super::Contract::of(&p);
    let subjects: Vec<&str> = contract.subjects.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(subjects, ["person", "case"]);
    let index = crate::enrichment::ontology::TypeIndex::from_policies(&p);
    let shown = super::ontology_text(&contract, &p, &index);
    assert!(
        shown.contains("- case: A support case.\n  Same case when: same issue number"),
        "{shown}"
    );
}

/// Failing input, named: saltgrass-asked's window wrote `speaker: "p6"`, the
/// label it gave a particular, and every such reading was unknown. A label of
/// a particular of the reference's type reads as that particular's name; a
/// label naming no particular, or one of another type, stays unknown.
#[tokio::test]
async fn a_window_ref_label_reads_as_its_particulars_name() {
    let ontology: crate::enrichment::ontology::OntologyV1 = toml::from_str(
        r#"
[[types]]
name = "case"
kind = "entity"
identity_criterion = "same issue number"
identity = ["number"]

[[types.attributes]]
name = "number"
type = "text"

[[types]]
name = "person"
kind = "entity"

[[types]]
name = "firm"
kind = "entity"

[[types]]
name = "remark"
kind = "claim"
force = "assertive"
subject = "case"
attributes = [{ name = "speaker", type = "ref", of = "person" }]
"#,
    )
    .unwrap();
    let policies = ontology.into_policies();
    let chapter = input_chapter(&[
        row(1, "doc-a", "Issue 42 is open, she said.", "{}"),
        row(2, "doc-b", "Issue 42 is still open.", "{}"),
        row(3, "doc-c", "Issue 42 stays open.", "{}"),
    ]);
    let remark = |document: &str, quote: &str, speaker: &str| {
        json!({"kind": "remark", "about": "p1", "document": document, "quote": quote,
               "fields": {"speaker": speaker}})
    };
    let answer = json!({
        "particulars": [
            {"ref": "p1", "type": "case", "name": "issue 42", "fields": {}},
            {"ref": "p2", "type": "person", "name": "Mara Vell", "fields": {}},
            {"ref": "p3", "type": "firm", "name": "Acme", "fields": {}}],
        "claims": [
            remark("d1", "Issue 42 is open, she said.", "p2"),
            remark("d2", "Issue 42 is still open.", "p9"),
            remark("d3", "Issue 42 stays open.", "p3")]});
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
    let speakers: Vec<&DocumentReadField> = read
        .documents
        .iter()
        .map(|d| &d.claims[0].fields["speaker"])
        .collect();
    let [named, none, firm] = speakers.as_slice() else {
        panic!("{:?}", read.documents)
    };
    assert!(
        matches!(named, DocumentReadField::Supported { value, evidence, .. }
            if value == &json!("Mara Vell") && evidence == "Issue 42 is open, she said."),
        "{named:?}"
    );
    assert!(
        matches!(none, DocumentReadField::Unknown { reason } if reason.contains("\"p9\" is neither a person")),
        "{none:?}"
    );
    assert!(
        matches!(firm, DocumentReadField::Unknown { reason } if reason.contains("\"p3\" is neither a person")),
        "{firm:?}"
    );
}

/// Failing input, named: a local model's window answer wrote a price as
/// `"value":.02` (runs/loop/local35b-s4-think-w10k, window 5). JSON requires
/// the leading zero, so the strict parse refused the whole window. The number
/// is read as written, counted; text inside a string is never rewritten.
#[test]
fn a_bare_fraction_reads_as_its_number() {
    let parsed = super::answer::parse(
        r#"{"particulars": [{"ref": "p1", "fields": {"amount": {"value": .02, "quote": "at .02"},
            "low": {"value":-.5, "quote": "down .5 \".5\""}, "list": [.1, 2]}}], "claims": []}"#,
        "sec_1",
    )
    .unwrap();
    let f = &parsed.value["particulars"][0]["fields"];
    assert_eq!(f["amount"]["value"], json!(0.02));
    assert_eq!(f["low"]["value"], json!(-0.5));
    assert_eq!(f["list"], json!([0.1, 2]));
    assert_eq!(f["amount"]["quote"], json!("at .02"));
    assert_eq!(f["low"]["quote"], json!("down .5 \".5\""));
    assert_eq!((parsed.repaired, parsed.dropped), (3, 0));
}

/// Failing input, named: one element of a window answer that is not JSON
/// (a missing comma) failed the strict parse and lost every statement of the
/// window. Each element is parsed on its own: the malformed particular and
/// the malformed claim are dropped and counted, a claim about the dropped
/// particular goes with it, and the rest of the window is read.
#[tokio::test]
async fn one_malformed_element_costs_only_itself() {
    use std::sync::Arc;
    let raw = r#"{"particulars": [
        {"ref": "p1", "type": "case", "name": "issue 42", "fields": {}},
        {"ref": "p2", "type": "case" "name": "issue 7", "fields": {}}],
      "claims": [
        {"kind": "membership", "about": "p1", "document": "d1", "quote": "Issue 42 in uv is open.", "fields": {}},
        {"kind": "reported_status", "about": "p2", "document": "d2", "quote": "Issue 42 is now closed.",
         "fields": {"status": "Closed"}},
        {"kind": "reported_status", "about": "p1", "document": "d2" "quote": "Issue 42 is now closed."}]}"#;
    let parsed = super::answer::parse(raw, "sec_1").unwrap();
    assert_eq!(
        parsed.value["particulars"].as_array().map(Vec::len),
        Some(1)
    );
    assert_eq!(parsed.value["claims"].as_array().map(Vec::len), Some(1));
    assert_eq!((parsed.repaired, parsed.dropped), (0, 3));

    let policies = policies();
    let chapter = window();
    let infer: crate::InferenceFn =
        Arc::new(move |_, _| Box::pin(async move { Ok(raw.to_string()) }));
    let out = read(&chapter, &policies, &Default::default(), &infer)
        .await
        .expect("the window is read without its malformed elements");
    let mut extraction = parse_response(&out, &policies)
        .unwrap()
        .section_extraction
        .unwrap();
    validate_and_stamp(&chapter, &policies, &mut extraction).unwrap();
    let read = extraction.document_read.as_ref().unwrap();
    assert_eq!(read.documents[0].claims.len(), 1, "{:?}", read.documents);
    assert!(read.documents[1].claims.is_empty(), "{:?}", read.documents);
    assert!(
        read.documents.iter().all(|d| d.refused.is_empty()),
        "a dropped element is lost, not refused: {:?}",
        read.documents
    );
}

/// An answer with no array to read element by element fails the window as
/// before, with the parse error.
#[test]
fn an_answer_with_no_readable_array_still_fails() {
    assert!(super::answer::parse(r#"{"particulars": "none" "claims"}"#, "sec_1").is_err());
}

/// Failing input, named: world-s1's window 7 at 20k (runs/loop/w20-inner)
/// wrote every claim's `"stage"` beside an empty `"fields"`, and all 18 stages
/// were lost (204 claims in 8 of 343 saved windows). A key outside a claim's
/// envelope is read in `fields`; one `fields` already holds is not.
#[tokio::test]
async fn a_field_written_beside_fields_is_read_in_it() {
    let answer = json!({
        "particulars": [{"ref": "p1", "type": "case", "name": "issue 42", "fields": {}}],
        "claims": [{"kind": "reported_status", "about": "p1", "document": "d2",
                    "quote": "Issue 42 is now closed.", "status": "Closed", "fields": {}},
                   {"kind": "reported_status", "about": "p1", "document": "d2",
                    "quote": "Issue 42 is now closed.", "status": "Open", "fields": {"status": "Closed"}}]});
    let parsed = super::answer::parse(&answer.to_string(), "sec_1").unwrap();
    assert_eq!(parsed.beside, 1);
    let (policies, chapter) = (policies(), window());
    let (infer, _) = scripted(vec![answer]);
    let raw = read(&chapter, &policies, &Default::default(), &infer)
        .await
        .unwrap();
    let mut extraction = parse_response(&raw, &policies)
        .unwrap()
        .section_extraction
        .unwrap();
    validate_and_stamp(&chapter, &policies, &mut extraction).unwrap();
    let claims = &extraction.document_read.as_ref().unwrap().documents[1].claims;
    let status: Vec<_> = claims
        .iter()
        .map(|c| value(&c.fields["status"]).cloned())
        .collect();
    // Both statements read the same, so one is kept (a statement written
    // again is the one statement); a second, "open", would be the misread.
    assert_eq!(status, vec![Some(json!("closed"))]);
}

/// A claim's envelope is read from the prompt's answer shape, so a key added
/// there is never mistaken for a field written beside `fields`.
#[test]
fn the_claim_envelope_is_the_prompts() {
    let keys: Vec<&str> = super::answer::CLAIM_KEYS
        .iter()
        .map(String::as_str)
        .collect();
    assert_eq!(
        keys,
        ["about", "document", "fields", "grade", "kind", "quote", "said_by"]
    );
}

/// Failing input, named: replies whose quoted history named the deal they
/// answer ("redline", "the Waha piece") were shown with that history hidden
/// and nothing in its place, so the reader could not tell which deal they
/// answer and split or merged them (world-s4 faircroft-d2, world-s3
/// velica-d3; arm c123-verify, 2026-10-15). Hidden quoted lines are replaced
/// by a pointer to the document they come from: its label in the window, or
/// its date outside it. The quoted text stays unshown and uncitable, and a
/// claim's sentence never takes in the pointer.
#[tokio::test]
async fn a_reply_points_to_the_document_it_quotes() {
    let mut policies = policies();
    policies.change.document = Some(crate::enrichment::ontology::DocumentFieldsDecl {
        date: Some("date".into()),
        thread: None,
        id: None,
        author: None,
    });
    let both = input_chapter(&[
        row(
            1,
            "doc-a",
            "Issue 42 in uv is open.\nIt fails on start.",
            r#"{"date":"Mon, 14 May 2001 09:00:00 -0700"}"#,
        ),
        row(
            2,
            "doc-b",
            "Issue 42 is now closed.\n> Issue 42 in uv is open.\n> It fails on start.",
            r#"{"date":"Tue, 15 May 2001 09:00:00 -0700"}"#,
        ),
    ]);
    let classes = super::super::LineClasses::of(&both.source_documents, &policies);
    let answer = json!({
        "particulars": [{"ref": "p1", "type": "case", "name": "issue 42", "fields": {}}],
        "claims": [{"kind": "reported_status", "about": "p1", "document": "d2",
                    "quote": "Issue 42 is now closed.", "fields": {"status": "Closed"}}]});
    let (infer, seen) = scripted(vec![answer]);
    let raw = read(&both, &policies, &classes, &infer).await.unwrap();
    let user = seen.lock().unwrap()[0].user.clone();
    let d2 = &user[user.find("=== d2 ===").unwrap()..];
    assert!(
        d2.contains("Issue 42 is now closed.\n[quoted from d1]"),
        "{d2}"
    );
    assert!(!d2.contains("in uv is open"), "{d2}");
    assert_eq!(
        d2.matches("[quoted from").count(),
        1,
        "one pointer per run: {d2}"
    );
    assert!(
        !user.contains("answers d") && !user.contains("[quotes d3]"),
        "the pointer says what it is; no prompt line explains it or assumes a reply"
    );
    let mut extraction = parse_response(&raw, &policies)
        .unwrap()
        .section_extraction
        .unwrap();
    validate_and_stamp(&both, &policies, &mut extraction).unwrap();
    let read_b = &extraction.document_read.as_ref().unwrap().documents[1];
    assert_eq!(read_b.claims[0].evidence, "Issue 42 is now closed.");

    let alone = input_chapter(&[row(
        2,
        "doc-b",
        "Issue 42 is now closed.\n> Issue 42 in uv is open.\n> It fails on start.",
        r#"{"date":"Tue, 15 May 2001 09:00:00 -0700"}"#,
    )]);
    let (infer, seen) = scripted(vec![json!({"particulars": [], "claims": []})]);
    read(&alone, &policies, &classes, &infer).await.unwrap();
    let user = seen.lock().unwrap()[0].user.clone();
    assert!(
        user.contains("[quoted from a document of 2001-05-14T16:00:00Z, outside this window]"),
        "{user}"
    );
}

/// Failing input, named: a reply's quoted history is hidden from the reader,
/// but a claim citing it passed through `envelope` unchanged and validation
/// found the quote in the raw body, so a January reply could still be read
/// as saying October's "gone with another supplier" (note 32e3ff3d). A claim
/// whose quote is in the lines a document quotes or embeds, and not in its
/// own, is refused by name; one in its own lines is read; one found nowhere
/// is left for validation to refuse.
#[tokio::test]
async fn a_claim_citing_lines_its_document_quotes_is_refused() {
    let mut policies = policies();
    policies.change.document = Some(crate::enrichment::ontology::DocumentFieldsDecl {
        date: Some("date".into()),
        thread: None,
        id: None,
        author: None,
    });
    let chapter = input_chapter(&[
        row(
            1,
            "doc-a",
            "Issue 42 in uv is open.\nIt fails on start.",
            r#"{"date":"Mon, 14 May 2001 09:00:00 -0700"}"#,
        ),
        row(
            2,
            "doc-b",
            "Issue 42 is now closed.\n> Issue 42 in uv is open.\n> It fails on start.",
            r#"{"date":"Tue, 15 May 2001 09:00:00 -0700"}"#,
        ),
    ]);
    let classes = super::super::LineClasses::of(&chapter.source_documents, &policies);
    let answer = json!({
        "particulars": [{"ref": "p1", "type": "case", "name": "issue 42", "fields": {}}],
        "claims": [
            {"kind": "reported_status", "about": "p1", "document": "d2",
             "quote": "Issue 42 in uv is open.", "fields": {"status": "Open"}},
            {"kind": "reported_status", "about": "p1", "document": "d2",
             "quote": "Issue 42 is now closed.", "fields": {"status": "Closed"}},
            {"kind": "reported_status", "about": "p1", "document": "d2",
             "quote": "Issue 42 was reopened.", "fields": {"status": "Open"}}]});
    let (infer, _) = scripted(vec![answer]);
    let raw = read(&chapter, &policies, &classes, &infer).await.unwrap();
    let mut extraction = parse_response(&raw, &policies)
        .unwrap()
        .section_extraction
        .unwrap();
    validate_and_stamp(&chapter, &policies, &mut extraction).unwrap();
    let d2 = &extraction.document_read.as_ref().unwrap().documents[1];
    let read: Vec<&str> = d2.claims.iter().map(|c| c.evidence.as_str()).collect();
    assert_eq!(read, ["Issue 42 is now closed."], "{:?}", d2.refused);
    let reasons: Vec<&str> = d2.refused.iter().map(|r| r.reason.as_str()).collect();
    assert_eq!(reasons.len(), 2, "{reasons:?}");
    assert!(
        reasons
            .iter()
            .any(|r| r.contains("quotes or embeds") && r.contains("not its own")),
        "{reasons:?}"
    );
    assert!(
        reasons.iter().any(|r| r.contains("not an exact passage")),
        "a quote found nowhere is validation's to refuse: {reasons:?}"
    );
}

/// Failing input, named: saltgrass-asked's readers dropped "They took Severin
/// Quenholt at The Cold Lantern that evening" in all four reads ("Speaker?
/// narrator. Not character. Maybe omit."). Who says a statement is read beside
/// it and never costs it: a particular's label reads as a name its document
/// holds, words the document holds are kept, the document's own voice names
/// no one, and a voice the document does not hold is dropped with its claim
/// kept. A grade is one of its kind's grades, as declared, or none.
#[tokio::test]
async fn who_says_a_statement_is_read_beside_it_and_never_costs_it() {
    let ontology: crate::enrichment::ontology::OntologyV1 = toml::from_str(
        r#"
[[types]]
name = "case"
kind = "entity"
identity_criterion = "same issue number"

[[types]]
name = "person"
kind = "entity"

[[types]]
name = "remark"
kind = "claim"
force = "assertive"
subject = "case"
grades = ["saw it", "heard it"]
"#,
    )
    .unwrap();
    let policies = ontology.into_policies();
    let chapter = input_chapter(&[
        row(1, "doc-a", "Mara Vell says issue 42 is open.", "{}"),
        row(
            2,
            "doc-b",
            "Issue 42 is open, as several users swore.",
            "{}",
        ),
        row(3, "doc-c", "They closed issue 42 that evening.", "{}"),
        row(4, "doc-d", "Issue 42 stays closed.", "{}"),
        row(5, "doc-e", "Issue 42 was reopened.", "{}"),
    ]);
    let remark = |document: &str, quote: &str, said_by: Value, grade: Value| {
        json!({"kind": "remark", "about": "p1", "document": document, "quote": quote,
               "said_by": said_by, "grade": grade, "fields": {}})
    };
    let answer = json!({
        "particulars": [
            {"ref": "p1", "type": "case", "name": "issue 42", "fields": {}},
            {"ref": "p2", "type": "person", "name": "Mara Vell", "fields": {}}],
        "claims": [
            remark("d1", "Mara Vell says issue 42 is open.", json!("p2"), json!("Saw it")),
            remark("d2", "Issue 42 is open, as several users swore.", json!("several users"), json!("heard it")),
            remark("d3", "They closed issue 42 that evening.", json!("the document"), json!("vibes")),
            remark("d4", "Issue 42 stays closed.", json!("the board"), Value::Null),
            remark("d5", "Issue 42 was reopened.", Value::Null, Value::Null)]});
    let (infer, seen) = scripted(vec![answer]);
    let raw = read(&chapter, &policies, &Default::default(), &infer)
        .await
        .unwrap();
    let mut extraction = parse_response(&raw, &policies)
        .unwrap()
        .section_extraction
        .unwrap();
    validate_and_stamp(&chapter, &policies, &mut extraction).unwrap();

    let read = extraction.document_read.as_ref().unwrap();
    let kept: Vec<(Option<&str>, Option<&str>)> = read
        .documents
        .iter()
        .map(|d| {
            assert_eq!(
                d.claims.len(),
                1,
                "a voice never costs a claim: {:?}",
                d.refused
            );
            (d.claims[0].speaker.as_deref(), d.claims[0].grade.as_deref())
        })
        .collect();
    assert_eq!(
        kept,
        [
            (Some("Mara Vell"), Some("saw it")),
            (Some("several users"), Some("heard it")),
            (None, None),
            (None, None),
            (None, None)
        ]
    );
    let remarks: Vec<_> = extraction
        .claims
        .iter()
        .filter(|c| c.claim_kind.as_deref() == Some("remark"))
        .collect();
    let said: Vec<Option<&Value>> = remarks
        .iter()
        .map(|c| c.attributes.get(SAID_BY_ATTRIBUTE))
        .collect();
    assert_eq!(
        said,
        [
            Some(&json!("Mara Vell")),
            Some(&json!("several users")),
            None,
            None,
            None
        ]
    );
    assert_eq!(remarks[1].attributes.get("grade"), Some(&json!("heard it")));
    let bound: Vec<Option<&str>> = remarks.iter().map(|c| c.attributed_to.as_deref()).collect();
    assert_eq!(
        bound,
        [Some("Mara Vell"), Some("several users"), None, None, None],
        "the same words go to the build's binding, which holds them only for a sourced record"
    );
    let prompt = &seen.lock().unwrap()[0].user;
    assert!(
        prompt.contains("  Grade, its evidence, strongest first: saw it | heard it."),
        "{prompt}"
    );
    assert!(
        prompt.contains(&format!("\"{}\"", super::voice::OWN_VOICE)),
        "the answer's word for the document's own voice is the one code reads"
    );
}

/// P6: the reader's framing follows the declared clock. A dated stream keeps
/// the shipped words byte for byte; a narrative is one work's parts in order;
/// a clock-less corpus is independent reference documents and nothing
/// supersedes.
#[test]
fn the_prompt_follows_the_declared_clock() {
    use crate::enrichment::ontology::SupersessionClock;

    let mut policies = policies();
    policies.change.clock = SupersessionClock::DocumentDate;
    let dated = super::contract_value(&policies)["prompt"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(dated.contains("in date order"), "{dated}");
    assert!(dated.contains("replaced by"), "{dated}");

    policies.change.clock = SupersessionClock::Narrative;
    let narrative = super::contract_value(&policies)["prompt"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        narrative.contains("in the order of one work's parts"),
        "{narrative}"
    );

    policies.change.clock = SupersessionClock::None;
    let none = super::contract_value(&policies)["prompt"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        none.contains("as independent reference documents"),
        "{none}"
    );
    assert!(!none.contains("replaced by"), "{none}");
}

/// The declared author is among a document's shown facts, as `validate`
/// says it is.
#[test]
fn the_declared_author_is_shown_beside_the_text() {
    let mut policies = policies();
    policies.change.document = Some(crate::enrichment::ontology::DocumentFieldsDecl {
        date: Some("date".into()),
        thread: None,
        id: None,
        author: Some("speaker".into()),
    });
    let shown = super::contract_value(&policies)["shown_fields"].clone();
    assert!(
        shown
            .as_array()
            .unwrap()
            .contains(&serde_json::json!("speaker")),
        "{shown}"
    );
}

/// A document a statement kind's `documents` does not admit says which kinds
/// it can state, beside its facts, and the rule for reading that line is
/// stated once; a corpus declaring no `documents` reads exactly as before.
#[tokio::test]
async fn a_document_shows_the_only_kinds_it_can_state() {
    let empty = json!({"particulars": [], "claims": []});
    let plain = policies();
    let (infer, seen) = scripted(vec![empty.clone()]);
    read(&window(), &plain, &Default::default(), &infer)
        .await
        .unwrap();
    let before = seen.lock().unwrap()[0].clone();
    assert!(!before.user.contains("States only"), "{}", before.user);

    let mut declared = policies();
    declared
        .shape
        .types
        .iter_mut()
        .find(|t| t.name == "reported_status")
        .unwrap()
        .documents = crate::enrichment::ontology::DocumentFilter::All(
        [("author".to_string(), vec!["ana".to_string()])].into(),
    );
    let (infer, seen) = scripted(vec![empty]);
    read(&window(), &declared, &Default::default(), &infer)
        .await
        .unwrap();
    let prompt = seen.lock().unwrap()[0].clone();
    let d1 = &prompt.user
        [prompt.user.find("=== d1 ===").unwrap()..prompt.user.find("=== d2 ===").unwrap()];
    let d2 = &prompt.user[prompt.user.find("=== d2 ===").unwrap()..];
    assert!(!d1.contains("States only"), "{d1}");
    assert!(d2.contains("States only: membership\n"), "{d2}");
    assert_eq!(
        prompt
            .user
            .matches("A document's \"States only\" line")
            .count(),
        1
    );
}

/// Statements naming no document of the window, whose quote no one document
/// holds (both hold "Issue 42", neither "was reopened"), leave every document
/// they might be read for unjudged, with the count: not "nothing applicable".
#[tokio::test]
async fn statements_naming_no_document_leave_the_window_unjudged_not_empty() {
    let answer = json!({
        "particulars": [{"ref": "p1", "type": "case", "name": "issue 42", "fields": {}}],
        "claims": [
            {"kind": "membership", "about": "p1", "source": "the first", "quote": "Issue 42", "fields": {}},
            {"kind": "reported_status", "about": "p1", "source": "the second", "quote": "Issue 42 was reopened.",
             "fields": {"status": "Closed"}}]});
    let (infer, _) = scripted(vec![answer]);
    let raw = read(&window(), &policies(), &Default::default(), &infer)
        .await
        .unwrap();
    let v: Value = serde_json::from_str(&raw).unwrap();
    for d in v["documents"].as_array().unwrap() {
        assert_eq!(d["status"], "could_not_judge", "{d}");
        assert!(
            d["reason"].as_str().unwrap().contains("2 statement(s)"),
            "{d}"
        );
    }
}

/// A statement that names no document of the window is placed in the one
/// document that holds its quote: the quote says where it was read. Failing
/// input, named: court-graph-bench at `window_chars = 6000` (2026-11-12),
/// where Flash wrote 19 statements with a quote and no `document`.
#[tokio::test]
async fn a_statement_naming_no_document_is_placed_by_its_quote() {
    let answer = json!({
        "particulars": [{"ref": "p1", "type": "case", "name": "issue 42", "fields": {}}],
        "claims": [
            {"kind": "membership", "about": "p1", "quote": "Issue 42 in uv is open.", "fields": {}},
            {"kind": "reported_status", "about": "p1", "source": "d1", "quote": "Issue 42 is now closed.",
             "fields": {"status": "Closed"}}]});
    let (infer, _) = scripted(vec![answer]);
    let raw = read(&window(), &policies(), &Default::default(), &infer)
        .await
        .unwrap();
    let v: Value = serde_json::from_str(&raw).unwrap();
    let docs = v["documents"].as_array().unwrap();
    assert_eq!(docs[0]["claims"][0]["kind"], "membership", "{}", docs[0]);
    assert_eq!(
        docs[1]["claims"][0]["evidence"], "Issue 42 is now closed.",
        "placed by its quote, whatever `source` said: {}",
        docs[1]
    );
}

/// A document's label under another key names the document, where the quote
/// alone cannot: both documents hold "Issue 42". Two different labels name
/// no one document. Failing input, named: court-graph-bench (2026-11-12),
/// `"doc": "d16"` on 15 of an answer's 21 statements.
#[tokio::test]
async fn a_document_label_under_another_key_names_the_document() {
    let answer = json!({
        "particulars": [{"ref": "p1", "type": "case", "name": "issue 42", "fields": {}}],
        "claims": [
            {"kind": "membership", "about": "p1", "doc": "d2", "quote": "Issue 42"},
            {"kind": "membership", "about": "p1", "doc": "d1", "source": "d2", "quote": "Issue 42"}]});
    let (infer, _) = scripted(vec![answer]);
    let raw = read(&window(), &policies(), &Default::default(), &infer)
        .await
        .unwrap();
    let v: Value = serde_json::from_str(&raw).unwrap();
    let docs = v["documents"].as_array().unwrap();
    assert_eq!(docs[1]["claims"].as_array().map_or(0, Vec::len), 1, "{raw}");
    assert_eq!(docs[0]["claims"].as_array().map_or(0, Vec::len), 0, "{raw}");
    assert_eq!(docs[0]["status"], "could_not_judge", "{}", docs[0]);
}

/// The whole-game twin re-reads only the windows whose documents changed
/// (quality/evidence-studies/WHOLE_GAME.md §0c): the recorded answer of a
/// window is found again by its prompt's hash, so the prompt must be a function
/// of the documents alone. A twin's corpus numbers its chunks afresh; the same
/// documents under other chunk ids must give the same prompt, byte for byte.
#[tokio::test]
async fn window_prompt_has_no_chunk_ids() {
    let empty = json!({"particulars": [], "claims": []});
    let policies = policies();
    let docs = [
        ("doc-a", "Issue 42 in uv is open.", r#"{"author":"ana"}"#),
        ("doc-b", "Issue 42 is now closed.", r#"{"author":"bo"}"#),
    ];
    let mut prompts = Vec::new();
    for first in [1u64, 7_001] {
        let rows: Vec<_> = docs
            .iter()
            .enumerate()
            .map(|(i, (id, body, meta))| row(first + i as u64, id, body, meta))
            .collect();
        let (infer, seen) = scripted(vec![empty.clone()]);
        read(
            &input_chapter(&rows),
            &policies,
            &Default::default(),
            &infer,
        )
        .await
        .unwrap();
        prompts.push(seen.lock().unwrap()[0].clone());
    }
    assert_eq!(prompts[0].system, prompts[1].system);
    assert_eq!(
        prompts[0].user, prompts[1].user,
        "renumbered chunks changed the prompt"
    );
    assert!(
        !prompts[1].user.contains("7001") && !prompts[1].user.contains("7002"),
        "{}",
        prompts[1].user
    );
}
