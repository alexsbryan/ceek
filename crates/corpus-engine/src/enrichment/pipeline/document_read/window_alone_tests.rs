//! A document of a window whose every statement was refused is read again
//! alone, once, and the reader's own verdict there stands: `read` with what it
//! kept, or `nothing_applicable` when it states nothing; refused again, it
//! stays `could_not_judge`. Failing input, named: rung 8 attempt 6's
//! miniature (2026-12-01), one document whose one fix statement was refused
//! (`required`: its `change` not named in the claim's quote).

use std::sync::{Arc, Mutex};

use serde_json::{json, Map, Value};

use super::super::super::tests::{input_chapter, row};
use super::super::read_as;
use crate::enrichment::asker::chat_key;
use crate::enrichment::pipeline::types::{ChapterInput, ChatPrompt};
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
"#;

fn policies() -> crate::enrichment::ontology::OntologyPolicies {
    OntologyBlock {
        version: 1,
        body: toml::from_str(TRACKER).unwrap(),
    }
    .policies()
    .unwrap()
}

const META: &str = r#"{"issue_number":"9580","change_names":["9581 <9581@changes.test>"]}"#;
const FIXED: &str = "Should be fixed by #9581.";
/// Its first line does not name the change; its second does.
const WORKS: &str = "It works for me now.\nThanks for the patch in #9581.";

fn two() -> ChapterInput {
    input_chapter(&[
        row(1, "issue-9580-c1", FIXED, META),
        row(2, "issue-9580-c2", WORKS, META),
    ])
}

type Seen = Arc<Mutex<Vec<(ChatPrompt, Option<u32>)>>>;

/// The keys of the numbered lines the prompt shows under document `label`:
/// each line's number and first eight words, as the verdict schema keys them.
fn shown_keys(user: &str, label: &str) -> Vec<String> {
    let head = format!("=== {label} ===");
    let Some(at) = user.find(&head) else {
        return Vec::new();
    };
    let rest = &user[at + head.len()..];
    let rest = &rest[..rest.find("\n=== ").unwrap_or(rest.len())];
    rest.lines()
        .filter_map(|line| {
            let (n, text) = line.trim().strip_prefix('[')?.split_once("] ")?;
            n.parse::<usize>().ok()?;
            let opening: Vec<&str> = text.split_whitespace().take(8).collect();
            Some(format!("[{n}] {}", opening.join(" ")))
        })
        .collect()
}

/// The first value the schema offers a fix statement's `change` anywhere.
fn some_change(schema: &Value) -> Value {
    fn find(v: &Value) -> Option<Value> {
        match v {
            Value::Object(m) => m
                .get("change")
                .and_then(|c| c["enum"].get(0).cloned())
                .or_else(|| m.values().find_map(find)),
            Value::Array(a) => a.iter().find_map(find),
            _ => None,
        }
    }
    find(schema).expect("a change is listed")
}

/// A scripted reader that does not keep to the verdict schema's line offers,
/// as a host that does not enforce the schema may not: every judged
/// document's shown line opening with one of `lines` (for a window of several
/// documents) or of `alone` (for a window of one) is listed as a fix
/// statement naming a change the schema lists, whether or not the schema
/// offers that line the kind.
fn reader(
    lines: &'static [&'static str],
    alone: &'static [&'static str],
) -> (crate::InferenceFn, Seen) {
    let seen: Seen = Arc::default();
    let kept = seen.clone();
    let f: crate::InferenceFn = Arc::new(move |p: &ChatPrompt, budget| {
        kept.lock().unwrap().push((p.clone(), budget));
        let schema = p.response_schema.clone().expect("read as verdicts");
        let labels = schema["required"].as_array().unwrap().clone();
        let wanted = if labels.len() > 1 { lines } else { alone };
        let change = some_change(&schema);
        let mut answer = Map::new();
        for label in &labels {
            let label = label.as_str().unwrap();
            let listed: Vec<Value> = shown_keys(&p.user, label)
                .into_iter()
                .filter(|k| wanted.iter().any(|w| k.contains(w)))
                .map(|k| json!({"line": k, "kind": "fix_statement", "change": change}))
                .collect();
            answer.insert(label.into(), Value::Array(listed));
        }
        let answer = Value::Object(answer).to_string();
        Box::pin(async move { Ok(answer) })
    });
    (f, seen)
}

