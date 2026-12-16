// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/understanding-atlas/src/atlas_traversal/tests/typed.rs@4b029d3d0
//! Typed-query executor tests over a small synthetic hoard atlas: four hoards,
//! five mints, two coins, `holds_coins_of` relations, each atom cited from
//! its own chunk so a row's evidence can be read back exactly.

use super::*;
use crate::atlas_traversal::engine::AtlasView;
use crate::atlas_traversal::typed_check::{signed_years, time_spans};
use crate::enrichment::atlas::atoms::{AtomId, ChunkRef, Claim, Entity, Relation, SectionRange};
use crate::enrichment::ontology::OntologyPolicies;
use crate::taxonomy::{
    ClaimScope, DiscourseAct, EnrichmentDepth, EntityType, EpistemicStatus, RelationType,
};
use understanding_vocab::ontology::decl::{
    AttrDecl, AttrFamily, Force, OntologyTypeDecl, OntologyV1, TypeKind,
};

fn attr(name: &str, family: AttrFamily) -> AttrDecl {
    AttrDecl {
        name: name.into(),
        family,
        description: String::new(),
        derived: None,
        by: None,
        exclusive: false,
        rests_on: Vec::new(),
    }
}

fn policies() -> OntologyPolicies {
    let text = || AttrFamily::Text { values: vec![] };
    OntologyV1 {
        types: vec![
            OntologyTypeDecl {
                name: "hoard".into(),
                kind: TypeKind::Entity,
                attributes: vec![
                    attr("findspot", text()),
                    attr("buried", AttrFamily::Time { range: true }),
                ],
                ..Default::default()
            },
            OntologyTypeDecl {
                name: "mint".into(),
                kind: TypeKind::Entity,
                ..Default::default()
            },
            OntologyTypeDecl {
                name: "coin".into(),
                kind: TypeKind::Entity,
                attributes: vec![
                    attr("mint", AttrFamily::Ref { of: "mint".into() }),
                    attr("hoard", AttrFamily::Ref { of: "hoard".into() }),
                    attr(
                        "weight",
                        AttrFamily::Quantity {
                            unit: Some("g".into()),
                        },
                    ),
                ],
                ..Default::default()
            },
            OntologyTypeDecl {
                name: "attribution".into(),
                kind: TypeKind::Claim,
                force: Some(Force::Assertive),
                subject: Some("coin".into()),
                attributes: vec![attr("proposed_date", AttrFamily::Time { range: true })],
                ..Default::default()
            },
            OntologyTypeDecl {
                name: "holds_coins_of".into(),
                kind: TypeKind::Relation,
                from: Some("hoard".into()),
                to: Some("mint".into()),
                ..Default::default()
            },
        ],
        ..Default::default()
    }
    .into_policies()
}

fn ent(idx: usize, name: &str, ty: &str, attrs: &[(&str, &str)]) -> Entity {
    Entity {
        id: AtomId::entity(idx),
        canonical_name: name.into(),
        aliases: vec![],
        entity_type: EntityType::Other(ty.into()),
        first_appearance: ChunkRef::new(format!("sec_e{idx}"), None),
        description: String::new(),
        salience: 1.0 - idx as f32 / 100.0,
        enrichment_depth: EnrichmentDepth::Extracted,
        affiliation: None,
        role: None,
        participants: Vec::new(),
        defining_quote: None,
        provenance: Default::default(),
        attributes: attrs
            .iter()
            .map(|(k, v)| (k.to_string(), serde_json::Value::String(v.to_string())))
            .collect(),
        concept_kind: None,
    }
}

fn holds(idx: usize, hoard: usize, mint: usize) -> Relation {
    Relation {
        attributes: Default::default(),
        id: AtomId::relation(idx),
        label: "holds_coins_of".into(),
        participants: vec![AtomId::entity(hoard), AtomId::entity(mint)],
        relation_type: RelationType::Other("holds_coins_of".into()),
        evidence: vec![ChunkRef::new(format!("sec_r{idx}"), None)],
        section_range: SectionRange::point("sec_0001"),
        enrichment_depth: EnrichmentDepth::Extracted,
    }
}

/// Hoards 1-5, mints 11-15, coins 21-22.
fn atlas() -> (Vec<Entity>, Vec<Relation>, Vec<Claim>) {
    let mut miletus = ent(11, "Miletus", "mint", &[]);
    miletus.aliases = vec!["Milétos".into()];
    let entities = vec![
        ent(
            1,
            "Demanhur hoard",
            "hoard",
            &[
                ("findspot", "Egypt (vicinity of Demanhur)"),
                ("buried", "c. 318 B.C."),
            ],
        ),
        ent(
            2,
            "Kuft hoard",
            "hoard",
            &[("findspot", "Kuft, Egypt"), ("buried", "325-320 B.C.")],
        ),
        ent(3, "Asia Minor 1964", "hoard", &[("findspot", "Asia Minor")]),
        ent(
            4,
            "Sinan Pascha hoard",
            "hoard",
            &[("findspot", "unknown"), ("buried", "c. 317/6 B.C.")],
        ),
        // Buried across a wide span: starts before every other burial and
        // ends after them, so start-ranking and end-ranking disagree on it.
        ent(
            5,
            "Larnaca hoard",
            "hoard",
            &[("findspot", "Larnaca, Cyprus"), ("buried", "330-310 B.C.")],
        ),
        miletus,
        ent(12, "Sardes", "mint", &[]),
        ent(13, "Lampsacus", "mint", &[]),
        ent(14, "Sardes Serpent workshop", "mint", &[]),
        ent(15, "Abydus", "mint", &[]),
        ent(
            21,
            "Lampsacus stater",
            "coin",
            &[
                ("mint", "entity-0013"),
                ("hoard", "entity-0001"),
                ("weight", "8.4"),
            ],
        ),
        ent(
            22,
            "Sidonian stater",
            "coin",
            &[("mint", "Sidon"), ("hoard", "entity-0002")],
        ),
    ];
    let relations = vec![
        holds(1, 1, 11),
        holds(2, 1, 12),
        holds(3, 1, 13),
        holds(4, 2, 11),
        holds(5, 2, 14),
        holds(6, 3, 12),
        holds(7, 3, 13),
        holds(8, 4, 13),
    ];
    let claims = vec![
        attribution(1, "Struck at Lampsacus under Philip III", "c. 320 B.C."),
        attribution(2, "A later Sidonian issue", "306/5 B.C."),
    ];
    (entities, relations, claims)
}

fn attribution(idx: usize, content: &str, date: &str) -> Claim {
    Claim {
        attributes: [(
            "proposed_date".to_string(),
            serde_json::Value::String(date.into()),
        )]
        .into_iter()
        .collect(),
        subject: Some(AtomId::entity(21)),
        id: AtomId::claim(idx),
        content: content.into(),
        discourse_act: DiscourseAct::Assert,
        epistemic_status: EpistemicStatus::Confident,
        scope: ClaimScope::Universal,
        evidence: vec![ChunkRef::new(format!("sec_c{idx}"), None)],
        attributed_to: None,
        confidence: Some(0.9),
        anchor: None,
        enrichment_depth: EnrichmentDepth::Extracted,
        quotable_excerpt: None,
        claim_kind: Some("attribution".into()),
        concession_outcome: None,
        evidence_kind: None,
    }
}

fn run(json: &str) -> TraversalResult {
    let vocab = policies();
    let (entities, relations, claims) = atlas();
    let query: TypedQuery = serde_json::from_str(json).expect("query parses");
    execute(
        &query,
        AtlasView {
            entities: &entities,
            events: &[],
            states: &[],
            relations: &relations,
            claims: &claims,
            questions: &[],
            configurations: &[],
            edges: &[],
            positions: &[],
            oppositions: &[],
            vocab: Some(&vocab),
        },
    )
}

fn names(r: &TraversalResult) -> Vec<String> {
    let mut n: Vec<String> = r
        .table
        .as_ref()
        .expect("a typed query answers with a table")
        .rows
        .iter()
        .map(|row| row.name.clone())
        .collect();
    n.sort();
    n
}

fn hoards_holding(mints: &[&str]) -> String {
    let rels: Vec<String> = mints
        .iter()
        .map(|m| {
            format!(
                r#"{{"relation":"holds_coins_of","other_type":"mint","other_name":"{m}","negate":false,"where":null}}"#
            )
        })
        .collect();
    format!(
        r#"{{"target_type":"hoard","filters":[],"relations":[{}],"aggregate":"none","aggregate_over":null}}"#,
        rels.join(",")
    )
}

/// Intersection: every relation constraint must hold, and the row cites the
/// hoard's own chunk plus each Relation atom that satisfied a constraint.
#[test]
fn intersection_rows_cite_the_relations_that_satisfied_them() {
    let r = run(&hoards_holding(&["Miletus", "Sardes"]));
    assert!(r.hit);
    assert_eq!(names(&r), ["Demanhur hoard"]);
    let row = &r.table.as_ref().unwrap().rows[0];
    assert_eq!(row.atom_id, "entity-0001");
    assert_eq!(row.evidence, ["sec_e1", "sec_r1", "sec_r2"]);
    assert_eq!(row.via, ["relation-0001", "relation-0002"]);
    assert_eq!(r.headline, "hoard: 1 match");
}

/// A named far end is the atom NAMED that, by canonical name or alias, case-
/// and diacritic-folded — never a longer name that contains it.
#[test]
fn a_named_far_end_matches_whole_names_and_aliases_only() {
    // "Sardes Serpent workshop" (held by Kuft) contains "Sardes" and must not
    // stand in for it.
    assert_eq!(
        names(&run(&hoards_holding(&["Sardes"]))),
        ["Asia Minor 1964", "Demanhur hoard"]
    );
    // An alias, in another case and with its accent dropped.
    assert_eq!(
        names(&run(&hoards_holding(&["MILETOS"]))),
        ["Demanhur hoard", "Kuft hoard"]
    );
}

/// A name no atom carries is reported, not silently answered as empty.
#[test]
fn an_unresolved_name_is_noted() {
    let r = run(&hoards_holding(&["Tarsus"]));
    assert!(
        r.hit,
        "a valid query over atoms that exist answers, with zero rows"
    );
    let table = r.table.unwrap();
    assert!(table.rows.is_empty());
    assert!(
        table
            .notes
            .iter()
            .any(|n| n.contains("'Tarsus' names no mint")),
        "{:?}",
        table.notes
    );
}

fn burial(op: &str, value: &str) -> String {
    format!(
        r#"{{"target_type":"hoard","filters":[{{"attribute":"buried","op":"{op}","value":{value},"negate":false}}],"relations":[],"aggregate":"none","aggregate_over":null}}"#
    )
}

