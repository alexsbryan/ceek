// SPDX-License-Identifier: AGPL-3.0-or-later
//! Laws T1-T5 (spec/ONTOLOGY.md §4.3, `quality/laws.toml`), each held by one
//! test here, each watched red on a planted violation before it counted (the
//! commit that added it names the plant).
//!
//! The world: a Court whose table seats Ann as Chief from 1950 to 1960 and Bob
//! after her, Cy and Dee as associates (Dee from 1955), a Senior title held by
//! a row with no holder from 1960, and an associate's row with no holder that ended in
//! 1952. Case c1 is decided 1955-06-01: its report r1 and opinion o1 name it.

use std::collections::BTreeSet;
use std::io::Write;

use serde_json::{json, Value};
use sha2::Digest;

use super::bench::derive_benches;
use super::read_fields::{held, Held};
use super::*;
use crate::enrichment::atlas::atoms::{AtomId, Claim, Entity};
use crate::enrichment::atlas::resolution_attest::{ReadDocuments, ReadScope};
use crate::enrichment::atlas::resolution_sources::Participant;
use crate::index::EnrichmentChunkRow;
use crate::recipe_ontology::OntologyBlock;
use understanding_vocab::ontology::tenure::BENCH_DERIVED_ATTRIBUTE;

const PIN: &str = crate::enrichment::atlas::resolution_rules::PIN_ATTRIBUTE;

const TABLE: &str = "handle,role,from,to
ann@c,Chief,1950-01-01,1960-01-01
bob@c,Chief,1960-01-01,present
cy@c,Associate,1950-01-01,present
dee@c,Associate,1955-01-01,present
,Associate,1940-01-01,1952-01-01
,Senior,1960-01-01,present
";

fn declaration(table: &std::path::Path, sha: &str) -> String {
    format!(
        r#"
[[types]]
name = "case"
kind = "entity"
identity = ["case_id"]
attributes = [{{ name = "case_id", type = "text" }}]
source = {{ metadata = ["case_id"], attributes = {{ case_id = "value" }} }}

[[types]]
name = "person"
kind = "entity"
identity = ["handle"]
attributes = [{{ name = "handle", type = "text" }}]
source = {{ metadata = ["people"], attributes = {{ handle = "address" }} }}

[[types]]
name = "vote"
kind = "claim"
force = "assertive"
subject = "case"
attributes = [
  {{ name = "justice", type = "ref", of = "person" }},
  {{ name = "stance", type = "text", values = ["majority", "dissent"] }},
]

[[types]]
name = "court_opinion"
kind = "claim"
force = "assertive"
subject = "case"
attributes = [{{ name = "author", type = "ref", of = "person" }}]

[[types]]
name = "took_no_part"
kind = "claim"
force = "assertive"
subject = "case"
attributes = [{{ name = "justice", type = "ref", of = "person" }}]

[[tenures]]
holder = "person"
holder_key = "handle"
role = "role"
from = "from"
to = "to"
date = "date"
stated = 'Decided (?P<date>[A-Z][a-z]+ \d{{1,2}}, \d{{4}})'
table = {{ path = "{}", sha256 = "{sha}" }}
titles = [{{ role = "Chief", forms = ["THE CHIEF"] }}, {{ role = "Senior", forms = ["THE SENIOR"] }}]
bench = {{ subject = "case", claim_kind = "vote", member = "justice", side = "stance", court = "court_opinion", gives = "majority", absent = {{ claim_kind = "took_no_part", member = "justice" }} }}
"#,
        table.display()
    )
}

struct World {
    _dir: tempfile::TempDir,
    policies: OntologyPolicies,
    docs: SectionDocuments,
    participants: Participants,
    entities: Vec<Entity>,
}

fn entity(id: &str, ty: &str, key: &str, value: &str) -> Entity {
    serde_json::from_value(json!({
        "id": id, "canonical_name": value, "entity_type": ty, "first_appearance": {"chunk_id": "r1"},
        "description": "", "salience": 0.0, "enrichment_depth": "extracted",
        "attributes": { key: value },
    }))
    .unwrap()
}

/// `(key, date field or "", text)`: each its own section, each naming `c1`.
fn world(docs: &[(&str, &str, &str)]) -> World {
    world_with(docs, |d| d)
}

