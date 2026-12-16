// SPDX-License-Identifier: AGPL-3.0-or-later
use std::net::SocketAddr;
use std::path::Path;
use std::sync::{Arc, Mutex};

use oicp_client::zai::{Endpoint, Zai};
use serde_json::{json, Value};

use super::super::{revision, Models};
use super::*;

/// What the fake endpoint answers a prompt: the reply's content, or `None`
/// to refuse the call.
pub(crate) type Answer = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// An OpenAI-shaped chat endpoint on loopback answering `answer`, and every
/// prompt it was asked, in order.
pub(crate) async fn fake(answer: Answer) -> (SocketAddr, Arc<Mutex<Vec<String>>>) {
    use axum::routing::post;
    let seen = Arc::new(Mutex::new(Vec::new()));
    let kept = seen.clone();
    let route = post(move |axum::Json(body): axum::Json<Value>| {
        let (answer, kept) = (answer.clone(), kept.clone());
        async move {
            let prompt = body["messages"]
                .as_array()
                .and_then(|m| m.last())
                .and_then(|m| m["content"].as_str())
                .unwrap_or_default()
                .to_string();
            kept.lock().unwrap().push(prompt.clone());
            let Some(content) = answer(&prompt) else {
                return Err(axum::http::StatusCode::BAD_REQUEST);
            };
            Ok(axum::Json(json!({
                "choices": [{"message": {"content": content}, "finish_reason": "stop"}],
                "usage": {"prompt_tokens": 1, "completion_tokens": 1},
            })))
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            axum::Router::new().route("/v1/chat/completions", route),
        )
        .await
        .unwrap();
    });
    (addr, seen)
}

/// The same reply to every prompt.
pub(crate) fn always(reply: &str) -> Answer {
    let reply = reply.to_string();
    Arc::new(move |_| Some(reply.clone()))
}

/// Every call refused.
pub(crate) fn refusing() -> Answer {
    Arc::new(|_| None)
}

/// The fake at `addr`, its answers kept in `store`.
pub(crate) fn zai(addr: SocketAddr, store: &Path) -> Zai {
    let endpoint = Endpoint {
        url: format!("http://{addr}/v1/chat/completions"),
        model: "reader".into(),
        max_concurrency: 4,
        isaura: None,
    };
    Zai::at(endpoint, store, Some("k".into())).unwrap()
}

/// `zai` at every endpoint.
pub(crate) fn models(zai: &Zai) -> Models<'_> {
    Models {
        cheap: zai,
        reader: zai,
        second: zai,
        in_flight: 1,
    }
}

pub(crate) fn asker<'a>(models: &'a Models<'a>) -> Asker<'a> {
    Asker::new(models, crate::consult::host::Knobs::default())
}

/// A made-up book: two sentences of context before, the window, one after.
pub(crate) const BEFORE: &str = "The harbour town kept its records in a single ledger. ";
pub(crate) const WINDOW: &str = "In the dry years the river fell below the old mill, and the millers moved upstream. Some travellers wrote that the mill had never turned at all, which the records do not bear out.";
pub(crate) const AFTER: &str = " By the next spring the ledger was full.";

pub(crate) fn book() -> Vec<char> {
    format!("{BEFORE}{WINDOW}{AFTER}").chars().collect()
}

/// The window's place in [`book`].
pub(crate) fn window() -> (usize, usize) {
    let a = BEFORE.chars().count();
    (a, a + WINDOW.chars().count())
}

/// `frame`'s passage read against a fake answering `answer`: the reading,
/// and the prompts the fake was asked.
async fn read_with(
    answer: Answer,
    book: &[char],
    at: (usize, usize),
) -> (Result<PassageClaim, Unread>, Vec<String>) {
    let (addr, seen) = fake(answer).await;
    let dir = tempfile::tempdir().unwrap();
    let zai = zai(addr, &dir.path().join("reader.jsonl"));
    let models = models(&zai);
    let got = read_passage(&asker(&models), &Frame::new(book, at)).await;
    let seen = seen.lock().unwrap().clone();
    (got, seen)
}

fn statement(anchor: &str, voice: &str, cue: &str, conditions: Value) -> Value {
    json!({"says": "A statement.", "anchor": anchor, "conditions": conditions, "voice": voice, "cue": cue})
}

