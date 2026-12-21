// SPDX-License-Identifier: AGPL-3.0-or-later
//! `POST /oicp/v1/consult` (`docs/oicp-v0.7.md` §2.20; zoracite order
//! c7-interlocutor, I2): the librarian ([`crate::consult`]) over the
//! writer's one corpus, searched through verify's sentence search and read
//! from the stored texts judge/prove reads, its considerations put on the
//! wire as spans. A child of the verify route, so it reads that route's
//! private search and library. corpus-engine-core's own.
//!
//! Scoped (OICP v0.8 §2.22): with `documents` the library is the named texts
//! alone, its catalogue theirs, its search scoring no other row; with
//! `exclude` the readers are shown each text with those ranges blanked. No
//! consideration outside the scope is sent, and a named text the corpus does
//! not hold is named in `documents_unavailable`.
//!
//! Its models are configuration, never a default: [`Consulting::from_env`]
//! names an endpoint and a model for each role, or says what is missing,
//! and without them the route refuses `consult not configured` and the
//! manifest offers no `consult`. So is its composition ([`Host`]): the
//! profile, each port's adapter and the knobs are the host's, read when it
//! starts. A request never picks them.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use axum::extract::{Extension, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use futures::future::{BoxFuture, FutureExt, Shared, WeakShared};
use oicp_client::zai::{Endpoint, Zai};
use oicp_types::consult::{
    reasons, Consideration, ConsultRequest, ConsultResponse, Range, StepTrace, UnreadStep, Words,
};
use oicp_types::evidence::{CorpusTexts, Unavailable};
use sovereign_contracts::principal::{AttachedPrincipal, Principal};

use super::falsify_rung::Falsifying;
use super::{refuse, texts_digest, Refusal, Retrieval};
use crate::consult::host::Host;
use crate::consult::stages::Profile;
use crate::consult::{self, Asked, Models};
use crate::evidence_scope::Scope;
use crate::falsify::Shown;
use crate::oicp_evidence::{readable_corpora, requested_corpora};
use crate::routes_oicp_verify_prove as prove_rung;
use crate::served::{self, Declared, Slot};
use crate::state::AppState;

/// Where the answers are kept: a directory, one store per role.
pub const ANSWERS_ENV: &str = "CEEK_CONSULT_ANSWERS";
/// `1`: the stores answer, and nothing reaches the network.
pub const REPLAY_ENV: &str = "CEEK_CONSULT_REPLAY";
/// An `isaura` block, JSON, sent with every call. Unset, the endpoint is
/// asked directly as the frozen instrument asks it.
pub const ISAURA_ENV: &str = "CEEK_CONSULT_ISAURA";
/// A file: the dry run's plan ([`consult::Plan`]), every request the
/// stores refused. Only under [`REPLAY_ENV`]: a plan is a dry run.
pub const PLAN_ENV: &str = "CEEK_CONSULT_PLAN";

/// The consult's endpoints, from the environment: the cheap one, the reader,
/// and the second reading's (the cheap one when `SECOND` is unset).
#[derive(Clone)]
pub struct Consulting {
    pub cheap: Arc<Zai>,
    pub reader: Arc<Zai>,
    pub second: Arc<Zai>,
    /// Steps read at once.
    pub in_flight: usize,
    /// The profile, its adapters and the knobs.
    pub host: Host,
    /// A dry run's plan, when the host keeps one.
    pub plan: Option<Arc<consult::Plan>>,
    /// Where each role's endpoint serves (OICP v0.8 §2.23), as declared.
    pub loci: Loci,
    /// The consults in flight, an identical one joined.
    pub flights: Flights,
}

/// Each consult role's declared locus, from `CEEK_CONSULT_<ROLE>_LOCUS`
/// read against its `_URL` ([`Declared::read`]). The second reading served
/// by the cheap endpoint (its own unset) is served where that endpoint is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Loci {
    pub cheap: Declared,
    pub reader: Declared,
    pub second: Declared,
}

/// `role`'s declared locus from the environment, read against its URL.
fn declared(role: &str) -> Result<Declared, String> {
    let url = std::env::var(format!("CEEK_CONSULT_{role}_URL")).unwrap_or_default();
    Declared::from_env(&format!("CEEK_CONSULT_{role}_LOCUS"), &url)
}

