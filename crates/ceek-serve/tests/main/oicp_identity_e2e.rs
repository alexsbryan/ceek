// SPDX-License-Identifier: AGPL-3.0-or-later
//! `GET /oicp/v1/identity` (OICP v0.8 §2.21, `evidence:identity`; order
//! cec-p1-contract, row cec-p1-identity), end to end with the network down.
//!
//! The law: every verify reply at every tier, every align reply and every
//! consult reply names, by `identity`, a report whose `verifier`, `aligner`,
//! `consulter` and `texts_digest` are byte-equal to the reply's own; two
//! reads at one generation are byte-identical; and an install that changes
//! a corpus's texts raises the generation, answering a held read with the
//! new digest.
//!
//! The library is falsify's harbour ledger, so the judge tier's falsifier
//! replays its recorded answers (`fixtures/falsify/harbour.answers.jsonl`);
//! the checker judges with a double; consult's stores
//! (`fixtures/consult`) hold nothing for this library, so its calls fail
//! and its steps are named unread, which leaves the reply and its
//! `consulter` as they are.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode};
use ceek_serve::consult::host::Host;
use ceek_serve::routes_oicp_verify::consult_route::Consulting;
use ceek_serve::routes_oicp_verify::VerifyJudge;
use ceek_serve::routes_oicp_verify_prove::Prover;
use ceek_serve::served::Declared;
use ceek_serve::server::client_router;
use ceek_serve::state::AppState;
use corpus_index::corpus::{recipe_sha256, Corpus};
use corpus_index::ingest_port::daemon::{IngestResult, PreparedInstall};
use futures::Stream;
use kernel_types::NodeId;
use oicp_client::zai::{Endpoint, Zai};
use oicp_types::consult::ConsultResponse;
use oicp_types::evidence::{AlignResponse, IdentityReport};
use oicp_types::verify::{VerifyResponse, VerifyTier};
use sovereign_core::traits::InferenceProvider;
use sovereign_core::types::{CompletionRequest, CompletionResponse, ProviderCapabilities};
use tower::ServiceExt;

use crate::common::concept_embedder::{sentences_indexed, state_with_concepts};
use crate::common::fixture_library::{digest_of, install, Doc};

const CORPUS: &str = "identity-harbour";
const LEDGER: &str = "The harbour ledger of the port was kept by the harbour master, who recorded every sailing and every ferry that left the port.\n\n\
The ferry master blamed the tide tables for the delays. He said the tables were wrong at the turn of the tide, and that no ferry could keep to them.\n\n\
The lighthouse keepers were paid by the harbour board, and the gulls nested on the breakwater all through the spring.\n";
const CLAIM: &str = "The ferry master blamed the tide tables for the delays on Tuesday.";
const QUOTE: &str = "The ferry master blamed the tide tables for the delays.";
const NOTE: &str = "## The delays\n\nThe ferry delays came from the tide tables.\n";

/// Answers "not supported" to every passage, under a model name of its own.
struct Doubting;

#[async_trait::async_trait]
impl InferenceProvider for Doubting {
    async fn complete(
        &self,
        _r: &CompletionRequest,
    ) -> sovereign_core::error::Result<CompletionResponse> {
        Ok(serde_json::from_value(serde_json::json!({
            "text": r#"{"A":0.1,"B":0.9}"#,
            "tokens_used": 1,
            "model_id": "doubting-judge",
            "latency_ms": 0,
        }))
        .expect("a completion response"))
    }

    async fn complete_stream(
        &self,
        _r: &CompletionRequest,
    ) -> sovereign_core::error::Result<
        Pin<Box<dyn Stream<Item = sovereign_core::error::Result<String>> + Send>>,
    > {
        unimplemented!("the judge never streams")
    }

    async fn embed(&self, _i: &str) -> sovereign_core::error::Result<Vec<f32>> {
        unimplemented!("the judge never embeds")
    }

    fn capabilities(&self) -> ProviderCapabilities {
        unimplemented!()
    }

