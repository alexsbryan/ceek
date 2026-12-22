// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/sovereign-enrichment-build/src/inference_client/wire.rs@4b029d3d0
//! The chat dispatch: enrich's request defaults, heartbeat and token ledger
//! around the one OpenAI-compatible builder (`oicp_client::RemoteApiProvider`),
//! apart from the client's own lifecycle.

use corpus_engine::enrichment::pipeline::ChatPrompt;
use corpus_engine::error::{Error, Result};
use oicp_client::{titled_schema, RemoteApiProvider};
use oicp_types::{CompletionRequest, InferenceRequirements, LatencyClass};
use sovereign_contracts::traits::InferenceProvider;
use std::sync::atomic::Ordering;

use super::DaemonInferenceClient;

impl DaemonInferenceClient {
    /// OpenAI-shape `/v1/chat/completions` dispatch through the one chat
    /// builder (`oicp_client::RemoteApiProvider`): the body, the shed loop and
    /// the response read live there, shared with the daemon's mesh hop. What
    /// stays here is enrich's own: its request defaults, the heartbeat, the
    /// token ledger.
    pub(super) async fn complete_openai_compatible(
        &self,
        model: &str,
        prompt: &ChatPrompt,
        max_tokens: Option<u32>,
    ) -> Result<String> {
        // Temperature: per-prompt (composer-attached, atlas phase override),
        // else 0.2.
        let temperature = prompt.temperature.unwrap_or(0.2);
        // Thinking budget: per-prompt, else 0. Zero suppresses thinking for
        // SystemPromptToken families (Qwen3 / Qwen3.5 / SmolLM3): the schema
        // constraint already forces JSON correctness for atlas Phase 1, so
        // chain-of-thought is pure latency — Qwen3.5-4B went from 60+
        // s/chapter to ~10 s/chapter on the wiki-tier2-bank run.
        let think_budget = prompt.thinking_tokens.unwrap_or(0);
        let mode = self.structured_output_mode;
        let has_schema = prompt.response_schema.is_some();
        let mut request = CompletionRequest {
            prompt: prompt.user.clone(),
            system_message: Some(prompt.system.clone()),
            model_id: Some(model.to_string()),
            temperature: Some(temperature),
            max_tokens: max_tokens.map(|n| n as usize),
            think_budget: Some(think_budget as usize),
            enable_thinking: template_thinking(think_budget),
            // The schema label rides as the schema's `title`, which a
            // function-call host names the function after.
            structured_output: prompt
                .response_schema
                .as_ref()
                .map(|s| titled_schema(s, prompt.response_schema_name.as_deref())),
            // OICP routing: a composer that attached an explicit
            // `max_output_tokens` has opted into hard-gated claim selection
            // (§2.4), pinned to Fast so it lands on a FastShort/FastLong claim
            // rather than a Normal-latency Slow slot. Without the envelope the
            // phase1b coverage passes 422'd at the daemon's validator, which
            // is how MacIntyre / Sandel / Walzer leaked through Phase 1.
            oicp: prompt.max_output_tokens.map(|mo| {
                InferenceRequirements::new()
                    .with_latency_class(LatencyClass::Fast)
                    .with_max_output_tokens(mo)
            }),
            ..Default::default()
        };
        // Chat only, so the context size is never read on this path.
        let host =
        // The chat host's key, when the models file wrote one beside it.
            RemoteApiProvider::with_client(
                &self.chat_base,
                self.client.clone(),
                self.chat_api_key.clone(),
                model,
                0,
            )
            .originating()
                .waiting_out_sheds()
                .with_structured_output_mode(mode);

        // Observability: a Phase-1 chat call against the fast slot
        // routinely runs minutes. Without a heartbeat the CLI looks
        // dead from the outside — operator can't tell "daemon is still
        // generating" from "daemon wedged on a grammar mask". Spawn a
        // 15s ticker that emits a stderr line tagged with phase_id +
        // model + elapsed; cancel it as soon as the response lands.
        // tracing::info also goes through the subscriber so
        // RUST_LOG=info upgrades the heartbeat to richer context.
        let started = std::time::Instant::now();
        let phase_label = prompt.phase_id.clone().unwrap_or_else(|| "?".to_string());
        let model_label = model.to_string();
        let heartbeat = {
            let phase = phase_label.clone();
            let model = model_label.clone();
            tokio::spawn(async move {
                let mut tick = tokio::time::interval(std::time::Duration::from_secs(15));
                tick.tick().await; // skip immediate
                loop {
                    tick.tick().await;
                    let elapsed = started.elapsed().as_secs();
                    eprintln!(
                        "      · waiting on daemon ({elapsed}s elapsed, phase={phase}, model={model}, schema={has_schema})"
                    );
                    tracing::info!(
                        elapsed_s = elapsed,
                        phase = %phase,
                        model = %model,
                        schema = has_schema,
                        "inference_client: still waiting on /v1/chat/completions"
                    );
                }
            })
        };

        // The request body itself is traced at debug by `oicp_client`.
        tracing::info!(
            phase = %phase_label,
            model = %model_label,
            schema = has_schema,
            mode = ?mode,
            max_tokens = ?max_tokens,
            "inference_client: dispatching /v1/chat/completions"
        );
        // The first answer's cut, when the question was asked a second time
        // with room ([`cut_at_its_cap`]): its completion tokens and its limit.
        let mut cut_before: Option<(u64, usize)> = None;
        let resp = loop {
            let outcome = if watched(&request, mode) {
                complete_watching_for_floods(&host, &request, &phase_label).await
            } else {
                host.complete(&request).await
            };
            let resp = match outcome {
                Ok(r) => r,
                Err(e) => {
                    heartbeat.abort();
                    tracing::warn!(
                        phase = %phase_label,
                        model = %model_label,
                        elapsed_ms = started.elapsed().as_millis() as u64,
                        error = %e,
                        "inference_client: /v1/chat/completions failed"
                    );
                    return Err(Error::Serialization(format!(
                        "chat error from {}: {e}",
                        self.chat_base
                    )));
                }
            };
            self.count(&resp);
            let Some(limit) = cut_at_its_cap(&request, &resp) else {
                break resp;
            };
            let spent = resp.completion_tokens.unwrap_or(0) as u64;
            match cut_before {
                None => {
                    let wider = limit + UNASKED_THINKING_ROOM;
                    tracing::warn!(
                        phase = %phase_label,
                        completion_tokens = spent,
                        limit,
                        wider,
                        answer_chars = resp.text.len(),
                        "inference_client: the answer was cut at its token limit though no \
                         thinking was asked for (a host that reasons anyway counts it inside \
                         the limit); asked once more with room"
                    );
                    cut_before = Some((spent, limit));
                    request.max_tokens = Some(wider);
                }
                Some((first, first_limit)) => {
                    heartbeat.abort();
                    return Err(Error::Serialization(format!(
                        "chat response from {} was cut at its token limit twice and is no \
                         answer: {first} completion tokens at a limit of {first_limit}, then \
                         {spent} at {limit}, with no thinking asked for; the host reasons \
                         inside the limit or the answer is longer than its composer allowed",
                        self.chat_base
                    )));
                }
            }
        };
        heartbeat.abort();
        if let Some((first, first_limit)) = cut_before {
            tracing::warn!(
                phase = %phase_label,
                first_completion_tokens = first,
                first_limit,
                completion_tokens = resp.completion_tokens.unwrap_or(0) as u64,
                finish_reason = ?resp.finish_reason,
                "inference_client: the second ask, with room, did not stop at its limit; its reply is the one read"
            );
        }

        let elapsed_ms = started.elapsed().as_millis();
        let total_tokens = resp.tokens_used as u64;
        let completion_tokens = resp.completion_tokens.unwrap_or(0) as u64;
        // The JSON answer whichever spelling the host needed: a schema that
        // rode a function call comes back as its arguments (`oicp_client`).
        if resp.text.trim().is_empty() {
            return Err(Error::Serialization(format!(
                "chat response from {} carried neither content nor a tool call \
                 (finish_reason {:?})",
                self.chat_base, resp.finish_reason
            )));
        }
        let content = resp.text;
        // The answer as the parser will see it, beside the request body
        // `oicp_client` logged, so a parse failure can be diagnosed from one
        // run (§9.1).
        tracing::debug!(
            phase = %phase_label,
            content = %content,
            "inference_client: response content"
        );
        let tok_per_s = if elapsed_ms > 0 {
            (completion_tokens as f64 * 1000.0) / (elapsed_ms as f64)
        } else {
            0.0
        };
        // "stop" (EOS), "length" (max_tokens), "tool_calls". Distinguishing
        // EOS from Length is what diagnoses truncated output (2026-05-17:
        // 361-token completions with no signal which one ended them).
        // Daemon-side population:
        // `sovereign_serving_host::inference_adapter::translate_finish_reason`.
        let finish_reason = resp
            .finish_reason
            .as_ref()
            .map_or("?", |f| f.as_openai_str());
        tracing::info!(
            phase = %phase_label,
            model = %model_label,
            elapsed_ms = elapsed_ms as u64,
            total_tokens,
            completion_tokens,
            tok_per_s = format!("{tok_per_s:.1}"),
            finish_reason = %finish_reason,
            "inference_client: /v1/chat/completions ok"
        );
        // A reply stopped at the token limit is cut off, not malformed: its
        // reader reports parse drift, and a plain retry stops at the same
        // place. Named here, at warn so the default filter shows it
        // (shaikh-capitalism, 2026-12-04: 14 replies stopped at a 6144-token
        // slot and 13 were filed as parse drift).
        if matches!(resp.finish_reason, Some(oicp_types::FinishReason::Length)) {
            tracing::warn!(
                phase = %phase_label,
                completion_tokens,
                total_tokens,
                "inference_client: reply stopped at the token limit and is cut off; \
                 give the model server's slot more context (ctx-size / parallel) or the call \
                 more max_tokens"
            );
        }
        Ok(content)
    }

