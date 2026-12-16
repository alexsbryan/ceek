// SPDX-License-Identifier: AGPL-3.0-or-later
//! The laws of OICP v0.7's proof on the wire (`docs/oicp-v0.7.md` §2.19;
//! spec/ONTOLOGY.md §4.2, an Addition ratified 2026-10-24), each a test:
//! V1 a claim without a proof is v0.6's bytes, V2 a proof reads back as it
//! was encoded, V3 every closed set has one spelling table and anything
//! outside a proof's shape is refused, and PL14, a claim follows from its
//! proof (its check landed with P2, zoracite order c3-proof row P2a).
//!
//! `fixtures/verified-claim-v0.6.json` was encoded by this crate at
//! 947693c, before v0.7 (`cargo test -p oicp-types --test proof_laws`
//! passed there). `fixtures/proofs-v0.7.jsonl` holds one proof per line,
//! its derivation in JCS member order.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Debug;

use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};

use oicp_types::verify::proof::{
    proof_follows, Admits, AgeGapDirection, By, Combination, Combine, Exact, FigureOutcome, Gives,
    Grade, Hedge, OffsetDirection, Pick, Proof, Reduction, Rounding, TargetKind, Unit, Weekday,
    Why,
};
use oicp_types::verify::VerifiedClaim;

const V0_6: &str = include_str!("fixtures/verified-claim-v0.6.json");
const PROOFS: &str = include_str!("fixtures/proofs-v0.7.jsonl");

fn proofs() -> Vec<&'static str> {
    PROOFS.lines().collect()
}

fn proof_value(line: usize) -> Value {
    serde_json::from_str(proofs()[line]).unwrap()
}

/// The v0.6 claim with `proof` appended, as v0.7 writes it: last.
fn claim_with(proof: &str) -> String {
    let v0_6 = V0_6.trim_end();
    format!("{},\"proof\":{proof}}}", &v0_6[..v0_6.len() - 1])
}

/// The decode error for `value` as `T`, which must be one.
fn refused<T: DeserializeOwned + Debug>(value: Value) -> String {
    match serde_json::from_value::<T>(value) {
        Ok(decoded) => panic!("decoded, never refused: {decoded:?}"),
        Err(error) => error.to_string(),
    }
}

/// V1: a claim without a proof encodes exactly as in v0.6, byte for byte,
/// and gains no `proof` member.
#[test]
fn v1_a_claim_without_a_proof_encodes_exactly_as_v0_6() {
    let claim: VerifiedClaim = serde_json::from_str(V0_6.trim_end()).unwrap();
    assert!(claim.proof.is_none());
    let encoded = serde_json::to_string(&claim).unwrap();
    assert_eq!(encoded, V0_6.trim_end());
    assert!(!encoded.contains("\"proof\""));
}