/// [`world`] with its declaration edited.
fn world_with(docs: &[(&str, &str, &str)], edit: impl Fn(String) -> String) -> World {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("terms.csv");
    std::fs::File::create(&path)
        .unwrap()
        .write_all(TABLE.as_bytes())
        .unwrap();
    let sha = format!("{:x}", sha2::Sha256::digest(TABLE.as_bytes()));
    let policies = OntologyBlock {
        version: 1,
        body: toml::from_str(&edit(declaration(&path, &sha))).unwrap(),
    }
    .policies()
    .unwrap();
    let rows: Vec<EnrichmentChunkRow> = docs
        .iter()
        .enumerate()
        .map(|(i, (key, date, text))| {
            let mut fields = serde_json::Map::new();
            fields.insert("id".into(), json!(key));
            fields.insert("case_id".into(), json!("c1"));
            // r… a report, t… an argument transcript, o… an opinion (a
            // rule's `documents` reads it).
            let kind = if key.starts_with('r') {
                "report"
            } else if key.starts_with('t') {
                "transcript"
            } else {
                "opinion"
            };
            fields.insert("kind".into(), json!(kind));
            if !date.is_empty() {
                fields.insert("date".into(), json!(date));
            }
            EnrichmentChunkRow {
                id: i as u64,
                content: (*text).to_string(),
                title: None,
                url: None,
                metadata_raw: Some(Value::Object(fields).to_string()),
                source_doc_id: Some((*key).into()),
            }
        })
        .collect();
    let ids: Vec<[u64; 1]> = (0..docs.len() as u64).map(|i| [i]).collect();
    let sections = SectionDocuments::from_chunk_rows(
        docs.iter().zip(&ids).map(|((k, _, _), id)| (*k, &id[..])),
        &rows,
    );
    let entities = vec![
        entity("c1", "case", "case_id", "c1"),
        entity("p-ann", "person", "handle", "ann@c"),
        entity("p-bob", "person", "handle", "bob@c"),
        entity("p-cy", "person", "handle", "cy@c"),
        entity("p-dee", "person", "handle", "dee@c"),
    ];
    let participants: Participants = docs
        .iter()
        .map(|(k, _, _)| {
            let mut named = vec![Participant {
                field: "case_id".into(),
                id: AtomId::from_raw("c1"),
                names: Vec::new(),
            }];
            // The document gives Bob the title's words: a name, not the table.
            named.push(Participant {
                field: "people".into(),
                id: AtomId::from_raw("p-bob"),
                names: vec!["THE CHIEF".into()],
            });
            (k.to_string(), named)
        })
        .collect();
    World {
        _dir: dir,
        policies,
        docs: sections,
        participants,
        entities,
    }
}

fn claim(id: &str, kind: &str, doc: &str, quote: &str, attrs: Value) -> Claim {
    serde_json::from_value(json!({
        "id": id, "content": quote, "discourse_act": "assert", "epistemic_status": "attributed",
        "scope": "universal", "subject": "c1", "quotable_excerpt": quote,
        "evidence": [{"chunk_id": doc, "passage_preview": quote}],
        "claim_kind": kind, "attributes": attrs, "enrichment_depth": "extracted",
    }))
    .unwrap()
}