/// A time range compares as an interval: `lt` when it ends before the bound,
/// `gt` when it starts after it, `eq` when it spans it. A hoard with no burial
/// date is set aside and counted, not treated as failing (or passing) it.
#[test]
fn time_filters_compare_signed_year_intervals() {
    // Kuft 325-320 B.C. ends at -320 < -319; Demanhur's -318 does not, and
    // Larnaca 330-310 B.C. ends after the bound however early it starts.
    assert_eq!(names(&run(&burial("lt", "-319"))), ["Kuft hoard"]);
    // Kuft spans -321: it is not wholly before it.
    assert!(names(&run(&burial("lt", "-321"))).is_empty());
    // Demanhur -318 and Sinan Pascha 317/6 B.C. start after -319.
    assert_eq!(
        names(&run(&burial("gt", "-319"))),
        ["Demanhur hoard", "Sinan Pascha hoard"]
    );
    // A text bound reads the same way.
    assert_eq!(
        names(&run(&burial("eq", "\"322 B.C.\""))),
        ["Kuft hoard", "Larnaca hoard"]
    );
    let notes = run(&burial("gt", "-319")).table.unwrap().notes;
    assert!(
        notes
            .iter()
            .any(|n| n == "1 hoard atom(s) set aside: buried unset or unreadable."),
        "{notes:?}"
    );
}

/// `negate` on a filter never turns an absent value into a yes.
#[test]
fn a_negated_filter_does_not_pass_an_unset_value() {
    let q = r#"{"target_type":"hoard","filters":[{"attribute":"buried","op":"lt","value":-319,"negate":true}],"relations":[]}"#;
    // Asia Minor 1964 has no burial date: unjudged, so absent from both answers.
    assert_eq!(
        names(&run(q)),
        ["Demanhur hoard", "Larnaca hoard", "Sinan Pascha hoard"]
    );
}

/// `contains` matches at a word start, folded; negation over a relation
/// excludes the hoards that hold the mint.
#[test]
fn region_filter_with_a_negated_relation() {
    let q = r#"{"target_type":"hoard",
        "filters":[{"attribute":"findspot","op":"contains","value":"egypt","negate":false}],
        "relations":[{"relation":"holds_coins_of","other_type":"mint","other_name":"Sardes","negate":true,"where":null}],
        "aggregate":"none","aggregate_over":null}"#;
    let r = run(q);
    assert_eq!(names(&r), ["Kuft hoard"]);
    assert!(
        r.table.unwrap().notes.iter().any(
            |n| n.starts_with("a negated relation is judged over the links this atlas records")
        ),
        "a negation must say it is closed-world"
    );
    let mid_word = r#"{"target_type":"hoard","filters":[{"attribute":"findspot","op":"contains","value":"gypt","negate":false}],"relations":[]}"#;
    assert!(names(&run(mid_word)).is_empty());
}

/// `count` answers in `matched`; the rows still list and cite the atoms.
#[test]
fn count_reports_matched() {
    let q =
        hoards_holding(&["Lampsacus"]).replace(r#""aggregate":"none""#, r#""aggregate":"count""#);
    let table = run(&q).table.unwrap();
    assert_eq!(table.matched, 3);
    assert_eq!(table.rows.len(), 3);
}

/// Depth 2: mints other than Miletus that share a hoard with it. The `where`
/// names the anchor on the far end; the row cites both hops.
#[test]
fn co_occurrence_through_a_where() {
    let q = r#"{"target_type":"mint",
        "filters":[{"attribute":"name","op":"eq","value":"Miletus","negate":true}],
        "relations":[{"relation":"holds_coins_of","other_type":"hoard","other_name":null,"negate":false,
            "where":{"filters":[],"relations":[{"relation":"holds_coins_of","other_type":"mint","other_name":"Miletus","negate":false}]}}],
        "aggregate":"none","aggregate_over":null}"#;
    let r = run(q);
    assert_eq!(
        names(&r),
        ["Lampsacus", "Sardes", "Sardes Serpent workshop"]
    );
    let sardes = r
        .table
        .unwrap()
        .rows
        .into_iter()
        .find(|row| row.name == "Sardes")
        .unwrap();
    // Sardes' own chunk, Demanhur->Sardes (r2), and Demanhur->Miletus (r1)
    // which qualified Demanhur inside the `where`.
    assert_eq!(sardes.evidence, ["sec_e12", "sec_r2", "sec_r1"]);
}

/// argmin ranks by an interval's START, argmax by its END; a hoard with no
/// readable burial is left out of the ranking and counted.
#[test]
fn argmin_and_argmax_over_a_time_range() {
    let q = |agg: &str| {
        format!(
            r#"{{"target_type":"hoard","filters":[],"relations":[],"aggregate":"{agg}","aggregate_over":"buried"}}"#
        )
    };
    // Larnaca (330-310) both starts first and ends last.
    assert_eq!(names(&run(&q("argmin"))), ["Larnaca hoard"]);
    let latest = run(&q("argmax"));
    assert_eq!(names(&latest), ["Larnaca hoard"]);
    let table = latest.table.unwrap();
    assert_eq!(table.matched, 5);
    // Without Larnaca, the earliest start is Kuft's and the latest end
    // Sinan Pascha's (317/6, read as 317 and 316).
    let not_larnaca = |agg: &str| {
        format!(
            r#"{{"target_type":"hoard","filters":[{{"attribute":"name","op":"eq","value":"Larnaca hoard","negate":true}}],"relations":[],"aggregate":"{agg}","aggregate_over":"buried"}}"#
        )
    };
    assert_eq!(names(&run(&not_larnaca("argmin"))), ["Kuft hoard"]);
    assert_eq!(names(&run(&not_larnaca("argmax"))), ["Sinan Pascha hoard"]);
    assert!(table
        .notes
        .iter()
        .any(|n| n.starts_with("1 matching hoard")));
}

/// argmax over a related type counts distinct linked atoms, inside the
/// `where` the query puts on that type.
#[test]
fn argmax_over_a_related_type_counts_links_in_scope() {
    let most_mints = r#"{"target_type":"hoard","filters":[],"relations":[],"aggregate":"argmax","aggregate_over":"mint"}"#;
    assert_eq!(names(&run(most_mints)), ["Demanhur hoard"]);
    // Mints by how many EGYPTIAN hoards hold them: Miletus 2 (Demanhur, Kuft).
    let most_egyptian_hoards = r#"{"target_type":"mint","filters":[],
        "relations":[{"relation":"holds_coins_of","other_type":"hoard","other_name":null,"negate":false,
            "where":{"filters":[{"attribute":"findspot","op":"contains","value":"Egypt","negate":false}],"relations":[]}}],
        "aggregate":"argmax","aggregate_over":"hoard"}"#;
    assert_eq!(names(&run(most_egyptian_hoards)), ["Miletus"]);
}

/// A ref attribute is a relation spelled `<type>.<attr>`, in either direction;
/// a ref holding a name no atom carries still answers a constraint naming it.
#[test]
fn ref_attributes_link_both_ways() {
    let coin_of = |mint: &str| {
        format!(
            r#"{{"target_type":"coin","filters":[],"relations":[{{"relation":"coin.mint","other_type":"mint","other_name":"{mint}","negate":false,"where":null}}]}}"#
        )
    };
    let lampsacus = run(&coin_of("Lampsacus"));
    assert_eq!(names(&lampsacus), ["Lampsacus stater"]);
    assert_eq!(names(&run(&coin_of("Sidon"))), ["Sidonian stater"]);
    let with_coins = r#"{"target_type":"hoard","filters":[],"relations":[{"relation":"coin.hoard","other_type":"coin","other_name":null,"negate":false,"where":null}]}"#;
    let r = run(with_coins);
    assert_eq!(names(&r), ["Demanhur hoard", "Kuft hoard"]);
    let demanhur = &r.table.unwrap().rows[0];
    // The coin that holds the ref is the citation.
    assert_eq!(demanhur.evidence, ["sec_e1", "sec_e21"]);
}

/// A filtered attribute the atom does not carry shows as null in its row.
#[test]
fn rows_show_named_attributes_the_atom_lacks_as_null() {
    let q = r#"{"target_type":"hoard","filters":[],"relations":[],"aggregate":"argmin","aggregate_over":"buried"}"#;
    let larnaca = &run(q).table.unwrap().rows[0];
    assert_eq!(larnaca.attributes["buried"], "330-310 B.C.");
    let listing = r#"{"target_type":"hoard","filters":[{"attribute":"findspot","op":"contains","value":"Asia","negate":false}],"relations":[],"aggregate":"argmax","aggregate_over":"buried"}"#;
    // Asia Minor 1964 has no burial: unscored, so no winner, and a note.
    let t = run(listing).table.unwrap();
    assert!(t.rows.is_empty());
    assert_eq!(t.matched, 1);
    let tally = r#"{"target_type":"hoard","filters":[],"relations":[],"aggregate":"tally","aggregate_over":"buried"}"#;
    let rows = run(tally).table.unwrap().rows;
    let asia = rows.iter().find(|r| r.name == "Asia Minor 1964").unwrap();
    assert_eq!(asia.attributes["buried"], serde_json::Value::Null);
}

/// Names the vocabulary does not hold are refused with a reason, never
/// skipped; a malformed aggregate does not parse.
#[test]
fn undeclared_names_are_refused() {
    for (q, why) in [
        (
            r#"{"target_type":"coins"}"#,
            "'coins' is not a declared type",
        ),
        (
            r#"{"target_type":"holds_coins_of"}"#,
            "a typed query answers over entity, event or claim types",
        ),
        (
            r#"{"target_type":"hoard","filters":[{"attribute":"mint","op":"eq","value":"x"}]}"#,
            "'mint' is not an attribute of hoard",
        ),
        (
            r#"{"target_type":"coin","filters":[{"attribute":"mint","op":"eq","value":"x"}]}"#,
            "constrain it as the relation 'coin.mint'",
        ),
        (
            r#"{"target_type":"hoard","filters":[{"attribute":"findspot","op":"lt","value":"x"}]}"#,
            "cannot be compared by Lt",
        ),
        (
            r#"{"target_type":"coin","relations":[{"relation":"holds_coins_of","other_type":"mint"}]}"#,
            "joins hoard and mint, not coin and mint",
        ),
        (
            r#"{"target_type":"hoard","aggregate":"argmax","aggregate_over":"findspot"}"#,
            "'findspot' is a text attribute",
        ),
    ] {
        let r = run(q);
        assert!(!r.hit, "{q} should be refused");
        assert!(r.headline.contains(why), "{q}: {}", r.headline);
    }
    for bad in [
        r#"{"target_type":"hoard","aggregate":"argmax"}"#,
        r#"{"target_type":"hoard","aggregate":"count","aggregate_over":"buried"}"#,
        r#"{"target_type":"hoard","aggregate_by":"x"}"#,
    ] {
        assert!(
            serde_json::from_str::<TypedQuery>(bad).is_err(),
            "{bad} should not parse"
        );
    }
}

