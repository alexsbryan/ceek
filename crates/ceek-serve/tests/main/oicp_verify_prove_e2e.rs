// SPDX-License-Identifier: AGPL-3.0-or-later
//! `POST /oicp/v1/verify` at the `judge` tier, rung `judge/prove` (OICP
//! v0.7 §2.19; zoracite order c3-proof, row P2b), end to end with the
//! network down: a recorded live run of the instrument over Walden,
//! replayed.
//!
//! The claim is zoracite's development item walden-01
//! (`explorations/proof-distill/items-fresh2/walden.items.jsonl`): Thoreau
//! lived at the pond 26 months, from the first night in the house (4 July
//! 1845) to the day he left (6 September 1847). Its planted twin says 36.
//! The book is the text zoracite's `zoracite-bank-walden` corpus stores
//! (`fixtures/prove/walden.txt`, Project Gutenberg #205, pinned by its
//! name), installed here as ingest stores it.
//!
//! `fixtures/prove/walden-01.answers.jsonl` is every answer the live run
//! got from Z.ai, recorded by request hash by
//! `record_walden_01_live` (ignored: it needs the network and the key). A
//! replay answers from it alone, so a prompt changed by one character
//! misses its recording, and the claim is `could_not_judge`, naming it.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode};
use ceek_serve::routes_oicp_verify_prove::{follows_or_not_judged, Prover, RUNG_PROVE};
use ceek_serve::server::client_router;
use ceek_serve::state::AppState;
use kernel_types::Sha256Hash;
use oicp_client::zai::Zai;
use oicp_types::features;
use oicp_types::verify::proof::{proof_follows, Grade};
use oicp_types::verify::{
    ClaimSpecificKind, VerifiedClaim, VerifyResponse, VerifyTier, VerifyVerdict,
};
use oicp_types::ProviderManifest;
use tower::ServiceExt;

use crate::common::fixture_library::{install, state_over, Doc};

const CORPUS: &str = "zoracite-bank-walden";
const WALDEN: &str = include_str!("../fixtures/prove/walden.txt");
/// The stored text's name in zoracite's corpus.
const WALDEN_SHA256: &str = "6f7e030abc0464005b97878bd4de7171045aaecdaa78426fc0bbc127071b26ff";
const TRUE: &str = "Thoreau lived in his house at Walden Pond for 26 months, from the first night he spent in it to the day he left the pond.";
const PLANTED: &str = "Thoreau lived in his house at Walden Pond for 36 months, from the first night he spent in it to the day he left the pond.";

fn store() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/prove/walden-01.answers.jsonl")
}

async fn walden() -> (tempfile::TempDir, AppState) {
    assert_eq!(Sha256Hash::of_str(WALDEN).to_hex(), WALDEN_SHA256);
    let tmp = tempfile::tempdir().unwrap();
    let indexes = tmp.path().join("indexes");
    std::fs::create_dir_all(&indexes).unwrap();
    let book = Doc {
        name: "thoreau1854".into(),
        metadata: None,
        text: WALDEN.into(),
    };
    install(&indexes, CORPUS, &[book], true).await;
    (tmp, state_over(indexes).await)
}

async fn post(
    router: axum::Router,
    path: &str,
    body: Option<serde_json::Value>,
) -> (StatusCode, serde_json::Value) {
    let req = match body {
        Some(b) => Request::post(path)
            .header("content-type", "application/json")
            .body(Body::from(b.to_string())),
        None => Request::get(path).body(Body::empty()),
    };
    let mut req = req.unwrap();
    req.headers_mut()
        .insert("host", "127.0.0.1:9741".parse().unwrap());
    let addr: SocketAddr = "127.0.0.1:55006".parse().unwrap();
    req.extensions_mut().insert(ConnectInfo(addr));
    let resp = router.oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), 1 << 22)
        .await
        .unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

