// SPDX-License-Identifier: AGPL-3.0-or-later
//! `POST /oicp/v1/verify` at the `judge` tier, rung `judge/falsify`
//! (zoracite order c5-facts, row F1), end to end with the network down: a
//! recorded live run of the falsifier line over a small harbour ledger,
//! replayed through sentence search over the concepts embedder.
//!
//! The judge tier routes by what a claim holds: a figure, a date or a
//! quantity goes to `judge/prove`, any other claim to `judge/falsify`. The
//! ledger says the ferry master blamed the tide tables; the true claim
//! says so in other words, and its planted twin gives the blame to the
//! harbour master. The twin is contradicted, and the reply carries the
//! passage the judge cited, cut on the stored text; the true claim is
//! supported and carries the passage the judge named as backing it.
//!
//! `fixtures/falsify/harbour.answers.jsonl` is every answer the live run
//! got from Z.ai, recorded by request hash by `record_harbour_live`
//! (ignored: it needs the network and the key).

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode};
use ceek_serve::falsify::RUNG_FALSIFY;
use ceek_serve::routes_oicp_verify_prove::{Prover, RUNG_PROVE};
use ceek_serve::server::client_router;
use ceek_serve::state::AppState;
use oicp_client::zai::Zai;
use oicp_types::verify::{VerifiedClaim, VerifyResponse, VerifyVerdict};
use tower::ServiceExt;

use crate::common::concept_embedder::sentences_indexed;
use crate::common::fixture_library::{install, Doc};

pub(crate) const CORPUS: &str = "falsify-harbour";
const LEDGER: &str = "The harbour ledger of the port was kept by the harbour master, who recorded every sailing and every ferry that left the port.\n\n\
The ferry master blamed the tide tables for the delays. He said the tables were wrong at the turn of the tide, and that no ferry could keep to them.\n\n\
The lighthouse keepers were paid by the harbour board, and the gulls nested on the breakwater all through the spring.\n\n\
The archive keeps the ledger now, and its reading rooms hold the folios and the catalogues of the port's sailings.\n";
const TRUE: &str = "The ferry master put the delays down to the tide tables.";
pub(crate) const PLANTED: &str = "The harbour master blamed the tide tables for the delays.";
/// A figure: proved, never falsified.
const FIGURE: &str = "The harbour master recorded 40 sailings in the ledger.";

pub(crate) fn store() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/falsify/harbour.answers.jsonl")
}

async fn harbour() -> (tempfile::TempDir, AppState) {
    harbour_at(Default::default()).await
}

/// [`harbour`], its embedders declared to serve at `locus` (OICP v0.8
/// §2.23).
pub(crate) async fn harbour_at(
    locus: ceek_serve::served::Declared,
) -> (tempfile::TempDir, AppState) {
    let tmp = tempfile::tempdir().unwrap();
    let indexes = tmp.path().join("indexes");
    std::fs::create_dir_all(&indexes).unwrap();
    let ledger = Doc {
        name: "harbour-ledger".into(),
        metadata: None,
        text: LEDGER.into(),
    };
    install(&indexes, CORPUS, &[ledger], true).await;
    let state = crate::common::concept_embedder::state_with_concepts_at(indexes, None, locus).await;
    sentences_indexed(&state, CORPUS).await;
    (tmp, state)
}

/// One claim verified at the judge tier against the ledger.
async fn verify(router: axum::Router, claim: &str) -> (VerifiedClaim, String) {
    let mut req = Request::post("/oicp/v1/verify")
        .header("content-type", "application/json")
        .header("host", "127.0.0.1:9741")
        .body(Body::from(
            serde_json::json!({"unit": claim, "tier": "judge", "corpora": [CORPUS]}).to_string(),
        ))
        .unwrap();
    let addr: SocketAddr = "127.0.0.1:55008".parse().unwrap();
    req.extensions_mut().insert(ConnectInfo(addr));
    let resp = router.oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), 1 << 22)
        .await
        .unwrap();
    let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(status, StatusCode::OK, "{body}");
    let reply: VerifyResponse =
        serde_json::from_value(body.clone()).unwrap_or_else(|e| panic!("{e}: {body}"));
    assert_eq!(reply.claims.len(), 1, "{body}");
    (reply.claims.into_iter().next().unwrap(), reply.verifier)
}

