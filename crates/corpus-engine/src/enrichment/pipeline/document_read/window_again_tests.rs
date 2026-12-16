//! A window whose reading the reader's own checks mostly refuse is read once
//! more, and the reading they keep more of stands. Failing input, named:
//! zoracite's gate read of clue-13-t62 (2026-10-23) filed 242 of its 249
//! statements under the player, not the card; the window kept 7, and the
//! same request asked again gave 278 kept.

use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use super::super::tests::{policies, scripted};
use super::read;
use super::tests::window;
use crate::enrichment::asker::chat_key;
use crate::enrichment::pipeline::types::ChatPrompt;

/// The answers in turn, and each call's prompt and per-call budget.
type Seen = Arc<Mutex<Vec<(ChatPrompt, Option<u32>)>>>;

fn answering(answers: Vec<Value>) -> (crate::InferenceFn, Seen) {
    let seen: Seen = Arc::default();
    let queue = Arc::new(Mutex::new(answers.into_iter()));
    let kept = seen.clone();
    let f: crate::InferenceFn = Arc::new(move |p: &ChatPrompt, budget| {
        kept.lock().unwrap().push((p.clone(), budget));
        let next = queue.lock().unwrap().next().map(|v| v.to_string());
        Box::pin(async move {
            next.ok_or_else(|| crate::Error::Extraction("no scripted answer left".into()))
        })
    });
    (f, seen)
}

/// Two statements about a particular the answer never names: both refused.
fn refused() -> Value {
    json!({
        "particulars": [{"ref": "p1", "type": "case", "name": "issue 42", "fields": {}}],
        "claims": [
            {"kind": "membership", "about": "p9", "document": "d1", "quote": "Issue 42 in uv is open."},
            {"kind": "reported_status", "about": "p9", "document": "d2", "quote": "Issue 42 is now closed.",
             "fields": {"status": "Closed"}}]})
}

/// The same two statements about the particular named.
fn kept() -> Value {
    json!({
        "particulars": [{"ref": "p1", "type": "case", "name": "issue 42", "fields": {}}],
        "claims": [
            {"kind": "membership", "about": "p1", "document": "d1", "quote": "Issue 42 in uv is open."},
            {"kind": "reported_status", "about": "p1", "document": "d2", "quote": "Issue 42 is now closed.",
             "fields": {"status": "Closed"}}]})
}

fn claims(raw: &str) -> usize {
    let v: Value = serde_json::from_str(raw).unwrap();
    v["documents"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["claims"].as_array().map_or(0, Vec::len))
        .sum()
}

#[tokio::test]
async fn a_reading_mostly_refused_is_read_again_and_the_kept_reading_stands() {
    let (infer, seen) = answering(vec![refused(), kept()]);
    let raw = read(&window(), &policies(), &Default::default(), &infer)
        .await
        .unwrap();
    assert_eq!(claims(&raw), 2, "the second reading's statements: {raw}");
    let seen = seen.lock().unwrap();
    let [(first, a), (again, b)] = seen.as_slice() else {
        panic!("asked {} times, not twice", seen.len())
    };
    assert_eq!(first, again, "the same request, asked again");
    assert_ne!(
        chat_key(first, *a),
        chat_key(again, *b),
        "the answer store keys the second ask apart from the first, so it is a second sample, not the first's answer"
    );
}

#[tokio::test]
async fn a_second_reading_kept_less_leaves_the_first() {
    let mut half = kept();
    half["claims"][1]["about"] = json!("p9");
    let (infer, seen) = answering(vec![half, refused()]);
    let raw = read(&window(), &policies(), &Default::default(), &infer)
        .await
        .unwrap();
    // One of two refused is not most: the window is asked once. Its second
    // document, every statement refused, is then read alone, once
    // (`window_alone.rs`; here unanswered, so it stays as the window left it).
    let windows = |seen: &Seen| {
        seen.lock()
            .unwrap()
            .iter()
            .filter(|(p, _)| p.user.contains("Issue 42 in uv") && p.user.contains("now closed"))
            .count()
    };
    assert_eq!(windows(&seen), 1);
    assert_eq!(seen.lock().unwrap().len(), 2);
    assert_eq!(claims(&raw), 1);

    let (infer, seen) = answering(vec![refused(), refused()]);
    let raw = read(&window(), &policies(), &Default::default(), &infer)
        .await
        .unwrap();
    assert_eq!(windows(&seen), 2);
    assert_eq!(claims(&raw), 0, "neither kept anything: the first stands");
}

#[tokio::test]
async fn a_failed_second_ask_costs_nothing_the_first_kept() {
    let (infer, _) = scripted(vec![refused()]);
    let raw = read(&window(), &policies(), &Default::default(), &infer)
        .await
        .expect("the first reading stands when the second ask fails");
    assert_eq!(claims(&raw), 0);
}

/// Failing input, named: a reading whose 20 quotes no document held showed
/// nothing refused at the window, and validation then dropped all 20
/// (court-graph-all sec_00003, 2026-11-10). Quotes not in their documents
/// count against a reading: it is read again, and the reading that places more
/// stands.
#[tokio::test]
async fn a_reading_whose_quotes_its_documents_do_not_hold_is_read_again() {
    let mut invented = kept();
    invented["claims"][0]["quote"] = json!("Issue 42 was never filed in any tracker at all.");
    invented["claims"][1]["quote"] = json!("Nobody has looked at issue 42 since it was opened.");
    let (infer, seen) = answering(vec![invented, kept()]);
    let raw = read(&window(), &policies(), &Default::default(), &infer)
        .await
        .unwrap();
    assert_eq!(seen.lock().unwrap().len(), 2, "read again");
    assert_eq!(
        claims(&raw),
        2,
        "the reading whose quotes are placed stands: {raw}"
    );
}