/// One claim verified at the judge tier against Walden, and the seconds
/// it took.
async fn verify(router: axum::Router, claim: &str) -> (VerifiedClaim, String, f64) {
    let started = Instant::now();
    let (status, body) = post(
        router,
        "/oicp/v1/verify",
        Some(serde_json::json!({"unit": claim, "tier": "judge", "corpora": [CORPUS]})),
    )
    .await;
    let took = started.elapsed().as_secs_f64();
    assert_eq!(status, StatusCode::OK, "{body}");
    let reply: VerifyResponse =
        serde_json::from_value(body.clone()).unwrap_or_else(|e| panic!("{e}: {body}"));
    assert_eq!(reply.claims.len(), 1, "{body}");
    (
        reply.claims.into_iter().next().unwrap(),
        reply.verifier,
        took,
    )
}

/// What the replay must show of each claim: the verdict, a proof that
/// follows from Walden's text, and for the twin the book's 26 months.
fn judged_as_recorded(claim: &VerifiedClaim, contradicted: bool) {
    let texts = [(WALDEN_SHA256.to_string(), WALDEN.to_string())].into();
    assert_eq!(claim.rung, RUNG_PROVE);
    let want = if contradicted {
        VerifyVerdict::Contradicted
    } else {
        VerifyVerdict::Supported
    };
    assert_eq!(
        claim.verdict,
        want,
        "{}",
        serde_json::to_string(claim).unwrap()
    );
    let proof = claim
        .proof
        .as_ref()
        .expect("a proved claim carries its proof");
    assert!(
        matches!(
            proof.of.conclusion.grade,
            Some(Grade::Proved | Grade::ProvedUnderReadings)
        ),
        "computed, not attested: {:?}",
        proof.of.conclusion
    );
    assert_eq!(proof_follows(claim, &texts), Ok(()));
    for span in &proof.operands {
        assert_eq!(span.document.text_sha256, WALDEN_SHA256);
        let cut: String = WALDEN
            .chars()
            .skip(span.start as usize)
            .take((span.end - span.start) as usize)
            .collect();
        assert_eq!(
            cut, span.exact,
            "an operand is Walden's own words at its range"
        );
    }
    if contradicted {
        assert_eq!(proof.of.value.as_deref(), Some("26"), "the book's value");
        assert_eq!(
            proof.of.figure.unit.map(|u| u.as_str()),
            Some("month"),
            "in the claim's unit"
        );
    }
    // The claim's figure named where it stands (v0.6 §2.15), so a client
    // can put the source's value in its place (zoracite c3-proof Z3): one
    // quantity spelling the figure as the claim states it, at its range.
    let stated = &proof.of.figure.written;
    let named: Vec<_> = claim
        .specifics
        .iter()
        .filter(|s| s.kind == ClaimSpecificKind::Quantity && &s.exact == stated)
        .collect();
    let [figure] = named[..] else {
        panic!(
            "one quantity names the figure {stated:?}: {:?}",
            claim.specifics
        );
    };
    let at: String = claim
        .exact
        .chars()
        .skip((figure.start - claim.start) as usize)
        .take((figure.end - figure.start) as usize)
        .collect();
    assert_eq!(&at, stated, "the figure where the claim states it");
}