    /// Count one call the host answered, before its answer is judged: an
    /// answer with no content was still generated and paid for, and so was a
    /// cut answer that is asked again. Failing input, named: rung 8 attempt
    /// 6's rerun miniature (2026-12-01), one call that spent its 64,000
    /// tokens reasoning and wrote nothing (6,957 prompt tokens) returned
    /// before the count, so the engine counted 61 calls where the relay
    /// charged 62.
    fn count(&self, resp: &oicp_types::CompletionResponse) {
        // Phase D2: bump the cumulative ledger. Relaxed ordering is
        // sufficient — we never branch on these counts, just persist
        // them periodically for status display.
        self.usage.calls.fetch_add(1, Ordering::Relaxed);
        self.usage
            .prompt_tokens
            .fetch_add(resp.prompt_tokens as u64, Ordering::Relaxed);
        self.usage.completion_tokens.fetch_add(
            resp.completion_tokens.unwrap_or(0) as u64,
            Ordering::Relaxed,
        );
        self.usage
            .total_tokens
            .fetch_add(resp.tokens_used as u64, Ordering::Relaxed);
        // A host that says what the call cost (a hosted relay) is counted; a
        // host that says nothing adds no cost and no costed call.
        if let Some(cost) = resp.cost_usd.filter(|c| c.is_finite() && *c >= 0.0) {
            self.usage.calls_with_cost.fetch_add(1, Ordering::Relaxed);
            self.usage
                .cost_micro_usd
                .fetch_add((cost * 1e6).round() as u64, Ordering::Relaxed);
        }
    }
}

