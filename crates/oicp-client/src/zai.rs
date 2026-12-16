// SPDX-License-Identifier: AGPL-3.0-or-later
//! A Z.ai backend of corpus-engine-core's own (zoracite order c3-proof, row
//! P2b): GLM flash on Z.ai's coding plan, asked exactly as the frozen
//! instrument asks it (zoracite `explorations/proof-distill/backend.py`,
//! `BACKENDS["glm-flash"]` and `OpenAI.generate`), with every answer
//! recorded by its request's hash so a recorded session replays with the
//! network down.
//!
//! Beside [`crate::RemoteApiProvider`], not through it: the instrument's
//! request is one exact body (`thinking` enabled or disabled, an integer
//! `temperature`, its own `max_tokens`), and the body is the recording's
//! key. A provider that rewrites bodies would make the key another
//! request's.
//!
//! The store follows corpus-engine's Asker (`enrichment/asker.rs`): one
//! JSON line per answer, `{key, port, phase, model, answer}`, the latest
//! recording of a key being the one a replay gives, and a question a
//! replay holds no answer for refused by name, never sent. The key is
//! `backend.py`'s `_key`: the sha256 of the body as Python's
//! `json.dumps(body, sort_keys=True, ensure_ascii=False)` writes it, so a
//! request the exploration cached and the same request here share a key.

use std::collections::{BTreeSet, HashMap};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures::future::{BoxFuture, FutureExt, Shared, WeakShared};
use kernel_types::Sha256Hash;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Z.ai's chat completions on the coding plan (`backend.py` `glm-flash`).
pub const URL: &str = "https://api.z.ai/api/coding/paas/v4/chat/completions";
/// The model the frozen instrument reads with.
pub const MODEL: &str = "glm-5.3-flash";
/// Calls in flight at once (`max_concurrency`).
pub const MAX_CONCURRENCY: usize = 4;
/// Attempts per request (`_post`'s `tries`).
const TRIES: u32 = 10;

/// Where answers come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Calls {
    /// The store answers what it holds; Z.ai answers the rest, recorded.
    Live,
    /// The store answers; a request it holds no answer for is refused.
    Replay,
}

/// One recorded answer, a line of the store.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Answer {
    /// The request's key ([`key`]).
    pub key: String,
    /// Always `chat`.
    pub port: String,
    /// Which call asked it (`propose`, `verify`, `claim`, `letter`,
    /// `second`), for reading a store by eye.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
    /// The model that answered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The reply as `backend.py` keeps it: `content`, `stop_type`,
    /// `tokens_predicted`, `latency_s` (the reasoning is not kept).
    pub answer: Value,
}

/// A reply.
#[derive(Debug, Clone, PartialEq)]
pub struct Reply {
    /// The reply's content (the reasoning is apart and not kept).
    pub content: String,
    /// Why generation stopped (`finish_reason`).
    pub stop_type: Option<String>,
    /// Seconds the call took when it was made.
    pub latency_s: f64,
    /// Whether Z.ai answered it now (not the store).
    pub fresh: bool,
    /// The prompt's tokens, as the endpoint reported them (none for an
    /// answer recorded before they were kept).
    pub tokens_in: Option<u64>,
    /// The reply's tokens, as the endpoint reported them.
    pub tokens_out: Option<u64>,
}

/// An OpenAI-compatible chat endpoint the backend asks: Z.ai's by default
/// ([`Endpoint::zai`]); another (DeepSeek's, or a router's such as
/// isaura's face) through [`Zai::at`], so a caller's harness is the same
/// whichever model answers it (zoracite order c7-interlocutor, I2).
#[derive(Debug, Clone, PartialEq)]
pub struct Endpoint {
    /// The chat completions URL.
    pub url: String,
    /// The model named in every request (and so in every key).
    pub model: String,
    /// Calls in flight at once.
    pub max_concurrency: usize,
    /// The `isaura` block a router such as Isaura's face reads. The frozen
    /// Z.ai endpoint has none, so its body is the instrument's exact one.
    pub isaura: Option<Value>,
}

