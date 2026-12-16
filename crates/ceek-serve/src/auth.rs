// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local-token auth, in place of upstream sovereign-daemon's `client_auth`
//! layer (`svrn/crates/sovereign-daemon/src/client_auth.rs`@4b029d3d0).
//! Campaign code, not a lift: upstream's layer resolves a principal across
//! guests, named client tokens, mesh peers and the owner; ceek-serve has one
//! member and one token, so this keeps upstream's default policy only:
//!
//! - a caller on this machine (`RequestLocality::Local`) is admitted —
//!   upstream's `ClientAuthPolicy::default()`, `trust_loopback: true`;
//! - any other caller must present `Authorization: Bearer <token>` equal to
//!   the state's client token, or is a 401 naming that;
//! - no token configured: a non-loopback caller is refused (fail closed, as
//!   upstream's `NodeSeed::client_token` doc says of `None`);
//! - `ConnectInfo` absent is upstream's 500 "listener misconfigured".
//!
//! The paths upstream exempts (`AUTH_EXEMPT_PATHS`) are exempt here too.
//!
//! Like upstream's layer it resolves the caller once and attaches it as
//! [`AttachedPrincipal`] for the handlers (the OICP read surface keys what a
//! caller may read on it: `oicp_evidence::readable_corpora`). Of upstream's
//! arms (`client_principal::principal_for`) the port has three: a bearer is a
//! [`Principal::RemoteClient`] by its fingerprint; a local caller naming
//! itself in `X-Principal` is a [`Principal::LocalOwner`]; anything else is
//! [`Principal::Anonymous`]. Guests, mesh members and named credentials are
//! the mesh's and on-prem's, and are never resolved here.

use std::net::SocketAddr;

use axum::extract::{ConnectInfo, Request, State};
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use host_kit::locality::RequestLocality;
use sovereign_contracts::principal::{AttachedPrincipal, Principal};

use crate::state::AppState;

/// Upstream `client_auth::AUTH_EXEMPT_PATHS`, verbatim.
pub const AUTH_EXEMPT_PATHS: &[&str] = &["/status", "/oicp/v1/capabilities", "/health"];

/// Wrap `router` in the local-token layer over `state`'s token.
pub fn behind(router: Router, state: &AppState) -> Router {
    router.layer(axum::middleware::from_fn_with_state(
        state.clone(),
        local_token_layer,
    ))
}

/// Upstream `client_principal::PRINCIPAL_HEADER`.
pub const PRINCIPAL_HEADER: &str = "x-principal";

/// Upstream `client_principal::MAX_DECLARED_PRINCIPAL_LEN`.
const MAX_DECLARED_PRINCIPAL_LEN: usize = 128;

/// Upstream `client_principal::fingerprint`: a principal is a log field, so
/// a secret is keyed by its hash, never itself.
fn fingerprint(secret: &str) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    secret.hash(&mut h);
    format!("{:016x}", h.finish())
}

/// The caller, by upstream's arm order for the arms the port has: a bearer
/// first, then a local caller's declared name, else anonymous.
fn principal_of(headers: &axum::http::HeaderMap, local: bool) -> Principal {
    if let Some(token) = presented_bearer(headers) {
        return Principal::RemoteClient {
            credential: fingerprint(token),
        };
    }
    if local {
        if let Some(declared) = headers
            .get(PRINCIPAL_HEADER)
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            let name = if declared.len() > MAX_DECLARED_PRINCIPAL_LEN {
                fingerprint(declared)
            } else {
                declared.to_string()
            };
            return Principal::LocalOwner {
                sub_identity: Some(name),
            };
        }
    }
    Principal::Anonymous
}

fn presented_bearer(headers: &axum::http::HeaderMap) -> Option<&str> {
    headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
}

pub async fn local_token_layer(
    State(state): State<AppState>,
    mut request: Request,
    next: Next,
) -> Response {
    let Some(peer) = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0)
    else {
        tracing::error!(
            path = %request.uri().path(),
            "local_token: no ConnectInfo on request — check listener wiring \
             (into_make_service_with_connect_info)"
        );
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({
                "error": "listener misconfigured: missing connect_info"
            })),
        )
            .into_response();
    };
    let local = matches!(
        RequestLocality::of(&peer, request.headers()),
        RequestLocality::Local
    );
    let principal = principal_of(request.headers(), local);
    tracing::debug!(principal = %principal.label(), path = %request.uri().path(), "local_token: caller");
    request
        .extensions_mut()
        .insert(AttachedPrincipal(principal));
    if AUTH_EXEMPT_PATHS.contains(&request.uri().path()) || local {
        return next.run(request).await;
    }
    let presented = presented_bearer(request.headers());
    match (state.client_token(), presented) {
        (Some(want), Some(got)) if want == got => next.run(request).await,
        (None, _) => (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({
                "error": "no client token is configured: this host serves loopback only"
            })),
        )
            .into_response(),
        (Some(_), _) => (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "error": "a valid client bearer token is required" })),
        )
            .into_response(),
    }
}
