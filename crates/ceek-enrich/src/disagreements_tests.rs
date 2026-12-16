//! The laws of `ceek-enrich disagreements` (spec/ONTOLOGY.md 4.5), each
//! watched failing on a plant before it counted (the commit names them).

use std::collections::{BTreeMap, HashMap};

use serde_json::{Value, json};

use super::*;

/// A claim atom: its id, kind, subject, other end (`justice`), document and
/// pinned span.
fn claim(
    id: &str,
    kind: &str,
    subject: &str,
    justice: Option<&str>,
    doc: &str,
    span: (u64, u64),
    window: &str,
) -> Value {
    let mut attrs = json!({
        "__document_read_pin": {
            "document": doc,
            "text_sha256": format!("sha-{doc}"),
            "start": span.0,
            "end": span.1,
        },
    });
    if let Some(j) = justice {
        attrs["justice"] = json!(j);
    }
    json!({
        "atom_type": "Claim",
        "data": {
            "id": id,
            "claim_kind": kind,
            "subject": subject,
            "quotable_excerpt": format!("quote of {id}"),
            "evidence": [{"chunk_id": window, "source_doc_id": doc}],
            "attributes": attrs,
        }
    })
}

fn refs() -> Refs {
    HashMap::from([
        ("vote".to_string(), vec!["justice".to_string()]),
        ("holding".to_string(), vec![]),
    ])
}

fn benches() -> Benches {
    HashMap::from([(
        "vote".to_string(),
        BenchFields {
            member: "justice".into(),
            side: "stance".into(),
        },
    )])
}

fn windows() -> BTreeMap<String, Window> {
    BTreeMap::from([
        (
            "w1".to_string(),
            Window {
                documents: vec!["d1".into()],
                keys: vec!["k1".into(), "k1b".into()],
            },
        ),
        (
            "w2".to_string(),
            Window {
                documents: vec!["d2".into()],
                keys: vec!["k2".into(), "k2b".into()],
            },
        ),
    ])
}

fn read_all(docs: &[&str]) -> Read {
    Read::Read(
        docs.iter()
            .map(|d| (d.to_string(), ("read".to_string(), None)))
            .collect(),
    )
}

fn reader(model: &str, claims: Vec<Value>, reads: HashMap<String, Read>) -> Reader {
    Reader {
        chat_model: model.into(),
        claims,
        names: HashMap::from([("case-1".to_string(), "Case One".to_string())]),
        reads,
        answers: HashMap::from([
            (
                "k1".to_string(),
                vec![(Some(model.to_string()), Some("srv".to_string()))],
            ),
            (
                "k2".to_string(),
                vec![(Some(model.to_string()), Some("srv".to_string()))],
            ),
        ]),
        benches: HashMap::new(),
    }
}

fn both_read() -> HashMap<String, Read> {
    HashMap::from([
        ("w1".to_string(), read_all(&["d1"])),
        ("w2".to_string(), read_all(&["d2"])),
    ])
}