/// Tokens added to a limit for the second ask of an answer cut at it
/// ([`cut_at_its_cap`]). Measured once: reading the wessex-hoard sample
/// through OpenRouter with the relay's thinking left on (2026-12-20), six of
/// 28 card answers were cut at a limit of 288 and, asked again with room,
/// came whole in 79 to 368 completion tokens, reasoning included. This is
/// about five times the longest. A host is charged or timed by what it
/// writes, not by the limit.
const UNASKED_THINKING_ROOM: usize = 2_048;

/// The token limit `resp` was cut at, when the cut is the limit's doing and
/// not the answer's: the request sent a limit and asked for no thinking, the
/// host stopped for length, and it had written the limit's worth of tokens
/// (or did not say how many). A composer that plans no thinking sizes its
/// limit for the answer alone, and a host that reasons anyway counts the
/// reasoning inside it. Failing input, named: the wessex-hoard sample read by
/// `qwen/qwen4-35b-a3b` through OpenRouter (four reads, 2026-12-20). RESOLVE's
/// card questions carry a limit of 256 tokens and 16 a card; of the 23 to 29
/// a read asked, some came back stopped for length with no content, and
/// some with half a list (`{"groups": [[1, 6], [2, `, 368 completion tokens
/// at a limit of 368), which was returned as the answer and kept as one in
/// the answer store. Together they left 6 to 14 statements a read in no
/// record, and their claims with no subject.
///
/// Not cut by this reading, and returned as before with a warning: a reply
/// whose request asked for thinking (the window reader reads a cut answer's
/// whole elements and marks the documents after the cut), one sent with no
/// limit, and one the host stopped short of the limit (its own context ran
/// out, which a wider limit does not mend).
fn cut_at_its_cap(
    request: &CompletionRequest,
    resp: &oicp_types::CompletionResponse,
) -> Option<usize> {
    let limit = request.max_tokens?;
    let stopped_for_length = matches!(resp.finish_reason, Some(oicp_types::FinishReason::Length));
    let no_thinking_asked = request.think_budget.unwrap_or(0) == 0;
    let at_the_limit = resp.completion_tokens.is_none_or(|n| n as usize >= limit);
    (stopped_for_length && no_thinking_asked && at_the_limit).then_some(limit)
}

