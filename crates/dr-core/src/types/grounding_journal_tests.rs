// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai shared/crates/sovereign-contracts/src/types/grounding_journal_tests.rs@4b029d3d0
//! Tests for `grounding_journal`, moved out under `#[path]` to keep the
//! module under its size band (ARCH §3.1).
//!
//! Campaign record, carved (cec-s1-1-dr-loop): the tests of the carved
//! record's census vocabulary. Kept: the one test over `GateCallMechanism`
//! alone (upstream lines 156-187). Cut, with the stream they test: the
//! decision/correction round trips, the flag-rate and coverage stats, the
//! stream append, the pre-census line and the stream marker.

use super::*;

/// Every mechanism carries its own name. A duplicated label would make
/// two mechanisms indistinguishable in the census — which is precisely
/// the blindness this type was added to end (ARCH §10.6).
#[test]
fn every_gate_call_mechanism_has_a_distinct_label() {
    use std::collections::HashSet;
    let all = [
        GateCallMechanism::ClaimExtraction,
        GateCallMechanism::ValueExtraction,
        GateCallMechanism::ClaimList,
        GateCallMechanism::PerClaimJudge,
        GateCallMechanism::ChunkJudge,
        GateCallMechanism::SpecificsScan,
        GateCallMechanism::BatchedSupport,
        GateCallMechanism::LocatedSpanTriage,
        GateCallMechanism::Surgery,
        GateCallMechanism::Rewrite,
        GateCallMechanism::Retry,
        GateCallMechanism::ShortGuardRetry,
        GateCallMechanism::Citation,
        GateCallMechanism::SentenceSweep,
        GateCallMechanism::EvidenceSufficiency,
    ];
    let labels: HashSet<&str> = all.iter().map(|m| m.label()).collect();
    assert_eq!(labels.len(), all.len(), "two mechanisms share a name");
    // The wire token and the reader's word are the same string, so a
    // census joining on either cannot pick the wrong one.
    for m in all {
        let wire = serde_json::to_string(&m).unwrap();
        assert_eq!(wire, format!("\"{}\"", m.label()));
    }
}
