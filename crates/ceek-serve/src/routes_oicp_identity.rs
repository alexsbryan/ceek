// SPDX-License-Identifier: AGPL-3.0-or-later
//! `GET /oicp/v1/identity` (OICP v0.8 §2.21, `evidence:identity`; order
//! cec-p1-contract, row cec-p1-identity): what a client is talking to, read
//! at connect, before it asks anything, and its change as a held read.
//! corpus-engine-core's own.
//!
//! The report is the host's record, [`Identity`], held in the state: each
//! verify tier's `verifier`, the `aligner`, the `consulter`, each corpus's
//! `texts_digest` and the contract texts served, under a `boot` fixed at
//! start and a `generation` raised whenever any of them changes. Two things
//! raise it:
//!
//! - **an install** ([`Identity::refresh`], called by the install path when
//!   its run returns, whatever it returned): the corpora are digested again;
//! - **a reply or a read served under something the record does not hold**
//!   ([`Identity::stamp`], [`Identity::report`]): the router's layers (the
//!   checker's model, the prover, the consulter) are another [`Served`], or
//!   a corpus a reply read has another digest (an install still writing).
//!   The record is rebuilt and the reply names the new generation, so a
//!   reply never names a report that misdescribes it.
//!
//! The reference host's models are fixed when it starts, so a model or rung
//! changes only by a restart, which is a new `boot`.
//!
//! Everything a reply names is computed by the one function the report is
//! built with: [`Served::of`] calls verify's own `verifier_for`, align's
//! `ALIGNER_ID` and consult's `Consulting::identity`, and the corpora are
//! digested by verify's `texts_digest`.

use std::time::Duration;

use axum::extract::{FromRequestParts, Query, State};
use axum::http::request::Parts;
use axum::http::StatusCode;
use axum::Json;
use corpus_index::types::IndexInfo;
use oicp_types::evidence::{
    CorpusTexts, IdentityQuery, IdentityReport, ReplyIdentity, TierVerifier, Unavailable,
};
use sovereign_contracts::principal::{AttachedPrincipal, Principal};
use tokio::sync::{watch, Mutex};

use crate::oicp_evidence::readable_corpora;
use crate::routes_internal::ErrorBody;
use crate::routes_oicp_verify::consult_route::Consulting;
use crate::routes_oicp_verify::VerifyJudge;
use crate::routes_oicp_verify_prove::Prover;
use crate::state::AppState;

pub use oicp_types::evidence::IDENTITY_ENDPOINT;

/// The host's bound on a held read: a read with `after` is answered by this
/// at the latest, with the report unchanged.
pub const HELD_WAIT: Duration = Duration::from_secs(30);

/// The contract texts this host serves, oldest first: v0.3's manifest, v0.4's
/// features, v0.5's evidence, v0.6's verify (commonwealth-ai's published
/// texts), and v0.7 and v0.8 (this repository's `docs/`).
pub const CONTRACTS: &[&str] = &[
    "oicp-v0.3",
    "oicp-v0.4",
    "oicp-v0.5",
    "oicp-v0.6",
    "oicp-v0.7",
    "oicp-v0.8",
];

/// What the router's layers serve under: the part of the report a model or
/// a rung decides. Every verify, align and consult reply, and the report,
/// read it through [`Served::of`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Served {
    verifiers: Vec<TierVerifier>,
    aligner: String,
    consulter: Option<String>,
}

impl Served {
    /// The one computation: each offered tier's `verifier` as its replies
    /// name it, the aligner, and the consulter where consult is offered.
    pub fn of(state: &AppState, layers: &Layers) -> Self {
        let cfg = state.inner.node.sentences.config().ok();
        let inference = layers.judge.as_ref().map(|VerifyJudge(i, _)| i.as_ref());
        let prover = layers.prover.as_ref();
        Self {
            verifiers: crate::routes_oicp_verify::tiers(prover.is_some())
                .into_iter()
                .map(|tier| TierVerifier {
                    tier,
                    verifier: crate::routes_oicp_verify::verifier_for(
                        tier,
                        prover,
                        cfg.as_ref(),
                        inference,
                    ),
                })
                .collect(),
            aligner: quote_align::ALIGNER_ID.into(),
            consulter: layers.consulting.as_ref().map(Consulting::identity),
        }
    }
}

/// The router's layers a reply is served under, read from the request's
/// extensions as each route's own `Option<Extension<_>>` reads them.
#[derive(Clone, Default)]
pub struct Layers {
    pub judge: Option<VerifyJudge>,
    pub prover: Option<Prover>,
    pub consulting: Option<Consulting>,
}