/// Whether an answer is read as it arrives, so that a whitespace flood
/// (`flood.rs`) is cut off when it starts rather than paid for to its budget:
/// a request under a JSON schema sent as `response_format`. Its streamed text
/// is the message content, as the whole answer's is (the reasoning is not put
/// in front of a structured answer either way, `oicp_client::response_wire`).
/// A schema sent as a function call, and a forced choice that may be asked
/// again through its logprobs, are read whole, as before.
fn watched(request: &CompletionRequest, mode: oicp_client::StructuredOutputMode) -> bool {
    request.structured_output.is_some()
        && !mode.via_tool()
        && request.forced_choice_candidates().is_none()
}

/// Whether a stream that failed with `cause` had already given the whole
/// answer in `text`. llama.cpp's grammar sampler fails with "Unexpected empty
/// grammar stack" when it is handed a token after the grammar is complete:
/// the JSON object it allowed is done, and only the token after it failed
/// (six of 80 questions on 2026-12-21, the same way each time at temperature
/// 0). Only that failure, and only a text that is one JSON object and nothing
/// else, stands; any other failure is the error it was.
fn whole_before(cause: &str, text: &str) -> bool {
    cause.contains("empty grammar stack")
        && matches!(
            serde_json::from_str::<serde_json::Value>(text.trim()),
            Ok(serde_json::Value::Object(_))
        )
}

