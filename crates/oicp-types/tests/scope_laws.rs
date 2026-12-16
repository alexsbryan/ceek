// SPDX-License-Identifier: AGPL-3.0-or-later
//! The wire laws of OICP v0.8's scope (`docs/oicp-v0.8.md` §2.22;
//! corpus-engine-core order cec-p1-contract, row cec-p1-scope), each a test:
//! S1 a request without `documents` or `exclude`, and a reply without
//! `documents_unavailable`, is v0.8's bytes before the row; S2 each is one
//! member appended last that reads back; S3 an exclusion overlaps exactly the
//! ranges of its own text that share a code point with it.
//!
//! `fixtures/requests-replies-v0.8.jsonl` was encoded by this crate at
//! d8b5258 (main, with §2.21 and before §2.22): a verify, an align, a consult
//! and a sentence search request, then a verify, an align, a consult and a
//! search reply, one per line, every optional member of the time present.

use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::json;

use oicp_types::consult::{ConsultRequest, ConsultResponse};
use oicp_types::evidence::{reasons, AlignRequest, AlignResponse, DocumentUnavailable, Excluded};
use oicp_types::verify::{VerifyRequest, VerifyResponse};
use oicp_types::{KnowledgeSearchRequest, KnowledgeSearchResponse};

const V0_8: &str = include_str!("fixtures/requests-replies-v0.8.jsonl");

fn line(n: usize) -> &'static str {
    V0_8.lines().nth(n).expect("a fixture line")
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

fn excluded() -> Vec<Excluded> {
    vec![Excluded {
        text_sha256: "cd".repeat(32),
        start: 4,
        end: 19,
    }]
}

fn unheld() -> Vec<DocumentUnavailable> {
    vec![DocumentUnavailable {
        text_sha256: "ef".repeat(32),
        reason: reasons::TEXT_NOT_HELD.into(),
    }]
}

/// S1: without the scope's members, every request and reply encodes exactly
/// as before the row, byte for byte, and decodes with them empty.
#[test]
fn s1_an_unscoped_request_and_its_reply_encode_exactly_as_before() {
    let (verify, wire) = again::<VerifyRequest>(line(0));
    assert!(verify.documents.is_empty() && verify.exclude.is_empty());
    assert_eq!(wire, line(0));
    let (align, wire) = again::<AlignRequest>(line(1));
    assert!(align.documents.is_empty() && align.exclude.is_empty());
    assert_eq!(wire, line(1));
    let (consult, wire) = again::<ConsultRequest>(line(2));
    assert!(consult.documents.is_empty() && consult.exclude.is_empty());
    assert_eq!(wire, line(2));
    let (search, wire) = again::<KnowledgeSearchRequest>(line(3));
    assert!(search.exclude.is_empty() && !search.documents.is_empty());
    assert_eq!(wire, line(3));

    let (verify, wire) = again::<VerifyResponse>(line(4));
    assert!(verify.documents_unavailable.is_empty());
    assert_eq!(wire, line(4));
    let (align, wire) = again::<AlignResponse>(line(5));
    assert!(align.documents_unavailable.is_empty());
    assert_eq!(wire, line(5));
    let (consult, wire) = again::<ConsultResponse>(line(6));
    assert!(consult.documents_unavailable.is_empty());
    assert_eq!(wire, line(6));
    let (search, wire) = again::<KnowledgeSearchResponse>(line(7));
    assert!(search.documents_unavailable.is_empty());
    assert_eq!(wire, line(7));
}

/// S2: `documents` and `exclude` on a request, and `documents_unavailable`
/// on a reply, are members appended after every earlier one, and read back.
#[test]
fn s2_the_scope_is_members_appended_last_that_read_back() {
    let names = json!(["ab".repeat(32)]).to_string();
    // Encoded from the struct, so its members are in declaration order.
    let ranges = serde_json::to_string(&excluded()).unwrap();
    let scoped = |wire: &str| appended(&appended(wire, "documents", &names), "exclude", &ranges);

    let (verify, wire) = again::<VerifyRequest>(&scoped(line(0)));
    assert_eq!(wire, scoped(line(0)));
    assert_eq!((verify.documents.len(), verify.exclude), (1, excluded()));
    let (align, wire) = again::<AlignRequest>(&scoped(line(1)));
    assert_eq!(wire, scoped(line(1)));
    assert_eq!((align.documents.len(), align.exclude), (1, excluded()));
    let (consult, wire) = again::<ConsultRequest>(&scoped(line(2)));
    assert_eq!(wire, scoped(line(2)));
    assert_eq!((consult.documents.len(), consult.exclude), (1, excluded()));
    let search_wire = appended(line(3), "exclude", &ranges);
    let (search, wire) = again::<KnowledgeSearchRequest>(&search_wire);
    assert_eq!(wire, search_wire);
    assert_eq!(search.exclude, excluded());

    let named = serde_json::to_string(&unheld()).unwrap();
    for n in 4..8 {
        let wire = appended(line(n), "documents_unavailable", &named);
        let back = match n {
            4 => again::<VerifyResponse>(&wire).1,
            5 => again::<AlignResponse>(&wire).1,
            6 => again::<ConsultResponse>(&wire).1,
            _ => again::<KnowledgeSearchResponse>(&wire).1,
        };
        assert_eq!(back, wire, "line {n}");
    }
    let align: AlignResponse =
        serde_json::from_str(&appended(line(5), "documents_unavailable", &named)).unwrap();
    assert_eq!(align.documents_unavailable, unheld());
    assert_eq!(
        serde_json::to_value(&unheld()[0]).unwrap(),
        json!({"text_sha256": "ef".repeat(32), "reason": "text not held"})
    );
}

/// S3: an exclusion overlaps a range of its own text exactly when the two
/// share a code point; touching is not overlapping, and an empty range
/// overlaps nothing.
#[test]
fn s3_an_exclusion_overlaps_what_shares_a_code_point_with_it() {
    let x = &excluded()[0];
    let own = "cd".repeat(32);
    assert!(x.overlaps(&own, 0, 5));
    assert!(x.overlaps(&own, 18, 30));
    assert!(x.overlaps(&own, 6, 8));
    assert!(x.overlaps(&own, 0, 40));
    assert!(!x.overlaps(&own, 0, 4), "ends where it starts");
    assert!(!x.overlaps(&own, 19, 25), "starts where it ends");
    assert!(!x.overlaps(&own, 10, 10), "an empty range");
    assert!(!x.overlaps(&"ab".repeat(32), 4, 19), "another text");
    let empty = Excluded {
        text_sha256: own.clone(),
        start: 7,
        end: 7,
    };
    assert!(!empty.overlaps(&own, 0, 40));
}