/// What `doc`'s reading of `words` as a person holds.
fn reading(w: &World, doc: &str, words: &str) -> Result<String, String> {
    let (mut entities, mut claims) = (w.entities.clone(), Vec::new());
    let (mut events, mut states, mut relations) = (Vec::new(), Vec::new(), Vec::new());
    let (mut ars, mut positions, mut oppositions, mut edges) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut trajectories = BTreeMap::new();
    let atoms = BuildAtoms {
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
    let index = TypeIndex::from_policies(&w.policies);
    let graph = Graph::new(&atoms, &w.docs, &w.participants, &w.policies, &index).unwrap();
    match held(&graph, &[], Some(doc), "person", &json!(words), &[]) {
        Held::Record { id, .. } => Ok(id),
        Held::Excluded { id, .. } => Ok(id),
        Held::Unresolved(why) => Err(why),
    }
}

/// The bench's lines and the claims after it, `judged` the sections a reader
/// judged.
fn seat(w: &World, claims: Vec<Claim>, judged: &[&str]) -> (Vec<DerivedValue>, Vec<Claim>) {
    let (mut entities, mut claims) = (w.entities.clone(), claims);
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
    let read = ReadDocuments::whole_sections(judged.iter().map(|s| s.to_string()).collect());
    let scope = ReadScope::new(Some(&w.docs), &w.participants, &read);
    let mut lines = Vec::new();
    derive_benches(&mut atoms, &w.docs, &scope, &w.policies, &mut |v| {
        lines.push(v.clone())
    })
    .unwrap();
    (lines, claims)
}

const DECIDED: &str =
    "REPORT. Argued May 1, 1955. Decided June 1, 1955. CY delivered the opinion of the Court.";

/// The case's statements: the opinion of the Court by Cy, Cy's and Dee's
/// stated votes, and `more`.
fn statements(more: Vec<Claim>) -> Vec<Claim> {
    let mut out = vec![
        claim(
            "s-court",
            "court_opinion",
            "r1",
            "CY delivered the opinion of the Court.",
            json!({"author": "p-cy"}),
        ),
        claim(
            "s-cy",
            "vote",
            "r1",
            "CY delivered the opinion of the Court.",
            json!({"justice": "p-cy", "stance": "majority"}),
        ),
        claim(
            "s-dee",
            "vote",
            "o1",
            "DEE dissents.",
            json!({"justice": "p-dee", "stance": "dissent"}),
        ),
    ];
    out.extend(more);
    out
}

fn bench(lines: &[DerivedValue]) -> &DerivedBenchAudit {
    lines
        .iter()
        .find(|l| l.atom == "c1")
        .and_then(|l| l.bench.as_ref())
        .expect("a bench line for c1")
}

/// T1. A title resolves only through the table and the paper's own date: no
/// date, no row, or two holders is refused with its reason; nothing is minted.
/// Bob is given the title's words by every document's fields, and still a
/// 1955 paper's "THE CHIEF" is Ann.
#[test]
fn t1_a_title_resolves_only_through_the_table_and_the_papers_date() {
    let w = world(&[
        ("d1955", "1955-06-01", "THE CHIEF dissents."),
        ("d1965", "1965-06-01", "THE CHIEF dissents."),
        ("dnone", "", "THE CHIEF dissents."),
        ("d1945", "1945-06-01", "THE CHIEF dissents."),
        (
            "dtwo",
            "1959-12-01",
            "Decided January 5, 1960. THE CHIEF dissents.",
        ),
        (
            "dsame",
            "1955-06-01",
            "Decided June 9, 1955. THE CHIEF dissents.",
        ),
    ]);
    assert_eq!(reading(&w, "d1955", "THE CHIEF").as_deref(), Ok("p-ann"));
    assert_eq!(reading(&w, "d1965", "The Chief").as_deref(), Ok("p-bob"));
    assert_eq!(reading(&w, "dsame", "THE CHIEF").as_deref(), Ok("p-ann"));
    let refused = |doc: &str, words: &str, why: &str| {
        let got = reading(&w, doc, words);
        assert!(
            got.as_ref().is_err_and(|e| e.contains(why)),
            "{doc}: {got:?}, wanted a refusal saying {why:?}"
        );
    };
    refused("dnone", "THE CHIEF", "no date");
    refused("d1945", "THE CHIEF", "no row");
    refused("dtwo", "THE CHIEF", "2 holders");
    // A row with no holder counts as no row: the title names no one.
    refused("d1965", "THE SENIOR", "no row");
    // Nothing minted: the world's records are the same five.
    assert_eq!(w.entities.len(), 5);
}

/// T2. A member's side is stated or derived. Derived: the opinion of the
/// Court speaks for the bench, every document of the case was judged, and no
/// statement says otherwise for that member. A statement naming no member
/// with a side other than the Court's is an unknown, never a negative: it
/// could be anyone's, so nothing is derived (E2).
#[test]
fn t2_a_side_is_stated_or_derived_and_an_unknown_is_no_negative() {
    let w = world(&[
        ("r1", "1955-06-01", DECIDED),
        ("o1", "1955-06-01", "DEE dissents."),
    ]);
    let both = ["r1", "o1"];
    let (lines, claims) = seat(&w, statements(vec![]), &both);
    let b = bench(&lines);
    let how: Vec<(&str, &str, Vec<String>)> = b
        .members
        .iter()
        .map(|m| (m.record.as_str(), m.how, m.sides.clone()))
        .collect();
    assert_eq!(
        how,
        [
            ("p-ann", "derived", vec!["majority".to_string()]),
            ("p-cy", "stated", vec!["majority".to_string()]),
            ("p-dee", "stated", vec!["dissent".to_string()]),
        ]
    );
    assert_eq!(lines[0].outcome.label(), "decided");
    let derived: Vec<&Claim> = claims
        .iter()
        .filter(|c| c.attributes.contains_key(BENCH_DERIVED_ATTRIBUTE))
        .collect();
    assert_eq!(derived.len(), 1);
    assert_eq!(derived[0].claim_kind.as_deref(), Some("vote"));
    assert_eq!(derived[0].attributes["justice"], "p-ann");
    assert_eq!(derived[0].attributes["stance"], "majority");
    // Its pin is its receipt set (ledger row 50 (2a)): the opinion of the
    // Court's statement it rests on, by id, and no `range` reason.
    let pin = &derived[0].attributes[crate::enrichment::atlas::resolution_rules::PIN_ATTRIBUTE];
    assert_eq!(pin["receipts"], json!(["s-court"]), "{pin}");
    assert!(pin.get("range").is_none(), "{pin}");
    assert!(pin.get("start").is_none(), "{pin}");

    // A Court-side statement naming no one changes nothing.
    let harmless = claim(
        "s-x",
        "vote",
        "r1",
        "It is so ordered.",
        json!({"stance": "majority"}),
    );
    let (lines, _) = seat(&w, statements(vec![harmless]), &both);
    assert!(bench(&lines).members.iter().any(|m| m.how == "derived"));

    // A dissent naming no one could be Ann's: nothing derived, and said why.
    let unknown = claim(
        "s-y",
        "vote",
        "o1",
        "someone dissents.",
        json!({"stance": "dissent"}),
    );
    let (lines, claims) = seat(&w, statements(vec![unknown]), &both);
    let b = bench(&lines);
    assert!(
        b.members.iter().all(|m| m.how != "derived"),
        "{:?}",
        b.members
    );
    assert!(
        b.reasons.iter().any(|r| r.contains("name no member")),
        "{:?}",
        b.reasons
    );
    assert!(!claims
        .iter()
        .any(|c| c.attributes.contains_key(BENCH_DERIVED_ATTRIBUTE)));
    assert_eq!(lines[0].outcome.label(), "pending");

    // Took no part: off the bench, given no side.
    let off = claim(
        "s-off",
        "took_no_part",
        "o1",
        "THE CHIEF took no part.",
        json!({"justice": "p-ann"}),
    );
    let (lines, claims) = seat(&w, statements(vec![off]), &both);
    let b = bench(&lines);
    assert_eq!(
        b.absent
            .iter()
            .map(|m| m.record.as_str())
            .collect::<Vec<_>>(),
        ["p-ann"]
    );
    assert!(b.members.iter().all(|m| m.record != "p-ann"));
    assert!(!claims
        .iter()
        .any(|c| c.attributes.contains_key(BENCH_DERIVED_ATTRIBUTE)));
    assert_eq!(lines[0].outcome.label(), "decided");
}

/// T3. A case with any document not judged derives no side for anyone not
/// stated, and says so with the count.
#[test]
fn t3_a_case_not_fully_judged_derives_nothing_and_says_so() {
    let w = world(&[
        ("r1", "1955-06-01", DECIDED),
        ("o1", "1955-06-01", "DEE dissents."),
    ]);
    let (lines, claims) = seat(&w, statements(vec![]), &["r1"]);
    let b = bench(&lines);
    assert!(
        b.members.iter().all(|m| m.how != "derived"),
        "{:?}",
        b.members
    );
    assert_eq!(b.members.iter().filter(|m| m.how == "stated").count(), 2);
    assert!(
        b.reasons.iter().any(|r| r.contains("1 of the 2 documents")),
        "{:?}",
        b.reasons
    );
    assert_eq!(b.coverage["not_judged"], json!(["o1"]));
    assert!(!claims
        .iter()
        .any(|c| c.attributes.contains_key(BENCH_DERIVED_ATTRIBUTE)));
    assert_eq!(lines[0].outcome.label(), "pending");
}

/// The bench's statement kinds given to their rules (`read_by = "rules"`,
/// spec/ONTOLOGY.md 4.4), each with a rule over the reports only.
fn rules_only(d: String, both: bool) -> String {
    let d = d.replacen(
        "name = \"vote\"\nkind = \"claim\"\n",
        "name = \"vote\"\nkind = \"claim\"\nread_by = \"rules\"\n\
         rules = [{ id = \"dissents\", pattern = '(?P<justice>[A-Z]+) dissents', \
         fields = { stance = \"dissent\" }, documents = { kind = [\"report\"] } }]\n",
        1,
    );
    if !both {
        return d;
    }
    d.replacen(
        "name = \"took_no_part\"\nkind = \"claim\"\n",
        "name = \"took_no_part\"\nkind = \"claim\"\nread_by = \"rules\"\n\
         rules = [{ id = \"no-part\", pattern = '(?P<justice>[A-Z]+) took no part', \
         documents = { kind = [\"report\"] } }]\n",
        1,
    )
}

/// T3 as 4.4 gives it: when every statement kind of the bench is read only by
/// its rules, a paper is searched for them where the rules read its text, the
/// reader's verdict beside; a paper the rules could not read leaves the bench
/// unsearched. A kind the reader still reads keeps the reader's test.
#[test]
fn t3_a_kind_read_only_by_its_rules_is_searched_where_its_rules_read() {
    let docs = [
        ("r1", "1955-06-01", DECIDED),
        ("o1", "1955-06-01", "DEE dissents."),
    ];
    // The rules read only reports, and o1 is an opinion no reader judged.
    let w = world_with(&docs, |d| rules_only(d, true));
    let (lines, claims) = seat(&w, statements(vec![]), &["r1"]);
    let b = bench(&lines);
    // o1 is no report: no rule reads it, so the bench is not searched there.
    assert_eq!(lines[0].outcome.label(), "pending", "{:?}", b.reasons);
    assert!(
        b.reasons
            .iter()
            .any(|r| r.contains("o1: vote, no rule of the kind reads it")),
        "{:?}",
        b.reasons
    );
    assert!(!b
        .reasons
        .iter()
        .any(|r| r.contains("not judged by a reader")));
    assert!(!claims
        .iter()
        .any(|c| c.attributes.contains_key(BENCH_DERIVED_ATTRIBUTE)));

    // Every paper a report: the rules read both, the reader judged one, and
    // the sides are derived, the reader's verdicts kept beside.
    let everywhere =
        |d: String| rules_only(d, true).replace(", documents = { kind = [\"report\"] }", "");
    let w = world_with(&docs, everywhere);
    let (lines, claims) = seat(&w, statements(vec![]), &["r1"]);
    let b = bench(&lines);
    assert_eq!(lines[0].outcome.label(), "decided", "{:?}", b.reasons);
    assert_eq!(b.coverage["searched_by"], json!("rules"));
    assert_eq!(b.coverage["rules"]["read"], json!(["o1", "r1"]));
    assert_eq!(b.coverage["not_judged"], json!(["o1"]));
    // The reader's verdict on each paper, by class, on the subject's line:
    // o1's window holds no read at all.
    assert_eq!(
        b.coverage["reader"],
        json!({"judged": ["r1"], "no read": ["o1"]})
    );
    // The sides rest on the rules' reads alone and cite no reader's verdict,
    // so a reader's later read of o1 changes no side (ledger row 12's miss in
    // miniature: Territory of Guam v. Olsen's sides changed when update 1 read
    // Marshall's dissent). Watched red on a plant (the whole coverage cited
    // under the side, as before: the sides differed).
    let sides = |claims: &[Claim]| {
        claims
            .iter()
            .filter(|c| c.attributes.contains_key(BENCH_DERIVED_ATTRIBUTE))
            .map(|c| serde_json::to_value(c).unwrap())
            .collect::<Vec<_>>()
    };
    let before = sides(&claims);
    assert!(!before.is_empty());
    let receipt = &before[0]["attributes"][BENCH_DERIVED_ATTRIBUTE];
    assert_eq!(receipt["coverage"]["rules"]["read"], json!(["o1", "r1"]));
    assert!(receipt["coverage"].get("not_judged").is_none(), "{receipt}");
    assert!(receipt["coverage"].get("reader").is_none(), "{receipt}");
    let (_, after) = seat(&w, statements(vec![]), &["r1", "o1"]);
    assert_eq!(
        sides(&after),
        before,
        "o1 now read: the sides stand as they were"
    );

    // An empty paper: its text cannot be read, so the bench is not searched.
    let w = world_with(
        &[
            ("r1", "1955-06-01", DECIDED),
            ("o1", "1955-06-01", "DEE dissents."),
            ("o2", "1955-06-01", " "),
        ],
        everywhere,
    );
    let (lines, _) = seat(&w, statements(vec![]), &["r1", "o1", "o2"]);
    let b = bench(&lines);
    assert_eq!(lines[0].outcome.label(), "pending");
    assert!(
        b.reasons
            .iter()
            .any(|r| r.contains("o2: vote, its text is empty")),
        "{:?}",
        b.reasons
    );

    // took_no_part still the reader's: the reader's verdict decides, as before.
    let w = world_with(&docs, |d| {
        rules_only(d, false).replace(", documents = { kind = [\"report\"] }", "")
    });
    let (lines, _) = seat(&w, statements(vec![]), &["r1"]);
    let b = bench(&lines);
    assert_eq!(lines[0].outcome.label(), "pending");
    assert!(
        b.reasons
            .iter()
            .any(|r| r.contains("1 of the 2 documents") && r.contains("not judged by a reader")),
        "{:?}",
        b.reasons
    );
    assert_eq!(b.coverage["searched_by"], json!("rules and reader"));
}

/// T4. Every derived side cites the tenure row, the opinion of the Court and
/// the coverage record it rests on; a stated side cites its statement.
#[test]
fn t4_every_side_cites_what_it_rests_on() {
    let w = world(&[
        ("r1", "1955-06-01", DECIDED),
        ("o1", "1955-06-01", "DEE dissents."),
    ]);
    let both = ["r1", "o1"];
    let (lines, claims) = seat(&w, statements(vec![]), &both);
    let b = bench(&lines);
    let ann = b.members.iter().find(|m| m.record == "p-ann").unwrap();
    assert_eq!(ann.tenure_row["row"], 1);
    assert!(ann.tenure_row["sha256"]
        .as_str()
        .is_some_and(|s| s.len() == 64));
    let receipt = &claims
        .iter()
        .find(|c| Some(c.id.as_str()) == ann.claim.as_deref())
        .expect("the derived side's claim")
        .attributes[BENCH_DERIVED_ATTRIBUTE];
    assert_eq!(receipt["tenure_row"], ann.tenure_row);
    assert_eq!(receipt["court"][0]["claim"], "s-court");
    assert_eq!(
        receipt["court"][0]["quote"],
        "CY delivered the opinion of the Court."
    );
    assert_eq!(receipt["coverage"]["documents"], 2);
    assert_eq!(receipt["coverage"]["read"], 2);
    assert_eq!(receipt["coverage"], b.coverage);
    let scope = ReadScope::new(
        Some(&w.docs),
        &w.participants,
        &ReadDocuments::whole_sections(both.iter().map(|s| s.to_string()).collect()),
    );
    assert_eq!(scope.searched(["c1"]), (2, 2));
    let dee = b.members.iter().find(|m| m.record == "p-dee").unwrap();
    assert_eq!(dee.statements[0]["claim"], "s-dee");
    assert_eq!(dee.statements[0]["quote"], "DEE dissents.");
    assert_eq!(b.court[0]["claim"], "s-court");
}

/// T4, the texts a derived side rests on (promise 5's invalidation): its
/// receipt names, with the sha256 each had, the opinion of the Court's
/// document and every paper the rules read for the bench's statement kinds,
/// and no paper those kinds do not admit. Judged against the texts now
/// (`rests_on_now`, what `ceek-enrich invalidated` asks), a dissent added to
/// another paper the rules read, or an edit to the opinion of the Court's
/// paper, changes the side; an edit to a transcript, which no statement kind
/// admits, does not.
#[test]
fn t4_a_derived_side_names_every_text_it_rests_on() {
    use super::bench::{rests_on_now, RestsOn};
    let docs = [
        ("r1", "1955-06-01", DECIDED),
        ("o1", "1955-06-01", "DEE dissents."),
        (
            "t1",
            "1955-06-01",
            "ARGUMENT. ANN asked counsel a question.",
        ),
    ];
    // The bench's kinds read only by their rules, which read every report and
    // opinion; no kind admits a transcript.
    let w = world_with(&docs, |d| {
        rules_only(d, true)
            .replace(", documents = { kind = [\"report\"] }", "")
            .replace(
                "read_by = \"rules\"\n",
                "read_by = \"rules\"\ndocuments = { kind = [\"report\", \"opinion\"] }\n",
            )
    });
    let texts: crate::enrichment::atlas::DocumentTexts = docs
        .iter()
        .map(|(k, _, t)| (k.to_string(), t.to_string()))
        .collect();
    let w = World {
        docs: w.docs.with_texts(&texts),
        ..w
    };
    let (lines, claims) = seat(&w, statements(vec![]), &["r1", "o1", "t1"]);
    let b = bench(&lines);
    assert_eq!(lines[0].outcome.label(), "decided", "{:?}", b.reasons);
    assert_eq!(b.coverage["rules"]["not_admitted"], json!(["t1"]));
    let ann = b.members.iter().find(|m| m.record == "p-ann").unwrap();
    let receipt = &claims
        .iter()
        .find(|c| Some(c.id.as_str()) == ann.claim.as_deref())
        .expect("Ann's derived side")
        .attributes[BENCH_DERIVED_ATTRIBUTE];
    let sha = |t: &str| kernel_types::Sha256Hash::of_str(t).to_hex();
    assert_eq!(
        receipt["rests_on"],
        json!([
            { "document": "o1", "text_sha256": sha("DEE dissents.") },
            { "document": "r1", "text_sha256": sha(DECIDED) },
        ])
    );
    // The texts now, after `edits` ((document, its text now, or none: gone)).
    let judged = |edits: &[(&str, Option<&str>)]| {
        let now: BTreeMap<String, String> = docs
            .iter()
            .map(|(k, _, t)| (k.to_string(), Some(*t)))
            .map(|(k, t)| {
                let t = edits.iter().find(|(e, _)| *e == k).map_or(t, |(_, t)| *t);
                (k, t)
            })
            .filter_map(|(k, t)| t.map(|t| (k, sha(t))))
            .collect();
        rests_on_now(receipt, &|doc, _| {
            now.get(doc).cloned().into_iter().collect()
        })
    };
    assert_eq!(judged(&[]), RestsOn::Held);
    let changed = |got: RestsOn, doc: &str| {
        assert!(
            matches!(&got, RestsOn::Changed(why) if why.contains(&format!("of {doc},")) || why.contains(&format!("on {doc},"))),
            "{got:?}, wanted a change naming {doc}"
        );
    };
    // A dissent added to another paper the rules read.
    changed(judged(&[("o1", Some("DEE dissents. ANN dissents."))]), "o1");
    // The opinion of the Court's paper.
    changed(
        judged(&[("r1", Some("REPORT. Decided June 1, 1955. CY delivered the opinion of the Court, BOB concurring."))]),
        "r1",
    );
    // A paper gone.
    changed(judged(&[("o1", None)]), "o1");
    // A transcript no statement kind admits: nothing rests on it.
    assert_eq!(
        judged(&[("t1", Some("ARGUMENT. ANN dissents from counsel."))]),
        RestsOn::Held
    );
}

/// T5. The derivation is deterministic and calls no model: the same
/// statements in any order give the same lines and the same claims. (It is
/// given no asker: `derive_benches` takes none.)
#[test]
fn t5_the_bench_is_deterministic_and_asks_no_model() {
    let w = world(&[
        ("r1", "1955-06-01", DECIDED),
        ("o1", "1955-06-01", "DEE dissents."),
    ]);
    let both = ["r1", "o1"];
    let mut more = statements(vec![
        claim(
            "s-court2",
            "court_opinion",
            "o1",
            "The opinion of the Court is Cy's.",
            json!({"author": "p-cy"}),
        ),
        claim(
            "s-x",
            "vote",
            "r1",
            "It is so ordered.",
            json!({"stance": "majority"}),
        ),
    ]);
    let once = seat(&w, more.clone(), &both);
    more.reverse();
    let again = seat(&w, more, &both);
    let text = |(lines, claims): &(Vec<DerivedValue>, Vec<Claim>)| {
        let mut claims: Vec<String> = claims
            .iter()
            .map(|c| serde_json::to_string(c).unwrap())
            .collect();
        claims.sort();
        (serde_json::to_string(lines).unwrap(), claims)
    };
    assert_eq!(text(&once), text(&again));
    let ids: BTreeSet<&str> = once.1.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids.len(), once.1.len(), "claim ids are unique");
}

