// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/sovereign-enrichment-build/src/inference_client/mod.rs@4b029d3d0
//! HTTP client glue for talking to the Commonwealth daemon's
//! OpenAI-compatible chat + embeddings endpoints.
//!
//! This is the only place in `enrich_cmd/` that knows about
//! reqwest and the wire shape — every other subcommand just
//! takes the pair of closures (`EmbedFn` + `InferenceFn`)
//! produced by `build_client_pair`.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use corpus_engine::enrichment::pipeline::ChatPrompt;
use corpus_engine::error::{Error, Result};
use corpus_engine::types::{BatchEmbedFn, EmbedFn};
use corpus_engine::InferenceFn;

use oicp_client::StructuredOutputMode;
use sovereign_contracts::egress::{model_client, verify, ConsentGrant, EgressPayload};
use sovereign_contracts::types::{Custody, SearchPrivacy};

mod consent;
mod flood;
pub mod hosted;
mod negotiate;
mod wire;

pub use consent::{export_run_consent, parse_consent_class, run_consent};

// The two `/v1/models` probes are free functions every caller runs BEFORE it
// has a client, so they surface here rather than as methods. They live in the
// corpus-index leaf (`corpus_index::v1_models`, pb-code-clean) so a program
// that does not link this crate reaches the same decider. `wire` holds the
// chat dispatch as a second `impl DaemonInferenceClient` block and exports
// nothing: its methods are `pub(super)`, reachable from this module and no
// further.
pub use corpus_index::v1_models::{probe_daemon, resolve_default_models};

// The three-way probe (order enrich-probe-timeout) stays INSIDE the
// crate: `probe_daemon`'s bool signature is frozen by the ~20
// `sovereign-cli-llm` call sites that reach this module through the
// re-export there, so the slow-vs-down split surfaces only to this
// crate's own callers (extract) — it must not escape the module.
pub(crate) use corpus_index::v1_models::{probe_daemon_status, DaemonProbe, V1_MODELS_TIMEOUT};

/// Default chat request timeout. Phase 1 extract on a 27B-Q6 model
/// emitting up to 16k tokens of structured JSON can run 5–15 minutes
/// on M2 hardware. The previous 180s ceiling silently killed real
/// SEP campaign requests (verified 2026-04-25 — 14kB request took
/// 168s; full sections take far longer). When reqwest's timeout
/// fires the daemon keeps the inference slot, so subsequent
/// requests pile up against a held lock — a cascading failure
/// that looks like the daemon itself is wedged. So this must outlast
/// the daemon's own limit (`SOVEREIGN_INFERENCE_TIMEOUT_SECS`), which
/// frees the slot: a window read reasoning to its 48k budget on a local
/// model runs ~36 min at 30 tok/s, so long runs set 3600s there and
/// this sits 5 min past it (1800s here cut those reads first).
const CHAT_TIMEOUT: Duration = Duration::from_secs(3900);

/// Default embed request timeout. Embeddings are fast; we keep this
/// tight so a hung embed surface doesn't freeze a whole run.
const EMBED_TIMEOUT: Duration = Duration::from_secs(15);

/// [`EMBED_TIMEOUT`], or `SOVEREIGN_EMBED_TIMEOUT_SECS` for an embedding server
/// slower than it assumes: a CPU server beside a GPU-held chat model gave about
/// 190 tokens/s, and a one-case install's first batch timed out on every retry
/// (lean test 2, 2026-11-09).
fn embed_timeout() -> Duration {
    std::env::var("SOVEREIGN_EMBED_TIMEOUT_SECS")
        .ok()
        .and_then(|s| s.parse().ok())
        .map_or(EMBED_TIMEOUT, Duration::from_secs)
}

/// An embedding's values, refusing one that is not a number (fourth batch,
/// 2026-11-07): llama-server writes a NaN as JSON `null`, which had been read
/// as 0.0, so a server gone bad filled a corpus with zero vectors unseen.
fn vector_of(values: &[serde_json::Value], row: usize) -> Result<Vec<f32>> {
    values
        .iter()
        .enumerate()
        .map(|(j, x)| {
            x.as_f64().map(|f| f as f32).ok_or_else(|| {
                Error::Embed(format!(
                    "embedding row {row} value {j} is not a number ({x}); the embedding server \
                     returned no vector for it"
                ))
            })
        })
        .collect()
}

/// A batch request's timeout: [`EMBED_TIMEOUT`] and a second for every 2,000
/// bytes it asks to embed (fourth batch, 2026-11-07). A batch of 64 long
/// texts (llama.cpp symbols of 15,550 tokens) took past the fixed 15 s, and
/// each retry failed the same way; a hung server is still cut off.
fn batch_embed_timeout(texts: &[String]) -> Duration {
    let bytes: usize = texts.iter().map(String::len).sum();
    embed_timeout() + Duration::from_secs((bytes / 2_000) as u64)
}

