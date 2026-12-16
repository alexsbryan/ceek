// SPDX-License-Identifier: AGPL-3.0-or-later
//! Promise 5 on a resolution: a statement's reference rests on the records
//! its lookups saw beyond its own document, an absence included, and is
//! changed when the same lookup now matches another set of records, and only
//! then. The miss these hold, named: court/p5-chain update 1 (ledger row
//! 11), where a later term's papers projected the person "Thomas" and the
//! 1997 vote that read "Thomas", unresolved before, then resolved to him.
//!
//! The world: case c1, its opinion o1 holding the vote; a paper of another
//! case, x1, whose metadata projects Ann and gives her the name "Ann".

use serde_json::{json, Value};

use super::lookups::{
    by_identity, by_name, by_sourced, lookups_now, lookups_of, By, Lookup, World as Now,
    LOOKUPS_ATTRIBUTE,
};
use super::*;
use crate::enrichment::atlas::atoms::{AtomId, Claim, Entity};
use crate::enrichment::atlas::resolution_sources::Participant;
use crate::enrichment::pipeline::document_read::CLAIM_FIELDS_ATTRIBUTE;
use crate::index::EnrichmentChunkRow;
use crate::recipe_ontology::OntologyBlock;

const DECLARATION: &str = r#"
[[types]]
name = "case"
kind = "entity"
identity = ["case_id"]
attributes = [{ name = "case_id", type = "text" }]
source = { metadata = ["case_id"], attributes = { case_id = "value" } }

[[types]]
name = "person"
kind = "entity"
identity = ["handle"]
attributes = [{ name = "handle", type = "text" }]
source = { metadata = ["people"], attributes = { handle = "address" } }

[[types]]
name = "vote"
kind = "claim"
force = "assertive"
subject = "case"
attributes = [
  { name = "justice", type = "ref", of = "person" },
  { name = "stance", type = "text", values = ["majority", "dissent"] },
]
"#;

fn policies() -> OntologyPolicies {
    OntologyBlock {
        version: 1,
        body: toml::from_str(DECLARATION).unwrap(),
    }
    .policies()
    .unwrap()
}

fn entity(id: &str, ty: &str, key: &str, value: &str) -> Entity {
    serde_json::from_value(json!({
        "id": id, "canonical_name": value, "entity_type": ty, "first_appearance": {"chunk_id": "o1"},
        "description": "", "salience": 0.0, "enrichment_depth": "structural",
        "provenance": {"extractor_id": "document_fields"},
        "attributes": { key: value },
    }))
    .unwrap()
}

fn person(id: &str, handle: &str) -> Entity {
    entity(id, "person", "handle", handle)
}

fn named(id: &str, names: &[&str]) -> Participant {
    Participant {
        field: "people".into(),
        id: AtomId::from_raw(id),
        names: names.iter().map(|n| n.to_string()).collect(),
    }
}

/// The vote in o1 that read `words` as its justice.
fn vote(words: &str) -> Claim {
    let quote = format!("opinion of the Court, in which {words} joined");
    serde_json::from_value(json!({
        "id": "v1", "content": quote, "discourse_act": "assert", "epistemic_status": "attributed",
        "scope": "universal", "subject": "c1", "quotable_excerpt": quote,
        "evidence": [{"chunk_id": "o1", "passage_preview": quote}],
        "claim_kind": "vote", "enrichment_depth": "extracted",
        "attributes": {
            "stance": "majority",
            CLAIM_FIELDS_ATTRIBUTE: {
                "justice": {"status": "supported", "value": words, "evidence": quote},
                "stance": {"status": "supported", "value": "majority", "evidence": quote},
            },
        },
    }))
    .unwrap()
}

/// The vote resolved against `entities` and `participants` (o1 names only
/// its case): the claim after RESOLVE's reference derive.
fn resolved(words: &str, entities: &[Entity], participants: &Participants) -> Claim {
    let p = policies();
    let rows = [("o1", "c1"), ("x1", "c2")].map(|(key, case)| EnrichmentChunkRow {
        id: u64::from(key == "x1"),
        content: "text".into(),
        title: None,
        url: None,
        metadata_raw: Some(json!({ "id": key, "case_id": case }).to_string()),
        source_doc_id: Some(key.into()),
    });
    let docs = SectionDocuments::from_chunk_rows([("o1", &[0u64][..]), ("x1", &[1u64][..])], &rows);
    let (mut entities, mut claims) = (entities.to_vec(), vec![vote(words)]);
    let (mut events, mut states, mut relations) = (Vec::new(), Vec::new(), Vec::new());
    let (mut ars, mut positions, mut oppositions, mut edges) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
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
    derive_attributes(
        &mut atoms,
        &docs,
        participants,
        &p,
        DeriveStage::AfterResolve,
        &mut |_| {},
    )
    .unwrap();
    claims.remove(0)
}

fn base() -> (Vec<Entity>, Participants) {
    let entities = vec![
        entity("c1", "case", "case_id", "c1"),
        entity("c2", "case", "case_id", "c2"),
        person("p-ann", "ann@c"),
    ];
    let participants: Participants = [
        ("o1".to_string(), vec![]),
        ("x1".to_string(), vec![named("p-ann", &["Ann"])]),
    ]
    .into_iter()
    .collect();
    (entities, participants)
}

