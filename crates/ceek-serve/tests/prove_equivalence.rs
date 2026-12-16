// SPDX-License-Identifier: AGPL-3.0-or-later
//! P2's equivalence test (zoracite order c3-proof, the order's gate for
//! P2): the frozen instrument's recorded development runs, decided again by
//! [`ceek_serve::prove`] from the same proposals and ledgers, move no
//! verdict, tier or value.
//!
//! `fixtures/prove/glm1-c8.jsonl` is zoracite's
//! `explorations/proof-distill/out/unified/glm1-c8/{seen,fresh1,fresh2,ruler}`
//! (development data, decided under `policies/c2.json` by `redecide.py`),
//! converted once by `explorations/proof-distill/to_cec.py`, which keeps
//! what `decide` reads and checks that Python decides the kept rows as
//! recorded. It is pinned by sha256 here.
//!
//! One difference is by design and counted apart, never as moved: an
//! attested judgement (a reading of the source's own words) that
//! contradicts flagged in glm1-c8 under c2's composition only with the
//! falsifier line (`compose.py`), which this slice leaves out, so here it
//! is held.
//!
//! No stored text is held here: each step's operand is its quote, standing
//! as a text of its own named by its sha256, so PL1 binds each quote to
//! itself, and PL14 is judged on every proof the instrument builds.

use std::collections::{BTreeMap, BTreeSet};

use ceek_serve::prove::{self, JUDGEMENT_HELD};
use kernel_types::Sha256Hash;
use oicp_types::evidence::{Document, SourceRef, Span};
use oicp_types::verify::proof::{proof_follows, Proof};
use oicp_types::verify::VerifiedClaim;
use serde_json::{json, Value};

const FIXTURE: &str = include_str!("fixtures/prove/glm1-c8.jsonl");
/// `python3 to_cec.py` printed it when it wrote the fixture.
const PINNED: &str = "de699512cfbee3a702a30ff2445a0c2563995ee5550d6556ebee431a41f175f2";

/// The test's binding: a quote is a text of its own.
fn operand(quote: &str) -> Span {
    let name = Sha256Hash::of_str(quote).to_hex();
    Span {
        corpus_id: "glm1-c8".into(),
        document: Document {
            text_sha256: name,
            extractor: "quote-as-text/test".into(),
            source: SourceRef {
                id: "quote".into(),
                sha256: None,
            },
            metadata: None,
            record: None,
        },
        start: 0,
        end: quote.chars().count() as u64,
        exact: quote.to_string(),
        prefix: String::new(),
        suffix: String::new(),
        locator: None,
    }
}

fn claim_with(proof: Proof, verdict: Value) -> VerifiedClaim {
    let mut claim: VerifiedClaim = serde_json::from_value(json!({
        "start": 0, "end": 0, "exact": "", "class": "checkable", "verdict": verdict,
        "rung": "judge/prove", "operating_point": "uncalibrated"
    }))
    .unwrap();
    claim.proof = Some(proof);
    claim
}

#[derive(Default, Debug)]
struct Tally {
    rows: usize,
    no_ledger: usize,
    same: usize,
    held: usize,
    moved: usize,
    proofs: usize,
}

#[test]
fn every_development_decision_is_reproduced_from_its_proposal_and_ledger() {
    let digest = Sha256Hash::of_str(FIXTURE).to_hex();
    assert_eq!(digest, PINNED, "the fixture is not the one to_cec.py wrote");
    let policy = prove::policy(prove::C2).unwrap();

    let mut tallies: BTreeMap<String, Tally> = BTreeMap::new();
    let mut moved = Vec::new();
    let mut outside = Vec::new();
    let mut unfollowed = Vec::new();
    let mut fails = BTreeSet::new();
    for line in FIXTURE.lines() {
        let row: Value = serde_json::from_str(line).unwrap();
        let set = row["set"].as_str().unwrap().to_string();
        let id = row["id"].as_str().unwrap();
        let tally = tallies.entry(set.clone()).or_default();
        tally.rows += 1;
        let Some(ledger) = row.get("ledger") else {
            tally.no_ledger += 1; // failed before a ledger: redecide.py keeps it as it was
            continue;
        };
        let proposal = row.get("proposal").filter(|p| !p.is_null());
        let steps = proposal
            .and_then(|p| p.get("steps"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut texts = BTreeMap::new();
        let operands: Vec<Option<Span>> = steps
            .iter()
            .map(|st| {
                st.get("quote").and_then(Value::as_str).map(|q| {
                    let span = operand(q);
                    texts.insert(span.document.text_sha256.clone(), q.to_string());
                    span
                })
            })
            .collect();
        let got = prove::prove(proposal, ledger, &policy, &operands);

        let rec = &row["recorded"];
        let value = got.value.map(|(lo, hi)| vec![lo, hi]);
        let recorded_value = rec["value"]
            .as_array()
            .map(|v| v.iter().map(|x| x.as_f64().unwrap()).collect::<Vec<_>>());
        let same = rec["verdict"].as_str() == Some(got.verdict.as_str())
            && rec["tier"].as_str() == got.tier.map(|t| t.as_str())
            && recorded_value == value;
        if let Some(fail) = &got.fail {
            fails.insert(fail.clone());
            if fail.starts_with("outside the instrument's shape") {
                outside.push(format!("{set} {id}: {fail}"));
            }
        }
        if same {
            tally.same += 1;
        } else if ledger.get("verdict").is_some()
            && rec["verdict"] == "contradicted"
            && got.fail.as_deref() == Some(JUDGEMENT_HELD)
        {
            tally.held += 1;
        } else {
            tally.moved += 1;
            moved.push(format!(
                "{set} {id}: {}/{} {} -> {}/{} {:?} ({:?})",
                rec["verdict"],
                rec["tier"],
                rec["value"],
                got.verdict.as_str(),
                got.tier.map_or("None", |t| t.as_str()),
                value,
                got.fail
            ));
        }
        if let Some(proof) = got.proof.clone() {
            tally.proofs += 1;
            let encoded = serde_json::to_string(&proof).unwrap();
            let decoded: Proof = serde_json::from_str(&encoded).unwrap();
            assert_eq!(decoded, proof, "{set} {id}: the proof does not read back");
            let verdict = serde_json::to_value(got.claim_verdict()).unwrap();
            if let Err(why) = proof_follows(&claim_with(proof, verdict), &texts) {
                unfollowed.push(format!("{set} {id}: {why:?}"));
            }
        }
    }
    for (set, t) in &tallies {
        println!(
            "{set}: {} rows, {} decided again ({} without a ledger); same {}, attested judgements held {}, moved {}; {} proofs",
            t.rows,
            t.rows - t.no_ledger,
            t.no_ledger,
            t.same,
            t.held,
            t.moved,
            t.proofs
        );
    }
    println!("fail reasons: {fails:?}");
    assert!(
        moved.is_empty(),
        "moved {}:\n{}",
        moved.len(),
        moved.join("\n")
    );
    assert!(
        outside.is_empty(),
        "outside the shape:\n{}",
        outside.join("\n")
    );
    assert!(
        unfollowed.is_empty(),
        "PL14 does not hold:\n{}",
        unfollowed.join("\n")
    );
    let total: usize = tallies.values().map(|t| t.rows).sum();
    assert_eq!(total, 453);
}
