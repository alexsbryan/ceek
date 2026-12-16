// SPDX-License-Identifier: AGPL-3.0-or-later
//! A document carried inline with declared metadata (`tests/fixtures/layer/
//! declared/`, OICP v0.5 §4.1) through the engine's own ingest and the default
//! path. The declared metadata replaces the extractor's for that source and
//! reaches the document's stored record, never its chunk rows: until the build
//! read it from the record (`corpus_io::document_metadata`), the window reader
//! showed no declared field and no `Named here:` candidate beside the
//! document, and RESOLVE dropped every claim about a metadata-sourced type
//! ("document-read subject is missing supported identity field").

use super::*;

const SHAPE: &str = "declared";

/// The document's declared fields are shown beside it and its declared
/// players are named there as candidates, projected as records, and every
/// claim is stamped with the declared id and date.
#[tokio::test]
async fn declared_metadata_is_shown_beside_the_document_and_names_its_particulars() {
    let run = run(&Fixture::ingest(SHAPE).await).await;
    let heads: Vec<Vec<&str>> = run
        .prompts
        .iter()
        .filter(|p| p.phase_id.as_deref() == Some("document_window"))
        .flat_map(|p| shown_documents(&p.user))
        .map(|d| d.head)
        .collect();
    let [head] = heads.as_slice() else {
        panic!("one document is read: {heads:?}");
    };
    assert!(
        head.contains(&"holders: Ann Rowe, Bo Lake"),
        "the declared field is not shown beside the document: {head:?}"
    );
    assert!(
        head.iter().any(|l| l.starts_with("Named here: ")
            && l.contains("player Ann Rowe")
            && l.contains("player Bo Lake")),
        "the declared players are not named beside the document: {head:?}"
    );

    let atoms = run.atoms();
    let mut players: Vec<&str> = atoms
        .iter()
        .filter(|a| a["atom_type"] == "Entity" && a["data"]["entity_type"] == "player")
        .filter_map(|a| a["data"]["canonical_name"].as_str())
        .collect();
    players.sort_unstable();
    assert_eq!(
        players,
        ["Ann Rowe", "Bo Lake"],
        "each declared player is a record"
    );

    let claims: Vec<&Value> = atoms
        .iter()
        .filter(|a| a["atom_type"] == "Claim")
        .map(|a| &a["data"]["attributes"])
        .collect();
    assert!(!claims.is_empty(), "no claim was read");
    for attributes in claims {
        assert_eq!(attributes["document_id"], "game-1", "{attributes}");
        assert_eq!(attributes["document_date"], "2026-10-01", "{attributes}");
    }
}