/// Every consult role's declaration, read as the host starts: `Err` refuses
/// the start, as the model service's contradiction does, whether or not
/// consult is configured.
pub fn declared_loci() -> Result<(), String> {
    for role in ["CHEAP", "READER", "SECOND"] {
        declared(role)?;
    }
    Ok(())
}

impl Consulting {
    /// Each role, `CHEAP`, `READER` and `SECOND`, from
    /// `CEEK_CONSULT_<ROLE>_URL`, `_MODEL` and `_KEY_ENV` (the name of the
    /// variable holding its key), with `_CONCURRENCY` optional (4). `SECOND`
    /// is optional: unset, the second reading uses the cheap endpoint.
    /// `CEEK_CONSULT_IN_FLIGHT` is the steps read at once
    /// ([`consult::IN_FLIGHT`] unset). The
    /// answers are kept under [`ANSWERS_ENV`]. Under [`REPLAY_ENV`] no key is
    /// read. The composition is [`Host::from_env`]'s. `Err` names what is
    /// missing, or what cannot be read.
    pub fn from_env() -> Result<Self, String> {
        let dir = std::env::var(ANSWERS_ENV)
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .ok_or_else(|| format!("no answer store ({ANSWERS_ENV} unset)"))?;
        let replay = std::env::var(REPLAY_ENV).is_ok_and(|v| v == "1");
        let isaura: Option<serde_json::Value> = std::env::var(ISAURA_ENV)
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(|s| serde_json::from_str(&s).map_err(|e| format!("{ISAURA_ENV}: {e}")))
            .transpose()?;
        let role = |name: &str| -> Result<Arc<Zai>, String> {
            let var = |k: &str| {
                let v = format!("CEEK_CONSULT_{name}_{k}");
                std::env::var(&v)
                    .ok()
                    .filter(|s| !s.trim().is_empty())
                    .ok_or_else(|| format!("{v} unset"))
            };
            let endpoint = Endpoint {
                url: var("URL")?,
                model: var("MODEL")?,
                max_concurrency: var("CONCURRENCY")
                    .ok()
                    .and_then(|c| c.parse().ok())
                    .unwrap_or(4),
                isaura: isaura.clone(),
            };
            let key = if replay {
                None
            } else {
                let holder = var("KEY_ENV")?;
                Some(
                    std::env::var(&holder)
                        .ok()
                        .filter(|k| !k.is_empty())
                        .ok_or_else(|| format!("{holder} (the {name} key) unset"))?,
                )
            };
            let store = dir.join(format!("{}.jsonl", name.to_lowercase()));
            Ok(Arc::new(Zai::at(endpoint, &store, key)?))
        };
        let cheap = role("CHEAP")?;
        let reader = role("READER")?;
        let mut loci = Loci {
            cheap: declared("CHEAP")?,
            reader: declared("READER")?,
            second: Declared::UNDECLARED,
        };
        let second = if std::env::var("CEEK_CONSULT_SECOND_URL")
            .ok()
            .is_some_and(|u| !u.trim().is_empty())
        {
            loci.second = declared("SECOND")?;
            role("SECOND")?
        } else {
            loci.second = loci.cheap;
            cheap.clone()
        };
        let in_flight = std::env::var("CEEK_CONSULT_IN_FLIGHT")
            .ok()
            .and_then(|n| n.parse().ok())
            .filter(|&n| n > 0)
            .unwrap_or(consult::IN_FLIGHT);
        Ok(Consulting {
            cheap,
            reader,
            second,
            in_flight,
            host: Host::from_env()?,
            plan: match std::env::var(PLAN_ENV)
                .ok()
                .filter(|p| !p.trim().is_empty())
            {
                None => None,
                Some(_) if !replay => {
                    return Err(format!(
                        "{PLAN_ENV}: a plan is a dry run: set {REPLAY_ENV}=1"
                    ))
                }
                Some(path) => Some(Arc::new(consult::Plan::at(std::path::Path::new(&path))?)),
            },
            loci,
            flights: Flights::default(),
        })
    }

