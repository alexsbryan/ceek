// SPDX-License-Identifier: AGPL-3.0-or-later
//! A meeting's bundle, from a council's atlas: ballots read by rule and by the
//! model, attendance from a register table asked of the read, and a tension.

use serde_json::{json, Value};

use super::*;

fn entity(id: &str, name: &str, ty: &str, attrs: Value) -> Value {
    json!({ "atom_type": "Entity", "data": {
        "id": id, "canonical_name": name, "entity_type": ty,
        "first_appearance": { "chunk_id": "s1" }, "description": "", "salience": 0.0,
        "enrichment_depth": "structural", "attributes": attrs,
    }})
}

fn claim(id: &str, kind: &str, subject: &str, quote: &str, attrs: Value) -> Value {
    json!({ "atom_type": "Claim", "data": {
        "id": id, "content": quote, "discourse_act": "assert", "epistemic_status": "attributed",
        "scope": "universal", "subject": subject, "claim_kind": kind,
        "quotable_excerpt": quote, "enrichment_depth": "extracted",
        "evidence": [{ "chunk_id": "s1", "passage_preview": quote, "source_doc_id": "minutes-1" }],
        "attributes": attrs,
    }})
}

fn atlas() -> (Vec<AtomEnvelope>, Vec<Edge>, OntologyPolicies) {
    let policies: OntologyPolicies = serde_json::from_value::<
        understanding_vocab::ontology::decl::OntologyV1,
    >(json!({ "types": [
        { "name": "meeting", "kind": "entity", "identity": ["meeting_id"],
          "attributes": [{ "name": "meeting_id", "type": "text" }] },
        { "name": "ballot", "kind": "claim", "force": "assertive", "subject": "meeting",
          "attributes": [{ "name": "member", "type": "ref", "of": "member" },
                         { "name": "cast", "type": "text" }] },
        { "name": "minute", "kind": "claim", "force": "assertive", "subject": "meeting" },
        { "name": "objection", "kind": "claim", "force": "assertive", "subject": "meeting" },
    ]}))
    .unwrap()
    .into_policies();
    let atoms: Vec<AtomEnvelope> = serde_json::from_value(json!([
        entity("entity-m1", "January meeting", "meeting", json!({ "meeting_id": "2026-01" })),
        entity("entity-m2", "February meeting", "meeting", json!({ "meeting_id": "2026-02" })),
        entity("entity-ann", "Ann", "member", json!({})),
        entity("entity-bob", "Bob", "member", json!({})),
        entity("entity-cy", "Cy", "member", json!({})),
        claim("claim-1", "ballot", "entity-m1", "Ayes: Ann, Bob.",
              json!({ "member": "entity-ann", "cast": "aye", "__read_by_rule": "ayes",
                      "document_thread": "council-2026" })),
        claim("claim-2", "ballot", "entity-m1", "Bob voted against the motion.",
              json!({ "member": "entity-bob", "cast": "nay", "__document_read_said_by": "the clerk" })),
        claim("claim-3", "minute", "entity-m1", "The motion carried.", json!({})),
        claim("claim-4", "minute", "entity-m2", "The motion failed.", json!({})),
        claim("claim-5", "ballot", "entity-m2", "Ayes: Cy.", json!({ "member": "entity-cy", "cast": "aye" })),
        { "atom_type": "Relation", "data": {
            "id": "relation-0001", "label": "Ann attended", "participants": ["entity-ann", "entity-m1"],
            "relation_type": "attended", "section_range": { "start": "table:register.csv", "end": "table:register.csv" },
            "enrichment_depth": "structural",
            "attributes": { "cast": "aye",
                "__table_source": { "file": "register.csv", "sha256": "ab", "rows": [1] },
                "__attestation": { "status": "stated", "by": ["claim-1"], "agree": { "cast": ["claim-1"] },
                                   "differ": {}, "searched": { "documents": 1, "read": 1 } } } } },
        { "atom_type": "Relation", "data": {
            "id": "relation-0002", "label": "Bob attended", "participants": ["entity-bob", "entity-m1"],
            "relation_type": "attended", "section_range": { "start": "t", "end": "t" },
            "enrichment_depth": "structural",
            "attributes": { "cast": "aye",
                "__table_source": { "file": "register.csv", "sha256": "ab", "rows": [2] },
                "__attestation": { "status": "stated", "by": ["claim-2"], "agree": {},
                                   "differ": { "cast": [{ "claim": "claim-2", "value": "nay" }] },
                                   "searched": { "documents": 1, "read": 1 } } } } },
        { "atom_type": "Relation", "data": {
            "id": "relation-0003", "label": "Cy attended", "participants": ["entity-cy", "entity-m1"],
            "relation_type": "attended", "section_range": { "start": "t", "end": "t" },
            "enrichment_depth": "structural",
            "attributes": { "cast": "aye",
                "__table_source": { "file": "register.csv", "sha256": "ab", "rows": [3] },
                "__attestation": { "status": "not stated", "by": [], "agree": {}, "differ": {},
                                   "searched": { "documents": 1, "read": 1 } } } } },
    ]))
    .unwrap();
    let edges: Vec<Edge> = serde_json::from_value(json!([
        { "id": "edge-1", "edge_type": "Tension", "source": "claim-3", "target": "claim-4",
          "confidence": 0.9, "provenance": "llm_pairwise", "sub_question": "Did the motion carry?" },
        { "id": "edge-2", "edge_type": "Involves", "source": "claim-1", "target": "entity-ann",
          "confidence": 1.0, "provenance": "derived" },
    ]))
    .unwrap();
    (atoms, edges, policies)
}