/// A condition beside its own exact negation at one level is refused by
/// form, naming both, at the top and inside a `where`; the same attribute
/// with another value, or the same relation to another name, is no twin and
/// runs. Seen from the query writer on the wessex-hoard-doc and
/// sep-consciousness-doc dev runs (2026-12-06).
#[test]
fn a_condition_beside_its_own_negation_is_refused() {
    for (q, yes, no) in [
        (
            r#"{"target_type":"hoard","filters":[
                {"attribute":"findspot","op":"contains","value":"Egypt","negate":false},
                {"attribute":"findspot","op":"contains","value":"Egypt","negate":true}]}"#,
            "whose findspot mentions 'Egypt'",
            "whose findspot does not mention 'Egypt'",
        ),
        (
            r#"{"target_type":"hoard","relations":[
                {"relation":"holds_coins_of","other_type":"mint","other_name":"Miletus","negate":true},
                {"relation":"holds_coins_of","other_type":"mint","other_name":"Miletus","negate":false}]}"#,
            "linked by holds_coins_of to the mint named 'Miletus'",
            "not linked by holds_coins_of to the mint named 'Miletus'",
        ),
        (
            r#"{"target_type":"coin","relations":[{"relation":"coin.hoard","other_type":"hoard","where":{"relations":[
                {"relation":"holds_coins_of","other_type":"mint","other_name":"Miletus"},
                {"relation":"holds_coins_of","other_type":"mint","other_name":"Miletus","negate":true}]}}]}"#,
            "each hoard \"linked by holds_coins_of to the mint named 'Miletus'\"",
            "not linked by holds_coins_of to the mint named 'Miletus'",
        ),
    ] {
        let parsed: TypedQuery = serde_json::from_str(q).unwrap();
        let why = parsed.negated_twin().expect(q);
        assert!(why.contains(yes) && why.contains(no), "{q}: {why}");
        let r = run(q);
        assert!(!r.hit, "{q} should be refused");
        assert!(r.headline.contains(no), "{q}: {}", r.headline);
    }
    for q in [
        r#"{"target_type":"hoard","filters":[
            {"attribute":"findspot","op":"contains","value":"Egypt","negate":false},
            {"attribute":"findspot","op":"contains","value":"Kuft","negate":true}]}"#,
        r#"{"target_type":"hoard","relations":[
            {"relation":"holds_coins_of","other_type":"mint","other_name":"Miletus"},
            {"relation":"holds_coins_of","other_type":"mint","other_name":"Abydus","negate":true}]}"#,
        // A twin at different levels is two atoms, not one: no contradiction.
        r#"{"target_type":"hoard","filters":[{"attribute":"findspot","op":"contains","value":"Egypt"}],
            "relations":[{"relation":"holds_coins_of","other_type":"mint","negate":true,
                "where":{"filters":[{"attribute":"name","op":"contains","value":"Egypt"}]}}]}"#,
    ] {
        let parsed: TypedQuery = serde_json::from_str(q).unwrap();
        assert_eq!(parsed.negated_twin(), None, "{q}");
    }
    let kept = run(r#"{"target_type":"hoard","filters":[
            {"attribute":"findspot","op":"contains","value":"Egypt","negate":false},
            {"attribute":"findspot","op":"contains","value":"Kuft","negate":true}]}"#);
    assert!(kept.hit, "{}", kept.headline);
}

/// A two-party statement joining the target's type to itself reads two ways,
/// and each swapped reading exchanges exactly the two sides; a statement whose
/// sides join different types, or a negated side, has none
/// (brothers-karamazov-book-1-doc, 2026-12-07: "Whom did Fyodor Pavlovitch
/// marry?" written with him as the `subject` of a 'wife of' kinship).
#[test]
fn a_two_party_statement_reads_with_its_sides_swapped() {
    let q = |json: &str| serde_json::from_str::<TypedQuery>(json).unwrap();
    let wrong = q(r#"{"target_type":"character","relations":[
        {"relation":"kinship.relative","other_type":"kinship","where":{
          "filters":[{"attribute":"tie","op":"eq","value":"wife of","negate":false}],
          "relations":[{"relation":"kinship.subject","other_type":"character","other_name":"Fyodor Pavlovitch"}]}}]}"#);
    let right = q(r#"{"target_type":"character","relations":[
        {"relation":"kinship.subject","other_type":"kinship","where":{
          "filters":[{"attribute":"tie","op":"eq","value":"wife of","negate":false}],
          "relations":[{"relation":"kinship.relative","other_type":"character","other_name":"Fyodor Pavlovitch"}]}}]}"#);
    let swapped = wrong.sides_swapped();
    assert_eq!(swapped.len(), 1);
    assert_eq!(swapped[0].0, right);
    assert!(
        swapped[0].1.contains("the `relative` of a kinship (with tie 'wife of') whose `subject` is the character named 'Fyodor Pavlovitch'"),
        "{}",
        swapped[0].1
    );
    assert_eq!(right.sides_swapped()[0].0, wrong);

    // Different types at the two ends: the form says which is which.
    let place = q(r#"{"target_type":"place","relations":[
        {"relation":"life_event.place","other_type":"life_event","where":{
          "relations":[{"relation":"life_event.subject","other_type":"character","other_name":"Dmitri"}]}}]}"#);
    assert!(place.sides_swapped().is_empty());
    // A negated side is an exclusion, not a reading.
    let negated = q(r#"{"target_type":"character","relations":[
        {"relation":"kinship.relative","other_type":"kinship","where":{
          "relations":[{"relation":"kinship.subject","other_type":"character","other_name":"Dmitri","negate":true,"asked_by":"not"}]}}]}"#);
    assert!(negated.sides_swapped().is_empty());
    assert!(wrong.both_ways().is_empty());

    // One tie asked both ways round at once: each alone is a reading.
    let both = q(r#"{"target_type":"character","relations":[
        {"relation":"kinship.subject","other_type":"kinship","where":{
          "filters":[{"attribute":"tie","op":"eq","value":"wife of","negate":false}],
          "relations":[{"relation":"kinship.relative","other_type":"character","other_name":"Fyodor Pavlovitch"}]}},
        {"relation":"kinship.relative","other_type":"kinship","where":{
          "filters":[{"attribute":"tie","op":"eq","value":"husband of","negate":false}],
          "relations":[{"relation":"kinship.subject","other_type":"character","other_name":"Fyodor Pavlovitch"}]}}]}"#);
    let alone = both.both_ways();
    assert_eq!(alone.len(), 2);
    assert_eq!(alone[0].0, right);
    assert_eq!(alone[1].0.relations, both.relations[1..].to_vec());
    assert!(
        alone[0].1.contains("so the record must state both"),
        "{}",
        alone[0].1
    );
}

/// Each negated condition, at any level, cites the question's own words that
/// ask for it, found in the question with case and punctuation folded and at
/// word boundaries; a missing or absent citation names the condition. A
/// condition that is not negated needs none (wessex-hoard-doc, 2026-12-07:
/// "not linked to any attribution" on a question that asked for no exclusion).
#[test]
fn a_negation_cites_the_words_of_the_question_that_ask_for_it() {
    let q = |json: &str| serde_json::from_str::<TypedQuery>(json).unwrap();
    let plain = q(r#"{"target_type":"hoard","filters":[
        {"attribute":"findspot","op":"contains","value":"Egypt","negate":false}]}"#);
    assert_eq!(
        plain.unasked_negation("Which hoards were found in Egypt?"),
        None
    );

    let stray = q(r#"{"target_type":"hoard","filters":[
        {"attribute":"findspot","op":"contains","value":"Egypt","negate":false}],
        "relations":[{"relation":"holds_coins_of","other_type":"mint","negate":true}]}"#);
    let why = stray
        .unasked_negation("Which hoards were found in Egypt?")
        .unwrap();
    assert!(
        why.contains("excludes \"not linked by holds_coins_of to any mint\"")
            && why.contains("names no words of the question"),
        "{why}"
    );

    let cited = q(r#"{"target_type":"hoard","filters":[
        {"attribute":"findspot","op":"contains","value":"Egypt","negate":true,"asked_by":"OUTSIDE OF"}]}"#);
    assert_eq!(
        cited.unasked_negation("Which hoards, outside of Egypt, hold coins?"),
        None
    );
    let why = cited
        .unasked_negation("Which hoards hold coins of Egypt?")
        .unwrap();
    assert!(
        why.contains("the question does not say \"OUTSIDE OF\""),
        "{why}"
    );
    // Whole words: "not" is not in "cannot"; "didn't" is in "didn't".
    let not = q(r#"{"target_type":"hoard","filters":[
        {"attribute":"findspot","op":"contains","value":"Egypt","negate":true,"asked_by":"not"}]}"#);
    assert!(not
        .unasked_negation("Which hoards cannot be dated?")
        .is_some());
    let didnt = q(r#"{"target_type":"hoard","filters":[
        {"attribute":"findspot","op":"contains","value":"Egypt","negate":true,"asked_by":"didn't"}]}"#);
    assert_eq!(
        didnt.unasked_negation("Which hoards didn't turn up in Egypt?"),
        None
    );

    // Inside a `where`: the far end's negation cites the question too.
    let nested = q(
        r#"{"target_type":"coin","relations":[{"relation":"coin.hoard","other_type":"hoard","where":{
        "filters":[{"attribute":"findspot","op":"contains","value":"Egypt","negate":true,"asked_by":""}]}}]}"#,
    );
    let why = nested
        .unasked_negation("Which coins were in a hoard found outside Egypt?")
        .unwrap();
    assert!(
        why.contains("whose findspot does not mention 'Egypt'"),
        "{why}"
    );
    // The wire leaves `asked_by` out when unset, so a query written before
    // it serialises as it was written.
    assert!(!serde_json::to_string(&stray).unwrap().contains("asked_by"));

    // Without exactly the unasked negations, at every level, each named;
    // the rest of the query, an asked negation included, stays.
    let (kept, dropped) = stray
        .without_unasked_negations("Which hoards were found in Egypt?")
        .unwrap();
    assert_eq!(
        dropped,
        vec!["not linked by holds_coins_of to any mint".to_string()]
    );
    assert!(kept.relations.is_empty());
    assert_eq!(kept.filters, stray.filters);
    assert_eq!(
        kept.unasked_negation("Which hoards were found in Egypt?"),
        None
    );
    let (kept, dropped) = nested
        .without_unasked_negations("Which coins were in a hoard found outside Egypt?")
        .unwrap();
    assert_eq!(
        dropped,
        vec!["whose findspot does not mention 'Egypt'".to_string()]
    );
    assert!(kept.relations[0]
        .within
        .as_ref()
        .unwrap()
        .filters
        .is_empty());
    assert!(cited
        .without_unasked_negations("Which hoards, outside of Egypt, hold coins?")
        .is_none());
    assert!(plain.without_unasked_negations("Which hoards?").is_none());
}

