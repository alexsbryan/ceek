// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai svrn/crates/sovereign-daemon/src/server.rs@4b029d3d0
//! Campaign record (port-corpus-routes): `client_router` only, over the
//! routes the port lifts, behind the port's local-token layer
//! ([`crate::auth`], in place of `client_auth`). Upstream's other mounts —
//! inference, completions, the Ollama shim, served kinds, status, the
//! operator credential routes, the rail and the guest door — and the
//! surface split (`ClientSurface`), the admission and fairness gates and
//! `internal_router` are the mesh's or the desktop's (docs/LIFT_PLAN.md §0),
//! and are not lifted. A route lands here with the row that lifts it.

use axum::routing::{get, post};
use axum::Router;
use host_kit::shell::BodyLimits;

use crate::routes_knowledge;
use crate::routes_oicp;
use crate::routes_oicp_ingest;
use crate::state::AppState;

/// Explicit request-body ceiling for both API surfaces. Makes the bound
/// intentional and tunable instead of relying on axum's implicit ~2 MB default
/// (which a framework bump could silently change). 8 MB gives headroom for
/// long-context chat bodies and gossip/app-state snapshots on a low-double-digit
/// mesh while still hard-bounding per-request memory. Large model/index
/// distribution streams over GET *responses*, not these request bodies, so it
/// is unaffected by this cap.
///
/// The value lives in `sovereign-peer-wire` upstream (the gossip sender
/// pushes against it); the port has no peer wire, so it is spelled here at
/// that crate's value (`shared/crates/sovereign-peer-wire/src/lib.rs:31`).
pub const MAX_REQUEST_BODY_BYTES: usize = 8 * 1024 * 1024;

/// Slow-loris guard: cap how long a client may take to deliver a request body.
/// Bounds a connection that dribbles bytes to hold resources open. Applies to
/// the REQUEST body only — streaming chat *responses* are unaffected, and an
/// 8 MB body uploads well within this on any real link.
const REQUEST_BODY_READ_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// Build the client-facing API router (port 9741) for the daemon's own
/// listener, which trusts a loopback caller.
pub fn client_router(state: AppState) -> Router {
    let general: Router<AppState> = Router::new()
        // Knowledge search endpoint.
        .route(
            "/v1/knowledge/search",
            post(routes_knowledge::knowledge_search),
        )
        // OICP capability manifest.
        .route("/oicp/v1/capabilities", get(routes_oicp::capabilities))
        // OICP v0.4 §5 ingest extension: install a corpus by recipe id,
        // poll coarse progress, and dry-run a recipe. Protocol DTOs only
        // (no `corpus_engine` types on the wire); advertised in the
        // manifest's `knowledge.ingest` when a corpus engine is wired.
        // Covered by the outer `client_auth` layer like the rest of :9741.
        // OICP v0.6 §2.12: install reads to its own, stated bound, past
        // the surface's `MAX_REQUEST_BODY_BYTES` below; the innermost
        // `DefaultBodyLimit` is the one a body is read against.
        .route(
            "/oicp/v1/corpus/install",
            post(routes_oicp_ingest::corpus_install).layer(axum::extract::DefaultBodyLimit::max(
                routes_oicp_ingest::MAX_INSTALL_BYTES,
            )),
        )
        .route(
            "/oicp/v1/corpus/progress",
            get(routes_oicp_ingest::corpus_progress),
        )
        .route(
            "/oicp/v1/recipe/test",
            post(routes_oicp_ingest::recipe_test),
        )
        // OICP v0.5 §2.2: a stored text, read by its name. Advertised as
        // `knowledge.evidence.text_endpoint` with `evidence:text`.
        .route(
            "/oicp/v1/text/{text_sha256}",
            get(crate::routes_oicp_text::text),
        )
        // OICP v0.5 §2.3: align a quotation against the stored texts the
        // caller may read. Advertised as `evidence:align` beside
        // `knowledge.evidence.align_endpoint` (`routes_oicp`).
        .route("/oicp/v1/align", post(crate::routes_oicp_align::align))
        // OICP v0.8 §2.21: the identity report, and its change as a held
        // read. Advertised as `evidence:identity` beside
        // `knowledge.evidence.identity_endpoint` (`routes_oicp`).
        .route(
            crate::routes_oicp_identity::IDENTITY_ENDPOINT,
            get(crate::routes_oicp_identity::identity),
        )
        // zoracite order c7-interlocutor, I2: the librarian.
        .route(
            oicp_types::consult::CONSULT_ENDPOINT,
            post(crate::routes_oicp_verify::consult_route::consult),
        )
        // OICP v0.6 §2.6: judge a unit claim by claim against the same
        // texts. Advertised as `evidence:verify` beside
        // `knowledge.evidence.verify_endpoint`; its checker tier reads the
        // `VerifyJudge` the operator listener layers on (`client_surface`).
        .route(
            crate::routes_oicp_verify::VERIFY_ENDPOINT,
            post(crate::routes_oicp_verify::verify),
        )
        .route(
            crate::routes_oicp_verify_journal::VERIFY_CORRECTION_ENDPOINT,
            post(crate::routes_oicp_verify_journal::verify_correction),
        );

    // OUTERMOST layer: the credential check. Wraps the whole client surface
    // (including the per-route admission gates), so authentication runs
    // BEFORE load-shedding and before any handler work. See
    // `crate::auth`.
    crate::auth::behind(general.with_state(state.clone()), &state)
        // Outermost frontdoor: bound request-body size + slow-dribble time
        // before any handler or auth work runs.
        .body_limits(MAX_REQUEST_BODY_BYTES, REQUEST_BODY_READ_TIMEOUT)
}
