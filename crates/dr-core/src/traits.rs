// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai shared/crates/sovereign-contracts/src/traits.rs@4b029d3d0
//! The behavioural contracts of the system: inference, routing, planning,
//! tools, the storage sub-traits (+ `StateStore` supertrait), the approval
//! channel, and the optional oracles a `Runtime` can be wired with. Every
//! item is declared explicitly (no glob re-exports) — see lib.rs.
//!
//! Campaign record (cec-s1-1-dr-loop; PORT_INVENTORY's landing order,
//! "`traits::InferenceProvider`"): upstream this file is a 2k-line god file
//! of every behavioural contract a `Runtime` is wired with. The DR loop and
//! the gate's judge reach one: `InferenceProvider` (the charter's
//! `InferencePort`; the judge and the draft are `ModelRole`s over it), with
//! `ServingLocus` and `frames_to_text_stream` beside it. Those lines are
//! verbatim. The named cut: the routing, planning, tool, storage, mesh,
//! approval and insight contracts (sections 2-8 and the oracles above
//! section 1) — the daemon's, not the loop's; the `oicp` slot re-export and
//! the `LocalInferenceService` re-export (their modules are not in the
//! slice); and seven defaulted `InferenceProvider` methods whose signatures
//! name the cut host vocabulary (`edit_slot_info`, `probe_logprobs`,
//! `resident_slots`, `decode_evidence`, `primary_slot_status`,
//! `compute_children`, `peer_manifests` — slot residency, engine
//! observation, the mesh manifest). Every cut method has a default, the
//! loop and the judge call none of them, and none of the loop's test
//! providers overrides one, so the methods kept behave as upstream's.
use std::pin::Pin;

use async_trait::async_trait;
use futures::Stream;

use crate::error::{Error, Result};
use crate::types::*;

// ─── 1. Inference ──────────────────────────────────────────────

// Campaign cut: the slot re-export (`ComputeChildStatus`, `ResidentSlot`,
// `SlotPlacement`, `WorkerPlacement`) — `oicp::slot` is not in the slice.

/// The inference backend contract: completions (one-shot, streaming, batch),
/// embeddings, optional rerank, plus slot/model introspection. Implemented by
/// the embedded llama.cpp engine, remote HTTP forwarders, mesh-peer wrappers,
/// and test stubs — the many defaulted methods keep those impls minimal.
/// Where a turn actually executes, from the serving provider's point of view.
///
/// A closed set of three, so an enum rather than a pair of booleans that can
/// disagree (ARCH §2.1). The distinction that earns the third variant is
/// privacy: forwarding to a daemon on `127.0.0.1` crosses no trust boundary,
/// forwarding to another machine crosses the one that `ShardingPrivacy::LocalOnly`
/// exists to defend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServingLocus {
    /// This process owns the weights and runs the turn itself.
    OwnWeights,
    /// Forwards to another process on THIS machine — the attach-mode desktop
    /// and the CLI's chat bootstrap, both pointed at a local daemon over
    /// loopback. Nothing leaves the box.
    ForwardsOnBox,
    /// Forwards to another MACHINE — a `terminal`-class node and its bound
    /// entry node. The prompt leaves this host, so a `local_only` envelope
    /// cannot be honoured here at all.
    ForwardsOffBox,
    /// Forwards to a party outside the estate: a hosted vendor configured as
    /// this node's `[engine]`. The operator's config is the release for
    /// completions; texts to embed or rerank never go (`oicp_client::FarEnd`).
    ForwardsToThirdParty,
}

// Campaign record (cec-p1-served): the judge's rule, moved out of
// `judge_locus_refusal` onto the type, so a host's `local_only` admission
// (OICP v0.8 §2.23) reads the same answer rather than a second one.
impl ServingLocus {
    /// Whether a turn served here stays on this machine: this process's own
    /// weights, or another process on this machine over loopback. Another
    /// machine and a third party do not.
    pub fn on_this_machine(self) -> bool {
        match self {
            ServingLocus::OwnWeights | ServingLocus::ForwardsOnBox => true,
            ServingLocus::ForwardsOffBox | ServingLocus::ForwardsToThirdParty => false,
        }
    }