fn documents(raw: &str) -> Vec<Value> {
    let v: Value = serde_json::from_str(raw).unwrap();
    v["documents"].as_array().unwrap().clone()
}

fn judged(seen: &Seen) -> Vec<usize> {
    seen.lock()
        .unwrap()
        .iter()
        .map(|(p, _)| {
            p.response_schema.as_ref().unwrap()["required"]
                .as_array()
                .unwrap()
                .len()
        })
        .collect()
}

/// The window lists the line that does not name the change, which `required`
/// refuses; read alone, the reader lists the line that does, and it is kept.
/// One more question, with its own key, and the particular is the window's.
#[tokio::test]
async fn a_document_whose_every_statement_was_refused_is_read_again_alone() {
    let (infer, seen) = reader(&["Should be fixed", "It works"], &["Thanks for"]);
    let raw = read_as(&two(), &policies(), &Default::default(), &infer, true)
        .await
        .unwrap();
    let documents = documents(&raw);
    assert_eq!(documents[0]["status"], "read", "{}", documents[0]);
    let d = &documents[1];
    assert_eq!(d["status"], "read", "{d}");
    assert_eq!(d["claims"].as_array().unwrap().len(), 1, "{d}");
    assert!(
        d["claims"][0]["evidence"]
            .as_str()
            .unwrap()
            .contains("#9581"),
        "{d}"
    );
    assert!(
        d.get("refused").is_none(),
        "the window's refusal is not carried: {d}"
    );
    assert!(
        d["reason"]
            .as_str()
            .unwrap()
            .contains("read again alone, once"),
        "{d}"
    );
    assert_eq!(
        d["claims"][0]["subject_local_ref"], documents[0]["claims"][0]["subject_local_ref"],
        "one particular, one reference"
    );
    assert_eq!(judged(&seen), [2, 1]);
    let seen = seen.lock().unwrap();
    assert_ne!(
        chat_key(&seen[0].0, seen[0].1),
        chat_key(&seen[1].0, seen[1].1)
    );
    assert_eq!(seen[1].1, None, "the first ask's budget");
    assert!(seen[1].0.user.contains("It works") && !seen[1].0.user.contains("Should be fixed"));
}

/// Read alone, the reader lists no line: its own verdict is that the document
/// states nothing, and that stands.
#[tokio::test]
async fn read_alone_and_stating_nothing_is_nothing_applicable() {
    let (infer, seen) = reader(&["Should be fixed", "It works"], &[]);
    let raw = read_as(&two(), &policies(), &Default::default(), &infer, true)
        .await
        .unwrap();
    let d = &documents(&raw)[1];
    assert_eq!(d["status"], "nothing_applicable", "{d}");
    assert_eq!(judged(&seen), [2, 1]);
}

/// Read alone, the reader lists the same line again, which `required` refuses
/// again: the document stays `could_not_judge`, its refusal and both reasons
/// named, and no rule turns it into `nothing_applicable`.
#[tokio::test]
async fn refused_again_alone_stays_could_not_judge() {
    let (infer, seen) = reader(&["Should be fixed", "It works"], &["It works"]);
    let raw = read_as(&two(), &policies(), &Default::default(), &infer, true)
        .await
        .unwrap();
    let d = &documents(&raw)[1];
    assert_eq!(d["status"], "could_not_judge", "{d}");
    assert!(d["claims"].as_array().is_none_or(Vec::is_empty), "{d}");
    let refused = d["refused"].as_array().unwrap();
    assert!(
        refused.iter().all(|r| r["reason"]
            .as_str()
            .unwrap()
            .contains("required field `change`")),
        "{d}"
    );
    let reason = d["reason"].as_str().unwrap();
    assert!(
        reason.contains("every statement the window read here (1) was refused")
            && reason.contains("read again alone, once")
            && reason.contains("still not judged"),
        "{reason}"
    );
    assert_eq!(judged(&seen), [2, 1], "asked alone once, never again");
}

/// A window with no such document asks nothing more: a store without one
/// replays as before.
#[tokio::test]
async fn a_window_with_nothing_refused_asks_nothing_more() {
    let (infer, seen) = reader(&["Should be fixed", "Thanks for"], &["Thanks for"]);
    let raw = read_as(&two(), &policies(), &Default::default(), &infer, true)
        .await
        .unwrap();
    for d in documents(&raw) {
        assert_eq!(d["status"], "read", "{d}");
        assert!(d.get("reason").is_none(), "{d}");
    }
    assert_eq!(judged(&seen), [2]);
}

