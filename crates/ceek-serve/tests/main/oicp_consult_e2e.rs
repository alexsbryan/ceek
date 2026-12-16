// SPDX-License-Identifier: AGPL-3.0-or-later
//! `POST /oicp/v1/consult` (zoracite order c7-interlocutor, I2), end to end
//! with the network down: a recorded live run of the librarian over a small
//! harbour library, replayed through sentence search over the concepts
//! embedder.
//!
//! The library holds the harbour chronicle, where the harbour master doubts
//! the ferry master's blame of the tide tables and the chronicler rebuts the
//! gulls, and the ferry master's own account. The writer's note leans on
//! the account, says nobody doubted the tables, and dismisses the gulls.
//! Every text here is invented for the test.
//!
//! `fixtures/consult/{cheap,reader}.jsonl` are every answer the live run
//! got, recorded by request hash by `record_consult_live` (ignored: it needs
//! the network and the keys).

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode};
use ceek_serve::consult::host::Host;
use ceek_serve::routes_oicp_verify::consult_route::Consulting;
use ceek_serve::server::client_router;
use ceek_serve::state::AppState;
use oicp_client::zai::{Endpoint, Zai};
use oicp_types::consult::{reasons, ConsultResponse};
use tower::ServiceExt;

use crate::common::concept_embedder::sentences_indexed;
use crate::common::fixture_library::{install, Doc};

pub(crate) const CORPUS: &str = "consult-harbour";
const CHRONICLE: &str = "The harbour master recorded every sailing in the ledger, and he kept the tide tables beside it.\n\n\
The ferry master blamed the tide tables for the delays. The harbour master held otherwise: the ferry left late because the ferry master kept no tables of his own and sailed by guess.\n\n\
Some at the port said the gulls on the breakwater made the sailings late. The lighthouse keepers thought this foolish, and so do I: no gull ever held a ferry.\n";
const ACCOUNT: &str = "I kept the ferry for twenty years. The tide tables were wrong at the turn of the tide, and every delay came of them.\n\n\
The harbour master recorded the sailings, but he never sailed, and he never saw the tide turn against the tables.\n";
pub(crate) const NOTE: &str = "## The delays\n\n\
The ferry delays came from the tide tables, which were wrong at the turn of the tide.\n\n\
Nobody at the port doubted the tide tables.\n\n\
The gulls on the breakwater had nothing to do with the late sailings.\n";

pub(crate) fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/consult")
}

pub(crate) const CHEAP: (&str, &str) = (oicp_client::zai::URL, oicp_client::zai::MODEL);
pub(crate) const READER: (&str, &str) = (
    "https://api.deepseek.com/chat/completions",
    "deepseek-flash",
);

pub(crate) fn consulting(keys: Option<(String, String)>) -> Consulting {
    let endpoint = |(url, model): (&str, &str)| Endpoint {
        url: url.into(),
        model: model.into(),
        max_concurrency: 4,
        isaura: None,
    };
    let (cheap_key, reader_key) = keys.map_or((None, None), |(c, r)| (Some(c), Some(r)));
    let cheap =
        Arc::new(Zai::at(endpoint(CHEAP), &fixtures().join("cheap.jsonl"), cheap_key).unwrap());
    Consulting {
        cheap: cheap.clone(),
        reader: Arc::new(
            Zai::at(
                endpoint(READER),
                &fixtures().join("reader.jsonl"),
                reader_key,
            )
            .unwrap(),
        ),
        second: cheap,
        in_flight: ceek_serve::consult::IN_FLIGHT,
        host: Host::default(),
        plan: None,
        loci: Default::default(),
        flights: Default::default(),
    }
}

async fn harbour() -> (tempfile::TempDir, AppState) {
    harbour_at(None, Default::default()).await
}