    /// The locus as a refusal names it.
    pub fn name(self) -> &'static str {
        match self {
            ServingLocus::OwnWeights => "own-weights",
            ServingLocus::ForwardsOnBox => "forwards-on-box",
            ServingLocus::ForwardsOffBox => "forwards-off-box",
            ServingLocus::ForwardsToThirdParty => "forwards-to-third-party",
        }
    }
}

#[async_trait]
pub trait InferenceProvider: Send + Sync {
    /// One-shot completion (no streaming).
    async fn complete(&self, request: &CompletionRequest) -> Result<CompletionResponse>;

    /// Stream the completion as plain text chunks. Carries no metadata — the
    /// `_with_id` / `_with_finish` variants below add provenance and finish reasons.
    async fn complete_stream(
        &self,
        request: &CompletionRequest,
    ) -> Result<Pin<Box<dyn Stream<Item = Result<String>> + Send>>>;

    /// Streaming variant that also returns the model id actually
    /// chosen to serve this request. Exists because
    /// `complete_stream` itself returns only a `Stream<String>` —
    /// there's nowhere to attach "I routed this to peer mac-peer's
    /// Qwen3.5-9B" to, so streaming provenance has historically
    /// fallen back to the synchronous `model_id_for(Speed)` which
    /// can't see any routing decision made inside the async call.
    ///
    /// Default implementation preserves the legacy behaviour:
    /// delegate to `complete_stream` and stamp the model_id with
    /// whatever `model_id_for` reports for the request's speed.
    /// Mesh-aware wrappers override this to return the peer-
    /// attributed id (e.g. `"Qwen3.5-9B @ peer mac-peer"`). All
    /// pre-existing providers and test mocks keep working
    /// unmodified.
    async fn complete_stream_with_id(
        &self,
        request: &CompletionRequest,
    ) -> Result<(Pin<Box<dyn Stream<Item = Result<String>> + Send>>, String)> {
        let stream = self.complete_stream(request).await?;
        Ok((stream, self.model_id_for(request.preferred_speed)))
    }

    /// Streaming variant that yields typed [`StreamFrame`]s and ends
    /// with a terminal [`StreamFrame::Finish`] carrying the
    /// [`FinishReason`] the provider observed (`Stop` for EOS,
    /// `Length` for `max_tokens`, `Cancelled` for receiver-drop, etc.).
    ///
    /// The default implementation wraps [`complete_stream`] and
    /// synthesises `Finish { reason: Stop, usage: None }` after the
    /// underlying stream closes — adequate for providers that don't
    /// observe truncation themselves (remote APIs that flatten the
    /// signal away, deterministic test stubs). Providers that DO know
    /// why generation stopped (`EmbeddedLlamaCpp`) override this method
    /// so the SSE bridge can emit an accurate OpenAI `finish_reason`.
    ///
    /// Receivers MUST treat a closed channel without any terminal frame
    /// as `Cancelled` rather than `Stop` — silent truncation is the bug
    /// this method exists to make impossible.
    async fn complete_stream_with_finish(
        &self,
        request: &CompletionRequest,
    ) -> Result<Pin<Box<dyn Stream<Item = StreamFrame> + Send>>> {
        use futures::StreamExt;
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;

        let inner = self.complete_stream(request).await?;
        // Shared between the body map and the tail-once future so the
        // tail can suppress the synthetic Stop when the body already
        // emitted a terminal Error frame.
        let terminal_emitted = Arc::new(AtomicBool::new(false));
        let body_flag = Arc::clone(&terminal_emitted);
        let mapped = inner.flat_map(move |item| {
            let frames: Vec<StreamFrame> = match item {
                Ok(text) => vec![StreamFrame::Token(text)],
                Err(e) => {
                    body_flag.store(true, Ordering::Relaxed);
                    vec![StreamFrame::Finish {
                        reason: FinishReason::Error(format!("{e}")),
                        usage: None,
                    }]
                }
            };
            futures::stream::iter(frames)
        });
        // Append a synthetic Stop frame after the underlying stream
        // closes (unless an Error already terminated it). This is a
        // legacy-bridge default — overrides should emit Length /
        // Cancelled / etc. with real fidelity.
        let tail_flag = terminal_emitted;
        let tail = futures::stream::once(async move {
            if tail_flag.load(Ordering::Relaxed) {
                None
            } else {
                Some(StreamFrame::Finish {
                    reason: FinishReason::Stop,
                    usage: None,
                })
            }
        })
        .filter_map(|f| async move { f });
        Ok(Box::pin(mapped.chain(tail)))
    }