/// Depth 3 (a `where` inside a `where`, refused at parse until 2026-11-17):
/// coins in a hoard that holds coins of a mint also found in a named hoard.
/// Asia Minor 1964 holds Sardes and Lampsacus; Demanhur holds both, so its
/// Lampsacus stater qualifies; Kuft holds neither. Naming Kuft instead
/// (Miletus, the Serpent workshop) reaches Demanhur through Miletus, and Kuft
/// itself, so both coins qualify. The row cites the third-level link.
#[test]
fn a_where_inside_a_where_reaches_a_third_level() {
    let q = |hoard: &str| {
        format!(
            r#"{{"target_type":"coin","filters":[],"relations":[{{"relation":"coin.hoard","other_type":"hoard","other_name":null,"negate":false,
            "where":{{"filters":[],"relations":[{{"relation":"holds_coins_of","other_type":"mint","other_name":null,"negate":false,
                "where":{{"filters":[],"relations":[{{"relation":"holds_coins_of","other_type":"hoard","other_name":"{hoard}","negate":false}}]}}}}]}}}}],
            "aggregate":"none","aggregate_over":null}}"#
        )
    };
    let r = run(&q("Asia Minor 1964"));
    assert_eq!(names(&r), ["Lampsacus stater"]);
    let row = &r.table.unwrap().rows[0];
    // Asia Minor -> Sardes (r6) or -> Lampsacus (r7): the innermost hop.
    assert!(
        row.evidence.iter().any(|e| e == "sec_r6" || e == "sec_r7"),
        "{:?}",
        row.evidence
    );
    assert_eq!(
        names(&run(&q("Kuft hoard"))),
        ["Lampsacus stater", "Sidonian stater"]
    );
    // A name no hoard carries, three levels down, is still reported.
    let r = run(&q("Nowhere hoard"));
    assert!(names(&r).is_empty());
    assert!(
        r.table
            .unwrap()
            .notes
            .iter()
            .any(|n| n.contains("'Nowhere hoard' names no hoard")),
        "the innermost name is checked"
    );
}

/// Past `MAX_DEPTH` levels of relations the query is refused with the
/// reason; at it, it runs.
#[test]
fn relations_nest_at_most_max_depth_levels() {
    // levels alternate hoard/mint from a mint target: level k reaches a hoard
    // when k is odd
    let nest = |levels: usize| {
        let mut inner = String::from("null");
        for k in (2..=levels).rev() {
            let other = if k % 2 == 1 { "hoard" } else { "mint" };
            inner = format!(
                r#"{{"filters":[],"relations":[{{"relation":"holds_coins_of","other_type":"{other}","other_name":null,"negate":false,"where":{inner}}}]}}"#
            );
        }
        format!(
            r#"{{"target_type":"mint","filters":[],"relations":[{{"relation":"holds_coins_of","other_type":"hoard","other_name":null,"negate":false,"where":{inner}}}],"aggregate":"none","aggregate_over":null}}"#
        )
    };
    let at = run(&nest(MAX_DEPTH));
    assert!(at.hit, "{}", at.headline);
    let past = run(&nest(MAX_DEPTH + 1));
    assert!(!past.hit);
    assert!(
        past.headline.contains("a query nests at most 4"),
        "{}",
        past.headline
    );
}

/// A negated relation at the third level makes the query one that asks for an
/// absent link, as a negated one at the first or second does.
#[test]
fn a_negated_third_level_relation_is_judged_as_absence() {
    // coins in a hoard holding coins of a mint that no hoard named Kuft holds
    let q = r#"{"target_type":"coin","filters":[],"relations":[{"relation":"coin.hoard","other_type":"hoard","other_name":null,"negate":false,
        "where":{"filters":[],"relations":[{"relation":"holds_coins_of","other_type":"mint","other_name":null,"negate":false,
            "where":{"filters":[],"relations":[{"relation":"holds_coins_of","other_type":"hoard","other_name":"Kuft hoard","negate":true}]}}]}}],
        "aggregate":"none","aggregate_over":null}"#;
    // Demanhur holds Sardes and Lampsacus, which Kuft does not; Kuft holds
    // only Miletus and the Serpent workshop, both in Kuft.
    assert_eq!(names(&run(q)), ["Lampsacus stater"]);
}

/// The K2 reference shape round-trips: what parses serialises back to the
/// same JSON value.
#[test]
fn the_wire_shape_round_trips() {
    for q in [
        r#"{"target_type":"hoard","filters":[{"attribute":"buried","op":"lt","value":-310,"negate":false}],"relations":[{"relation":"holds_coins_of","other_type":"mint","other_name":"Tarsus","negate":false,"where":null}],"aggregate":"none","aggregate_over":null}"#,
        r#"{"target_type":"mint","filters":[],"relations":[{"relation":"holds_coins_of","other_type":"hoard","other_name":null,"negate":false,"where":{"filters":[],"relations":[{"relation":"holds_coins_of","other_type":"mint","other_name":"Tarsus","negate":false}]}}],"aggregate":"argmax","aggregate_over":"hoard"}"#,
        r#"{"target_type":"hoard","filters":[],"relations":[],"aggregate":"argmin","aggregate_over":"buried"}"#,
        r#"{"target_type":"hoard","filters":[],"relations":[],"aggregate":"tally","aggregate_over":"findspot"}"#,
        // depth 3: an inner `where` is on the wire only when set
        r#"{"target_type":"coin","filters":[],"relations":[{"relation":"coin.hoard","other_type":"hoard","other_name":null,"negate":false,"where":{"filters":[],"relations":[{"relation":"holds_coins_of","other_type":"mint","other_name":null,"negate":false,"where":{"filters":[{"attribute":"name","op":"eq","value":"Sardes","negate":false}],"relations":[]}}]}}],"aggregate":"none","aggregate_over":null}"#,
    ] {
        let parsed: TypedQuery = serde_json::from_str(q).unwrap();
        let back = serde_json::to_value(&parsed).unwrap();
        assert_eq!(back, serde_json::from_str::<serde_json::Value>(q).unwrap());
    }
}

#[test]
fn years_read_signed_with_span_shorthand() {
    assert_eq!(signed_years("c. 317/6 B.C."), [-317.0, -316.0]);
    assert_eq!(signed_years("1914/15"), [1914.0, 1915.0]);
    assert_eq!(signed_years("325-320 BCE"), [-325.0, -320.0]);
    assert_eq!(signed_years("~1905"), [1905.0]);
    assert!(signed_years("third century B.C.").is_empty());
    assert!(signed_years("4th century").is_empty());
    // "bc" inside a word is not an era.
    assert_eq!(signed_years("abc 300"), [300.0]);
}

/// Business dates read as their day or month, never as stray years: read as
/// years, `2026-10-20` was 2026, 10 and 20, so it passed "before the year 100".
#[test]
fn dates_read_as_their_day_or_month() {
    let day = time_spans("2026-10-20");
    assert_eq!(day.len(), 1);
    let (start, end) = day[0];
    assert!(2026.79 < start && end < 2026.81 && end > start, "{day:?}");
    assert_eq!(time_spans("20 October 2026"), day);
    assert_eq!(time_spans("Oct 20, 2026"), day);
    let month = time_spans("October 2026");
    assert_eq!(month, time_spans("2026-10"));
    assert!(month[0].0 <= start && end <= month[0].1);
    let december = time_spans("2026-12");
    assert_eq!(december[0].1, 2027.0);
    assert_eq!(time_spans("2026"), [(2026.0, 2027.0)]);
    assert_eq!(time_spans("c. 320 B.C."), [(-320.0, -319.0)]);
    assert!(time_spans("2026-10-20")[0].1 <= time_spans("2026-10-21")[0].0);
}

/// A declared CLAIM type is listed like an entity type: its claims are the
/// rows, named by their content and cited by their own evidence.
#[test]
fn a_claim_type_lists_its_claims() {
    let q = r#"{"target_type":"attribution","filters":[{"attribute":"proposed_date","op":"lt","value":-310,"negate":false}],"relations":[]}"#;
    let r = run(q);
    assert_eq!(names(&r), ["Struck at Lampsacus under Philip III"]);
    assert_eq!(r.claims.len(), 1);
    assert_eq!(r.table.unwrap().rows[0].evidence, ["sec_c1"]);
}

/// A claim type's declared `subject` links its claims to the record they are
/// about, both ways, like a ref attribute. The issues journey asks "the
/// confirmed states of the cases mira reported" through `case_state.subject`,
/// refused as no ref until 2026-10-20.
#[test]
fn a_claim_reaches_its_subject_and_back() {
    let about = |coin: &str| {
        format!(
            r#"{{"target_type":"attribution","filters":[],"relations":[{{"relation":"attribution.subject","other_type":"coin","other_name":"{coin}","negate":false,"where":null}}]}}"#
        )
    };
    let r = run(&about("Lampsacus stater"));
    assert_eq!(
        names(&r),
        [
            "A later Sidonian issue",
            "Struck at Lampsacus under Philip III"
        ]
    );
    assert!(run(&about("Sidonian stater"))
        .table
        .unwrap()
        .rows
        .is_empty());
    let attributed = r#"{"target_type":"coin","filters":[],"relations":[{"relation":"attribution.subject","other_type":"attribution","other_name":null,"negate":false,"where":null}]}"#;
    let r = run(attributed);
    assert_eq!(names(&r), ["Lampsacus stater"]);
    // the row names the claims that hold the ref, so a caller cites those
    // statements, not their chunks
    let row = &r.table.unwrap().rows[0];
    assert_eq!(row.via.len(), 2, "{:?}", row.via);
    assert!(
        row.via.iter().all(|id| id.starts_with("claim-")),
        "{:?}",
        row.via
    );
}

/// The brief renders the table: one cited line per row, absent attributes as
/// `(unset)`, a count line, and the notes.
#[test]
fn the_brief_is_a_cited_table() {
    use crate::atlas_traversal::brief::assemble_brief;
    let text = assemble_brief(&run(&hoards_holding(&["Miletus", "Sardes"]))).to_text();
    assert!(
        text.contains(
            "- [extracted] Demanhur hoard — buried=c. 318 B.C.; findspot=Egypt (vicinity of Demanhur) [sec_e1, sec_r1, sec_r2]"
        ),
        "{text}"
    );
    assert!(text.contains("\ncount: 1\n"), "{text}");

    let tally = r#"{"target_type":"hoard","filters":[],"relations":[],"aggregate":"tally","aggregate_over":"buried"}"#;
    let text = assemble_brief(&run(tally)).to_text();
    assert!(
        text.contains(
            "- [extracted] Asia Minor 1964 — buried=(unset); findspot=Asia Minor [sec_e3]"
        ),
        "{text}"
    );

    let best = r#"{"target_type":"hoard","filters":[],"relations":[],"aggregate":"argmax","aggregate_over":"buried"}"#;
    let text = assemble_brief(&run(best)).to_text();
    assert!(text.contains("\ncount: 1 of 5 that match\n"), "{text}");
    assert!(
        text.contains("note: 1 matching hoard atom(s) carry no readable buried"),
        "{text}"
    );
}

