// SPDX-License-Identifier: AGPL-3.0-or-later
//! Where each model call was served (OICP v0.8 §2.23, `evidence:served`,
//! `ingest:served`; order cec-p1-contract, row cec-p1-served), end to end
//! with the network down.
//!
//! The laws: a `local_only` verify, consult or install whose route would
//! call a slot not served on this machine, or not declared, is refused
//! before any model call, the slot and its locus named, and the fake behind
//! that slot records no call; one served on this machine names each slot it
//! called, its model, its locus and its count, the counts the fakes' own; a
//! route that made no model call says `served: []`; and a request with no
//! envelope is served as before, its reply saying where.
//!
//! Each locus is the one the endpoint that serves the slot declares (the
//! judge layered on, consult's roles, the embedder handed in), never the
//! host's configuration in its place: these hosts' model service
//! (`ModelClient::at`) declares nothing.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode};
use ceek_serve::routes_oicp_verify::consult_route::{Consulting, Loci};
use ceek_serve::routes_oicp_verify::VerifyJudge;
use ceek_serve::routes_oicp_verify_prove::Prover;
use ceek_serve::served::Declared;
use ceek_serve::server::client_router;
use ceek_serve::state::AppState;
use corpus_index::ingest_port::daemon::{IngestResult, PreparedInstall};
use dr_core::traits::ServingLocus;
use futures::Stream;
use kernel_types::NodeId;
use oicp_client::zai::Zai;
use oicp_types::consult::ConsultResponse;
use oicp_types::evidence::{reasons, Locus, LocusRefusal, ServedSlot};
use oicp_types::CorpusProgressResponse;
use serde_json::{json, Value};
use sovereign_core::traits::InferenceProvider;
use sovereign_core::types::{CompletionRequest, CompletionResponse, ProviderCapabilities};
use tower::ServiceExt;

use crate::common::concept_embedder::{AskedLog, Concepts, EMBED_MODEL};
use crate::common::fixture_library::{digest_of, install, Doc};
use crate::common::service_double::ProviderService;
use crate::oicp_consult_e2e::{consulting, harbour_at, CORPUS, NOTE};

/// A claim of the consult library's that the checker judges: a figure, and
/// a sentence of the ferry master's account about it.
const CLAIM: &str = "The ferry master kept the ferry for 20 years.";
const JUDGE_MODEL: &str = "counting-judge";

fn here() -> Declared {
    Declared::is(ServingLocus::OwnWeights)
}

fn on_box() -> Declared {
    Declared::is(ServingLocus::ForwardsOnBox)
}

fn vendor() -> Declared {
    Declared::is(ServingLocus::ForwardsToThirdParty)
}

fn local_only() -> Value {
    json!({"privacy": {"sharding": "local_only"}})
}

/// A checker judge that answers "not supported" and counts every call.
#[derive(Default)]
struct Counting(AtomicUsize);

impl Counting {
    fn calls(&self) -> u64 {
        self.0.load(Ordering::SeqCst) as u64
    }
}