    /// Combined variant: typed `StreamFrame` stream plus the mesh-
    /// attributed `model_id` of the provider that actually served the
    /// request. Equivalent to calling both
    /// [`complete_stream_with_finish`] (for the typed terminal Finish
    /// frame) and [`complete_stream_with_id`] (for the peer-attributed
    /// id) but in a single round-trip so the routing decision and
    /// stream initiation can't drift.
    ///
    /// Default implementation: call `complete_stream_with_finish` and
    /// stamp the synchronous `model_id_for(speed)` (no peer
    /// attribution). Mesh-aware wrappers override to return the real
    /// peer-attributed id alongside the typed stream.
    async fn complete_stream_with_id_and_finish(
        &self,
        request: &CompletionRequest,
    ) -> Result<(Pin<Box<dyn Stream<Item = StreamFrame> + Send>>, String)> {
        let stream = self.complete_stream_with_finish(request).await?;
        Ok((stream, self.model_id_for(request.preferred_speed)))
    }

    /// Document-side embedding of `text`. Query-side callers should use
    /// `embed_query`, which instruction-aware models prefix differently.
    async fn embed(&self, text: &str) -> Result<Vec<f32>>;

    /// Embed a batch of texts in a single forward pass when the backend supports it.
    /// The default implementation falls back to sequential single-text embedding.
    /// Override in providers that can batch (e.g. `EmbeddedLlamaCpp` with llama.cpp
    /// multi-sequence decoding) for significantly higher throughput on corpus ingest.
    async fn embed_batch(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        let mut results = Vec::with_capacity(texts.len());
        for text in texts {
            results.push(self.embed(text).await?);
        }
        Ok(results)
    }

    /// Complete a batch of requests. The default implementation runs them
    /// sequentially. Remote providers (HTTP-based) override this to dispatch
    /// concurrently via `join_all`, achieving parallelism when the server
    /// supports `--parallel N --cont-batching`.
    async fn complete_batch(
        &self,
        requests: &[CompletionRequest],
    ) -> Result<Vec<CompletionResponse>> {
        let mut results = Vec::with_capacity(requests.len());
        for req in requests {
            results.push(self.complete(req).await?);
        }
        Ok(results)
    }

    /// Embed a query string, applying any model-specific query instruction prefix.
    ///
    /// Default implementation calls `embed()` — override in providers that support
    /// asymmetric instruction-aware models (e.g. Qwen3-Embedding) where the query
    /// side gets a different prefix than the document side. The distinction yields
    /// 1–5% retrieval improvement on instruction-aware models.
    async fn embed_query(&self, query: &str) -> Result<Vec<f32>> {
        self.embed(query).await
    }

    /// Cross-encoder rerank. Score each `doc` against `query`; higher
    /// score = more relevant. Returns one score per doc, in the same
    /// order as input. Implementations should batch internally — the
    /// caller passes a single multi-doc request to amortise the
    /// model-load + tokenisation cost.
    ///
    /// Default returns `Err(Error::NotImplemented)` so providers
    /// without a reranker (remote API, mesh peer, stubs) satisfy the
    /// trait without lying about capability. `EmbeddedLlamaCpp`
    /// overrides this when a rerank slot is configured
    /// (`SOVEREIGN_RERANK_MODEL_PATH`, else `[models.kinds] rerank`), and
    /// `oicp-client` implements it over a node's `/v1/rerank`.
    /// The `CorpusIndex::search_with_rerank` path
    /// catches the error and falls back to the un-reranked fusion
    /// result — enabling rerank is purely additive.
    ///
    /// Score semantics are model-specific. bge-reranker-v2-m3 returns
    /// raw rank logits in roughly `[-10, +10]`; conventional
    /// relevance threshold is `0.0` (sigmoid → 0.5). Callers must
    /// not compare scores across providers.
    async fn rerank_batch(&self, query: &str, docs: &[String]) -> Result<Vec<f32>> {
        let _ = (query, docs);
        Err(Error::NotImplemented(
            "rerank_batch not supported by this provider".to_string(),
        ))
    }

