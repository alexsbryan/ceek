// SPDX-License-Identifier: AGPL-3.0-or-later
//! A closed world on the default path (`tests/fixtures/layer/eliminate/`):
//! two inline delivery runs whose parcels and couriers are declared as
//! document metadata, read by the scripted oracle (`Choose::Named`: each
//! line's statement about the record it names), through the engine's own
//! ingest, 3b's exact binding of each statement to its declared parcel,
//! RESOLVE and the derived folds. The fold decides each parcel's courier by
//! elimination over its own run. Parcels and couriers: every name is the
//! recipe's, so a contract that holds here is the code's, not a domain's.

use super::*;

const SHAPE: &str = "eliminate";

/// The fold's line for each parcel, by its name.
fn carriers(run: &Run) -> BTreeMap<String, Value> {
    let atoms = run.atoms();
    let name = |id: &str| -> String {
        atoms
            .iter()
            .find(|a| a["data"]["id"] == id)
            .and_then(|a| a["data"]["canonical_name"].as_str())
            .unwrap_or_else(|| panic!("no atom {id}"))
            .to_string()
    };
    run.lines(DERIVED_FILE)
        .into_iter()
        .filter(|l| l["derived"] == "parcel_carrier")
        .map(|l| (name(l["atom"].as_str().unwrap()), l))
        .collect()
}

/// A world's record id by name.
fn id_of(line: &Value, name: &str) -> String {
    let world = &line["eliminate"]["world"];
    world["subjects"]
        .as_array()
        .unwrap()
        .iter()
        .chain(world["values"].as_array().unwrap())
        .find(|r| r["name"] == name)
        .and_then(|r| r["id"].as_str())
        .unwrap_or_else(|| panic!("{name} is not in the world: {world}"))
        .to_string()
}

/// The quotes of a support's statements, in order.
fn quotes(support: &Value) -> Vec<&str> {
    support
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|p| p["statements"].as_array().unwrap())
        .map(|s| s["quote"].as_str().unwrap())
        .collect()
}

/// A holding decides amber; a one-of group on a leg less the member ruled
/// out decides dune; an exclusion narrows cedar, Joss refuted by it; and a
/// run where two couriers carry one crate is a conflict naming both. Each
/// outcome cites the lines it rests on, quoted.
#[tokio::test]
async fn a_closed_world_decides_narrows_refutes_and_conflicts_with_its_receipts() {
    let fixture = Fixture::ingest(SHAPE).await;
    let store = tempfile::tempdir().unwrap();
    let run = run_as(&fixture, Asker::Daemon, store.path(), Choose::Named, &[]).await;
    let lines = carriers(&run);
    let summary: BTreeMap<&str, &Value> = lines
        .iter()
        .map(|(k, l)| (k.as_str(), &l["outcome"]))
        .collect();
    assert_eq!(
        lines.len(),
        5,
        "every declared parcel is derived: {summary:?}"
    );

    // Decided: Ines carries amber, by that line alone.
    let amber = &lines["amber"];
    assert_eq!(amber["outcome"], "decided", "{amber}");
    assert_eq!(amber["values"], json!([id_of(amber, "Ines")]));
    assert_eq!(
        quotes(&amber["eliminate"]["support"]),
        ["Ines carries the amber crate to the depot."]
    );

    // Decided through a one-of group: on Leg2 Kemi took dune or birch, and
    // Kemi lacks birch.
    let dune = &lines["dune"];
    assert_eq!(dune["outcome"], "decided", "{dune}");
    assert_eq!(dune["values"], json!([id_of(dune, "Kemi")]));
    assert_eq!(dune["eliminate"]["support"][0]["fact"], "one_of");
    assert_eq!(
        quotes(&dune["eliminate"]["support"]),
        [
            "Leg2 Kemi took one of the dune tube here.",
            "Leg2 Kemi took one of the birch crate here.",
            "Kemi lacks the birch crate after all that."
        ]
    );

    // Ambiguous, and a claim naming Joss refuted by elimination: Joss lacks
    // cedar, the line that rules Joss out.
    let cedar = &lines["cedar"];
    assert_eq!(cedar["outcome"], "ambiguous", "{cedar}");
    let possible: BTreeSet<String> = cedar["values"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        possible,
        [id_of(cedar, "Ines"), id_of(cedar, "Kemi")].into(),
        "{cedar}"
    );
    let joss = id_of(cedar, "Joss");
    assert!(!possible.contains(&joss));
    let eliminated = cedar["eliminate"]["eliminated"].as_array().unwrap();
    let ruled_out = eliminated
        .iter()
        .find(|e| e["value"] == joss.as_str())
        .unwrap_or_else(|| panic!("Joss is not eliminated: {cedar}"));
    assert_eq!(
        quotes(&ruled_out["support"]),
        ["Joss lacks the cedar tube on every leg."]
    );

    // Conflict: both couriers carry fig; nothing is dropped and no value is
    // written.
    let fig = &lines["fig"];
    assert_eq!(fig["outcome"], "conflict", "{fig}");
    assert_eq!(
        quotes(&fig["eliminate"]["support"]),
        [
            "Lior carries the fig crate this morning.",
            "Mona carries the fig crate this evening."
        ]
    );
    let record = run
        .atoms()
        .into_iter()
        .find(|a| a["data"]["canonical_name"] == "fig")
        .unwrap();
    assert!(record["data"]["attributes"].get("carrier").is_none());
    assert_eq!(
        record["data"]["attributes"]["__folds"]["carrier"]["outcome"],
        "conflict"
    );
    // The worlds are the runs: amber's is run-1's, fig's run-2's.
    assert_eq!(amber["eliminate"]["world"]["document"], "run-1");
    assert_eq!(fig["eliminate"]["world"]["document"], "run-2");
}