/// Reusable OpenAI-compatible chat client pointed at one host: this
/// machine's daemon, or a bare llama-server / Ollama / vLLM endpoint. A
/// hosted model is the daemon's business (its `[engine]`), not this client's.
#[derive(Debug, Clone)]
pub struct DaemonInferenceClient {
    client: reqwest::Client,
    /// The embeddings client: the same host policy as `client`, with the
    /// short embed timeout. One client for the whole run, not one per call.
    embed_client: reqwest::Client,
    /// The chat host's `/v1` base.
    chat_base: String,
    /// The chat host is on this machine (`oicp_client::endpoint_is_loopback`).
    /// Anything else is a remote payload, gated by the run's grant.
    on_box: bool,
    chat_model: String,
    embed_model: String,
    /// Per-request output token cap. `None` means "let the daemon
    /// decide" — which on some llama.cpp builds means 256, too small
    /// for thinking models. Callers that load `EnrichConfig` should
    /// thread its `max_output_tokens` through via
    /// `with_max_output_tokens`.
    max_output_tokens: Option<u32>,
    /// Per-phase chat-model overrides. When a `ChatPrompt` arrives
    /// tagged with `phase_id`, the client looks up the phase here and
    /// — if a matching entry exists — sends the request with that
    /// model id instead of `chat_model`. Empty map (the default)
    /// means "always use `chat_model`", preserving the historical
    /// single-model behaviour.
    chat_models_by_phase: BTreeMap<String, String>,
    /// Per-phase output-token cap override. When a `ChatPrompt` arrives
    /// tagged with a `phase_id` present in this map, the client uses
    /// the mapped value as `max_tokens` for that request, instead of
    /// the global `max_output_tokens`. Empty map (the default) means
    /// every phase uses the global cap.
    ///
    /// Used to bound Phase 1b (entity / concept coverage). Those
    /// passes run without a JSON-Schema constraint, so models with
    /// thinking disabled (Qwen3 / Qwen3.5 with `/no_think`) elaborate
    /// freely and routinely consume the entire 2048-token Phase-1
    /// budget per pass — adding ~30s per chapter for limited extra
    /// signal. A 1024 cap halves that without affecting the
    /// schema-bound Phase 1 main.
    max_tokens_by_phase: BTreeMap<String, u32>,
    /// Per-phase request-shape overrides (temperature, thinking).
    /// Mirrors `PhaseOverride` from EnrichConfig; the client applies
    /// matching entries to every outgoing prompt's `phase_id` before
    /// dispatch. Empty map = no per-phase tuning, fall through to
    /// the dispatcher's defaults.
    phase_overrides: BTreeMap<String, super::config::PhaseOverride>,
    /// Phase D2 — token ledger. Atomic counters bumped on every
    /// successful `complete_inner` call. Cloned across `Clone`d
    /// clients (Arc-wrapped), so the extract loop sees a unified
    /// total even when `EmbedFn` / `InferenceFn` closures are
    /// constructed from a clone (`build_client_pair` does this).
    /// Cheap (relaxed atomics; no lock) so the hot path stays hot.
    usage: Arc<TokenUsageLedger>,
    /// How the chat host is asked for schema-shaped output: `json_schema`
    /// until [`Self::discover_capabilities`] reads what the host advertises.
    structured_output_mode: StructuredOutputMode,
    /// The egress boundary (order deep-research-t2a): the custody class of
    /// every payload this client sends. `Personal`: an extraction chunk is
    /// the estate's own content.
    payload_custody: Custody,
    /// The run's consent grant (`--consent`). `None` is default-deny: a
    /// payload bound for another host refuses, naming what was withheld.
    consent: Option<ConsentGrant>,
    /// The key the chat host is sent as its bearer, from the models file's
    /// row for that host ([`hosted`]). `None` sends none, as a server on
    /// this machine needs.
    chat_api_key: Option<String>,
    /// The same three for the embed host, which may be another server: its
    /// key, whether it is on this machine, and what its owner released to it.
    /// Set with the embed URL ([`Self::with_embed_base_url`]).
    embed_api_key: Option<String>,
    embed_on_box: bool,
    embed_consent: Option<ConsentGrant>,
    /// Whether `consent` is a run's grant ([`Self::with_consent`]) and not
    /// the chat host's row, so it also covers an embed URL set after it.
    run_granted: bool,
    /// Where `POST /v1/embeddings` goes, which is `base_url` for every
    /// host that serves both models — a daemon, Ollama, vLLM — and a
    /// DIFFERENT process for `llama-server`, which serves one model per
    /// process (order ei-5b-build-verb). Set from
    /// `EnrichConfig::embed_base`, so a corpus configured with two
    /// endpoints reaches both from every phase rather than sending its
    /// resolution embeddings to the chat process, which answers 200 with
    /// a vector of the wrong width.
    embed_base_url: String,
}

/// Cumulative token usage for a chat client. Atomic counters keep
/// the bump operation cheap on the hot path; the read-side
/// `snapshot` returns a plain struct for serialisation.
#[derive(Debug, Default)]
pub struct TokenUsageLedger {
    pub calls: AtomicU64,
    pub prompt_tokens: AtomicU64,
    pub completion_tokens: AtomicU64,
    pub total_tokens: AtomicU64,
    /// The calls whose response said what it cost ([`oicp_types::CompletionResponse::cost_usd`]),
    /// and their summed cost in millionths of a dollar.
    pub calls_with_cost: AtomicU64,
    pub cost_micro_usd: AtomicU64,
}

impl TokenUsageLedger {
    /// Snapshot the four counters with relaxed loads. Safe to call
    /// from any thread; the snapshot is internally consistent only
    /// at the per-counter level (we don't atomically read the
    /// quartet), but the worst-case skew is one in-flight bump —
    /// negligible for status display.
    pub fn snapshot(&self) -> TokenUsageSnapshot {
        TokenUsageSnapshot {
            calls: self.calls.load(Ordering::Relaxed),
            prompt_tokens: self.prompt_tokens.load(Ordering::Relaxed),
            completion_tokens: self.completion_tokens.load(Ordering::Relaxed),
            total_tokens: self.total_tokens.load(Ordering::Relaxed),
            calls_with_cost: self.calls_with_cost.load(Ordering::Relaxed),
            cost_micro_usd: self.cost_micro_usd.load(Ordering::Relaxed),
        }
    }
}

/// Plain snapshot of the ledger. Returned by [`DaemonInferenceClient::usage_snapshot`]
/// and serialized to `<workspace>/_tokens.json` by the extract loop
/// so `svrn corpus status` / `/internal/atlas/status` can show
/// per-corpus token spend without re-counting from logs.
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize, Default)]
pub struct TokenUsageSnapshot {
    pub calls: u64,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub total_tokens: u64,
    #[serde(default)]
    pub calls_with_cost: u64,
    #[serde(default)]
    pub cost_micro_usd: u64,
}