/// Failing input (c3-proof P2b): the judge tier was not offered, and a
/// claim the instrument proves had no route to the writer. Replayed with
/// the network down, Walden decides walden-01 supported and its planted
/// twin contradicted, each proved, the twin carrying the book's 26 months.
#[tokio::test]
async fn walden_01_and_its_planted_twin_replay_offline_with_their_proofs() {
    let (_tmp, state) = walden().await;
    let zai = Arc::new(Zai::replay(&store()).expect("the recorded run is committed"));
    let router = client_router(state).layer(axum::Extension(Prover(zai.clone())));

    let (status, manifest) = post(router.clone(), "/oicp/v1/capabilities", None).await;
    assert_eq!(status, StatusCode::OK);
    let manifest: ProviderManifest = serde_json::from_value(manifest).unwrap();
    assert!(manifest
        .features
        .iter()
        .any(|f| f == features::EVIDENCE_VERIFY_PROOFS));
    let tiers = manifest.knowledge.unwrap().evidence.unwrap().verify_tiers;
    assert!(tiers.contains(&VerifyTier::Judge));

    let (true_claim, verifier, _) = verify(router.clone(), TRUE).await;
    assert!(
        verifier.contains(
            "judge/prove policy=c2 + judge/falsify line=f0-confirm zai/glm-5.3-flash calls=replay"
        ),
        "{verifier}"
    );
    judged_as_recorded(&true_claim, false);
    let (planted, _, _) = verify(router, PLANTED).await;
    judged_as_recorded(&planted, true);

    // PL14 before the reply: the same proof under a verdict it does not
    // give is never sent.
    let texts = [(WALDEN_SHA256.to_string(), WALDEN.to_string())].into();
    let mut tampered = true_claim.clone();
    tampered.verdict = VerifyVerdict::Contradicted;
    let held = follows_or_not_judged(tampered, &texts);
    assert!(
        held.proof.is_none(),
        "a proof that does not follow is not sent"
    );
    match &held.verdict {
        VerifyVerdict::CouldNotJudge { reason } => {
            assert!(reason.contains("PL14: Verdict"), "{reason}")
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(
        follows_or_not_judged(true_claim.clone(), &texts),
        true_claim
    );
    let (fresh, recorded) = zai.counts();
    assert_eq!(fresh, 0, "a replay never reaches Z.ai");
    println!("replayed {recorded} recorded answers");
}

/// A host with no prover offers no judge tier and no proofs, and refuses
/// the tier by name.
#[tokio::test]
async fn without_a_prover_the_judge_tier_is_not_offered() {
    let (_tmp, state) = walden().await;
    let router = client_router(state);
    let (_, manifest) = post(router.clone(), "/oicp/v1/capabilities", None).await;
    let manifest: ProviderManifest = serde_json::from_value(manifest).unwrap();
    assert!(!manifest
        .features
        .iter()
        .any(|f| f == features::EVIDENCE_VERIFY_PROOFS));
    let (status, body) = post(
        router,
        "/oicp/v1/verify",
        Some(serde_json::json!({"unit": TRUE, "tier": "judge", "corpora": [CORPUS]})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
}

/// A claim the run never asked is refused by the replay, never sent: the
/// claim is `could_not_judge`, naming the request it holds no answer for.
#[tokio::test]
async fn a_request_the_recording_never_saw_is_refused_not_sent() {
    let (_tmp, state) = walden().await;
    let zai = Arc::new(Zai::replay(&store()).unwrap());
    let router = client_router(state).layer(axum::Extension(Prover(zai.clone())));
    let (claim, _, _) = verify(router, "Thoreau lived at Walden Pond for 27 months.").await;
    match &claim.verdict {
        VerifyVerdict::CouldNotJudge { reason } => {
            assert!(
                reason.contains("no answer recorded for this propose request"),
                "{reason}"
            );
        }
        other => panic!("judged without a recording: {other:?}"),
    }
    assert!(claim.proof.is_none());
    assert_eq!(zai.counts().0, 0);
}

/// The live run the replay holds, recorded once:
/// `ZAI_API_KEY=… cargo test -p ceek-serve --test main record_walden_01_live -- --ignored --nocapture`
/// with the store removed first, so every call is cold. Prints each
/// claim's check time; the first is the source's time to its first verdict.
#[tokio::test]
#[ignore = "calls Z.ai: records the replay's answers"]
async fn record_walden_01_live() {
    let key = std::env::var("ZAI_API_KEY").expect("ZAI_API_KEY");
    let started = Instant::now();
    let (_tmp, state) = walden().await;
    let zai = Arc::new(Zai::live(&store(), key).unwrap());
    let router = client_router(state).layer(axum::Extension(Prover(zai.clone())));
    let installed = started.elapsed().as_secs_f64();
    for (name, claim) in [("walden-01", TRUE), ("walden-01-p", PLANTED)] {
        let (judged, _, took) = verify(router.clone(), claim).await;
        let proof = judged.proof.as_ref();
        println!(
            "{name}: {:?} grade {:?} value {:?} {:?}; check {took:.1} s",
            judged.verdict,
            proof.and_then(|p| p.of.conclusion.grade),
            proof.and_then(|p| p.of.value.clone()),
            proof.and_then(|p| p.of.figure.unit),
        );
    }
    println!(
        "installed in {installed:.1} s; source to every verdict {:.1} s; calls {:?} (fresh, recorded)",
        started.elapsed().as_secs_f64(),
        zai.counts()
    );
}