/// A declared event type is listed as entities and claims are, with its
/// attributes. Failing input, named: saltgrass's recipe declares `incident`
/// as an event; its 12 incident records were refused by the typed query
/// ("answers over entity or claim types"), then, let through, matched no
/// atom, so the public surface could not show them (2026-10-14).
#[test]
fn a_declared_event_type_is_listed() {
    let vocab = OntologyV1 {
        types: vec![OntologyTypeDecl {
            name: "excavation".into(),
            kind: TypeKind::Event,
            attributes: vec![attr("site", AttrFamily::Text { values: vec![] })],
            ..Default::default()
        }],
        ..Default::default()
    }
    .into_policies();
    let event: crate::enrichment::atlas::atoms::Event = serde_json::from_value(serde_json::json!({
        "id": "event-dig", "description": "the 1964 excavation at the findspot",
        "event_type": "excavation", "section_position": {"section_id": "sec_00001"},
        "enrichment_depth": "extracted", "attributes": {"site": "Asia Minor"}
    }))
    .expect("an event atom parses");
    let query: TypedQuery = serde_json::from_str(r#"{"target_type":"excavation"}"#).unwrap();
    let r = execute(
        &query,
        AtlasView {
            entities: &[],
            events: std::slice::from_ref(&event),
            states: &[],
            relations: &[],
            claims: &[],
            questions: &[],
            configurations: &[],
            edges: &[],
            positions: &[],
            oppositions: &[],
            vocab: Some(&vocab),
        },
    );
    let rows = r.table.expect("a table").rows;
    assert_eq!(rows.len(), 1, "{}", r.headline);
    assert_eq!(rows[0].name, "the 1964 excavation at the findspot");
    assert_eq!(rows[0].attributes["site"], "Asia Minor");
    assert_eq!(r.events.len(), 1);
}

/// An exhaustive answer is every match. With 70 more hoards holding Lampsacus
/// (73 in all, past [`ENUMERATE_MAX`]), `execute_reached`, the path of the
/// `ontology query` verb, returns all 73 rows and no cap note; `execute`, the
/// keyword plans' and the brief's path, keeps the scannability cap and names it.
/// Promise 9 on llama.cpp: "issues fixed by changes that touched
/// convert_hf_to_gguf.py" matched 98 and returned 64 (p9-dev hand check, F22).
#[test]
fn the_query_verb_returns_every_match_past_the_brief_cap() {
    let vocab = policies();
    let (mut entities, mut relations, claims) = atlas();
    for i in 0..70 {
        entities.push(ent(100 + i, &format!("hoard {i}"), "hoard", &[]));
        relations.push(holds(100 + i, 100 + i, 13));
    }
    let view = || AtlasView {
        entities: &entities,
        events: &[],
        states: &[],
        relations: &relations,
        claims: &claims,
        questions: &[],
        configurations: &[],
        edges: &[],
        positions: &[],
        oppositions: &[],
        vocab: Some(&vocab),
    };
    let query: TypedQuery = serde_json::from_str(&hoards_holding(&["Lampsacus"])).unwrap();
    let (whole, _) = execute_reached(&query, view());
    let table = whole.table.expect("a table");
    assert_eq!(table.matched, 73);
    assert_eq!(table.rows.len(), 73, "every match is a row");
    assert_eq!(whole.entities.len(), 73);
    assert!(
        !table.notes.iter().any(|n| n.contains("showing the first")),
        "{:?}",
        table.notes
    );
    let capped = execute(&query, view()).table.expect("a table");
    assert_eq!(capped.matched, 73);
    assert_eq!(capped.rows.len(), ENUMERATE_MAX);
    assert!(capped
        .notes
        .iter()
        .any(|n| n.contains("showing the first 64 of 73")));
}

/// `ruler role_of person`: a ruler is a person the graph records in that role.
/// A coin's `ruler` holds a person atom; asking for coins of the ruler Beonna
/// finds it, and a person no coin names as ruler is no ruler.
#[test]
fn a_person_held_as_a_coins_ruler_is_a_ruler() {
    let vocab = crate::atlas_traversal::test_fixtures::numismatics_policies();
    let mut beonna = ent(31, "Beonna of East Anglia", "person", &[]);
    beonna.aliases = vec!["Beonna".into()];
    let entities = vec![
        beonna,
        ent(32, "Efe", "person", &[]),
        ent(
            41,
            "Beonna penny",
            "coin",
            &[("ruler", "entity-0031"), ("metal", "silver")],
        ),
        ent(
            42,
            "Offa penny",
            "coin",
            &[("ruler", "Offa"), ("metal", "silver")],
        ),
    ];
    let query = |json: &str| {
        let q: TypedQuery = serde_json::from_str(json).expect("query parses");
        execute(
            &q,
            AtlasView {
                entities: &entities,
                events: &[],
                states: &[],
                relations: &[],
                claims: &[],
                questions: &[],
                configurations: &[],
                edges: &[],
                positions: &[],
                oppositions: &[],
                vocab: Some(&vocab),
            },
        )
    };
    let coins = query(
        r#"{"target_type":"coin","filters":[],"relations":[{"relation":"coin.ruler","other_type":"ruler","other_name":"Beonna","negate":false,"where":null}],"aggregate":"none","aggregate_over":null}"#,
    );
    assert_eq!(names(&coins), vec!["Beonna penny".to_string()]);
    let rulers = query(
        r#"{"target_type":"ruler","filters":[],"relations":[],"aggregate":"none","aggregate_over":null}"#,
    );
    assert_eq!(names(&rulers), vec!["Beonna of East Anglia".to_string()]);
}

/// The fallback name match: a name that matches nothing exactly is read as the
/// one record every word of it is in, or the one record within a letter of it,
/// and the answer says so; a name several records could be substitutes
/// nothing and names them; `Exact` turns the fallback off.
#[test]
fn a_name_that_matches_nothing_exactly_is_read_as_one_record_and_said() {
    let vocab = crate::atlas_traversal::test_fixtures::numismatics_policies();
    let entities = vec![
        ent(31, "Beonna of East Anglia", "person", &[]),
        ent(32, "Offa of Mercia", "person", &[]),
        ent(33, "Offa of Essex", "person", &[]),
        ent(41, "Beonna penny", "coin", &[("ruler", "entity-0031")]),
        ent(42, "Offa penny", "coin", &[("ruler", "entity-0032")]),
        ent(43, "Essex sceatta", "coin", &[("ruler", "entity-0033")]),
    ];
    let query = |name: &str, matching: NameMatch| {
        let q: TypedQuery = serde_json::from_str(&format!(
            r#"{{"target_type":"coin","filters":[],"relations":[{{"relation":"coin.ruler","other_type":"ruler","other_name":"{name}","negate":false,"where":null}}],"aggregate":"none","aggregate_over":null}}"#
        ))
        .expect("query parses");
        execute_matched(
            &q,
            AtlasView {
                entities: &entities,
                events: &[],
                states: &[],
                relations: &[],
                claims: &[],
                questions: &[],
                configurations: &[],
                edges: &[],
                positions: &[],
                oppositions: &[],
                vocab: Some(&vocab),
            },
            matching,
        )
        .0
    };
    let notes = |r: &TraversalResult| r.table.as_ref().unwrap().notes.join(" ");

    let words = query("Beonna", NameMatch::Loose);
    assert_eq!(names(&words), vec!["Beonna penny".to_string()]);
    assert!(notes(&words).contains(
        "'Beonna' names no ruler atom exactly; it is read as 'Beonna of East Anglia' (every word"
    ));

    let spelling = query("Beona of East Anglia", NameMatch::Loose);
    assert_eq!(names(&spelling), vec!["Beonna penny".to_string()]);
    assert!(notes(&spelling).contains("(the spelling is within"));

    let two = query("Offa", NameMatch::Loose);
    assert!(names(&two).is_empty());
    assert!(notes(&two)
        .contains("It could be any of 'Offa of Essex', 'Offa of Mercia'; name one in full."));

    let exact = query("Beonna", NameMatch::Exact);
    assert!(names(&exact).is_empty());
    assert!(notes(&exact).contains("'Beonna' names no ruler atom in this atlas"));

    let whole = query("Offa of Mercia", NameMatch::Loose);
    assert_eq!(names(&whole), vec!["Offa penny".to_string()]);
    assert!(!notes(&whole).contains("names no"));
}

/// A record named "Family, Given", as a mail header writes a person, is met by
/// "Given Family" under the every-word rule: the comma is no part of a word.
#[test]
fn a_family_comma_given_name_is_met_by_its_words_in_either_order() {
    let vocab = crate::atlas_traversal::test_fixtures::numismatics_policies();
    let entities = vec![
        ent(31, "Causholli, Monika", "person", &[]),
        ent(32, "Davis, Pete", "person", &[]),
        ent(41, "Monika penny", "coin", &[("ruler", "entity-0031")]),
        ent(42, "Pete penny", "coin", &[("ruler", "entity-0032")]),
    ];
    let query = |name: &str| {
        let q: TypedQuery = serde_json::from_str(&format!(
            r#"{{"target_type":"coin","filters":[],"relations":[{{"relation":"coin.ruler","other_type":"ruler","other_name":"{name}","negate":false,"where":null}}],"aggregate":"none","aggregate_over":null}}"#
        ))
        .expect("query parses");
        execute_matched(
            &q,
            AtlasView {
                entities: &entities,
                events: &[],
                states: &[],
                relations: &[],
                claims: &[],
                questions: &[],
                configurations: &[],
                edges: &[],
                positions: &[],
                oppositions: &[],
                vocab: Some(&vocab),
            },
            NameMatch::Loose,
        )
        .0
    };
    assert_eq!(
        names(&query("Monika Causholli")),
        vec!["Monika penny".to_string()]
    );
    assert_eq!(names(&query("Pete Davis")), vec!["Pete penny".to_string()]);
    assert!(names(&query("Pete Causholli")).is_empty());
}

/// A family-comma-given name is one person, not a joint record: with another
/// record that also carries "Monika", the name "Monika" is ambiguous between
/// the two and named so, never read as the other record (work-mail miniature,
/// 2026-12-09: "Monika" read as "Monika Causholli's husband").
#[test]
fn a_family_comma_given_name_is_not_a_joint_record() {
    let vocab = crate::atlas_traversal::test_fixtures::numismatics_policies();
    let entities = vec![
        ent(31, "Causholli, Monika", "person", &[]),
        ent(32, "Monika Causholli's husband", "person", &[]),
        ent(41, "Monika penny", "coin", &[("ruler", "entity-0031")]),
        ent(42, "Husband penny", "coin", &[("ruler", "entity-0032")]),
    ];
    let q: TypedQuery = serde_json::from_str(
        r#"{"target_type":"coin","filters":[],"relations":[{"relation":"coin.ruler","other_type":"ruler","other_name":"Monika","negate":false,"where":null}],"aggregate":"none","aggregate_over":null}"#,
    )
    .expect("query parses");
    let r = execute_matched(
        &q,
        AtlasView {
            entities: &entities,
            events: &[],
            states: &[],
            relations: &[],
            claims: &[],
            questions: &[],
            configurations: &[],
            edges: &[],
            positions: &[],
            oppositions: &[],
            vocab: Some(&vocab),
        },
        NameMatch::Loose,
    )
    .0;
    assert!(names(&r).is_empty(), "{:?}", names(&r));
    let notes = r.table.as_ref().unwrap().notes.join(" ");
    assert!(
        notes.contains("Causholli, Monika") && notes.contains("husband"),
        "{notes}"
    );
    assert!(!notes.contains("joint record"), "{notes}");
}

/// Two records with one name in two orders (a person's two addresses, each
/// a header record: "Causholli, Monika" and "Monika Causholli"): neither is
/// a joint record, and the name, even matched exactly, names both and
/// settles on neither (work-mail miniature, 2026-12-09).
#[test]
fn one_name_in_two_orders_names_both_records_and_picks_neither() {
    let vocab = crate::atlas_traversal::test_fixtures::numismatics_policies();
    let entities = vec![
        ent(31, "Causholli, Monika", "person", &[]),
        ent(32, "Monika Causholli", "person", &[]),
        ent(41, "Work penny", "coin", &[("ruler", "entity-0031")]),
        ent(42, "Home penny", "coin", &[("ruler", "entity-0032")]),
    ];
    let query = |name: &str| {
        let q: TypedQuery = serde_json::from_str(&format!(
            r#"{{"target_type":"coin","filters":[],"relations":[{{"relation":"coin.ruler","other_type":"ruler","other_name":"{name}","negate":false,"where":null}}],"aggregate":"none","aggregate_over":null}}"#
        ))
        .expect("query parses");
        execute_matched(
            &q,
            AtlasView {
                entities: &entities,
                events: &[],
                states: &[],
                relations: &[],
                claims: &[],
                questions: &[],
                configurations: &[],
                edges: &[],
                positions: &[],
                oppositions: &[],
                vocab: Some(&vocab),
            },
            NameMatch::Loose,
        )
        .0
    };
    for name in ["Monika Causholli", "Causholli, Monika", "Monika"] {
        let r = query(name);
        assert!(names(&r).is_empty(), "{name}: {:?}", names(&r));
        let notes = r.table.as_ref().unwrap().notes.join(" ");
        assert!(
            notes.contains("'Causholli, Monika'") && notes.contains("'Monika Causholli'"),
            "{name}: {notes}"
        );
        assert!(!notes.contains("joint record"), "{name}: {notes}");
        assert!(
            notes.contains("records with the same name in another order")
                && notes.contains("no record is picked")
                && notes.contains("rule it so (identity rulings)"),
            "{name}: {notes}"
        );
        assert!(!notes.contains("names no"), "{name}: {notes}");
    }
}

/// A record the owner's identity ruling made of two addresses says so when an
/// answer rests on it.
#[test]
fn an_answer_on_a_ruled_record_names_the_ruling() {
    let vocab = crate::atlas_traversal::test_fixtures::numismatics_policies();
    let mut monika = ent(31, "Causholli, Monika", "person", &[]);
    monika.aliases = vec!["Monika Causholli".into()];
    monika
        .attributes
        .insert("ruled_by".into(), serde_json::json!(["rul-0001"]));
    let entities = vec![
        monika,
        ent(41, "Monika penny", "coin", &[("ruler", "entity-0031")]),
    ];
    let q: TypedQuery = serde_json::from_str(
        r#"{"target_type":"coin","filters":[],"relations":[{"relation":"coin.ruler","other_type":"ruler","other_name":"Monika Causholli","negate":false,"where":null}],"aggregate":"none","aggregate_over":null}"#,
    )
    .expect("query parses");
    let r = execute_matched(
        &q,
        AtlasView {
            entities: &entities,
            events: &[],
            states: &[],
            relations: &[],
            claims: &[],
            questions: &[],
            configurations: &[],
            edges: &[],
            positions: &[],
            oppositions: &[],
            vocab: Some(&vocab),
        },
        NameMatch::Loose,
    )
    .0;
    assert_eq!(names(&r), vec!["Monika penny".to_string()]);
    let notes = r.table.as_ref().unwrap().notes.join(" ");
    assert!(
        notes.contains("'Causholli, Monika' is one ruler by the owner's ruling rul-0001."),
        "{notes}"
    );
}

/// A name in one person's record and in a joint record ("Karl Marx" and
/// "Karl Marx and Friedrich Engels" for "Marx") is read as the person, and
/// the joint record is named beside it: not substituted, not dropped
/// (communist-manifesto-doc, 2026-12-07: "Marx" named neither).
#[test]
fn a_name_in_one_record_and_a_joint_record_is_read_as_the_one() {
    let vocab = crate::atlas_traversal::test_fixtures::numismatics_policies();
    let entities = vec![
        ent(31, "Karl Marx", "person", &[]),
        ent(32, "Karl Marx and Friedrich Engels", "person", &[]),
        ent(33, "Friedrich Engels", "person", &[]),
        ent(41, "Marx penny", "coin", &[("ruler", "entity-0031")]),
        ent(42, "Joint penny", "coin", &[("ruler", "entity-0032")]),
    ];
    let q: TypedQuery = serde_json::from_str(
        r#"{"target_type":"coin","filters":[],"relations":[{"relation":"coin.ruler","other_type":"ruler","other_name":"Marx","negate":false,"where":null}],"aggregate":"none","aggregate_over":null}"#,
    )
    .expect("query parses");
    let view = AtlasView {
        entities: &entities,
        events: &[],
        states: &[],
        relations: &[],
        claims: &[],
        questions: &[],
        configurations: &[],
        edges: &[],
        positions: &[],
        oppositions: &[],
        vocab: Some(&vocab),
    };
    let (r, reach) = execute_matched(&q, view, NameMatch::Loose);
    assert_eq!(names(&r), vec!["Marx penny".to_string()]);
    let notes = r.table.as_ref().unwrap().notes.join(" ");
    assert!(notes.contains("it is read as 'Karl Marx'"), "{notes}");
    assert!(
        notes.contains(
            "'Karl Marx and Friedrich Engels' is a joint record that also carries 'Marx'"
        ),
        "{notes}"
    );
    assert_eq!(
        reach.named[0].joint,
        vec!["Karl Marx and Friedrich Engels".to_string()]
    );
}

/// What the writer could not express travels with the query and leaves the
/// wire as it was when there is none; and the query reads back in plain
/// words made by rules, so a dropped condition is missing from them and an
/// added one is in them (the wessex-hoard-doc dev set, 2026-12-05).
#[test]
fn a_query_carries_what_it_leaves_out_and_reads_back_in_words() {
    let written: TypedQuery = serde_json::from_str(
        r#"{"target_type": "coin", "filters": [{"attribute": "metal", "op": "eq", "value": "gold", "negate": false}],
            "relations": [{"relation": "coin.ruler", "other_type": "ruler", "other_name": null, "negate": false, "where": null},
                          {"relation": "coin.mint", "other_type": "mint", "other_name": "Lundenwic", "negate": true, "where": null}],
            "aggregate": "none", "aggregate_over": null, "not_expressed": ["king of the East Angles"]}"#,
    )
    .unwrap();
    assert_eq!(
        written.not_expressed,
        vec!["king of the East Angles".to_string()]
    );
    assert_eq!(
        written.in_words(),
        "every coin: with metal 'gold'; linked by coin.ruler to any ruler; \
         not linked by coin.mint to the mint named 'Lundenwic'"
    );
    // Without its negations, at every level: the mint it was asked for stays.
    let core = written.without_negations().unwrap();
    assert_eq!(core.relations.len(), 1);
    assert_eq!(core.relations[0].relation, "coin.ruler");
    let nested: TypedQuery = serde_json::from_str(
        r#"{"target_type": "coin", "relations": [{"relation": "coin_fact.subject", "other_type": "coin_fact", "negate": false,
            "where": {"filters": [], "relations": [{"relation": "coin_fact.mint", "other_type": "mint", "other_name": "Lundenwic", "negate": true}]}}],
            "aggregate": "none"}"#,
    )
    .unwrap();
    let core = nested.without_negations().unwrap();
    assert!(core.relations[0]
        .within
        .as_ref()
        .unwrap()
        .relations
        .is_empty());
    assert!(TypedQuery::listing("coin").without_negations().is_none());
    let whole = TypedQuery::listing("coin");
    assert!(!serde_json::to_string(&whole)
        .unwrap()
        .contains("not_expressed"));
    assert_eq!(whole.in_words(), "every coin");
}