impl DaemonInferenceClient {
    pub fn new(
        base_url: impl Into<String>,
        chat_model: impl Into<String>,
        embed_model: impl Into<String>,
    ) -> Result<Self> {
        // The ONE egress boundary (order deep-research-t2a): the
        // chat client is built by sovereign-core's egress module (the
        // F26 census counts this file's remaining sites LocalDaemon),
        // with enrich's documented 1800s hang headroom passed in.
        let client = model_client(CHAT_TIMEOUT)?;
        let embed_client = model_client(embed_timeout())?;
        let base_url_str = base_url.into();
        let chat_base = v1_base(&base_url_str);
        // What the models file says of this host: its key, and the custody
        // released to it. One host serves chat and embeddings until
        // `with_embed_base_url` says otherwise, so the embed side starts as
        // the chat side.
        let row = hosted::lookup(&chat_base).unwrap_or_default();
        let on_box = oicp_client::endpoint_is_loopback(&chat_base);
        let consent = row.consent.map(hosted::grant);
        Ok(Self {
            client,
            embed_client,
            on_box,
            chat_api_key: row.api_key.clone(),
            embed_api_key: row.api_key,
            embed_on_box: on_box,
            embed_consent: consent.clone(),
            run_granted: false,
            chat_base,
            chat_model: chat_model.into(),
            embed_model: embed_model.into(),
            max_output_tokens: None,
            chat_models_by_phase: BTreeMap::new(),
            max_tokens_by_phase: BTreeMap::new(),
            phase_overrides: BTreeMap::new(),
            usage: Arc::new(TokenUsageLedger::default()),
            structured_output_mode: StructuredOutputMode::default(),
            payload_custody: Custody::Personal,
            consent,
            // One host until told otherwise. `with_embed_base_url` is how a
            // caller says the embeddings live somewhere else.
            embed_base_url: base_url_str,
        })
    }

    /// Point `POST /v1/embeddings` at a different host from the chat one.
    ///
    /// The case this exists for is `llama-server`, which loads one model per
    /// process: chat on :8090 and embeddings on :8089 are two servers, not
    /// two routes. Callers that hold one URL for both never call this.
    pub fn with_embed_base_url(mut self, base: impl Into<String>) -> Self {
        self.embed_base_url = base.into();
        // The embed host's own row: a key written beside one server is never
        // sent to another.
        let row = hosted::lookup(&self.embed_base_url).unwrap_or_default();
        self.embed_api_key = row.api_key;
        self.embed_on_box = oicp_client::endpoint_is_loopback(&self.embed_base_url);
        // A run's grant (`--consent`) already given covers the embed host
        // too; with none, the row's own consent stands.
        self.embed_consent = if self.run_granted {
            self.consent.clone()
        } else {
            row.consent.map(hosted::grant)
        };
        self
    }

    /// `request` with the embed host's key as its bearer, when the models
    /// file wrote one beside that host.
    fn keyed(&self, request: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        match &self.embed_api_key {
            Some(key) => request.bearer_auth(key),
            None => request,
        }
    }

    /// Install the run-scoped consent grant consulted at the egress
    /// boundary when a host is off this machine: the chat host, and the
    /// embed host with it, since one run releases one corpus's text.
    /// `None` leaves what the models file released to each host
    /// ([`hosted`]), which with no row is default-deny.
    pub fn with_consent(mut self, consent: Option<ConsentGrant>) -> Self {
        if let Some(grant) = consent {
            self.embed_consent = Some(grant.clone());
            self.consent = Some(grant);
            self.run_granted = true;
        }
        self
    }

    /// The release gate for text bound for the embed host, the same one a
    /// chat payload passes ([`Self::complete_inner`]). Until 2026-12-20 an
    /// embed call passed no gate: every chunk's text went to whatever host
    /// `embed_base_url` named, on or off this machine.
    fn embed_gate(&self, detail: &str) -> Result<()> {
        let privacy = if self.embed_on_box {
            SearchPrivacy::Local
        } else {
            SearchPrivacy::External {
                provider: "openai-compatible",
            }
        };
        verify(
            &EgressPayload {
                privacy,
                custody: self.payload_custody,
                what: "chunk",
                target: &self.embed_base_url,
                detail,
                user_formed: false,
            },
            self.embed_consent.as_ref(),
        )
        .map_err(|r| Error::Safety(format!("{r}. {}", release_hint(&self.embed_base_url))))
    }

    /// Install per-phase request-shape overrides — temperature,
    /// max_tokens, thinking budget. Each entry, keyed by phase id,
    /// is applied to outgoing prompts whose `phase_id` matches
    /// before the request is dispatched. Empty map is a no-op.
    pub fn with_phase_overrides(
        mut self,
        overrides: BTreeMap<String, super::config::PhaseOverride>,
    ) -> Self {
        self.phase_overrides = overrides;
        self
    }

    /// Shared handle to the underlying token-usage ledger. Survives
    /// `into_closures*` (the closures Arc-wrap the client and bump
    /// the same ledger), so the extract loop holds this handle
    /// before consuming the client and reads cumulative spend via
    /// `ledger.snapshot()`.
    pub fn usage_ledger(&self) -> Arc<TokenUsageLedger> {
        Arc::clone(&self.usage)
    }

    /// Set the per-request output cap. Applies to future `complete`
    /// calls; embed calls are unaffected.
    pub fn with_max_output_tokens(mut self, tokens: u32) -> Self {
        self.max_output_tokens = Some(tokens);
        self
    }

    /// Install per-phase chat-model overrides. Each `(phase_id,
    /// model_id)` entry in the map takes precedence over the
    /// client's default `chat_model` when a `ChatPrompt` arrives
    /// tagged with that `phase_id`. Phases not in the map (or
    /// untagged prompts) keep the default. An empty map is a no-op.
    ///
    /// Recommended wiring: load `EnrichConfig`, then call
    /// `client.with_chat_models_by_phase(cfg.chat_models_by_phase_snapshot())`
    /// before handing the client off to `into_closures*`.
    pub fn with_chat_models_by_phase(mut self, overrides: BTreeMap<String, String>) -> Self {
        self.chat_models_by_phase = overrides;
        self
    }

    /// Install per-phase max_tokens caps. Phases not in the map fall
    /// through to the client-level `max_output_tokens`. Empty map is
    /// a no-op.
    pub fn with_max_tokens_by_phase(mut self, overrides: BTreeMap<String, u32>) -> Self {
        self.max_tokens_by_phase = overrides;
        self
    }

    /// Resolve the max_tokens cap to apply to a prompt tagged with
    /// `phase_id`. Per-phase override wins over the client-level cap.
    /// Returns `None` when neither is set, meaning "let the daemon
    /// decide".
    fn resolve_max_tokens_for_phase(&self, phase_id: Option<&str>) -> Option<u32> {
        if let Some(id) = phase_id {
            if let Some(n) = self.max_tokens_by_phase.get(id) {
                return Some(*n);
            }
        }
        self.max_output_tokens
    }

