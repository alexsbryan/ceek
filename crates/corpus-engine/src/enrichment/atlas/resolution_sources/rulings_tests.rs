use serde_json::{json, Value};

use crate::index::EnrichmentChunkRow;

use super::{IdentityRulings, RULED_BY_ATTRIBUTE, RULED_DIFFERENT_ATTRIBUTE};

const ONTOLOGY: &str = r#"
[[types]]
name = "person"
kind = "entity"
attributes = [{ name = "email", type = "text" }, { name = "full_name", type = "text" }]
identity = ["email"]

[types.source]
metadata = ["from", "to"]
attributes = { email = "address", full_name = "display_name" }
"#;

fn policies() -> crate::enrichment::ontology::OntologyPolicies {
    crate::recipe_ontology::OntologyBlock {
        version: 1,
        body: toml::from_str(ONTOLOGY).unwrap(),
    }
    .policies()
    .unwrap()
}

/// Two mails from the owner's work address, one from her personal address,
/// each to a colleague.
fn documents() -> crate::enrichment::atlas::SectionDocuments {
    let docs: Vec<(&str, Value)> = vec![
        (
            "m1",
            json!({"from": "\"Causholli, Monika\" <monika@work.test>", "to": "pete@work.test"}),
        ),
        (
            "m2",
            json!({"from": "\"Causholli, Monika\" <monika@work.test>", "to": "pete@work.test"}),
        ),
        (
            "m3",
            json!({"from": "\"Monika Causholli\" <mc@home.test>", "to": "pete@work.test"}),
        ),
    ];
    let rows: Vec<EnrichmentChunkRow> = docs
        .iter()
        .enumerate()
        .map(|(i, (key, meta))| EnrichmentChunkRow {
            id: i as u64 + 1,
            content: "hello".into(),
            title: None,
            url: None,
            metadata_raw: Some(meta.to_string()),
            source_doc_id: Some((*key).into()),
        })
        .collect();
    let ids: Vec<u64> = (1..=rows.len() as u64).collect();
    crate::enrichment::atlas::SectionDocuments::from_chunk_rows([("s1", &ids[..])], &rows)
}

fn project(rulings: &str) -> super::super::SourceProjection {
    let r = IdentityRulings::parse(rulings).expect("rulings read");
    super::super::project_source_atoms_ruled(&documents(), &policies(), "c", &r).expect("projects")
}