/// A statement that does not state an attribute is no unknown: another
/// statement of its kind may state it for the same record, and none says the
/// record matches. So it keeps no empty answer from being an absence (bar 4:
/// a deleted stated fact answers `searched, not found`, and deleting it
/// leaves the value unset); the note names the records no statement states
/// it for. Under a negated condition it could have been a row, and it does
/// keep the answer from being an absence (wessex-hoard-doc, 2026-12-06:
/// coin_facts naming only a coin's mint set "which coins are copper?" aside).
#[test]
fn a_statement_silent_on_an_attribute_sets_aside_only_records_none_states_it_for() {
    let vocab = policies();
    let (entities, relations, mut claims) = atlas();
    let mut silent = attribution(3, "Struck at Lampsacus", "");
    silent.attributes.clear();
    claims.push(silent);
    let query = |negate: bool| -> TypedQuery {
        serde_json::from_str(&format!(
            r#"{{"target_type":"coin","filters":[],"relations":[{{"relation":"attribution.subject","other_type":"attribution",
            "other_name":null,"negate":false,"where":{{"filters":[{{"attribute":"proposed_date","op":"lt","value":-400,"negate":{negate}}}],"relations":[]}}}}]}}"#
        ))
        .unwrap()
    };
    let reach = |q: &TypedQuery, claims: &[Claim]| {
        execute_reached(
            q,
            AtlasView {
                entities: &entities,
                events: &[],
                states: &[],
                relations: &relations,
                claims,
                questions: &[],
                configurations: &[],
                edges: &[],
                positions: &[],
                oppositions: &[],
                vocab: Some(&vocab),
            },
        )
    };
    let unknown_note =
        "1 coin record(s) have no proposed_date stated by any attribution, so whether one would match is not judged.";
    // The Lampsacus stater's date is stated (claims 1, 2); the Sidonian
    // stater has no attribution: it alone is unknown, and nothing blocks.
    let (r, at) = reach(&query(false), &claims);
    assert_eq!(at.set_aside, 0);
    assert!(r.table.unwrap().notes.iter().any(|n| n == unknown_note));
    // Negated, the undated statement could have been a row.
    assert_eq!(reach(&query(true), &claims).1.set_aside, 1);
    let mut sidonian = attribution(4, "A later Sidonian issue", "306/5 B.C.");
    sidonian.subject = Some(AtomId::entity(22));
    claims.push(sidonian);
    let (r, _) = reach(&query(false), &claims);
    assert!(!r
        .table
        .unwrap()
        .notes
        .iter()
        .any(|n| n.contains("have no proposed_date")));
}

/// Filters picked out by type and filter, at every level, the rest kept;
/// none picked is `None`.
#[test]
fn a_query_without_the_filters_picked_keeps_the_rest() {
    let q: TypedQuery = serde_json::from_str(
        r#"{"target_type": "person", "filters": [{"attribute": "name", "op": "contains", "value": "Tononi", "negate": false}],
            "relations": [{"relation": "view.subject", "other_type": "view", "negate": false,
            "where": {"filters": [{"attribute": "stance", "op": "eq", "value": "argues for", "negate": false}],
                      "relations": [{"relation": "view.theory", "other_type": "theory", "other_name": "panpsychism", "negate": false}]}}],
            "aggregate": "none"}"#,
    )
    .unwrap();
    let stance = |t: &str, f: &AttrFilter| t == "view" && f.attribute == "stance";
    let any = q.without_filters(&stance).unwrap();
    let w = any.relations[0].within.as_ref().unwrap();
    assert!(w.filters.is_empty());
    assert_eq!(w.relations.len(), 1);
    assert_eq!(any.filters.len(), 1, "the target's own filter stays");
    assert!(q.without_filters(&|_, _| false).is_none());
    // Two levels down: a theory whose own views take a stance.
    let deep: TypedQuery = serde_json::from_str(
        r#"{"target_type": "person", "relations": [{"relation": "view.subject", "other_type": "view", "negate": false,
            "where": {"filters": [], "relations": [{"relation": "view.theory", "other_type": "theory", "negate": false,
                "where": {"filters": [], "relations": [{"relation": "view.theory", "other_type": "view", "negate": false,
                    "where": {"filters": [{"attribute": "stance", "op": "eq", "value": "rejects", "negate": false}], "relations": []}}]}}]}}],
            "aggregate": "none"}"#,
    )
    .unwrap();
    let any = deep.without_filters(&stance).unwrap();
    let theory = &any.relations[0].within.as_ref().unwrap().relations[0];
    let view = &theory.within.as_ref().unwrap().relations[0];
    assert!(view.within.as_ref().unwrap().filters.is_empty());
}