/// A window of one document is not read again alone: its read was the
/// document's alone (asked, and asked again as a reading refused most is).
#[tokio::test]
async fn a_window_of_one_document_is_not_read_again_alone() {
    let (infer, seen) = reader(&[], &["It works"]);
    let one = input_chapter(&[row(2, "issue-9580-c2", WORKS, META)]);
    let raw = read_as(&one, &policies(), &Default::default(), &infer, true)
        .await
        .unwrap();
    let d = &documents(&raw)[0];
    assert_eq!(d["status"], "could_not_judge", "{d}");
    assert!(
        !d["reason"].as_str().unwrap().contains("read again alone"),
        "{d}"
    );
    assert_eq!(judged(&seen), [1, 1]);
}

/// A scripted reader that keeps to the verdict schema and lists every fix
/// statement it offers: each line a fix-statement item offers, with the first
/// change that item offers it.
fn keeping() -> (crate::InferenceFn, Seen) {
    let seen: Seen = Arc::default();
    let kept = seen.clone();
    let f: crate::InferenceFn = Arc::new(move |p: &ChatPrompt, budget| {
        kept.lock().unwrap().push((p.clone(), budget));
        let schema = p.response_schema.clone().expect("read as verdicts");
        let mut answer = Map::new();
        for label in schema["required"].as_array().unwrap() {
            let label = label.as_str().unwrap();
            let item = &schema["properties"][label]["items"];
            let items = item["anyOf"]
                .as_array()
                .cloned()
                .unwrap_or_else(|| vec![item.clone()]);
            let listed: Vec<Value> = items
                .iter()
                .filter(|i| i["properties"]["kind"]["const"] == "fix_statement")
                .flat_map(|i| {
                    let change = i["properties"]["change"]["enum"][0].clone();
                    i["properties"]["line"]["enum"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|k| json!({"line": k, "kind": "fix_statement", "change": change}))
                        .collect::<Vec<_>>()
                })
                .collect();
            answer.insert(label.into(), Value::Array(listed));
        }
        let answer = Value::Object(answer).to_string();
        Box::pin(async move { Ok(answer) })
    });
    (f, seen)
}

/// The schema offers a fix statement only on a line that names the change it
/// gives, so a reader that keeps to it states none that `required` refuses:
/// "It works for me now." names no change and is not offered one, and a
/// document of only that line is not asked the kind. Failing input, named:
/// rung 8 attempt 6's miniature (2026-12-01), where every line was offered
/// every listed change, and a document's one fix statement gave a change its
/// line did not name: 1 of 584 documents could_not_judge, 2 of 584 after the
/// re-read alone (c735c93e).
#[tokio::test]
async fn a_line_is_offered_only_the_change_it_names() {
    let (infer, seen) = keeping();
    let three = input_chapter(&[
        row(1, "issue-9580-c1", FIXED, META),
        row(2, "issue-9580-c2", WORKS, META),
        row(3, "issue-9580-c3", "It works for me now.", META),
    ]);
    let raw = read_as(&three, &policies(), &Default::default(), &infer, true)
        .await
        .unwrap();
    let documents = documents(&raw);
    for d in &documents {
        assert_ne!(d["status"], "could_not_judge", "{d}");
        assert!(d["refused"].as_array().is_none_or(Vec::is_empty), "{d}");
    }
    assert_eq!(documents[1]["status"], "read", "{}", documents[1]);
    let claims = documents[1]["claims"].as_array().unwrap();
    assert_eq!(claims.len(), 1, "{}", documents[1]);
    assert!(claims[0]["evidence"].as_str().unwrap().contains("#9581"));
    assert_eq!(
        documents[2]["status"], "nothing_applicable",
        "{}",
        documents[2]
    );
    assert_eq!(
        judged(&seen),
        [2],
        "asked once, the third document not judged"
    );
    let schema = seen.lock().unwrap()[0].0.response_schema.clone().unwrap();
    assert!(
        !schema.to_string().contains("It works for me now"),
        "no line naming no change is offered: {schema}"
    );
}