fn people(p: &super::super::SourceProjection) -> Vec<(String, Vec<String>, Option<Value>)> {
    let mut out: Vec<_> = p
        .atoms
        .iter()
        .map(|e| {
            let mut aliases = e.aliases.clone();
            aliases.sort();
            (
                e.canonical_name.clone(),
                aliases,
                e.attributes.get(RULED_BY_ATTRIBUTE).cloned(),
            )
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

const SAME: &str = r#"{"id":"rul-0001","v":1,"type":"person","verdict":"same","records":["monika@work.test","MC@home.test"],"by":"owner","at":"2026-12-09T22:00:00Z","shown":"x","supersedes":null,"why":""}"#;

/// No rulings: the owner's two addresses are two records, as before.
#[test]
fn without_rulings_two_addresses_are_two_records() {
    let none = project("");
    assert_eq!(none.atoms.len(), 3, "{:?}", people(&none));
    assert!(none
        .atoms
        .iter()
        .all(|e| !e.attributes.contains_key(RULED_BY_ATTRIBUTE)));
    let mut a: Vec<String> = none
        .atoms
        .iter()
        .map(|e| e.id.as_str().to_string())
        .collect();
    let mut b: Vec<String> = super::super::project_source_atoms_ruled(
        &documents(),
        &policies(),
        "c",
        &IdentityRulings::none(),
    )
    .unwrap()
    .atoms
    .iter()
    .map(|e| e.id.as_str().to_string())
    .collect();
    a.sort();
    b.sort();
    assert_eq!(a, b);
}

/// A `same` ruling makes the two addresses one record: named by its most
/// frequent display name, holding the other name and both addresses, and
/// carrying the ruling's id. The colleague is untouched.
#[test]
fn a_same_ruling_joins_two_header_records_into_one() {
    let p = project(SAME);
    let got = people(&p);
    assert_eq!(got.len(), 2, "{got:?}");
    let monika = got
        .iter()
        .find(|(n, _, _)| n == "Causholli, Monika")
        .expect("one record for her");
    assert!(
        monika.1.iter().any(|a| a == "Monika Causholli"),
        "{monika:?}"
    );
    assert!(monika.1.iter().any(|a| a == "mc@home.test"), "{monika:?}");
    assert_eq!(monika.2, Some(json!(["rul-0001"])));
    let r = &p.report.types["person"];
    assert_eq!((r.rulings_joined, r.rulings_unmatched), (1, 0));
    // Every document she sent names the one record.
    let mut ids: Vec<&str> = ["m1", "m2", "m3"]
        .iter()
        .flat_map(|d| p.participants[*d].iter())
        .filter(|x| x.field == "from")
        .map(|x| x.id.as_str())
        .collect();
    ids.dedup();
    assert_eq!(ids.len(), 1);
}

/// A `different` ruling folds nothing and is carried on both records.
#[test]
fn a_different_ruling_keeps_them_apart_and_says_so() {
    let p = project(&SAME.replace("\"same\"", "\"different\""));
    assert_eq!(p.atoms.len(), 3);
    let apart: Vec<&Value> = p
        .atoms
        .iter()
        .filter_map(|e| e.attributes.get(RULED_DIFFERENT_ATTRIBUTE))
        .collect();
    assert_eq!(apart.len(), 2, "{apart:?}");
}

/// A later ruling that supersedes an earlier one replaces it.
#[test]
fn a_superseding_ruling_replaces_the_one_it_names() {
    let later = r#"{"id":"rul-0002","v":1,"type":"person","verdict":"different","records":["monika@work.test","mc@home.test"],"by":"owner","at":"2026-12-10T09:00:00Z","shown":"y","supersedes":"rul-0001","why":"the home address is her sister's"}"#;
    let p = project(&format!("{SAME}\n{later}\n"));
    assert_eq!(p.atoms.len(), 3, "{:?}", people(&p));
    assert!(p
        .atoms
        .iter()
        .all(|e| !e.attributes.contains_key(RULED_BY_ATTRIBUTE)));
}

/// A ruling naming a value no document carries applies nothing for it and is
/// counted.
#[test]
fn a_ruling_naming_no_record_is_counted_and_applies_nothing() {
    let p = project(
        &SAME
            .replace("mc@home.test", "nobody@nowhere.test")
            .replace("MC@home.test", "nobody@nowhere.test"),
    );
    assert_eq!(p.atoms.len(), 3);
    assert_eq!(p.report.types["person"].rulings_unmatched, 1);
    assert!(p.report.summary_lines(&Default::default())[0].contains("1 name no record"));
}

/// A store that does not read is refused whole, with the line named.
#[test]
fn a_malformed_store_is_refused_naming_its_line() {
    let bad = format!("{SAME}\n{{\"id\":\"rul-0002\",\"type\":\"person\",\"verdict\":\"maybe\",\"records\":[\"a@x\",\"b@x\"]}}\n");
    let e = IdentityRulings::parse(&bad).unwrap_err();
    assert!(e.contains("line 2") && e.contains("maybe"), "{e}");
    let e = IdentityRulings::parse("not json\n").unwrap_err();
    assert!(e.contains("line 1"), "{e}");
    let e = IdentityRulings::parse(
        r#"{"id":"r","type":"person","verdict":"same","records":["a@x","b@x"],"supersedes":"r0"}"#,
    )
    .unwrap_err();
    assert!(e.contains("supersedes `r0`"), "{e}");
}

/// No store file: no rulings, and no error.
#[test]
fn no_store_file_is_no_rulings() {
    let dir = tempfile::tempdir().unwrap();
    let r = IdentityRulings::load(&super::identity_rulings_path(dir.path(), "c")).unwrap();
    assert!(r.is_empty());
}

/// A `name` ruling gives the record one value keys the names the owner calls
/// it by ("Jim" for the record "Nielsen, James"), and its id; a name ruling
/// on a value a `same` ruling joined goes to the joined record.
#[test]
fn a_name_ruling_gives_a_record_the_names_the_owner_calls_it_by() {
    let p = project(
        r#"{"id":"rul-0002","type":"person","verdict":"name","records":["PETE@work.test"],"names":["Pete D.","Peter Davis"]}"#,
    );
    let got = people(&p);
    let pete = got
        .iter()
        .find(|(_, aliases, _)| aliases.iter().any(|a| a == "Peter Davis"))
        .expect("pete carries the ruled names");
    assert!(pete.1.iter().any(|a| a == "Pete D."), "{pete:?}");
    assert_eq!(pete.2, Some(json!(["rul-0002"])));

    let both = format!(
        "{}\n{}",
        SAME.trim(),
        r#"{"id":"rul-0003","type":"person","verdict":"name","records":["mc@home.test"],"names":["Moni"]}"#
    );
    let got = people(&project(&both));
    let monika = got
        .iter()
        .find(|(n, _, _)| n == "Causholli, Monika")
        .expect("one record for her");
    assert!(monika.1.iter().any(|a| a == "Moni"), "{monika:?}");
    assert_eq!(monika.2, Some(json!(["rul-0001", "rul-0003"])));
}

/// A `name` ruling names one record and at least one name; only it gives names.
#[test]
fn a_name_ruling_is_refused_without_one_record_and_a_name() {
    for bad in [
        r#"{"id":"r","type":"person","verdict":"name","records":["a@x"],"names":[]}"#,
        r#"{"id":"r","type":"person","verdict":"name","records":["a@x","b@x"],"names":["A"]}"#,
        r#"{"id":"r","type":"person","verdict":"same","records":["a@x","b@x"],"names":["A"]}"#,
    ] {
        assert!(IdentityRulings::parse(bad).is_err(), "{bad}");
    }
}
