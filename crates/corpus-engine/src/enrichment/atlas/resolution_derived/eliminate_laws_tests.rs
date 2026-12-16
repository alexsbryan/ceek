// SPDX-License-Identifier: AGPL-3.0-or-later
//! The elimination laws E1-E7 (spec/ONTOLOGY.md §4.1, an Addition ratified
//! 2026-10-23), each a test through
//! `derive_attributes` over parcels and couriers.

use serde_json::json;

use super::eliminate_tests::{
    carrying, derive, derive_atoms, load, outcome_names, run_one, run_one_statements,
    support_claims, value_id, Doc, Stmt, WORLD,
};
use super::*;

fn only(stmts: &[Stmt], ids: &[String]) -> Vec<Stmt> {
    stmts
        .iter()
        .filter(|s| ids.iter().any(|id| id == s.id))
        .cloned()
        .collect()
}

fn without(stmts: &[Stmt], id: &str) -> Vec<Stmt> {
    stmts.iter().filter(|s| s.id != id).cloned().collect()
}

fn reasons(line: &DerivedValue) -> Vec<String> {
    match &line.outcome {
        DerivedOutcome::Pending { reasons, .. } => reasons.clone(),
        other => panic!("not pending: {}", other.label()),
    }
}

/// E1: elimination happens only within one document's closed world, its
/// declared records of the subjects' and the values' types. A document that
/// declares no values closes no world: its subjects are pending, said so,
/// and counted as pending. A statement whose evidence is in another document
/// never enters a world, though it is about one of its records.
#[test]
fn e1_elimination_is_only_within_a_document_s_declared_records() {
    let open = Doc {
        key: "run-3",
        metadata: json!({"crates": ["hazel"]}),
    };
    let mut stmts = run_one_statements();
    stmts.push(carrying(
        "h1",
        "run-3",
        "hazel",
        "Ines",
        Some("carries"),
        None,
        "Ines carries the hazel crate.",
    ));
    // In run-3's text, about run-1's amber: no part of run-1's world.
    stmts.push(carrying(
        "h2",
        "run-3",
        "amber",
        "Joss",
        Some("carries"),
        None,
        "Joss carries the amber crate.",
    ));
    let lines = derive(WORLD, &[run_one(), open], &stmts);
    let hazel = &lines["hazel"];
    assert_eq!(hazel.outcome.label(), "pending");
    assert!(
        reasons(hazel)[0]
            .contains("declares 1 `parcel` and 0 `courier` records: the world is not closed"),
        "{:?}",
        reasons(hazel)
    );
    let amber = &lines["amber"];
    assert_eq!(outcome_names(amber), ("decided", vec!["Ines".to_string()]));
    assert!(!amber
        .eliminate
        .as_ref()
        .unwrap()
        .basis_claims
        .contains(&"h2".to_string()));

    // A record two documents declare is in no one world.
    let twice = Doc {
        key: "run-4",
        metadata: json!({"crates": ["amber"], "couriers": ["Ines"]}),
    };
    let lines = derive(WORLD, &[run_one(), twice], &run_one_statements());
    assert!(
        reasons(&lines["amber"])[0].contains("2 documents declare this subject"),
        "{:?}",
        reasons(&lines["amber"])
    );
}

/// E2: an unknown is never a negative. A statement whose polarity is unread
/// rules nothing out; a one-of group such a statement may belong to is set
/// aside rather than read as a smaller group, which would say more than its
/// source; a count among a part of the subjects whose part is not known is
/// set aside.
#[test]
fn e2_an_unknown_field_is_never_a_negative() {
    let lines = derive(WORLD, &[run_one()], &run_one_statements());
    let cedar = &lines["cedar"];
    assert_eq!(
        outcome_names(cedar),
        ("ambiguous", vec!["Ines".to_string(), "Kemi".to_string()]),
        "c7 (Ines, polarity unread) rules Ines out of nothing"
    );
    let history = &cedar.eliminate.as_ref().unwrap().history;
    let c7 = history.iter().find(|h| h["claim"] == "c7").unwrap();
    assert!(c7["set_aside"].as_str().unwrap().contains("`said`"), "{c7}");

    // Kemi's polarity-unread statement may be a member of Kemi's leg-2 group.
    let mut stmts = run_one_statements();
    stmts.push(carrying(
        "c8",
        "run-1",
        "cedar",
        "Kemi",
        None,
        None,
        "Kemi looked at the cedar tube.",
    ));
    let lines = derive(WORLD, &[run_one()], &stmts);
    let dune = &lines["dune"];
    assert_eq!(
        dune.outcome.label(),
        "ambiguous",
        "the group is not read smaller"
    );
    let c4 = dune.eliminate.as_ref().unwrap().history[0].clone();
    assert!(
        c4["set_aside"]
            .as_str()
            .unwrap()
            .contains("may hold a statement read only in part (c8)"),
        "{c4}"
    );

    // A count among a part, the part an attribute no source reads.
    let unread_part = WORLD
        .replacen(
            "{ name = \"list\", type = \"text\" },",
            "{ name = \"list\", type = \"text\" },\n  { name = \"shelf\", type = \"text\" },",
            1,
        )
        .replacen("subject_field = \"list\"", "subject_field = \"shelf\"", 1);
    let lines = derive(&unread_part, &[run_one()], &run_one_statements());
    assert_eq!(
        outcome_names(&lines["birch"]).0,
        "ambiguous",
        "the count of crates says nothing"
    );
    let birch = lines["birch"].eliminate.as_ref().unwrap();
    assert!(birch.support.iter().all(|p| p.fact != "count"));
}