/// [`InferenceProvider::complete`] for a [`watched`] request, streamed. An
/// answer whose whitespace outside a string runs past
/// [`super::flood::FLOOD_CHARS`] is cut there: the stream is dropped, which
/// closes the connection (llama-server then stops the slot), and the text so
/// far is the answer, recorded as any other and unreadable to its reader.
/// A host that will not open the stream (a schema refused with a 400, which
/// the whole path answers by asking again with a function call) is asked the
/// whole way instead.
async fn complete_watching_for_floods(
    host: &RemoteApiProvider,
    request: &CompletionRequest,
    phase: &str,
) -> sovereign_contracts::error::Result<oicp_types::CompletionResponse> {
    use futures::StreamExt;
    use oicp_types::{FinishReason, StreamFrame};
    let started = std::time::Instant::now();
    let mut frames = match host.complete_stream_with_finish(request).await {
        Ok(frames) => frames,
        Err(e) => {
            tracing::warn!(phase, error = %e, "inference_client: the streamed request was not opened; asked whole");
            return host.complete(request).await;
        }
    };
    let mut text = String::new();
    let mut flood = super::flood::Flood::default();
    let mut finish = None;
    let mut usage = None;
    while let Some(frame) = frames.next().await {
        match frame {
            StreamFrame::Token(piece) => {
                text.push_str(&piece);
                if flood.floods(&piece) {
                    tracing::warn!(
                        phase,
                        chars = text.len(),
                        bound = super::flood::FLOOD_CHARS,
                        "inference_client: the answer floods with whitespace and no JSON; cut off here, the text so far is its answer"
                    );
                    finish = Some(FinishReason::Cancelled);
                    break;
                }
            }
            StreamFrame::Finish { reason, usage: u } => {
                if let FinishReason::Error(cause) = reason {
                    if whole_before(&cause, &text) {
                        tracing::warn!(phase, %cause, chars = text.len(), "inference_client: the sampler failed after the answer was whole; the answer stands");
                        finish = Some(FinishReason::Stop);
                        break;
                    }
                    return Err(sovereign_contracts::error::Error::Inference(format!(
                        "the streamed answer failed after {} characters ({:?}): {cause}",
                        text.len(),
                        text.chars().take(60).collect::<String>()
                    )));
                }
                (finish, usage) = (Some(reason), u);
                break;
            }
            StreamFrame::Error(cause) => {
                if whole_before(&cause, &text) {
                    tracing::warn!(phase, %cause, chars = text.len(), "inference_client: the sampler failed after the answer was whole; the answer stands");
                    finish = Some(FinishReason::Stop);
                    break;
                }
                return Err(sovereign_contracts::error::Error::Inference(format!(
                    "the streamed answer failed after {} characters ({:?}): {cause}",
                    text.len(),
                    text.chars().take(60).collect::<String>()
                )));
            }
        }
    }
    drop(frames);
    let (prompt_tokens, completion_tokens, total) = usage.map_or((0, None, 0), |u| {
        (
            u.prompt_tokens as usize,
            Some(u.completion_tokens),
            u.total_tokens as usize,
        )
    });
    Ok(oicp_types::CompletionResponse {
        text,
        tokens_used: total,
        prompt_tokens,
        model_id: request.model_id.clone().unwrap_or_default(),
        latency_ms: started.elapsed().as_millis() as u64,
        oicp_meta: None,
        finish_reason: finish,
        completion_tokens,
        logprobs: None,
        // A streamed answer's usage frame states tokens, not cost, and a flood cut off mid-stream has no usage
        // frame at all: the host said nothing, so nothing is estimated (`CompletionResponse::cost_usd`). The
        // relay's ledger keeps the call's reservation as its cost.
        cost_usd: None,
    })
}

/// Send a request, honouring a daemon shed rather than reporting it as a
/// failure. The DECISION — is this 503 a shed, and for how long — belongs to
/// [`oicp_client::shed_retry_after`], the one decider (§10.6); this function
/// owns only the loop and the tracing.
///
/// Before this existed, every non-success status became an error here, and
/// Phase 6 lost 5 of 65 tension candidates to `local_queue_full` on two
/// consecutive builds (2026-09-02) against a body that named the wait.
///
/// Returns the final `(status, body)` — including a non-success one once the
/// budget is spent — so each caller keeps its own error wording.
pub(super) async fn send_honouring_shed(
    request: &reqwest::RequestBuilder,
    what: &str,
    phase: &str,
) -> Result<(reqwest::StatusCode, String)> {
    let mut waited = std::time::Duration::ZERO;
    let mut attempt = 0u32;
    loop {
        let send = request
            .try_clone()
            .expect("a JSON-bodied request is cloneable")
            .send()
            .await;
        let resp = match send {
            Ok(r) => r,
            Err(e) => return Err(Error::from(e)),
        };
        let status = resp.status();
        let body = resp
            .text()
            .await
            .map_err(|e| Error::Serialization(format!("{what} response read error: {e}")))?;
        if status.is_success() {
            return Ok((status, body));
        }
        attempt += 1;
        let Some(delay) = oicp_client::shed_retry_after(status, &body) else {
            return Ok((status, body));
        };
        if attempt >= oicp_client::SHED_MAX_ATTEMPTS
            || waited + delay > oicp_client::SHED_TOTAL_WAIT_CAP
        {
            tracing::warn!(
                what,
                phase,
                attempt,
                waited_s = waited.as_secs(),
                "inference_client: shed budget spent; reporting the host's refusal"
            );
            return Ok((status, body));
        }
        tracing::warn!(
            what,
            phase,
            attempt,
            delay_s = delay.as_secs(),
            "inference_client: host shed the request; honouring the wait it asked for"
        );
        tokio::time::sleep(delay).await;
        waited += delay;
    }
}