/// The claim's lookups judged against `entities` and `participants` as the
/// records now: `None` when every one matches what it matched.
fn judged(claim: &Claim, entities: &[Entity], participants: &Participants) -> Option<String> {
    let p = policies();
    let index = TypeIndex::from_policies(&p);
    let now = Now::new(entities, Vec::new(), participants, &index);
    let attrs = Value::Object(claim.attributes.clone());
    let lookups = lookups_of(&attrs, &Value::Null);
    assert!(!lookups.is_empty(), "the claim names its lookups: {attrs}");
    lookups_now(&lookups, &|l: &Lookup| now.now(l))
}

#[test]
fn an_unresolved_reference_changes_when_a_record_with_its_key_is_added_and_only_then() {
    let (entities, participants) = base();
    let claim = resolved("Thomas", &entities, &participants);
    assert_eq!(claim.attributes.get("justice"), None, "no person is Thomas");
    let receipt = &claim.attributes[LOOKUPS_ATTRIBUTE]["justice"];
    assert_eq!(
        receipt,
        &json!([
            {"of": "person", "by": "sourced", "key": "thomas", "matched": []},
            {"of": "person", "by": "name", "key": "thomas", "matched": []},
        ]),
        "the absence is on the receipt"
    );
    assert_eq!(judged(&claim, &entities, &participants), None);

    // A later paper's metadata projects Cy: nothing the lookup saw changes.
    let (mut more, mut given) = (entities.clone(), participants.clone());
    more.push(person("p-cy", "cy@c"));
    given.insert("x2".into(), vec![named("p-cy", &["Cy"])]);
    assert_eq!(judged(&claim, &more, &given), None, "an unrelated record");

    // A later paper's metadata projects Thomas and gives him the name.
    more.push(person("p-thomas", "thomas@c"));
    given.insert("x3".into(), vec![named("p-thomas", &["Thomas"])]);
    let why = judged(&claim, &more, &given).expect("the absence is filled");
    assert!(
        why.contains("\"thomas\"") && why.contains("p-thomas"),
        "{why}"
    );
    // And RESOLVE over the same records now holds him: the receipt was right.
    let again = resolved("Thomas", &more, &given);
    assert_eq!(again.attributes.get("justice"), Some(&json!("p-thomas")));
}

#[test]
fn a_resolved_reference_changes_when_its_lookup_gains_a_second_candidate() {
    let (entities, participants) = base();
    let claim = resolved("Ann", &entities, &participants);
    assert_eq!(claim.attributes.get("justice"), Some(&json!("p-ann")));
    assert_eq!(
        claim.attributes[LOOKUPS_ATTRIBUTE]["justice"],
        json!([
            {"of": "person", "by": "sourced", "key": "ann", "matched": []},
            {"of": "person", "by": "name", "key": "ann", "matched": ["p-ann"]},
        ]),
    );
    assert_eq!(judged(&claim, &entities, &participants), None);

    // Another paper gives a second person the name "Ann".
    let (mut more, mut given) = (entities.clone(), participants.clone());
    more.push(person("p-ann2", "ann2@c"));
    given.insert("x2".into(), vec![named("p-ann2", &["Ann"])]);
    let why = judged(&claim, &more, &given).expect("a second candidate");
    assert!(why.contains("p-ann, p-ann2"), "{why}");
    let again = resolved("Ann", &more, &given);
    assert_eq!(
        again.attributes.get("justice"),
        None,
        "two records: refused"
    );

    // A reference its own document's fields resolve rests on no lookup.
    let mut local = participants.clone();
    local.insert("o1".into(), vec![named("p-ann", &["Ann"])]);
    let claim = resolved("Ann", &entities, &local);
    assert_eq!(claim.attributes.get("justice"), Some(&json!("p-ann")));
    assert_eq!(claim.attributes.get(LOOKUPS_ATTRIBUTE), None);
}

/// The world's per-type index finds what each scan finds, for every type, way
/// and key the fixture holds and a key it does not.
#[test]
fn the_indexed_world_matches_what_each_scan_matches() {
    let (mut entities, mut participants) = base();
    entities.push(person("p-bo", "bo@c"));
    participants.insert(
        "o1".into(),
        vec![named("p-bo", &["Bo", "Ann"]), named("c1", &[])],
    );
    let p = policies();
    let index = TypeIndex::from_policies(&p);
    let now = Now::new(&entities, Vec::new(), &participants, &index);
    let at = |id: &str| entities.iter().position(|e| e.id.as_str() == id);
    let ids = |v: Vec<usize>| -> Vec<String> {
        let mut out: Vec<String> = v
            .into_iter()
            .map(|i| entities[i].id.as_str().to_string())
            .collect();
        out.sort();
        out.dedup();
        out
    };
    for of in ["case", "person"] {
        for key in ["c1", "c2", "ann@c", "bo@c", "ann", "bo", "nobody"] {
            for by in [By::Identity, By::Sourced, By::Name] {
                let scanned = match by {
                    By::Identity => by_identity(&entities, &index, of, key),
                    By::Sourced => by_sourced(&entities, &at, &participants, &index, of, key)
                        .into_iter()
                        .collect(),
                    By::Name => by_name(&entities, &at, &participants, &index, of, key)
                        .into_iter()
                        .collect(),
                };
                let l = Lookup {
                    of: of.into(),
                    by,
                    key: key.into(),
                    matched: vec![],
                };
                assert_eq!(now.now(&l), ids(scanned), "{of} {by:?} {key}");
            }
        }
    }
}