    /// Resolve which chat-model id this client will use for a prompt
    /// tagged with `phase_id`. Returns the override if present;
    /// otherwise the default `chat_model`.
    fn resolve_model_for_phase(&self, phase_id: Option<&str>) -> &str {
        model_for_phase(&self.chat_model, &self.chat_models_by_phase, phase_id)
    }

    /// Build a client from `EnrichConfig`, threading both the
    /// operator's `max_output_tokens` cap and per-phase chat-model
    /// overrides onto the result. Recommended construction path for
    /// every enrich subcommand — keeps all the per-corpus config
    /// surfaces (timeout, output cap, phase-routing) consistent.
    pub fn from_enrich_config(cfg: &super::config::EnrichConfig) -> Result<Self> {
        let mut max_tokens_by_phase: BTreeMap<String, u32> = BTreeMap::new();
        if let Some(cap) = cfg.phase1b_max_output_tokens {
            // Both Phase 1b coverage variants (entity + concept) share
            // the same shape — schema-free, output-bloated under
            // thinking-disabled models. Apply the cap to both.
            max_tokens_by_phase.insert("phase1b_entity".to_string(), cap);
            max_tokens_by_phase.insert("phase1b_concept".to_string(), cap);
        }
        Ok(Self::new(
            cfg.base_url.clone(),
            cfg.chat_model.clone(),
            cfg.embed_model.clone(),
        )?
        .with_embed_base_url(cfg.embed_base())
        .with_max_output_tokens(cfg.max_output_tokens)
        .with_chat_models_by_phase(cfg.chat_models_by_phase_snapshot())
        .with_max_tokens_by_phase(max_tokens_by_phase)
        .with_phase_overrides(cfg.phase_overrides_snapshot())
        .with_consent(run_consent(&cfg.corpus_id)))
    }

    /// Refine the structured-output mode against the chat host's live OICP
    /// capability manifest before dispatching any request
    /// (`negotiate::discover_structured_output`). Best-effort: an
    /// unreachable or non-OICP host keeps `json_schema`. Callers on the
    /// enrich full-run path chain this after [`Self::from_enrich_config`].
    /// Skipping it is safe — the default is correct for a Sovereign daemon.
    pub async fn discover_capabilities(mut self) -> Self {
        self.structured_output_mode =
            negotiate::discover_structured_output(&self.chat_base, self.structured_output_mode)
                .await;
        self
    }

    /// Call `/v1/chat/completions` with a single system + user
    /// message. Output-token cap precedence:
    ///   1. `prompt.max_output_tokens` (composer-attached, opts the
    ///      request into OICP-routed FastShort/FastLong selection)
    ///   2. per-phase config (`with_max_tokens_by_phase`)
    ///   3. client default (`with_max_output_tokens`)
    pub async fn complete(&self, prompt: &ChatPrompt) -> Result<String> {
        // Apply per-phase request-shape overrides (temperature /
        // thinking) onto a working copy of the prompt. Composer-
        // attached values on `prompt` win; blank fields inherit from
        // the atlas config's `phase_overrides` map. The dispatcher
        // then layers provider defaults beneath that. The cap is read
        // after, as an added thinking budget raises the composer's.
        let prompt_owned = self.apply_phase_overrides(prompt);
        let cap = prompt_owned
            .max_output_tokens
            .or_else(|| self.resolve_max_tokens_for_phase(prompt.phase_id.as_deref()));
        self.complete_inner(&prompt_owned, cap).await
    }

    /// Layer the atlas-config per-phase overrides onto a prompt
    /// without mutating composer-set fields. Composer wins;
    /// otherwise inherit from `phase_overrides[phase_id]`. Returns a
    /// cloned `ChatPrompt` ready to dispatch.
    fn apply_phase_overrides(&self, prompt: &ChatPrompt) -> ChatPrompt {
        let phase = match prompt.phase_id.as_deref() {
            Some(p) => p,
            None => return prompt.clone(),
        };
        let Some(ov) = self.phase_overrides.get(phase) else {
            return prompt.clone();
        };
        let mut out = prompt.clone();
        if out.temperature.is_none() {
            out.temperature = ov.temperature;
        }
        // A corpus's explicit thinking budget beats the composer's, the one
        // exception to "composer wins": the window reader sets 22,000 for every
        // model, and on a 13 tok/s local model a window spent ~19,000 tokens
        // thinking, about 25 minutes (lean test 2, 2026-11-09).
        if let Some(think) = ov.thinking_tokens {
            // A composer that planned no thinking sized its limit for the answer
            // alone, and the host counts thinking inside it: RESOLVE's case
            // cards (256 + 16 a card) left a 72-card answer 384 tokens under a
            // 1,024 budget and was cut mid-list, and the retry spent all of it
            // thinking (lean test 2 court-a, 2026-11-09). The budget rides on top.
            if prompt.thinking_tokens.is_none() {
                if let Some(answer) = out.max_output_tokens {
                    out.max_output_tokens = Some(answer.saturating_add(think));
                }
            }
            out.thinking_tokens = Some(think);
        }
        // Note: max_tokens override is already handled by the
        // existing `max_tokens_by_phase` path (we leave that as the
        // single source of truth for output-token caps to avoid a
        // second knob with the same effect).
        out
    }

    /// Call `/v1/chat/completions` with a per-call output-token
    /// override. Used by the runner when a retry mode (e.g.
    /// `RetryMode::Terse`) asks for a larger budget on a specific
    /// chapter without mutating the shared client-level cap.
    pub async fn complete_with_tokens(
        &self,
        prompt: &ChatPrompt,
        max_tokens: u32,
    ) -> Result<String> {
        let prompt_owned = self.apply_phase_overrides(prompt);
        self.complete_inner(&prompt_owned, Some(max_tokens)).await
    }

    /// Shared inner path — `complete` and `complete_with_tokens`
    /// differ only in which token cap they pass in. `None` means
    /// "let the daemon decide" (useful for tests and environments
    /// where no cap has been explicitly configured).
    async fn complete_inner(&self, prompt: &ChatPrompt, max_tokens: Option<u32>) -> Result<String> {
        // The model id goes to the host verbatim: which backend serves it is
        // the host's business, and an id may carry a colon (`qwen3:8b`).
        let model = self.resolve_model_for_phase(prompt.phase_id.as_deref());
        // The egress boundary (order deep-research-t2a, R-5): every dispatch
        // passes the ONE release gate before any request is built. A host on
        // this machine is Local; any other is External, and a personal chunk
        // refuses there without the run's grant.
        let privacy = if self.on_box {
            SearchPrivacy::Local
        } else {
            SearchPrivacy::External {
                provider: "openai-compatible",
            }
        };
        verify(
            &EgressPayload {
                privacy,
                custody: self.payload_custody,
                what: "chunk",
                target: &self.chat_base,
                detail: &prompt.user,
                user_formed: false,
            },
            self.consent.as_ref(),
        )
        .map_err(|r| Error::Safety(format!("{r}. {}", release_hint(&self.chat_base))))?;
        self.complete_openai_compatible(model, prompt, max_tokens)
            .await
    }