fn held(records: &[Value]) -> Vec<(String, String)> {
    records
        .iter()
        .map(|r| {
            (
                r["held_by"].as_str().unwrap().to_string(),
                r["claim"]["id"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

/// One record for every unshared claim and none for a shared one; each claim
/// pairs at most once, by greatest overlap.
#[test]
fn one_record_per_unshared_claim_and_none_per_shared() {
    let a = reader(
        "model-a",
        vec![
            // Shared with b-1: same document, kind, subject, other end; spans overlap.
            claim("a-1", "vote", "case-1", Some("j-1"), "d1", (0, 40), "w1"),
            // Overlaps b-1 less than a-1 does: b-1 pairs once, with a-1.
            claim("a-2", "vote", "case-1", Some("j-1"), "d1", (30, 45), "w1"),
            // Same span as b-2 but another other end: not shared.
            claim("a-3", "vote", "case-1", Some("j-2"), "d1", (100, 140), "w1"),
            // Shared with b-4.
            claim("a-4", "holding", "case-1", None, "d2", (10, 90), "w2"),
        ],
        both_read(),
    );
    let b = reader(
        "model-b",
        vec![
            claim("b-1", "vote", "case-1", Some("j-1"), "d1", (5, 40), "w1"),
            claim("b-2", "vote", "case-1", Some("j-3"), "d1", (100, 140), "w1"),
            // Another kind over a-4's span: not shared.
            claim("b-3", "vote", "case-1", Some("j-1"), "d2", (10, 90), "w2"),
            claim("b-4", "holding", "case-1", None, "d2", (50, 120), "w2"),
        ],
        both_read(),
    );
    let (head, records) = compare(&a, &b, &windows(), &refs(), &benches());
    assert_eq!(
        held(&records),
        [
            ("B".to_string(), "b-2".to_string()),
            ("B".to_string(), "b-3".to_string()),
            ("A".to_string(), "a-2".to_string()),
            ("A".to_string(), "a-3".to_string()),
        ],
        "{records:#?}"
    );
    assert_eq!(
        (
            head["shared"].as_u64(),
            head["only_a"].as_u64(),
            head["only_b"].as_u64()
        ),
        (Some(2), Some(2), Some(2)),
        "{head}"
    );
    assert_eq!(
        head["by_kind"]["vote"],
        json!({"shared": 1, "only_a": 2, "only_b": 2})
    );
    assert_eq!(
        head["by_kind"]["holding"],
        json!({"shared": 1, "only_a": 0, "only_b": 0})
    );
    assert_eq!(
        head["by_window"]["w2"],
        json!({"shared": 1, "only_a": 0, "only_b": 1})
    );
    for r in &records {
        assert_eq!(r["record"], RECORD);
        assert_eq!(r["other"], NOT_STATED, "{r}");
        assert_eq!(
            r["readers"]["A"]["answers"][0]["answered_by"], "model-a",
            "{r}"
        );
        assert_eq!(
            r["readers"]["B"]["answers"][0]["answered_by"], "model-b",
            "{r}"
        );
        assert_eq!(r["readers"]["B"]["answers"][0]["served_by"], "srv", "{r}");
    }
    assert_eq!(
        records[0]["window"],
        json!({"chapter": "w1", "documents": ["d1"]})
    );
    assert_eq!(records[0]["readers"]["A"]["answers"][0]["key"], "k1");
    assert_eq!(
        records[0]["claim"]["subject"],
        json!({"id": "case-1", "name": "Case One"})
    );
    // A claim with no pinned span the bench did not derive (a pin that gave a
    // reason) is counted, never recorded.
    let mut derived = claim("b-5", "vote", "case-1", Some("j-1"), "d1", (0, 0), "w1");
    derived["data"]["attributes"]["__document_read_pin"] =
        json!({"document": "d1", "range": "derived by the bench"});
    let mut b2 = b;
    b2.claims.push(derived);
    let (head, records2) = compare(&a, &b2, &windows(), &refs(), &benches());
    assert_eq!(records2.len(), records.len());
    assert_eq!(head["not_compared"]["b"], json!({"vote": 1}));
}

/// The other reader's outcome on the window, from its reads: a failed window
/// gives `other read failed`, a window it never read `other not read`, and a
/// read window `not stated by the other`.
#[test]
fn a_failed_window_on_the_other_side_gives_other_read_failed() {
    let a_reads = HashMap::from([(
        "w1".to_string(),
        Read::Failed("chat error: deadline".into()),
    )]);
    let a = reader("model-a", vec![], a_reads);
    let b = reader(
        "model-b",
        vec![
            claim("b-1", "holding", "case-1", None, "d1", (0, 10), "w1"),
            claim("b-2", "holding", "case-1", None, "d2", (0, 10), "w2"),
        ],
        both_read(),
    );
    let (_, records) = compare(&a, &b, &windows(), &refs(), &benches());
    assert_eq!(records[0]["other"], READ_FAILED, "{}", records[0]);
    assert_eq!(records[0]["other_why"], "chat error: deadline");
    assert_eq!(records[1]["other"], NOT_READ, "{}", records[1]);

    // A read window that could not judge the claim's document failed there too.
    let mut docs = HashMap::new();
    docs.insert(
        "d1".to_string(),
        ("could_not_judge".to_string(), Some("cut".to_string())),
    );
    let a = reader(
        "model-a",
        vec![],
        HashMap::from([("w1".to_string(), Read::Read(docs))]),
    );
    let (_, records) = compare(&a, &b, &windows(), &refs(), &benches());
    assert_eq!(records[0]["other"], READ_FAILED);
    let a = reader("model-a", vec![], both_read());
    let (_, records) = compare(&a, &b, &windows(), &refs(), &benches());
    assert_eq!(records[0]["other"], NOT_STATED);
    assert!(
        records
            .iter()
            .all(|r| OTHER.contains(&r["other"].as_str().unwrap()))
    );
}

fn identity() -> Identity {
    Identity {
        source_snapshot: Some("snap".into()),
        recipe_sha256: Some("recipe".into()),
        windows: vec![("w1".into(), vec![1, 2]), ("w2".into(), vec![3])],
    }
}

/// Two stores of another recipe or window list are refused, naming what
/// differs; the same pass.
#[test]
fn a_recipe_or_window_mismatch_is_refused_naming_what_differs() {
    assert_eq!(refuse_unless_same(&identity(), &identity()), Ok(()));
    let mut recipe = identity();
    recipe.recipe_sha256 = Some("other".into());
    let e = refuse_unless_same(&identity(), &recipe).unwrap_err();
    assert!(
        e.contains("the recipe sha256 (recipe against other)"),
        "{e}"
    );
    let mut windows = identity();
    windows.windows[1].1 = vec![3, 4];
    let e = refuse_unless_same(&identity(), &windows).unwrap_err();
    assert!(
        e.contains("the window list") && e.contains("first at w2"),
        "{e}"
    );
    assert!(!e.contains("recipe"), "{e}");
    let mut snapshot = identity();
    snapshot.source_snapshot = None;
    let e = refuse_unless_same(&identity(), &snapshot).unwrap_err();
    assert!(e.contains("the source snapshot (snap against none)"), "{e}");
    let mut stamp = identity();
    stamp.recipe_sha256 = None;
    let e = refuse_unless_same(&stamp, &stamp).unwrap_err();
    assert!(e.contains("no recipe stamp"), "{e}");
}

/// Spans that overlap are shared; spans that only touch are not.
#[test]
fn overlapping_spans_are_shared_and_adjacent_ones_are_not() {
    assert_eq!(overlap((0, 10), (5, 15)), 5);
    assert_eq!(overlap((0, 10), (10, 20)), 0);
    let pair_of = |sa: (u64, u64), sb: (u64, u64)| {
        let a = reader(
            "a",
            vec![claim("a-1", "holding", "case-1", None, "d1", sa, "w1")],
            both_read(),
        );
        let b = reader(
            "b",
            vec![claim("b-1", "holding", "case-1", None, "d1", sb, "w1")],
            both_read(),
        );
        let (head, records) = compare(&a, &b, &windows(), &refs(), &benches());
        (head["shared"].as_u64().unwrap(), records.len())
    };
    assert_eq!(pair_of((0, 10), (9, 20)), (1, 0), "overlapping by one");
    assert_eq!(pair_of((0, 10), (10, 20)), (0, 2), "adjacent");
    assert_eq!(
        pair_of((10, 20), (0, 10)),
        (0, 2),
        "adjacent, the other way"
    );
}

/// The comparison settles nothing into the graph: written beside the atlas,
/// the records leave every file of it as it was, and the file holds the head
/// then one line per record.
#[test]
fn the_records_sit_beside_the_graph_and_leave_it_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let atlas = dir.path();
    for (f, body) in [
        ("atoms.json", "{\"atoms\":[]}"),
        ("edges.json", "{\"edges\":[]}"),
        ("derived_decisions.jsonl", "{}\n"),
    ] {
        std::fs::write(atlas.join(f), body).unwrap();
    }
    let before: Vec<(String, Vec<u8>)> = ["atoms.json", "edges.json", "derived_decisions.jsonl"]
        .iter()
        .map(|f| (f.to_string(), std::fs::read(atlas.join(f)).unwrap()))
        .collect();
    let a = reader(
        "model-a",
        vec![claim("a-1", "holding", "case-1", None, "d1", (0, 10), "w1")],
        both_read(),
    );
    let b = reader(
        "model-b",
        vec![claim("b-1", "holding", "case-1", None, "d2", (0, 10), "w2")],
        both_read(),
    );
    let (head, records) = compare(&a, &b, &windows(), &refs(), &benches());
    let path = write_beside(atlas, &head, &records).unwrap();
    assert_eq!(path, atlas.join(FILE));
    for (f, bytes) in before {
        assert_eq!(
            std::fs::read(atlas.join(&f)).unwrap(),
            bytes,
            "{f} was written"
        );
    }
    let lines: Vec<Value> = std::fs::read_to_string(&path)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 1 + records.len());
    assert_eq!(lines[0]["record"], HEAD);
    assert!(lines[1..].iter().all(|l| l["record"] == RECORD));
}

/// A side the bench derived (spec/ONTOLOGY.md 4.3): its member, side, the
/// opinion of the Court's documents and the documents it rests on (each
/// `doc` with the text sha `sha-<doc>`); its pin holds the first court
/// document and no span.
fn derived(id: &str, justice: &str, stance: &str, court: &[&str], rests: &[&str]) -> Value {
    json!({
        "atom_type": "Claim",
        "data": {
            "id": id,
            "claim_kind": "vote",
            "subject": "case-1",
            "content": format!("{justice} takes the side `{stance}` (derived by the bench)"),
            "evidence": [{"chunk_id": "w1", "source_doc_id": court[0]}],
            "attributes": {
                "justice": justice,
                "stance": stance,
                "__document_read_pin": {
                    "document": court[0],
                    "text_sha256": format!("sha-{}", court[0]),
                    "receipts": ["c"],
                },
                "__derived_by_bench": {
                    "derivation": "bench",
                    "subject": "case-1",
                    "court": court.iter().map(|d| json!({"claim": "c", "document": d})).collect::<Vec<_>>(),
                    "rests_on": rests.iter().map(|d| json!({"document": d, "text_sha256": format!("sha-{d}")})).collect::<Vec<_>>(),
                },
            },
        }
    })
}

/// A shared derived pair (the same conclusion on the same grounding) gives no
/// record, and no derived claim is counted not compared.
#[test]
fn a_shared_derived_pair_gives_no_record() {
    let a = reader(
        "model-a",
        vec![derived("a-d1", "j-1", "majority", &["d1"], &["d1", "d2"])],
        both_read(),
    );
    let b = reader(
        "model-b",
        vec![derived("b-d1", "j-1", "majority", &["d1"], &["d2", "d1"])],
        both_read(),
    );
    let (head, records) = compare(&a, &b, &windows(), &refs(), &benches());
    assert!(records.is_empty(), "{records:#?}");
    assert_eq!(head["shared"], 1, "{head}");
    assert_eq!(head["derived"]["shared"], 1, "{head}");
    assert_eq!(head["not_compared"]["a"], json!({}), "{head}");
    assert_eq!(head["not_compared"]["b"], json!({}), "{head}");
    assert_eq!(
        head["by_kind"]["vote"],
        json!({"shared": 1, "only_a": 0, "only_b": 0})
    );
}

/// The same conclusion on another grounding is unshared on both sides: each
/// gets a `derived on other papers` record naming both groundings. On the
/// court floor the documents rested on were equal and only the opinion of
/// the Court's document differed, so the opinion is kept apart from them.
#[test]
fn a_different_grounding_gives_two_derived_on_other_papers_records() {
    let a = reader(
        "model-a",
        vec![derived(
            "a-d1",
            "j-1",
            "majority",
            &["d1", "d2"],
            &["d1", "d2"],
        )],
        both_read(),
    );
    let b = reader(
        "model-b",
        vec![derived("b-d1", "j-1", "majority", &["d2"], &["d1", "d2"])],
        both_read(),
    );
    let (head, records) = compare(&a, &b, &windows(), &refs(), &benches());
    assert_eq!(
        held(&records),
        [
            ("B".to_string(), "b-d1".to_string()),
            ("A".to_string(), "a-d1".to_string())
        ],
        "{records:#?}"
    );
    for r in &records {
        assert_eq!(r["other"], OTHER_PAPERS, "{r}");
        assert!(OTHER.contains(&r["other"].as_str().unwrap()));
    }
    let r = &records[1];
    assert_eq!(r["partner"], json!({"held_by": "B", "id": "b-d1"}));
    assert_eq!(
        r["grounding"]["A"]["opinion_of_the_court"],
        json!([{"document": "d1", "text_sha256": "sha-d1"}, {"document": "d2", "text_sha256": "sha-d2"}])
    );
    assert_eq!(
        r["grounding"]["B"]["opinion_of_the_court"],
        json!([{"document": "d2", "text_sha256": "sha-d2"}])
    );
    assert_eq!(
        r["grounding"]["A"]["rests_on"],
        r["grounding"]["B"]["rests_on"]
    );
    assert_eq!(head["shared"], 0, "{head}");
    assert_eq!(head["derived"]["only_a"][OTHER_PAPERS], 1, "{head}");
    assert_eq!(head["derived"]["only_b"][OTHER_PAPERS], 1, "{head}");

    // Another text of a document rested on is another grounding too.
    let mut b2 = derived("b-d1", "j-1", "majority", &["d1", "d2"], &["d1", "d2"]);
    b2["data"]["attributes"]["__derived_by_bench"]["rests_on"][1]["text_sha256"] =
        json!("sha-d2-v2");
    let b = reader("model-b", vec![b2], both_read());
    let (_, records) = compare(&a, &b, &windows(), &refs(), &benches());
    assert_eq!(records.len(), 2, "{records:#?}");
    assert!(records.iter().all(|r| r["other"] == OTHER_PAPERS));
}

/// A conclusion the other did not derive (it derived another side, or left
/// the bench pending) is `not derived by the other`, naming what it has.
#[test]
fn a_stance_difference_or_a_pending_bench_gives_not_derived_by_the_other() {
    let a = reader(
        "model-a",
        vec![derived("a-d1", "j-1", "majority", &["d1"], &["d1"])],
        both_read(),
    );
    let b = reader(
        "model-b",
        vec![derived("b-d1", "j-1", "dissent", &["d1"], &["d1"])],
        both_read(),
    );
    let (head, records) = compare(&a, &b, &windows(), &refs(), &benches());
    assert_eq!(records.len(), 2, "{records:#?}");
    for r in &records {
        assert_eq!(r["other"], NOT_DERIVED, "{r}");
    }
    let r = &records[1];
    assert_eq!(r["held_by"], "A");
    assert_eq!(r["other_has"]["derived"][0]["id"], "b-d1", "{r}");
    assert_eq!(r["other_has"]["derived"][0]["side"], "dissent", "{r}");
    assert!(
        r["other_why"].as_str().unwrap().contains("\"dissent\""),
        "{r}"
    );
    assert_eq!(head["derived"]["only_a"][NOT_DERIVED], 1, "{head}");
    assert_eq!(head["derived"]["only_b"][NOT_DERIVED], 1, "{head}");

    // Pending against derived: the other derived nothing, its bench line for
    // the case is pending, and the record says why.
    let mut b = reader("model-b", vec![], both_read());
    b.benches.insert(
        "case-1".into(),
        json!({"derived": "bench", "atom": "case-1", "outcome": "pending", "values": [],
               "reasons": ["no paper naming the case has a date: no bench"],
               "bench": {"members": []}}),
    );
    let (_, records) = compare(&a, &b, &windows(), &refs(), &benches());
    assert_eq!(held(&records), [("A".to_string(), "a-d1".to_string())]);
    let r = &records[0];
    assert_eq!(r["other"], NOT_DERIVED, "{r}");
    assert_eq!(r["other_has"]["bench"]["outcome"], "pending", "{r}");
    assert!(
        r["other_why"]
            .as_str()
            .unwrap()
            .contains("pending: no paper naming the case has a date"),
        "{r}"
    );
    // No bench line at all: nothing, said so.
    let b = reader("model-b", vec![], both_read());
    let (_, records) = compare(&a, &b, &windows(), &refs(), &benches());
    assert_eq!(records[0]["other"], NOT_DERIVED);
    assert!(records[0]["other_has"]["bench"].is_null());
    assert!(
        records[0]["other_why"]
            .as_str()
            .unwrap()
            .contains("no bench line")
    );
}

/// Derived sides pair one to one: two of one conclusion on one side and one
/// on the other give one pair, and the second is unshared with its record.
#[test]
fn derived_sides_pair_one_to_one() {
    let b = reader(
        "model-b",
        vec![derived("b-d1", "j-1", "majority", &["d1"], &["d1"])],
        both_read(),
    );
    // Same grounding twice: one shared, one not derived by the other.
    let a = reader(
        "model-a",
        vec![
            derived("a-d1", "j-1", "majority", &["d1"], &["d1"]),
            derived("a-d2", "j-1", "majority", &["d1"], &["d1"]),
        ],
        both_read(),
    );
    let (head, records) = compare(&a, &b, &windows(), &refs(), &benches());
    assert_eq!(head["derived"]["shared"], 1, "{head}");
    assert_eq!(
        held(&records),
        [("A".to_string(), "a-d2".to_string())],
        "{records:#?}"
    );
    assert_eq!(records[0]["other"], NOT_DERIVED);
    // Other grounding twice: one pair on other papers, one not derived.
    let a = reader(
        "model-a",
        vec![
            derived("a-d1", "j-1", "majority", &["d2"], &["d1", "d2"]),
            derived("a-d2", "j-1", "majority", &["d2"], &["d1", "d2"]),
        ],
        both_read(),
    );
    let (head, records) = compare(&a, &b, &windows(), &refs(), &benches());
    assert_eq!(head["derived"]["shared"], 0, "{head}");
    let outcome: Vec<(String, String)> = records
        .iter()
        .map(|r| {
            (
                r["claim"]["id"].as_str().unwrap().into(),
                r["other"].as_str().unwrap().into(),
            )
        })
        .collect();
    assert_eq!(
        outcome,
        [
            ("b-d1".to_string(), OTHER_PAPERS.to_string()),
            ("a-d1".to_string(), OTHER_PAPERS.to_string()),
            ("a-d2".to_string(), NOT_DERIVED.to_string()),
        ],
        "{records:#?}"
    );
    assert_eq!(records[0]["partner"]["id"], "a-d1");
}

/// A coin two statements give two metals, the metal declared exclusive: a
/// conflict in the source, listed with the statements giving each value and
/// rendered under its side. Not declared exclusive, none is listed.
#[test]
fn a_record_given_two_values_of_an_exclusive_attribute_is_listed() {
    let dir = tempfile::tempdir().unwrap();
    let atlas = dir.path();
    let coin = json!({"atom_type": "Entity", "data": {"id": "entity-1", "canonical_name": "Series X",
        "entity_type": "coin", "first_appearance": {"chunk_id": "sec_1"}, "description": "",
        "salience": 0.0, "enrichment_depth": "extracted", "attributes": {}}});
    let fact = |id: &str, metal: &str| {
        json!({"atom_type": "Claim", "data": {"id": id, "content": format!("a {metal} coin"),
            "discourse_act": "assert", "epistemic_status": "attributed", "scope": "universal",
            "evidence": [{"chunk_id": "sec_1"}], "subject": "entity-1",
            "attributes": {"metal": metal}, "claim_kind": "coin_fact", "enrichment_depth": "extracted"}})
    };
    let atoms = json!({"atoms": [coin, fact("claim-1", "gold"), fact("claim-2", "copper")]});
    std::fs::write(atlas.join("atoms.json"), atoms.to_string()).unwrap();
    std::fs::write(atlas.join("edges.json"), "{\"edges\":[]}").unwrap();
    let ontology = |exclusive: bool| {
        json!({"schema_version": "1.0", "ontology_version": 1, "pipeline_id": "custom_atlas",
            "policies": serde_json::from_value::<understanding_vocab::ontology::decl::OntologyV1>(json!({"types": [
                {"name": "coin", "kind": "entity"},
                {"name": "coin_fact", "kind": "claim", "force": "assertive", "subject": "coin",
                 "attributes": [{"name": "metal", "type": "text", "values": ["gold", "copper"], "exclusive": exclusive}]}
            ]})).unwrap().into_policies()})
    };
    std::fs::write(atlas.join("ontology.json"), ontology(true).to_string()).unwrap();
    let found = crate::ontology_query::exclusive_conflicts(atlas).unwrap();
    assert_eq!(found.len(), 1, "{found:#?}");
    assert_eq!(found[0]["record"], "entity-1");
    assert_eq!(
        found[0]["values"],
        json!([["copper", ["claim-2"]], ["gold", ["claim-1"]]])
    );
    let mut head = json!({"corpus": "hoard", "derived": {}, "by_kind": {}, "written": "x"});
    head["a"][EXCLUSIVE_CONFLICTS] = json!([]);
    head["b"][EXCLUSIVE_CONFLICTS] = json!(found);
    let text = render(&head);
    assert!(text.contains("  A exclusive conflicts: 0\n"), "{text}");
    assert!(
        text.contains("  B exclusive conflicts: 1\n    'Series X' (entity-1) has metal stated as 'copper' (claim-2) and 'gold' (claim-1)"),
        "{text}"
    );
    std::fs::write(atlas.join("ontology.json"), ontology(false).to_string()).unwrap();
    assert!(
        crate::ontology_query::exclusive_conflicts(atlas)
            .unwrap()
            .is_empty()
    );
}