#[async_trait::async_trait]
impl InferenceProvider for Counting {
    async fn complete(
        &self,
        _r: &CompletionRequest,
    ) -> sovereign_core::error::Result<CompletionResponse> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(serde_json::from_value(json!({
            "text": r#"{"A":0.1,"B":0.9}"#,
            "tokens_used": 1,
            "model_id": JUDGE_MODEL,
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
        JUDGE_MODEL.into()
    }
}

/// One request from loopback: the status and the body.
async fn call(
    router: axum::Router,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut req = Request::builder()
        .method(method)
        .uri(path)
        .header("host", "127.0.0.1:9741")
        .header("content-type", "application/json")
        .body(body.map_or_else(Body::empty, |b| Body::from(b.to_string())))
        .unwrap();
    let addr: SocketAddr = "127.0.0.1:55013".parse().unwrap();
    req.extensions_mut().insert(ConnectInfo(addr));
    let resp = router.oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), 1 << 22)
        .await
        .unwrap();
    let body = serde_json::from_slice(&bytes)
        .unwrap_or_else(|e| panic!("{path}: {e}: {}", String::from_utf8_lossy(&bytes)));
    (status, body)
}

fn refused(status: StatusCode, body: &Value) -> LocusRefusal {
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    serde_json::from_value(body.clone()).unwrap_or_else(|e| panic!("{e}: {body}"))
}

/// The reply's `served`, which every reply of these routes carries.
fn served(status: StatusCode, body: &Value) -> Vec<ServedSlot> {
    assert_eq!(status, StatusCode::OK, "{body}");
    serde_json::from_value(body["served"].clone())
        .unwrap_or_else(|e| panic!("`served` on every reply: {e}: {body}"))
}

/// `served` as (slot, model, locus, calls).
fn named(served: &[ServedSlot]) -> Vec<(&str, &str, Locus, Option<u64>)> {
    served
        .iter()
        .map(|s| (s.slot.as_str(), s.model.as_str(), s.locus, s.calls))
        .collect()
}

fn asked(log: &AskedLog) -> usize {
    log.lock().unwrap().len()
}

fn checker(state: &AppState, judge: &Arc<Counting>, declared: Declared) -> axum::Router {
    client_router(state.clone()).layer(axum::Extension(VerifyJudge(judge.clone(), declared)))
}

fn verify_body(tier: &str, oicp: Option<Value>) -> Value {
    let mut body = json!({"unit": CLAIM, "tier": tier, "corpora": [CORPUS]});
    if let Some(oicp) = oicp {
        body["oicp"] = oicp;
    }
    body
}

/// An install whose run stores one text; `prepared` counts the runs the
/// host asked the engine for.
fn installing(
    indexes: PathBuf,
    prepared: Arc<AtomicUsize>,
) -> corpus_index::ingest_port::double::IngestPortDouble {
    let embed: corpus_index::types::EmbedFn =
        Arc::new(|_t: &str| Box::pin(async { Ok(vec![0.0; crate::common::fixture_library::DIM]) }));
    let at = indexes.clone();
    crate::common::reading_double(indexes, embed)
        .on_texts_digest(digest_of)
        .on_prepare_recipe_install(move |id, _toml| {
            prepared.fetch_add(1, Ordering::SeqCst);
            let (dir, id) = (at.clone(), id.to_string());
            Ok(PreparedInstall {
                opts_out_of_auto_enrichment: true,
                run: Box::new(move |_progress| {
                    Box::pin(async move {
                        let note = Doc {
                            name: "note".into(),
                            metadata: None,
                            text: "The harbour notes.".into(),
                        };
                        install(&dir, &id, &[note], true).await;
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

/// A host whose embedder and engine are declared at `locus`, and the
/// installs its engine was asked to run.
fn install_host(locus: Declared) -> (tempfile::TempDir, AppState, Arc<AtomicUsize>) {
    let tmp = tempfile::tempdir().unwrap();
    let prepared = Arc::new(AtomicUsize::new(0));
    let engine = installing(tmp.path().to_path_buf(), prepared.clone());
    let state = AppState::new_with_platform_and_engine_and_serving(
        NodeId::from_u128(1),
        Some(Arc::new(engine)),
        ceek_serve::state::serving::ServingSeed {
            local_inference: Some(ProviderService::new(Arc::new(Concepts(None)))),
            embed_model: None,
            locus,
        },
    );
    (tmp, state, prepared)
}

fn install_body(oicp: Value) -> Value {
    json!({"corpus_id": "notes", "recipe_toml": "[corpus]\nid = \"notes\"\nname = \"Notes\"\n", "oicp": oicp})
}

/// A `local_only` request whose route reaches a slot off this machine, or
/// one no declaration places, is refused before any model call: the
/// checker, judge/prove and consult's endpoint each named with its locus,
/// and an install before its engine is asked to run; no fake records a
/// call, and nothing is embedded.
#[tokio::test]
async fn a_local_only_request_whose_route_leaves_the_machine_is_refused_before_any_model_call() {
    let log: AskedLog = Default::default();
    let (_tmp, state) = harbour_at(Some(log.clone()), here()).await;
    let embedded = asked(&log);

    let judge = Arc::new(Counting::default());
    let (status, body) = call(
        checker(&state, &judge, vendor()),
        "POST",
        "/oicp/v1/verify",
        Some(verify_body("checker", Some(local_only()))),
    )
    .await;
    let calls = judge.calls();
    assert_eq!(
        calls, 0,
        "the checker answered {calls} calls: {status} {body}"
    );
    let r = refused(status, &body);
    assert_eq!(
        (r.error.as_str(), r.slot.as_str(), r.model.as_str(), r.locus),
        (
            reasons::NOT_SERVED_ON_THIS_MACHINE,
            "checker",
            JUDGE_MODEL,
            Locus::ThirdParty
        )
    );

    let c = Consulting {
        loci: Loci {
            cheap: vendor(),
            reader: vendor(),
            second: vendor(),
        },
        ..consulting(None)
    };
    let router = client_router(state.clone()).layer(axum::Extension(c.clone()));
    let (status, body) = call(
        router,
        "POST",
        "/oicp/v1/consult",
        Some(json!({"text": NOTE, "corpora": [CORPUS], "oicp": local_only()})),
    )
    .await;
    let calls = c.cheap.counts().0 + c.cheap.counts().1 + c.reader.counts().0 + c.reader.counts().1;
    assert_eq!(
        calls, 0,
        "consult's endpoints answered {calls} calls: {status} {body}"
    );
    let r = refused(status, &body);
    assert_eq!(
        (r.error.as_str(), r.slot.as_str(), r.locus),
        (
            reasons::NOT_SERVED_ON_THIS_MACHINE,
            "consult/cheap",
            Locus::ThirdParty
        )
    );
    assert_eq!(asked(&log), embedded, "nothing was embedded");

    // judge/prove asks Z.ai, a third party, whatever the store holds.
    let (_tmp, ledger) = crate::oicp_verify_falsify_e2e::harbour_at(here()).await;
    let zai = Arc::new(Zai::replay(&crate::oicp_verify_falsify_e2e::store()).unwrap());
    let router = client_router(ledger).layer(axum::Extension(Prover(zai.clone())));
    let (status, body) = call(
        router,
        "POST",
        "/oicp/v1/verify",
        Some(json!({
            "unit": crate::oicp_verify_falsify_e2e::PLANTED,
            "tier": "judge",
            "corpora": [crate::oicp_verify_falsify_e2e::CORPUS],
            "oicp": local_only(),
        })),
    )
    .await;
    let r = refused(status, &body);
    assert_eq!(
        (r.slot.as_str(), r.model.as_str(), r.locus),
        ("judge/prove", oicp_client::zai::MODEL, Locus::ThirdParty)
    );
    assert_eq!(zai.counts(), (0, 0), "Z.ai's store answered");

    // Nothing undeclared is local, and another machine is not this one.
    for (locus, reason, wire) in [
        (
            Declared::UNDECLARED,
            reasons::LOCUS_NOT_DECLARED,
            Locus::Undeclared,
        ),
        (
            Declared::is(ServingLocus::ForwardsOffBox),
            reasons::NOT_SERVED_ON_THIS_MACHINE,
            Locus::AnotherMachine,
        ),
    ] {
        let (_tmp, state, prepared) = install_host(locus);
        let (status, body) = call(
            client_router(state.clone()),
            "POST",
            "/oicp/v1/corpus/install",
            Some(install_body(local_only())),
        )
        .await;
        let ran = prepared.load(Ordering::SeqCst);
        assert_eq!(ran, 0, "the engine ran {ran} installs: {status} {body}");
        let r = refused(status, &body);
        assert_eq!(
            (r.error.as_str(), r.slot.as_str(), r.locus),
            (reason, "embed", wire)
        );
        let (_, progress) = call(
            client_router(state),
            "GET",
            "/oicp/v1/corpus/progress",
            None,
        )
        .await;
        assert!(progress["progress"].get("notes").is_none(), "{progress}");
    }
}

/// A `local_only` request served on this machine names each slot it called,
/// its model, its locus as the endpoint declared it, and its count: the
/// checker's the judge's own count, consult's its stores' and its usage's,
/// and an install's progress where its calls go.
#[tokio::test]
async fn a_local_only_request_served_on_this_machine_names_each_call_where_it_was_served() {
    let log: AskedLog = Default::default();
    let (_tmp, state) = harbour_at(Some(log.clone()), here()).await;

    let judge = Arc::new(Counting::default());
    let (status, body) = call(
        checker(&state, &judge, on_box()),
        "POST",
        "/oicp/v1/verify",
        Some(verify_body("checker", Some(local_only()))),
    )
    .await;
    let reply = served(status, &body);
    assert!(judge.calls() > 0, "the checker judged nothing: {body}");
    let embeds = reply[0].calls.expect("counted");
    assert!(embeds > 0, "{body}");
    assert_eq!(
        named(&reply),
        [
            ("embed", EMBED_MODEL, Locus::OwnWeights, Some(embeds)),
            (
                "checker",
                JUDGE_MODEL,
                Locus::OnThisMachine,
                Some(judge.calls())
            ),
        ],
        "{body}"
    );

    let (status, body) = call(
        checker(&state, &judge, on_box()),
        "POST",
        "/oicp/v1/verify",
        Some(verify_body("fast", Some(local_only()))),
    )
    .await;
    let reply = served(status, &body);
    assert_eq!(
        named(&reply).iter().map(|n| (n.0, n.2)).collect::<Vec<_>>(),
        [("embed", Locus::OwnWeights)],
        "the fast tier calls no checker: {body}"
    );

    let c = Consulting {
        loci: Loci {
            cheap: on_box(),
            reader: on_box(),
            second: on_box(),
        },
        ..consulting(None)
    };
    let router = client_router(state.clone()).layer(axum::Extension(c.clone()));
    let (status, body) = call(
        router,
        "POST",
        "/oicp/v1/consult",
        Some(json!({"text": NOTE, "corpora": [CORPUS], "oicp": local_only()})),
    )
    .await;
    let reply = served(status, &body);
    let consulted: ConsultResponse = serde_json::from_value(body.clone()).unwrap();
    let mut called = 0;
    for s in &reply {
        match s.slot.as_str() {
            "embed" => assert_eq!(s.locus, Locus::OwnWeights),
            "consult/cheap" | "consult/second" | "consult/reader" => {
                assert_eq!(s.locus, Locus::OnThisMachine, "{body}");
                called += s.calls.expect("counted");
            }
            other => panic!("consult called {other}: {body}"),
        }
    }
    let (cheap, reader) = (c.cheap.counts(), c.reader.counts());
    assert!(called > 0, "{body}");
    assert_eq!(called, consulted.usage.calls, "{body}");
    assert_eq!(called, (cheap.0 + cheap.1 + reader.0 + reader.1) as u64);

    let (status, body) = call(
        client_router(state.clone()),
        "POST",
        "/v1/knowledge/search",
        Some(json!({"query": "the tide tables", "corpora": [CORPUS], "granularity": "sentence", "oicp": local_only()})),
    )
    .await;
    let reply = served(status, &body);
    assert_eq!(named(&reply)[0].0, "embed", "{body}");
    assert_eq!(reply.len(), 1, "{body}");

    let (_tmp, installer, prepared) = install_host(here());
    let (status, body) = call(
        client_router(installer.clone()),
        "POST",
        "/oicp/v1/corpus/install",
        Some(install_body(local_only())),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    crate::oicp_install_recipe_e2e::settled(&installer, "notes").await;
    assert_eq!(prepared.load(Ordering::SeqCst), 1);
    let (_, progress) = call(
        client_router(installer),
        "GET",
        "/oicp/v1/corpus/progress",
        None,
    )
    .await;
    let progress: CorpusProgressResponse = serde_json::from_value(progress).unwrap();
    let entry = progress.progress["notes"].served.clone().expect("named");
    assert_eq!(
        named(&entry),
        [
            ("embed", EMBED_MODEL, Locus::OwnWeights, None),
            ("enrich", EMBED_MODEL, Locus::OwnWeights, None),
        ]
    );
}

/// A route that made no model call says `served: []`, `local_only` or not;
/// a request with no envelope, or `mesh_allowed`, is served as before
/// wherever its slots are, and its reply says where.
#[tokio::test]
async fn a_route_with_no_model_call_says_so_and_no_envelope_is_served_as_before() {
    let (_tmp, state) = harbour_at(None, Declared::UNDECLARED).await;
    let (status, body) = call(
        client_router(state.clone()),
        "POST",
        "/oicp/v1/align",
        Some(json!({"quote": "The tide tables were wrong", "corpora": [CORPUS], "oicp": local_only()})),
    )
    .await;
    assert_eq!(served(status, &body), Vec::new(), "{body}");
    assert!(!body["alignments"].as_array().unwrap().is_empty(), "{body}");

    let vector = crate::common::concept_embedder::concepts("the tide tables");
    let (status, body) = call(
        client_router(state.clone()),
        "POST",
        "/v1/knowledge/search",
        Some(json!({"query_embedding": vector, "corpora": [CORPUS], "oicp": local_only()})),
    )
    .await;
    assert_eq!(
        served(status, &body),
        Vec::new(),
        "a caller's vector embeds nothing: {body}"
    );

    for oicp in [None, Some(json!({"privacy": {"sharding": "mesh_allowed"}}))] {
        let judge = Arc::new(Counting::default());
        let (status, body) = call(
            checker(&state, &judge, vendor()),
            "POST",
            "/oicp/v1/verify",
            Some(verify_body("checker", oicp.clone())),
        )
        .await;
        let reply = served(status, &body);
        assert!(judge.calls() > 0, "{oicp:?}: {body}");
        assert_eq!(
            named(&reply)[1..],
            [(
                "checker",
                JUDGE_MODEL,
                Locus::ThirdParty,
                Some(judge.calls())
            )],
            "{oicp:?}: {body}"
        );
        assert_eq!(reply[0].locus, Locus::Undeclared, "{body}");
    }
}