    fn model_id_for(&self, _speed: sovereign_core::types::Speed) -> String {
        "doubting-judge".into()
    }
}

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// consult over its recorded stores, which hold nothing for this library.
fn consulting() -> Consulting {
    let endpoint = |url: &str, model: &str| Endpoint {
        url: url.into(),
        model: model.into(),
        max_concurrency: 4,
        isaura: None,
    };
    let store = |role: &str| fixtures().join("consult").join(format!("{role}.jsonl"));
    let cheap = Arc::new(
        Zai::at(
            endpoint(oicp_client::zai::URL, oicp_client::zai::MODEL),
            &store("cheap"),
            None,
        )
        .unwrap(),
    );
    let reader = endpoint(
        "https://api.deepseek.com/chat/completions",
        "deepseek-flash",
    );
    Consulting {
        cheap: cheap.clone(),
        reader: Arc::new(Zai::at(reader, &store("reader"), None).unwrap()),
        second: cheap,
        in_flight: ceek_serve::consult::IN_FLIGHT,
        host: Host::default(),
        plan: None,
        loci: Default::default(),
        flights: Default::default(),
    }
}

/// The host over the ledger, with every layer a reply can be served under:
/// the checker's model, the prover (the judge tier) and the consulter.
async fn harbour() -> (tempfile::TempDir, AppState, axum::Router) {
    let tmp = tempfile::tempdir().unwrap();
    let indexes = tmp.path().join("indexes");
    std::fs::create_dir_all(&indexes).unwrap();
    let ledger = Doc {
        name: "harbour-ledger".into(),
        metadata: None,
        text: LEDGER.into(),
    };
    install(&indexes, CORPUS, &[ledger], true).await;
    let state = state_with_concepts(indexes).await;
    sentences_indexed(&state, CORPUS).await;
    let zai = Zai::replay(&fixtures().join("falsify/harbour.answers.jsonl")).unwrap();
    let router = client_router(state.clone())
        .layer(axum::Extension(VerifyJudge(
            Arc::new(Doubting),
            Declared::UNDECLARED,
        )))
        .layer(axum::Extension(Prover(Arc::new(zai))))
        .layer(axum::Extension(consulting()));
    (tmp, state, router)
}

/// One request from loopback: the status and the body's bytes.
async fn call(
    router: axum::Router,
    method: &str,
    path: &str,
    body: Option<serde_json::Value>,
) -> (StatusCode, Vec<u8>) {
    let mut req = Request::builder()
        .method(method)
        .uri(path)
        .header("host", "127.0.0.1:9741")
        .header("content-type", "application/json")
        .body(body.map_or_else(Body::empty, |b| Body::from(b.to_string())))
        .unwrap();
    let addr: SocketAddr = "127.0.0.1:55011".parse().unwrap();
    req.extensions_mut().insert(ConnectInfo(addr));
    let resp = router.oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), 1 << 22)
        .await
        .unwrap();
    (status, bytes.to_vec())
}

/// `GET {identity_endpoint}{query}`: the report and its bytes.
async fn report(router: axum::Router, query: &str) -> (IdentityReport, Vec<u8>) {
    let (status, bytes) = call(router, "GET", &format!("/oicp/v1/identity{query}"), None).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    let report = serde_json::from_slice(&bytes)
        .unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&bytes)));
    (report, bytes)
}

/// A POST whose reply decodes as `T`.
async fn post<T: serde::de::DeserializeOwned>(
    router: axum::Router,
    path: &str,
    body: serde_json::Value,
) -> T {
    let (status, bytes) = call(router, "POST", path, Some(body)).await;
    let text = String::from_utf8_lossy(&bytes);
    assert_eq!(status, StatusCode::OK, "{path}: {text}");
    serde_json::from_slice(&bytes).unwrap_or_else(|e| panic!("{path}: {e}: {text}"))
}