    /// Return the model ID that will be selected for a request at the given
    /// speed tier, without running inference. Used to populate provenance on
    /// streaming responses (where `complete_stream` returns no metadata).
    /// Default returns `"unknown"` — override in providers that know their
    /// loaded model names without blocking on a lock.
    fn model_id_for(&self, speed: Speed) -> String {
        let _ = speed;
        "unknown".to_string()
    }

    /// Stable identifier of the embedding model behind `embed` /
    /// `embed_batch`. Persisted alongside cached embeddings (e.g.
    /// `memories.embedding_model`) as a staleness guard: a stored vector is
    /// only reusable when the model that produced it matches the model that
    /// would embed the query — a same-dimension different-model vector would
    /// silently mis-rank.
    ///
    /// Default returns `"unknown"`. Callers MUST treat `"unknown"` as
    /// "cannot verify" — never match a stored embedding against it and never
    /// persist embeddings under it. Override in providers that know their
    /// embed model (`SplitInferenceProvider`, `EmbeddedLlamaCpp`).
    fn embed_model_id(&self) -> String {
        "unknown".to_string()
    }

    /// Where a turn this provider serves actually EXECUTES.
    ///
    /// Not the same question as `resident_slots()`. That one asks what this
    /// process holds; this one asks where the compute happens, and the two
    /// diverge on every forwarding provider. Routing needs the first, privacy
    /// needs the second, and answering both from one signal is how a
    /// `local_only` turn ends up on another machine.
    ///
    /// Default [`ServingLocus::OwnWeights`]: an embedded engine serves from
    /// its own slots, and so does every test stub, so nothing changes for them
    /// by omission. Forwarding providers override it.
    ///
    /// `None` is undeclared: nothing says where this provider's turns run.
    /// Nothing undeclared is local (cec-p1-locus, cec-p1-contract ruling 3):
    /// an HTTP forwarder answers what its configuration declares, and `None`
    /// when nothing does, never [`ServingLocus::OwnWeights`] (a loopback
    /// address is not proof of local: the service there may forward).
    fn serving_locus(&self) -> Option<ServingLocus> {
        Some(ServingLocus::OwnWeights)
    }

    /// The actual context window size the chat slots are currently
    /// configured with, after any llama.cpp-side padding /
    /// `n_ctx_train` capping. This is the value the runtime should
    /// budget prompts against — NOT the configured-but-not-yet-active
    /// value from `SetupConfig`. Returns `None` on providers without
    /// a meaningful slot context (remote API forwards over HTTP and
    /// doesn't own a local ctx).
    ///
    /// Used by the KnowledgeQuery handler's pre-flight retrieval-bundle
    /// truncation: if the assembled prompt would exceed
    /// `effective_context_size() - reserved_output`, drop the
    /// lowest-score chunks before synthesis. Also surfaced in
    /// `ResponseProvenance.context_window` so the desktop chat bubble
    /// can render a "X / N tokens" budget indicator.
    fn effective_context_size(&self) -> Option<u32> {
        None
    }

    /// The gguf-trained context window of the primary slot's model
    /// (the `n_ctx_train` metadata field). This is the ceiling
    /// llama.cpp will cap `effective_context_size()` at — useful for
    /// the Settings UI to show "you can bump configured ctx up to N
    /// without RoPE scaling." Returns `None` on providers that don't
    /// own a local model (remote API).
    fn n_ctx_train_for_primary(&self) -> Option<u32> {
        None
    }