/// The hoard's shape with metal on `coin_fact`, a statement kind about a
/// coin, and `alloy` on the coin itself; both listed, `exclusive` as given.
fn metal_policies(exclusive: bool) -> OntologyPolicies {
    let listed = |name: &str| AttrDecl {
        exclusive,
        ..attr(
            name,
            AttrFamily::Text {
                values: vec!["gold".into(), "silver".into(), "copper".into()],
            },
        )
    };
    OntologyV1 {
        types: vec![
            OntologyTypeDecl {
                name: "coin".into(),
                kind: TypeKind::Entity,
                attributes: vec![listed("alloy")],
                ..Default::default()
            },
            OntologyTypeDecl {
                name: "coin_fact".into(),
                kind: TypeKind::Claim,
                force: Some(Force::Assertive),
                subject: Some("coin".into()),
                attributes: vec![
                    listed("metal"),
                    attr("mint", AttrFamily::Text { values: vec![] }),
                ],
                ..Default::default()
            },
        ],
        ..Default::default()
    }
    .into_policies()
}

/// A `coin_fact` about coin `coin`, stating `metal` when given, else a mint.
fn coin_fact(idx: usize, coin: usize, metal: Option<&str>) -> Claim {
    let mut c = attribution(idx, &format!("coin_fact {idx}"), "");
    c.claim_kind = Some("coin_fact".into());
    c.subject = Some(AtomId::entity(coin));
    c.attributes = match metal {
        Some(m) => [("metal".to_string(), serde_json::Value::String(m.into()))]
            .into_iter()
            .collect(),
        None => [(
            "mint".to_string(),
            serde_json::Value::String("Hamwic".into()),
        )]
        .into_iter()
        .collect(),
    };
    c
}

/// Coins 21 "Series R", 22 "Series X", 23 "Eoforwic coinage"; coin 21 has a
/// statement naming only its mint beside the one stating its metal.
fn metal_atlas() -> (Vec<Entity>, Vec<Claim>) {
    let entities = vec![
        ent(21, "Series R", "coin", &[("alloy", "silver")]),
        ent(22, "Series X", "coin", &[("alloy", "silver")]),
        ent(23, "Eoforwic coinage", "coin", &[("alloy", "gold")]),
    ];
    let claims = vec![
        coin_fact(1, 21, Some("silver")),
        coin_fact(2, 21, None),
        coin_fact(3, 22, Some("gold")),
        coin_fact(4, 23, Some("silver")),
    ];
    (entities, claims)
}

fn metal_view<'a>(
    vocab: &'a OntologyPolicies,
    entities: &'a [Entity],
    claims: &'a [Claim],
) -> AtlasView<'a> {
    AtlasView {
        entities,
        events: &[],
        states: &[],
        relations: &[],
        claims,
        questions: &[],
        configurations: &[],
        edges: &[],
        positions: &[],
        oppositions: &[],
        vocab: Some(vocab),
    }
}

fn metal_query(
    json: &str,
    vocab: &OntologyPolicies,
    entities: &[Entity],
    claims: &[Claim],
) -> (TypedTable, Reach) {
    let query: TypedQuery = serde_json::from_str(json).expect("query parses");
    let (r, reach) = execute_reached(&query, metal_view(vocab, entities, claims));
    (r.table.expect("the query is answered"), reach)
}

const COPPER_COINS: &str = r#"{"target_type":"coin","filters":[],"relations":[{"relation":"coin_fact.subject",
    "other_type":"coin_fact","negate":false,"where":{"filters":[{"attribute":"metal","op":"eq","value":"copper","negate":false}],"relations":[]}}]}"#;

/// An exclusive metal every coin is stated in: no coin is copper, and
/// nothing is set aside, so the empty answer can stand as an absence (the
/// caller's coverage gives `searched, not found`). The statement naming only
/// a mint sets nothing aside: another states the coin's metal.
#[test]
fn an_exclusive_pick_every_record_states_a_value_for_sets_nothing_aside() {
    let vocab = metal_policies(true);
    let (entities, claims) = metal_atlas();
    let (table, reach) = metal_query(COPPER_COINS, &vocab, &entities, &claims);
    assert!(table.rows.is_empty());
    assert_eq!(reach.set_aside, 0, "{:?}", table.notes);
    assert!(
        !table.notes.iter().any(|n| n.contains("exclusive")),
        "{:?}",
        table.notes
    );
}

/// A coin no statement gives a metal could be copper: it is set aside, and
/// the note names it. Scoped to the coins asked of: asked of Series R only,
/// the unstated coin sets nothing aside.
#[test]
fn an_exclusive_pick_sets_aside_and_names_a_record_with_no_value() {
    let vocab = metal_policies(true);
    let (entities, mut claims) = metal_atlas();
    claims.retain(|c| c.id != AtomId::claim(4));
    let (table, reach) = metal_query(COPPER_COINS, &vocab, &entities, &claims);
    assert!(table.rows.is_empty());
    assert_eq!(reach.set_aside, 1);
    let note = table
        .notes
        .iter()
        .find(|n| n.contains("is exclusive"))
        .expect("a note on the unstated coin");
    assert!(
        note.starts_with("1 coin record(s) have no metal stated by any coin_fact that reads")
            && note.ends_with(&format!(
                "'Eoforwic coinage' ({}).",
                AtomId::entity(23).as_str()
            )),
        "{note}"
    );
    let named = r#"{"target_type":"coin","filters":[{"attribute":"name","op":"eq","value":"Series R","negate":false}],
        "relations":[{"relation":"coin_fact.subject","other_type":"coin_fact","negate":false,
        "where":{"filters":[{"attribute":"metal","op":"eq","value":"copper","negate":false}],"relations":[]}}]}"#;
    let (table, reach) = metal_query(named, &vocab, &entities, &claims);
    assert!(table.rows.is_empty());
    assert_eq!(reach.set_aside, 0, "{:?}", table.notes);
}

/// Not declared exclusive, a pick sets nothing aside here (today's rule:
/// the caller treats the pick as one that may empty the answer), and a coin
/// with no metal is only counted in the note.
#[test]
fn a_pick_on_a_list_not_declared_exclusive_keeps_todays_rule() {
    let vocab = metal_policies(false);
    let (entities, mut claims) = metal_atlas();
    claims.retain(|c| c.id != AtomId::claim(4));
    let (table, reach) = metal_query(COPPER_COINS, &vocab, &entities, &claims);
    assert_eq!(reach.set_aside, 0);
    assert!(table.notes.iter().any(|n| n
        == "1 coin record(s) have no metal stated by any coin_fact, so whether one would match is not judged."));
    assert!(!table.notes.iter().any(|n| n.contains("exclusive")));
}

/// A record its own attribute gives no value of: set aside and named when
/// the attribute is exclusive; not counted when it is not (bar 4: a deleted
/// stated fact answers `searched, not found`).
#[test]
fn an_exclusive_attribute_of_the_record_itself_with_no_value_is_set_aside() {
    let query = r#"{"target_type":"coin","filters":[{"attribute":"alloy","op":"eq","value":"copper","negate":false}],"relations":[]}"#;
    let (mut entities, claims) = metal_atlas();
    entities[2].attributes.clear();
    let vocab = metal_policies(true);
    let (table, reach) = metal_query(query, &vocab, &entities, &claims);
    assert_eq!(reach.set_aside, 1);
    assert!(
        table
            .notes
            .iter()
            .any(|n| n.contains("is exclusive") && n.contains("'Eoforwic coinage'")),
        "{:?}",
        table.notes
    );
    let vocab = metal_policies(false);
    let (_, reach) = metal_query(query, &vocab, &entities, &claims);
    assert_eq!(reach.set_aside, 0);
}

/// Two metals stated for one coin, with the metal exclusive: a conflict in
/// the source, in the answer's notes with each value and the statements
/// stating it, and in `exclusive_conflicts`. Both readings stand: the coin is
/// a copper coin's row, and nothing is chosen. Not declared exclusive, two
/// values are no conflict.
#[test]
fn two_values_of_an_exclusive_attribute_are_a_conflict_reported_never_settled() {
    let vocab = metal_policies(true);
    let (entities, mut claims) = metal_atlas();
    claims.push(coin_fact(5, 22, Some("Copper")));
    let (table, _) = metal_query(COPPER_COINS, &vocab, &entities, &claims);
    assert_eq!(table.rows.len(), 1);
    assert_eq!(table.rows[0].name, "Series X");
    let x = AtomId::entity(22);
    let note = format!(
        "'Series X' ({}) has metal stated as 'copper' ({}) and 'gold' ({}): `metal` is declared \
         exclusive on coin_fact, so the source disagrees with itself; both are kept and none is chosen.",
        x.as_str(),
        AtomId::claim(5).as_str(),
        AtomId::claim(3).as_str()
    );
    assert!(table.notes.contains(&note), "{:?}", table.notes);
    let found = exclusive_conflicts(metal_view(&vocab, &entities, &claims));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].record, x.as_str());
    assert_eq!(found[0].attribute, "metal");
    assert_eq!(found[0].values.len(), 2);
    let free = metal_policies(false);
    assert!(exclusive_conflicts(metal_view(&free, &entities, &claims)).is_empty());
}

