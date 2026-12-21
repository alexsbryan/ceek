// SPDX-License-Identifier: AGPL-3.0-or-later
//! The door's second face: OpenAI-compatible HTTP for turns
//! (docs/UI_LAYER_SPEC.md §3, "MCP for tools and OpenAI-compatible HTTP for
//! turns"; FIVE_PROGRAMS §13.1, "two faces, not an adapter per host").
//!
//! A chat app that speaks only the OpenAI wire adds the door as a model
//! server. Each graph the door serves is one model, `ceek/<corpus>`. A turn's
//! last user message is the question; the turn runs the door's own `ask`
//! tool on it, so the engine writes the query with its query model and
//! answers from the graph, exactly as an MCP host's `ask` with a `question`
//! would. The reply is the answer rendered as text: the answer word, what
//! it means, each row with the words it rests on and its citation token,
//! what was searched, and the query that was run. No model writes the reply,
//! so the same question gets the same reply, and nothing in it is a model's
//! prose. A refusal is the reply, in the engine's words.
//!
//! A follow-up is read in the light of the person's earlier questions: the
//! engine's query writer is handed the last few, so "and which of those..."
//! is not asked blind. The reply is fitted to the request's `max_tokens`
//! (else the door's budget, `fit.rs`); one that does not show every row ends
//! with how to see the rest, and a turn that says only "more" runs the
//! previous reply's query again from the next row. Both read the earlier
//! messages the chat app sends, so the door keeps no conversation state.

use std::convert::Infallible;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::sse::{Event, Sse};
use axum::response::{IntoResponse, Response};
use host_kit::mcp::{McpRequestContext, McpToolHost};
use oicp_types::openai_types::{FinishReason, StreamFrame};
use serde_json::{Value, json};
use sovereign_contracts::openai_http::{ChunkHeader, DONE, SseItem, sse_item};

use crate::mcp::Door;

/// The prefix a graph's model id carries.
pub const MODEL_PREFIX: &str = "ceek/";

/// Earlier questions handed to the query writer with a follow-up.
const EARLIER_QUESTIONS: usize = 3;

/// What a person types to see the rest of the previous answer's rows.
const MORE: &str = "more";

/// The marker a reply's footer puts before the query it ran, which a "more"
/// turn reads back.
const QUERY_MARK: &str = "answered it from the graph: `";

/// The marker a reply puts before the row its next page starts at.
const NEXT_MARK: &str = "rows_from=";

/// The `/v1` routes over `door`. The caller puts the guard around them.
pub fn routes(door: Door) -> axum::Router {
    axum::Router::new()
        .route("/v1/models", axum::routing::get(models))
        .route("/v1/chat/completions", axum::routing::post(chat))
        .with_state(door)
}

/// One model per served graph. A corpus with no graph is not a model: there
/// is nothing a turn could ask of it. A door that runs deep research also
/// serves `ceek/<corpus>/research` for each, and with a web search service
/// `ceek/<corpus>/research-web`.
async fn models(State(door): State<Door>) -> Response {
    let (research, web) = door.researches();
    let ids = tokio::task::spawn_blocking(move || door.served_graphs())
        .await
        .unwrap_or_else(|e| Err(e.to_string()));
    match ids {
        Ok(ids) => {
            let mut data = Vec::new();
            for id in &ids {
                data.push(model_entry(
                    &format!("{MODEL_PREFIX}{id}"),
                    &format!("ceek: {id}"),
                ));
                if research {
                    data.push(model_entry(
                        &format!("{MODEL_PREFIX}{id}{RESEARCH_SUFFIX}"),
                        &format!("ceek research: {id}"),
                    ));
                }
                if web {
                    data.push(model_entry(
                        &format!("{MODEL_PREFIX}{id}{RESEARCH_WEB_SUFFIX}"),
                        &format!("ceek web research: {id}"),
                    ));
                }
            }
            Json(json!({ "object": "list", "data": data })).into_response()
        }
        Err(why) => error(StatusCode::INTERNAL_SERVER_ERROR, "server_error", &why),
    }
}

fn model_entry(id: &str, name: &str) -> Value {
    json!({ "id": id, "object": "model", "created": 0, "owned_by": "ceek-enrich", "name": name })
}