    /// Estimate the token count of `text` for the active chat slot's
    /// tokenizer. Used by the runtime's chat-context-management layer
    /// (compaction trigger, retrieval-bundle budget) to decide when
    /// the prompt is approaching the slot's `effective_context_size`.
    ///
    /// Default implementation uses the project-wide
    /// `~4 chars/token` heuristic — accurate within ±15% on Latin-1
    /// prose for the GGUFs we ship; less accurate on CJK / code /
    /// heavy punctuation. Providers that own a real tokenizer
    /// (`EmbeddedLlamaCpp`) override with the slot's own BPE vocab
    /// for an exact count.
    ///
    /// Sync method. Implementors must not block on a `Mutex` —
    /// the chat-context-management path calls this in hot loops
    /// (per-message during prompt assembly). `EmbeddedLlamaCpp`'s
    /// override reads from the always-resident `Arc<LlamaModel>` on
    /// the fast slot, no lock needed.
    fn count_tokens(&self, text: &str) -> u32 {
        (text.chars().count() / 4) as u32
    }

    /// Return the model ID of a configured Code specialist slot, if the
    /// provider has one separately from its primary slot. Returns `None`
    /// on providers that collapse all chat work into `model_id_for(Slow)`
    /// — that's the pre-PR-E2 behaviour and still correct for remote
    /// providers, stubs, and single-model test harnesses.
    ///
    /// The mesh advertiser (`build_self_manifest`) consults this to emit
    /// a third `ProviderModel` entry with a `CapabilityHint::code` claim
    /// so peer schedulers can route code-hinted requests at this peer
    /// without first having to elicit a swap. Overriding providers
    /// (currently only `EmbeddedLlamaCpp`) return the filename stem of
    /// the configured code GGUF.
    fn code_model_id(&self) -> Option<String> {
        None
    }

    // Campaign cut: `edit_slot_info` (see the record).

    /// Trigger any deferred slot loads so the next `complete()` /
    /// `complete_stream()` call doesn't pay the lazy-load tax.
    /// Specifically, eagerly load the primary chat slot on
    /// providers that lazy-load it (default behaviour for
    /// `EmbeddedLlamaCpp`). Idempotent — calling on an
    /// already-warm provider returns immediately.
    ///
    /// The default impl is a no-op so providers that don't manage
    /// local slots (remote API, mesh peer, deterministic test stub)
    /// satisfy the trait without behaviour changes.
    ///
    /// Wired into the desktop's foreground/focus events so the
    /// primary slot is hot by the time the user hits send. Without
    /// this, every conversation that pauses past
    /// `primary_idle_secs` (default 300s) re-pays the model-load
    /// wait — which on a 35B Q6 is ~10–20s on Metal and an order of
    /// magnitude worse on CPU.
    async fn warmup_primary(&self) -> Result<()> {
        Ok(())
    }

    // Campaign cut: `probe_logprobs` (see the record).

    /// Descriptive metadata (models, relative speed/reasoning, feature support) for display and coarse routing.
    fn capabilities(&self) -> ProviderCapabilities;

    /// Add (or replace) an operator-declared additional chat slot at
    /// runtime. Returns the `model_id` (advertised name) loaded into
    /// the slot — what callers send in `request.model_id` to land
    /// here. Default returns an error: providers that don't manage
    /// local slots (remote API, mesh peer, deterministic test stub)
    /// have nothing to load.
    ///
    /// `EmbeddedLlamaCpp` overrides this to delegate to its concrete
    /// `load_extra` method. The HTTP `/internal/models/load` handler
    /// surfaces the error verbatim when a non-embedded provider is
    /// the active local inference service.
    fn load_extra_slot(
        &self,
        slot_name: String,
        path: std::path::PathBuf,
        context_size: u32,
    ) -> Result<String> {
        let _ = (slot_name, path, context_size);
        Err(crate::error::Error::Inference(
            "this inference provider does not support runtime slot \
             load — only the embedded llama.cpp provider does"
                .to_string(),
        ))
    }

