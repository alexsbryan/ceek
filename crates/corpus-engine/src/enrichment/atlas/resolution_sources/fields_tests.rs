use serde_json::{json, Value};

use crate::index::EnrichmentChunkRow;
// ported from commonwealth-ai ingest/crates/corpus-engine/src/enrichment/atlas/resolution_sources/fields_tests.rs@4b029d3d0

use super::*;

fn source(exclude: &[&str]) -> MetadataSourceDecl {
    MetadataSourceDecl {
        metadata: vec!["from".into()],
        attributes: [("site".to_string(), FieldReader::Domain)].into(),
        exclude: exclude.iter().map(|e| e.to_string()).collect(),
        refs: Default::default(),
        names: Vec::new(),
        same_as: Vec::new(),
        mentions: None,
    }
}

fn sites(src: &MetadataSourceDecl, value: &str) -> Vec<String> {
    field_records(src, &["site".to_string()], "from", &json!(value))
        .into_iter()
        .map(|r| r.identity.join(" "))
        .collect()
}

/// E5: no list is in code. A source excludes what its `exclude` names, a
/// value or a bundled list, and a value covers its subdomains.
#[test]
fn a_source_excludes_only_what_it_declares() {
    let to = "a <a@hotmail.com>, b <b@mail.example.org>, c <c@notexample.org>, d <d@acme.org>";
    assert_eq!(
        sites(&source(&[]), to),
        [
            "hotmail.com",
            "mail.example.org",
            "notexample.org",
            "acme.org"
        ]
    );
    assert_eq!(
        sites(&source(&["example.org"]), to),
        ["hotmail.com", "notexample.org", "acme.org"]
    );
    assert_eq!(
        sites(&source(&["@bundled:mailbox_providers"]), to),
        ["mail.example.org", "notexample.org", "acme.org"]
    );
}

#[test]
fn a_bundled_list_that_does_not_exist_is_refused() {
    assert!(Exclusion::of(&source(&["@bundled:no_such_list"])).is_err());
    // The reader names no record of a declaration the projection refuses.
    assert!(sites(&source(&["@bundled:no_such_list"]), "d <d@acme.org>").is_empty());
}

