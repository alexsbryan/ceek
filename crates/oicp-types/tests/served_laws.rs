// SPDX-License-Identifier: AGPL-3.0-or-later
//! The wire laws of OICP v0.8's served (`docs/oicp-v0.8.md` §2.23;
//! corpus-engine-core order cec-p1-contract, row cec-p1-served), each a
//! test: V1 a request without `oicp`, and a reply without `served`, is v0.8's
//! bytes before the row; V2 each is one member appended last that reads
//! back; V3 the envelope is v0.3 §3's, its privacy read and `local_only`
//! when unsaid, and the locus and the refusal are their stated shapes.
//!
//! `fixtures/requests-replies-v0.8-scoped.jsonl` was encoded by this crate
//! at 60a5d79 (main, with §2.21 and §2.22 and before §2.23): a verify, an
//! align, a consult, a sentence search and an install request, then a
//! verify, an align, a consult and a search reply and an install's progress,
//! one per line, every optional member of the time present.

use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::json;

use oicp_types::consult::{ConsultRequest, ConsultResponse};
use oicp_types::evidence::{
    reasons, AlignRequest, AlignResponse, Locus, LocusRefusal, PrivacyEnvelope, ServedSlot,
};
use oicp_types::verify::{VerifyRequest, VerifyResponse};
use oicp_types::{
    CorpusInstallRequest, CorpusProgressResponse, InferenceRequirements, KnowledgeSearchRequest,
    KnowledgeSearchResponse, ShardingPrivacy,
};

const SCOPED: &str = include_str!("fixtures/requests-replies-v0.8-scoped.jsonl");

fn line(n: usize) -> &'static str {
    SCOPED.lines().nth(n).expect("a fixture line")
}

/// `wire` decoded as `T` and encoded again.
fn again<T: DeserializeOwned + Serialize>(wire: &str) -> (T, String) {
    let decoded: T = serde_json::from_str(wire).unwrap();
    let encoded = serde_json::to_string(&decoded).unwrap();
    (decoded, encoded)
}

/// `wire` with `,"<member>":<value>` appended before its closing brace.
fn appended(wire: &str, member: &str, value: &str) -> String {
    format!("{},\"{member}\":{value}}}", &wire[..wire.len() - 1])
}

fn served() -> Vec<ServedSlot> {
    vec![
        ServedSlot {
            slot: "embed".into(),
            model: "embedder".into(),
            locus: Locus::OwnWeights,
            calls: Some(3),
        },
        ServedSlot {
            slot: "checker".into(),
            model: "judge".into(),
            locus: Locus::OnThisMachine,
            calls: Some(1),
        },
    ]
}

/// V1: without the row's members, every request and reply encodes exactly
/// as before it, byte for byte, and decodes with them absent.
#[test]
fn v1_a_request_without_an_envelope_and_its_reply_encode_exactly_as_before() {
    let (verify, wire) = again::<VerifyRequest>(line(0));
    assert!(verify.oicp.is_none() && !verify.documents.is_empty());
    assert_eq!(wire, line(0));
    let (align, wire) = again::<AlignRequest>(line(1));
    assert!(align.oicp.is_none());
    assert_eq!(wire, line(1));
    let (consult, wire) = again::<ConsultRequest>(line(2));
    assert!(consult.oicp.is_none());
    assert_eq!(wire, line(2));
    let (search, wire) = again::<KnowledgeSearchRequest>(line(3));
    assert!(search.oicp.is_none());
    assert_eq!(wire, line(3));
    let (install, wire) = again::<CorpusInstallRequest>(line(4));
    assert!(install.oicp.is_none() && install.allow_lookups);
    assert_eq!(wire, line(4));

    let (verify, wire) = again::<VerifyResponse>(line(5));
    assert!(verify.served.is_none() && !verify.documents_unavailable.is_empty());
    assert_eq!(wire, line(5));
    let (align, wire) = again::<AlignResponse>(line(6));
    assert!(align.served.is_none());
    assert_eq!(wire, line(6));
    let (consult, wire) = again::<ConsultResponse>(line(7));
    assert!(consult.served.is_none());
    assert_eq!(wire, line(7));
    let (search, wire) = again::<KnowledgeSearchResponse>(line(8));
    assert!(search.served.is_none());
    assert_eq!(wire, line(8));
    let (progress, wire) = again::<CorpusProgressResponse>(line(9));
    assert!(progress.progress["fixture"].served.is_none());
    assert_eq!(wire, line(9));
}

