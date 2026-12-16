// SPDX-License-Identifier: AGPL-3.0-or-later
//! The models' crossing into the DR loop: a contract-crate provider as a
//! dr-core one.
//!
//! Seam (cec-dedup-dr, L6). The loop and the gate's judge live in dr-core,
//! which links no path crate but the protocol and the wire
//! (quality/ROLES.toml), so they take dr-core's own `InferenceProvider`
//! over dr-core's copy of the completion vocabulary. The live models —
//! `oicp_client::RemoteApiProvider` in the DR's launch, ceek-serve's
//! provider slot in the verify route — implement the contract crate's
//! trait over `oicp-types`. The two vocabularies are the same upstream
//! files (cec-s1-1-dr-loop lifted dr-core's verbatim, cuts named), so this
//! wrapper only carries values across: every method dr-core's trait has is
//! forwarded to the wrapped provider, so an override the live provider makes
//! (the model id it reports, its serving locus, its finish reasons) reaches
//! the loop unchanged, and a default stays the wrapped provider's default.
//!
//! How each value crosses, and why it is lossless:
//! - the request, the response, the capabilities and the stream usage
//!   cross by serde (`to_value` then `from_value`): both sides derive the
//!   same wire form. What the wire form drops is carried by hand: the
//!   request's `admission` (never serialized, by construction) and the
//!   response's `finish_reason` (`FinishReason::Error`'s message collapses
//!   to `"error"` on the wire).
//! - `Speed`, `FinishReason`, `StreamFrame`, `ServingLocus` and `Error` are
//!   matched variant by variant.
//!
//! dr-live takes this crossing with the live port (cec-d1-live).

use std::pin::Pin;
use std::sync::Arc;

use async_trait::async_trait;
use futures::{Stream, StreamExt};
use serde::de::DeserializeOwned;
use serde::Serialize;

use dr_core::traits as dr;
use dr_core::types as dt;
use sovereign_contracts::error::Error as CError;
use sovereign_contracts::traits as ct;
use sovereign_contracts::types as cty;

/// A contract-crate provider, as the loop's and the judge's model.
///
/// Chat and embeddings are separate slots: a node's draft is usually a chat
/// model and its embedder is a different file, and one `RemoteApiProvider`
/// names one model. `wrap` keeps the old one-model shape (the judge's free
/// functions, the tests); `wrap_with_embed` is the launch's two-model shape.
pub struct DrProvider {
    chat: Arc<dyn ct::InferenceProvider>,
    embed: Arc<dyn ct::InferenceProvider>,
}

impl DrProvider {
    /// Wrap `inner` for the loop or the judge's free functions, with the
    /// same model for chat and embeddings.
    pub fn wrap(inner: Arc<dyn ct::InferenceProvider>) -> Arc<dyn dr::InferenceProvider> {
        Self::wrap_with_embed(inner.clone(), inner)
    }

    /// Wrap `chat` and `embed` separately: the loop's drafts and judge use
    /// `chat`; the port's retrieval embeddings use `embed`.
    pub fn wrap_with_embed(
        chat: Arc<dyn ct::InferenceProvider>,
        embed: Arc<dyn ct::InferenceProvider>,
    ) -> Arc<dyn dr::InferenceProvider> {
        Arc::new(DrProvider { chat, embed })
    }
}

/// One value across by its wire form. Both sides derive the same serde
/// shape, so a failure here is a drift between the two copies, reported as
/// the crossing's error, never defaulted.
fn cross<A: Serialize, B: DeserializeOwned>(what: &str, value: &A) -> dr_core::Result<B> {
    serde_json::to_value(value)
        .and_then(serde_json::from_value)
        .map_err(|e| dr_core::Error::Serialization(format!("{what} crossing into dr-core: {e}")))
}

fn request(r: &dt::CompletionRequest) -> dr_core::Result<cty::CompletionRequest> {
    let mut out: cty::CompletionRequest = cross("completion request", r)?;
    out.admission = r
        .admission
        .as_ref()
        .map(|a| cty::TurnAdmission::new(a.id()));
    Ok(out)
}

/// [`request`], with the chat model pinned when the caller left it open.
///
/// `RemoteApiProvider` leaves the wire `model` empty for a Fast request (the
/// old daemon's slot picker filled it). A llama-server needs the name; the
/// DR's draft is a named model, so the bridge names it here.
fn request_for(r: &dt::CompletionRequest, model: &str) -> dr_core::Result<cty::CompletionRequest> {
    let mut out = request(r)?;
    if out.model_id.is_none() {
        out.model_id = Some(model.to_string());
    }
    Ok(out)
}