impl<S: Send + Sync> FromRequestParts<S> for Layers {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        Ok(Self {
            judge: parts.extensions.get::<VerifyJudge>().cloned(),
            prover: parts.extensions.get::<Prover>().cloned(),
            consulting: parts.extensions.get::<Consulting>().cloned(),
        })
    }
}

/// The record at one generation.
#[derive(Clone)]
struct Held {
    generation: u64,
    served: Served,
    /// Every installed corpus, for the read scope a caller's report is cut
    /// to; not compared, a listing's sizes and times being no identity.
    installed: Vec<IndexInfo>,
    /// Every installed corpus's digest, by `corpus_id`.
    corpora: Vec<CorpusTexts>,
    /// Every installed corpus that could not be digested, and why.
    unavailable: Vec<Unavailable>,
}

impl Held {
    fn same(&self, served: &Served, corpora: &[CorpusTexts], unavailable: &[Unavailable]) -> bool {
        self.served == *served && self.corpora == corpora && self.unavailable == unavailable
    }

    /// Whether every corpus a reply read is held at the digest it read.
    fn holds(&self, read: &[CorpusTexts]) -> bool {
        read.iter().all(|r| self.corpora.contains(r))
    }
}

/// The host's identity record (`AppStateInner::identity`).
pub struct Identity {
    boot: String,
    held: Mutex<Option<Held>>,
    generation: watch::Sender<u64>,
}

impl Default for Identity {
    fn default() -> Self {
        Self {
            boot: uuid::Uuid::new_v4().simple().to_string(),
            held: Mutex::new(None),
            generation: watch::Sender::new(0),
        }
    }
}

/// Every installed corpus and each one's digest, or why the listing failed.
type Digested = (Vec<IndexInfo>, Vec<CorpusTexts>, Vec<Unavailable>);

async fn digest_corpora(state: &AppState) -> Result<Digested, String> {
    let engine = state
        .inner
        .node
        .corpus_engine
        .clone()
        .ok_or_else(|| crate::hosted_ingest::NO_INGEST.to_string())?;
    let installed = engine
        .installed_indexes()
        .await
        .map_err(|e| format!("installed corpora unread: {e}"))?;
    let mut ids: Vec<&str> = installed.iter().map(|i| i.corpus_id.as_str()).collect();
    ids.sort_unstable();
    ids.dedup();
    let (mut corpora, mut unavailable) = (Vec::new(), Vec::new());
    for id in ids {
        match crate::routes_oicp_verify::texts_digest(engine.as_ref(), id).await {
            Ok(digest) => corpora.push(CorpusTexts {
                corpus_id: id.to_string(),
                texts_digest: digest.to_hex(),
            }),
            Err(reason) => unavailable.push(Unavailable {
                corpus_id: id.to_string(),
                reason,
            }),
        }
    }
    Ok((installed, corpora, unavailable))
}

impl Identity {
    /// The boot nonce, fixed at start.
    pub fn boot(&self) -> &str {
        &self.boot
    }

    /// `held` replaced by what is served now, the generation raised when it
    /// differs. `digest` false keeps the held corpora; `served` absent keeps
    /// the held layers, and with nothing held there is nothing to raise.
    async fn settle(
        &self,
        held: &mut Option<Held>,
        state: &AppState,
        served: Option<&Served>,
        digest: bool,
    ) -> Result<(), String> {
        let Some(served) = served.or(held.as_ref().map(|h| &h.served)).cloned() else {
            return Ok(());
        };
        let (installed, corpora, unavailable) = match (digest, held.as_ref()) {
            (false, Some(h)) => (
                h.installed.clone(),
                h.corpora.clone(),
                h.unavailable.clone(),
            ),
            _ => digest_corpora(state).await?,
        };
        if held
            .as_ref()
            .is_some_and(|h| h.same(&served, &corpora, &unavailable))
        {
            if let Some(h) = held.as_mut() {
                h.installed = installed;
            }
            return Ok(());
        }
        let generation = held.as_ref().map_or(0, |h| h.generation) + 1;
        tracing::info!(
            boot = %self.boot,
            generation,
            corpora = corpora.len(),
            unavailable = unavailable.len(),
            "oicp identity: the generation raised"
        );
        *held = Some(Held {
            generation,
            served,
            installed,
            corpora,
            unavailable,
        });
        self.generation.send_replace(generation);
        Ok(())
    }

    /// The install path's raise: every corpus digested again, the
    /// generation raised when a digest, a corpus or an absence changed.
    pub async fn refresh(&self, state: &AppState) {
        let mut held = self.held.lock().await;
        if let Err(why) = self.settle(&mut held, state, None, true).await {
            tracing::warn!(%why, "oicp identity: the corpora could not be digested after an install; the report is as it was");
        }
    }

