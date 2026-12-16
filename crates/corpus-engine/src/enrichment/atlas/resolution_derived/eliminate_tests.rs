// SPDX-License-Identifier: AGPL-3.0-or-later
//! The elimination fold through `derive_attributes`, after RESOLVE: records a
//! document's metadata declares, statements carrying the window reader's
//! field readings, each statement's reference resolved by `statement_refs`,
//! and each subject's outcome with its support. Parcels and couriers: no
//! domain is the code's.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use super::*;
use crate::enrichment::atlas::atoms::Claim;
use crate::index::EnrichmentChunkRow;
use crate::recipe_ontology::OntologyBlock;

/// Parcels in three lists, couriers, and the statements about them.
pub(super) const WORLD: &str = r#"
[[types]]
name = "parcel"
kind = "entity"
identity_criterion = "The same parcel in the same run."
identity = ["name"]
attributes = [
  { name = "name", type = "text" },
  { name = "list", type = "text" },
  { name = "carrier", type = "ref", of = "courier", derived = "parcel_carrier" },
]
source = { metadata = ["crates", "tubes", "sacks"], attributes = { name = "value", list = "field" } }

[[types]]
name = "courier"
kind = "entity"
identity_criterion = "The same courier in the same run."
identity = ["name"]
attributes = [{ name = "name", type = "text" }]
source = { metadata = ["couriers"], attributes = { name = "value" } }

[[types]]
name = "carrying"
kind = "claim"
force = "assertive"
subject = "parcel"
attributes = [
  { name = "courier", type = "ref", of = "courier" },
  { name = "said", type = "text", values = ["carries", "lacks", "one of"] },
  { name = "leg", type = "text" },
]

[[types]]
name = "load"
kind = "claim"
force = "assertive"
subject = "courier"
attributes = [
  { name = "parcels", type = "quantity" },
  { name = "of_list", type = "text" },
]

[[folds]]
id = "parcel_carrier"
by = "eliminate"
from = ["^subject"]

[folds.eliminate]
claim_kind = "carrying"
value = "courier"
values = "courier"
polarity = { field = "said", is = "carries", is_not = "lacks", one_of = "one of" }
group = "leg"
exactly = 1
count = { claim_kind = "load", n = "parcels", among = "of_list", subject_field = "list", whole = "parcel" }
"#;

/// A document: its key and declared metadata. Its text is its statements'
/// quotes, a line each.
pub(super) struct Doc {
    pub key: &'static str,
    pub metadata: Value,
}

