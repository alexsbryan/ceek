// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai svrn/crates/sovereign-daemon/src/double/mod.rs@4b029d3d0
//! Campaign record (port-host): the router-spawning slice only. The rest of
//! upstream's doubles (roster members, the static roster, the address
//! transport, the recording ledger) are the mesh's — the port carries no mesh
//! (docs/LIFT_PLAN.md §0) — and return, if ever, with a row that needs them.
//!
//! The records the daemon's seeds take, built for a test that drives a
//! daemon route (pb-serve-ranks-tests-stock): roster members, a roster
//! reader, the bound router and a recording ledger. Behind `test-doubles`, so
//! a composition root's tests (sovereign-stock) build them without naming
//! commonwealth-core; the daemon's own test tree re-exports them from
//! `tests/main/common`.

use std::net::SocketAddr;
use std::time::Duration;

use axum::Router;

// ── Router spawning ─────────────────────────────────────────────

/// Bind `router` on `127.0.0.1:0` and return the bound address. The
/// listener is wired with `into_make_service_with_connect_info::<SocketAddr>()`
/// so the loopback guard middleware (which fail-closes on absent
/// ConnectInfo) sees the production listener shape.
pub async fn spawn_router(router: Router) -> SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await;
    });
    // 20ms is enough headroom on every CI box we use; the tokio
    // accept-loop is ready well before reqwest's first connect.
    tokio::time::sleep(Duration::from_millis(20)).await;
    addr
}