/// E3: every outcome cites the statements it rests on, each with its quote,
/// and its support is a minimal set of facts: the support's statements alone give
/// the same outcome, and without any one fact's statements (a one-of group's
/// together: one fact) it does not hold. The same for each eliminated value.
#[test]
fn e3_every_outcome_cites_its_statements_and_its_support_is_minimal() {
    let all = run_one_statements();
    let lines = derive(WORLD, &[run_one()], &all);
    let claims = |premises: &[EliminatePremise]| -> Vec<Vec<String>> {
        premises
            .iter()
            .map(|p| p.statements.iter().map(|s| s.claim.clone()).collect())
            .collect()
    };
    // The statements of `facts` less the `skip`th fact's.
    let less = |facts: &[Vec<String>], skip: usize| -> Vec<Stmt> {
        let ids: Vec<String> = facts
            .iter()
            .enumerate()
            .filter(|(k, _)| *k != skip)
            .flat_map(|(_, ids)| ids.clone())
            .collect();
        only(&all, &ids)
    };
    for (name, line) in &lines {
        let audit = line.eliminate.as_ref().unwrap();
        for premise in audit
            .support
            .iter()
            .chain(audit.eliminated.iter().flat_map(|e| &e.support))
        {
            for s in &premise.statements {
                let stated = all.iter().find(|x| x.id == s.claim).unwrap();
                assert_eq!(
                    s.quote, stated.quote,
                    "{name}: a premise quotes its statement"
                );
            }
        }
        if line.outcome.label() == "decided" {
            let facts = claims(&audit.support);
            let alone = derive(WORLD, &[run_one()], &less(&facts, usize::MAX));
            assert_eq!(
                outcome_names(&alone[name]),
                outcome_names(line),
                "{name}: its support alone"
            );
            for k in 0..facts.len() {
                let fewer = derive(WORLD, &[run_one()], &less(&facts, k));
                assert_ne!(
                    outcome_names(&fewer[name]),
                    outcome_names(line),
                    "{name}: its support less {:?}",
                    facts[k]
                );
            }
        }
        for eliminated in &audit.eliminated {
            let facts = claims(&eliminated.support);
            let ruled_out = |stmts: &[Stmt]| {
                let l = derive(WORLD, &[run_one()], stmts);
                l[name]
                    .eliminate
                    .as_ref()
                    .unwrap()
                    .eliminated
                    .iter()
                    .any(|e| e.value == eliminated.value)
            };
            assert!(
                ruled_out(&less(&facts, usize::MAX)),
                "{name}: {} by its support alone",
                eliminated.value
            );
            for k in 0..facts.len() {
                assert!(
                    !ruled_out(&less(&facts, k)),
                    "{name}: {} less {:?}",
                    eliminated.value,
                    facts[k]
                );
            }
        }
    }
}

/// The second run: two couriers carry the fig crate.
fn run_two() -> (Doc, Vec<Stmt>) {
    (
        Doc {
            key: "run-2",
            metadata: json!({"crates": ["fig"], "sacks": ["gum"], "couriers": ["Lior", "Mona"]}),
        },
        vec![
            carrying(
                "d1",
                "run-2",
                "fig",
                "Lior",
                Some("carries"),
                None,
                "Lior carries the fig crate.",
            ),
            carrying(
                "d2",
                "run-2",
                "gum",
                "Mona",
                Some("carries"),
                None,
                "Mona carries the gum sack.",
            ),
            carrying(
                "d3",
                "run-2",
                "fig",
                "Mona",
                Some("carries"),
                None,
                "Mona carries the fig crate as well.",
            ),
            load(
                "d4",
                "run-2",
                "Mona",
                1,
                "parcel",
                "Mona carries one parcel.",
            ),
        ],
    )
}

