// SPDX-License-Identifier: AGPL-3.0-or-later
//! The instrument on a hand-made record: CEILING's example (a writer says
//! eight years; the book's two offsets make it ten), the policy as merged,
//! and the operand cut on a stored text.

use std::collections::BTreeMap;

use oicp_types::evidence::SourceRef;
use oicp_types::verify::proof::{proof_follows, FigureOutcome, Grade};
use oicp_types::verify::VerifiedClaim;
use serde_json::json;

use super::*;

fn document(name: &str) -> Document {
    Document {
        text_sha256: name.to_string(),
        extractor: "plain-text/v1".into(),
        source: SourceRef {
            id: "book.txt".into(),
            sha256: None,
        },
        metadata: None,
        record: None,
    }
}

#[test]
fn the_policy_is_c2_over_the_instruments_defaults() {
    let p = policy(C2).unwrap();
    assert!(p.year_cross && p.human_relative && !p.human && p.attested_second);
    assert_eq!(p.floor.as_str(), "0.2");
    assert_eq!(p.claim_nearly_over.as_str(), "0.5");
    assert_eq!(
        (p.max_readings, p.years_apart, p.bases.clone()),
        (64, 100, vec![1801, 1804])
    );
}

#[test]
fn an_operand_is_cut_where_its_quote_is_after_folding_quotes_and_spaces() {
    let text = "Before.  \u{201c}They were  married\u{201d} in May\u{2014}1890.";
    let (a, b) = norm_find(text, "\"They were married\" in May-1890").unwrap();
    let cut: String = text.chars().skip(a).take(b - a).collect();
    assert_eq!(cut, "\u{201c}They were  married\u{201d} in May\u{2014}1890");
    let span = operand("c", &document("d"), text, "were married").unwrap();
    assert_eq!(span.exact, "were  married");
    assert!(operand("c", &document("d"), text, "were wed").is_none());
}

/// The reader's proposal and the verifier's ledger for "they had been
/// married eight years", over a book where the wedding is in 1880 and the
/// letter ten years after it.
fn eight_years(verifier_n: u32) -> (Value, Value) {
    let proposal = json!({
        "target": {"kind": "duration", "from": "E1", "to": "E2"},
        "claim_value": {"duration": {"n": 8, "unit": "year"}, "hedge": null},
        "steps": [
            {"quote": "They were married in May 1880.", "words": "May 1880", "gives": "date",
             "event": "E1", "value": {"year": 1880, "month": 5, "day": null}, "approx": false},
            {"quote": "Ten years after the wedding she wrote.", "words": "Ten years after",
             "gives": "offset", "event": "E2", "anchor": "E1", "value": {"n": 10, "unit": "year"},
             "direction": "after", "approx": false}
        ],
        "answer": {"duration": {"n": 10, "unit": "year"}}
    });
    let ledger = json!({
        "steps": [
            {"gives": "date", "verifier": {"year": 1880, "month": 5, "day": null, "approx": false}},
            {"gives": "offset", "verifier": {"n": verifier_n, "unit": "years", "direction": "after", "approx": false}}
        ],
        "claim": {"verifier": {"n": 8, "unit": "year", "hedge": null}}
    });
    (proposal, ledger)
}

fn spans(proposal: &Value) -> (Vec<Option<Span>>, BTreeMap<String, String>) {
    let mut texts = BTreeMap::new();
    let spans = proposal["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|st| {
            let quote = st["quote"].as_str().unwrap();
            texts.insert(quote.to_string(), quote.to_string());
            operand("bank", &document(quote), quote, quote)
        })
        .collect();
    (spans, texts)
}

#[test]
fn the_eight_years_flag_is_proved_and_follows_from_its_proof() {
    let (proposal, ledger) = eight_years(10);
    let (operands, texts) = spans(&proposal);
    let proved = prove(Some(&proposal), &ledger, &policy(C2).unwrap(), &operands);
    assert_eq!(
        (proved.verdict, proved.tier),
        (Verdict::Contradicted, Some(Tier::Proved))
    );
    let proof = proved.proof.clone().unwrap();
    assert_eq!(proof.of.value.as_deref(), Some("10"));
    assert_eq!(proof.of.conclusion.figure, FigureOutcome::Fails);
    let mut claim: VerifiedClaim = serde_json::from_value(json!({
        "start": 0, "end": 33, "exact": "They had been married eight years",
        "class": "checkable", "verdict": {"kind": "contradicted"},
        "rung": "judge/prove", "operating_point": "uncalibrated"
    }))
    .unwrap();
    assert_eq!(claim.verdict, proved.claim_verdict());
    claim.proof = Some(proof);
    assert_eq!(proof_follows(&claim, &texts), Ok(()));
}