/// V2: a proof reads back as it was encoded, alone and on a claim, for
/// every target kind, every `gives`, every pick, every conclusion and
/// grade, a refused term and an attested answer.
#[test]
fn v2_a_proof_reads_back_as_it_was_encoded() {
    let mut kinds = BTreeSet::new();
    let mut gives = BTreeSet::new();
    let mut picks = BTreeSet::new();
    let mut outcomes = BTreeSet::new();
    let mut grades = BTreeSet::new();
    let (mut refused_term, mut attested_answer) = (false, false);
    for line in proofs() {
        let proof: Proof = serde_json::from_str(line).unwrap();
        assert_eq!(serde_json::to_string(&proof).unwrap(), line);

        let claim: VerifiedClaim = serde_json::from_str(&claim_with(line)).unwrap();
        assert_eq!(claim.proof.as_ref(), Some(&proof));
        assert_eq!(serde_json::to_string(&claim).unwrap(), claim_with(line));

        let of = &proof.of;
        kinds.insert(of.target.kind().as_str());
        outcomes.insert(of.conclusion.figure.as_str());
        grades.insert(of.conclusion.grade.map_or("(none)", Grade::as_str));
        attested_answer |= of.answer.is_some() && of.second.is_some();
        for term in &of.terms {
            gives.insert(term.read.gives.as_str());
            refused_term |= term.read.admits == Admits::Refused;
        }
        for reading in &of.readings {
            for pick in &reading.picks {
                picks.insert(match pick {
                    Pick::Agreed => "agreed",
                    Pick::Reader => "reader",
                    Pick::Verifier => "verifier",
                    Pick::Chosen(_) => "chosen",
                    Pick::Refused => "refused",
                });
            }
        }
    }
    fn all<T>(table: &[(T, &'static str)]) -> BTreeSet<&'static str> {
        table.iter().map(|(_, n)| *n).collect()
    }
    assert_eq!(kinds, all(TargetKind::NAMES));
    assert_eq!(gives, all(Gives::NAMES));
    assert_eq!(picks, all(By::NAMES));
    assert_eq!(outcomes, all(FigureOutcome::NAMES));
    let mut every_grade = all(Grade::NAMES);
    every_grade.insert("(none)");
    assert_eq!(grades, every_grade);
    assert!(refused_term && attested_answer);
}

/// One closed set's table: every member spells, decodes and is named by
/// its spelling, and no two share one.
fn spelled_by_its_table<T>(table: &[(T, &'static str)], as_str: fn(T) -> &'static str)
where
    T: Copy + PartialEq + Debug + Serialize + DeserializeOwned,
{
    let spellings: BTreeSet<_> = table.iter().map(|(_, n)| *n).collect();
    assert_eq!(spellings.len(), table.len(), "a spelling twice");
    for (member, name) in table {
        assert_eq!(as_str(*member), *name);
        assert_eq!(serde_json::to_value(member).unwrap(), json!(name));
        assert_eq!(serde_json::from_value::<T>(json!(name)).unwrap(), *member);
    }
}

/// V3: every closed set is spelled by its one table, both ways, and a name
/// outside it is refused by the set's name, in a proof and in a claim
/// carrying one, never read as a default.
#[test]
fn v3_every_closed_set_is_spelled_by_its_one_table_and_an_unknown_name_is_refused() {
    spelled_by_its_table(Combination::NAMES, Combination::as_str);
    spelled_by_its_table(Reduction::NAMES, Reduction::as_str);
    spelled_by_its_table(TargetKind::NAMES, TargetKind::as_str);
    spelled_by_its_table(Combine::NAMES, Combine::as_str);
    spelled_by_its_table(Gives::NAMES, Gives::as_str);
    spelled_by_its_table(Unit::NAMES, Unit::as_str);
    spelled_by_its_table(OffsetDirection::NAMES, OffsetDirection::as_str);
    spelled_by_its_table(AgeGapDirection::NAMES, AgeGapDirection::as_str);
    spelled_by_its_table(Weekday::NAMES, Weekday::as_str);
    spelled_by_its_table(By::NAMES, By::as_str);
    spelled_by_its_table(Hedge::NAMES, Hedge::as_str);
    spelled_by_its_table(Rounding::NAMES, Rounding::as_str);
    spelled_by_its_table(FigureOutcome::NAMES, FigureOutcome::as_str);
    spelled_by_its_table(Grade::NAMES, Grade::as_str);

    // (proof, member, a name outside its set, the set as the error names it)
    let unknown = [
        (0, "/of/combination", "ratio", "combination"),
        (0, "/of/terms/0/reduction", "sum", "reduction"),
        (0, "/of/target/kind", "statement", "target kind"),
        (2, "/of/target/combine", "product", "combine"),
        (0, "/of/terms/0/read/gives", "season", "gives"),
        (0, "/of/figure/unit", "fortnight", "unit"),
        (
            1,
            "/of/terms/3/read/reader/direction",
            "later",
            "offset direction",
        ),
        (
            1,
            "/of/terms/1/read/reader/direction",
            "elder",
            "age gap direction",
        ),
        (1, "/of/terms/4/read/reader/weekday", "Tuesday", "weekday"),
        (0, "/of/readings/0/picks/0/by", "guessed", "read-by"),
        (1, "/of/figure/by", "guessed", "read-by"),
        (0, "/of/figure/hedge", "about", "hedge"),
        (0, "/of/figure/rounding", "down", "rounding"),
        (0, "/of/conclusion/figure", "holds_mostly", "conclusion"),
        (0, "/of/conclusion/grade", "certain", "grade"),
    ];
    for (line, member, name, set) in unknown {
        let mut proof = proof_value(line);
        *proof.pointer_mut(member).unwrap() = json!(name);
        let error = refused::<Proof>(proof.clone());
        assert!(
            error.contains(&format!("unknown {set} `{name}`")),
            "{member} = {name}: {error}"
        );
        let mut claim: Value = serde_json::from_str(V0_6.trim_end()).unwrap();
        claim["proof"] = proof;
        refused::<VerifiedClaim>(claim);
    }
}

/// V3: a proof out of its shape is refused, never defaulted: a value term
/// carries `reader`, a link `options`, a refused term nothing of a value;
/// a pick names an option exactly when chosen; a target and a term carry
/// exactly their kind's members; numbers are exact strings; no member is
/// unknown and none required is missing.
#[test]
fn v3_a_proof_out_of_shape_is_refused_never_defaulted() {
    type Edit = fn(&mut Value);
    let cases: [(usize, &str, &str, Edit); 16] = [
        (0, "a value term with options", "carries `reader`", |p| {
            p["of"]["terms"][0]["read"]["options"] = json!(["1"]);
        }),
        (2, "a link term with a reader", "carries `options`", |p| {
            p["of"]["terms"][1]["read"]["reader"] = json!({"n": "1"});
        }),
        (
            3,
            "a refused term with a value",
            "a refused term carries no value",
            |p| {
                p["of"]["terms"][2]["read"]["reader"] =
                    json!({"approx": false, "day": 1, "month": 3, "year": null});
            },
        ),
        (3, "refused false", "`refused` is true or absent", |p| {
            p["of"]["terms"][2]["read"]["refused"] = json!(false);
        }),
        (0, "a value term with no reader", "carries `reader`", |p| {
            let read = p["of"]["terms"][0]["read"].as_object_mut().unwrap();
            read.remove("reader");
        }),
        (
            1,
            "a chosen pick without its option",
            "a chosen pick names its option",
            |p| {
                p["of"]["readings"][0]["picks"][2] = json!({"by": "chosen"});
            },
        ),
        (
            0,
            "an agreed pick with an option",
            "only a chosen pick names an option",
            |p| {
                p["of"]["readings"][0]["picks"][0] = json!({"by": "agreed", "option": 0});
            },
        ),
        (
            0,
            "a duration target without its end",
            "lacks one of its members",
            |p| {
                p["of"]["target"].as_object_mut().unwrap().remove("to");
            },
        ),
        (
            4,
            "a date target with a duration's member",
            "a member of another kind",
            |p| {
                p["of"]["target"]["from"] = json!("E0");
            },
        ),
        (
            0,
            "a date term without its event",
            "a date term names its event",
            |p| {
                let read = p["of"]["terms"][0]["read"].as_object_mut().unwrap();
                read.remove("event");
            },
        ),
        (
            0,
            "a date term naming a person",
            "a date term names no person",
            |p| {
                p["of"]["terms"][0]["read"]["person"] = json!("Ann");
            },
        ),
        (
            0,
            "a date term reading a number",
            "unknown field `n`",
            |p| {
                p["of"]["terms"][0]["read"]["reader"] = json!({"n": "4"});
            },
        ),
        (
            0,
            "a float where an exact number stands",
            "expected a string",
            |p| {
                p["of"]["policy"]["floor"] = json!(0.2);
            },
        ),
        (2, "a ratio over zero", "not an exact number `4/0`", |p| {
            p["of"]["terms"][0]["read"]["reader"]["n"] = json!("4/0");
        }),
        (0, "an unknown member", "unknown field `tier`", |p| {
            p["of"]["tier"] = json!("proved");
        }),
        (0, "the policy missing", "missing field `policy`", |p| {
            p["of"].as_object_mut().unwrap().remove("policy");
        }),
    ];
    for (line, what, why, edit) in cases {
        let mut proof = proof_value(line);
        edit(&mut proof);
        let error = refused::<Proof>(proof);
        assert!(error.contains(why), "{what}: {error}");
    }
    // Exact numbers: a decimal or p/q, signed, nothing else.
    for good in ["0", "-3", "1.25", "-1/2", "1/5"] {
        assert!(Exact::new(good).is_some(), "{good}");
    }
    for bad in [
        "", "-", "1.", ".5", "1e3", "0.2.1", "1/0", "1/", "+1", " 1", "½",
    ] {
        assert!(Exact::new(bad).is_none(), "{bad}");
    }
}

/// The v0.6 claim carrying `proof` with `verdict` as its verdict.
fn claim_carrying(proof: Value, verdict: &str) -> VerifiedClaim {
    let mut claim: Value = serde_json::from_str(V0_6.trim_end()).unwrap();
    claim["verdict"] = json!({ "kind": verdict });
    claim["proof"] = proof;
    serde_json::from_value(claim).unwrap()
}

/// PL14: a verified claim carrying a proof follows from it. Each operand's
/// quote is found at its range in a held text, each read term's words lie
/// inside its operand's `exact`, its readings are those its terms admit,
/// every step re-solves, and its conclusion, grade and value are the ones
/// that follow; each tampered copy breaks the binding it names. The proof
/// is fixture 0, a 56-day duration between two dated entries whose years
/// are read, which holds at grade proved.
#[test]
fn pl14_a_verified_claim_follows_from_its_proof() {
    let none = BTreeMap::new();
    let held = claim_carrying(proof_value(0), "supported");
    assert_eq!(proof_follows(&held, &none), Ok(()));

    // The operands' texts, held: each `exact` at its range.
    let mut texts = BTreeMap::new();
    for span in &held.proof.as_ref().unwrap().operands {
        let text = format!("{}{}", " ".repeat(span.start as usize), span.exact);
        texts.insert(span.document.text_sha256.clone(), text);
    }
    assert_eq!(proof_follows(&held, &texts), Ok(()));
    let moved = texts
        .iter()
        .map(|(k, v)| (k.clone(), format!(" {v}")))
        .collect::<BTreeMap<_, _>>();
    assert_eq!(proof_follows(&held, &moved), Err(Why::Quote));

    let mut words = proof_value(0);
    words["of"]["terms"][0]["read"]["words"] = json!("6 May");
    let mut reader = proof_value(0);
    reader["of"]["terms"][0]["read"]["reader"]["day"] = json!(6);
    let mut step = proof_value(0);
    step["of"]["readings"][0]["steps"][0]["edges"][1]["interval"] = json!([692682, 692682]);
    let mut both = proof_value(0);
    both["of"]["terms"][0]["read"]["reader"]["day"] = json!(6);
    both["of"]["terms"][0]["read"]["verifier"]["day"] = json!(6);
    let mut dropped = proof_value(0);
    dropped["of"]["readings"] = json!([]);
    let mut conclusion = proof_value(0);
    conclusion["of"]["conclusion"]["figure"] = json!("fails");
    let mut value = proof_value(0);
    value["of"]["value"] = json!("57");
    let mut operands = proof_value(0);
    operands["of"]["terms"][1]["operands"] = json!([0, 1]);
    for (tampered, why) in [
        (words, Why::Words),
        (reader, Why::Readings),
        (step, Why::Arithmetic),
        (both, Why::Arithmetic),
        (dropped, Why::Readings),
        (conclusion, Why::Conclusion),
        (value, Why::Conclusion),
        (operands, Why::Operands),
    ] {
        let claim = claim_carrying(tampered, "supported");
        assert_eq!(proof_follows(&claim, &none), Err(why));
    }
    // The claim's own verdict follows from the conclusion too.
    let flagged = claim_carrying(proof_value(0), "contradicted");
    assert_eq!(proof_follows(&flagged, &none), Err(Why::Verdict));
    // A claim without a proof has nothing to follow from.
    let bare: VerifiedClaim = serde_json::from_str(V0_6.trim_end()).unwrap();
    assert_eq!(proof_follows(&bare, &none), Ok(()));
}