/// [`harbour`], every text its embedders are asked for pushed onto `log`,
/// declared to serve at `locus` (OICP v0.8 §2.23).
pub(crate) async fn harbour_at(
    log: Option<crate::common::concept_embedder::AskedLog>,
    locus: ceek_serve::served::Declared,
) -> (tempfile::TempDir, AppState) {
    let tmp = tempfile::tempdir().unwrap();
    let indexes = tmp.path().join("indexes");
    std::fs::create_dir_all(&indexes).unwrap();
    let doc = |name: &str, title: &str, author: &str, text: &str| Doc {
        name: name.into(),
        metadata: Some(
            serde_json::json!({"id": name, "title": title, "author": [{"literal": author}]}),
        ),
        text: text.into(),
    };
    install(
        &indexes,
        CORPUS,
        &[
            doc(
                "chronicle",
                "The Harbour Chronicle",
                "A Chronicler",
                CHRONICLE,
            ),
            doc(
                "account",
                "The Ferry Master's Account",
                "The Ferry Master",
                ACCOUNT,
            ),
        ],
        true,
    )
    .await;
    let state = crate::common::concept_embedder::state_with_concepts_at(indexes, log, locus).await;
    sentences_indexed(&state, CORPUS).await;
    (tmp, state)
}

async fn consult(router: axum::Router, body: serde_json::Value) -> (StatusCode, serde_json::Value) {
    let mut req = Request::post("/oicp/v1/consult")
        .header("content-type", "application/json")
        .header("host", "127.0.0.1:9741")
        .body(Body::from(body.to_string()))
        .unwrap();
    let addr: SocketAddr = "127.0.0.1:55009".parse().unwrap();
    req.extensions_mut().insert(ConnectInfo(addr));
    let resp = router.oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), 1 << 22)
        .await
        .unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

/// What every reply must hold, whatever the models said: each passage cut
/// on its stored text and on whole sentences, each step a stretch of the
/// note, and its words verbatim pieces only.
fn holds(reply: &ConsultResponse) {
    let note: Vec<char> = NOTE.chars().collect();
    for c in &reply.considerations {
        let book = if c.span.document.source.id == "chronicle" {
            CHRONICLE
        } else {
            ACCOUNT
        };
        let at: String = book
            .chars()
            .skip(c.span.start as usize)
            .take((c.span.end - c.span.start) as usize)
            .collect();
        assert_eq!(c.span.exact, at, "the span is cut on the stored text");
        let ends = c.span.exact.trim_end();
        assert!(
            ends.ends_with(['.', ':', '!', '?']),
            "a passage ends on a whole sentence: {ends:?}"
        );
        let step: String = note[c.step.start as usize..c.step.end as usize]
            .iter()
            .collect();
        assert!(
            !step.trim().is_empty() && !step.contains("##"),
            "a step is a stretch of prose: {step:?}"
        );
    }
}