/// E4: a conflict is typed and names its statements, and nothing is dropped
/// to make the world consistent: every subject of the world conflicts, no
/// value is written, every statement stays in the basis, and the named
/// statements are a minimal set that cannot all hold.
#[test]
fn e4_a_conflict_is_typed_names_its_statements_and_drops_nothing() {
    let (doc, stmts) = run_two();
    let (lines, entities) = derive_atoms(WORLD, &[doc], &stmts);
    let fig = &lines["fig"];
    assert_eq!(fig.outcome.label(), "conflict");
    let support = support_claims(fig);
    assert_eq!(support, ["d1", "d3"]);
    for line in lines.values() {
        assert_eq!(line.outcome.label(), "conflict");
        assert_eq!(
            line.eliminate.as_ref().unwrap().basis_claims,
            ["d1", "d2", "d3", "d4"]
        );
    }
    assert!(entities
        .iter()
        .all(|e| !e.attributes.contains_key("carrier")));
    let (doc, _) = run_two();
    let alone = derive(WORLD, &[doc], &only(&stmts, &support));
    assert_eq!(alone["fig"].outcome.label(), "conflict");
    for id in &support {
        let (doc, _) = run_two();
        let less = derive(WORLD, &[doc], &without(&only(&stmts, &support), id));
        assert_ne!(less["fig"].outcome.label(), "conflict", "less {id}");
    }
}

/// E5: the fold is deterministic and replays with no model: the same
/// statements in another order give the same lines, byte for byte. (It is
/// handed no model: `derive_attributes` takes none.)
#[test]
fn e5_the_fold_is_deterministic_in_any_order() {
    let mut stmts = run_one_statements();
    let (doc, two) = run_two();
    stmts.extend(two);
    let forward = derive(WORLD, &[run_one(), doc], &stmts);
    stmts.reverse();
    let (doc, _) = run_two();
    let backward = derive(WORLD, &[run_one(), doc], &stmts);
    assert_eq!(forward.len(), backward.len());
    for (name, line) in &forward {
        assert_eq!(
            serde_json::to_string(line).unwrap(),
            serde_json::to_string(&backward[name]).unwrap(),
            "{name}"
        );
    }
}

/// E6: the polarity's words are the recipe's, and the fact kinds are code's:
/// the same statements under other words give the same outcomes and
/// supports, and only the rule's fingerprint changes.
#[test]
fn e6_the_words_are_the_recipe_s_and_the_fact_kinds_code_s() {
    let words = [
        ("carries", "has it"),
        ("lacks", "never had"),
        ("one of", "perhaps"),
    ];
    let mut renamed = WORLD.to_string();
    for (from, to) in words {
        renamed = renamed.replace(&format!("\"{from}\""), &format!("\"{to}\""));
    }
    let stmts: Vec<Stmt> = run_one_statements()
        .into_iter()
        .map(|mut s| {
            for (name, value) in s.fields.iter_mut() {
                if *name == "said" {
                    if let Some(v) = value {
                        let to = words.iter().find(|(f, _)| v == f).unwrap().1;
                        *v = json!(to);
                    }
                }
            }
            s
        })
        .collect();
    let before = derive(WORLD, &[run_one()], &run_one_statements());
    let after = derive(&renamed, &[run_one()], &stmts);
    for (name, line) in &before {
        let other = &after[name];
        assert_eq!(outcome_names(line), outcome_names(other), "{name}");
        assert_eq!(support_claims(line), support_claims(other), "{name}");
        assert_ne!(
            line.eliminate.as_ref().unwrap().rule_fingerprint,
            other.eliminate.as_ref().unwrap().rule_fingerprint
        );
    }
}

/// E7: the result is derived, never a decision: each line is the fold's,
/// after RESOLVE, its source the derivation; a decided subject's record holds
/// the value and an undecided one's holds none, its outcome kept beside the
/// attribute.
#[test]
fn e7_the_result_is_derived_never_a_decision() {
    let (lines, entities) = derive_atoms(WORLD, &[run_one()], &run_one_statements());
    for line in lines.values() {
        assert_eq!(line.stage, DeriveStage::AfterResolve);
        assert_eq!(line.derived, "parcel_carrier");
        assert_eq!(line.by.source, "derived:parcel_carrier");
    }
    let record = |name: &str| entities.iter().find(|e| e.canonical_name == name).unwrap();
    assert_eq!(
        record("amber").attributes["carrier"],
        json!(value_id(&lines["amber"], "Ines"))
    );
    let cedar = &record("cedar").attributes;
    assert!(!cedar.contains_key("carrier"));
    assert_eq!(cedar[FOLDS_ATTRIBUTE]["carrier"]["outcome"], "ambiguous");
    assert_eq!(
        cedar[FOLDS_ATTRIBUTE]["carrier"]["readings"][0]["claim"],
        "c3"
    );
}