    /// Call `/v1/embeddings` for a single text. Uses a shorter timeout
    /// than chat since embeds are fast.
    ///
    /// **Per-call timing logged at info** under the
    /// `inference_client: /v1/embeddings ok` event — same shape as the
    /// chat-call telemetry at the top of this module, so a single log
    /// parser (e.g. `scripts/profile-enrich.py`) can aggregate both
    /// surfaces uniformly. Added 2026-05-17 during the SEP-pipeline
    /// profiling pass; the absence of this log line was concealing
    /// how much wall time the per-item embed pattern was costing.
    pub async fn embed_one(&self, text: &str) -> Result<Vec<f32>> {
        let started = std::time::Instant::now();
        let text_len_chars = text.chars().count();
        self.embed_gate(text)?;
        let url = format!("{}/v1/embeddings", self.embed_base_url);
        let body = serde_json::json!({
            "model": self.embed_model,
            "input": text,
        });
        // The embed route sheds under load like the chat route does, and a
        // backfill drops an atom's vector when it treats that as an error.
        let (status, payload) = wire::send_honouring_shed(
            &self.keyed(self.embed_client.post(&url)).json(&body),
            "daemon embed",
            "embed",
        )
        .await?;
        if !status.is_success() {
            let hint = if status.as_u16() == 404 {
                " (the daemon does not expose an embeddings route — upgrade the daemon \
                 binary or verify it was built with sovereign-mesh's HTTP surface)"
            } else {
                ""
            };
            return Err(Error::Embed(format!(
                "daemon embed error {status} at {url}: {}{}",
                if payload.is_empty() {
                    "<empty body>"
                } else {
                    payload.as_str()
                },
                hint
            )));
        }
        let v: serde_json::Value = serde_json::from_str(&payload)
            .map_err(|e| Error::Embed(format!("non-JSON embed response: {e}")))?;
        let arr = v
            .pointer("/data/0/embedding")
            .and_then(|x| x.as_array())
            .ok_or_else(|| {
                Error::Embed(format!(
                    "embed response missing data[0].embedding: {payload}"
                ))
            })?;
        let out = vector_of(arr, 0)?;
        let elapsed_ms = started.elapsed().as_millis() as u64;
        tracing::info!(
            model = %self.embed_model,
            elapsed_ms,
            text_len_chars,
            embed_dim = out.len(),
            "inference_client: /v1/embeddings ok"
        );
        Ok(out)
    }

    /// Call `/v1/embeddings` for many texts, one request per
    /// [`oicp_client::RemoteApiProvider::EMBED_BATCH_INPUTS`] (the daemon's
    /// array `input` form). Rows are sorted by their `index` and the count is
    /// checked, so a partial or reordered answer is an error, never a silent
    /// misalignment.
    pub async fn embed_batch(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        let mut out = Vec::with_capacity(texts.len());
        for chunk in texts.chunks(oicp_client::RemoteApiProvider::EMBED_BATCH_INPUTS) {
            out.extend(self.embed_batch_one_request(chunk).await?);
        }
        Ok(out)
    }

    async fn embed_batch_one_request(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        let started = std::time::Instant::now();
        self.embed_gate(texts.first().map_or("", String::as_str))?;
        let url = format!("{}/v1/embeddings", self.embed_base_url);
        let body = serde_json::json!({
            "model": self.embed_model,
            "input": texts,
        });
        let (status, payload) = wire::send_honouring_shed(
            &self
                .keyed(self.embed_client.post(&url))
                .json(&body)
                .timeout(batch_embed_timeout(texts)),
            "daemon embed batch",
            "embed",
        )
        .await?;
        if !status.is_success() {
            return Err(Error::Embed(format!(
                "daemon embed batch error {status} at {url}: {payload}"
            )));
        }
        let v: serde_json::Value = serde_json::from_str(&payload)
            .map_err(|e| Error::Embed(format!("non-JSON embed batch response: {e}")))?;
        let data = v
            .get("data")
            .and_then(|d| d.as_array())
            .ok_or_else(|| Error::Embed(format!("embed batch response missing data: {payload}")))?;
        if data.len() != texts.len() {
            return Err(Error::Embed(format!(
                "embed batch returned {} rows for {} texts",
                data.len(),
                texts.len()
            )));
        }
        let mut rows: Vec<(usize, Vec<f32>)> = Vec::with_capacity(data.len());
        for (i, item) in data.iter().enumerate() {
            let index = item
                .get("index")
                .and_then(|x| x.as_u64())
                .map_or(i, |x| x as usize);
            let arr = item
                .get("embedding")
                .and_then(|x| x.as_array())
                .ok_or_else(|| Error::Embed(format!("embed batch row {i} missing embedding")))?;
            let vector = vector_of(arr, i)?;
            rows.push((index, vector));
        }
        rows.sort_by_key(|(index, _)| *index);
        let elapsed_ms = started.elapsed().as_millis() as u64;
        tracing::info!(
            model = %self.embed_model,
            elapsed_ms,
            texts = texts.len(),
            embed_dim = rows.first().map_or(0, |(_, vector)| vector.len()),
            "inference_client: /v1/embeddings batch ok"
        );
        Ok(rows.into_iter().map(|(_, vector)| vector).collect())
    }