/// The record is named by name, alias or identity value; several are refused.
#[test]
fn a_record_is_found_by_name_or_identity_value_and_never_guessed() {
    let (atoms, _, p) = atlas();
    assert_eq!(
        find_subject(&atoms, Some(&p), "2026-01")
            .unwrap()
            .id
            .as_str(),
        "entity-m1"
    );
    assert_eq!(
        find_subject(&atoms, Some(&p), "january  MEETING")
            .unwrap()
            .id
            .as_str(),
        "entity-m1"
    );
    assert!(find_subject(&atoms, Some(&p), "nobody").is_err());
    // No exact name: the one record whose name holds every word asked.
    assert_eq!(
        find_subject(&atoms, Some(&p), "January")
            .unwrap()
            .id
            .as_str(),
        "entity-m1"
    );
    assert_eq!(
        find_subject(&atoms, Some(&p), "the January, meeting.")
            .map(|e| e.id.as_str())
            .ok(),
        None,
        "every word asked must be in the name: `the` is not"
    );
    assert_eq!(
        find_subject(&atoms, Some(&p), "january, Meeting.")
            .unwrap()
            .id
            .as_str(),
        "entity-m1",
        "punctuation is no part of a word"
    );
    let several = find_subject(&atoms, Some(&p), "meeting").unwrap_err();
    assert!(
        several.contains("entity-m1") && several.contains("entity-m2"),
        "{several}"
    );
}

/// Every claim about the meeting, by declared kind, with quote, document,
/// voice and reader; a reference shown by name; the kind no claim states
/// named; each register row with what the read says of it; the tension, its
/// other end an item about another meeting.
#[test]
fn a_bundle_holds_the_record_s_claims_coverage_absences_and_tensions() {
    let (atoms, edges, p) = atlas();
    let b = bundle(&atoms, &edges, Some(&p), "entity-m1").unwrap();
    let kinds: Vec<Option<&str>> = b.items.iter().map(|i| i.kind.as_deref()).collect();
    assert_eq!(
        kinds,
        [
            Some("ballot"),
            Some("ballot"),
            Some("minute"),
            Some("minute")
        ],
        "declared order; the fourth is the tension's other end, and February's ballot \
         (claim-5) is no item"
    );
    assert_eq!(b.items[0].read_by, "rule:ayes");
    assert_eq!(b.items[0].fields["member"]["name"], json!("Ann"));
    assert!(
        !b.items[0].fields.contains_key("document_thread"),
        "a stamp from the document's metadata is no field of the ballot"
    );
    assert_eq!(b.items[0].document.as_deref(), Some("minutes-1"));
    assert_eq!(
        b.items[0].evidence[0].source_doc_id.as_deref(),
        Some("minutes-1")
    );
    assert_eq!(b.items[1].read_by, "model");
    assert_eq!(b.items[1].voice.as_deref(), Some("[the clerk]"));
    assert_eq!(b.items[3].about.as_deref(), Some("February meeting"));
    assert_eq!(b.absent, ["objection"]);
    let status: Vec<(&str, &str)> = b
        .coverage
        .iter()
        .map(|c| (c.other.as_str(), c.status.as_str()))
        .collect();
    assert_eq!(
        status,
        [
            ("Ann", "stated"),
            ("Bob", "stated"),
            ("Cy", "searched, not found")
        ]
    );
    assert_eq!(b.coverage[0].by, [1]);
    assert_eq!(b.coverage[0].from_id.as_deref(), Some("entity-ann"));
    assert_eq!(b.coverage[0].to_id.as_deref(), Some("entity-m1"));
    assert_eq!(
        b.coverage[1].differ,
        [(2, "cast".to_string(), "nay".to_string())]
    );
    assert_eq!(b.tensions.len(), 1);
    assert_eq!((b.tensions[0].a, b.tensions[0].b), (3, 4));
    let text = b.render();
    for needle in [
        "[E1] Ayes: Ann, Bob. {member=Ann, cast=aye}",
        "No statement read of kind: objection",
        "attended: 2 stated",
        "attended Cy (cast=aye): searched, not found (1 document(s) name it, 1 read)",
        "[E2] gives cast=nay",
        "[E3] <-> [E4]: Did the motion carry?",
    ] {
        assert!(text.contains(needle), "{needle:?} not in:\n{text}");
    }
}