    /// Whether replies carry `consult:facts`: the facts profile's do.
    pub fn facts(&self) -> bool {
        self.host.graph.profile() == Profile::Facts
    }

    /// The truth and volume revs a facts reply names
    /// ([`consult::facts::Ports::revs3`]), fixed before any call; none for
    /// the legacy profile, whose `consulter` names it alone.
    pub fn revs(&self) -> Option<oicp_types::consult::Revs> {
        match self.host.graph {
            consult::host::Graph::Legacy(_) => None,
            consult::host::Graph::Facts(ports) => Some(ports.revs3(
                &self.host.knobs,
                consult::facts::ModelIds {
                    cheap: self.cheap.model(),
                    reader: self.reader.model(),
                    second: self.second.model(),
                },
            )),
        }
    }

    /// Who answers, and on what: each endpoint as configured, and the
    /// consulter rev of the graph consult reads by, at the host's knobs
    /// ([`Host::consulter_rev`]: for the legacy profile, [`consult::revision`]
    /// of the prompts and the constants reading depends on, the stages'
    /// among them, [`consult::extract::consulter_prompts`]; for the facts
    /// profile, its graph's rev, and the profile named). Fixed before any
    /// call, so every reply names what the host named when it started
    /// (PL3).
    pub fn identity(&self) -> String {
        let profile = match self.host.graph.profile() {
            Profile::Legacy => "",
            Profile::Facts => " profile=facts",
        };
        format!(
            "consult cheap={} reader={} second={} rev={}{profile}",
            self.cheap.configured(),
            self.reader.configured(),
            self.second.configured(),
            self.host.consulter_rev()
        )
    }
}

/// A work's line in the catalogue: title, author, and the id it is cited by.
fn named(metadata: Option<&serde_json::Value>, fallback: &str) -> String {
    let m = metadata.cloned().unwrap_or_default();
    let title = m.get("title").and_then(|v| v.as_str()).unwrap_or(fallback);
    let authors: Vec<&str> = m
        .get("author")
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .filter_map(|a| a.get("literal").and_then(|l| l.as_str()))
        .collect();
    let id = m.get("id").and_then(|v| v.as_str()).unwrap_or(fallback);
    if authors.is_empty() {
        format!("{title} [@{id}]")
    } else {
        format!("{title} ({}) [@{id}]", authors.join(", "))
    }
}

/// The consults in flight on this host, by who asked and what (rc1-cancel):
/// an identical request from the same principal while one is running joins
/// it, and every asker is given its one reply. The consult runs while any
/// asker still waits on it; when the last one's client leaves, the consult
/// is dropped with it, and every model call it had in flight with it. What
/// its calls answered before then stays in the answer store, so a re-ask
/// resumes from there rather than paying again.
#[derive(Clone, Default)]
pub struct Flights(Arc<FlightsIn>);

#[derive(Default)]
struct FlightsIn {
    running: Mutex<FlightMap>,
    /// Consults started, each numbered by it.
    started: std::sync::atomic::AtomicU64,
}

/// The consults in flight, each held weakly and named by its number.
type FlightMap = HashMap<FlightKey, (u64, WeakShared<Consult>)>;
/// Who asked (none: a caller with no principal attached), and the sha256
/// of the request as the route parsed it.
type FlightKey = (Option<Principal>, String);
/// One consult, to its reply.
type Consult = BoxFuture<'static, Replied>;

/// A consult's reply, as every asker of it is given it.
#[derive(Clone)]
struct Replied {
    status: StatusCode,
    headers: axum::http::HeaderMap,
    body: axum::body::Bytes,
}

impl Replied {
    fn response(self) -> Response {
        let mut response = Response::new(axum::body::Body::from(self.body));
        *response.status_mut() = self.status;
        *response.headers_mut() = self.headers;
        response
    }
}

/// A consult's own entry among the flights, removed when it answers or is
/// dropped.
struct Landed {
    flights: Flights,
    key: FlightKey,
    id: u64,
}

impl Drop for Landed {
    fn drop(&mut self) {
        let mut flights = self
            .flights
            .0
            .running
            .lock()
            .expect("the flights are never poisoned");
        if flights.get(&self.key).map(|(id, _)| *id) == Some(self.id) {
            flights.remove(&self.key);
        }
    }
}

