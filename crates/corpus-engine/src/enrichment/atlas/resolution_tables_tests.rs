// SPDX-License-Identifier: AGPL-3.0-or-later
//! Table sources over a mail corpus: people from the messages' headers, a
//! company registry as an entity table, employment as a relation table.

use serde_json::{json, Value};

use super::*;
use crate::enrichment::atlas::resolution_documents::SectionDocuments;
use crate::index::EnrichmentChunkRow;
use crate::recipe_ontology::OntologyBlock;

const DECLARATION: &str = r#"
[[types]]
name = "person"
kind = "entity"
attributes = [{ name = "address", type = "text" }, { name = "name", type = "text" }]
identity = ["address"]
source = { metadata = ["from"], attributes = { address = "address", name = "display_name" } }

[[types]]
name = "company"
kind = "entity"
attributes = [{ name = "domain", type = "text" }, { name = "country", type = "text" }]
identity = ["domain"]
source = { file = "registry.csv", attributes = { domain = "domain", country = "country" } }

[[types]]
name = "employs"
kind = "relation"
from = "company"
to = "person"
attributes = [{ name = "role", type = "text" }]
source = { file = "staff.csv", from = "domain", to = "address", attributes = { role = "role" } }
"#;

fn policies() -> OntologyPolicies {
    OntologyBlock {
        version: 1,
        body: toml::from_str(DECLARATION).unwrap(),
    }
    .policies()
    .unwrap()
}

/// People as the metadata projection makes them, from two messages.
fn people() -> Vec<Entity> {
    let row = |i: u64, from: &str| EnrichmentChunkRow {
        id: i,
        content: "Report.".into(),
        title: None,
        url: None,
        metadata_raw: Some(json!({ "from": from }).to_string()),
        source_doc_id: Some(format!("m{i}")),
    };
    let rows = [
        row(1, "Ann Lee <ann@acme.com>"),
        row(2, "Bob Ray <bob@acme.com>"),
    ];
    let docs = SectionDocuments::from_chunk_rows([("s1", &[1u64, 2][..])], &rows);
    crate::enrichment::atlas::project_source_atoms(&docs, &policies(), "c")
        .unwrap()
        .atoms
}

fn write(dir: &Path, name: &str, text: &str) {
    std::fs::write(dir.join(name), text).unwrap();
}

/// A relation table: each row whose endpoints name records is one relation
/// citing its row (file, the file's SHA-256, row number), with its declared
/// attributes and an `Involves` edge to each end. A row naming an address no
/// record holds makes nothing and is recorded; so is a row missing an end.
/// The registry, an entity table, makes the company the relations land on,
/// and its rows cite themselves.
#[test]
fn a_table_row_is_a_relation_between_the_records_it_names() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "registry.csv", "domain,country\nacme.com,NZ\n");
    write(
        dir.path(),
        "staff.csv",
        "domain,address,role\nacme.com,ann@acme.com,engineer\nacme.com,bob@acme.com,\n\
         acme.com,cy@acme.com,clerk\nacme.com,,clerk\n",
    );
    let mut entities = people();
    let (mut relations, mut edges, mut failures) = (Vec::new(), Vec::new(), Vec::new());
    let report = project_table_sources(
        &policies(),
        Some(dir.path()),
        "c",
        TableAtoms {
            entities: &mut entities,
            relations: &mut relations,
            edges: &mut edges,
            failures: &mut failures,
        },
    )
    .unwrap();

    let acme = entities
        .iter()
        .find(|e| e.entity_type.as_str_repr() == "company")
        .expect("the registry made the company");
    assert_eq!(acme.attributes.get("country"), Some(&json!("NZ")));
    assert_eq!(acme.attributes[TABLE_SOURCE_ATTRIBUTE]["rows"], json!([1]));

    let staff = &report.types["employs"];
    assert_eq!((staff.rows, staff.made), (4, 2), "{staff:?}");
    assert_eq!((staff.unmatched_to, staff.incomplete), (1, 1), "{staff:?}");
    let ann = entities
        .iter()
        .find(|e| e.canonical_name == "Ann Lee")
        .unwrap();
    let r0 = &relations[0];
    assert_eq!(r0.participants, [acme.id.clone(), ann.id.clone()]);
    assert_eq!(r0.relation_type, RelationType::Other("employs".into()));
    assert_eq!(r0.attributes.get("role"), Some(&json!("engineer")));
    let cited = &r0.attributes[TABLE_SOURCE_ATTRIBUTE];
    assert_eq!(cited["file"], json!("staff.csv"));
    assert_eq!(cited["rows"], json!([1]));
    assert_eq!(cited["sha256"].as_str().map(str::len), Some(64));
    assert_eq!(
        relations[1].attributes.get("role"),
        None,
        "an empty cell is no value, not an empty one"
    );
    let involves = edges
        .iter()
        .filter(|e| e.edge_type == EdgeType::Involves && e.source == r0.id)
        .count();
    assert_eq!(involves, 2);
    let recorded: Vec<&str> = failures.iter().map(|f| f.reason.as_str()).collect();
    assert_eq!(recorded.len(), 2, "{recorded:?}");
    assert!(
        recorded[0].contains("no `person` is \"cy@acme.com\""),
        "{recorded:?}"
    );
}