/// A relation read as denied must not lose that qualification when the
/// answer is assembled; its label alone is not its truth value.
#[test]
fn a_read_relation_keeps_its_qualifying_attributes_in_the_answer_view() {
    let (mut atoms, edges, p) = atlas();
    atoms.push(
        serde_json::from_value(json!({ "atom_type": "Relation", "data": {
            "id": "relation-read", "label": "Bob supports the motion",
            "participants": ["entity-bob", "entity-m1"], "relation_type": "supports",
            "section_range": { "start": "s1", "end": "s1" },
            "enrichment_depth": "extracted", "attributes": { "stance": "denied" }
        }}))
        .unwrap(),
    );
    let b = bundle(&atoms, &edges, Some(&p), "entity-m1").unwrap();
    assert_eq!(b.relations[0].attributes["stance"], "denied");
    assert!(b.render().contains("stance=\"denied\""));
    assert_eq!(b.coverage[0].other_records[0].id, "entity-ann");
}

/// A person's bundle includes a ballot naming that person, even when the
/// statement's primary subject is the meeting. Graph direction is not a
/// reason to make the evidence disappear from the other endpoint's view.
#[test]
fn a_record_view_includes_statements_whose_declared_reference_names_it() {
    let (mut atoms, edges, p) = atlas();
    atoms.retain(|a| !matches!(a, AtomEnvelope::Relation(_)));
    let b = bundle(&atoms, &edges, Some(&p), "entity-ann").unwrap();
    assert_eq!(b.items.len(), 1);
    assert_eq!(b.items[0].claim, "claim-1");
    assert_eq!(b.items[0].about.as_deref(), Some("January meeting"));
}

/// A member's ballots in several meetings are indexed by value, each meeting
/// named once with every ballot that gives it; a statement about the record
/// itself is not in the index.
#[test]
fn a_record_s_referenced_items_are_indexed_by_kind_and_value() {
    let (mut atoms, edges, p) = atlas();
    atoms.retain(|a| !matches!(a, AtomEnvelope::Relation(_)));
    let more: Vec<AtomEnvelope> = serde_json::from_value(json!([
        claim(
            "claim-6",
            "ballot",
            "entity-m2",
            "Ann voted aye.",
            json!({ "member": "entity-ann", "cast": "aye" })
        ),
        claim(
            "claim-7",
            "ballot",
            "entity-m2",
            "Ayes: Ann.",
            json!({ "member": "entity-ann", "cast": "aye" })
        ),
        claim(
            "claim-8",
            "ballot",
            "entity-m1",
            "Ann abstained.",
            json!({ "member": "entity-ann", "cast": "abstain" })
        ),
    ]))
    .unwrap();
    atoms.extend(more);
    let b = bundle(&atoms, &edges, Some(&p), "entity-ann").unwrap();
    let text = b.render();
    let n = |c: &str| b.items.iter().find(|i| i.claim == c).unwrap().n;
    assert!(
        text.contains(&format!(
            "  ballot cast=aye: 2 records: January meeting [E{}]; February meeting [E{}][E{}]\n",
            n("claim-1"),
            n("claim-6"),
            n("claim-7")
        )),
        "{text}"
    );
    assert!(
        text.contains(&format!(
            "  ballot cast=abstain: 1 record: January meeting [E{}]\n",
            n("claim-8")
        )),
        "{text}"
    );
    // the meeting's own view: its ballots are about it, so it has no index
    let m = bundle(&atoms, &edges, Some(&p), "entity-m1").unwrap();
    assert!(!m.render().contains("Index ("), "{}", m.render());
}