/// The law, over every tier on the library: each reply names the report it
/// was served under, and the report states byte for byte what the reply
/// names. Nothing changes between the reads, so the generation does not
/// move and both reads are the same bytes.
#[tokio::test]
async fn every_reply_names_a_report_that_states_what_it_names() {
    let (_tmp, _state, router) = harbour().await;
    let (r, first) = report(router.clone(), "").await;
    assert!(r.contracts.iter().any(|c| c == "oicp-v0.8"), "{r:?}");
    let tiers: Vec<VerifyTier> = r.verifiers.iter().map(|v| v.tier).collect();
    assert_eq!(
        tiers,
        [VerifyTier::Fast, VerifyTier::Checker, VerifyTier::Judge],
        "every tier the host serves is reported"
    );
    assert!(r.consulter.is_some(), "consult is offered: {r:?}");
    let digest = r
        .texts_digest(CORPUS)
        .expect("the corpus is reported")
        .to_string();

    for tier in [VerifyTier::Fast, VerifyTier::Checker, VerifyTier::Judge] {
        let reply: VerifyResponse = post(
            router.clone(),
            "/oicp/v1/verify",
            serde_json::json!({"unit": CLAIM, "tier": tier.as_str(), "corpora": [CORPUS]}),
        )
        .await;
        assert_eq!(reply.identity, Some(r.names()), "{tier:?}");
        assert_eq!(Some(reply.verifier.as_str()), r.verifier(tier), "{tier:?}");
        assert_eq!(reply.corpora.len(), 1);
        assert_eq!(reply.corpora[0].texts_digest, digest, "{tier:?}");
    }

    let reply: AlignResponse = post(
        router.clone(),
        "/oicp/v1/align",
        serde_json::json!({"quote": QUOTE, "corpora": [CORPUS]}),
    )
    .await;
    assert!(
        !reply.alignments.is_empty(),
        "the quote stands in the ledger"
    );
    assert_eq!(reply.identity, Some(r.names()));
    assert_eq!(reply.aligner, r.aligner);
    assert_eq!(reply.corpora[0].texts_digest, digest);

    let reply: ConsultResponse = post(
        router.clone(),
        "/oicp/v1/consult",
        serde_json::json!({"text": NOTE, "corpora": [CORPUS]}),
    )
    .await;
    assert_eq!(reply.identity, Some(r.names()));
    assert_eq!(Some(reply.consulter), r.consulter);

    let (_, again) = report(router, "").await;
    assert_eq!(
        again, first,
        "two reads at one generation are the same bytes"
    );
}

const RECIPE_A: &str = "[corpus]\nid = \"notes\"\nname = \"Notes\"\n";
const RECIPE_B: &str = "[corpus]\nid = \"notes\"\nname = \"Notes, revised\"\n";

/// A recipe install whose run stores one text, the recipe's name: a new
/// recipe is new texts. A reinstall removes the last one's directory.
fn installing(indexes: PathBuf) -> corpus_index::ingest_port::double::IngestPortDouble {
    let embed: corpus_index::types::EmbedFn =
        Arc::new(|_t: &str| Box::pin(async { Ok(vec![0.0; crate::common::fixture_library::DIM]) }));
    let (at, gone) = (indexes.clone(), indexes.clone());
    crate::common::reading_double(indexes, embed)
        .on_texts_digest(digest_of)
        .on_remove_corpus_everything(move |id| {
            let _ = std::fs::remove_dir_all(gone.join(id));
            Ok(())
        })
        .on_prepare_recipe_install(move |id, toml| {
            let (dir, id, toml) = (at.clone(), id.to_string(), toml.to_string());
            Ok(PreparedInstall {
                opts_out_of_auto_enrichment: true,
                run: Box::new(move |_progress| {
                    Box::pin(async move {
                        let note = Doc {
                            name: "note".into(),
                            metadata: None,
                            text: format!("The notes are {toml}."),
                        };
                        install(&dir, &id, &[note], true).await;
                        let corpus = Corpus::named(&dir, &id).expect("an id");
                        corpus.stamp_recipe_sha256(&recipe_sha256(&toml)).unwrap();
                        Ok(IngestResult {
                            corpus_id: id,
                            chunks_created: 1,
                            index_size_bytes: 0,
                            duration_secs: 0,
                            docs_skipped: 0,
                            documents: Vec::new(),
                            documents_unlisted: 0,
                        })
                    })
                }),
            })
        })
}