/// A statement as the window reader leaves it: its id, document, the name of
/// the record it is about, its kind, its quote, and each field's reading
/// (`None`: read as unknown).
#[derive(Clone)]
pub(super) struct Stmt {
    pub id: &'static str,
    pub doc: &'static str,
    pub about: &'static str,
    pub kind: &'static str,
    pub quote: &'static str,
    pub fields: Vec<(&'static str, Option<Value>)>,
}

/// A `carrying` statement: `courier` `said` `about`, on `leg`.
pub(super) fn carrying(
    id: &'static str,
    doc: &'static str,
    about: &'static str,
    courier: &'static str,
    said: Option<&'static str>,
    leg: Option<&'static str>,
    quote: &'static str,
) -> Stmt {
    let mut fields = vec![
        ("courier", Some(json!(courier))),
        ("said", said.map(|s| json!(s))),
    ];
    if let Some(leg) = leg {
        fields.push(("leg", Some(json!(leg))));
    }
    Stmt {
        id,
        doc,
        about,
        kind: "carrying",
        quote,
        fields,
    }
}

/// A `load` statement: `courier` carries `n` of `of_list`.
pub(super) fn load(
    id: &'static str,
    doc: &'static str,
    courier: &'static str,
    n: u64,
    of_list: &'static str,
    quote: &'static str,
) -> Stmt {
    Stmt {
        id,
        doc,
        about: courier,
        kind: "load",
        quote,
        fields: vec![
            ("parcels", Some(json!(n))),
            ("of_list", Some(json!(of_list))),
        ],
    }
}

/// Every derivation line of `declaration` over `docs` and `stmts`, after
/// RESOLVE, keyed by the derived atom's name for the fold's lines.
pub(super) fn derive(
    declaration: &str,
    docs: &[Doc],
    stmts: &[Stmt],
) -> BTreeMap<String, DerivedValue> {
    derive_atoms(declaration, docs, stmts).0
}

/// [`derive`], and the records as the derivation left them.
pub(super) fn derive_atoms(
    declaration: &str,
    docs: &[Doc],
    stmts: &[Stmt],
) -> (
    BTreeMap<String, DerivedValue>,
    Vec<crate::enrichment::atlas::atoms::Entity>,
) {
    let p = OntologyBlock {
        version: 1,
        body: toml::from_str(declaration).unwrap(),
    }
    .policies()
    .unwrap();
    let rows: Vec<EnrichmentChunkRow> = docs
        .iter()
        .enumerate()
        .map(|(i, d)| {
            let body: Vec<&str> = stmts
                .iter()
                .filter(|s| s.doc == d.key)
                .map(|s| s.quote)
                .collect();
            EnrichmentChunkRow {
                id: i as u64 + 1,
                content: body.join("\n"),
                title: None,
                url: None,
                metadata_raw: Some(d.metadata.to_string()),
                source_doc_id: Some(d.key.to_string()),
            }
        })
        .collect();
    let ids: Vec<u64> = (1..=docs.len() as u64).collect();
    let documents = SectionDocuments::from_chunk_rows([("s1", &ids[..])], &rows);
    let projection = crate::enrichment::atlas::project_source_atoms(&documents, &p, "c").unwrap();
    let mut entities = projection.atoms.clone();
    let named = |name: &str| -> String {
        let hits: Vec<&str> = entities
            .iter()
            .filter(|e| e.canonical_name == name)
            .map(|e| e.id.as_str())
            .collect();
        assert_eq!(hits.len(), 1, "one record is named {name}: {hits:?}");
        hits[0].to_string()
    };
    let mut claims: Vec<Claim> = stmts
        .iter()
        .map(|s| {
            let fields: serde_json::Map<String, Value> = s
                .fields
                .iter()
                .map(|(name, value)| {
                    let reading = match value {
                        Some(v) => json!({"status": "supported", "value": v, "evidence": s.quote}),
                        None => json!({"status": "unknown", "reason": "the window read states no value"}),
                    };
                    (name.to_string(), reading)
                })
                .collect();
            serde_json::from_value(json!({
                "id": s.id, "content": s.quote, "discourse_act": "assert",
                "epistemic_status": "attributed", "scope": "universal", "subject": named(s.about),
                "evidence": [{"chunk_id": "s1", "passage_preview": s.quote, "source_doc_id": s.doc}],
                "claim_kind": s.kind, "enrichment_depth": "extracted",
                "attributes": {"__document_read_fields": fields},
            }))
            .unwrap()
        })
        .collect();
    let mut events = Vec::new();
    let (mut states, mut relations, mut ars) = (Vec::new(), Vec::new(), Vec::new());
    let (mut positions, mut oppositions, mut edges) = (Vec::new(), Vec::new(), Vec::new());
    let mut trajectories = BTreeMap::new();
    let mut atoms = BuildAtoms {
        entities: &mut entities,
        events: &mut events,
        states: &mut states,
        relations: &mut relations,
        claims: &mut claims,
        argument_reconstructions: &mut ars,
        positions: &mut positions,
        oppositions: &mut oppositions,
        edges: &mut edges,
        trajectories: &mut trajectories,
    };
    let mut lines = Vec::new();
    derive_attributes(
        &mut atoms,
        &documents,
        &projection.participants,
        &p,
        DeriveStage::AfterResolve,
        &mut |v| lines.push(v.clone()),
    )
    .unwrap();
    let lines = lines
        .into_iter()
        .filter(|l| l.derived == "parcel_carrier")
        .map(|l| {
            let name = entities
                .iter()
                .find(|e| e.id.as_str() == l.atom)
                .map(|e| e.canonical_name.clone())
                .unwrap();
            (name, l)
        })
        .collect();
    (lines, entities)
}

/// The first run's world: five parcels in three lists, three couriers.
pub(super) fn run_one() -> Doc {
    Doc {
        key: "run-1",
        metadata: json!({
            "crates": ["amber", "birch"], "tubes": ["cedar", "dune"], "sacks": ["elm"],
            "couriers": ["Ines", "Joss", "Kemi"],
        }),
    }
}

/// The first run's statements: amber is held, birch by the count of crates,
/// cedar is narrowed, dune by its leg's group less elm, and one statement
/// about cedar is read without its polarity.
pub(super) fn run_one_statements() -> Vec<Stmt> {
    vec![
        carrying(
            "c1",
            "run-1",
            "amber",
            "Ines",
            Some("carries"),
            None,
            "Ines carries the amber crate.",
        ),
        load(
            "c2",
            "run-1",
            "Ines",
            2,
            "crates",
            "Ines carries two crates.",
        ),
        carrying(
            "c3",
            "run-1",
            "cedar",
            "Joss",
            Some("lacks"),
            None,
            "Joss never touched the cedar tube.",
        ),
        carrying(
            "c4",
            "run-1",
            "dune",
            "Kemi",
            Some("one of"),
            Some("leg 2"),
            "On leg 2 Kemi took the dune tube or the elm sack.",
        ),
        carrying(
            "c5",
            "run-1",
            "elm",
            "Kemi",
            Some("one of"),
            Some("leg 2"),
            "On leg 2 Kemi took the dune tube or the elm sack.",
        ),
        carrying(
            "c6",
            "run-1",
            "elm",
            "Kemi",
            Some("lacks"),
            None,
            "Kemi left the elm sack behind.",
        ),
        carrying(
            "c7",
            "run-1",
            "cedar",
            "Ines",
            None,
            None,
            "Ines looked at the cedar tube.",
        ),
    ]
}

/// The claim ids a support rests on, in order.
pub(super) fn support_claims(line: &DerivedValue) -> Vec<String> {
    line.eliminate
        .as_ref()
        .unwrap()
        .support
        .iter()
        .flat_map(|p| p.statements.iter().map(|s| s.claim.clone()))
        .collect()
}

/// A record's id by name, from a line's world.
pub(super) fn value_id(line: &DerivedValue, name: &str) -> String {
    let world = line.eliminate.as_ref().unwrap().world.as_ref().unwrap();
    world
        .values
        .iter()
        .find(|r| r.name == name)
        .map(|r| r.id.clone())
        .unwrap_or_else(|| panic!("{name} is no value of the world"))
}

/// A line's outcome and its values' names, sorted.
pub(super) fn outcome_names(line: &DerivedValue) -> (&'static str, Vec<String>) {
    let world = line.eliminate.as_ref().unwrap().world.as_ref().unwrap();
    let name = |id: &String| {
        world
            .values
            .iter()
            .find(|r| &r.id == id)
            .map(|r| r.name.clone())
            .unwrap()
    };
    let mut values: Vec<String> = match &line.outcome {
        DerivedOutcome::Decided { values, .. }
        | DerivedOutcome::Ambiguous { values }
        | DerivedOutcome::Conflict { values } => values.iter().map(name).collect(),
        DerivedOutcome::Nothing
        | DerivedOutcome::Tie { .. }
        | DerivedOutcome::Unordered
        | DerivedOutcome::Pending { .. } => Vec::new(),
    };
    values.sort();
    (line.outcome.label(), values)
}

/// A holding decides; a count decides the other crate; a narrowed tube is
/// ambiguous, the value its statement rules out eliminated with that
/// statement as its support; a one-of group less its ruled-out member
/// decides the other; every outcome cites the statements it rests on.
#[test]
fn each_subject_is_decided_or_narrowed_with_the_statements_it_rests_on() {
    let lines = derive(WORLD, &[run_one()], &run_one_statements());
    assert_eq!(
        lines.len(),
        5,
        "every parcel is derived: {:?}",
        lines.keys()
    );

    let amber = &lines["amber"];
    assert_eq!(outcome_names(amber), ("decided", vec!["Ines".to_string()]));
    assert_eq!(support_claims(amber), ["c1"]);
    assert_eq!(
        amber.eliminate.as_ref().unwrap().support[0].statements[0].quote,
        "Ines carries the amber crate."
    );

    // Two of two crates: the count decides birch by itself, and amber's
    // support keeps its own holding over the count that implies it.
    let birch = &lines["birch"];
    assert_eq!(outcome_names(birch), ("decided", vec!["Ines".to_string()]));
    assert_eq!(support_claims(birch), ["c2"]);
    assert_eq!(birch.eliminate.as_ref().unwrap().support[0].fact, "count");

    let cedar = &lines["cedar"];
    assert_eq!(
        outcome_names(cedar),
        ("ambiguous", vec!["Ines".to_string(), "Kemi".to_string()])
    );
    let eliminated = &cedar.eliminate.as_ref().unwrap().eliminated;
    assert_eq!(eliminated.len(), 1);
    assert_eq!(eliminated[0].value, value_id(cedar, "Joss"));
    assert_eq!(eliminated[0].support[0].statements[0].claim, "c3");
    assert_eq!(eliminated[0].support[0].fact, "is_not");

    let dune = &lines["dune"];
    assert_eq!(outcome_names(dune), ("decided", vec!["Kemi".to_string()]));
    assert_eq!(support_claims(dune), ["c4", "c5", "c6"]);
    assert_eq!(dune.eliminate.as_ref().unwrap().support[0].fact, "one_of");

    let elm = &lines["elm"];
    assert_eq!(
        outcome_names(elm),
        ("ambiguous", vec!["Ines".to_string(), "Joss".to_string()])
    );

    // The world is the document's declared records, and the audit names it.
    let world = amber.eliminate.as_ref().unwrap().world.as_ref().unwrap();
    assert_eq!(world.document, "run-1");
    assert_eq!(world.subjects.len(), 5);
    assert_eq!(world.values.len(), 3);
    // A decided record holds its value; an undecided one holds none.
    assert!(
        matches!(&amber.outcome, DerivedOutcome::Decided { documents, .. } if documents == &["run-1"])
    );
}

/// No assignment satisfies a run whose fig crate two couriers carry: every
/// parcel of that run conflicts, citing the two statements, and the other
/// run is judged on its own.
#[test]
fn a_world_no_assignment_satisfies_conflicts_and_names_its_statements() {
    let run_two = Doc {
        key: "run-2",
        metadata: json!({"crates": ["fig"], "sacks": ["gum"], "couriers": ["Lior", "Mona"]}),
    };
    let mut stmts = run_one_statements();
    stmts.extend([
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
    ]);
    let lines = derive(WORLD, &[run_one(), run_two], &stmts);
    for parcel in ["fig", "gum"] {
        let line = &lines[parcel];
        assert_eq!(line.outcome.label(), "conflict", "{parcel}");
        assert_eq!(support_claims(line), ["d1", "d3"], "{parcel}");
        let audit = line.eliminate.as_ref().unwrap();
        assert_eq!(audit.basis_claims, ["d1", "d2", "d3"], "nothing is dropped");
    }
    assert_eq!(lines["amber"].outcome.label(), "decided");
}

/// The cost of one world the size of zoracite's stage 0 games: 21 subjects, 5
/// values and about 300 statements (exclusions, holdings, three-member
/// one-of groups, a count per value), all true of one hidden assignment,
/// through `derive_attributes` (the references resolved, the world read and
/// judged, every subject's supports). Run by hand: `cargo test -p
/// corpus-engine --lib eliminate_tests::the_cost -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement, run by hand"]
fn the_cost_of_a_21_subject_5_value_world() {
    const SUBJECTS: usize = 21;
    const VALUES: usize = 5;
    let parcels: Vec<&'static str> = (0..SUBJECTS)
        .map(|s| &*Box::leak(format!("p{s:02}").into_boxed_str()))
        .collect();
    let couriers: Vec<&'static str> = (0..VALUES)
        .map(|v| &*Box::leak(format!("k{v}").into_boxed_str()))
        .collect();
    let mut seed: u64 = 7;
    let mut next = |n: usize| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((seed >> 33) as usize) % n
    };
    let holder: Vec<usize> = (0..SUBJECTS).map(|s| (s * 3 + s / 5) % VALUES).collect();
    let leak = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
    let mut stmts = Vec::new();
    let mut id = 0;
    let mut fresh = || {
        id += 1;
        leak(format!("s{id:03}"))
    };
    for _ in 0..200 {
        let s = next(SUBJECTS);
        let v = (holder[s] + 1 + next(VALUES - 1)) % VALUES;
        let quote = leak(format!(
            "Line {}: {} lacks {}.",
            stmts.len(),
            couriers[v],
            parcels[s]
        ));
        stmts.push(carrying(
            fresh(),
            "run",
            parcels[s],
            couriers[v],
            Some("lacks"),
            None,
            quote,
        ));
    }
    for _ in 0..10 {
        let s = next(SUBJECTS);
        let quote = leak(format!(
            "Line {}: {} carries {}.",
            stmts.len(),
            couriers[holder[s]],
            parcels[s]
        ));
        stmts.push(carrying(
            fresh(),
            "run",
            parcels[s],
            couriers[holder[s]],
            Some("carries"),
            None,
            quote,
        ));
    }
    for g in 0..25 {
        let s = next(SUBJECTS);
        let v = holder[s];
        let leg = leak(format!("leg {g}"));
        let quote = leak(format!(
            "Line {}: on {leg} {} took one of three.",
            stmts.len(),
            couriers[v]
        ));
        let mut members = vec![s, next(SUBJECTS), next(SUBJECTS)];
        members.sort_unstable();
        members.dedup();
        for m in members {
            stmts.push(carrying(
                fresh(),
                "run",
                parcels[m],
                couriers[v],
                Some("one of"),
                Some(leg),
                quote,
            ));
        }
    }
    for (v, courier) in couriers.iter().enumerate() {
        let n = holder.iter().filter(|&&h| h == v).count() as u64;
        let quote = leak(format!(
            "Line {}: {courier} carries {n} parcels.",
            stmts.len()
        ));
        stmts.push(load(fresh(), "run", courier, n, "parcel", quote));
    }
    let without_counts: Vec<Stmt> = stmts
        .iter()
        .filter(|s| s.kind != "load")
        .map(|s| Stmt {
            fields: s.fields.clone(),
            ..*s
        })
        .collect();
    for (label, stmts) in [("with counts", &stmts), ("without counts", &without_counts)] {
        let doc = Doc {
            key: "run",
            metadata: json!({"crates": parcels, "couriers": couriers}),
        };
        let started = std::time::Instant::now();
        let lines = derive(WORLD, &[doc], stmts);
        let took = started.elapsed();
        let mut outcomes: BTreeMap<&str, usize> = BTreeMap::new();
        let (mut premises, mut eliminated) = (0, 0);
        for line in lines.values() {
            *outcomes.entry(line.outcome.label()).or_default() += 1;
            let audit = line.eliminate.as_ref().unwrap();
            premises += audit.support.len();
            eliminated += audit.eliminated.len();
            assert!(audit.reasons.is_empty(), "{:?}", audit.reasons);
        }
        println!(
            "{label}: {} statements, {SUBJECTS} subjects, {VALUES} values: {took:?} in all; outcomes {outcomes:?}; {premises} premises in supports; {eliminated} values eliminated, each with its support",
            stmts.len()
        );
        assert_eq!(lines.len(), SUBJECTS);
    }
}