    /// [`Self::into_closures`] with the Asker in front (campaign ontology-layer
    /// C5): every answer recorded in `enrichment_dir`'s answer store under
    /// `daemon`, or answered from a store with this client never called under
    /// `replay` and `gold`. The ontology layer's verbs (extract, resolve, delta)
    /// build their ports here and nowhere else.
    pub async fn into_asked_closures(
        self,
        asker: corpus_engine::enrichment::asker::Asker,
        enrichment_dir: &std::path::Path,
    ) -> std::result::Result<(EmbedFn, InferenceFn), String> {
        // The model each question's alias is bound to on the daemon, stamped on
        // its answer: stamped with the alias, a recorded run reused answers of
        // whatever model served it before (note 10d774a9).
        let bound = if asker.needs_daemon() {
            corpus_index::v1_models::alias_bindings(&self.chat_base)
                .await
                .map_err(|e| {
                    format!(
                        "the {} asker stamps answers with the model each alias is bound to, \
                         and {e}",
                        asker.label()
                    )
                })?
        } else {
            Default::default()
        };
        // A name the daemon binds to nothing is stamped as asked: right for a
        // model id, the old defect for an alias the daemon does not advertise,
        // so the names in that case are said once here.
        let unbound: Vec<&str> = std::iter::once(self.chat_model.as_str())
            .chain(self.chat_models_by_phase.values().map(String::as_str))
            .chain(std::iter::once(self.embed_model.as_str()))
            .filter(|m| !m.is_empty() && !bound.contains_key(*m))
            .collect();
        tracing::info!(
            asker = asker.label(),
            ?bound,
            ?unbound,
            "asker: answers stamped with the models the aliases are bound to; unbound names stamped as asked"
        );
        let by: corpus_engine::enrichment::asker::AnsweredBy = {
            let (chat_model, by_phase) =
                (self.chat_model.clone(), self.chat_models_by_phase.clone());
            let embed_model = self.embed_model.clone();
            Arc::new(move |port: &str, phase: Option<&str>| {
                let asked = match port {
                    "embed" => embed_model.as_str(),
                    _ => model_for_phase(&chat_model, &by_phase, phase),
                };
                bound
                    .get(asked)
                    .cloned()
                    .unwrap_or_else(|| asked.to_string())
            })
        };
        // The server behind each port, asked once a run and stamped on each new
        // answer beside its model: a read whose geometry no record carried
        // could not be told from one whose reader changed (court-fresh,
        // 2026-11-19). A daemon that does not describe itself is stamped with
        // the reason, never left blank.
        let served: corpus_engine::enrichment::asker::ServedBy = if asker.needs_daemon() {
            let describe = |base: String| async move {
                corpus_index::v1_models::server_description(&base)
                    .await
                    .unwrap_or_else(|why| format!("undescribed: {why}"))
            };
            let chat_server = describe(self.chat_base.clone()).await;
            let embed_server = if v1_base(&self.embed_base_url) == self.chat_base {
                chat_server.clone()
            } else {
                describe(v1_base(&self.embed_base_url)).await
            };
            tracing::info!(
                asker = asker.label(),
                chat = %chat_server,
                embed = %embed_server,
                "asker: answers stamped with the server that gave them"
            );
            Arc::new(move |port: &str| {
                Some(match port {
                    "embed" => embed_server.clone(),
                    _ => chat_server.clone(),
                })
            })
        } else {
            Arc::new(|_| None)
        };
        let (embed, chat) = self.into_closures();
        corpus_engine::enrichment::asker::answering(asker, enrichment_dir, by, served, embed, chat)
            .map_err(|e| format!("the {} asker: {e}", asker.label()))
    }

    /// The build steps' ports: through the answer store under `asker` when the
    /// build was given one (`ceek-enrich build --asker`), else this client's
    /// plain closures, unrecorded, as every build step had before the flag.
    pub async fn into_build_closures(
        self,
        asker: Option<corpus_engine::enrichment::asker::Asker>,
        corpus_id: &str,
    ) -> std::result::Result<(EmbedFn, InferenceFn), String> {
        match asker {
            Some(asker) => {
                self.into_asked_closures(asker, &crate::paths::enrichment_root(corpus_id))
                    .await
            }
            None => Ok(self.into_closures()),
        }
    }

    /// Wrap this client as the `(EmbedFn, InferenceFn)` pair that
    /// `PhaseRunner::new` expects. The one chat closure carries the
    /// per-call `max_tokens` override in its second argument — `Some(n)`
    /// routes through `complete_with_tokens`, `None` through `complete`
    /// — so the runner's retry paths call the same closure the default
    /// path does (the `into_closures_with_tokens` triple collapsed onto
    /// this pair 2026-09-17, ARCH 8).
    pub fn into_closures(self) -> (EmbedFn, InferenceFn) {
        let (embed, _batch, chat) = self.into_closures_with_batch();
        (embed, chat)
    }

    /// [`Self::into_closures`] plus the batch embedder, for a caller that can
    /// send the array `input` form (the engine's `with_batch_embed_fn`).
    pub fn into_closures_with_batch(self) -> (EmbedFn, BatchEmbedFn, InferenceFn) {
        let arc = Arc::new(self);
        let embed_arc = arc.clone();
        let embed: EmbedFn = Arc::new(move |text: &str| {
            let this = embed_arc.clone();
            let text = text.to_string();
            Box::pin(async move { this.embed_one(&text).await })
        });
        let batch_arc = arc.clone();
        let batch: BatchEmbedFn = Arc::new(move |texts: &[String]| {
            let this = batch_arc.clone();
            let texts = texts.to_vec();
            Box::pin(async move { this.embed_batch(&texts).await })
        });
        let chat_arc = arc;
        let chat: InferenceFn = Arc::new(move |prompt: &ChatPrompt, max_tokens: Option<u32>| {
            let this = chat_arc.clone();
            let prompt = prompt.clone();
            Box::pin(async move {
                match max_tokens {
                    Some(tokens) => this.complete_with_tokens(&prompt, tokens).await,
                    None => this.complete(&prompt).await,
                }
            })
        });
        (embed, batch, chat)
    }
}

/// The host's `/v1` base. Atlas configs carry the bare host
/// (`http://localhost:9741`), so `/v1` is appended unless the base already
/// names a `/vN` segment.
/// What to do about a refused release, for the refusal's own line: the
/// models file's `consent` for the server, or the run's grant.
fn release_hint(target: &str) -> String {
    format!(
        "To release this corpus's text to {target}, write `consent = \"personal\"` (or peer, \
         or public-web) under that server's section of the models file, or pass --consent \
         <class> or set SVRNMESH_EGRESS_CONSENT"
    )
}