#[tokio::test]
async fn a_misattributed_fact_is_contradicted_with_its_passage_and_a_true_one_is_not() {
    let (_tmp, state) = harbour().await;
    let zai = Arc::new(Zai::replay(&store()).unwrap());
    let router = client_router(state).layer(axum::Extension(Prover(zai.clone())));

    let (planted, verifier) = verify(router.clone(), PLANTED).await;
    assert!(verifier.contains(RUNG_FALSIFY), "{verifier}");
    assert_eq!(planted.rung, RUNG_FALSIFY);
    assert_eq!(planted.verdict, VerifyVerdict::Contradicted, "{planted:?}");
    assert_eq!(planted.evidence.len(), 1, "{planted:?}");
    let cited = planted.evidence[0]
        .span
        .as_ref()
        .expect("the cited passage's span");
    assert!(
        cited
            .exact
            .contains("The ferry master blamed the tide tables"),
        "{}",
        cited.exact
    );
    let at: String = LEDGER
        .chars()
        .skip(cited.start as usize)
        .take((cited.end - cited.start) as usize)
        .collect();
    assert_eq!(cited.exact, at, "the span is cut on the stored text");
    assert!(planted.proof.is_none());

    let (true_claim, _) = verify(router.clone(), TRUE).await;
    assert_eq!(true_claim.rung, RUNG_FALSIFY);
    assert_eq!(
        true_claim.verdict,
        VerifyVerdict::Supported,
        "{true_claim:?}"
    );
    assert_eq!(
        true_claim.evidence.len(),
        1,
        "a supported claim carries its backing (PL2)"
    );
    assert_eq!(true_claim.evidence[0].verdict, VerifyVerdict::Supported);
    let backing = true_claim.evidence[0]
        .span
        .as_ref()
        .expect("the backing's span");
    assert!(
        backing
            .exact
            .contains("The ferry master blamed the tide tables"),
        "{}",
        backing.exact
    );

    assert_eq!(zai.counts().0, 0, "nothing reached Z.ai");
}

/// A claim holding a figure is proved: the replay holds no proof's calls,
/// so it is refused by name, and never falsified.
#[tokio::test]
async fn a_claim_with_a_figure_goes_to_judge_prove() {
    let (_tmp, state) = harbour().await;
    let zai = Arc::new(Zai::replay(&store()).unwrap());
    let router = client_router(state).layer(axum::Extension(Prover(zai.clone())));
    let (claim, _) = verify(router, FIGURE).await;
    assert_eq!(claim.rung, RUNG_PROVE);
    match &claim.verdict {
        VerifyVerdict::CouldNotJudge { reason } => {
            assert!(reason.contains("propose request"), "{reason}")
        }
        other => panic!("proved without a recording: {other:?}"),
    }
}

/// The live run the replay holds, recorded once:
/// `ZAI_API_KEY=… cargo test -p ceek-serve --test main record_harbour_live -- --ignored --nocapture`
/// with the store removed first, so every call is cold.
#[tokio::test]
#[ignore = "calls Z.ai: records the replay's answers"]
async fn record_harbour_live() {
    let key = std::env::var("ZAI_API_KEY").expect("ZAI_API_KEY");
    let (_tmp, state) = harbour().await;
    let zai = Arc::new(Zai::live(&store(), key).unwrap());
    let router = client_router(state).layer(axum::Extension(Prover(zai.clone())));
    for (name, claim) in [("planted", PLANTED), ("true", TRUE)] {
        let started = std::time::Instant::now();
        let (judged, _) = verify(router.clone(), claim).await;
        println!(
            "{name}: {:?} rung {} evidence {:?}; check {:.1} s",
            judged.verdict,
            judged.rung,
            judged
                .evidence
                .iter()
                .map(|e| e.span.as_ref().map(|s| s.exact.clone()))
                .collect::<Vec<_>>(),
            started.elapsed().as_secs_f64()
        );
    }
    println!("calls {:?} (fresh, recorded)", zai.counts());
}