/// V2: `oicp` on a request and `served` on a reply are one member appended
/// after every earlier one, and read back; `served: []` is a member, not an
/// absence.
#[test]
fn v2_the_envelope_and_served_are_members_appended_last_that_read_back() {
    let envelope = json!({"privacy": {"sharding": "local_only"}}).to_string();
    for n in 0..5 {
        let wire = appended(line(n), "oicp", &envelope);
        let (sharding, back) = match n {
            0 => {
                let (r, w) = again::<VerifyRequest>(&wire);
                (r.oicp.map(|e| e.sharding()), w)
            }
            1 => {
                let (r, w) = again::<AlignRequest>(&wire);
                (r.oicp.map(|e| e.sharding()), w)
            }
            2 => {
                let (r, w) = again::<ConsultRequest>(&wire);
                (r.oicp.map(|e| e.sharding()), w)
            }
            3 => {
                let (r, w) = again::<KnowledgeSearchRequest>(&wire);
                (r.oicp.map(|e| e.sharding()), w)
            }
            _ => {
                let (r, w) = again::<CorpusInstallRequest>(&wire);
                (r.oicp.map(|e| e.sharding()), w)
            }
        };
        assert_eq!(back, wire, "line {n}");
        assert_eq!(sharding, Some(ShardingPrivacy::LocalOnly), "line {n}");
    }

    let named = serde_json::to_string(&served()).unwrap();
    for (n, value) in (5..9).flat_map(|n| [(n, named.as_str()), (n, "[]")]) {
        let wire = appended(line(n), "served", value);
        let (served, back) = match n {
            5 => {
                let (r, w) = again::<VerifyResponse>(&wire);
                (r.served, w)
            }
            6 => {
                let (r, w) = again::<AlignResponse>(&wire);
                (r.served, w)
            }
            7 => {
                let (r, w) = again::<ConsultResponse>(&wire);
                (r.served, w)
            }
            _ => {
                let (r, w) = again::<KnowledgeSearchResponse>(&wire);
                (r.served, w)
            }
        };
        assert_eq!(back, wire, "line {n}");
        let expected = if value == "[]" {
            Vec::new()
        } else {
            self::served()
        };
        assert_eq!(served, Some(expected), "line {n}");
    }

    let uncounted: Vec<ServedSlot> = served()
        .into_iter()
        .map(|s| ServedSlot { calls: None, ..s })
        .collect();
    let entry = serde_json::to_string(&uncounted).unwrap();
    let wire = line(9).replacen(
        "\"documents_unlisted\":3}",
        &format!("\"documents_unlisted\":3,\"served\":{entry}}}"),
        1,
    );
    let (progress, back) = again::<CorpusProgressResponse>(&wire);
    assert_eq!(back, wire);
    assert_eq!(progress.progress["fixture"].served, Some(uncounted));
    assert!(!entry.contains("calls"), "an uncounted slot names no count");
}

/// V3: the envelope is v0.3 §3's. Its privacy is read and the rest of an
/// inference envelope ignored; one that does not say is `local_only`
/// (§3.1); each locus and the refusal are their stated wire shapes.
#[test]
fn v3_the_envelope_is_v0_3s_and_the_locus_and_refusal_are_their_stated_shapes() {
    let unsaid: PrivacyEnvelope = serde_json::from_value(json!({})).unwrap();
    assert_eq!(
        unsaid.sharding(),
        ShardingPrivacy::LocalOnly,
        "§3.1's default"
    );
    let mesh: PrivacyEnvelope =
        serde_json::from_value(json!({"privacy": {"sharding": "mesh_allowed"}})).unwrap();
    assert_eq!(mesh.sharding(), ShardingPrivacy::MeshAllowed);
    let whole = serde_json::to_value(
        InferenceRequirements::new()
            .with_sharding(ShardingPrivacy::MeshAllowed)
            .with_request_id("r-1")
            .with_forward_budget(2),
    )
    .unwrap();
    let read: PrivacyEnvelope = serde_json::from_value(whole).unwrap();
    assert_eq!(read, mesh, "an inference envelope is read for its privacy");
    assert_eq!(
        serde_json::to_value(PrivacyEnvelope::local_only()).unwrap(),
        json!({"privacy": {"sharding": "local_only"}})
    );

    let names: Vec<serde_json::Value> = [
        Locus::OwnWeights,
        Locus::OnThisMachine,
        Locus::AnotherMachine,
        Locus::ThirdParty,
        Locus::Undeclared,
    ]
    .iter()
    .map(|l| serde_json::to_value(l).unwrap())
    .collect();
    assert_eq!(
        names,
        [
            "own_weights",
            "on_this_machine",
            "another_machine",
            "third_party",
            "undeclared"
        ]
    );
    let refusal = LocusRefusal {
        error: reasons::NOT_SERVED_ON_THIS_MACHINE.into(),
        slot: "checker".into(),
        model: "judge".into(),
        locus: Locus::ThirdParty,
    };
    assert_eq!(
        serde_json::to_value(&refusal).unwrap(),
        json!({"error": "not served on this machine", "slot": "checker", "model": "judge", "locus": "third_party"})
    );
    assert_eq!(reasons::LOCUS_NOT_DECLARED, "locus not declared");
}
