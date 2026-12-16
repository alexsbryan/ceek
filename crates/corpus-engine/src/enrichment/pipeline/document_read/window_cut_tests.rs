//! An answer that never closes is read for what it holds, and one cut at its
//! output budget says so. Failing input, named: zoracite's length sweep
//! (2026-10-23) read a 300-turn record in 20,000-char windows; one window's
//! answer ran to the 64k budget and stopped inside its claims array, and the
//! window failed whole as "no recognisable JSON object", its statements read
//! before the cut lost and the cause misnamed. clue-12-t51's gate answer,
//! complete but for its final `}`, failed the same way.

use std::sync::Arc;

use serde_json::{json, Value};

use super::super::tests::policies;
use super::read;
use super::tests::window;

/// Answers each ask with the next of `texts`, as written.
fn texts(texts: Vec<String>) -> crate::InferenceFn {
    let queue = Arc::new(std::sync::Mutex::new(texts.into_iter()));
    Arc::new(move |_, _| {
        let next = queue.lock().unwrap().next();
        Box::pin(async move {
            next.ok_or_else(|| crate::Error::Extraction("no scripted answer left".into()))
        })
    })
}

/// Two statements, one in each document.
fn answer() -> String {
    json!({
        "particulars": [{"ref": "p1", "type": "case", "name": "issue 42", "fields": {}}],
        "claims": [
            {"kind": "membership", "about": "p1", "document": "d1", "quote": "Issue 42 in uv is open.", "fields": {}},
            {"kind": "reported_status", "about": "p1", "document": "d2", "quote": "Issue 42 is now closed.",
             "fields": {"status": "Closed"}}]})
    .to_string()
}

fn documents(raw: &str) -> Vec<Value> {
    let v: Value = serde_json::from_str(raw).unwrap();
    v["documents"].as_array().unwrap().clone()
}

#[tokio::test]
async fn a_cut_answer_keeps_what_it_read_and_says_it_was_cut() {
    let whole = answer();
    let cut = &whole[..whole.find("Issue 42 is now").unwrap()];
    let infer = texts(vec![format!("<think>a long reading</think>\n{cut}")]);
    let raw = read(&window(), &policies(), &Default::default(), &infer)
        .await
        .expect("the statements read before the cut are kept");
    let docs = documents(&raw);
    let (a, b) = (&docs[0], &docs[1]);
    assert_eq!(a["claims"].as_array().map_or(0, Vec::len), 1, "{raw}");
    assert_eq!(a["status"], "read");
    assert!(
        a["reason"]
            .as_str()
            .is_some_and(|r| r.contains("cut at its output budget")),
        "a document read before the cut says the window was cut: {a}"
    );
    assert_eq!(b["status"], "could_not_judge", "{b}");
    assert!(
        b["reason"]
            .as_str()
            .is_some_and(|r| r.contains("cut at its output budget")),
        "a document with nothing read before the cut is not 'nothing applicable': {b}"
    );
}

#[tokio::test]
async fn an_answer_missing_its_last_brace_is_read_whole_and_not_called_cut() {
    let whole = answer();
    let infer = texts(vec![whole[..whole.len() - 1].to_string()]);
    let raw = read(&window(), &policies(), &Default::default(), &infer)
        .await
        .expect("an answer whose statements all closed is read");
    let docs = documents(&raw);
    let claims: usize = docs
        .iter()
        .map(|d| d["claims"].as_array().map_or(0, Vec::len))
        .sum();
    assert_eq!(claims, 2, "{raw}");
    assert!(
        docs.iter().all(|d| d.get("reason").is_none()),
        "its statement list closed: not cut: {raw}"
    );
}

#[tokio::test]
async fn an_answer_cut_before_any_statement_fails_naming_the_cut() {
    let infer = texts(vec![
        "<think>reasoning that used the budget</think>\n{\"particul".to_string(),
        "<think>again</think>\n{\"particul".to_string(),
    ]);
    let err = read(&window(), &policies(), &Default::default(), &infer)
        .await
        .expect_err("nothing was read")
        .to_string();
    assert!(
        err.contains("ended before it closed") && err.contains("window_chars"),
        "the cause and the remedy are named: {err}"
    );
}

/// A reading cut at its budget leaves a document unjudged, so the window is
/// asked once more, and the whole second reading stands.
#[tokio::test]
async fn a_cut_reading_is_read_again_and_the_whole_one_stands() {
    let whole = answer();
    let cut = whole[..whole.find("Issue 42 is now").unwrap()].to_string();
    let infer = texts(vec![cut, whole]);
    let raw = read(&window(), &policies(), &Default::default(), &infer)
        .await
        .unwrap();
    let docs = documents(&raw);
    assert!(
        docs.iter().all(|d| d["status"] == "read"),
        "the second, whole reading stands: {raw}"
    );
}

/// A reasoning closed for the model that goes on in the answer and closes
/// again: the answer is what follows the last close. Failing input, named:
/// court-graph-bench (2026-11-12, sec_00011 at temperature 0.7): drafts after
/// the forced close, a second `</think>`, then the answer.
#[tokio::test]
async fn the_answer_is_what_follows_the_last_close_of_the_reasoning() {
    let drafts = r#"","quote":"...","document":"d1"} Maybe {"kind": "membership" is right. Draft: {"particulars":[],"claims":[{"kind":"guess"}]}"#;
    let infer = texts(vec![format!(
        "<think>reading</think>\n\n{drafts}\nFinal JSON.\n</think>\n\n{}",
        answer()
    )]);
    let raw = read(&window(), &policies(), &Default::default(), &infer)
        .await
        .expect("the answer after the last close is read");
    let docs = documents(&raw);
    assert_eq!(docs[0]["claims"].as_array().map_or(0, Vec::len), 1, "{raw}");
    assert_eq!(docs[1]["claims"].as_array().map_or(0, Vec::len), 1, "{raw}");
}

/// An unclosed answer that no particular or statement can be read from is
/// not a window that states nothing: no document is judged, and the window
/// is asked again (the second answer here is the first again).
#[tokio::test]
async fn an_unclosed_answer_with_nothing_readable_is_not_an_empty_window() {
    let drafts =
        r#"","quote":"...","doc":"d1"} Maybe {"kind": "membership", and "claims": [] or so"#;
    let infer = texts(vec![drafts.to_string(), drafts.to_string()]);
    let raw = read(&window(), &policies(), &Default::default(), &infer)
        .await
        .unwrap();
    for d in documents(&raw) {
        assert_eq!(d["status"], "could_not_judge", "{d}");
        assert!(
            d["reason"]
                .as_str()
                .is_some_and(|r| r.contains("no particular or statement could be read")),
            "{d}"
        );
    }

    let infer = texts(vec![drafts.to_string(), answer()]);
    let raw = read(&window(), &policies(), &Default::default(), &infer)
        .await
        .unwrap();
    let docs = documents(&raw);
    assert_eq!(
        docs[0]["claims"].as_array().map_or(0, Vec::len),
        1,
        "asked again: {raw}"
    );
}