/// A quote identical to its item's text is printed once, and the view says
/// the quote is that text and where it was read; a quote that differs is
/// printed as before. The bundle's items keep both, so a citation built from
/// an item's quote is unchanged.
#[test]
fn a_quote_that_is_the_item_s_text_is_printed_once() {
    let (mut atoms, edges, p) = atlas();
    let mut paraphrased = claim(
        "claim-6",
        "minute",
        "entity-m1",
        "Cy was absent.",
        json!({}),
    );
    paraphrased["data"]["content"] = json!("Cy did not attend.");
    atoms.push(serde_json::from_value(paraphrased).unwrap());
    let b = bundle(&atoms, &edges, Some(&p), "entity-m1").unwrap();
    let text = b.render();
    assert_eq!(text.matches("Ayes: Ann, Bob.").count(), 1, "{text}");
    assert!(
        text.contains("[E1] Ayes: Ann, Bob. {member=Ann, cast=aye}\n        (quote: the text above; in minutes-1;"),
        "{text}"
    );
    assert!(
        text.contains("Cy did not attend.\n        \"Cy was absent.\" (in minutes-1;"),
        "a quote that differs from the text is printed: {text}"
    );
    for it in &b.items {
        assert!(
            it.quote.is_some(),
            "the item keeps its quote: {:?}",
            it.content
        );
    }
}

/// A statement naming an end no table row pairs the subject with is shown on
/// the row, as an item: the register seats Cy, and the minutes record a Dee
/// ballot in January that no row holds. The view says the read names Dee,
/// not that the row was searched and the read agreed.
#[test]
fn a_statement_naming_an_end_no_row_holds_is_shown_on_the_row() {
    let (mut atoms, edges, p) = atlas();
    atoms.extend(
        serde_json::from_value::<Vec<AtomEnvelope>>(json!([
            entity("entity-dee", "Dee", "member", json!({})),
            claim(
                "claim-6",
                "ballot",
                "entity-m1",
                "Dee voted aye.",
                json!({ "member": "entity-dee", "cast": "aye" })
            ),
        ]))
        .unwrap(),
    );
    for a in atoms.iter_mut() {
        if let AtomEnvelope::Relation(r) = a {
            if r.id.as_str() == "relation-0003" {
                r.attributes.get_mut("__attestation").unwrap()["also_read"] =
                    json!([{ "claim": "claim-6", "names": "entity-dee" }]);
            }
        }
    }
    let b = bundle(&atoms, &edges, Some(&p), "entity-m1").unwrap();
    let cy = b.coverage.iter().find(|c| c.other == "Cy").unwrap();
    assert_eq!(cy.also_read.len(), 1);
    let (n, name) = &cy.also_read[0];
    assert_eq!(name, "Dee");
    assert_eq!(b.items[*n - 1].quote.as_deref(), Some("Dee voted aye."));
    let text = b.render();
    let needle = format!("[E{n}] names Dee instead, in no table row");
    assert!(text.contains(&needle), "{needle:?} not in:\n{text}");
}

/// A record's absences carry the search RESOLVE counted for it, whether or
/// not a table row names it: "no objection read" says how many documents
/// name the meeting and how many were read.
#[test]
fn an_absence_carries_the_record_s_search() {
    let (mut atoms, edges, p) = atlas();
    for a in atoms.iter_mut() {
        if let AtomEnvelope::Entity(e) = a {
            if e.id.as_str() == "entity-m1" {
                e.attributes.insert(
                    "__read_coverage".into(),
                    json!({ "documents": 3, "read": 2 }),
                );
            }
        }
    }
    let b = bundle(&atoms, &edges, Some(&p), "entity-m1").unwrap();
    assert_eq!(
        b.searched,
        Some(Searched {
            documents: 3,
            read: 2
        })
    );
    assert!(
        !b.subject.attributes.contains_key("__read_coverage"),
        "a reserved attribute is not one of the record's"
    );
    let text = b.render();
    let needle = "No statement read of kind: objection";
    assert!(text.contains(needle), "{needle:?} not in:\n{text}");
    let needle = "Searched: 3 document(s) name this record; a reader judged 2 of them.";
    assert!(text.contains(needle), "{needle:?} not in:\n{text}");
}
