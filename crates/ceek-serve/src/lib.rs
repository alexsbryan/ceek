// SPDX-License-Identifier: AGPL-3.0-or-later
//! ceek-serve — the small host the step-one routes serve from
//! (docs/LIFT_PLAN.md §0): upstream sovereign-daemon's handlers for those
//! routes, mounted over the slim [`state::AppState`], behind local-token
//! auth ([`auth`]), with no mesh peers. Inference stays svrn's, over HTTP.
//!
//! Mounted so far (port-host): `research_http`, the DR's job surface,
//! lifted into sovereign-core by lift-dr and re-exported here at the path
//! upstream's tests import it from (`sovereign_daemon::research_http`).
//!
//! port-corpus-routes: [`server::client_router`] and the corpus routes it
//! mounts, with the evidence hub ([`oicp_evidence`]), the sentence index
//! and records-by-identifier they read, lifted from sovereign-daemon at
//! their upstream module names; the capabilities manifest
//! ([`routes_oicp`]), install, progress and recipe test
//! ([`routes_oicp_ingest`] over [`routes_internal`]'s install path), the
//! stored text ([`routes_oicp_text`]) and align ([`routes_oicp_align`]).
//!
//! port-evidence-routes: verify ([`routes_oicp_verify`]) and its correction
//! route ([`routes_oicp_verify_journal`]), and the opinion rule at its door
//! ([`routes_oicp_verify_opinion`]).
//!
//! zoracite order c3-proof, row P2a: [`prove`], the deterministic half of
//! verify's `judge/prove` rung, deciding from recorded model calls with the
//! OICP v0.7 proof.
//!
//! Row P2b: the instrument's model calls ([`prove_calls`]) through a Z.ai
//! backend of this repository's own (`oicp_client::zai`), and the rung on
//! verify's `judge` tier ([`routes_oicp_verify_prove`]).
//!
//! zoracite order c5-facts, row F1: [`falsify`], the falsifier line as
//! `judge/falsify`, its passages cut by [`falsify_split`].

pub mod auth;
pub mod compose;
pub mod consult;
#[cfg(feature = "test-doubles")]
pub mod double;
pub mod evidence_scope;
pub mod falsify;
pub mod falsify_split;
pub mod hosted_ingest;
pub mod ingest_plugins;
pub mod oicp_evidence;
pub mod prove;
pub mod prove_calls;
pub mod query_vectors;
pub mod records_by_identifier;
pub mod routes_internal;
pub mod routes_knowledge;
pub mod routes_knowledge_sentences;
pub mod routes_oicp;
pub mod routes_oicp_align;
pub mod routes_oicp_identity;
pub mod routes_oicp_ingest;
pub mod routes_oicp_text;
pub mod routes_oicp_verify;
pub mod routes_oicp_verify_journal;
pub mod routes_oicp_verify_opinion;
pub mod routes_oicp_verify_prove;
pub mod search_stage;
pub mod sentence_index;
pub mod served;
pub mod server;
pub mod state;

pub use sovereign_core::research_http;

use axum::Router;

use crate::state::AppState;

/// The route families this host mounts, in mount order — the manifest's
/// `mounts` and the startup trace name the same list.
pub const MOUNTS: &[&str] = &["research_http", "client_router"];

/// The host's router: every mounted family, behind the local-token layer.
/// `research_router()` takes no state (upstream daemon.rs mounts it the
/// same way: `launch::prepare` resolves the daemon endpoint and models
/// itself) and seals itself with `localhost_only()`; the client router
/// carries its own token layer, as upstream's does.
///
/// Verify's checker judge and its journal go on the client router before
/// the merge, as upstream's operator listener layers them
/// (`client_surface::operator_listener_router`): a layer wraps only the
/// routes present when it is applied. The judge is a model client
/// ([`state::ModelClient::verify_judge`]); with none, `checker` answers
/// `no checker`, by name.
pub fn router(state: &AppState) -> Router {
    let research = Router::new().merge(research_http::research_router());
    let mut client = server::client_router(state.clone());
    match state.inner.models.verify_judge() {
        Ok(judge) => {
            tracing::debug!("ceek-serve: verify's checker judges with the model service");
            client = client.layer(axum::Extension(judge));
        }
        Err(why) => tracing::info!(%why, "ceek-serve: verify's checker tier answers `no checker`"),
    }
    // judge/prove's model calls (Z.ai, recorded): without them the
    // `judge` tier and `evidence:verify_proofs` are not offered.
    match routes_oicp_verify_prove::Prover::from_env() {
        Ok(prover) => {
            tracing::info!(prover = %prover.identity(), "ceek-serve: verify's judge tier proves");
            client = client.layer(axum::Extension(prover));
        }
        Err(why) => tracing::info!(%why, "ceek-serve: verify's judge tier is not offered"),
    }
    // consult's models (zoracite order c7-interlocutor, I2): configuration,
    // never a default; without them `consult` is not offered.
    match routes_oicp_verify::consult_route::Consulting::from_env() {
        Ok(consulting) => {
            tracing::info!(consulter = %consulting.identity(), "ceek-serve: consult is offered");
            client = client.layer(axum::Extension(consulting));
        }
        Err(why) => tracing::info!(%why, "ceek-serve: consult is not offered"),
    }
    client = client.layer(axum::Extension(routes_oicp_verify::VerifyJournal(
        sovereign_contracts::types::journal_dir(),
    )));
    auth::behind(research, state).merge(client)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{node, serving, Manifest, ModelClient};

    /// The host router serves the research family through the token layer:
    /// a loopback caller with no token reaches `/v1/research/capabilities`
    /// (200 with the launcher's answer, whatever this machine's config
    /// says), and a path no family mounts is axum's 404, not a 401.
    #[tokio::test]
    async fn the_research_family_is_mounted_behind_the_token_layer() {
        let state = AppState::assemble(
            None,
            ModelClient::at("http://127.0.0.1:1"),
            Manifest::this_host(MOUNTS),
            serving::ServingSeed::default(),
            node::NodeSeed::default(),
        );
        let addr = crate::double::spawn_router(router(&state)).await;
        let caps = reqwest::get(format!("http://{addr}/v1/research/capabilities"))
            .await
            .unwrap();
        assert_eq!(caps.status(), 200);
        let caps: research_http::ResearchCapabilities = caps.json().await.unwrap();
        assert!(caps.error.is_some() || !caps.flags.is_empty(), "{caps:?}");
        let none = reqwest::get(format!("http://{addr}/oicp/v1/search"))
            .await
            .unwrap();
        assert_eq!(none.status(), 404);
    }
}