impl Endpoint {
    /// Z.ai's coding plan, as the frozen instrument asks it.
    pub fn zai() -> Self {
        Self {
            url: URL.into(),
            model: MODEL.into(),
            max_concurrency: MAX_CONCURRENCY,
            isaura: None,
        }
    }
}

/// The Z.ai backend, or any OpenAI-compatible endpoint ([`Endpoint`]).
///
/// **One call for N askers** (zoracite rc1-root-causes, rc1-cancel): a
/// request already in flight is joined, never sent again, whoever asks it
/// (two items of a step, two steps, two consults). The call lives while any
/// asker still waits on it: when the last one goes (its client left and the
/// consult was dropped), the call is dropped with it, its connection closed
/// and its permit given back. Its answer is kept in the store once, as
/// before, and every asker is given the kept answer.
pub struct Zai {
    core: Arc<Core>,
}

/// What every asker of one endpoint shares: the store, the permits, the
/// calls in flight.
struct Core {
    calls: Calls,
    endpoint: Endpoint,
    http: reqwest::Client,
    api_key: Option<String>,
    path: PathBuf,
    answers: Mutex<HashMap<String, Value>>,
    out: Option<Mutex<std::fs::File>>,
    gate: tokio::sync::Semaphore,
    fresh: AtomicUsize,
    recorded: AtomicUsize,
    served: Mutex<BTreeSet<String>>,
    /// The calls in flight, by request key: each held weakly, so a call
    /// none waits on is dropped, and named by its own number, so a call
    /// that lands removes its own entry and never a later one's.
    flights: Mutex<HashMap<String, (u64, WeakShared<Call>)>>,
    flight_ids: AtomicU64,
    /// The first back-off's base wait (`_post`'s 10 s).
    backoff: Duration,
}

/// One call: sent, its answer kept.
type Call = BoxFuture<'static, Result<Value, String>>;
/// One call in flight, shared by every asker of its request.
type Flight = Shared<Call>;

/// What the store or a call in flight gives an asker.
enum Joined {
    Held(Value),
    Flight(Flight),
}

/// A call's own entry among the flights, removed when the call lands or is
/// dropped.
struct Landed {
    core: Arc<Core>,
    key: String,
    id: u64,
}

impl Drop for Landed {
    fn drop(&mut self) {
        let mut flights = self
            .core
            .flights
            .lock()
            .expect("the flights are never poisoned");
        if flights.get(&self.key).map(|(id, _)| *id) == Some(self.id) {
            flights.remove(&self.key);
        }
    }
}

impl Zai {
    /// Live: `store` answers what it holds, Z.ai the rest, each new answer
    /// appended to `store`. `api_key` is Z.ai's; it is never written.
    pub fn live(store: &Path, api_key: String) -> Result<Self, String> {
        Self::open(Calls::Live, Endpoint::zai(), store, Some(api_key))
    }

    /// Replay: `store` answers, and nothing reaches the network.
    pub fn replay(store: &Path) -> Result<Self, String> {
        Self::open(Calls::Replay, Endpoint::zai(), store, None)
    }

    /// Another endpoint: live when `api_key` is given, else replay. Its
    /// requests name its model, so its keys are its own.
    pub fn at(endpoint: Endpoint, store: &Path, api_key: Option<String>) -> Result<Self, String> {
        let calls = if api_key.is_some() {
            Calls::Live
        } else {
            Calls::Replay
        };
        Self::open(calls, endpoint, store, api_key)
    }

    /// The same backend, its first back-off waiting `base` (10 s unless
    /// set; each later one twice the last, at most 30 times `base`). A
    /// test's endpoint refuses in milliseconds, not minutes.
    pub fn backoff(mut self, base: Duration) -> Self {
        Arc::get_mut(&mut self.core)
            .expect("a backend is set before it is shared")
            .backoff = base;
        self
    }