fn v1_base(raw: &str) -> String {
    if raw.contains("/v1") || raw.contains("/v2") || raw.contains("/v3") {
        raw.to_string()
    } else {
        format!("{}/v1", raw.trim_end_matches('/'))
    }
}

/// The chat model a prompt tagged with `phase_id` is routed to: its phase's
/// override, else `default`. The one rule for the client's requests and the
/// Asker's stamps.
fn model_for_phase<'a>(
    default: &'a str,
    by_phase: &'a BTreeMap<String, String>,
    phase_id: Option<&str>,
) -> &'a str {
    phase_id
        .and_then(|id| by_phase.get(id))
        .map_or(default, String::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A server that answers one request with `body` and hands back the
    /// request's head, lower-cased, so a test can read the headers it was
    /// sent.
    async fn one_request(body: &'static str) -> (String, tokio::sync::oneshot::Receiver<String>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 1 << 16];
            let n = sock.read(&mut buf).await.unwrap();
            let text = String::from_utf8_lossy(&buf[..n]).to_string();
            let head = text.split("\r\n\r\n").next().unwrap_or("").to_lowercase();
            let reply = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\nconnection: close\r\ncontent-length: {}\r\n\r\n{body}",
                body.len()
            );
            sock.write_all(reply.as_bytes()).await.unwrap();
            let _ = tx.send(head);
        });
        (format!("http://{addr}"), rx)
    }

    const ONE_VECTOR: &str = r#"{"data":[{"index":0,"embedding":[0.5,0.5]}]}"#;
    const ONE_ANSWER: &str = r#"{"choices":[{"index":0,"message":{"role":"assistant","content":"ok"},"finish_reason":"stop"}]}"#;

    /// The models file's key for a server is that server's bearer, on its
    /// embed route and its chat route, and a server with no row is sent none.
    #[tokio::test]
    async fn a_key_goes_to_the_server_it_was_written_beside_and_to_no_other() {
        let row = || hosted::Hosted {
            api_key: Some("key-for-one".into()),
            consent: None,
        };
        let (keyed, head) = one_request(ONE_VECTOR).await;
        hosted::register(&keyed, row());
        let client = DaemonInferenceClient::new(&keyed, "chat", "embed").unwrap();
        client.embed_one("a").await.expect("the stub's vector");
        let head = head.await.unwrap();
        assert!(
            head.contains("authorization: bearer key-for-one"),
            "the embed request carried no key: {head}"
        );

        let (keyed, head) = one_request(ONE_ANSWER).await;
        hosted::register(&keyed, row());
        let client = DaemonInferenceClient::new(&keyed, "chat", "embed").unwrap();
        // What the stub's answer parses to is not this test's question.
        let _ = client
            .complete_inner(&ChatPrompt::new("s", "u"), None)
            .await;
        let head = head.await.unwrap();
        assert!(
            head.contains("authorization: bearer key-for-one"),
            "the chat request carried no key: {head}"
        );

        // A second server, with no row: an embed URL set after the client
        // was built for the keyed one takes that server's row, which is none.
        let (bare, head) = one_request(ONE_VECTOR).await;
        let client = DaemonInferenceClient::new(&keyed, "chat", "embed")
            .unwrap()
            .with_embed_base_url(&bare);
        client.embed_one("a").await.expect("the stub's vector");
        let head = head.await.unwrap();
        assert!(
            !head.contains("authorization"),
            "a key reached a server it was not written beside: {head}"
        );
    }

    /// Text for a server off this machine waits on consent, on the embed
    /// route as on the chat route: refused before any request with none,
    /// sent once the models file's row or the run's grant releases it. The
    /// host is `.invalid`, so a request that is sent fails at the lookup,
    /// which is a different error from the gate's.
    #[tokio::test]
    async fn text_for_a_server_off_this_machine_waits_on_consent() {
        let refused = |e: &Error| matches!(e, Error::Safety(_));

        let base = "http://no-row.ceek-gate.invalid";
        let client = DaemonInferenceClient::new(base, "chat", "embed").unwrap();
        let err = client.embed_one("a").await.expect_err("no consent");
        assert!(refused(&err), "an embed left with no consent: {err}");
        assert!(err.to_string().contains("consent = \"personal\""), "{err}");
        let err = client
            .embed_batch(&["a".into()])
            .await
            .expect_err("no consent");
        assert!(refused(&err), "a batch embed left with no consent: {err}");
        let err = client
            .complete_inner(&ChatPrompt::new("s", "u"), None)
            .await
            .expect_err("no consent");
        assert!(refused(&err), "a chat left with no consent: {err}");

        // The run's grant covers both routes, and an embed URL set after it.
        let granted = client
            .with_consent(Some(hosted::grant(Custody::Personal)))
            .with_embed_base_url("http://other.ceek-gate.invalid");
        let err = granted.embed_one("a").await.expect_err("no such host");
        assert!(
            !refused(&err),
            "the run's grant did not release an embed: {err}"
        );

        // The models file's row releases its own server.
        let base = "http://row.ceek-gate.invalid";
        hosted::register(
            base,
            hosted::Hosted {
                api_key: None,
                consent: Some(Custody::Personal),
            },
        );
        let client = DaemonInferenceClient::new(base, "chat", "embed").unwrap();
        let err = client.embed_one("a").await.expect_err("no such host");
        assert!(
            !refused(&err),
            "the row's consent did not release an embed: {err}"
        );
        let err = client
            .complete_inner(&ChatPrompt::new("s", "u"), None)
            .await
            .expect_err("no such host");
        assert!(
            !refused(&err),
            "the row's consent did not release a chat: {err}"
        );
        // And only its own: the same client's embeds, moved to a server
        // with no row, are refused again.
        let moved = client.with_embed_base_url("http://elsewhere.ceek-gate.invalid");
        let err = moved.embed_one("a").await.expect_err("no consent");
        assert!(
            refused(&err),
            "one server's consent released another: {err}"
        );
    }

    /// A corpus's thinking budget rides on top of an answer limit the composer
    /// sized with no thinking in mind, and replaces a composer's own budget
    /// without touching a limit sized for it (lean test 2 court-a, 2026-11-09).
    #[test]
    fn an_added_thinking_budget_rides_on_top_of_an_answer_limit() {
        let overrides = [("resolve_cards", 1024), ("document_window", 2048)]
            .into_iter()
            .map(|(phase, t)| {
                let ov = super::super::config::PhaseOverride {
                    temperature: None,
                    max_tokens: None,
                    thinking_tokens: Some(t),
                };
                (phase.to_string(), ov)
            })
            .collect();
        let client = DaemonInferenceClient::new("http://127.0.0.1:9", "chat", "embed")
            .unwrap()
            .with_phase_overrides(overrides);

        let cards = ChatPrompt::new("s", "u")
            .with_phase_id("resolve_cards")
            .with_max_output_tokens(1408);
        let out = client.apply_phase_overrides(&cards);
        assert_eq!(out.thinking_tokens, Some(1024));
        assert_eq!(out.max_output_tokens, Some(1408 + 1024));

        let mut window = ChatPrompt::new("s", "u")
            .with_phase_id("document_window")
            .with_max_output_tokens(64_000);
        window.thinking_tokens = Some(22_000);
        let out = client.apply_phase_overrides(&window);
        assert_eq!(out.thinking_tokens, Some(2048));
        assert_eq!(out.max_output_tokens, Some(64_000));
    }

    /// A server that answers a vector of nulls (llama-server's NaN, as JSON
    /// writes it) is refused, not stored as zeros (fourth batch, 2026-11-07:
    /// a llama-server on 2026-11-08 answered every text so for an hour, and
    /// the vectors landed as zeros until the index's k-means found none).
    #[tokio::test]
    async fn a_vector_of_nulls_is_refused_not_read_as_zeros() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            for body in [
                r#"{"data":[{"index":0,"embedding":[null,null]},{"index":1,"embedding":[0.5,0.5]}]}"#,
                r#"{"data":[{"index":0,"embedding":[0.5,null]}]}"#,
            ] {
                let (mut sock, _) = listener.accept().await.unwrap();
                let mut buf = vec![0u8; 1 << 16];
                let _ = sock.read(&mut buf).await.unwrap();
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                let reply = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\nconnection: close\r\ncontent-length: {}\r\n\r\n{body}",
                    body.len()
                );
                sock.write_all(reply.as_bytes()).await.unwrap();
            }
        });
        let client = DaemonInferenceClient::new(format!("http://{addr}"), "chat", "embed").unwrap();
        let err = client
            .embed_batch_one_request(&["a".into(), "b".into()])
            .await
            .expect_err("a null is not a number");
        assert!(err.to_string().contains("not a number"), "{err}");
        let err = client
            .embed_one("c")
            .await
            .expect_err("a null is not a number");
        assert!(err.to_string().contains("not a number"), "{err}");
    }

    /// A batch of long texts takes longer than one short text (fourth batch,
    /// 2026-11-07): llama.cpp's 15,550-token symbols, 64 to a request, took
    /// past the fixed 15 s and every retry failed the same way. A batch's
    /// timeout grows with its bytes; this server answers a 40 KB batch after
    /// 17 s.
    #[tokio::test]
    async fn a_batch_of_long_texts_may_take_longer_than_one_short_text() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 1 << 20];
            let mut got = Vec::new();
            loop {
                let n = sock.read(&mut buf).await.unwrap();
                got.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&got);
                if let Some(head_end) = text.find("\r\n\r\n") {
                    let len: usize = text[..head_end]
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length: ")
                                .map(|v| v.trim().parse().unwrap())
                        })
                        .unwrap_or(0);
                    if got.len() >= head_end + 4 + len {
                        break;
                    }
                }
            }
            tokio::time::sleep(std::time::Duration::from_secs(17)).await;
            let body = r#"{"data":[{"index":0,"embedding":[0.5,0.5]},{"index":1,"embedding":[0.25,0.75]}]}"#;
            let reply = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
                body.len()
            );
            sock.write_all(reply.as_bytes()).await.unwrap();
        });
        let client = DaemonInferenceClient::new(format!("http://{addr}"), "chat", "embed").unwrap();
        let texts = vec!["x".repeat(20_000), "y".repeat(20_000)];
        let got = client
            .embed_batch_one_request(&texts)
            .await
            .expect("answered after 17 s");
        assert_eq!(got, vec![vec![0.5, 0.5], vec![0.25, 0.75]]);
    }

    /// Atlas configs carry the bare host; the chat route must land on `/v1`
    /// once, not twice.
    #[test]
    fn the_chat_base_gets_v1_once() {
        assert_eq!(v1_base("http://localhost:9741"), "http://localhost:9741/v1");
        assert_eq!(
            v1_base("http://localhost:9741/"),
            "http://localhost:9741/v1"
        );
        assert_eq!(
            v1_base("http://localhost:9741/v1"),
            "http://localhost:9741/v1"
        );
    }

    // These exercise the client's own phase->model resolution, which is
    // private to this module. They arrived in `discovery.rs` with the split
    // and came back: a test belongs with the thing it tests, and widening
    // `resolve_model_for_phase` to satisfy a misplaced test would have put a
    // private detail on the module's surface.
    #[test]
    fn resolve_model_for_phase_falls_back_to_default_without_overrides() {
        let c = DaemonInferenceClient::new("http://localhost:9741", "qwopus-27b", "embed").unwrap();
        assert_eq!(c.resolve_model_for_phase(None), "qwopus-27b");
        assert_eq!(c.resolve_model_for_phase(Some("phase1")), "qwopus-27b");
        assert_eq!(c.resolve_model_for_phase(Some("anything")), "qwopus-27b");
    }
    #[test]
    fn resolve_model_for_phase_routes_via_override_when_phase_id_matches() {
        let mut overrides = BTreeMap::new();
        overrides.insert("phase1".into(), "qwen-9b".into());
        overrides.insert("phase8_configuration".into(), "qwopus-27b".into());
        let c = DaemonInferenceClient::new("http://localhost:9741", "default-model", "embed")
            .unwrap()
            .with_chat_models_by_phase(overrides);
        assert_eq!(c.resolve_model_for_phase(Some("phase1")), "qwen-9b");
        assert_eq!(
            c.resolve_model_for_phase(Some("phase8_configuration")),
            "qwopus-27b"
        );
        // Phase id not in the map → default.
        assert_eq!(c.resolve_model_for_phase(Some("phase5")), "default-model");
        // Untagged prompt → default.
        assert_eq!(c.resolve_model_for_phase(None), "default-model");
    }
}
