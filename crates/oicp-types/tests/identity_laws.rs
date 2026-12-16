// SPDX-License-Identifier: AGPL-3.0-or-later
//! The wire laws of OICP v0.8's identity (`docs/oicp-v0.8.md` §2.21;
//! corpus-engine-core order cec-p1-contract, row cec-p1-identity), each a
//! test: I1 a reply or a manifest without it is v0.7's bytes, I2 `identity`
//! is one added member a reply reads back with, and I3 the report reads back
//! as it was encoded, its optional members absent, never `null`.
//!
//! `fixtures/replies-v0.7.jsonl` was encoded by this crate at 3efcca0,
//! before v0.8: a verify reply, an align reply, a consult reply and the
//! manifest's evidence endpoints, one per line.

use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};

use oicp_types::consult::ConsultResponse;
use oicp_types::evidence::{
    AlignResponse, CorpusTexts, EvidenceEndpoints, IdentityReport, ReplyIdentity, TierVerifier,
    Unavailable,
};
use oicp_types::verify::{VerifyResponse, VerifyTier};

const V0_7: &str = include_str!("fixtures/replies-v0.7.jsonl");

fn line(n: usize) -> &'static str {
    V0_7.lines().nth(n).expect("a fixture line")
}

/// `wire` decoded as `T` and encoded again.
fn again<T: DeserializeOwned + Serialize>(wire: &str) -> (T, String) {
    let decoded: T = serde_json::from_str(wire).unwrap();
    let encoded = serde_json::to_string(&decoded).unwrap();
    (decoded, encoded)
}

/// `wire` with `"identity": {...}` appended, as v0.8 writes it: last.
fn with_identity(wire: &str) -> String {
    format!(
        "{},\"identity\":{{\"boot\":\"5f0c2a\",\"generation\":3}}}}",
        &wire[..wire.len() - 1]
    )
}

/// I1: without identity, each reply and the evidence endpoints encode
/// exactly as at v0.7, byte for byte, and gain no member.
#[test]
fn i1_a_reply_without_identity_encodes_exactly_as_v0_7() {
    let (verify, wire) = again::<VerifyResponse>(line(0));
    assert!(verify.identity.is_none());
    assert_eq!(wire, line(0));
    let (align, wire) = again::<AlignResponse>(line(1));
    assert!(align.identity.is_none());
    assert_eq!(wire, line(1));
    let (consult, wire) = again::<ConsultResponse>(line(2));
    assert!(consult.identity.is_none());
    assert_eq!(wire, line(2));
    let (endpoints, wire) = again::<EvidenceEndpoints>(line(3));
    assert!(endpoints.identity_endpoint.is_none());
    assert_eq!(wire, line(3));
}

/// I2: `identity` is one member added after v0.7's, and a reply carrying
/// it reads back with it and with every v0.7 member as it was.
#[test]
fn i2_identity_is_one_added_member_and_reads_back() {
    let named = ReplyIdentity {
        boot: "5f0c2a".into(),
        generation: 3,
    };
    let (verify, wire) = again::<VerifyResponse>(&with_identity(line(0)));
    assert_eq!(wire, with_identity(line(0)));
    assert_eq!(verify.identity.as_ref(), Some(&named));
    let v0_7: VerifyResponse = serde_json::from_str(line(0)).unwrap();
    assert_eq!(
        VerifyResponse {
            identity: None,
            ..verify
        },
        v0_7
    );
    let (align, wire) = again::<AlignResponse>(&with_identity(line(1)));
    assert_eq!(wire, with_identity(line(1)));
    assert_eq!(align.identity.as_ref(), Some(&named));
    let (consult, wire) = again::<ConsultResponse>(&with_identity(line(2)));
    assert_eq!(wire, with_identity(line(2)));
    assert_eq!(consult.identity, Some(named));
}

/// I3: the report reads back as it was encoded; a host that serves no
/// verify, no consult and no corpus it could not digest sends none of those
/// members, never `null`.
#[test]
fn i3_the_report_reads_back_as_it_was_encoded() {
    let report = IdentityReport {
        boot: "5f0c2a".into(),
        generation: 7,
        contracts: vec!["oicp-v0.7".into(), "oicp-v0.8".into()],
        verifiers: vec![
            TierVerifier {
                tier: VerifyTier::Fast,
                verifier: "verify/3 fast".into(),
            },
            TierVerifier {
                tier: VerifyTier::Judge,
                verifier: "verify/3 judge".into(),
            },
        ],
        aligner: "align/3 norm/0".into(),
        consulter: Some("consult rev=0".into()),
        corpora: vec![CorpusTexts {
            corpus_id: "fixture".into(),
            texts_digest: "ab".repeat(32),
        }],
        corpora_unavailable: vec![Unavailable {
            corpus_id: "old".into(),
            reason: "texts not stored".into(),
        }],
    };
    let (back, wire) = again::<IdentityReport>(&serde_json::to_string(&report).unwrap());
    assert_eq!(back, report);
    let v: Value = serde_json::from_str(&wire).unwrap();
    assert_eq!(
        v["verifiers"][1],
        json!({"tier": "judge", "verifier": "verify/3 judge"})
    );
    assert_eq!(report.verifier(VerifyTier::Judge), Some("verify/3 judge"));
    assert_eq!(report.verifier(VerifyTier::Checker), None);
    assert_eq!(
        report.texts_digest("fixture"),
        Some("ab".repeat(32).as_str())
    );
    assert_eq!(report.names().generation, 7);

    let bare = IdentityReport {
        verifiers: Vec::new(),
        consulter: None,
        corpora: Vec::new(),
        corpora_unavailable: Vec::new(),
        ..report
    };
    let v = serde_json::to_value(&bare).unwrap();
    assert_eq!(
        v,
        json!({"boot": "5f0c2a", "generation": 7, "contracts": ["oicp-v0.7", "oicp-v0.8"],
               "aligner": "align/3 norm/0", "corpora": []})
    );
    assert_eq!(serde_json::from_value::<IdentityReport>(v).unwrap(), bare);
}