/// A contract-crate locus as dr-core's, variant by variant: the one
/// crossing, which ceek-serve's declared loci read too (cec-p1-locus).
pub fn locus(l: ct::ServingLocus) -> dr::ServingLocus {
    match l {
        ct::ServingLocus::OwnWeights => dr::ServingLocus::OwnWeights,
        ct::ServingLocus::ForwardsOnBox => dr::ServingLocus::ForwardsOnBox,
        ct::ServingLocus::ForwardsOffBox => dr::ServingLocus::ForwardsOffBox,
        ct::ServingLocus::ForwardsToThirdParty => dr::ServingLocus::ForwardsToThirdParty,
    }
}

fn speed(s: dt::Speed) -> cty::Speed {
    match s {
        dt::Speed::Fast => cty::Speed::Fast,
        dt::Speed::Medium => cty::Speed::Medium,
        dt::Speed::Slow => cty::Speed::Slow,
    }
}

fn finish(r: cty::FinishReason) -> dt::FinishReason {
    match r {
        cty::FinishReason::Stop => dt::FinishReason::Stop,
        cty::FinishReason::Length => dt::FinishReason::Length,
        cty::FinishReason::ToolCalls => dt::FinishReason::ToolCalls,
        cty::FinishReason::ContentFilter => dt::FinishReason::ContentFilter,
        cty::FinishReason::Cancelled => dt::FinishReason::Cancelled,
        cty::FinishReason::Error(m) => dt::FinishReason::Error(m),
    }
}

/// The process's model calls through the crossing, counted where every
/// DR call passes (step two: the DR's cost is read off its own run, not a
/// shared server's log). Streams are not counted: the loop issues none (it
/// calls `complete` only).
pub mod meter {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

    static CHAT_CALLS: AtomicU64 = AtomicU64::new(0);
    static CHAT_FAILED: AtomicU64 = AtomicU64::new(0);
    static PROMPT_TOKENS: AtomicU64 = AtomicU64::new(0);
    static COMPLETION_TOKENS: AtomicU64 = AtomicU64::new(0);
    static EMBED_CALLS: AtomicU64 = AtomicU64::new(0);
    static EMBED_FAILED: AtomicU64 = AtomicU64::new(0);

    /// A snapshot of the counters.
    #[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
    pub struct ModelCalls {
        pub chat_calls: u64,
        pub chat_failed: u64,
        pub prompt_tokens: u64,
        pub completion_tokens: u64,
        pub embed_calls: u64,
        pub embed_failed: u64,
        /// Step two (dr-lean): the same counts by the stage and step the
        /// loop was in when it called (`dr_core::deep_research::call_stage`),
        /// `stage.step` or `stage`; `unscoped` for a call made outside every
        /// stage. Sums to the totals above.
        #[serde(default)]
        pub by_stage: std::collections::BTreeMap<String, StageCalls>,
    }

    /// One stage's share of the run's model calls.
    #[derive(Debug, Clone, Copy, Default, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
    pub struct StageCalls {
        pub chat_calls: u64,
        pub prompt_tokens: u64,
        pub completion_tokens: u64,
        pub embed_calls: u64,
    }

    static BY_STAGE: std::sync::Mutex<std::collections::BTreeMap<String, StageCalls>> =
        std::sync::Mutex::new(std::collections::BTreeMap::new());

    fn add_to_stage(f: impl FnOnce(&mut StageCalls)) {
        let stage = dr_core::deep_research::call_stage::current();
        if let Ok(mut m) = BY_STAGE.lock() {
            f(m.entry(stage).or_default());
        }
    }

    pub fn snapshot() -> ModelCalls {
        ModelCalls {
            chat_calls: CHAT_CALLS.load(Relaxed),
            chat_failed: CHAT_FAILED.load(Relaxed),
            prompt_tokens: PROMPT_TOKENS.load(Relaxed),
            completion_tokens: COMPLETION_TOKENS.load(Relaxed),
            embed_calls: EMBED_CALLS.load(Relaxed),
            embed_failed: EMBED_FAILED.load(Relaxed),
            by_stage: BY_STAGE.lock().map(|m| m.clone()).unwrap_or_default(),
        }
    }

