// SPDX-License-Identifier: AGPL-3.0-or-later
//! A document longer than a window (`tests/fixtures/layer/parts/`), read in
//! parts through the engine's own ingest and the default path. Ingest heads
//! every chunk with the document's title for search (`title_headed`); a part
//! was shown its chunks as stored, so the title stood inside the body before
//! each chunk, a line the document does not hold. Observed live on
//! commonwealth-ai's identical code: a reader shown it cited the document by
//! that title instead of its window label, and the window dropped the claim
//! ("a claim names no document of the window"), 86 of 117 at 2,000 chars.

use super::*;

const SHAPE: &str = "parts";

/// Each part shows the document's own text, no line of the title ingest put
/// on its chunks, and every claim the reader writes citing the part's label
/// is kept and anchored in a chunk of the document.
#[tokio::test]
async fn a_document_read_in_parts_shows_its_own_text_not_its_title() {
    let fixture = Fixture::ingest(SHAPE).await;
    let ingested = fixture.ingested.as_ref().unwrap();
    let [(key, text)] = ingested.texts.iter().collect::<Vec<_>>()[..] else {
        panic!("one document is stored: {:?}", ingested.texts.keys());
    };
    let title = ingested.rows[0]
        .title
        .clone()
        .expect("the chunks are titled");
    assert!(
        ingested
            .rows
            .iter()
            .all(|r| r.content.starts_with(&format!("{title}\n\n"))),
        "ingest heads every chunk with the title"
    );
    let chunks: BTreeSet<u64> = ingested.rows.iter().map(|r| r.id).collect();

    let run = run(&fixture).await;
    let windows: Vec<&ChatPrompt> = run
        .prompts
        .iter()
        .filter(|p| p.phase_id.as_deref() == Some("document_window"))
        .collect();
    assert!(
        windows.len() >= 2,
        "the document is read in parts: {} windows",
        windows.len()
    );
    let mut written = 0usize;
    for window in &windows {
        let shown = shown_documents(&window.user);
        let [part] = shown.as_slice() else {
            panic!("each window shows the one document");
        };
        let foreign: Vec<&&str> = part
            .body
            .iter()
            .filter(|l| l.trim() == title && !text.lines().any(|t| t.trim() == title))
            .collect();
        assert!(
            foreign.is_empty(),
            "a part shows the title {title:?} as a line of {key}'s body, which its text does not hold: {:?}",
            part.body
        );
        written += window_answer(&window.user, Choose::First, &[])["claims"]
            .as_array()
            .map_or(0, Vec::len);
    }

    let claims: Vec<Value> = run
        .atoms()
        .into_iter()
        .filter(|a| a["atom_type"] == "Claim")
        .collect();
    assert!(written > 0, "the reader wrote no claim");
    assert_eq!(
        claims.len(),
        written,
        "every claim citing its part's label is kept"
    );
    for c in &claims {
        let evidence = &c["data"]["evidence"][0];
        assert_eq!(evidence["source_doc_id"], key.as_str(), "{c}");
        assert!(
            evidence["index_chunk"]
                .as_u64()
                .is_some_and(|id| chunks.contains(&id)),
            "the quote anchors in a chunk of the document: {evidence}"
        );
    }
}