#[test]
fn a_value_the_verifier_read_otherwise_never_flags() {
    let (proposal, ledger) = eight_years(8);
    let (operands, _) = spans(&proposal);
    let proved = prove(Some(&proposal), &ledger, &policy(C2).unwrap(), &operands);
    // Two readings of the offset: the reader's ten fails the claim, the
    // verifier's eight holds it.
    assert_eq!(proved.verdict, Verdict::SupportedUnderAReading);
    let proof = proved.proof.unwrap();
    assert_eq!(proof.of.readings.len(), 2);
    assert_eq!(proof.of.conclusion.grade, Some(Grade::ProvedUnderReadings));
}

/// "The letters were `n` years apart" over two dated letters whose years
/// are not read, 5 May and 30 June: 56 days, or that a whole number of
/// years further apart, up to YEARS_APART (100).
fn years_apart(n: u32) -> (Value, Value) {
    let proposal = json!({
        "target": {"kind": "duration", "from": "E1", "to": "E2"},
        "claim_value": {"duration": {"n": n, "unit": "year"}, "hedge": null},
        "steps": [
            {"quote": "Her letter is dated the fifth of May.", "words": "the fifth of May",
             "gives": "date", "event": "E1", "value": {"year": null, "month": 5, "day": 5},
             "approx": false},
            {"quote": "His answer is dated the thirtieth of June.", "words": "the thirtieth of June",
             "gives": "date", "event": "E2", "value": {"year": null, "month": 6, "day": 30},
             "approx": false}
        ],
        "answer": {"duration": {"n": 56, "unit": "day"}}
    });
    let ledger = json!({
        "steps": [
            {"gives": "date", "verifier": {"year": null, "month": 5, "day": 5, "approx": false}},
            {"gives": "date", "verifier": {"year": null, "month": 6, "day": 30, "approx": false}}
        ],
        "claim": {"verifier": {"n": n, "unit": "year", "hedge": null}}
    });
    (proposal, ledger)
}

/// YEARS_APART's boundary, which no development claim sits on: the frozen
/// instrument (`distill.decide` under `policies/c2.json`, run on these
/// records) holds 100 years apart under a reading and contradicts 101.
#[test]
fn unread_years_reach_exactly_years_apart_and_no_further() {
    for (n, verdict) in [
        (100, Verdict::SupportedUnderAReading),
        (101, Verdict::Contradicted),
    ] {
        let (proposal, ledger) = years_apart(n);
        let (operands, texts) = spans(&proposal);
        let proved = prove(Some(&proposal), &ledger, &policy(C2).unwrap(), &operands);
        assert_eq!(
            (proved.verdict, proved.tier, proved.value),
            (verdict, Some(Tier::ProvedUnderReadings), Some((56.0, 56.0))),
            "{n} years apart"
        );
        let mut claim: VerifiedClaim = serde_json::from_value(json!({
            "start": 0, "end": 0, "exact": "", "class": "checkable",
            "verdict": proved.claim_verdict(), "rung": "judge/prove",
            "operating_point": "uncalibrated"
        }))
        .unwrap();
        claim.proof = proved.proof;
        assert_eq!(proof_follows(&claim, &texts), Ok(()), "{n} years apart");
    }
}

#[test]
fn an_attested_judgement_that_contradicts_is_held() {
    let proposal = json!({"target": {"kind": "verdict"}});
    let ledger = json!({"steps": [], "claim": {}, "verdict": {
        "about": "this source", "verdict": "contradicts", "quotes": ["x"], "located": [true]}});
    let proved = prove(Some(&proposal), &ledger, &policy(C2).unwrap(), &[]);
    assert_eq!(proved.verdict, Verdict::NotProved);
    assert_eq!(proved.fail.as_deref(), Some(JUDGEMENT_HELD));
}