    fn open(
        calls: Calls,
        endpoint: Endpoint,
        path: &Path,
        api_key: Option<String>,
    ) -> Result<Self, String> {
        let mut answers = HashMap::new();
        match std::fs::read_to_string(path) {
            Ok(text) => {
                for (n, line) in text.lines().enumerate() {
                    if line.trim().is_empty() {
                        continue;
                    }
                    let a: Answer = serde_json::from_str(line)
                        .map_err(|e| format!("{} line {}: {e}", path.display(), n + 1))?;
                    answers.insert(a.key, a.answer);
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && calls == Calls::Live => {}
            Err(e) => return Err(format!("the answer store {}: {e}", path.display())),
        }
        let out = match calls {
            Calls::Replay => None,
            Calls::Live => {
                if let Some(dir) = path.parent() {
                    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
                }
                let file = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(path)
                    .map_err(|e| format!("the answer store {}: {e}", path.display()))?;
                Some(Mutex::new(file))
            }
        };
        tracing::info!(calls = ?calls, store = %path.display(), answers = answers.len(), "zai: answering");
        let gate = tokio::sync::Semaphore::new(endpoint.max_concurrency);
        Ok(Self {
            core: Arc::new(Core {
                calls,
                endpoint,
                http: reqwest::Client::new(),
                api_key,
                path: path.to_path_buf(),
                answers: Mutex::new(answers),
                out,
                gate,
                fresh: AtomicUsize::new(0),
                recorded: AtomicUsize::new(0),
                served: Mutex::new(BTreeSet::new()),
                flights: Mutex::new(HashMap::new()),
                flight_ids: AtomicU64::new(0),
                backoff: BACKOFF,
            }),
        })
    }

    /// Who answers as configured: the endpoint's model and whether calls
    /// go out, never what a router has served so far, so it is the same
    /// before any call and after every one.
    pub fn configured(&self) -> String {
        let calls = match self.core.calls {
            Calls::Live => "live",
            Calls::Replay => "replay",
        };
        if self.core.endpoint == Endpoint::zai() {
            format!("zai/{MODEL} calls={calls}")
        } else {
            format!("chat/{} calls={calls}", self.core.endpoint.model)
        }
    }

    /// The chat completions URL every request is sent to.
    pub fn url(&self) -> &str {
        &self.core.endpoint.url
    }

    /// The model every request names: part of what an answer depends on,
    /// whether calls go out or are replayed.
    pub fn model(&self) -> &str {
        &self.core.endpoint.model
    }

    /// Whether the store alone answers: a request it holds no answer for is
    /// refused, never sent.
    pub fn replays(&self) -> bool {
        self.core.calls == Calls::Replay
    }

    /// The store key of the request [`Zai::generate`] would send for this
    /// message, thinking and reply budget.
    pub fn key_for(&self, system: &str, user: &str, think: bool, max_tokens: u32) -> String {
        key(&body_for_endpoint(
            &self.core.endpoint,
            system,
            user,
            think,
            max_tokens,
        ))
    }

    /// Who answers, for a verifier identity: [`Zai::configured`], and the
    /// models a router has served so far.
    pub fn identity(&self) -> String {
        if self.core.endpoint == Endpoint::zai() {
            return self.configured();
        }
        let served = self
            .core
            .served
            .lock()
            .map(|served| served.iter().cloned().collect::<Vec<_>>().join(","))
            .unwrap_or_default();
        if served.is_empty() {
            self.configured()
        } else {
            format!("{} served={served}", self.configured())
        }
    }

    /// Calls answered so far: (by Z.ai now, from the store). A call joined
    /// by several askers is one call: it counts once, as made.
    pub fn counts(&self) -> (usize, usize) {
        (
            self.core.fresh.load(Ordering::Relaxed),
            self.core.recorded.load(Ordering::Relaxed),
        )
    }

    /// Calls in flight now, each counted once however many wait on it.
    pub fn in_flight(&self) -> usize {
        // Each call is held while it is counted and let go after the lock
        // is: a call whose last asker goes meanwhile is dropped here, and
        // its drop takes the lock to leave the flights.
        let live: Vec<Flight> = self
            .core
            .flights
            .lock()
            .expect("the flights are never poisoned")
            .values()
            .filter_map(|(_, f)| f.upgrade())
            .collect();
        live.len()
    }

    /// `OpenAI.generate`: one system and one user message, thinking on or
    /// off, at temperature 0. `phase` names the call in the store. A
    /// request the store holds is answered from it; one in flight is
    /// joined; any other is sent, live.
    pub async fn generate(
        &self,
        phase: &str,
        system: &str,
        user: &str,
        think: bool,
        max_tokens: u32,
    ) -> Result<Reply, String> {
        let b = body_for_endpoint(&self.core.endpoint, system, user, think, max_tokens);
        let k = key(&b);
        if let Some(a) = self.core.held(&k) {
            return Ok(self.core.from_store(&a));
        }
        let Some(api_key) = self
            .core
            .api_key
            .clone()
            .filter(|_| self.core.calls == Calls::Live)
        else {
            tracing::warn!(phase, key = %k, "zai: no recorded answer; refused");
            return Err(format!(
                "no answer recorded for this {phase} request (key {k}) in {}; refused, not sent to Z.ai",
                self.core.path.display()
            ));
        };
        let flight = match Core::join(&self.core, k, phase, b, api_key, max_tokens) {
            Joined::Held(a) => return Ok(self.core.from_store(&a)),
            Joined::Flight(f) => f,
        };
        let kept = flight.await?;
        Ok(reply(&kept, true))
    }
}

/// The first back-off's base wait (`_post`'s 10 s).
const BACKOFF: Duration = Duration::from_secs(10);

impl Core {
    /// The store's answer for `key`, when it holds one.
    fn held(&self, key: &str) -> Option<Value> {
        self.answers
            .lock()
            .expect("the answer map is never poisoned")
            .get(key)
            .cloned()
    }

    /// A reply from the store, counted as one.
    fn from_store(&self, a: &Value) -> Reply {
        self.recorded.fetch_add(1, Ordering::Relaxed);
        self.record_served(a);
        reply(a, false)
    }

    /// The call in flight for `key`, joined, or a new one; or the store's
    /// answer, when a call landed since the asker last looked. A call lands
    /// in the store before it leaves the flights, and both are read here
    /// under the flights' lock, so an asker always finds one or the other.
    fn join(
        core: &Arc<Core>,
        key: String,
        phase: &str,
        b: Value,
        api_key: String,
        max_tokens: u32,
    ) -> Joined {
        let mut flights = core.flights.lock().expect("the flights are never poisoned");
        if let Some(a) = core.held(&key) {
            return Joined::Held(a);
        }
        if let Some(f) = flights.get(&key).and_then(|(_, w)| w.upgrade()) {
            return Joined::Flight(f);
        }
        let id = core.flight_ids.fetch_add(1, Ordering::Relaxed);
        let landed = Landed {
            core: Arc::clone(core),
            key: key.clone(),
            id,
        };
        let phase = phase.to_string();
        let k = key.clone();
        let flight: Flight = async move {
            let landed = landed;
            landed.core.call(&b, &api_key, &phase, k, max_tokens).await
        }
        .boxed()
        .shared();
        let weak = flight
            .downgrade()
            .expect("a call never polled has not landed");
        flights.insert(key, (id, weak));
        Joined::Flight(flight)
    }

    /// The call itself, once for every asker: sent, its answer kept.
    async fn call(
        &self,
        b: &Value,
        api_key: &str,
        phase: &str,
        key: String,
        max_tokens: u32,
    ) -> Result<Value, String> {
        let started = Instant::now();
        let mut a = self.post(b, api_key, max_tokens, phase).await?;
        self.fresh.fetch_add(1, Ordering::Relaxed);
        a["latency_s"] = json!((started.elapsed().as_secs_f64() * 100.0).round() / 100.0);
        self.record_served(&a);
        self.keep(key, phase, a)
    }

    /// Keep `answer` for `key` and record it; a key answered concurrently
    /// keeps the first, so a run and its replay agree.
    fn keep(&self, key: String, phase: &str, answer: Value) -> Result<Value, String> {
        let mut answers = self
            .answers
            .lock()
            .expect("the answer map is never poisoned");
        if let Some(first) = answers.get(&key) {
            return Ok(first.clone());
        }
        answers.insert(key.clone(), answer.clone());
        drop(answers);
        if let Some(out) = &self.out {
            let line = Answer {
                key,
                port: "chat".into(),
                phase: Some(phase.into()),
                model: served_name(&answer).or_else(|| Some(self.endpoint.model.clone())),
                answer: answer.clone(),
            };
            let mut text = serde_json::to_string(&line).map_err(|e| e.to_string())?;
            text.push('\n');
            let mut out = out.lock().expect("the store writer is never poisoned");
            out.write_all(text.as_bytes())
                .and_then(|()| out.flush())
                .map_err(|e| format!("an answer could not be recorded: {e}"))?;
        }
        Ok(answer)
    }

    /// Remember the model the router's receipt names, for the identity.
    fn record_served(&self, answer: &Value) {
        if let Some(model) = served_name(answer) {
            if let Ok(mut served) = self.served.lock() {
                served.insert(model);
            }
        }
    }

    /// `_post`: a rate limit or a server error waits and retries, as does
    /// a transport failure; any other refusal is the call's failure. A
    /// permit is held while a request is sent and its reply read, never
    /// while a back-off sleeps (RCA-latency remedy 8): another call takes
    /// it meanwhile, and the refusal is logged naming the endpoint.
    async fn post(
        &self,
        b: &Value,
        api_key: &str,
        max_tokens: u32,
        phase: &str,
    ) -> Result<Value, String> {
        // A whole-book read takes minutes, a passage seconds.
        let timeout = Duration::from_secs(if max_tokens > 12000 { 1800 } else { 240 });
        let (url, model) = (&self.endpoint.url, &self.endpoint.model);
        let base = self.backoff.as_secs_f64();
        for attempt in 0..TRIES {
            let last = attempt + 1 == TRIES;
            let permit = self.gate.acquire().await.map_err(|e| e.to_string())?;
            let sent = self
                .http
                .post(url)
                .bearer_auth(api_key)
                .timeout(timeout)
                .json(b)
                .send()
                .await;
            let response = match sent {
                Ok(r) => r,
                Err(e) if !last => {
                    drop(permit);
                    tracing::info!(attempt, error = %e, %url, %model, phase, "zai: transport failure; retrying");
                    tokio::time::sleep(Duration::from_secs_f64(
                        1.5 * base * (f64::from(attempt) + 1.0),
                    ))
                    .await;
                    continue;
                }
                Err(e) => return Err(format!("Z.ai did not answer: {e}")),
            };
            let status = response.status();
            if [429, 500, 502, 503, 504].contains(&status.as_u16()) && !last {
                drop(permit);
                let wait = (base * 2f64.powi(attempt as i32)).min(30.0 * base) * (0.5 + jitter());
                tracing::info!(attempt, %status, wait_s = wait, %url, %model, phase, "zai: refused for now; waiting");
                tokio::time::sleep(Duration::from_secs_f64(wait)).await;
                continue;
            }
            let text = response.text().await.map_err(|e| e.to_string())?;
            drop(permit);
            if !status.is_success() {
                let excerpt: String = text.chars().take(300).collect();
                return Err(format!("Z.ai answered {status}: {excerpt}"));
            }
            let r: Value = serde_json::from_str(&text).map_err(|e| format!("Z.ai's reply: {e}"))?;
            let c = &r["choices"][0];
            let served = r
                .get("isaura")
                .and_then(|isaura| isaura.get("reported").or_else(|| isaura.get("model")))
                .and_then(model_name)
                .or_else(|| r.get("model").and_then(Value::as_str).map(str::to_owned));
            return Ok(json!({
                "content": c["message"]["content"].as_str().unwrap_or_default(),
                "stop_type": c["finish_reason"],
                "served": served,
                "tokens_predicted": r["usage"]["completion_tokens"],
                "tokens_prompt": r["usage"]["prompt_tokens"],
            }));
        }
        Err("Z.ai did not answer".into())
    }
}

/// A fraction in [0, 1) from the clock: the retry's spread.
fn jitter() -> f64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    f64::from(nanos % 1000) / 1000.0
}

fn reply(a: &Value, fresh: bool) -> Reply {
    Reply {
        content: a["content"].as_str().unwrap_or_default().to_string(),
        stop_type: a["stop_type"].as_str().map(str::to_string),
        latency_s: a["latency_s"].as_f64().unwrap_or(0.0),
        tokens_in: a["tokens_prompt"].as_u64(),
        tokens_out: a["tokens_predicted"].as_u64(),
        fresh,
    }
}

/// The request `OpenAI.generate` sends: `{model, max_tokens, temperature,
/// messages, thinking}`. An empty `system` sends the user's message alone,
/// as the falsifier line's queries and repair ask (`calls.generate`).
pub fn body(system: &str, user: &str, think: bool, max_tokens: u32) -> Value {
    body_for(MODEL, system, user, think, max_tokens)
}

/// [`body`] naming another endpoint's model.
pub fn body_for(model: &str, system: &str, user: &str, think: bool, max_tokens: u32) -> Value {
    let user = json!({"role": "user", "content": user});
    let messages = if system.is_empty() {
        json!([user])
    } else {
        json!([{"role": "system", "content": system}, user])
    };
    json!({
        "model": model,
        "max_tokens": max_tokens,
        "temperature": 0,
        "messages": messages,
        "thinking": {"type": if think { "enabled" } else { "disabled" }},
    })
}

/// The frozen body, plus a router's `isaura` block and a JSON schema when
/// the endpoint names one. The block is the call's demand; the face reads
/// it, and the provider never sees it.
pub fn body_for_endpoint(
    endpoint: &Endpoint,
    system: &str,
    user: &str,
    think: bool,
    max_tokens: u32,
) -> Value {
    let mut body = body_for(&endpoint.model, system, user, think, max_tokens);
    if let Some(isaura) = &endpoint.isaura {
        body["isaura"] = isaura.clone();
        body["response_format"] = json!({
            "type": "json_schema",
            "json_schema": {"name": "consult", "schema": {"type": "object"}},
        });
    }
    body
}

/// The model a router's receipt names, or the endpoint's own `model`.
fn served_name(answer: &Value) -> Option<String> {
    if let Some(served) = answer.get("served").and_then(Value::as_str) {
        return Some(served.to_owned());
    }
    answer
        .get("isaura")
        .and_then(|isaura| isaura.get("reported").or_else(|| isaura.get("model")))
        .or_else(|| answer.get("model"))
        .and_then(model_name)
}

fn model_name(named: &Value) -> Option<String> {
    if let Some(text) = named.as_str() {
        return Some(text.to_owned());
    }
    named
        .get("known")
        .and_then(|known| known.get("vendor"))
        .and_then(|vendor| vendor.get("model"))
        .and_then(Value::as_str)
        .map(str::to_owned)
}

/// A request's key: `backend.py`'s `_key`, the sha256 of [`python_json`].
pub fn key(body: &Value) -> String {
    Sha256Hash::of_str(&python_json(body)).to_hex()
}

/// `json.dumps(v, sort_keys=True, ensure_ascii=False)`: keys sorted,
/// `", "` and `": "` between members, strings escaped as Python escapes
/// them (which is serde_json's escaping).
pub fn python_json(v: &Value) -> String {
    let mut out = String::new();
    write_python(v, &mut out);
    out
}

fn write_python(v: &Value, out: &mut String) {
    match v {
        Value::Object(m) => {
            let mut keys: Vec<&String> = m.keys().collect();
            keys.sort();
            out.push('{');
            for (i, k) in keys.into_iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                out.push_str(&Value::String(k.clone()).to_string());
                out.push_str(": ");
                write_python(&m[k], out);
            }
            out.push('}');
        }
        Value::Array(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                write_python(x, out);
            }
            out.push(']');
        }
        Value::Null => out.push_str("null"),
        Value::Bool(_) | Value::Number(_) | Value::String(_) => out.push_str(&v.to_string()),
    }
}

#[cfg(test)]
#[path = "zai_tests.rs"]
mod tests;