#[tokio::test]
async fn every_word_is_found_in_the_frame_or_dropped_and_counted() {
    let book = book();
    let reply = json!({"statements": [
        statement("the river fell below the old mill", "author", "", json!([
            {"words": "In the dry years", "kind": "time"},
            {"words": "in a single ledger", "kind": "scope"},
            {"words": "only on feast days", "kind": "condition"},
            {"words": "the millers moved upstream", "kind": "degree"},
        ])),
        statement("the mill had never turned at all", "rebutted", "Some travellers wrote", json!([
            {"words": "In the dry years", "kind": "mood"},
        ])),
        statement("the ledger was full", "author", "", json!([])),
        statement("the millers moved upstream", "reported", "as the abbot claimed", json!([])),
        statement("the records do not bear out", "author", "", json!([])),
    ]});
    let (got, seen) = read_with(always(&reply.to_string()), &book, window()).await;
    let got = got.expect("a reply in the reading's shape");
    let frame = Frame::new(&book, window());
    let anchors: Vec<String> = got
        .statements
        .iter()
        .map(|s| frame.words(s.anchor))
        .collect();
    assert_eq!(
        anchors,
        [
            "the river fell below the old mill",
            "the mill had never turned at all",
            "the millers moved upstream"
        ],
        "the third statement's anchor stands after the window, not in it"
    );
    assert_eq!(
        got.dropped,
        Dropped {
            anchor: 1,
            voice: 0,
            condition: 2,
            cue: 1,
            over: 2
        },
        "a condition not in the book and one of an unknown kind; a cue not in the book; the fifth statement and the fourth condition"
    );
    let first = &got.statements[0];
    assert_eq!(first.voice, Voice::Author);
    assert_eq!(first.cue, None);
    let conditions: Vec<(String, ConditionKind)> = first
        .conditions
        .iter()
        .map(|c| (frame.words(c.at), c.kind))
        .collect();
    assert_eq!(
        conditions,
        [
            ("In the dry years".to_string(), ConditionKind::Time),
            ("in a single ledger".to_string(), ConditionKind::Scope),
        ],
        "a condition may stand in the book around the window"
    );
    let rebutted = &got.statements[1];
    assert_eq!(rebutted.voice, Voice::Rebutted);
    assert_eq!(
        rebutted.cue.map(|c| frame.words(c)).as_deref(),
        Some("Some travellers wrote")
    );
    assert!(rebutted.conditions.is_empty());
    assert_eq!(got.statements[2].voice, Voice::Reported);
    assert_eq!(got.statements[2].cue, None, "its cue was not found");
    assert_eq!(seen.len(), 1);
    assert!(
        seen[0].ends_with(&frame.shown()),
        "the reading is shown the frame"
    );
}

#[tokio::test]
async fn a_voice_outside_the_closed_set_is_dropped_never_read_as_another() {
    let book = book();
    let reply = json!({"statements": [
        statement("the river fell below the old mill", "narrator", "", json!([])),
        statement("the millers moved upstream", "paratext", "", json!([])),
    ]});
    let (got, _) = read_with(always(&reply.to_string()), &book, window()).await;
    let got = got.expect("a reply in the reading's shape");
    assert_eq!(
        got.statements.iter().map(|s| s.voice).collect::<Vec<_>>(),
        [Voice::Paratext]
    );
    assert_eq!(got.dropped.voice, 1);
}

#[tokio::test]
async fn an_anchor_is_found_typography_and_white_space_aside() {
    let window_text = "The ferryman called it \u{201c}the mill\u{2019}s last wheel\u{201d}\u{2014}and\n  then it stopped.";
    let book: Vec<char> = format!("{BEFORE}{window_text}{AFTER}").chars().collect();
    let a = BEFORE.chars().count();
    let at = (a, a + window_text.chars().count());
    let reply = json!({"statements": [
        statement("\"the mill's last wheel\"-and then it stopped", "author", "", json!([])),
    ]});
    let (got, _) = read_with(always(&reply.to_string()), &book, at).await;
    let got = got.expect("a reply in the reading's shape");
    assert_eq!(got.dropped, Dropped::default());
    let frame = Frame::new(&book, at);
    assert_eq!(
        frame.words(got.statements[0].anchor),
        "\u{201c}the mill\u{2019}s last wheel\u{201d}\u{2014}and\n  then it stopped",
        "the anchor is the book's own words"
    );
}

