// SPDX-License-Identifier: AGPL-3.0-or-later
//! The copy fold over located claims: a statement read in a stored message and
//! again in a later message's embedded copy of it is one claim.

use serde_json::json;

use super::*;
use crate::enrichment::atlas::edges::{EdgeId, EdgeProvenance, EdgeType};
use crate::index::EnrichmentChunkRow;

const SAID: &str = "I will send the plan on Friday.";

/// One section per document: `(section, document key, date, embedded_in)`.
fn documents(docs: &[(&str, &str, &str, Option<&str>)]) -> SectionDocuments {
    let rows: Vec<EnrichmentChunkRow> = docs
        .iter()
        .enumerate()
        .map(|(i, (_, key, date, embedded))| {
            let mut meta = json!({ "date": date });
            if let Some(c) = embedded {
                meta["embedded_in"] = json!(c);
            }
            EnrichmentChunkRow {
                id: i as u64 + 1,
                content: format!("{SAID} Thanks."),
                title: None,
                url: None,
                metadata_raw: Some(meta.to_string()),
                source_doc_id: Some(key.to_string()),
            }
        })
        .collect();
    let ids: Vec<u64> = (1..=docs.len() as u64).collect();
    let sections: Vec<(&str, &[u64])> = docs
        .iter()
        .zip(&ids)
        .map(|((s, ..), id)| (*s, std::slice::from_ref(id)))
        .collect();
    SectionDocuments::from_chunk_rows(sections, &rows)
}

fn claim(id: &str, section: &str, doc: &str, kind: &str, speaker: Option<&str>) -> Claim {
    let mut c: Claim = serde_json::from_value(json!({
        "id": id, "content": SAID, "discourse_act": "assert", "epistemic_status": "confident",
        "scope": "universal",
        "evidence": [{"chunk_id": section, "passage_preview": SAID, "source_doc_id": doc}],
        "anchor": SAID, "quotable_excerpt": SAID, "claim_kind": kind, "enrichment_depth": "extracted",
    }))
    .unwrap();
    c.attributed_to = speaker.map(AtomId::from_raw);
    c
}

fn edge(n: u64, from: &str, to: &str) -> Edge {
    Edge {
        id: EdgeId::from_raw(format!("edge-{n:05}")),
        edge_type: EdgeType::Involves,
        source: AtomId::from_raw(from),
        target: AtomId::from_raw(to),
        evidence: vec![],
        trigger_event: None,
        sub_question: None,
        confidence: 1.0,
        provenance: EdgeProvenance::Derived,
    }
}

const MON: &str = "Mon, 1 Oct 2001 09:30:00 -0500";

/// The stored message's claim stays, with the copy's document in
/// `also_read_in`; the copy's claim and every edge on it go, none dangling.
#[test]
fn a_statement_read_again_in_an_embedded_copy_folds_into_the_original() {
    let docs = documents(&[
        ("sec_1", "m1", MON, None),
        ("sec_2", "e1", "Mon, 1 Oct 2001 09:30:41 -0500", Some("m9")),
    ]);
    let mut claims = vec![
        claim(
            "claim-0001",
            "sec_1",
            "m1",
            "commitment",
            Some("entity-0001"),
        ),
        claim(
            "claim-0002",
            "sec_2",
            "e1",
            "commitment",
            Some("entity-0001"),
        ),
    ];
    let mut edges = vec![
        edge(1, "claim-0001", "entity-0001"),
        edge(2, "claim-0002", "entity-0001"),
        edge(3, "entity-0002", "claim-0002"),
    ];
    let report = fold_embedded_copies(&mut claims, &mut edges, &docs);
    assert_eq!((report.folded, report.edges_removed), (1, 2));
    assert_eq!(
        report.replaced,
        BTreeMap::from([(
            AtomId::from_raw("claim-0002"),
            AtomId::from_raw("claim-0001")
        )])
    );
    assert_eq!(claims.len(), 1);
    assert_eq!(claims[0].id.as_str(), "claim-0001");
    assert_eq!(claims[0].attributes[ALSO_READ_IN_ATTRIBUTE], json!(["e1"]));
    let ids: BTreeSet<&str> = claims.iter().map(|c| c.id.as_str()).collect();
    assert!(edges
        .iter()
        .all(|e| !e.source.as_str().starts_with("claim-") || ids.contains(e.source.as_str())));
    assert!(edges
        .iter()
        .all(|e| !e.target.as_str().starts_with("claim-") || ids.contains(e.target.as_str())));
}

/// Two stored messages saying the same thing are two acts, on one date or two.
#[test]
fn two_stored_messages_saying_the_same_are_two_claims() {
    for second in [MON, "Tue, 2 Oct 2001 10:00:00 -0500"] {
        let docs = documents(&[("sec_1", "m1", MON, None), ("sec_2", "m2", second, None)]);
        let mut claims = vec![
            claim("claim-0001", "sec_1", "m1", "delivery", Some("entity-0001")),
            claim("claim-0002", "sec_2", "m2", "delivery", Some("entity-0001")),
        ];
        let mut edges = vec![];
        let report = fold_embedded_copies(&mut claims, &mut edges, &docs);
        assert_eq!(report.folded, 0, "{second}");
        assert_eq!(claims.len(), 2);
    }
}

/// A copy dated otherwise, said by another, of another kind, or undated, is
/// not the same message's statement.
#[test]
fn a_copy_of_another_date_speaker_or_kind_is_not_folded() {
    let cases: [(&str, &str, Option<&str>); 4] = [
        (
            "Mon, 1 Oct 2001 10:31:00 -0500",
            "commitment",
            Some("entity-0001"),
        ),
        (MON, "commitment", Some("entity-0002")),
        (MON, "delivery", Some("entity-0001")),
        ("", "commitment", Some("entity-0001")),
    ];
    for (date, kind, speaker) in cases {
        let docs = documents(&[
            ("sec_1", "m1", MON, None),
            ("sec_2", "e1", date, Some("m9")),
        ]);
        let mut claims = vec![
            claim(
                "claim-0001",
                "sec_1",
                "m1",
                "commitment",
                Some("entity-0001"),
            ),
            claim("claim-0002", "sec_2", "e1", kind, speaker),
        ];
        let mut edges = vec![];
        let report = fold_embedded_copies(&mut claims, &mut edges, &docs);
        assert_eq!(report.folded, 0, "{date} {kind} {speaker:?}");
        assert_eq!(claims.len(), 2);
    }
}