/// The install-proof read of the Beonna penny (wessex-hoard-doc,
/// 2026-12-06): one sentence, three `coin_fact`s about the one coin, pinned
/// to the same words, holding the metal, the ruler and the mint apart.
/// `spans` gives each statement's pinned (start, end).
fn split_penny(spans: [(u64, u64); 3]) -> (OntologyPolicies, Vec<Entity>, Vec<Claim>) {
    let vocab = OntologyV1 {
        types: vec![
            OntologyTypeDecl {
                name: "coin".into(),
                kind: TypeKind::Entity,
                ..Default::default()
            },
            OntologyTypeDecl {
                name: "mint".into(),
                kind: TypeKind::Entity,
                ..Default::default()
            },
            OntologyTypeDecl {
                name: "ruler".into(),
                kind: TypeKind::Entity,
                ..Default::default()
            },
            OntologyTypeDecl {
                name: "coin_fact".into(),
                kind: TypeKind::Claim,
                force: Some(Force::Assertive),
                subject: Some("coin".into()),
                attributes: vec![
                    attr("metal", AttrFamily::Text { values: vec![] }),
                    attr("ruler", AttrFamily::Ref { of: "ruler".into() }),
                    attr("mint", AttrFamily::Ref { of: "mint".into() }),
                ],
                ..Default::default()
            },
        ],
        ..Default::default()
    }
    .into_policies();
    let entities = vec![
        ent(21, "Beonna silver penny of Efe", "coin", &[]),
        ent(31, "Gipeswic", "mint", &[]),
        ent(41, "Beonna", "ruler", &[]),
    ];
    let fields = [
        ("metal", "silver".to_string()),
        ("ruler", AtomId::entity(41).as_str().to_string()),
        ("mint", AtomId::entity(31).as_str().to_string()),
    ];
    let claims = fields
        .into_iter()
        .zip(spans)
        .enumerate()
        .map(|(i, ((k, v), (start, end)))| {
            let mut c = coin_fact(16 + i, 21, None);
            c.attributes = [
                (k.to_string(), serde_json::Value::String(v)),
                (
                    "__document_read_pin".to_string(),
                    serde_json::json!({"document": "file:///hoard.md", "ordinal": 2,
                        "text_sha256": "3e9f", "start": start, "end": end}),
                ),
            ]
            .into_iter()
            .collect();
            c
        })
        .collect();
    (vocab, entities, claims)
}

const BEONNA_MINTS: &str = r#"{"target_type":"mint","filters":[],"relations":[{"relation":"coin_fact.mint",
    "other_type":"coin_fact","other_name":null,"negate":false,"where":{"filters":[],"relations":[
    {"relation":"coin_fact.ruler","other_type":"ruler","other_name":"Beonna","negate":false}]}}],
    "aggregate":"none","aggregate_over":null,"not_expressed":[]}"#;

fn beonna_mints(
    vocab: &OntologyPolicies,
    entities: &[Entity],
    claims: &[Claim],
    joining: Joining,
) -> Vec<String> {
    let query: TypedQuery = serde_json::from_str(BEONNA_MINTS).unwrap();
    let (r, _) = execute_joined(
        &query,
        metal_view(vocab, entities, claims),
        NameMatch::default(),
        joining,
    );
    r.table.unwrap().rows.into_iter().map(|r| r.name).collect()
}

/// Statements of one kind about one record pinned to the same words are one
/// statement of the source: a condition on one statement reads their fields
/// joined, so "which mints struck coins for Beonna?" finds Gipeswic, the row
/// citing the statement holding the mint and the one holding the ruler. Each
/// alone finds nothing (the failure: `searched, not found`).
#[test]
fn statements_split_from_one_sentence_are_read_as_one() {
    let (vocab, entities, claims) = split_penny([(0, 98), (0, 98), (0, 98)]);
    assert_eq!(
        beonna_mints(&vocab, &entities, &claims, Joining::Pinned),
        ["Gipeswic"]
    );
    assert!(beonna_mints(&vocab, &entities, &claims, Joining::None).is_empty());
    // The default reading is the pinned one.
    let query: TypedQuery = serde_json::from_str(BEONNA_MINTS).unwrap();
    let (r, _) = execute_reached(&query, metal_view(&vocab, &entities, &claims));
    let rows = r.table.unwrap().rows;
    assert_eq!(rows.len(), 1);
    for id in [AtomId::claim(17), AtomId::claim(18)] {
        assert!(
            rows[0].via.iter().any(|v| v == id.as_str()),
            "{:?}",
            rows[0].via
        );
    }
    // Overlapping spans chain into one statement too.
    let (vocab, entities, claims) = split_penny([(0, 40), (30, 70), (60, 98)]);
    assert_eq!(
        beonna_mints(&vocab, &entities, &claims, Joining::Pinned),
        ["Gipeswic"]
    );
}

/// Pinned to different words, the ruler and the mint are two statements: the
/// pinned reading does not join them; the looser one, every statement of the
/// kind about the record, does, and is what an answer is tested against
/// before it is called an absence.
#[test]
fn statements_pinned_apart_join_only_in_the_looser_reading() {
    let (vocab, entities, claims) = split_penny([(0, 20), (30, 50), (60, 98)]);
    assert!(beonna_mints(&vocab, &entities, &claims, Joining::Pinned).is_empty());
    assert_eq!(
        beonna_mints(&vocab, &entities, &claims, Joining::Subject),
        ["Gipeswic"]
    );
}

/// `<kind>.said_by` reaches the record a statement's voice is attributed to
/// (its `attributed_to`), both ways, when the policy declares the one type a
/// voice is (`voices.attributed_to`); undeclared, it is refused as no ref.
/// A floor remark about a bill is said by a member its quote never names
/// (congress-trades-mini, 2026-12-08: "What has Nancy Pelosi said about
/// Medicaid?" had no relation to ask through).
#[test]
fn a_claim_reaches_who_says_it_and_back() {
    let mut vocab = policies();
    vocab.shape.types.push(OntologyTypeDecl {
        name: "numismatist".into(),
        kind: TypeKind::Entity,
        ..Default::default()
    });
    let (mut entities, relations, mut claims) = atlas();
    entities.push(ent(31, "Martin Price", "numismatist", &[]));
    entities.push(ent(32, "Edward Newell", "numismatist", &[]));
    claims[0].attributed_to = Some(AtomId::entity(31));
    claims[1].attributed_to = Some(AtomId::entity(32));
    let ask = |vocab: &OntologyPolicies, json: &str| {
        let query: TypedQuery = serde_json::from_str(json).expect("query parses");
        execute(
            &query,
            AtlasView {
                entities: &entities,
                events: &[],
                states: &[],
                relations: &relations,
                claims: &claims,
                questions: &[],
                configurations: &[],
                edges: &[],
                positions: &[],
                oppositions: &[],
                vocab: Some(vocab),
            },
        )
    };
    let by_price = r#"{"target_type":"attribution","filters":[],"relations":[{"relation":"attribution.said_by","other_type":"numismatist","other_name":"Martin Price","negate":false,"where":null}]}"#;
    assert!(
        !ask(&vocab, by_price).hit,
        "no voice type declared: refused"
    );

    vocab.assertion.voices.attributed_to = vec!["numismatist".into()];
    let r = ask(&vocab, by_price);
    assert_eq!(names(&r), ["Struck at Lampsacus under Philip III"]);
    let who = r#"{"target_type":"numismatist","filters":[],"relations":[{"relation":"attribution.said_by","other_type":"attribution","other_name":null,"negate":false,"where":null}]}"#;
    assert_eq!(names(&ask(&vocab, who)), ["Edward Newell", "Martin Price"]);
}

/// argmax over a claim type ranks records by the claims about them (their
/// `subject`) or said by them (`said_by`), each claim counted once
/// (congress-trades-119, 2026-12-08: "Which member made the most trades?"
/// was refused as no join).
#[test]
fn argmax_ranks_records_by_the_claims_about_them() {
    let (entities, relations, mut claims) = atlas();
    let mut other = attribution(3, "Struck at Sardes", "c. 330 B.C.");
    other.subject = Some(AtomId::entity(22));
    claims.push(other);
    let mut vocab = policies();
    let ask = |vocab: &OntologyPolicies| {
        let query: TypedQuery = serde_json::from_str(
            r#"{"target_type":"coin","filters":[],"relations":[],"aggregate":"argmax","aggregate_over":"attribution"}"#,
        )
        .unwrap();
        execute(
            &query,
            AtlasView {
                entities: &entities,
                events: &[],
                states: &[],
                relations: &relations,
                claims: &claims,
                questions: &[],
                configurations: &[],
                edges: &[],
                positions: &[],
                oppositions: &[],
                vocab: Some(vocab),
            },
        )
    };
    let r = ask(&vocab);
    assert!(r.hit, "{}", r.headline);
    assert_eq!(names(&r), ["Lampsacus stater"]);
    vocab.assertion.voices.attributed_to = vec!["coin".into()];
    let r = ask(&vocab);
    assert_eq!(
        names(&r),
        ["Lampsacus stater"],
        "said_by and subject count a claim once"
    );
}

/// A date or amount is asked for only by words that give one: "when" asks
/// for the date to be shown (congress-trades-mini, 2026-12-08).
#[test]
fn a_value_cited_by_words_with_no_number_is_unasked() {
    let q = |value: &str, by: &str| {
        serde_json::from_str::<TypedQuery>(&format!(
            r#"{{"target_type":"hoard","filters":[{{"attribute":"buried","op":"lt","value":"{value}","negate":false,"asked_by":"{by}"}}],"relations":[]}}"#
        ))
        .unwrap()
    };
    let why = q("-310", "when")
        .unasked_value("Which hoards were buried, and when?", &[])
        .expect("refused");
    assert!(why.contains("holds no date, year or amount"), "{why}");
    assert!(q("-310", "before 310 B.C.")
        .unasked_value("Which hoards were buried before 310 B.C.?", &[])
        .is_none());
    assert!(q("1000000", "more than one million")
        .unasked_value("Which hoards held more than one million coins?", &[])
        .is_none());
}

/// `same_as_target` binds a far end to the record being asked about: a hoard
/// holding a coin whose mint *that same hoard* holds coins of. Without it,
/// any hoard holding that mint would do. Why: "Which members spoke on the
/// floor about a company they traded?" needs the member who spoke and the
/// member who traded to be one (congress-trades-119, 2026-12-08).
#[test]
fn a_far_end_can_be_the_record_asked_about() {
    let (mut entities, relations, claims) = atlas();
    // Sinan Pascha holds a Sardes coin but holds no coins of Sardes by the
    // relation; Demanhur and Asia Minor 1964 do.
    entities.push(ent(
        23,
        "Sardes tetradrachm",
        "coin",
        &[("mint", "entity-0012"), ("hoard", "entity-0004")],
    ));
    let vocab = policies();
    let ask = |same: bool| {
        let q = format!(
            r#"{{"target_type":"hoard","filters":[],"relations":[{{"relation":"coin.hoard","other_type":"coin","where":{{"filters":[],"relations":[{{"relation":"coin.mint","other_type":"mint","where":{{"filters":[],"relations":[{{"relation":"holds_coins_of","other_type":"hoard","same_as_target":{same}}}]}}}}]}}}}]}}"#
        );
        let query: TypedQuery = serde_json::from_str(&q).expect("query parses");
        execute(
            &query,
            AtlasView {
                entities: &entities,
                events: &[],
                states: &[],
                relations: &relations,
                claims: &claims,
                questions: &[],
                configurations: &[],
                edges: &[],
                positions: &[],
                oppositions: &[],
                vocab: Some(&vocab),
            },
        )
    };
    assert_eq!(names(&ask(false)), ["Demanhur hoard", "Sinan Pascha hoard"]);
    let r = ask(true);
    assert_eq!(names(&r), ["Demanhur hoard"], "{}", r.headline);
    let bad = r#"{"target_type":"hoard","filters":[],"relations":[{"relation":"holds_coins_of","other_type":"mint","where":{"filters":[],"relations":[{"relation":"holds_coins_of","other_type":"hoard","other_name":"Kuft hoard","same_as_target":true}]}}]}"#;
    let r = run(bad);
    assert!(
        !r.hit && r.headline.contains("names no other record"),
        "{}",
        r.headline
    );
}
