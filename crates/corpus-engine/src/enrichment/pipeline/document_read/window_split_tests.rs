//! A window read as verdicts whose answer cannot be read, asked and asked
//! again, is read again in halves, down to one document; a document still
//! unreadable alone is reported `could_not_judge`, never dropped. Failing
//! input, named: rung 8 attempt 5 (2026-12-01), window sec_00167, 19
//! documents, answered `{` and 49,063 characters of whitespace twice; the
//! chapter failed and its 19 documents went unjudged.

use std::sync::{Arc, Mutex};

use serde_json::{json, Map, Value};

use super::super::tests::{input_chapter, row};
use super::read_as;
use crate::enrichment::asker::chat_key;
use crate::enrichment::pipeline::types::ChatPrompt;
use crate::recipe_ontology::OntologyBlock;

const TRACKER: &str = r#"
[[types]]
name = "issue"
kind = "entity"
attributes = [{ name = "number", type = "text" }]
identity = ["number"]
source = { metadata = ["issue_number"], attributes = { number = "value" } }

[[types]]
name = "report"
kind = "claim"
force = "assertive"
subject = "issue"
description = "A statement of where an issue stands."
attributes = [{ name = "stance", type = "text", values = ["open", "closed"] }]
"#;

fn policies() -> crate::enrichment::ontology::OntologyPolicies {
    OntologyBlock {
        version: 1,
        body: toml::from_str(TRACKER).unwrap(),
    }
    .policies()
    .unwrap()
}

/// Four comments, the middle two on one issue, so the halves `[d1, d2]` and
/// `[d3, d4]` each name issue 7.
fn chapter() -> crate::enrichment::pipeline::types::ChapterInput {
    input_chapter(&[
        row(
            1,
            "issue-5-c1",
            "Issue five is still open here.",
            r#"{"issue_number":"5"}"#,
        ),
        row(
            2,
            "issue-7-c1",
            "Issue seven is closed now.",
            r#"{"issue_number":"7"}"#,
        ),
        row(
            3,
            "issue-7-c2",
            "Issue seven reopened today.",
            r#"{"issue_number":"7"}"#,
        ),
        row(
            4,
            "issue-9-c1",
            "Issue nine was closed long ago.",
            r#"{"issue_number":"9"}"#,
        ),
    ])
}

/// The flood sec_00167 answered: `{`, then `\r\n ` until the budget.
fn flood() -> String {
    format!("{{\n {}", "\r\n ".repeat(16_000))
}

/// What the verdict schema asks, answered: each judged document's first
/// line, with the kind the schema allows there.
fn honest(schema: &Value) -> String {
    let mut answer = Map::new();
    for label in schema["required"].as_array().unwrap() {
        let label = label.as_str().unwrap();
        let items = &schema["properties"][label]["items"];
        let item = items["anyOf"].get(0).unwrap_or(items);
        let line = &item["properties"]["line"]["enum"][0];
        let kind = &item["properties"]["kind"]["const"];
        answer.insert(label.into(), json!([{"line": line, "kind": kind}]));
    }
    Value::Object(answer).to_string()
}

type Seen = Arc<Mutex<Vec<(ChatPrompt, Option<u32>)>>>;

/// A scripted daemon: a window of more than `floods_above` judged documents
/// is answered with the flood, any other honestly.
fn daemon(floods_above: usize) -> (crate::InferenceFn, Seen) {
    let seen: Seen = Arc::default();
    let kept = seen.clone();
    let f: crate::InferenceFn = Arc::new(move |p: &ChatPrompt, budget| {
        kept.lock().unwrap().push((p.clone(), budget));
        let schema = p
            .response_schema
            .clone()
            .expect("a verdict read asks under its schema");
        let judged = schema["required"].as_array().map_or(0, Vec::len);
        let answer = if judged > floods_above {
            flood()
        } else {
            honest(&schema)
        };
        Box::pin(async move { Ok(answer) })
    });
    (f, seen)
}

fn documents(raw: &str) -> Vec<Value> {
    let v: Value = serde_json::from_str(raw).unwrap();
    v["documents"].as_array().unwrap().clone()
}

/// The whole window floods twice and its halves answer: the chapter is read,
/// every document judged in the chapter's order, as if read once: issue 7's
/// two documents, read in different halves, name one particular.
#[tokio::test]
async fn a_flooded_window_is_read_in_halves() {
    let chapter = chapter();
    let (infer, seen) = daemon(2);
    let raw = read_as(&chapter, &policies(), &Default::default(), &infer, true)
        .await
        .expect("the chapter is read");
    let documents = documents(&raw);
    let ids: Vec<&str> = documents
        .iter()
        .map(|d| d["document_id"].as_str().unwrap())
        .collect();
    let expected: Vec<String> = chapter
        .source_documents
        .iter()
        .map(|d| d.key().to_string())
        .collect();
    assert_eq!(ids, expected);
    for d in &documents {
        assert_eq!(d["status"], "read", "{d}");
        assert_eq!(d["claims"].as_array().map_or(0, Vec::len), 1, "{d}");
    }
    let refs: Vec<&str> = documents
        .iter()
        .map(|d| d["claims"][0]["subject_local_ref"].as_str().unwrap())
        .collect();
    assert_eq!(refs, ["sec_1/p1", "sec_1/p2", "sec_1/p2", "sec_1/p3"]);
    // The window asked and asked again, then each half once: four
    // questions, each with its own key.
    let seen = seen.lock().unwrap();
    let judged: Vec<usize> = seen
        .iter()
        .map(|(p, _)| {
            p.response_schema.as_ref().unwrap()["required"]
                .as_array()
                .unwrap()
                .len()
        })
        .collect();
    assert_eq!(judged, [4, 4, 2, 2]);
    let mut keys: Vec<String> = seen.iter().map(|(p, b)| chat_key(p, *b)).collect();
    keys.sort();
    keys.dedup();
    assert_eq!(keys.len(), 4);
    assert!(seen[2].0.user.contains("Issue five") && !seen[2].0.user.contains("Issue nine"));
    assert!(seen[3].0.user.contains("Issue nine") && !seen[3].0.user.contains("Issue five"));
}

/// A daemon that floods every window, a single document's too: each
/// document is reported `could_not_judge`, with why, none dropped.
#[tokio::test]
async fn a_document_unreadable_alone_is_could_not_judge_named() {
    let chapter = chapter();
    let (infer, seen) = daemon(0);
    let raw = read_as(&chapter, &policies(), &Default::default(), &infer, true)
        .await
        .expect("the chapter is reported, not failed");
    let documents = documents(&raw);
    assert_eq!(documents.len(), 4);
    for d in &documents {
        assert_eq!(d["status"], "could_not_judge", "{d}");
        let reason = d["reason"].as_str().unwrap();
        assert!(
            reason.contains("nor its own read alone, asked twice")
                && reason.contains("verdicts could not be read"),
            "{reason}"
        );
    }
    // 4 documents: the window, two halves, four singles, each asked twice.
    assert_eq!(seen.lock().unwrap().len(), 14);
}

/// A window whose first answer reads asks nothing more: the split is only
/// after the second ask, so a read with no failure asks what it asked before.
#[tokio::test]
async fn a_readable_window_is_asked_once() {
    let (infer, seen) = daemon(usize::MAX);
    read_as(&chapter(), &policies(), &Default::default(), &infer, true)
        .await
        .unwrap();
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].1, None);
}