#[tokio::test]
async fn the_library_answers_the_note_with_considerations_cut_on_its_texts_offline() {
    let (_tmp, state) = harbour().await;
    let c = consulting(None);
    let router = client_router(state).layer(axum::Extension(c.clone()));
    let (status, body) = consult(
        router,
        serde_json::json!({"text": NOTE, "corpora": [CORPUS]}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let reply: ConsultResponse =
        serde_json::from_value(body.clone()).unwrap_or_else(|e| panic!("{e}: {body}"));
    assert!(
        !reply.considerations.is_empty(),
        "the library has something to say: {body}"
    );
    holds(&reply);
    assert!(reply.unread.is_empty(), "every step read: {body}");
    assert!(reply.usage.calls > 0, "{body}");
    assert!(
        reply.consulter.contains("deepseek-flash"),
        "{}",
        reply.consulter
    );
    assert_eq!(
        c.cheap.counts().0 + c.reader.counts().0,
        0,
        "nothing reached the network"
    );
}

/// The trace asks no other model call: the traced replay is answered from
/// the same recorded store, gives the same reply, and says of every step
/// what its reader saw, its stages agreeing with the reply's counts, and
/// what each stage's calls cost.
/// Failing input: a store miss (the step `unread`), or a stage count apart
/// from `considerations`, `withheld` or `unquoted`.
#[tokio::test]
async fn the_trace_replays_the_same_calls_and_agrees_with_the_reply() {
    use oicp_types::consult::Stage;
    let (_tmp, state) = harbour().await;
    let router = client_router(state).layer(axum::Extension(consulting(None)));
    let ask = |trace: bool| serde_json::json!({"text": NOTE, "corpora": [CORPUS], "trace": trace});
    let (_, plain) = consult(router.clone(), ask(false)).await;
    assert!(plain.get("trace").is_none(), "no trace unasked: {plain}");
    let (status, body) = consult(router, ask(true)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let mut reply: ConsultResponse =
        serde_json::from_value(body.clone()).unwrap_or_else(|e| panic!("{e}: {body}"));
    assert!(reply.unread.is_empty(), "every call replayed: {body}");
    let trace = std::mem::take(&mut reply.trace);
    // The cost per stage is a bench's aid beside the trace, and asked with
    // it: every call named its stage.
    let stages = std::mem::take(&mut reply.stages);
    assert_eq!(
        stages.iter().map(|s| s.calls).sum::<u64>(),
        reply.usage.calls,
        "every call counted for its stage"
    );
    let plain: ConsultResponse = serde_json::from_value(plain).unwrap();
    assert_eq!(
        serde_json::to_value(&reply).unwrap(),
        serde_json::to_value(&plain).unwrap(),
        "the same reply"
    );
    assert_eq!(trace.len(), 3, "one row per step");
    let count = |stage: Stage| {
        trace
            .iter()
            .flat_map(|s| &s.passages)
            .filter(|p| p.stage == stage)
            .count() as u64
    };
    assert_eq!(count(Stage::Shown), reply.considerations.len() as u64);
    assert_eq!(count(Stage::Withheld), reply.withheld);
    assert_eq!(count(Stage::Unquoted), reply.unquoted);
    for c in &reply.considerations {
        assert!(
            trace.iter().any(|s| s.step == c.step
                && s.passages.iter().any(|p| p.stage == Stage::Shown
                    && p.doc == c.span.document.text_sha256
                    && p.window.start <= c.span.start
                    && c.span.end <= p.window.end)),
            "a shown consideration is a shown passage of its step's trace: {body}"
        );
    }
}

/// The consulter a reply names is the one the host names when it starts
/// (`ceek-serve: consult is offered`): what the replies depend on is fixed
/// before any call, never what earlier replies happened to be served by.
#[tokio::test]
async fn the_consulter_a_reply_names_is_the_one_named_at_start() {
    let (_tmp, state) = harbour().await;
    let c = consulting(None);
    let at_start = c.identity();
    let rev = ceek_serve::consult::revision(
        &ceek_serve::consult::extract::consulter_prompts(),
        &ceek_serve::consult::extract::consulter_reading(),
    );
    assert!(at_start.ends_with(&format!(" rev={rev}")), "{at_start}");
    let router = client_router(state).layer(axum::Extension(c.clone()));
    for _ in 0..2 {
        let (status, body) = consult(
            router.clone(),
            serde_json::json!({"text": NOTE, "corpora": [CORPUS]}),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["consulter"], at_start.as_str(), "{body}");
    }
}

/// A search that cannot run is not a library with nothing to say: the
/// consult fails and says why, never answers an empty offering (zoracite c7
/// I4: notes whose sentence search never ran were answered "0 shown, 0
/// withheld"). Here the data file names `rerank` on a host with no rerank
/// slot, so every search is refused by name. Failing input: a 200 with no
/// considerations.
#[tokio::test]
async fn a_search_that_cannot_run_fails_the_consult_and_says_why() {
    let (_tmp, state) = harbour().await;
    let sentences = &state.inner.node.sentences;
    let mut cfg = sentences.config().unwrap();
    cfg.scorer = oicp_types::SentenceScorer::Rerank;
    sentences.set_config(cfg);
    let router = client_router(state).layer(axum::Extension(consulting(None)));
    let (status, body) = consult(
        router,
        serde_json::json!({"text": NOTE, "corpora": [CORPUS]}),
    )
    .await;
    assert_ne!(status, StatusCode::OK, "an empty offering: {body}");
    assert!(body.to_string().contains("rerank"), "the reason: {body}");
}

/// A call that fails is not a passage that did not speak: each step whose
/// reading needed it is named unread, with the call's reason, never left to
/// read as a library with nothing to say. Here the note was never recorded
/// and no key is given, so every call fails. Failing input: a 200 with no
/// considerations and no unread steps.
#[tokio::test]
async fn a_step_whose_calls_failed_is_named_unread_never_answered_empty() {
    let (_tmp, state) = harbour().await;
    let router = client_router(state).layer(axum::Extension(consulting(None)));
    let note = "## Unrecorded\n\nThe lighthouse keeper counted the gulls at dawn.\n\nThe tide tables were printed in the spring.\n";
    let (status, body) = consult(
        router,
        serde_json::json!({"text": note, "corpora": [CORPUS]}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let reply: ConsultResponse =
        serde_json::from_value(body.clone()).unwrap_or_else(|e| panic!("{e}: {body}"));
    assert!(reply.considerations.is_empty(), "{body}");
    let steps: Vec<(u64, u64)> = reply
        .unread
        .iter()
        .map(|u| (u.step.start, u.step.end))
        .collect();
    let chars: Vec<char> = note.chars().collect();
    let read = |(a, b): (u64, u64)| chars[a as usize..b as usize].iter().collect::<String>();
    assert_eq!(
        steps.iter().map(|&s| read(s)).collect::<Vec<_>>(),
        [
            "The lighthouse keeper counted the gulls at dawn.",
            "The tide tables were printed in the spring."
        ],
        "{body}"
    );
    assert!(
        reply
            .unread
            .iter()
            .all(|u| u.reason.contains("consult-map")),
        "the failed call named: {body}"
    );
}

#[tokio::test]
async fn consult_is_refused_by_name_unconfigured_or_misasked() {
    let (_tmp, state) = harbour().await;
    let bare = client_router(state.clone());
    let (status, body) =
        consult(bare, serde_json::json!({"text": NOTE, "corpora": [CORPUS]})).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["error"], reasons::NOT_CONFIGURED);

    let router = client_router(state).layer(axum::Extension(consulting(None)));
    let (status, body) = consult(
        router.clone(),
        serde_json::json!({"text": "  ", "corpora": [CORPUS]}),
    )
    .await;
    assert_eq!(
        (status, body["error"].clone()),
        (StatusCode::BAD_REQUEST, reasons::EMPTY_TEXT.into())
    );
    let (status, body) = consult(
        router.clone(),
        serde_json::json!({"text": NOTE, "corpora": [CORPUS, "other"]}),
    )
    .await;
    assert_eq!(
        (status, body["error"].clone()),
        (StatusCode::UNPROCESSABLE_ENTITY, reasons::ONE_CORPUS.into())
    );
    let (status, body) = consult(
        router,
        serde_json::json!({"text": NOTE, "corpora": [CORPUS], "stretch": {"start": 0, "end": 100_000}}),
    )
    .await;
    assert_eq!(
        (status, body["error"].clone()),
        (StatusCode::BAD_REQUEST, reasons::STRETCH_OUTSIDE.into())
    );
}

/// Through Isaura's face on its kept address: the demand names both the
/// provider and the maker, asks a strong floor, no thinking, and one job.
/// The face picks the model; the consumer never does. Ignored in the suite:
/// it needs `isaura serve` and the face's provider key.
#[tokio::test]
#[ignore = "live: needs isaura serve on 127.0.0.1:8790 and its provider key"]
async fn consult_through_the_isaura_face() {
    let (_tmp, state) = harbour().await;
    let store = tempfile::tempdir().unwrap();
    let answers = store.path().join("answers.jsonl");
    let endpoint = Endpoint {
        url: "http://127.0.0.1:8790/v1/chat/completions".into(),
        model: "any".into(),
        max_concurrency: 4,
        isaura: Some(serde_json::json!({
            "demand": {
                "floor": "strong",
                "only": ["deepinfra", "deepseek"],
                "thinking": "off"
            },
            "tag": "consult/dev",
            "job": {"id": "consult-dev-face", "remaining_tokens": 100000}
        })),
    };
    let cheap = Arc::new(Zai::at(endpoint.clone(), &answers, Some("isaura".into())).unwrap());
    let reader = Arc::new(Zai::at(endpoint, &answers, Some("isaura".into())).unwrap());
    let c = Consulting {
        cheap: cheap.clone(),
        reader: reader.clone(),
        second: cheap.clone(),
        in_flight: ceek_serve::consult::IN_FLIGHT,
        host: Host::default(),
        plan: None,
        loci: Default::default(),
        flights: Default::default(),
    };
    let router = client_router(state).layer(axum::Extension(c.clone()));
    let (status, body) = consult(
        router,
        serde_json::json!({"text": NOTE, "corpora": [CORPUS]}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let reply: ConsultResponse =
        serde_json::from_value(body.clone()).unwrap_or_else(|e| panic!("{e}: {body}"));
    assert!(
        !reply.considerations.is_empty(),
        "the library has something to say: {body}"
    );
    holds(&reply);
    assert!(reply.usage.calls > 0, "{body}");
    assert!(
        reply.usage.tokens_in > 0 && reply.usage.tokens_out > 0,
        "{body}"
    );
    assert!(
        reply.consulter.contains("deepseek-flash"),
        "{}",
        reply.consulter
    );
    assert!(
        cheap.counts().0 + reader.counts().0 > 0,
        "the face answered live"
    );
}

/// Records `fixtures/consult/*.jsonl` live: Z.ai for the cheap role and
/// DeepSeek for the reader, their keys from `ZAI_API_KEY` and
/// `DEEPSEEK_API_KEY`. The texts are the test's own inventions.
#[tokio::test]
#[ignore = "records live: needs the network and both keys"]
async fn record_consult_live() {
    let keys = (
        std::env::var("ZAI_API_KEY").expect("ZAI_API_KEY"),
        std::env::var("DEEPSEEK_API_KEY").expect("DEEPSEEK_API_KEY"),
    );
    let (_tmp, state) = harbour().await;
    let router = client_router(state).layer(axum::Extension(consulting(Some(keys))));
    let (status, body) = consult(
        router,
        serde_json::json!({"text": NOTE, "corpora": [CORPUS]}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    println!("{}", serde_json::to_string_pretty(&body).unwrap());
}

/// The facts profile end to end (zoracite c12-stages-skeleton): its real
/// adapters, with a fake endpoint answering the prompts only it asks (its
/// content-keyed screen's, the step's, the passage's and the bearing's) and
/// the recorded stores, copied, answering the section stages as they
/// answered the legacy profile. Every consideration carries facts, its relation the table's,
/// and its provenance; the trace's stages are the reply's counts; the cost
/// per stage names every stage that called; the host offers
/// `consult:facts`.
#[tokio::test]
async fn the_facts_profile_answers_with_facts_and_provenance_over_a_fake_endpoint() {
    use oicp_types::consult::{Bearing, Holding, Stage, Verified, Voice};
    let addr = facts_endpoint().await;
    let store = tempfile::tempdir().unwrap();
    for role in ["cheap", "reader"] {
        std::fs::copy(
            fixtures().join(format!("{role}.jsonl")),
            store.path().join(format!("{role}.jsonl")),
        )
        .unwrap();
    }
    let url = format!("http://{addr}/v1/chat/completions");
    let endpoint = |(_, model): (&str, &str)| Endpoint {
        url: url.clone(),
        model: model.into(),
        max_concurrency: 4,
        isaura: None,
    };
    let at = |role: &str, e| {
        Arc::new(
            Zai::at(
                e,
                &store.path().join(format!("{role}.jsonl")),
                Some("k".into()),
            )
            .unwrap(),
        )
    };
    let cheap = at("cheap", endpoint(CHEAP));
    let host = Host::of("facts", "", "").unwrap();
    let c = Consulting {
        cheap: cheap.clone(),
        reader: at("reader", endpoint(READER)),
        second: cheap,
        in_flight: ceek_serve::consult::IN_FLIGHT,
        host: host.clone(),
        plan: None,
        loci: Default::default(),
        flights: Default::default(),
    };
    let (_tmp, state) = harbour().await;
    let router = client_router(state).layer(axum::Extension(c.clone()));
    let (status, body) = consult(
        router.clone(),
        serde_json::json!({"text": NOTE, "corpora": [CORPUS], "trace": true}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let reply: ConsultResponse =
        serde_json::from_value(body.clone()).unwrap_or_else(|e| panic!("{e}: {body}"));
    assert!(reply.unread.is_empty(), "every call answered: {body}");
    assert!(!reply.considerations.is_empty(), "{body}");
    holds(&reply);
    assert!(
        reply
            .consulter
            .ends_with(&format!(" rev={} profile=facts", host.consulter_rev())),
        "{}",
        reply.consulter
    );
    for k in &reply.considerations {
        let f = k.facts.as_ref().expect("every consideration carries facts");
        assert_eq!(
            (f.bearing, f.holding, f.voice),
            (Bearing::SamePoint, Some(Holding::Fully), Voice::Author)
        );
        assert_eq!(f.verified, Some(Verified::Confirmed), "L24, on facts");
        assert!(f.evidence.is_some() && f.p_right.is_none() && f.source.is_none());
        assert_eq!(k.relation, Some(oicp_types::consult::Relation::Supports));
        let stages: Vec<&str> = k.provenance.iter().map(|e| e.stage.as_str()).collect();
        assert_eq!(
            stages,
            [
                "retrieve",
                "screen",
                "step",
                "passage",
                "bearing",
                "evidence",
                "compatibility",
                "source",
                "calibrate",
                "keep",
                "verify"
            ]
        );
        assert!(
            k.provenance.iter().all(|e| e.why.is_none()),
            "shown: no stop"
        );
    }
    let passages: Vec<_> = reply.trace.iter().flat_map(|s| &s.passages).collect();
    let count = |stage: Stage| passages.iter().filter(|p| p.stage == stage).count() as u64;
    assert_eq!(count(Stage::Shown), reply.considerations.len() as u64);
    assert_eq!(count(Stage::Withheld), reply.withheld);
    for p in &passages {
        let last = p.provenance.last().expect("a passage reached a stage");
        assert_eq!(last.why, p.why, "{p:?}");
    }
    let called: Vec<&str> = reply
        .stages
        .iter()
        .filter(|s| s.calls > 0)
        .map(|s| s.stage.as_str())
        .collect();
    assert_eq!(
        called,
        ["map", "queries", "screen", "step", "passage", "bearing", "verify"]
    );
    assert_eq!(
        reply.stages.iter().map(|s| s.calls).sum::<u64>(),
        reply.usage.calls
    );
    assert_eq!(reply.revs, c.revs(), "the revs the host named at start");
    let revs = reply.revs.clone().expect("a facts reply names its revs");
    assert_ne!(revs.truth, revs.volume);

    // A client that reads facts is given every item past S6, the cut ones
    // not checked; none withheld.
    let (status, body) = consult(
        router.clone(),
        serde_json::json!({"text": NOTE, "corpora": [CORPUS], "trace": true, "facts": true}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let all: ConsultResponse =
        serde_json::from_value(body.clone()).unwrap_or_else(|e| panic!("{e}: {body}"));
    assert!(all.considerations.len() >= reply.considerations.len());
    assert_eq!((all.withheld, all.disagreed.len()), (0, 0), "{body}");
    assert!(all.considerations.iter().all(|k| k.facts.is_some()));
    assert_eq!(all.revs, reply.revs);
    let (fresh, recorded) = (c.cheap.counts(), c.reader.counts());
    assert!(fresh.0 + recorded.0 > 0, "the facts prompts asked the fake");
    assert!(
        fresh.1 + recorded.1 > 0,
        "the section stages answered by the store"
    );

    let mut req = Request::get("/oicp/v1/capabilities")
        .header("host", "127.0.0.1:9741")
        .body(Body::empty())
        .unwrap();
    req.extensions_mut().insert(ConnectInfo::<SocketAddr>(
        "127.0.0.1:55009".parse().unwrap(),
    ));
    let resp = router.oneshot(req).await.unwrap();
    let bytes = axum::body::to_bytes(resp.into_body(), 1 << 22)
        .await
        .unwrap();
    let manifest = String::from_utf8_lossy(&bytes);
    assert!(manifest.contains("\"consult:facts\""), "{manifest}");
}

/// The product never picks a profile: a request naming one, adapters and
/// knobs, to a legacy host, is answered by the legacy profile, as the
/// request without them is.
#[tokio::test]
async fn a_request_naming_a_profile_is_answered_by_the_hosts() {
    let (_tmp, state) = harbour().await;
    let c = consulting(None);
    let router = client_router(state).layer(axum::Extension(c.clone()));
    let plain = serde_json::json!({"text": NOTE, "corpora": [CORPUS]});
    let mut asking = plain.clone();
    asking["profile"] = "facts".into();
    asking["adapters"] = "bearing=graded".into();
    asking["knobs"] = serde_json::json!({"top": 1});
    let (_, want) = consult(router.clone(), plain).await;
    let (status, got) = consult(router, asking).await;
    assert_eq!(status, StatusCode::OK, "{got}");
    assert_eq!(got, want, "the request's profile is read as nothing");
    assert_eq!(got["consulter"], c.identity().as_str());
    assert!(!got.to_string().contains("\"facts\""), "{got}");
}

/// The prompt a request asks.
fn prompt_of(body: &serde_json::Value) -> String {
    body["messages"]
        .as_array()
        .and_then(|m| m.last())
        .and_then(|m| m["content"].as_str())
        .unwrap_or_default()
        .to_string()
}

/// The window a prompt's frame marks: between its last `>>>` and `<<<` (the
/// prompts' own instructions name the marks first).
fn marked(prompt: &str) -> &str {
    match (prompt.rfind(">>>"), prompt.rfind("<<<")) {
        (Some(a), Some(b)) if a + 3 <= b => &prompt[a + 3..b],
        _ => "",
    }
}

/// The text between `from` and `to` in `s`.
fn between<'s>(s: &'s str, from: &str, to: &str) -> &'s str {
    let a = s.find(from).map_or(0, |a| a + from.len());
    let b = s[a..].find(to).map_or(s.len(), |b| a + b);
    &s[a..b]
}

/// A chat endpoint on loopback answering the facts profile's own prompts:
/// its content-keyed screen passes every passage, the step asserts itself,
/// the passage its window in the author's voice, and the step's statement
/// meets the passage's on the same point, fully.
/// Any other prompt is refused: the stores answer those.
async fn facts_endpoint() -> SocketAddr {
    facts_endpoint_paced(std::time::Duration::ZERO, Paced::default()).await
}

/// What [`facts_endpoint_paced`] saw: each call's model, the reading it
/// is (`step`, `passage`, `screen` or `bearing`), whether it arrived or was
/// answered, and when.
#[derive(Clone, Default)]
pub(crate) struct Paced(
    pub(crate) Arc<std::sync::Mutex<Vec<(String, &'static str, &'static str, std::time::Instant)>>>,
);

/// [`facts_endpoint`], each call answered `after` its arrival, and logged.
pub(crate) async fn facts_endpoint_paced(after: std::time::Duration, log: Paced) -> SocketAddr {
    use axum::routing::post;
    let route = post(
        move |axum::Json(body): axum::Json<serde_json::Value>| async move {
            let prompt = prompt_of(&body);
            let model = body["model"].as_str().unwrap_or_default().to_string();
            let reading = if prompt.starts_with("A writer's draft follows") {
                "step"
            } else if prompt.starts_with("You read one passage of a book") {
                "passage"
            } else if prompt.starts_with("You are reading passages a search found") {
                "screen"
            } else {
                "bearing"
            };
            let at = |event| (model.clone(), reading, event, std::time::Instant::now());
            log.0.lock().unwrap().push(at("arrived"));
            tokio::time::sleep(after).await;
            log.0.lock().unwrap().push(at("answered"));
            let reply = if prompt.starts_with("A writer's draft follows") {
                let step = between(&prompt, "\n\nTHE STEP:\n", "\n\nAFTER THE STEP:");
                serde_json::json!({"question": "q", "answer": "a",
                "statements": [{"says": step, "anchor": step, "qualifiers": []}]})
            } else if prompt.starts_with("You read one passage of a book") {
                let window = marked(&prompt);
                serde_json::json!({"statements": [{"says": window, "anchor": window,
                "conditions": [], "voice": "author", "cue": ""}]})
            } else if prompt.starts_with("You are reading passages a search found") {
                // The facts profile's screen, keyed by content: every passage
                // listed speaks.
                let listed = (1..)
                    .take_while(|n| prompt.contains(&format!("P{n} [")))
                    .count();
                let passages: Vec<serde_json::Value> = (1..=listed)
                    .map(|p| serde_json::json!({"p": p, "speaks": true, "says": "", "quote": ""}))
                    .collect();
                serde_json::json!({ "passages": passages })
            } else if prompt.starts_with("A step of a writer's draft and a passage") {
                serde_json::json!({"statements": [{"step": "s1", "match": "p1", "holds": "same",
                "left_out": [], "unsupported": []}], "answers": "same"})
            } else {
                return Err(StatusCode::BAD_REQUEST);
            };
            let content = reply.to_string();
            Ok(axum::Json(serde_json::json!({
                "choices": [{"message": {"content": content}, "finish_reason": "stop"}],
                "usage": {"prompt_tokens": prompt.len(), "completion_tokens": content.len()},
            })))
        },
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            axum::Router::new().route("/v1/chat/completions", route),
        )
        .await
        .unwrap();
    });
    addr
}

/// Scope (OICP v0.8 §2.22) on consult, PL5: under `documents` no
/// consideration's passage is from another text, and under `exclude` none
/// overlaps an excluded range, here the range of a consideration the
/// unscoped consult offered; a named text the corpus does not hold is named,
/// and the library is never read in its place. The scoped readings that
/// were never recorded are named unread, as any store miss is. Failing
/// input: a passage from the chronicle under `documents: [account]`, one
/// overlapping the excluded range, or an unheld name answered silently.
#[tokio::test]
async fn a_scoped_consult_offers_nothing_outside_its_texts_or_inside_an_excluded_range() {
    use kernel_types::Sha256Hash;
    let (_tmp, state) = harbour().await;
    let router = client_router(state).layer(axum::Extension(consulting(None)));
    let ask = |scope: serde_json::Value| {
        let mut body = serde_json::json!({"text": NOTE, "corpora": [CORPUS], "disagreed": true});
        for k in ["documents", "exclude"] {
            if let Some(v) = scope.get(k) {
                body[k] = v.clone();
            }
        }
        body
    };
    let reply = |status: StatusCode, body: serde_json::Value| -> ConsultResponse {
        assert_eq!(status, StatusCode::OK, "{body}");
        serde_json::from_value(body.clone()).unwrap_or_else(|e| panic!("{e}: {body}"))
    };
    let (status, body) = consult(router.clone(), ask(serde_json::json!({}))).await;
    let whole = reply(status, body);
    let first = whole
        .considerations
        .first()
        .expect("the unscoped consult offers something")
        .span
        .clone();
    let account = Sha256Hash::of_str(ACCOUNT).to_hex();
    let unheld = Sha256Hash::of_str("No such text.").to_hex();
    let excluded = serde_json::json!([{"text_sha256": first.document.text_sha256, "start": first.start, "end": first.end}]);
    for scope in [
        serde_json::json!({"documents": [account]}),
        serde_json::json!({"exclude": excluded}),
        serde_json::json!({"documents": [account, unheld], "exclude": excluded}),
    ] {
        let (status, body) = consult(router.clone(), ask(scope.clone())).await;
        let scoped = reply(status, body.clone());
        holds(&scoped);
        for c in scoped.considerations.iter().chain(&scoped.disagreed) {
            if scope.get("documents").is_some() {
                assert_eq!(c.span.document.text_sha256, account, "{scope}: {body}");
            }
            let s = &c.span;
            assert!(
                !(s.document.text_sha256 == first.document.text_sha256
                    && s.start.max(first.start) < s.end.min(first.end)),
                "{scope}: overlaps the excluded range: {body}"
            );
        }
        let named = scoped
            .documents_unavailable
            .iter()
            .map(|d| d.text_sha256.as_str());
        assert_eq!(
            named.collect::<Vec<_>>(),
            scope["documents"].as_array().map_or(Vec::new(), |d| d[1..]
                .iter()
                .map(|n| n.as_str().unwrap())
                .collect()),
            "{scope}: {body}"
        );
        eprintln!(
            "consult scoped {scope}: {} shown, {} disagreed, {} unread",
            scoped.considerations.len(),
            scoped.disagreed.len(),
            scoped.unread.len()
        );
    }
    let (status, body) = consult(router, ask(serde_json::json!({"documents": [unheld]}))).await;
    let none = reply(status, body.clone());
    assert!(
        none.considerations.is_empty() && none.unread.is_empty(),
        "{body}"
    );
    assert_eq!(none.usage.calls, 0, "no reader was asked: {body}");
    assert_eq!(
        serde_json::to_value(&none.documents_unavailable).unwrap(),
        serde_json::json!([{"text_sha256": unheld, "reason": "text not held"}])
    );
}