    /// Drop an operator-declared additional chat slot. Returns
    /// `Some(model_id)` when a slot was removed, `None` if the slot
    /// wasn't loaded. Default returns an error for non-embedded
    /// providers — same rationale as `load_extra_slot`.
    fn unload_extra_slot(&self, slot_name: &str) -> Result<Option<String>> {
        let _ = slot_name;
        Err(crate::error::Error::Inference(
            "this inference provider does not support runtime slot \
             unload — only the embedded llama.cpp provider does"
                .to_string(),
        ))
    }

    /// List currently-loaded extras as `(slot_name, model_id)` pairs
    /// in deterministic order. Default empty list — non-embedded
    /// providers have no extras concept.
    fn extras_inventory(&self) -> Vec<(String, String)> {
        Vec::new()
    }

    // Campaign cut: `resident_slots` (see the record).

    // Campaign cut: `decode_evidence` (see the record).

    // Campaign cut: `primary_slot_status` (see the record).

    // Campaign cut: `compute_children` (see the record).

    // Campaign cut: `peer_manifests` (see the record).

    /// Models reachable through a GUEST LINK this node has accepted, with the
    /// lending node's display name.
    ///
    /// Separate from [`Self::peer_manifests`] because a lender is not a peer:
    /// no shared secret, no gossip, no node id, and it was chosen by the
    /// operator rather than scored. Folding it into the peer list would make
    /// `/v1/models`'s `advertised_by` claim a mesh relationship that does not
    /// exist.
    ///
    /// It belongs in the listing for the reason stated above: name resolution
    /// routes these ids, so a listing that omitted them would lie by
    /// omission — the same §10.6 failure, in the other direction.
    ///
    /// Default `None`: only a mesh-aware forwarder can hold a link.
    async fn lender_manifest(&self) -> Option<(String, Vec<String>)> {
        None
    }
}

/// Adapt a typed [`StreamFrame`] stream down to the legacy
/// `Result<String>` surface — the exact inverse of
/// [`InferenceProvider::complete_stream_with_finish`]'s default, and
/// the ONE implementation of that direction (ARCH §10.6, §7.5).
///
/// It lives here rather than at a call site because it had been
/// hand-written three times and the copies had DRIFTED on the question
/// that matters: **which frame carries a mid-stream failure.** There
/// are two terminal error shapes on this surface and a provider emits
/// only one of them —
///
/// - `StreamFrame::Error(msg)` is the WIRE shape. Only the compute
///   child client (`sovereign-compute/src/client.rs`) and the mesh
///   `inference_adapter` produce it.
/// - `Finish { reason: FinishReason::Error(msg), .. }` is the
///   IN-PROCESS shape. `EmbeddedLlamaCpp` and this trait's own default
///   `complete_stream_with_finish` produce only this one, never the
///   other.
///
/// Adapters written against the wire shape alone therefore compile,
/// pass, and silently truncate every embedded-engine stream that fails
/// mid-generation: the terminal frame matches `Finish { .. }`, gets
/// dropped, and the consumer sees a clean end of stream instead of an
/// error. That is what `sovereign-core`'s presenter path did until
/// this function replaced its inline copy. **Handle both, or an error
/// becomes a short answer.**
///
/// Non-error `Finish` frames close the stream and yield nothing —
/// end-of-stream on the legacy surface has no representation other
/// than the stream ending.
pub fn frames_to_text_stream(
    frames: Pin<Box<dyn Stream<Item = StreamFrame> + Send>>,
) -> Pin<Box<dyn Stream<Item = Result<String>> + Send>> {
    use futures::StreamExt;
    Box::pin(frames.filter_map(|frame| async move {
        match frame {
            StreamFrame::Token(text) => Some(Ok(text)),
            StreamFrame::Error(msg) => Some(Err(Error::Inference(msg))),
            StreamFrame::Finish {
                reason: FinishReason::Error(msg),
                ..
            } => Some(Err(Error::Inference(msg))),
            StreamFrame::Finish { .. } => None,
        }
    }))
}