impl Flights {
    /// Consults started on this host, a joined one not among them.
    pub fn started(&self) -> u64 {
        self.0.started.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Consults in flight now.
    pub fn len(&self) -> usize {
        // Each consult is held while it is counted and let go after the
        // lock is: one whose last client goes meanwhile is dropped here, and
        // its drop takes the lock to leave the flights.
        let live: Vec<Shared<Consult>> = self
            .0
            .running
            .lock()
            .expect("the flights are never poisoned")
            .values()
            .filter_map(|(_, w)| w.upgrade())
            .collect();
        live.len()
    }

    /// Whether none is in flight.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Askers waiting now on the consults in flight: for each consult, the
    /// one that started it and each that joined it, less those whose client
    /// has left. A test reads it to know that a second asker has joined, or
    /// that the host has seen a client go, before its next step
    /// (`oicp_consult_flight_e2e`). Each waiting asker holds its consult
    /// once; the hold taken here to count them is the one subtracted. A
    /// count taken at the same moment on another thread would be seen as
    /// one more asker, so it is exact only for one counter at a time.
    pub fn waiting(&self) -> usize {
        // As in `len`: held while counted, let go after the lock is.
        let live: Vec<Shared<Consult>> = self
            .0
            .running
            .lock()
            .expect("the flights are never poisoned")
            .values()
            .filter_map(|(_, w)| w.upgrade())
            .collect();
        live.iter()
            .filter_map(Shared::strong_count)
            .map(|held| held - 1)
            .sum()
    }

    /// The consult in flight for `key`, joined, or `start`ed.
    fn join(&self, key: FlightKey, start: impl FnOnce() -> Consult) -> Shared<Consult> {
        let mut flights = self
            .0
            .running
            .lock()
            .expect("the flights are never poisoned");
        if let Some(running) = flights.get(&key).and_then(|(_, w)| w.upgrade()) {
            tracing::info!("oicp consult: an identical consult is running; joined");
            return running;
        }
        let id = self
            .0
            .started
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let landed = Landed {
            flights: self.clone(),
            key: key.clone(),
            id,
        };
        let consult = start();
        let flight = async move {
            let _landed = landed;
            consult.await
        }
        .boxed()
        .shared();
        let weak = flight
            .downgrade()
            .expect("a consult never polled has not answered");
        flights.insert(key, (id, weak));
        flight
    }
}

/// `POST /oicp/v1/consult`, its model calls counted in a ledger of its own
/// (v0.8 §2.23). An identical request from the same principal while one
/// is running joins it ([`Flights`]); the consult is dropped, its model
/// calls with it, when the last client waiting on it leaves.
pub async fn consult(
    state: State<AppState>,
    principal: Option<Extension<AttachedPrincipal>>,
    consulting: Option<Extension<Consulting>>,
    layers: crate::routes_oicp_identity::Layers,
    Json(req): Json<ConsultRequest>,
) -> Response {
    let Some(flights) = consulting.as_ref().map(|Extension(c)| c.flights.clone()) else {
        return served::scoped(consult_in(state, principal, consulting, layers, req))
            .await
            .into_response();
    };
    let asked = serde_json::to_vec(&req).unwrap_or_default();
    let key = (
        principal.as_ref().map(|Extension(p)| p.0.clone()),
        kernel_types::Sha256Hash::of(&asked).to_hex(),
    );
    let flight = flights.join(key, move || {
        async move {
            let response = served::scoped(consult_in(state, principal, consulting, layers, req))
                .await
                .into_response();
            let (parts, body) = response.into_parts();
            match axum::body::to_bytes(body, usize::MAX).await {
                Ok(body) => Replied {
                    status: parts.status,
                    headers: parts.headers,
                    body,
                },
                Err(e) => {
                    let (parts, body) = refuse(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        format!("consult failed: its reply did not read: {e}"),
                    )
                    .into_parts();
                    Replied {
                        status: parts.status,
                        headers: parts.headers,
                        body: axum::body::to_bytes(body, usize::MAX)
                            .await
                            .unwrap_or_default(),
                    }
                }
            }
        }
        .boxed()
    });
    flight.await.response()
}

/// The route's answer, the bench's hold absent: what a flight runs.
async fn consult_in(
    state: State<AppState>,
    principal: Option<Extension<AttachedPrincipal>>,
    consulting: Option<Extension<Consulting>>,
    layers: crate::routes_oicp_identity::Layers,
    req: ConsultRequest,
) -> Result<Json<ConsultResponse>, Refusal> {
    answer(state, principal, consulting, layers, req, None)
        .await
        .map(|a| Json(a.response))
}

/// What one consult answered: the reply, and for the bench (zoracite
/// c12-stages-tune, `spec/CONSULT.md` §6 `swap mode=hold`) what its held
/// stage read beside each consideration and each disagreed one, in the
/// reply's order, and the calls the endpoints answered now, by stage.
pub struct Answered {
    pub response: ConsultResponse,
    pub held: Vec<Option<consult::facts::Held>>,
    pub held_disagreed: Vec<Option<consult::facts::Held>>,
    pub fresh: std::collections::BTreeMap<String, u64>,
}

/// The route's answer to `req`, with the bench's `hold` beside its graph
/// where given. The route holds nothing ([`consult`]); only the bench's
/// own driver, a process that serves nothing, passes one (`ceek-bench`,
/// built with the `bench` feature). Run inside [`served::scoped`].
pub async fn answer(
    State(state): State<AppState>,
    principal: Option<Extension<AttachedPrincipal>>,
    consulting: Option<Extension<Consulting>>,
    layers: crate::routes_oicp_identity::Layers,
    req: ConsultRequest,
    hold: Option<consult::facts::Swap>,
) -> Result<Answered, Refusal> {
    let started = std::time::Instant::now();
    if req.text.trim().is_empty() {
        return Err(refuse(StatusCode::BAD_REQUEST, reasons::EMPTY_TEXT));
    }
    let scope = Scope::of(&req.documents, &req.exclude)
        .map_err(|why| refuse(StatusCode::BAD_REQUEST, why))?;
    let Some(Extension(consulting)) = consulting else {
        return Err(refuse(
            StatusCode::SERVICE_UNAVAILABLE,
            reasons::NOT_CONFIGURED,
        ));
    };
    if req.corpora.len() != 1 {
        return Err(refuse(
            StatusCode::UNPROCESSABLE_ENTITY,
            reasons::ONE_CORPUS,
        ));
    }
    // v0.8 §2.23: sentence search's embedder and each role's endpoint,
    // admitted before any corpus is read or model called.
    let loci = consulting.loci;
    served::admit(
        vec![
            served::embed(&state),
            Slot::new(served::CONSULT_CHEAP, consulting.cheap.model(), loci.cheap),
            Slot::new(
                served::CONSULT_READER,
                consulting.reader.model(),
                loci.reader,
            ),
            Slot::new(
                served::CONSULT_SECOND,
                consulting.second.model(),
                loci.second,
            ),
        ],
        req.oicp.as_ref(),
    )?;
    let length = req.text.chars().count() as u64;
    let stretch = req.stretch.unwrap_or(Range {
        start: 0,
        end: length,
    });
    if stretch.start >= stretch.end || stretch.end > length {
        return Err(refuse(StatusCode::BAD_REQUEST, reasons::STRETCH_OUTSIDE));
    }
    let Some(engine) = state.inner.node.corpus_engine.clone() else {
        return Err(refuse(
            StatusCode::SERVICE_UNAVAILABLE,
            crate::hosted_ingest::NO_INGEST,
        ));
    };
    let installed = engine.installed_indexes().await.map_err(|e| {
        refuse(
            StatusCode::SERVICE_UNAVAILABLE,
            format!("installed corpora unread: {e}"),
        )
    })?;
    let principal = principal.as_ref().map(|Extension(p)| &p.0);
    let readable = readable_corpora(&state, principal, &installed);
    let (targets, mut corpora_unavailable) = requested_corpora(&req.corpora, &readable, "consult");
    let mut corpora: Vec<CorpusTexts> = Vec::new();
    for corpus_id in targets {
        match texts_digest(engine.as_ref(), &corpus_id).await {
            Ok(digest) => corpora.push(CorpusTexts {
                corpus_id,
                texts_digest: digest.to_hex(),
            }),
            Err(reason) => corpora_unavailable.push(Unavailable { corpus_id, reason }),
        }
    }
    // v0.8 §2.21: named under the report that holds what was just read.
    let served = crate::routes_oicp_identity::Served::of(&state, &layers);
    let identity = state.inner.identity.stamp(&state, &served, &corpora).await;
    let read: Vec<String> = corpora.iter().map(|c| c.corpus_id.clone()).collect();
    let documents_unavailable =
        crate::evidence_scope::documents_unavailable(engine.as_ref(), &read, &scope).await;
    let empty = |corpora_unavailable: Vec<Unavailable>| ConsultResponse {
        considerations: Vec::new(),
        withheld: 0,
        disagreed: Vec::new(),
        unquoted: 0,
        unevidenced: 0,
        unknown_stance: 0,
        unread: Vec::new(),
        corpora_unavailable,
        consulter: consulting.identity(),
        usage: Default::default(),
        trace: Vec::new(),
        stages: Vec::new(),
        revs: consulting.revs(),
        identity: identity.clone(),
        documents_unavailable: documents_unavailable.clone(),
        served: served::so_far(),
    };
    if corpora.is_empty() {
        return Ok(Answered::bare(empty(corpora_unavailable)));
    }
    let retrieval = state
        .inner
        .node
        .sentences
        .config()
        .map(|cfg| Retrieval {
            state: &state,
            principal,
            corpora: corpora.iter().map(|c| c.corpus_id.clone()).collect(),
            cfg,
            context: consulting.host.knobs.hit_context,
            scope: &scope,
        })
        .map_err(|why| format!("sentence search not offered: {why}"));
    // v0.8 §2.22: every named text unheld is the scope holding nothing to
    // read: said in `documents_unavailable`, the corpus itself read.
    if scope
        .documents()
        .is_some_and(|named| documents_unavailable.len() == named.len())
    {
        return Ok(Answered::bare(empty(corpora_unavailable)));
    }
    let source = match prove_rung::source(engine.as_ref(), &corpora, &scope).await {
        Ok(source) => source,
        Err(reason) => {
            corpora_unavailable.extend(corpora.into_iter().map(|c| Unavailable {
                corpus_id: c.corpus_id,
                reason: reason.clone(),
            }));
            return Ok(Answered::bare(empty(corpora_unavailable)));
        }
    };
    let library = Falsifying::of(&retrieval, &source);
    let mut catalogue = Vec::new();
    let mut titles = HashMap::new();
    for (document, _) in source.texts() {
        let name = named(document.metadata.as_ref(), &document.source.id);
        catalogue.push(format!("- {name}"));
        titles.insert(document.text_sha256.clone(), name);
    }
    let steps = consult::steps(&req.text, (stretch.start as usize, stretch.end as usize));
    let models = Models {
        cheap: &consulting.cheap,
        reader: &consulting.reader,
        second: &consulting.second,
        in_flight: consulting.in_flight,
    };
    let knobs = &consulting.host.knobs;
    let mut asked = Asked {
        keep_face: knobs.keep_face,
        keep_cite: knobs.keep_cite,
        disagreed: req.disagreed,
        trace: req.trace,
        facts: req.facts,
    };
    if let Some(keep) = req.keep {
        asked.keep_face = keep.face as usize;
        asked.keep_cite = keep.cite as usize;
    }
    let hooks = consult::Hooks {
        hold,
        plan: consulting.plan.as_deref(),
        ..consult::Hooks::default()
    };
    let consulted = consult::consult_with(
        &consulting.host,
        &models,
        &hooks,
        &library,
        &catalogue.join("\n"),
        &titles,
        &steps,
        asked,
    )
    .await
    .map_err(|why| {
        tracing::warn!(%why, "oicp consult: failed");
        refuse(StatusCode::BAD_GATEWAY, format!("consult failed: {why}"))
    })?;
    let fresh = consulted
        .costs
        .iter()
        .filter(|(_, cost)| cost.fresh > 0)
        .map(|(stage, cost)| (stage.to_string(), cost.fresh))
        .collect();
    let range = |i: usize| {
        let (a, b) = steps[i].range;
        Range {
            start: a as u64,
            end: b as u64,
        }
    };
    let unread: Vec<UnreadStep> = consulted
        .unread
        .iter()
        .map(|(i, why)| UnreadStep {
            step: range(*i),
            reason: why.clone(),
        })
        .collect();
    let trace: Vec<StepTrace> = consulted
        .trace
        .into_iter()
        .map(|s| StepTrace {
            step: range(s.step),
            heading: s.heading,
            thesis: s.thesis,
            kind: s.kind,
            annotation: s.annotation,
            before: s.before,
            after: s.after,
            queries: s.queries,
            passages: s.passages,
        })
        .collect();
    let considered = |f: consult::Found| {
        let held = f.held.clone();
        let span = library.span(&Shown {
            doc: f.doc,
            range: f.range,
            text: String::new(),
            ranks: Vec::new(),
        })?;
        Some(Consideration {
            step: range(f.step),
            span,
            relation: f.relation,
            stance: f.stance,
            party: f.party,
            words: Words {
                consider: f.consider,
                why: f.why,
            },
            strength: f.strength,
            second: f.second,
            // `consult:facts`: the facts profile's considerations carry
            // them, and the legacy profile's none.
            facts: f.facts,
            second_facts: f.second_facts,
            provenance: f.provenance,
        })
        .map(|c| (c, held))
    };
    // A passage that is not a span of its stored text is a quotation not
    // found: dropped and counted, never dropped silently. A disagreement is
    // counted in `withheld` already.
    let mut unquoted = consulted.unquoted;
    let mut considerations = consulted
        .found
        .into_iter()
        .filter_map(|f| {
            let c = considered(f);
            if c.is_none() {
                unquoted += 1;
            }
            c
        })
        .collect::<Vec<_>>();
    let mut disagreed: Vec<(Consideration, _)> = consulted
        .disagreed
        .into_iter()
        .filter_map(considered)
        .collect();
    // v0.8 §2.22: the readers were shown only the scope, so nothing outside
    // it is sent; a passage that reached past it is a reading of words the
    // request said not to read.
    if !scope.is_whole() {
        let before = considerations.len() + disagreed.len();
        considerations.retain(|(c, _)| scope.admits_span(&c.span));
        disagreed.retain(|(c, _)| scope.admits_span(&c.span));
        let outside = before - considerations.len() - disagreed.len();
        if outside > 0 {
            tracing::error!(
                outside,
                "oicp consult: considerations outside the scope, not sent"
            );
        }
    }
    let (considerations, held): (Vec<_>, Vec<_>) = considerations.into_iter().unzip();
    let (disagreed, held_disagreed): (Vec<_>, Vec<_>) = disagreed.into_iter().unzip();
    tracing::info!(
        steps = steps.len(),
        shown = considerations.len(),
        withheld = consulted.withheld,
        disagreed = disagreed.len(),
        unquoted,
        unevidenced = consulted.unevidenced,
        unknown_stance = consulted.unknown_stance,
        unread = unread.len(),
        calls = consulted.usage.calls,
        tokens_in = consulted.usage.tokens_in,
        tokens_out = consulted.usage.tokens_out,
        elapsed_s = started.elapsed().as_secs_f64(),
        "oicp consult: answered"
    );
    let response = ConsultResponse {
        considerations,
        withheld: consulted.withheld,
        disagreed,
        unquoted,
        unevidenced: consulted.unevidenced,
        unknown_stance: consulted.unknown_stance,
        unread,
        corpora_unavailable,
        consulter: consulting.identity(),
        usage: consulted.usage,
        trace,
        // What each stage cost, a bench's aid beside the trace.
        stages: if req.trace {
            consulted.stages
        } else {
            Vec::new()
        },
        revs: consulting.revs(),
        identity,
        documents_unavailable,
        served: served::so_far(),
    };
    Ok(Answered {
        response,
        held,
        held_disagreed,
        fresh,
    })
}

impl Answered {
    /// A reply that read nothing, so held nothing.
    fn bare(response: ConsultResponse) -> Answered {
        Answered {
            response,
            held: Vec::new(),
            held_disagreed: Vec::new(),
            fresh: std::collections::BTreeMap::new(),
        }
    }
}