/// A research model's suffix: the turn runs deep research over the record.
const RESEARCH_SUFFIX: &str = "/research";
/// The web research model's suffix: the run searches the web.
const RESEARCH_WEB_SUFFIX: &str = "/research-web";
/// How often a research turn looks at its run.
const RESEARCH_POLL: std::time::Duration = std::time::Duration::from_secs(2);

async fn chat(State(door): State<Door>, Json(req): Json<Value>) -> Response {
    let model = req["model"].as_str().unwrap_or_default();
    let Some(corpus) = model.strip_prefix(MODEL_PREFIX) else {
        return error(
            StatusCode::NOT_FOUND,
            "model_not_found",
            &format!(
                "`{model}` is not a graph this door serves; its models are `{MODEL_PREFIX}<corpus>` (GET /v1/models)"
            ),
        );
    };
    for (suffix, source) in [(RESEARCH_WEB_SUFFIX, "web"), (RESEARCH_SUFFIX, "record")] {
        if let Some(corpus) = corpus.strip_suffix(suffix) {
            let Some(question) = last_user_text(&req["messages"]) else {
                return error(
                    StatusCode::BAD_REQUEST,
                    "invalid_request_error",
                    "the turn has no user message with text to research",
                );
            };
            return research_turn(door, req.clone(), corpus.to_string(), question, source).await;
        }
    }
    let messages = &req["messages"];
    let Some(question) = last_user_text(messages) else {
        return error(
            StatusCode::BAD_REQUEST,
            "invalid_request_error",
            "the turn has no user message with text to ask",
        );
    };
    let ctx = McpRequestContext::default();
    let continued = if question.eq_ignore_ascii_case(MORE) {
        match continuation(messages) {
            Some(c) => Some(c),
            None => {
                return reply(
                    &req,
                    model,
                    "There is no earlier answer here with more rows to show. Ask a question."
                        .to_string(),
                );
            }
        }
    } else {
        None
    };
    let mut args = match &continued {
        Some((query, _)) => json!({ "corpus": corpus, "query": query }),
        None => json!({ "corpus": corpus, "question": with_earlier(&question, messages) }),
    };
    // The door hands the whole result; the reply is fitted here, measured as
    // the reply it becomes, to the request's own limit, else the door's.
    args["budget"] = json!(u64::MAX);
    let budget = req["max_completion_tokens"]
        .as_u64()
        .or(req["max_tokens"].as_u64())
        .unwrap_or_else(|| door.result_budget());
    let rows_from = continued.as_ref().map_or(0, |(_, from)| *from);
    let outcome = door.call("ask", &args, &ctx).await;
    let content = match outcome {
        Some(o) if o.is_error => format!("**refused**: {}", o.text),
        Some(o) => match o.structured {
            Some(mut out) => {
                if let Some((query, _)) = continued {
                    out["continued_query"] = query;
                }
                crate::fit::fit(&mut out, budget, rows_from, &|o| reply_text(o).len());
                reply_text(&out)
            }
            None => o.text,
        },
        None => "**refused**: this door has no `ask`".to_string(),
    };
    reply(&req, model, content)
}

/// The reply, streamed when the request asks for a stream.
fn reply(req: &Value, model: &str, content: String) -> Response {
    if req["stream"].as_bool() == Some(true) {
        let header = ChunkHeader::new(Some(model.to_string()));
        let frames = [
            StreamFrame::Token(content),
            StreamFrame::Finish {
                reason: FinishReason::Stop,
                usage: None,
            },
        ];
        let mut events: Vec<Result<Event, Infallible>> = frames
            .into_iter()
            .map(|f| {
                Ok(match sse_item(&header, f) {
                    SseItem::Data(d) => Event::default().data(d),
                    SseItem::Comment(c) => Event::default().comment(c),
                })
            })
            .collect();
        events.push(Ok(Event::default().data(DONE)));
        return Sse::new(futures::stream::iter(events)).into_response();
    }
    let header = ChunkHeader::new(Some(model.to_string()));
    Json(json!({
        "id": header.id,
        "object": "chat.completion",
        "created": header.created,
        "model": model,
        "choices": [{
            "index": 0,
            "message": { "role": "assistant", "content": content },
            "finish_reason": "stop",
        }],
        // The engine generated nothing: the reply is the graph's. The query
        // model's calls are named in the reply itself.
        "usage": { "prompt_tokens": 0, "completion_tokens": 0, "total_tokens": 0 },
    }))
    .into_response()
}

