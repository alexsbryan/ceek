// SPDX-License-Identifier: AGPL-3.0-or-later
//! Who may use the door over HTTP (docs/UI_LAYER_SPEC.md §6).
//!
//! The ported framing (`host_kit::mcp::http`) answers only a local process:
//! a loopback peer, addressed by a loopback name, sent by no web page of
//! another origin (`host_kit::locality`). A chat app in a container is not
//! one. On podman's default network (pasta) its request arrives from the
//! host's own LAN address, addressed to `host.containers.internal`
//! (observed 2026-12-04: peer 192.168.1.12, `locality = Remote`), and a door
//! bound to 127.0.0.1 is not reachable from it at all.
//!
//! So the door has one more way in: the token. With `--token-file`, a
//! request that is not local but carries `Authorization: Bearer <token>` is
//! trusted as a local process and handed to the framing as one. A page of
//! another origin is refused whatever it carries; a page cannot send the
//! header cross-origin anyway without a preflight the door never answers.
//! A door may listen off loopback only with a token, because there any
//! process that can reach the address can reach the door. No accounts: the
//! token is one secret in one file, the operator's to hand to the chat app
//! (AGENTS rule 7).

use std::io::Write;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::extract::{ConnectInfo, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use host_kit::locality::RequestLocality;

/// The door's token and the file it came from (named in refusals, so the
/// person knows where to look).
pub struct DoorToken {
    pub secret: String,
    pub file: PathBuf,
}

/// Read the token from `file`, or make one there when the file does not
/// exist: 32 random bytes as hex, written owner-only. An empty file is
/// refused, never read as "no token" (rule 8).
pub fn load_or_create(file: &Path) -> Result<(DoorToken, bool), String> {
    match std::fs::read_to_string(file) {
        Ok(text) => {
            let secret = text.trim().to_string();
            if secret.len() < 16 {
                return Err(format!(
                    "the token in {} is shorter than 16 characters; delete the file to have one made",
                    file.display()
                ));
            }
            Ok((
                DoorToken {
                    secret,
                    file: file.to_path_buf(),
                },
                false,
            ))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let secret = random_hex(32)?;
            let mut out = std::fs::OpenOptions::new();
            out.write(true).create_new(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut out, 0o600);
            let mut f = out
                .open(file)
                .map_err(|e| format!("cannot write the token to {}: {e}", file.display()))?;
            writeln!(f, "{secret}").map_err(|e| format!("write {}: {e}", file.display()))?;
            Ok((
                DoorToken {
                    secret,
                    file: file.to_path_buf(),
                },
                true,
            ))
        }
        Err(e) => Err(format!(
            "cannot read the token file {}: {e}",
            file.display()
        )),
    }
}

/// `n` random bytes as hex, from the kernel.
pub fn random_hex(n: usize) -> Result<String, String> {
    let mut bytes = vec![0u8; n];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| std::io::Read::read_exact(&mut f, &mut bytes))
        .map_err(|e| format!("no randomness (/dev/urandom): {e}"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// Equal without an early exit, so the time taken says nothing about how
/// much of a guess was right.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Whether the request carries the door's token.
fn carries(req: &Request, token: &DoorToken) -> bool {
    req.headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .is_some_and(|given| same(given.trim().as_bytes(), token.secret.as_bytes()))
}

/// The guard in front of every route. A local process passes untouched. A
/// request that is not local and carries the token is passed on as local:
/// its peer becomes loopback and its `Host` names loopback, which is what the
/// framing reads to trust it. Anything else not local is refused here,
/// saying how to get in.
pub async fn guard(
    State(token): State<Option<Arc<DoorToken>>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    mut req: Request,
    next: Next,
) -> Response {
    let at = RequestLocality::of(&peer, req.headers());
    if at.is_local() {
        return next.run(req).await;
    }
    // A receipt page is opened by the person's browser from a link in their
    // chat app, so it arrives as another site's navigation. It is passed: the
    // bare page holds nothing, and a kept receipt is reached only by its
    // random id, which only the answer that carries the link knows.
    if req.method() == axum::http::Method::GET && req.uri().path().starts_with("/receipt") {
        return next.run(req).await;
    }
    if let RequestLocality::CrossOrigin(origin) = &at {
        tracing::debug!(%peer, %origin, "door: refused, a page of another origin");
        return host_kit::locality::cross_origin_refusal(origin);
    }
    let Some(token) = token else {
        tracing::debug!(%peer, locality = ?at, "door: refused, not local and no token configured");
        return refuse(
            "this door answers only processes on this machine; start it with --token-file to let a \
             chat app in a container or elsewhere in",
        );
    };
    if !carries(&req, &token) {
        tracing::debug!(%peer, locality = ?at, "door: refused, not local and no valid token");
        return refuse(&format!(
            "this door needs its token: send `Authorization: Bearer <token>`, the token being the \
             contents of {} on the machine the door runs on",
            token.file.display()
        ));
    }
    tracing::debug!(%peer, locality = ?at, "door: admitted by token");
    req.extensions_mut().insert(ConnectInfo(SocketAddr::from((
        Ipv4Addr::LOCALHOST,
        peer.port(),
    ))));
    req.headers_mut()
        .insert(header::HOST, HeaderValue::from_static("localhost"));
    req.extensions_mut()
        .insert(host_kit::mcp::http::McpCaller("door-token".to_string()));
    next.run(req).await
}

fn refuse(why: &str) -> Response {
    (
        StatusCode::UNAUTHORIZED,
        axum::Json(serde_json::json!({
            "jsonrpc": "2.0", "id": null, "error": { "code": -32001, "message": why }
        })),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_is_exact() {
        assert!(same(b"abc", b"abc"));
        assert!(!same(b"abc", b"abd"));
        assert!(!same(b"abc", b"abcd"));
        assert!(!same(b"", b"a"));
    }

    /// The guard over a route that answers 200 when the framing would trust
    /// the request it was handed as local, and 418 when it would not.
    async fn through(token: Option<&str>, peer: &str, headers: &[(&str, &str)]) -> StatusCode {
        use tower::ServiceExt;
        let token = token.map(|s| {
            Arc::new(DoorToken {
                secret: s.to_string(),
                file: PathBuf::from("/door.token"),
            })
        });
        let app = axum::Router::new()
            .route(
                "/mcp",
                axum::routing::post(
                    |ConnectInfo(peer): ConnectInfo<SocketAddr>, h: axum::http::HeaderMap| async move {
                        if RequestLocality::of(&peer, &h).is_local() {
                            StatusCode::OK
                        } else {
                            StatusCode::IM_A_TEAPOT
                        }
                    },
                ),
            )
            .layer(axum::middleware::from_fn_with_state(token, guard));
        let mut req = axum::http::Request::post("/mcp");
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        let mut req = req.body(axum::body::Body::empty()).unwrap();
        req.extensions_mut()
            .insert(ConnectInfo(peer.parse::<SocketAddr>().unwrap()));
        app.oneshot(req).await.unwrap().status()
    }

    #[tokio::test]
    async fn the_guard_admits_local_or_token_and_never_a_page() {
        const T: &str = "0123456789abcdef0123";
        let bearer = format!("Bearer {T}");
        let host = ("host", "host.containers.internal:8790");
        // A process on this machine needs nothing.
        assert_eq!(
            through(None, "127.0.0.1:5000", &[("host", "127.0.0.1:8790")]).await,
            StatusCode::OK
        );
        // Not local, no token configured: refused here, saying how to get in.
        assert_eq!(
            through(None, "192.168.1.12:5000", &[host]).await,
            StatusCode::UNAUTHORIZED
        );
        // Not local, token configured: only the exact token passes, and the
        // framing then reads the request as local.
        assert_eq!(
            through(Some(T), "192.168.1.12:5000", &[host]).await,
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            through(
                Some(T),
                "192.168.1.12:5000",
                &[host, ("authorization", "Bearer 0123456789abcdef0124")]
            )
            .await,
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            through(
                Some(T),
                "192.168.1.12:5000",
                &[host, ("authorization", &bearer)]
            )
            .await,
            StatusCode::OK
        );
        // A loopback peer addressed by another name (pasta forwarding, a
        // rebinding page) is not local either.
        assert_eq!(
            through(Some(T), "127.0.0.1:5000", &[host]).await,
            StatusCode::UNAUTHORIZED
        );
        // A page of another origin is refused even holding the token.
        assert_eq!(
            through(
                Some(T),
                "127.0.0.1:5000",
                &[
                    ("host", "127.0.0.1:8790"),
                    ("origin", "https://evil.example"),
                    ("authorization", &bearer)
                ]
            )
            .await,
            StatusCode::FORBIDDEN
        );
    }

    /// A receipt link clicked in a chat app arrives as another site's
    /// navigation, with no token: the page is served. Anything else from that
    /// site is not.
    #[tokio::test]
    async fn a_receipt_link_opens_from_another_site() {
        use tower::ServiceExt;
        let token = Some(Arc::new(DoorToken {
            secret: "0123456789abcdef0123".to_string(),
            file: PathBuf::from("/door.token"),
        }));
        let app = axum::Router::new()
            .route("/receipt/{id}", axum::routing::get(|| async { "page" }))
            .route("/mcp", axum::routing::post(|| async { "mcp" }))
            .layer(axum::middleware::from_fn_with_state(token, guard));
        let send = |method: &str, path: &str| {
            let mut req = axum::http::Request::builder()
                .method(method)
                .uri(path)
                .header("host", "127.0.0.1:8790")
                .header("sec-fetch-site", "cross-site")
                .body(axum::body::Body::empty())
                .unwrap();
            req.extensions_mut()
                .insert(ConnectInfo("127.0.0.1:5000".parse::<SocketAddr>().unwrap()));
            app.clone().oneshot(req)
        };
        assert_eq!(
            send("GET", "/receipt/abc").await.unwrap().status(),
            StatusCode::OK
        );
        assert_eq!(
            send("POST", "/mcp").await.unwrap().status(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            send("POST", "/receipt/abc").await.unwrap().status(),
            StatusCode::FORBIDDEN
        );
    }

    #[test]
    fn a_token_is_made_once_and_read_back() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("door.token");
        let (made, created) = load_or_create(&file).unwrap();
        assert!(created);
        assert_eq!(made.secret.len(), 64);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let (read, created) = load_or_create(&file).unwrap();
        assert!(!created);
        assert_eq!(read.secret, made.secret);
        std::fs::write(&file, "short\n").unwrap();
        assert!(load_or_create(&file).is_err());
    }
}