/// A `field` reader reads the name of the declared field a record was named
/// in, so a record says which list named it: a source over three fields of
/// one document gives each record the field that holds it, and a field's name
/// is no address list, so the whole value is read.
#[test]
fn a_field_reader_reads_the_name_of_the_field_that_named_the_record() {
    let src = MetadataSourceDecl {
        metadata: vec!["parcels".into(), "couriers".into()],
        attributes: [
            ("name".to_string(), FieldReader::Value),
            ("list".to_string(), FieldReader::Field),
        ]
        .into(),
        exclude: Vec::new(),
        refs: Default::default(),
        names: Vec::new(),
        same_as: Vec::new(),
        mentions: None,
    };
    assert!(!src.reads_addresses());
    let read = |field: &str, value: Value| -> Vec<(String, String)> {
        field_records(&src, &["name".to_string()], field, &value)
            .into_iter()
            .map(|r| (r.identity.join(" "), r.attributes["list"].clone()))
            .collect()
    };
    assert_eq!(
        read("parcels", json!(["amber crate", "blue tube"])),
        [
            ("amber crate".to_string(), "parcels".to_string()),
            ("blue tube".to_string(), "parcels".to_string())
        ]
    );
    assert_eq!(
        read("couriers", json!("Ines Oduya")),
        [("Ines Oduya".to_string(), "couriers".to_string())]
    );

    // The projection reads the same: each record holds the field it was
    // named in.
    let rows = [EnrichmentChunkRow {
        id: 1,
        content: "The amber crate left with Ines.".into(),
        title: None,
        url: None,
        metadata_raw: Some(
            json!({"parcels": ["amber crate", "blue tube"], "couriers": ["Ines Oduya"]})
                .to_string(),
        ),
        source_doc_id: Some("run-1".into()),
    }];
    let docs =
        crate::enrichment::atlas::SectionDocuments::from_chunk_rows([("s1", &[1u64][..])], &rows);
    let policies = crate::recipe_ontology::OntologyBlock {
        version: 1,
        body: toml::from_str(
            r#"
[[types]]
name = "thing"
kind = "entity"
attributes = [{ name = "name", type = "text" }, { name = "list", type = "text" }]
identity = ["name"]
source = { metadata = ["parcels", "couriers"], attributes = { name = "value", list = "field" } }
"#,
        )
        .unwrap(),
    }
    .policies()
    .unwrap();
    let projection = super::super::project_source_atoms(&docs, &policies, "c").unwrap();
    let mut lists: Vec<(String, String)> = projection
        .atoms
        .iter()
        .map(|e| {
            (
                e.canonical_name.clone(),
                e.attributes["list"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect();
    lists.sort();
    assert_eq!(
        lists,
        [
            ("Ines Oduya".to_string(), "couriers".to_string()),
            ("amber crate".to_string(), "parcels".to_string()),
            ("blue tube".to_string(), "parcels".to_string())
        ]
    );
}

/// A record whose identity is an address is named by the address's own local
/// part when the documents give that name, however often they give another:
/// the identity spells it. In the llama.cpp slice, change 14837 (identity
/// 14837@changes.llama.invalid) was named "b284197df426fb…", its merge commit,
/// which two documents wrote against one that wrote "14837", so a question
/// asking for pull request numbers was answered with a hash (20 such changes
/// with their own document in the slice, 2026-11-19).
#[test]
fn an_address_record_is_named_by_the_name_its_identity_spells() {
    let rows: Vec<EnrichmentChunkRow> = [
        (
            1u64,
            "change-9581",
            json!({"change_names": ["9581 <9581@changes.test>", "0c89864 <9581@changes.test>"]}),
        ),
        (
            2,
            "issue-1-c1",
            json!({"change_names": ["0c89864 <9581@changes.test>"]}),
        ),
        (
            3,
            "issue-1-c2",
            json!({"change_names": ["0c89864 <9581@changes.test>"]}),
        ),
    ]
    .into_iter()
    .map(|(id, doc, meta)| EnrichmentChunkRow {
        id,
        content: "text".into(),
        title: None,
        url: None,
        metadata_raw: Some(meta.to_string()),
        source_doc_id: Some(doc.into()),
    })
    .collect();
    let docs = crate::enrichment::atlas::SectionDocuments::from_chunk_rows(
        [("s1", &[1u64, 2, 3][..])],
        &rows,
    );
    let policies = crate::recipe_ontology::OntologyBlock {
        version: 1,
        body: toml::from_str(
            r#"
[[types]]
name = "change"
kind = "entity"
attributes = [{ name = "handle", type = "text" }, { name = "name", type = "text" }]
identity = ["handle"]
source = { metadata = ["change_names"], attributes = { handle = "address", name = "display_name" } }
"#,
        )
        .unwrap(),
    }
    .policies()
    .unwrap();
    let projection = super::super::project_source_atoms(&docs, &policies, "c").unwrap();
    let [change] = projection.atoms.as_slice() else {
        panic!("one record: {:?}", projection.atoms)
    };
    assert_eq!(change.canonical_name, "9581", "{change:?}");
    assert!(
        change.aliases.iter().any(|a| a == "0c89864"),
        "{:?}",
        change.aliases
    );

    // A fuller name that already holds the spelled one stays: court's
    // minton@justice.scotus is "Sherman Minton" in most papers and "Minton" in
    // some, and is not renamed to the short form.
    let rows: Vec<EnrichmentChunkRow> = [
        (
            1u64,
            "op-1",
            json!({"people": ["Sherman Minton <minton@justice.test>"]}),
        ),
        (
            2,
            "op-2",
            json!({"people": ["Sherman Minton <minton@justice.test>"]}),
        ),
        (
            3,
            "op-3",
            json!({"people": ["Minton <minton@justice.test>"]}),
        ),
    ]
    .into_iter()
    .map(|(id, doc, meta)| EnrichmentChunkRow {
        id,
        content: "text".into(),
        title: None,
        url: None,
        metadata_raw: Some(meta.to_string()),
        source_doc_id: Some(doc.into()),
    })
    .collect();
    let docs = crate::enrichment::atlas::SectionDocuments::from_chunk_rows(
        [("s1", &[1u64, 2, 3][..])],
        &rows,
    );
    let policies = crate::recipe_ontology::OntologyBlock {
        version: 1,
        body: toml::from_str(
            r#"
[[types]]
name = "person"
kind = "entity"
attributes = [{ name = "handle", type = "text" }, { name = "name", type = "text" }]
identity = ["handle"]
source = { metadata = ["people"], attributes = { handle = "address", name = "display_name" } }
"#,
        )
        .unwrap(),
    }
    .policies()
    .unwrap();
    let projection = super::super::project_source_atoms(&docs, &policies, "c").unwrap();
    let [person] = projection.atoms.as_slice() else {
        panic!("one record: {:?}", projection.atoms)
    };
    assert_eq!(person.canonical_name, "Sherman Minton", "{person:?}");

    // "Holds it as a word" is a token of the name, folded, split at anything
    // not a letter or digit: "J. Minton, Jr." holds "minton" and stays. Quoted,
    // as an address list writes a display name holding a comma.
    // (oc-gjdisu).
    let rows: Vec<EnrichmentChunkRow> = [
        (
            1u64,
            "op-1",
            json!({"people": ["\"J. Minton, Jr.\" <minton@justice.test>"]}),
        ),
        (
            2,
            "op-2",
            json!({"people": ["\"J. Minton, Jr.\" <minton@justice.test>"]}),
        ),
        (
            3,
            "op-3",
            json!({"people": ["Minton <minton@justice.test>"]}),
        ),
    ]
    .into_iter()
    .map(|(id, doc, meta)| EnrichmentChunkRow {
        id,
        content: "text".into(),
        title: None,
        url: None,
        metadata_raw: Some(meta.to_string()),
        source_doc_id: Some(doc.into()),
    })
    .collect();
    let docs = crate::enrichment::atlas::SectionDocuments::from_chunk_rows(
        [("s1", &[1u64, 2, 3][..])],
        &rows,
    );
    let projection = super::super::project_source_atoms(&docs, &policies, "c").unwrap();
    let names: Vec<&str> = projection
        .atoms
        .iter()
        .map(|e| e.canonical_name.as_str())
        .collect();
    assert!(
        names.contains(&"J. Minton, Jr.") && !names.contains(&"Minton"),
        "{names:?} {:?}",
        projection
            .atoms
            .iter()
            .map(|e| (&e.aliases, &e.attributes))
            .collect::<Vec<_>>()
    );
}