    pub(super) fn chat<T>(r: &Result<T, super::CError>, usage: impl Fn(&T) -> (u64, u64)) {
        CHAT_CALLS.fetch_add(1, Relaxed);
        // The run's call cap counts the same calls (`--max-calls`).
        dr_core::deep_research::call_stage::note_call();
        let (p, c) = r.as_ref().map(&usage).unwrap_or((0, 0));
        add_to_stage(|s| {
            s.chat_calls += 1;
            s.prompt_tokens += p;
            s.completion_tokens += c;
        });
        match r {
            Ok(_) => {
                PROMPT_TOKENS.fetch_add(p, Relaxed);
                COMPLETION_TOKENS.fetch_add(c, Relaxed);
            }
            Err(_) => {
                CHAT_FAILED.fetch_add(1, Relaxed);
            }
        }
    }

    pub(super) fn embed<T, E>(r: &Result<T, E>) {
        EMBED_CALLS.fetch_add(1, Relaxed);
        add_to_stage(|s| s.embed_calls += 1);
        if r.is_err() {
            EMBED_FAILED.fetch_add(1, Relaxed);
        }
    }

    /// Prompt and completion tokens of one response; completion falls back
    /// to `tokens_used - prompt_tokens` where the split is not given.
    pub(super) fn usage(r: &super::cty::CompletionResponse) -> (u64, u64) {
        let p = r.prompt_tokens as u64;
        let c = r
            .completion_tokens
            .map(u64::from)
            .unwrap_or_else(|| (r.tokens_used as u64).saturating_sub(p));
        (p, c)
    }
}

fn response(r: cty::CompletionResponse) -> dr_core::Result<dt::CompletionResponse> {
    let mut out: dt::CompletionResponse = cross("completion response", &r)?;
    out.finish_reason = r.finish_reason.map(finish);
    Ok(out)
}

fn frame(f: cty::StreamFrame) -> dt::StreamFrame {
    match f {
        cty::StreamFrame::Token(t) => dt::StreamFrame::Token(t),
        cty::StreamFrame::Finish { reason, usage } => {
            let usage = usage.and_then(|u| cross("stream usage", &u).ok());
            dt::StreamFrame::Finish {
                reason: finish(reason),
                usage,
            }
        }
        cty::StreamFrame::Error(e) => dt::StreamFrame::Error(e),
    }
}

/// A contract error as dr-core's: the same enum, variant for variant.
pub fn to_dr_error(e: CError) -> dr_core::Error {
    use dr_core::Error as D;
    match e {
        CError::Inference(m) => D::Inference(m),
        CError::ComputeUnavailable { slot, reason } => D::ComputeUnavailable { slot, reason },
        CError::ModelNotLoaded(m) => D::ModelNotLoaded(m),
        CError::Routing(m) => D::Routing(m),
        CError::QueueShed {
            position,
            predicted_wait_ms,
            retry_after_secs,
        } => D::QueueShed {
            position,
            predicted_wait_ms,
            retry_after_secs,
        },
        CError::ContextExceeded {
            prompt_tokens,
            n_ctx,
        } => D::ContextExceeded {
            prompt_tokens,
            n_ctx,
        },
        CError::Planning(m) => D::Planning(m),
        CError::Execution(m) => D::Execution(m),
        CError::Tool { tool_id, message } => D::Tool { tool_id, message },
        CError::ToolNotFound(m) => D::ToolNotFound(m),
        CError::Storage(m) => D::Storage(m),
        CError::NotFound(m) => D::NotFound(m),
        CError::PermissionDenied(m) => D::PermissionDenied(m),
        CError::NotImplemented(m) => D::NotImplemented(m),
        CError::Serialization(m) => D::Serialization(m),
        CError::InvalidInput(m) => D::InvalidInput(m),
        CError::Cancelled => D::Cancelled,
        CError::RepairNotSupported => D::RepairNotSupported,
        CError::UpdateNotAuthorised => D::UpdateNotAuthorised,
        CError::Other(b) => D::Other(b),
    }
}