/// `POST {install_endpoint}` with `recipe`, and its run settled.
async fn install_recipe(state: &AppState, recipe: &str) {
    let (status, body) = call(
        client_router(state.clone()),
        "POST",
        "/oicp/v1/corpus/install",
        Some(serde_json::json!({"corpus_id": "notes", "recipe_toml": recipe})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    crate::oicp_install_recipe_e2e::settled(state, "notes").await;
}

/// The change as an event: a read held past the generation a client holds
/// is answered by the install that changes the corpus's texts, with the new
/// digest, and every reply after names the raised generation.
#[tokio::test]
async fn an_install_that_changes_the_texts_answers_the_held_read_with_the_new_digest() {
    let tmp = tempfile::tempdir().unwrap();
    let engine = installing(tmp.path().to_path_buf());
    let state =
        AppState::new_with_platform_and_engine(NodeId::from_u128(1), Some(Arc::new(engine)));
    install_recipe(&state, RECIPE_A).await;
    let (before, _) = report(client_router(state.clone()), "").await;
    let old = before
        .texts_digest("notes")
        .expect("notes is reported")
        .to_string();

    let query = format!(
        "?after={}&boot={}&wait_ms=5000",
        before.generation, before.boot
    );
    let router = client_router(state.clone());
    let held = tokio::spawn(async move { report(router, &query).await });
    install_recipe(&state, RECIPE_B).await;
    let (after, _) = held.await.unwrap();
    assert!(
        after.generation > before.generation,
        "the held read timed out on generation {}: the install raised nothing",
        before.generation
    );
    assert_eq!(after.boot, before.boot);
    let new = after.texts_digest("notes").expect("notes is reported");
    assert_ne!(new, old, "the install changed the texts");

    let reply: AlignResponse = post(
        client_router(state.clone()),
        "/oicp/v1/align",
        serde_json::json!({"quote": "The notes are", "corpora": ["notes"]}),
    )
    .await;
    assert_eq!(reply.identity, Some(after.names()));
    assert_eq!(reply.corpora[0].texts_digest, new);
}

/// The held read's bound: nothing changing, it answers when the wait ends
/// with the report unchanged, byte for byte; a boot the host is not answers
/// at once.
#[tokio::test]
async fn a_held_read_ends_at_its_wait_unchanged_and_another_boot_is_answered_at_once() {
    let tmp = tempfile::tempdir().unwrap();
    let engine = installing(tmp.path().to_path_buf());
    let state =
        AppState::new_with_platform_and_engine(NodeId::from_u128(1), Some(Arc::new(engine)));
    install_recipe(&state, RECIPE_A).await;
    let router = client_router(state);
    let (r, bytes) = report(router.clone(), "").await;

    let started = Instant::now();
    let (_, held) = report(
        router.clone(),
        &format!("?after={}&boot={}&wait_ms=200", r.generation, r.boot),
    )
    .await;
    assert!(
        started.elapsed() >= Duration::from_millis(200),
        "held until the wait ended"
    );
    assert_eq!(held, bytes, "the same report, unchanged");

    let started = Instant::now();
    let (_, other) = report(
        router,
        &format!("?after={}&boot=another&wait_ms=5000", r.generation),
    )
    .await;
    assert!(
        started.elapsed() < Duration::from_secs(4),
        "another boot is answered at once"
    );
    assert_eq!(other, bytes);
}

/// A missed event cannot leave a reply misnamed: texts that changed under
/// the host with no install to raise the generation (here rewritten on disk
/// beside the routes) are read by the next reply, which names a raised
/// report holding the digest it read, never the one before.
#[tokio::test]
async fn a_reply_that_read_texts_the_report_does_not_hold_names_a_raised_report() {
    let tmp = tempfile::tempdir().unwrap();
    let engine = installing(tmp.path().to_path_buf());
    let state =
        AppState::new_with_platform_and_engine(NodeId::from_u128(1), Some(Arc::new(engine)));
    install_recipe(&state, RECIPE_A).await;
    let router = client_router(state);
    let (before, _) = report(router.clone(), "").await;

    std::fs::remove_dir_all(tmp.path().join("notes")).unwrap();
    let note = Doc {
        name: "note".into(),
        metadata: None,
        text: "The notes are rewritten.".into(),
    };
    install(tmp.path(), "notes", &[note], true).await;

    let reply: AlignResponse = post(
        router.clone(),
        "/oicp/v1/align",
        serde_json::json!({"quote": "The notes are", "corpora": ["notes"]}),
    )
    .await;
    let named = reply.identity.expect("the reply is named");
    assert!(
        named.generation > before.generation,
        "the reply read another digest and named the report before it"
    );
    let (after, _) = report(router, "").await;
    assert_eq!(after.names(), named);
    assert_eq!(
        after.texts_digest("notes"),
        Some(reply.corpora[0].texts_digest.as_str())
    );
    assert_ne!(
        after.texts_digest("notes"),
        before.texts_digest("notes"),
        "the texts changed"
    );
}