/// One SSE event from a stream frame.
fn event(header: &ChunkHeader, frame: StreamFrame) -> Result<Event, Infallible> {
    Ok(match sse_item(header, frame) {
        SseItem::Data(d) => Event::default().data(d),
        SseItem::Comment(c) => Event::default().comment(c),
    })
}

/// A research model's turn: start a deep-research run on the question over
/// `corpus` (searching `source`, record or web) and collect it. A run takes
/// minutes, so a streamed turn says what it is doing as it goes, each new
/// progress line as it comes, then the report; an unstreamed one waits for
/// the report. The reply is research grade, as the report itself says:
/// never the graph's answer.
async fn research_turn(
    door: Door,
    req: Value,
    corpus: String,
    question: String,
    source: &'static str,
) -> Response {
    let model = req["model"].as_str().unwrap_or_default().to_string();
    let ctx = McpRequestContext::default();
    let started = door
        .call(
            "research",
            &json!({ "corpus": corpus, "question": question, "source": source }),
            &ctx,
        )
        .await;
    let task = match started {
        Some(o) if o.is_error => return reply(&req, &model, format!("**refused**: {}", o.text)),
        Some(o) => o
            .structured
            .as_ref()
            .and_then(|s| s["task"].as_str().map(String::from)),
        None => None,
    };
    let Some(task) = task else {
        return reply(
            &req,
            &model,
            "**refused**: this door runs no deep research".to_string(),
        );
    };
    let opening = format!(
        "Researching {} (task {task}). This takes minutes.\n\n",
        if source == "web" {
            format!("the web for a question about {corpus}")
        } else {
            corpus.clone()
        }
    );
    if req["stream"].as_bool() != Some(true) {
        let (report, _) = collect(&door, &task, &ctx, &mut |_| true).await;
        return reply(&req, &model, format!("{opening}{report}"));
    }
    let header = ChunkHeader::new(Some(model));
    let (tx, rx) = futures::channel::mpsc::unbounded::<Result<Event, Infallible>>();
    tokio::spawn(async move {
        let send = |text: String| {
            tx.unbounded_send(event(&header, StreamFrame::Token(text)))
                .is_ok()
        };
        if !send(opening) {
            return;
        }
        let (report, open) =
            collect(&door, &task, &ctx, &mut |line| send(format!("> {line}\n"))).await;
        if open {
            send(format!("\n{report}"));
            let _ = tx.unbounded_send(event(
                &header,
                StreamFrame::Finish {
                    reason: FinishReason::Stop,
                    usage: None,
                },
            ));
            let _ = tx.unbounded_send(Ok(Event::default().data(DONE)));
        }
    });
    Sse::new(rx)
        .keep_alive(axum::response::sse::KeepAlive::default())
        .into_response()
}

/// Wait on research `task` until it ends, handing `progress` each new last
/// line while it runs; `progress` returning false (the chat app went away)
/// stops the wait, and the run goes on in the door. The report, or the
/// refusal, and whether the wait ran to the end.
async fn collect(
    door: &Door,
    task: &str,
    ctx: &McpRequestContext,
    progress: &mut (dyn FnMut(&str) -> bool + Send),
) -> (String, bool) {
    let mut last = String::new();
    loop {
        tokio::time::sleep(RESEARCH_POLL).await;
        match door.call("research", &json!({ "task": task }), ctx).await {
            None => return ("**refused**: this door runs no deep research".into(), true),
            Some(o) if o.is_error => return (format!("**refused**: {}", o.text), true),
            Some(o) => {
                let state = o.structured.as_ref().map(|s| s["state"].clone());
                if state.as_ref().and_then(Value::as_str) == Some("running") {
                    let line = o
                        .structured
                        .as_ref()
                        .and_then(|s| s["last"].as_str())
                        .unwrap_or_default()
                        .trim()
                        .to_string();
                    if !line.is_empty() && line != last {
                        if !progress(&line) {
                            return (String::new(), false);
                        }
                        last = line;
                    }
                    continue;
                }
                return (o.text, true);
            }
        }
    }
}

/// The text of each user message, oldest first.
fn user_texts(messages: &Value) -> Vec<String> {
    messages
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| m["role"] == "user")
        .filter_map(|m| text_of(&m["content"]))
        .collect()
}