/// An entity table fills the record an earlier stage holds with the same
/// identity value, first value winning (a different one is counted, not
/// written), and makes the ones no stage held.
#[test]
fn an_entity_table_fills_what_is_held_and_makes_what_is_not() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "registry.csv",
        "domain,country\nacme.com,NZ\nbeta.org,AU\nacme.com,FJ\n",
    );
    write(dir.path(), "staff.csv", "domain,address,role\n");
    let mut entities = people();
    let (mut relations, mut edges, mut failures) = (Vec::new(), Vec::new(), Vec::new());
    let report = project_table_sources(
        &policies(),
        Some(dir.path()),
        "c",
        TableAtoms {
            entities: &mut entities,
            relations: &mut relations,
            edges: &mut edges,
            failures: &mut failures,
        },
    )
    .unwrap();
    let reg = &report.types["company"];
    assert_eq!((reg.rows, reg.made, reg.conflicts), (3, 2, 1), "{reg:?}");
    let country = |d: &str| {
        entities
            .iter()
            .find(|e| e.attributes.get("domain") == Some(&Value::String(d.into())))
            .and_then(|e| e.attributes.get("country").cloned())
    };
    assert_eq!(
        country("acme.com"),
        Some(json!("NZ")),
        "the first value stays"
    );
    assert_eq!(country("beta.org"), Some(json!("AU")));
}

/// A table that is not there refuses the step, naming the file; nothing is
/// read as empty.
#[test]
fn a_missing_table_refuses_the_step_by_name() {
    let dir = tempfile::tempdir().unwrap();
    let mut entities = people();
    let (mut relations, mut edges, mut failures) = (Vec::new(), Vec::new(), Vec::new());
    let err = project_table_sources(
        &policies(),
        Some(dir.path()),
        "c",
        TableAtoms {
            entities: &mut entities,
            relations: &mut relations,
            edges: &mut edges,
            failures: &mut failures,
        },
    )
    .unwrap_err();
    assert!(err.contains("registry.csv"), "{err}");
    assert!(
        table_path("t.csv", None).is_err(),
        "a relative table needs a source directory"
    );
}