#[tokio::test]
async fn an_unparseable_reply_is_a_failure_never_an_empty_claim() {
    let book = book();
    let (got, seen) = read_with(always("The passage says several things."), &book, window()).await;
    assert_eq!(got, Err(Unread::Unparseable), "no JSON");
    // Asked once: asked again under the same key, the store could only
    // answer the same (the Reader keeps the attempt out of the key).
    assert_eq!(seen.len(), 1, "asked once, its failure a value");
    for shape in [
        json!({"statements": "none"}),
        json!({"said": []}),
        json!({"statements": ["the river fell"]}),
        json!({"statements": [{"says": "A statement.", "anchor": 3, "voice": "author"}]}),
    ] {
        let (got, _) = read_with(always(&shape.to_string()), &book, window()).await;
        assert_eq!(got, Err(Unread::Unparseable), "{shape}");
    }
    let (got, _) = read_with(always(r#"{"statements": []}"#), &book, window()).await;
    let got = got.expect("a passage that asserts nothing is an answer");
    assert!(got.statements.is_empty());
    assert_eq!(got.dropped, Dropped::default());
    let (got, _) = read_with(refusing(), &book, window()).await;
    assert!(matches!(got, Err(Unread::Failed(_))), "{got:?}");
}

#[tokio::test]
async fn a_frame_read_before_is_answered_by_the_store_with_no_call() {
    let book = book();
    let reply = json!({"statements": [statement("the river fell below the old mill", "author", "", json!([]))]});
    let (addr, seen) = fake(always(&reply.to_string())).await;
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("reader.jsonl");
    let frame = Frame::new(&book, window());
    let first = {
        let zai = zai(addr, &store);
        let models = models(&zai);
        let asker = asker(&models);
        let first = read_passage(&asker, &frame).await.unwrap();
        let again = read_passage(&asker, &frame).await.unwrap();
        assert_eq!(again, first);
        // In one consult, the Reader answers a reading it made again, by its
        // content, asking neither the endpoint nor the store.
        assert_eq!(zai.counts(), (1, 0), "one call, then the Reader's own");
        first
    };
    assert_eq!(seen.lock().unwrap().len(), 1);
    assert_eq!(
        first.frame,
        kernel_types::Sha256Hash::of(frame.shown().as_bytes()).to_hex()
    );
    assert_eq!(first.rev, passage_rev());
    // Another run, on the same store: the library is not read again.
    let zai = zai(addr, &store);
    let models = models(&zai);
    let asker = asker(&models);
    assert_eq!(read_passage(&asker, &frame).await.unwrap(), first);
    assert_eq!(
        seen.lock().unwrap().len(),
        1,
        "a run on the same store makes no call"
    );
    // Another frame is another reading.
    let other = Frame::new(&book, (window().0, window().1 - 10));
    read_passage(&asker, &other).await.unwrap();
    assert_eq!(seen.lock().unwrap().len(), 2);
}

/// PL3: the consulter's `rev` covers the stages' prompts and constants, and
/// a stage's own rev its prompt.
#[test]
fn the_consulter_rev_changes_with_the_stage_prompts_and_constants() {
    let prompts = consulter_prompts();
    assert!(prompts.starts_with(PROMPTS_JSON.as_bytes()));
    assert!(prompts.ends_with(STAGE_PROMPTS_JSON.as_bytes()));
    let reading = consulter_reading();
    let base = revision(&prompts, &reading);
    assert_ne!(
        base,
        revision(PROMPTS_JSON.as_bytes(), READING),
        "the stages join the rev"
    );
    let mut edited = prompts.clone();
    let k = prompts.len() - STAGE_PROMPTS_JSON.len() / 2;
    edited[k] ^= 1;
    assert_ne!(revision(&edited, &reading), base, "a stage prompt's byte");
    for named in READING.iter().chain(STAGE_READING) {
        assert!(reading.contains(named), "{named:?}");
    }
    for k in 0..reading.len() {
        let mut changed = reading.clone();
        changed[k].1 += 1;
        assert_ne!(revision(&prompts, &changed), base, "{}", reading[k].0);
    }
    let mut passage = STAGE_PROMPTS.passage.clone();
    passage.push(' ');
    assert_ne!(stage_rev(&passage), passage_rev(), "the stage's own rev");
    assert_eq!(passage_rev(), stage_rev(&STAGE_PROMPTS.passage));
}

#[test]
fn a_claim_reads_back_as_it_was_written() {
    let claim = PassageClaim {
        frame: "ab".into(),
        rev: "cd".into(),
        statements: vec![Statement {
            says: "A statement.".into(),
            anchor: Range { start: 3, end: 9 },
            conditions: vec![Condition {
                at: Range { start: 0, end: 2 },
                kind: ConditionKind::Exception,
                words: "ab".into(),
            }],
            voice: Voice::Reported,
            cue: Some(Range { start: 1, end: 2 }),
        }],
        dropped: Dropped {
            anchor: 1,
            ..Dropped::default()
        },
    };
    let text = serde_json::to_string(&claim).unwrap();
    assert!(text.contains(r#""kind":"exception""#), "{text}");
    assert!(text.contains(r#""voice":"reported""#), "{text}");
    assert_eq!(serde_json::from_str::<PassageClaim>(&text).unwrap(), claim);
}