/// The question with the person's earlier questions beside it, for the query
/// writer to read a follow-up by.
fn with_earlier(question: &str, messages: &Value) -> String {
    let mut earlier = user_texts(messages);
    earlier.pop(); // the question itself
    earlier.retain(|t| !t.eq_ignore_ascii_case(MORE));
    let start = earlier.len().saturating_sub(EARLIER_QUESTIONS);
    let earlier = &earlier[start..];
    if earlier.is_empty() {
        return question.to_string();
    }
    let list: Vec<String> = earlier.iter().map(|t| format!("\"{t}\"")).collect();
    format!(
        "{question}\n\n(Earlier in this conversation the person asked, most recent last: {}. Read the question in their light.)",
        list.join("; ")
    )
}

/// The previous reply's query and the row its next page starts at, read
/// from that reply's own text.
fn continuation(messages: &Value) -> Option<(Value, usize)> {
    let last = messages
        .as_array()?
        .iter()
        .rev()
        .find(|m| m["role"] == "assistant")?;
    let text = text_of(&last["content"])?;
    let at = text.rfind(NEXT_MARK)? + NEXT_MARK.len();
    let digits: String = text[at..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    let from = digits.parse().ok()?;
    let q = text.rfind(QUERY_MARK)? + QUERY_MARK.len();
    let end = text[q..].find("`")?;
    let query = serde_json::from_str(&text[q..q + end]).ok()?;
    Some((query, from))
}

/// A message's text: a string, or the text parts of a content array.
fn text_of(content: &Value) -> Option<String> {
    let text = match content {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter(|p| p["type"] == "text")
            .filter_map(|p| p["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => return None,
    };
    let text = text.trim().to_string();
    (!text.is_empty()).then_some(text)
}

/// The text of the last user message: a string, or the text parts of a
/// content array (the shape chat apps send when a message may hold images).
fn last_user_text(messages: &Value) -> Option<String> {
    let m = messages
        .as_array()?
        .iter()
        .rev()
        .find(|m| m["role"] == "user")?;
    text_of(&m["content"])
}

/// What each answer word means, in the receipt's words (`receipt.html`).
fn meaning(answer: &str) -> &'static str {
    match answer {
        "stated" => "The record states this.",
        "derived" => {
            "Derived by a rule from what the record states; no document states it in these words."
        }
        "searched, not found" => "The record was searched and does not state this.",
        "not searched" => "The record was not searched for this, so its silence means nothing.",
        _ => "",
    }
}

/// Who an `ask` result's text is handed to. The receipt reads the same for
/// both; they differ only in how the rest of the rows is reached.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reader {
    /// A person, in a turn's reply: they type **more**.
    Person,
    /// A chat model, in an MCP `ask` result: it calls `ask` again with
    /// `rows_from`.
    Model,
}

/// A turn's reply text.
fn reply_text(out: &Value) -> String {
    receipt_text(out, Reader::Person)
}

/// An `ask` result as a short receipt in Markdown, which chat apps render:
/// the answer word, what it means, each row with its quoted words and token,
/// what was searched, the notes, and the link to the receipt page. A turn
/// replies with it, and an MCP `ask` hands it to the chat model to show as is
/// (`mcp.rs`), so both routes read the same way.
pub(crate) fn receipt_text(out: &Value, reader: Reader) -> String {
    let s = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let mut t = String::new();
    if let Some(refusal) = out["refusal"].as_str() {
        t.push_str(&format!(
            "**refused** ({refusal}): {}\n",
            s(&out["message"])
        ));
    } else {
        let answer = s(&out["answer"]);
        t.push_str(&format!("**{answer}**: {}\n\n", s(&out["headline"])));
        if let Some(asked) = out["asked_as"].as_str() {
            t.push_str(&format!("_Asked as: {asked}._\n\n"));
        }
        t.push_str(&format!("{} {}\n", meaning(&answer), s(&out["answer_why"])));
        let rows = out["rows"].as_array().cloned().unwrap_or_default();
        if !rows.is_empty() {
            t.push('\n');
        }
        let first = out["rows_from"].as_u64().unwrap_or(0);
        for (i, row) in rows.iter().enumerate() {
            let name = row["name"]
                .as_str()
                .or(row["atom_id"].as_str())
                .unwrap_or("");
            t.push_str(&format!("{}. **{name}**\n", first + i as u64 + 1));
            for c in row["cites"].as_array().into_iter().flatten() {
                for line in s(&c["quote"]).trim().lines() {
                    t.push_str(&format!("   > {line}\n"));
                }
                let mut at = Vec::new();
                if let Some(d) = c["doc"].as_str() {
                    at.push(format!("in {d}"));
                }
                if let Some(r) = c["pin"]["revision"].as_str() {
                    at.push(format!("revision {r}"));
                }
                if let Some(p) = c["pin_status"].as_str() {
                    at.push(p.to_string());
                }
                if c["derived"] == true {
                    at.push("derived".to_string());
                }
                match c["token"].as_str() {
                    Some(tok) => at.push(format!("`[{tok}]`")),
                    None => at.push("cannot be reopened: no pin to its words".to_string()),
                }
                t.push_str(&format!("   {}\n", at.join(" · ")));
            }
            if let Some(n) = row["mentions_not_listed"].as_u64() {
                t.push_str(&format!(
                    "   _{n} more passage(s) about it not shown in this reply._\n"
                ));
            }
        }
        let rest = &out["rows_not_listed"];
        if let (Some(n), Some(next)) = (rest["count"].as_u64(), rest["next_rows_from"].as_u64()) {
            t.push_str(&match reader {
                Reader::Person => format!(
                    "\n{n} more row(s) not shown in this reply. Reply **{MORE}** for the rest ({NEXT_MARK}{next}).\n"
                ),
                Reader::Model => format!(
                    "\n{n} more row(s) not shown in this result: call `ask` again with the same query and {NEXT_MARK}{next} for the rest.\n"
                ),
            });
        }
        if let Some(over) = out["over_budget"].as_str() {
            t.push_str(&format!("\n_{over}_\n"));
        }
        let cov = &out["coverage"];
        if let Some(n) = cov["documents_naming"].as_u64() {
            t.push_str(&format!(
                "\nSearched: {n} document(s) name the records this rests on; a reader judged {}.\n",
                cov["documents_judged"].as_u64().unwrap_or(0)
            ));
        }
        if let Some(snap) = out["as_of"]["source_snapshot"].as_str() {
            t.push_str(&format!("As the record stood at snapshot {snap}.\n"));
        }
        for n in out["notes"].as_array().into_iter().flatten() {
            t.push_str(&format!("\n_{}_\n", s(n)));
        }
        // A kept question, and saved answers the record's updates changed
        // (kept.rs), in plain words: the person may see nothing else.
        if let Some(id) = out["kept"]["id"].as_str() {
            t.push_str(&format!(
                "\nKept: this question runs again after every update of the record, and its answer is shown when it changes (kept question `{id}`).\n"
            ));
        }
        if let Some(n) = out["kept_changed"].as_u64().filter(|n| *n > 0) {
            t.push_str(&format!(
                "\n**{n} of your saved answers on this record changed since you last looked.** {}\n",
                match reader {
                    Reader::Person => crate::program::spell("`ceek-enrich kept changed <record>` shows them, before and now."),
                    Reader::Model => "Call `changed` with this corpus to show them to the person, before and now.".to_string(),
                }
            ));
        }
    }
    if let Some(url) = out["receipt_url"].as_str() {
        t.push_str(&format!("\n[Open the receipt]({url})\n"));
    }
    if let Some(w) = out.get("written_by_engine") {
        t.push_str(&format!(
            "\n---\nThe engine wrote this query with {} ({} call(s)) and {QUERY_MARK}{}`\n",
            s(&w["model"]),
            w["calls"],
            w["query"]
        ));
    } else if let Some(q) = out.get("continued_query") {
        t.push_str(&format!(
            "\n---\nContinued from the answer above; the engine {QUERY_MARK}{q}`\n"
        ));
    }
    t
}

fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (
        status,
        Json(json!({ "error": { "message": message, "type": code, "code": code } })),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_question_is_the_last_user_text() {
        let m = json!([
            {"role": "system", "content": "be brief"},
            {"role": "user", "content": "first"},
            {"role": "assistant", "content": "a"},
            {"role": "user", "content": [{"type": "text", "text": " which works? "}, {"type": "image_url"}]},
        ]);
        assert_eq!(last_user_text(&m).as_deref(), Some("which works?"));
        assert_eq!(
            last_user_text(&json!([{"role": "user", "content": "  "}])),
            None
        );
        assert_eq!(
            last_user_text(&json!([{"role": "assistant", "content": "x"}])),
            None
        );
    }

    #[test]
    fn a_reply_carries_the_word_the_words_and_the_tokens() {
        let out = json!({
            "headline": "rule: 1 in this atlas", "answer": "stated", "answer_why": "1 row(s) in the store",
            "rows": [{"name": "timeout_setting", "cites": [
                {"quote": "The timeout\nis 5 seconds.", "doc": "src/server.c", "pin": {"revision": "a1"},
                 "pin_status": "holds", "token": "cite:door-demo:atlas:abc:c1"},
                {"quote": "unpinned", "doc": "x"}]}],
            "coverage": {"documents_naming": 2, "documents_judged": 1},
            "written_by_engine": {"model": "m", "calls": 1, "query": {"target_type": "rule"}}
        });
        let t = reply_text(&out);
        assert!(t.starts_with("**stated**: rule: 1 in this atlas"));
        assert!(t.contains("The record states this."));
        assert!(t.contains("   > The timeout\n   > is 5 seconds.\n"));
        assert!(
            t.contains("in src/server.c · revision a1 · holds · `[cite:door-demo:atlas:abc:c1]`")
        );
        assert!(t.contains("cannot be reopened"));
        assert!(t.contains("Searched: 2 document(s)"));
        assert!(t.contains("with m (1 call(s))"));
        let refused = reply_text(&json!({"refusal": "query_invalid", "message": "no type `x`"}));
        assert!(refused.starts_with("**refused** (query_invalid): no type `x`"));
    }

    #[test]
    fn a_follow_up_carries_the_earlier_questions_and_more_continues() {
        let m = json!([
            {"role": "user", "content": "which coins are silver?"},
            {"role": "assistant", "content": "..."},
            {"role": "user", "content": "more"},
            {"role": "user", "content": "and which of those are from Eoforwic?"},
        ]);
        let q = with_earlier("and which of those are from Eoforwic?", &m);
        assert!(q.starts_with("and which of those are from Eoforwic?"));
        assert!(q.contains("\"which coins are silver?\""));
        assert!(!q.contains("\"more\""));
        assert_eq!(
            with_earlier("only", &json!([{"role": "user", "content": "only"}])),
            "only"
        );

        let rows: Vec<Value> = (0..3).map(|i| json!({"name": format!("r{i}")})).collect();
        let reply = reply_text(&json!({
            "answer": "stated", "headline": "h", "rows": rows, "rows_from": 4,
            "rows_not_listed": {"count": 7, "next_rows_from": 7},
            "written_by_engine": {"model": "m", "calls": 1, "query": {"target_type": "coin"}}
        }));
        assert!(reply.contains("5. **r0**"));
        assert!(reply.contains("7 more row(s) not shown in this reply"));
        // The same receipt handed to a chat model says how it pages instead.
        let for_model = receipt_text(
            &json!({"answer": "stated", "headline": "h", "rows": [{"name": "r0"}],
                "rows_not_listed": {"count": 7, "next_rows_from": 7},
                "receipt_url": "http://127.0.0.1:1/receipt/ab"}),
            Reader::Model,
        );
        assert!(for_model.contains("call `ask` again with the same query and rows_from=7"));
        assert!(!for_model.contains("Reply **more**"));
        assert!(for_model.contains("[Open the receipt](http://127.0.0.1:1/receipt/ab)"));
        let convo = json!([
            {"role": "user", "content": "which coins?"},
            {"role": "assistant", "content": reply},
            {"role": "user", "content": "more"},
        ]);
        assert_eq!(
            continuation(&convo),
            Some((json!({"target_type": "coin"}), 7))
        );
        // A continued reply carries its query, so "more" chains.
        let next = reply_text(&json!({"answer": "stated", "headline": "h", "rows": [],
            "rows_not_listed": {"count": 2, "next_rows_from": 9}, "continued_query": {"target_type": "coin"}}));
        let convo =
            json!([{"role": "assistant", "content": next}, {"role": "user", "content": "more"}]);
        assert_eq!(
            continuation(&convo),
            Some((json!({"target_type": "coin"}), 9))
        );
        assert_eq!(
            continuation(&json!([{"role": "user", "content": "more"}])),
            None
        );
    }
}