/// Two identity values that differ only in punctuation are two records, and
/// a table row lands on the one it names exactly: a staff list whose
/// addresses are `ann_lee@acme.com` and `ann-lee@acme.com` holds two people,
/// not one. Failing input, named: llama-cpp-graph (2026-11-11), where
/// `convert_ggml_to_pth.py` and `convert-ggml-to-pth.py` became one file.
#[test]
fn identity_values_differing_in_punctuation_are_two_records() {
    let row = |i: u64, from: &str| EnrichmentChunkRow {
        id: i,
        content: "Report.".into(),
        title: None,
        url: None,
        metadata_raw: Some(json!({ "from": from }).to_string()),
        source_doc_id: Some(format!("m{i}")),
    };
    let rows = [
        row(1, "Ann <ann_lee@acme.com>"),
        row(2, "Ann <ann-lee@acme.com>"),
    ];
    let docs = SectionDocuments::from_chunk_rows([("s1", &[1u64, 2][..])], &rows);
    let mut entities = crate::enrichment::atlas::project_source_atoms(&docs, &policies(), "c")
        .unwrap()
        .atoms;
    let people: Vec<&str> = entities
        .iter()
        .filter_map(|e| e.attributes.get("address").and_then(Value::as_str))
        .collect();
    assert_eq!(people.len(), 2, "two addresses, two people: {people:?}");

    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "registry.csv", "domain,country\nacme.com,NZ\n");
    write(
        dir.path(),
        "staff.csv",
        "domain,address,role\nacme.com,ann-lee@acme.com,engineer\n",
    );
    let (mut relations, mut edges, mut failures) = (Vec::new(), Vec::new(), Vec::new());
    project_table_sources(
        &policies(),
        Some(dir.path()),
        "c",
        TableAtoms {
            entities: &mut entities,
            relations: &mut relations,
            edges: &mut edges,
            failures: &mut failures,
        },
    )
    .unwrap();
    let hyphen = entities
        .iter()
        .find(|e| e.attributes.get("address") == Some(&json!("ann-lee@acme.com")))
        .unwrap()
        .id
        .clone();
    assert_eq!(relations.len(), 1, "{failures:?}");
    assert_eq!(
        relations[0].participants[1], hyphen,
        "the row names the hyphen"
    );
}

/// Each relation a table row makes is pinned as a claim is (the operator's
/// act of 2026-11-24, "a pin on a table relation"): `__document_read_pin` names
/// the table, where it was read, its bytes' sha256 and the row. The pin holds
/// while that file holds those bytes and that row, and not once the table
/// changes, moves, or is shorter than the row.
#[test]
fn a_table_relation_is_pinned_to_its_row_and_the_table_bytes() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "registry.csv", "domain,country\nacme.com,NZ\n");
    let staff =
        "domain,address,role\nacme.com,ann@acme.com,engineer\nacme.com,bob@acme.com,clerk\n";
    write(dir.path(), "staff.csv", staff);
    let mut entities = people();
    let (mut relations, mut edges, mut failures) = (Vec::new(), Vec::new(), Vec::new());
    project_table_sources(
        &policies(),
        Some(dir.path()),
        "c",
        TableAtoms {
            entities: &mut entities,
            relations: &mut relations,
            edges: &mut edges,
            failures: &mut failures,
        },
    )
    .unwrap();
    assert_eq!(relations.len(), 2);
    let pin = &relations[1].attributes[super::super::resolution_rules::PIN_ATTRIBUTE];
    assert_eq!(pin["table"], json!("staff.csv"));
    assert_eq!(pin["row"], json!(2));
    assert_eq!(
        pin["table_sha256"],
        json!(format!("{:x}", Sha256::digest(staff.as_bytes())))
    );
    assert_eq!(table_pin_holds(pin), Ok(()));

    write(dir.path(), "staff.csv", &staff.replace("clerk", "Clerk"));
    assert!(table_pin_holds(pin).unwrap_err().contains("changed"));
    write(dir.path(), "staff.csv", staff);
    assert_eq!(table_pin_holds(pin), Ok(()), "the same bytes again");

    // A table that gained rows, the pinned one moved down: the bytes changed,
    // so the pin does not hold, but the row stands. An edited row does not.
    let path = dir.path().join("staff.csv");
    let at = |p: &std::path::Path| TableNow::read(p.to_str().unwrap()).unwrap();
    write(
        dir.path(),
        "staff.csv",
        "domain,address,role\nacme.com,cy@acme.com,chef\nacme.com,ann@acme.com,engineer\nacme.com,bob@acme.com,clerk\n",
    );
    assert!(table_pin_holds_in(pin, &at(&path))
        .unwrap_err()
        .contains("changed"));
    assert_eq!(
        table_row_stands(pin, &at(&path)),
        Ok(()),
        "the row moved, unchanged"
    );
    write(dir.path(), "staff.csv", &staff.replace("clerk", "Clerk"));
    assert!(table_row_stands(pin, &at(&path))
        .unwrap_err()
        .contains("no row now holds"));
    let mut old = pin.clone();
    old.as_object_mut().unwrap().remove("row_sha256");
    assert!(
        table_row_stands(&old, &at(&path))
            .unwrap_err()
            .contains("changed"),
        "a pin with no row digest is judged by the bytes alone"
    );
    write(dir.path(), "staff.csv", staff);
    let mut far = pin.clone();
    far["row"] = json!(3);
    assert!(table_pin_holds(&far).unwrap_err().contains("names row 3"));
    std::fs::remove_file(dir.path().join("staff.csv")).unwrap();
    assert!(table_pin_holds(pin).unwrap_err().contains("not at"));
    assert!(table_pin_holds(&json!({"document": "d"})).is_err());
}

