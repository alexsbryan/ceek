// SPDX-License-Identifier: AGPL-3.0-or-later
//! `ceek-serve [--bind ADDR] [--data-dir DIR [--embed-model MODEL]]` — serve
//! the mounted routes on one listener.
//!
//! The bind defaults to `127.0.0.1:9842` (`CEEK_SERVE_BIND` overrides, then
//! `--bind`). The client token is `SOVEREIGN_CLIENT_TOKEN`, the variable
//! upstream's daemon reads; absent, the host serves loopback only and says
//! so.
//!
//! `--data-dir DIR` composes the corpus engine as upstream's stock binary
//! does (`sovereign-hosted-ingest`'s `hosted` calling
//! `corpus_engine::face::compose`): its `recipes/` and `indexes/` under DIR,
//! its embed, batch embed and enrichment inference over one
//! `RemoteApiProvider` at the model service (`SOVEREIGN_DAEMON_URL`), and
//! the serving seed's `local_inference` an `OpenAiPassthrough` over the same
//! provider, as upstream's daemon builds it when no distribution hands it
//! serve's (`daemon_cmd::serving_boot`). The embed model is the caller's
//! (`--embed-model`, then `CEEK_SERVE_EMBED_MODEL`); absent, start refuses
//! naming it, and so does an absent model service. The provider's one model
//! is the embed model, so a recipe whose enrichment chats asks the model
//! service for that model and is answered by it (upstream's split provider,
//! a separate chat half, is cut). Without `--data-dir` the engine is `None`,
//! reported at start, and every named corpus answers unavailable.
//!
//! `CEEK_SERVE_MODEL_LOCUS` declares where the model service serves
//! (`on_this_machine`, `another_machine`, `third_party`; OICP v0.8 §2.23), and
//! `CEEK_CONSULT_<ROLE>_LOCUS` each consult endpoint's. Unset is undeclared,
//! never read off the address; a value naming no locus, or `on_this_machine`
//! for an address off loopback, refuses the start (`served::Declared::read`).

use std::net::SocketAddr;
use std::process::ExitCode;
use std::sync::Arc;

use ceek_serve::compose::compose;
use ceek_serve::state::{node, serving, AppState, Manifest, ModelClient};

const DEFAULT_BIND: &str = "127.0.0.1:9842";

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let mut bind = std::env::var("CEEK_SERVE_BIND").unwrap_or_else(|_| DEFAULT_BIND.to_string());
    let mut data_dir: Option<std::path::PathBuf> = None;
    let mut embed_model = std::env::var("CEEK_SERVE_EMBED_MODEL")
        .ok()
        .filter(|m| !m.is_empty());
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let flag = arg.as_str();
        match flag {
            "--bind" | "--data-dir" | "--embed-model" => {
                let Some(v) = args.next() else {
                    eprintln!("ceek-serve: {flag} needs a value");
                    return ExitCode::from(2);
                };
                match flag {
                    "--bind" => bind = v,
                    "--data-dir" => data_dir = Some(v.into()),
                    _ => embed_model = Some(v),
                }
            }
            other => {
                eprintln!(
                    "ceek-serve: unknown argument {other:?}; usage: ceek-serve [--bind ADDR] [--data-dir DIR [--embed-model MODEL]]"
                );
                return ExitCode::from(2);
            }
        }
    }
    let addr: SocketAddr = match bind.parse() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("ceek-serve: bind address {bind:?}: {e}");
            return ExitCode::from(2);
        }
    };

    let token: Option<Arc<str>> = std::env::var("SOVEREIGN_CLIENT_TOKEN")
        .ok()
        .filter(|t| !t.is_empty())
        .map(Arc::from);
    if token.is_none() {
        tracing::warn!("ceek-serve: SOVEREIGN_CLIENT_TOKEN unset — serving loopback callers only");
    }
    let models = match ModelClient::resolve() {
        Ok(models) => models,
        Err(why) => {
            eprintln!("ceek-serve: {why}");
            return ExitCode::from(2);
        }
    };
    // OICP v0.8 §2.23: consult's endpoints are declared as the model
    // service is, and a contradiction refuses the start the same way.
    if let Err(why) = ceek_serve::routes_oicp_verify::consult_route::declared_loci() {
        eprintln!("ceek-serve: {why}");
        return ExitCode::from(2);
    }
    tracing::info!(locus = ?models.locus.locus(), "ceek-serve: the model service's declared locus");
    match &models.base {
        Ok(base) => tracing::info!(%base, "ceek-serve: model service"),
        Err(why) => tracing::warn!(%why, "ceek-serve: no model service"),
    }
    let manifest = Manifest::this_host(ceek_serve::MOUNTS);
    let (engine, serving_seed) = match data_dir {
        None => {
            tracing::warn!(
                "ceek-serve: no --data-dir, no corpus engine attached (every named corpus answers unavailable)"
            );
            (None, serving::ServingSeed::default())
        }
        Some(dir) => {
            let Some(embed_model) = embed_model else {
                eprintln!(
                    "ceek-serve: --data-dir needs the embed model named: --embed-model MODEL or CEEK_SERVE_EMBED_MODEL"
                );
                return ExitCode::from(2);
            };
            let base = match &models.base {
                Ok(base) => base.clone(),
                Err(why) => {
                    eprintln!("ceek-serve: --data-dir needs the model service: {why}");
                    return ExitCode::from(1);
                }
            };
            match compose(dir, &base, embed_model, &manifest.name, models.locus).await {
                Ok(composed) => composed,
                Err(why) => {
                    eprintln!("ceek-serve: {why}");
                    return ExitCode::from(1);
                }
            }
        }
    };
    let state = AppState::assemble(
        engine,
        models,
        manifest,
        serving_seed,
        node::NodeSeed {
            client_token: token,
            // Single-user: no corpus resolver, and identifier lookups leave
            // through the egress boundary (`records_by_identifier::web`).
            corpus_principal: None,
            record_fetch: None,
        },
    );

    let listener = match host_kit::shell::bind_with_retry(addr, "ceek-serve").await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("ceek-serve: bind {addr}: {e}");
            return ExitCode::from(1);
        }
    };
    // `host_kit::shell::serve` takes `RouteBundle`s, which admit routes one
    // path at a time; the lifted routers are whole `Router`s, so this is
    // the same serve the shell does — ConnectInfo on every connection, which
    // the loopback guard and the token layer read — over the one router.
    tracing::info!(%addr, mounts = ?ceek_serve::MOUNTS, "ceek-serve: serving");
    let app = ceek_serve::router(&state).into_make_service_with_connect_info::<SocketAddr>();
    let served = axum::serve(listener, app)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await;
    match served {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("ceek-serve: serve {addr}: {e}");
            ExitCode::from(1)
        }
    }
}