/// dr-core's error as the contract crate's, for a live caller that answers
/// on the contract's vocabulary (ceek-serve's verify route sheds a
/// `QueueShed` as backpressure).
pub fn to_contract_error(e: dr_core::Error) -> CError {
    use dr_core::Error as D;
    match e {
        D::Inference(m) => CError::Inference(m),
        D::ComputeUnavailable { slot, reason } => CError::ComputeUnavailable { slot, reason },
        D::ModelNotLoaded(m) => CError::ModelNotLoaded(m),
        D::Routing(m) => CError::Routing(m),
        D::QueueShed {
            position,
            predicted_wait_ms,
            retry_after_secs,
        } => CError::QueueShed {
            position,
            predicted_wait_ms,
            retry_after_secs,
        },
        D::ContextExceeded {
            prompt_tokens,
            n_ctx,
        } => CError::ContextExceeded {
            prompt_tokens,
            n_ctx,
        },
        D::Planning(m) => CError::Planning(m),
        D::Execution(m) => CError::Execution(m),
        D::Tool { tool_id, message } => CError::Tool { tool_id, message },
        D::ToolNotFound(m) => CError::ToolNotFound(m),
        D::Storage(m) => CError::Storage(m),
        D::NotFound(m) => CError::NotFound(m),
        D::PermissionDenied(m) => CError::PermissionDenied(m),
        D::NotImplemented(m) => CError::NotImplemented(m),
        D::Serialization(m) => CError::Serialization(m),
        D::InvalidInput(m) => CError::InvalidInput(m),
        D::Cancelled => CError::Cancelled,
        D::RepairNotSupported => CError::RepairNotSupported,
        D::UpdateNotAuthorised => CError::UpdateNotAuthorised,
        D::Other(b) => CError::Other(b),
    }
}

type DrStream<T> = Pin<Box<dyn Stream<Item = T> + Send>>;

fn text_stream(
    s: DrStream<sovereign_contracts::error::Result<String>>,
) -> DrStream<dr_core::Result<String>> {
    Box::pin(s.map(|item| item.map_err(to_dr_error)))
}

fn frame_stream(s: DrStream<cty::StreamFrame>) -> DrStream<dt::StreamFrame> {
    Box::pin(s.map(frame))
}

#[async_trait]
impl dr::InferenceProvider for DrProvider {
    async fn complete(&self, r: &dt::CompletionRequest) -> dr_core::Result<dt::CompletionResponse> {
        let out = self
            .chat
            .complete(&request_for(
                r,
                &self.chat.model_id_for(speed(r.preferred_speed)),
            )?)
            .await;
        meter::chat(&out, meter::usage);
        response(out.map_err(to_dr_error)?)
    }

    async fn complete_stream(
        &self,
        r: &dt::CompletionRequest,
    ) -> dr_core::Result<DrStream<dr_core::Result<String>>> {
        let s = self
            .chat
            .complete_stream(&request_for(
                r,
                &self.chat.model_id_for(speed(r.preferred_speed)),
            )?)
            .await
            .map_err(to_dr_error)?;
        Ok(text_stream(s))
    }

    async fn complete_stream_with_id(
        &self,
        r: &dt::CompletionRequest,
    ) -> dr_core::Result<(DrStream<dr_core::Result<String>>, String)> {
        let (s, id) = self
            .chat
            .complete_stream_with_id(&request_for(
                r,
                &self.chat.model_id_for(speed(r.preferred_speed)),
            )?)
            .await
            .map_err(to_dr_error)?;
        Ok((text_stream(s), id))
    }

    async fn complete_stream_with_finish(
        &self,
        r: &dt::CompletionRequest,
    ) -> dr_core::Result<DrStream<dt::StreamFrame>> {
        let s = self
            .chat
            .complete_stream_with_finish(&request_for(
                r,
                &self.chat.model_id_for(speed(r.preferred_speed)),
            )?)
            .await
            .map_err(to_dr_error)?;
        Ok(frame_stream(s))
    }

    async fn complete_stream_with_id_and_finish(
        &self,
        r: &dt::CompletionRequest,
    ) -> dr_core::Result<(DrStream<dt::StreamFrame>, String)> {
        let (s, id) = self
            .chat
            .complete_stream_with_id_and_finish(&request_for(
                r,
                &self.chat.model_id_for(speed(r.preferred_speed)),
            )?)
            .await
            .map_err(to_dr_error)?;
        Ok((frame_stream(s), id))
    }

    async fn embed(&self, text: &str) -> dr_core::Result<Vec<f32>> {
        let out = self.embed.embed(text).await;
        meter::embed(&out);
        out.map_err(to_dr_error)
    }

    async fn embed_batch(&self, texts: &[String]) -> dr_core::Result<Vec<Vec<f32>>> {
        let out = self.embed.embed_batch(texts).await;
        meter::embed(&out);
        out.map_err(to_dr_error)
    }