/// T2, two readings of one sentence. A window reader's statement whose words
/// lie within a rule-read statement's span in the same text, with the same
/// side, is that statement read again: its failed member is not an unknown
/// that blocks the case (kept, set aside, citing the rule's statement). One
/// that lies within no rule's span still blocks.
#[test]
fn t2_a_second_reading_of_a_rule_read_sentence_is_one_statement() {
    let w = world(&[
        ("r1", "1955-06-01", DECIDED),
        ("o1", "1955-06-01", "DEE dissents. Someone dissents."),
    ]);
    let both = ["r1", "o1"];
    let pin = |start: u64, end: u64| json!({"document": "o1", "text_sha256": "t", "start": start, "end": end});
    let pinned = |mut c: Claim, start: u64, end: u64, rule: bool| {
        c.attributes.insert(PIN.into(), pin(start, end));
        if rule {
            c.attributes.insert(
                crate::enrichment::atlas::resolution_rules::RULE_ATTRIBUTE.into(),
                json!("dissents"),
            );
        }
        c
    };
    let mut claims = statements(vec![]);
    let at = claims
        .iter()
        .position(|c| c.id.as_str() == "s-dee")
        .unwrap();
    claims[at] = pinned(claims[at].clone(), 0, 12, true);
    let again = pinned(
        claim(
            "s-again",
            "vote",
            "o1",
            "DEE dissents.",
            json!({"stance": "dissent"}),
        ),
        0,
        13,
        false,
    );
    let (lines, out) = seat(&w, [claims.clone(), vec![again.clone()]].concat(), &both);
    let b = bench(&lines);
    assert!(
        b.members
            .iter()
            .any(|m| m.record == "p-ann" && m.how == "derived"),
        "{:?}",
        b.reasons
    );
    let kept = b
        .set_aside
        .iter()
        .find(|q| q["claim"] == "s-again")
        .expect("kept, set aside");
    assert_eq!(kept["duplicate_of"], json!(["s-dee"]));
    assert!(
        out.iter().any(|c| c.id.as_str() == "s-again"),
        "never dropped"
    );

    // A reading that starts inside the rule's span and runs past its end (the
    // reader quoting the whole sentence) is the same sentence too.
    let long = pinned(
        claim(
            "s-long",
            "vote",
            "o1",
            "DEE dissents, for reasons",
            json!({"stance": "dissent"}),
        ),
        0,
        25,
        false,
    );
    let (lines, _) = seat(&w, [claims.clone(), vec![long]].concat(), &both);
    let b = bench(&lines);
    let kept = b
        .set_aside
        .iter()
        .find(|q| q["claim"] == "s-long")
        .expect("kept, set aside");
    assert_eq!(kept["duplicate_of"], json!(["s-dee"]));
    assert!(
        b.members
            .iter()
            .any(|m| m.record == "p-ann" && m.how == "derived"),
        "{:?}",
        b.reasons
    );

    // A reading outside every rule's span is still an unknown.
    let other = pinned(
        claim(
            "s-other",
            "vote",
            "o1",
            "Someone dissents.",
            json!({"stance": "dissent"}),
        ),
        14,
        31,
        false,
    );
    let (lines, _) = seat(&w, [claims, vec![again, other]].concat(), &both);
    let b = bench(&lines);
    assert!(b.members.iter().all(|m| m.how != "derived"));
    assert!(
        b.reasons.iter().any(|r| r.starts_with("1 statement(s)")),
        "{:?}",
        b.reasons
    );
}