    /// What a reply served under `served`, having read `read`, names: the
    /// report that holds both, raised to one when the record holds neither.
    /// `None` when no report holds them: the corpora cannot be listed, or
    /// changed again while the reply read them (an install still writing).
    /// The reply is then named under no report, and a client keeps it for
    /// the session.
    pub async fn stamp(
        &self,
        state: &AppState,
        served: &Served,
        read: &[CorpusTexts],
    ) -> Option<ReplyIdentity> {
        let mut held = self.held.lock().await;
        let current = held
            .as_ref()
            .is_some_and(|h| h.served == *served && h.holds(read));
        if !current {
            let digest = held.as_ref().is_none_or(|h| !h.holds(read));
            if let Err(why) = self.settle(&mut held, state, Some(served), digest).await {
                tracing::warn!(%why, "oicp identity: a reply is named under no report");
                return None;
            }
        }
        let held = held.as_ref().filter(|h| h.holds(read));
        if held.is_none() {
            tracing::info!("oicp identity: the corpora changed while the reply read them; it is named under no report");
        }
        held.map(|h| ReplyIdentity {
            boot: self.boot.clone(),
            generation: h.generation,
        })
    }

    /// The record under `served`, built the first time it is asked for.
    async fn report(&self, state: &AppState, served: &Served) -> Result<Held, String> {
        let mut held = self.held.lock().await;
        if held.as_ref().is_none_or(|h| h.served != *served) {
            let digest = held.is_none();
            self.settle(&mut held, state, Some(served), digest).await?;
        }
        held.clone()
            .ok_or_else(|| "the identity report was not built".to_string())
    }

    /// Wait until the generation passes `after`, or `wait` ends.
    async fn past(&self, after: u64, wait: Duration) {
        let mut seen = self.generation.subscribe();
        let passed = seen.wait_for(|g| *g > after);
        let _ = tokio::time::timeout(wait, passed).await;
    }

    /// The report as `principal` may read it: the corpora cut to its scope.
    fn as_read(&self, state: &AppState, principal: Option<&Principal>, h: &Held) -> IdentityReport {
        let readable = readable_corpora(state, principal, &h.installed);
        let readable = |id: &String| readable.binary_search(id).is_ok();
        IdentityReport {
            boot: self.boot.clone(),
            generation: h.generation,
            contracts: CONTRACTS.iter().map(|c| c.to_string()).collect(),
            verifiers: h.served.verifiers.clone(),
            aligner: h.served.aligner.clone(),
            consulter: h.served.consulter.clone(),
            corpora: h
                .corpora
                .iter()
                .filter(|c| readable(&c.corpus_id))
                .cloned()
                .collect(),
            corpora_unavailable: h
                .unavailable
                .iter()
                .filter(|u| readable(&u.corpus_id))
                .cloned()
                .collect(),
        }
    }
}

type Refusal = (StatusCode, Json<ErrorBody>);

fn refuse(status: StatusCode, error: impl Into<String>) -> Refusal {
    (
        status,
        Json(ErrorBody {
            error: error.into(),
        }),
    )
}

/// `GET /oicp/v1/identity[?after=<generation>&boot=<boot>&wait_ms=<ms>]`.
pub async fn identity(
    State(state): State<AppState>,
    principal: Option<axum::extract::Extension<AttachedPrincipal>>,
    layers: Layers,
    Query(query): Query<IdentityQuery>,
) -> Result<Json<IdentityReport>, Refusal> {
    if state.inner.node.corpus_engine.is_none() {
        return Err(refuse(
            StatusCode::SERVICE_UNAVAILABLE,
            crate::hosted_ingest::NO_INGEST,
        ));
    }
    let principal = principal.as_ref().map(|axum::extract::Extension(p)| &p.0);
    let record = &state.inner.identity;
    let served = Served::of(&state, &layers);
    let unread = |why: String| {
        tracing::warn!(%why, "oicp identity: not reported");
        refuse(StatusCode::SERVICE_UNAVAILABLE, why)
    };
    let mut held = record.report(&state, &served).await.map_err(unread)?;
    let other_boot = query.boot.as_deref().is_some_and(|b| b != record.boot());
    if let (Some(after), false) = (query.after, other_boot) {
        if held.generation <= after {
            let wait = query
                .wait_ms
                .map_or(HELD_WAIT, Duration::from_millis)
                .min(HELD_WAIT);
            record.past(after, wait).await;
            held = record.report(&state, &served).await.map_err(unread)?;
            tracing::debug!(
                after,
                generation = held.generation,
                "oicp identity: the held read answered"
            );
        }
    }
    Ok(Json(record.as_read(&state, principal, &held)))
}