    async fn complete_batch(
        &self,
        requests: &[dt::CompletionRequest],
    ) -> dr_core::Result<Vec<dt::CompletionResponse>> {
        let requests = requests
            .iter()
            .map(|r| request_for(r, &self.chat.model_id_for(speed(r.preferred_speed))))
            .collect::<dr_core::Result<Vec<_>>>()?;
        let responses = self.chat.complete_batch(&requests).await;
        meter::chat(&responses, |rs: &Vec<cty::CompletionResponse>| {
            rs.iter()
                .map(meter::usage)
                .fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1))
        });
        responses
            .map_err(to_dr_error)?
            .into_iter()
            .map(response)
            .collect()
    }

    async fn embed_query(&self, query: &str) -> dr_core::Result<Vec<f32>> {
        let out = self.embed.embed_query(query).await;
        meter::embed(&out);
        out.map_err(to_dr_error)
    }

    async fn rerank_batch(&self, query: &str, docs: &[String]) -> dr_core::Result<Vec<f32>> {
        self.chat
            .rerank_batch(query, docs)
            .await
            .map_err(to_dr_error)
    }

    fn model_id_for(&self, s: dt::Speed) -> String {
        self.chat.model_id_for(speed(s))
    }

    fn embed_model_id(&self) -> String {
        self.embed.embed_model_id()
    }

    fn serving_locus(&self) -> Option<dr::ServingLocus> {
        self.chat.serving_locus().map(locus)
    }

    fn effective_context_size(&self) -> Option<u32> {
        self.chat.effective_context_size()
    }

    fn n_ctx_train_for_primary(&self) -> Option<u32> {
        self.chat.n_ctx_train_for_primary()
    }

    fn count_tokens(&self, text: &str) -> u32 {
        self.chat.count_tokens(text)
    }

    fn code_model_id(&self) -> Option<String> {
        self.chat.code_model_id()
    }

    async fn warmup_primary(&self) -> dr_core::Result<()> {
        self.chat.warmup_primary().await.map_err(to_dr_error)
    }

    fn capabilities(&self) -> dt::ProviderCapabilities {
        // Infallible in both traits; a drift between the two copies' wire
        // forms is a build-time defect, so it panics with its cause rather
        // than answering capabilities the provider did not declare.
        cross("provider capabilities", &self.chat.capabilities()).unwrap_or_else(|e| panic!("{e}"))
    }

    fn load_extra_slot(
        &self,
        slot_name: String,
        path: std::path::PathBuf,
        context_size: u32,
    ) -> dr_core::Result<String> {
        self.chat
            .load_extra_slot(slot_name, path, context_size)
            .map_err(to_dr_error)
    }

    fn unload_extra_slot(&self, slot_name: &str) -> dr_core::Result<Option<String>> {
        self.chat.unload_extra_slot(slot_name).map_err(to_dr_error)
    }

    fn extras_inventory(&self) -> Vec<(String, String)> {
        self.chat.extras_inventory()
    }

    async fn lender_manifest(&self) -> Option<(String, Vec<String>)> {
        self.chat.lender_manifest().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A contract provider whose every override is distinguishable from a
    /// default, so a method the bridge failed to forward shows.
    struct Marked;

    #[async_trait]
    impl ct::InferenceProvider for Marked {
        async fn complete(
            &self,
            r: &cty::CompletionRequest,
        ) -> sovereign_contracts::error::Result<cty::CompletionResponse> {
            let admitted = r.admission.as_ref().map(|a| a.id().to_string());
            Ok(cty::CompletionResponse {
                text: format!("{}|{:?}|{:?}", r.prompt, r.preferred_speed, admitted),
                tokens_used: 3,
                prompt_tokens: 1,
                model_id: "m".into(),
                latency_ms: 0,
                oicp_meta: None,
                finish_reason: Some(cty::FinishReason::Error("oom".into())),
                completion_tokens: None,
                logprobs: None,
                cost_usd: None,
            })
        }
        async fn complete_stream(
            &self,
            _r: &cty::CompletionRequest,
        ) -> sovereign_contracts::error::Result<
            Pin<Box<dyn Stream<Item = sovereign_contracts::error::Result<String>> + Send>>,
        > {
            Err(CError::queue_shed(3, 2_500))
        }
        async fn complete_stream_with_finish(
            &self,
            _r: &cty::CompletionRequest,
        ) -> sovereign_contracts::error::Result<Pin<Box<dyn Stream<Item = cty::StreamFrame> + Send>>>
        {
            Ok(Box::pin(futures::stream::iter(vec![
                cty::StreamFrame::Token("a".into()),
                cty::StreamFrame::Finish {
                    reason: cty::FinishReason::Error("oom".into()),
                    usage: None,
                },
            ])))
        }
        async fn embed(&self, _t: &str) -> sovereign_contracts::error::Result<Vec<f32>> {
            Ok(vec![1.0])
        }
        fn model_id_for(&self, s: cty::Speed) -> String {
            format!("model-{s:?}")
        }
        fn serving_locus(&self) -> Option<ct::ServingLocus> {
            Some(ct::ServingLocus::ForwardsToThirdParty)
        }
        fn capabilities(&self) -> cty::ProviderCapabilities {
            cty::ProviderCapabilities {
                max_context_tokens: 4096,
                supports_structured_output: true,
                relative_speed: cty::Speed::Fast,
                relative_reasoning: cty::Depth::Moderate,
            }
        }
    }

    #[tokio::test]
    async fn the_crossing_carries_the_request_the_admission_and_the_overrides() {
        let p = DrProvider::wrap(Arc::new(Marked));
        let request = dt::CompletionRequest {
            prompt: "q".into(),
            preferred_speed: dt::Speed::Slow,
            admission: Some(dt::TurnAdmission::new("turn-7")),
            ..Default::default()
        };
        let r = p.complete(&request).await.expect("complete");
        assert_eq!(r.text, "q|Slow|Some(\"turn-7\")");
        // The wire form collapses an error finish to `"error"`; the
        // crossing keeps its message.
        assert_eq!(r.finish_reason, Some(dt::FinishReason::Error("oom".into())));
        assert_eq!(p.model_id_for(dt::Speed::Fast), "model-Fast");
        assert_eq!(
            p.serving_locus(),
            Some(dr::ServingLocus::ForwardsToThirdParty)
        );
    }

    #[tokio::test]
    async fn an_error_keeps_its_variant_and_a_finish_keeps_its_message() {
        let p = DrProvider::wrap(Arc::new(Marked));
        let request = dt::CompletionRequest::default();
        match p.complete_stream(&request).await {
            Err(dr_core::Error::QueueShed {
                position: 3,
                predicted_wait_ms: 2_500,
                retry_after_secs: 3,
            }) => {}
            Err(other) => panic!("variant lost: {other}"),
            Ok(_) => panic!("the shed was dropped"),
        }
        let frames: Vec<_> = p
            .complete_stream_with_finish(&request)
            .await
            .expect("stream")
            .collect()
            .await;
        assert!(matches!(
            frames.last(),
            Some(dt::StreamFrame::Finish {
                reason: dt::FinishReason::Error(m),
                ..
            }) if m == "oom"
        ));
        assert!(matches!(
            to_contract_error(dr_core::Error::queue_shed(1, 10)),
            CError::QueueShed { position: 1, .. }
        ));
    }

    /// Step two (dr-lean): the meter counts each call under the stage and
    /// step the loop was in, and a call outside every stage under
    /// `unscoped`. Stage names unique to this test, because the meter is the
    /// process's and other tests call through it too.
    #[tokio::test]
    async fn the_meter_counts_each_call_under_its_stage_and_step() {
        use dr_core::deep_research::call_stage;
        let p = DrProvider::wrap(Arc::new(Marked));
        let request = dt::CompletionRequest::default();
        call_stage::scope("meter_test_audit", async {
            call_stage::step("judge", async {
                p.complete(&request).await.expect("complete");
                p.complete(&request).await.expect("complete");
            })
            .await;
            p.embed("x").await.expect("embed");
        })
        .await;
        let by = meter::snapshot().by_stage;
        let judge = by
            .get("meter_test_audit.judge")
            .copied()
            .unwrap_or_default();
        assert_eq!(judge.chat_calls, 2, "{by:?}");
        assert_eq!(judge.prompt_tokens, 2);
        assert_eq!(judge.completion_tokens, 4);
        let stage = by.get("meter_test_audit").copied().unwrap_or_default();
        assert_eq!((stage.chat_calls, stage.embed_calls), (0, 1), "{by:?}");
        let unscoped =
            |m: &meter::ModelCalls| m.by_stage.get("unscoped").map_or(0, |s| s.chat_calls);
        let before = unscoped(&meter::snapshot());
        p.complete(&request).await.expect("complete");
        assert!(
            unscoped(&meter::snapshot()) > before,
            "a call outside every stage is named"
        );
    }
}