/// `makes = ["to"]` on a relation's table (spec/ONTOLOGY.md 4.9): a row whose
/// `to` value names no record makes that record, of the endpoint type, named
/// by the table only (`__table_named`, the pin of the first row that named
/// it: table, its sha256, row, row digest), with no document and so no claim
/// from text; the relation lands on it and later rows naming it land too. A
/// row whose `from` end names no record makes nothing, its `to` end included,
/// and both are recorded; a row missing a value is still incomplete. Promise 9 on llama.cpp: 20 `fixes.csv` rows name
/// 17 issues no document holds, and "which changes fixed issue #1154" missed.
#[test]
fn a_relation_table_may_make_the_endpoint_records_it_names() {
    let declaration = DECLARATION.replace(
        r#"to = "address", attributes"#,
        r#"to = "address", makes = ["to"], attributes"#,
    );
    let policies = OntologyBlock {
        version: 1,
        body: toml::from_str(&declaration).unwrap(),
    }
    .policies()
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "registry.csv", "domain,country\nacme.com,NZ\n");
    let staff = "domain,address,role\nacme.com,ann@acme.com,engineer\nacme.com,cy@acme.com,clerk\n\
                 acme.com,cy@acme.com,chef\nother.com,dee@acme.com,clerk\nacme.com,,clerk\n";
    write(dir.path(), "staff.csv", staff);
    let mut entities = people();
    let (mut relations, mut edges, mut failures) = (Vec::new(), Vec::new(), Vec::new());
    let report = project_table_sources(
        &policies,
        Some(dir.path()),
        "c",
        TableAtoms {
            entities: &mut entities,
            relations: &mut relations,
            edges: &mut edges,
            failures: &mut failures,
        },
    )
    .unwrap();
    let r = &report.types["employs"];
    assert_eq!((r.made, r.named, r.unmatched_to), (3, 1, 1), "{r:?}");
    assert_eq!((r.unmatched_from, r.incomplete), (1, 1), "{r:?}");
    let cy: Vec<&Entity> = entities
        .iter()
        .filter(|e| e.attributes.get("address") == Some(&json!("cy@acme.com")))
        .collect();
    assert_eq!(cy.len(), 1, "one record, both rows land on it");
    let cy = cy[0];
    assert_eq!(cy.entity_type.as_str_repr(), "person");
    assert_eq!(cy.canonical_name, "cy@acme.com");
    assert_eq!(cy.attributes[DOCUMENT_COUNT_ATTR], json!(0));
    let named = &cy.attributes[TABLE_NAMED_ATTRIBUTE];
    assert_eq!(named["table"], json!("staff.csv"));
    assert_eq!(named["row"], json!(2));
    assert_eq!(
        named["table_sha256"],
        json!(format!("{:x}", Sha256::digest(staff.as_bytes())))
    );
    assert_eq!(table_pin_holds(named), Ok(()));
    let on_cy = relations
        .iter()
        .filter(|x| x.participants[1] == cy.id)
        .count();
    assert_eq!(on_cy, 2);
    assert!(
        !entities
            .iter()
            .any(|e| e.attributes.get("address") == Some(&json!("dee@acme.com"))),
        "a row whose other end names no record makes nothing"
    );
    assert!(
        failures
            .iter()
            .any(|f| f.reason.contains("no `company` is \"other.com\"")),
        "{failures:?}"
    );
}