/// One statement of d1 written five times, and nothing of d2.
fn looping() -> Value {
    let one = json!({"kind": "membership", "about": "p1", "document": "d1", "quote": "Issue 42 in uv is open."});
    json!({
        "particulars": [{"ref": "p1", "type": "case", "name": "issue 42", "fields": {}}],
        "claims": [one.clone(), one.clone(), one.clone(), one.clone(), one]})
}

/// Failing input, named: court-graph-all's recorded read (2026-11-10). 28 of
/// 200 window answers wrote one statement five times or more, closed and
/// well-formed, and the window's other documents were reported as stating
/// nothing; nothing was refused, so no window was read again.
#[tokio::test]
async fn an_answer_that_repeats_one_statement_is_read_again_and_judges_no_unread_document() {
    let (infer, seen) = answering(vec![looping(), kept()]);
    let raw = read(&window(), &policies(), &Default::default(), &infer)
        .await
        .unwrap();
    assert_eq!(
        seen.lock().unwrap().len(),
        2,
        "the repeating answer is asked again"
    );
    assert_eq!(
        claims(&raw),
        2,
        "two different statements outweigh one written five times: {raw}"
    );

    let (infer, _) = answering(vec![looping(), looping()]);
    let raw = read(&window(), &policies(), &Default::default(), &infer)
        .await
        .unwrap();
    assert_eq!(
        claims(&raw),
        1,
        "a statement written five times is kept once: {raw}"
    );
    let v: Value = serde_json::from_str(&raw).unwrap();
    let d2 = &v["documents"][1];
    assert_eq!(d2["status"], "could_not_judge", "{d2}");
    assert!(
        d2["reason"]
            .as_str()
            .is_some_and(|r| r.contains("one statement 5 times")),
        "a document the repeating answer never reached is not 'nothing applicable': {d2}"
    );
}

/// The same statement twice is a slip, not a loop: the window is not asked
/// again for it, and its other document's silence stands.
#[tokio::test]
async fn a_statement_written_twice_is_not_a_repeating_answer() {
    let one = json!({"kind": "membership", "about": "p1", "document": "d1", "quote": "Issue 42 in uv is open."});
    let twice = json!({
        "particulars": [{"ref": "p1", "type": "case", "name": "issue 42", "fields": {}}],
        "claims": [one.clone(), one]});
    let (infer, seen) = answering(vec![twice]);
    let raw = read(&window(), &policies(), &Default::default(), &infer)
        .await
        .unwrap();
    assert_eq!(seen.lock().unwrap().len(), 1);
    let v: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(v["documents"][1]["status"], "nothing_applicable", "{raw}");
}

/// One statement written three times as three different lines: under its
/// document's label, under another's (moved to the document that holds the
/// quote) and under none (placed by its quote). Read, they are one statement
/// written three times. Failing input, named: court-graph-bench at
/// `window_chars = 6000` (sec_00012, 2026-11-12), an answer under the schema
/// with one quote under 33 labels; 27 documents were reported as stating
/// nothing and the answer was not seen to repeat.
#[tokio::test]
async fn copies_under_different_labels_are_a_repeating_answer() {
    let one = |document: Option<&str>| {
        let mut c =
            json!({"kind": "membership", "about": "p1", "quote": "Issue 42 in uv is open."});
        if let Some(d) = document {
            c["document"] = json!(d);
        }
        c
    };
    let answer = json!({
        "particulars": [{"ref": "p1", "type": "case", "name": "issue 42", "fields": {}}],
        "claims": [one(Some("d1")), one(Some("d2")), one(None)]});
    let (infer, seen) = answering(vec![answer.clone(), answer]);
    let raw = read(&window(), &policies(), &Default::default(), &infer)
        .await
        .unwrap();
    assert_eq!(seen.lock().unwrap().len(), 2, "asked again");
    assert_eq!(claims(&raw), 1, "{raw}");
    let v: Value = serde_json::from_str(&raw).unwrap();
    let d2 = &v["documents"][1];
    assert_eq!(d2["status"], "could_not_judge", "{d2}");
    assert!(
        d2["reason"]
            .as_str()
            .is_some_and(|r| r.contains("one statement 3 times")),
        "{d2}"
    );
}

/// `question_keys` gives the keys of the questions `read` asks, in the order
/// it asks them, with no model asked: a comparison of two reads finds each
/// read's recorded answer to a window by them (`ceek-enrich disagreements`,
/// spec/ONTOLOGY.md 4.5).
#[tokio::test]
async fn question_keys_are_the_keys_a_read_asks() {
    let (infer, seen) = answering(vec![refused(), kept()]);
    read(&window(), &policies(), &Default::default(), &infer)
        .await
        .unwrap();
    let asked: Vec<String> = seen
        .lock()
        .unwrap()
        .iter()
        .map(|(p, budget)| chat_key(p, *budget))
        .collect();
    assert_eq!(
        super::question_keys(&window(), &policies(), &Default::default()),
        asked
    );
}