/// The chat template's thinking switch for a budget, set both ways. An unset
/// switch renders thinking OFF on the daemon's in-repo path
/// (`CompletionRequest::templated_thinking`), so a positive budget left it
/// unset and a local thinking model never thought (2026-10-15: a 4000-token
/// budget answered in 39 tokens). It is also the one spelling a bare
/// llama-server reads (`chat_wire::write_thinking`).
fn template_thinking(think_budget: u32) -> Option<bool> {
    Some(think_budget > 0)
}

#[cfg(test)]
mod tests {
    use super::{template_thinking, whole_before};
    use crate::inference_client::flood::FLOOD_CHARS;
    use crate::inference_client::DaemonInferenceClient;
    use corpus_engine::enrichment::pipeline::ChatPrompt;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// A server that streams `pieces` as content deltas, at most `limit` of
    /// them, then a finish and `[DONE]`; it reports how many it wrote before
    /// the client went away, or `None` when it wrote them all.
    async fn streaming(
        pieces: impl Iterator<Item = String> + Send + 'static,
        limit: usize,
    ) -> (String, tokio::sync::oneshot::Receiver<Option<usize>>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 1 << 16];
            let _ = sock.read(&mut buf).await.unwrap();
            let head =
                "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n";
            sock.write_all(head.as_bytes()).await.unwrap();
            for (n, piece) in pieces.take(limit).enumerate() {
                let chunk = serde_json::json!({"choices": [{"delta": {"content": piece}}]});
                let line = format!("data: {chunk}\n\n");
                if sock.write_all(line.as_bytes()).await.is_err() || sock.flush().await.is_err() {
                    let _ = tx.send(Some(n));
                    return;
                }
                tokio::time::sleep(std::time::Duration::from_millis(1)).await;
            }
            let end = "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":5,\"completion_tokens\":7,\"total_tokens\":12}}\n\ndata: [DONE]\n\n";
            let _ = sock.write_all(end.as_bytes()).await;
            let _ = tx.send(None);
        });
        (format!("http://{addr}"), rx)
    }

    fn schema_prompt() -> ChatPrompt {
        ChatPrompt::new("s", "u").with_response_schema(
            "window",
            serde_json::json!({"type": "object", "properties": {"d1": {"type": "array"}}}),
        )
    }

    /// The recorded flood (rung 8 attempt 5, sec_00167: `{` and 49,063
    /// characters of `\r\n ` and spaces) is cut off just past the bound,
    /// and the connection closed, not read to its budget.
    #[tokio::test]
    async fn a_whitespace_flood_is_cut_off_as_it_arrives() {
        let pieces =
            std::iter::once("{\n".to_string()).chain(std::iter::repeat("\r\n \r\n  ".to_string()));
        let (base, wrote) = streaming(pieces, 20_000).await;
        let client = DaemonInferenceClient::new(base, "chat", "embed").unwrap();
        let text = client
            .complete_with_tokens(&schema_prompt(), 64_000)
            .await
            .unwrap();
        assert!(text.starts_with('{'), "{text:?}");
        assert!(
            text.len() > FLOOD_CHARS && text.len() < FLOOD_CHARS + 100,
            "{} chars",
            text.len()
        );
        let wrote = tokio::time::timeout(std::time::Duration::from_secs(30), wrote)
            .await
            .expect("the server stops writing")
            .unwrap();
        assert!(wrote.is_some(), "the server wrote all 20,000 pieces");
    }

    /// An honest answer streamed in pieces is the answer whole.
    #[tokio::test]
    async fn a_streamed_answer_is_the_answer_whole() {
        let answer = r#"{"d1": [{"line": "[1] It is fixed.", "kind": "fix"}], "d2": []}"#;
        let pieces: Vec<String> = answer
            .as_bytes()
            .chunks(5)
            .map(|c| String::from_utf8(c.to_vec()).unwrap())
            .collect();
        let (base, wrote) = streaming(pieces.into_iter(), usize::MAX).await;
        let client = DaemonInferenceClient::new(base, "chat", "embed").unwrap();
        let text = client
            .complete_with_tokens(&schema_prompt(), 64_000)
            .await
            .unwrap();
        assert_eq!(text, answer);
        assert_eq!(wrote.await.unwrap(), None);
    }

    /// An answer with no content (its budget spent reasoning, rung 8 attempt
    /// 6's rerun miniature) fails as an answer, and is still counted as the
    /// call the host made, its usage with it: every call a relay charges is a
    /// call the engine counts.
    #[tokio::test]
    async fn an_answer_with_no_content_is_still_counted() {
        let (base, wrote) = streaming(std::iter::empty(), usize::MAX).await;
        let client = DaemonInferenceClient::new(base, "chat", "embed").unwrap();
        let ledger = client.usage_ledger();
        let failed = client
            .complete_with_tokens(&schema_prompt(), 64_000)
            .await
            .expect_err("no content is no answer");
        assert!(failed.to_string().contains("neither content"), "{failed}");
        assert_eq!(wrote.await.unwrap(), None);
        let counted = ledger.snapshot();
        assert_eq!(
            (
                counted.calls,
                counted.prompt_tokens,
                counted.completion_tokens,
                counted.total_tokens
            ),
            (1, 5, 7, 12)
        );
    }

    /// A server that answers each connection in turn with the next of
    /// `replies`, streamed: a reply is its content pieces, its finish reason
    /// and the completion tokens its usage states. It hands back the JSON
    /// body of every request it was sent.
    async fn replying(
        replies: Vec<(Vec<&'static str>, &'static str, u32)>,
    ) -> (
        String,
        std::sync::Arc<std::sync::Mutex<Vec<serde_json::Value>>>,
    ) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = asked.clone();
        tokio::spawn(async move {
            for (pieces, finish, completion_tokens) in replies {
                let (mut sock, _) = listener.accept().await.unwrap();
                // The whole request: its head, then as many bytes as the
                // head's content-length says.
                let mut got = Vec::new();
                let mut buf = vec![0u8; 1 << 16];
                let body = loop {
                    let n = sock.read(&mut buf).await.unwrap();
                    got.extend_from_slice(&buf[..n]);
                    let text = String::from_utf8_lossy(&got).to_string();
                    let Some((head, body)) = text.split_once("\r\n\r\n") else {
                        continue;
                    };
                    let length: usize = head
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|v| v.trim().parse().unwrap())
                        })
                        .unwrap();
                    if body.len() >= length || n == 0 {
                        break body.to_string();
                    }
                };
                seen.lock()
                    .unwrap()
                    .push(serde_json::from_str(&body).unwrap());
                let mut out = String::from(
                    "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n",
                );
                for piece in pieces {
                    let chunk = serde_json::json!({"choices": [{"delta": {"content": piece}}]});
                    out.push_str(&format!("data: {chunk}\n\n"));
                }
                let end = serde_json::json!({
                    "choices": [{"delta": {}, "finish_reason": finish}],
                    "usage": {"prompt_tokens": 100, "completion_tokens": completion_tokens,
                              "total_tokens": 100 + completion_tokens}});
                out.push_str(&format!("data: {end}\n\ndata: [DONE]\n\n"));
                sock.write_all(out.as_bytes()).await.unwrap();
                let _ = sock.shutdown().await;
            }
        });
        (format!("http://{addr}"), asked)
    }

    /// RESOLVE's card question as its composer sends it: a schema, no
    /// thinking planned, and a limit sized for the answer (256 tokens and 16
    /// a card, here 7 cards).
    fn cards_prompt() -> ChatPrompt {
        schema_prompt()
            .with_phase_id("resolve_cards")
            .with_max_output_tokens(368)
    }

    /// The recorded cut (the wessex-hoard sample read through OpenRouter,
    /// 2026-12-20, document 19's person cards: 368 completion tokens at a
    /// limit of 368, `{"groups": [[1, 6], [2, ` written) is not the answer:
    /// the question is asked once more with room, the second reply is the
    /// answer, and both calls are counted.
    #[tokio::test]
    async fn an_answer_cut_at_its_limit_is_asked_once_more_with_room() {
        let whole = r#"{"groups": [[1, 6], [2, 5], [3], [4], [7]]}"#;
        let (base, asked) = replying(vec![
            (
                vec!["{\n  \"groups\": [\n    [1, 6],\n    [2, "],
                "length",
                368,
            ),
            (vec![whole], "stop", 420),
        ])
        .await;
        let client = DaemonInferenceClient::new(base, "chat", "embed").unwrap();
        let ledger = client.usage_ledger();
        let text = client.complete(&cards_prompt()).await.unwrap();
        assert_eq!(text, whole, "the cut reply is not the answer");
        let asked = asked.lock().unwrap();
        assert_eq!(asked.len(), 2);
        assert_eq!(asked[0]["max_tokens"], 368);
        assert_eq!(asked[1]["max_tokens"], 368 + super::UNASKED_THINKING_ROOM);
        assert_eq!(asked[0]["messages"], asked[1]["messages"]);
        let counted = ledger.snapshot();
        assert_eq!((counted.calls, counted.completion_tokens), (2, 788));
    }

    /// The other recorded shape of that cut: the limit spent with nothing
    /// written. It is asked again the same way.
    #[tokio::test]
    async fn a_limit_spent_with_nothing_written_is_asked_once_more_too() {
        let whole = r#"{"groups": [[1, 2]]}"#;
        let (base, asked) =
            replying(vec![(vec![], "length", 288), (vec![whole], "stop", 300)]).await;
        let client = DaemonInferenceClient::new(base, "chat", "embed").unwrap();
        let text = client
            .complete(&cards_prompt().with_max_output_tokens(288))
            .await
            .unwrap();
        assert_eq!(text, whole);
        assert_eq!(asked.lock().unwrap().len(), 2);
    }

    /// Cut again with room, it is an error that names both cuts, never an
    /// answer, and it is not asked a third time.
    #[tokio::test]
    async fn an_answer_cut_twice_is_an_error_and_never_an_answer() {
        let (base, asked) = replying(vec![
            (vec!["{\"groups\": [[1, "], "length", 368),
            (vec!["{\"groups\": [[1, 6], [2"], "length", 2416),
            (vec![r#"{"groups": [[1]]}"#], "stop", 10),
        ])
        .await;
        let client = DaemonInferenceClient::new(base, "chat", "embed").unwrap();
        let failed = client
            .complete(&cards_prompt())
            .await
            .expect_err("a cut answer is no answer");
        let said = failed.to_string();
        assert!(
            said.contains("cut at its token limit twice")
                && said.contains("368 completion tokens at a limit of 368")
                && said.contains("2416 at 2416"),
            "{said}"
        );
        assert_eq!(asked.lock().unwrap().len(), 2);
    }

    /// What is not that cut is returned as it was before, asked once: a
    /// reply to a request that asked for thinking (the window reader reads a
    /// cut answer's whole elements itself), and a reply the host stopped
    /// short of the limit it was sent.
    #[tokio::test]
    async fn a_cut_the_limit_did_not_make_is_returned_as_before() {
        let part = "{\"particulars\": [{\"ref\": \"p1\"}";
        let (base, asked) = replying(vec![(vec![part], "length", 64_000)]).await;
        let client = DaemonInferenceClient::new(base, "chat", "embed").unwrap();
        let mut reader = schema_prompt().with_max_output_tokens(64_000);
        reader.thinking_tokens = Some(22_000);
        assert_eq!(client.complete(&reader).await.unwrap(), part);
        assert_eq!(asked.lock().unwrap().len(), 1);

        let (base, asked) = replying(vec![(vec![part], "length", 200)]).await;
        let client = DaemonInferenceClient::new(base, "chat", "embed").unwrap();
        assert_eq!(client.complete(&cards_prompt()).await.unwrap(), part);
        assert_eq!(asked.lock().unwrap().len(), 1);
    }

    #[test]
    fn a_positive_think_budget_turns_the_templates_thinking_on() {
        assert_eq!(template_thinking(48_000), Some(true));
        assert_eq!(template_thinking(0), Some(false));
    }

    /// The grammar failed after the object closed: the object is the answer.
    /// Cut short, or failed another way, it is not.
    #[test]
    fn an_answer_whole_before_the_grammar_failed_stands() {
        let cause = "got exception: Unexpected empty grammar stack after accepting piece: 3 (18)";
        assert!(whole_before(cause, "{\"a\": [1, 2]}\n"));
        assert!(!whole_before(cause, "{\"a\": [1, 2"));
        assert!(!whole_before(cause, "[1, 2]"));
        assert!(!whole_before("the slot was cancelled", "{\"a\": 1}"));
    }
}
