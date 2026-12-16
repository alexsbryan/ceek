// SPDX-License-Identifier: AGPL-3.0-or-later
//! A window reader's claim is pinned to the source its reader was shown
//! (oc-eaagai, 2026-11-22): the document's key, the canonical text it was
//! read in, the stored record's digest and revision, and the quote's place.
//! A recorded or replayed read of revision A never takes revision B's pin
//! because the document key did not change.

use super::*;
use crate::enrichment::atlas::resolution_rules::PIN_ATTRIBUTE;
use crate::enrichment::atlas::{DocumentMetadata, DocumentTexts, SectionDocuments};

const CHANGED: &str = "Issue 842 was reopened by pull request #1381.";

/// A one-document chapter whose store gives its canonical text and record.
fn chapter(body: &str, revision: &str) -> ChapterInput {
    let meta = format!(r#"{{"author":"Alice","revision":"{revision}"}}"#);
    let rows = [row(1, "doc-a", body, &meta)];
    let documents = SectionDocuments::from_chunk_rows([("sec_1", &[1u64][..])], &rows)
        .with_texts(&DocumentTexts::from([(
            "doc-a".to_string(),
            body.to_string(),
        )]))
        .with_metadata(&DocumentMetadata::from([(
            "doc-a".to_string(),
            serde_json::from_str::<serde_json::Map<String, Value>>(&meta).unwrap(),
        )]));
    ChapterInput {
        chapter_id: "sec_1".into(),
        title: "Issue thread".into(),
        approx_tokens: body.len() / 4,
        text: body.into(),
        metadata: HashMap::new(),
        source_documents: documents.documents_for_section("sec_1").to_vec(),
    }
}

/// The claims a run accepted.
fn claims(output: &crate::enrichment::pipeline::Phase1Output) -> usize {
    output
        .questions_by_chapter
        .iter()
        .filter_map(|c| c.section_extraction.as_ref())
        .map(|s| s.claims.len())
        .sum()
}

/// The pins on a run's claims.
fn pins(output: &crate::enrichment::pipeline::Phase1Output) -> Vec<Value> {
    output
        .questions_by_chapter
        .iter()
        .filter_map(|c| c.section_extraction.as_ref())
        .flat_map(|s| s.claims.iter())
        .filter_map(|c| c.attributes.get(PIN_ATTRIBUTE).cloned())
        .collect()
}

#[tokio::test]
async fn a_window_read_is_pinned_to_the_text_its_reader_was_shown() {
    let policies = policies();
    let temp = tempfile::tempdir().unwrap();
    let (chat, prompts) = counted();
    let run = reader_runner(temp.path(), &policies, chat, true)
        .phase_1_extract_questions(
            &[chapter(CLOSED, "a1")],
            &crate::enrichment::pipeline::ChapterSelection::Full,
            |_| {},
        )
        .await
        .unwrap();
    assert_eq!(calls(&prompts), 1);
    let pins = pins(&run.output);
    assert_eq!(pins.len(), 1, "the one claim carries a pin: {pins:?}");
    let pin = &pins[0];
    assert_eq!(pin["document"], "doc-a");
    assert_eq!(
        pin["text_sha256"],
        kernel_types::Sha256Hash::of_str(CLOSED).to_hex()
    );
    assert_eq!(pin["revision"], "a1");
    assert_eq!(
        (pin["start"].as_u64(), pin["end"].as_u64()),
        (Some(0), Some(CLOSED.chars().count() as u64)),
        "the quote's place in code points on the canonical text"
    );
}

#[tokio::test]
async fn a_changed_source_under_the_same_key_never_takes_a_reads_pin() {
    let policies = policies();
    let temp = tempfile::tempdir().unwrap();
    let (first, _) = counted();
    let a = reader_runner(temp.path(), &policies, first, true)
        .phase_1_extract_questions(
            &[chapter(CLOSED, "a1")],
            &crate::enrichment::pipeline::ChapterSelection::Full,
            |_| {},
        )
        .await
        .unwrap();
    let name_a = kernel_types::Sha256Hash::of_str(CLOSED).to_hex();
    assert_eq!(pins(&a.output)[0]["text_sha256"], name_a);

    // A's cached read does not stand for B: the chapter's fingerprint differs.
    let cached = a.output.questions_by_chapter[0]
        .section_extraction
        .clone()
        .unwrap();
    assert!(cache_matches_chapter(&chapter(CHANGED, "b2"), &cached, &policies).is_err());

    // A's recorded response replayed on B, the same document key: its quote is
    // not in B, so no claim, and no pin, comes of it.
    let (replayed, prompts) = counted();
    let b = reader_runner(temp.path(), &policies, replayed, true)
        .phase_1_extract_questions(
            &[chapter(CHANGED, "b2")],
            &crate::enrichment::pipeline::ChapterSelection::Full,
            |_| {},
        )
        .await
        .unwrap();
    // B is read, not served from A's cache (the reader asks again once the
    // replayed quote is refused, so more than one call is fine).
    assert!(calls(&prompts) >= 1, "B is read, not served from A's cache");
    // Nothing of A's response is accepted on B: no claim, so no pin of any
    // text, A's or (wrongly) B's.
    assert_eq!(claims(&b.output), 0, "A's response yields no claim on B");
    assert!(pins(&b.output).is_empty(), "{:?}", pins(&b.output));
}

/// B keeps A's line, so A's quote still stands in it, under the same key; the
/// text and the revision changed. A's cached read is still not B's: B gets no
/// pin until a fresh response is read on B, and then the pin is B's.
#[tokio::test]
async fn a_shared_quote_does_not_carry_a_read_across_a_revision() {
    let shared = format!("{CLOSED}\nIt was reopened later.");
    let policies = policies();
    let temp = tempfile::tempdir().unwrap();
    let (first, _) = counted();
    let a = reader_runner(temp.path(), &policies, first, true)
        .phase_1_extract_questions(
            &[chapter(CLOSED, "a1")],
            &crate::enrichment::pipeline::ChapterSelection::Full,
            |_| {},
        )
        .await
        .unwrap();
    let cached = a.output.questions_by_chapter[0]
        .section_extraction
        .clone()
        .unwrap();
    assert!(
        cache_matches_chapter(&chapter(&shared, "b2"), &cached, &policies).is_err(),
        "A's read is rejected for B though A's quote stands in B"
    );

    // No fresh response: the reader is asked and answers nothing, so B has no
    // claim and no pin; A's cached read is not used in its place.
    let (silent, asked) = scripted(Vec::new());
    let none = reader_runner(temp.path(), &policies, silent, true)
        .phase_1_extract_questions(
            &[chapter(&shared, "b2")],
            &crate::enrichment::pipeline::ChapterSelection::Full,
            |_| {},
        )
        .await;
    assert!(calls(&asked) >= 1, "B is asked, not served from A's cache");
    if let Ok(run) = &none {
        assert_eq!(claims(&run.output), 0);
        assert!(pins(&run.output).is_empty());
    }

    // A fresh response on B: now B's claim is pinned, to B's text and revision.
    let (fresh, _) = counted();
    let b = reader_runner(temp.path(), &policies, fresh, true)
        .phase_1_extract_questions(
            &[chapter(&shared, "b2")],
            &crate::enrichment::pipeline::ChapterSelection::Full,
            |_| {},
        )
        .await
        .unwrap();
    let pins = pins(&b.output);
    assert_eq!(pins.len(), 1, "{pins:?}");
    assert_eq!(
        pins[0]["text_sha256"],
        kernel_types::Sha256Hash::of_str(&shared).to_hex()
    );
    assert_ne!(
        pins[0]["text_sha256"],
        kernel_types::Sha256Hash::of_str(CLOSED).to_hex()
    );
    assert_eq!(pins[0]["revision"], "b2");
}

/// The maintainer check's failure (maint-20684/RESULT.md): a window reader
/// quotes multi-line text with its whitespace folded, and the pin had no range.
/// Now it is placed with only whitespace folded, after non-ASCII text, and the
/// pin keeps the text's own bytes.
#[tokio::test]
async fn a_folded_multiline_reader_quote_is_pinned_with_the_original_bytes() {
    // The window shows each chunk as one line, whitespace-folded, and a claim's evidence is the line it cites, so
    // here the reader's evidence is the whole one-chunk document, folded (as M1's code quotes were).
    let body = "Résumé — status:\nIssue 842 was closed\n    by pull request #1380.";
    let folded = "Issue 842 was closed by pull request #1380.";
    let policies = policies();
    let temp = tempfile::tempdir().unwrap();
    let (chat, _) = scripted(vec![json!({
        "particulars": [{"ref": "p1", "type": "case", "name": "issue 842",
            "fields": {"number": {"value": "842", "quote": "Issue 842"}}}],
        "claims": [{"kind": "membership", "about": "p1", "document": "d1", "quote": folded, "fields": {}}]})]);
    let run = reader_runner(temp.path(), &policies, chat, true)
        .phase_1_extract_questions(
            &[chapter(body, "a1")],
            &crate::enrichment::pipeline::ChapterSelection::Full,
            |_| {},
        )
        .await
        .unwrap();
    let pins = pins(&run.output);
    assert_eq!(pins.len(), 1, "{pins:?}");
    let pin = &pins[0];
    assert_eq!(pin["matching"], "whitespace", "{pin}");
    // The pin keeps the text's own bytes (newlines and indentation), not the folded evidence.
    let original = body;
    assert_eq!(pin["source_excerpt"], original);
    assert_ne!(
        original.split_whitespace().collect::<Vec<_>>().join(" "),
        original
    );
    let chars: Vec<char> = body.chars().collect();
    let (s, e) = (
        pin["start"].as_u64().unwrap() as usize,
        pin["end"].as_u64().unwrap() as usize,
    );
    assert_eq!(
        chars[s..e].iter().collect::<String>(),
        original,
        "the range is in code points"
    );
}

/// A source that names its revision `revision_id`, as a number (MediaWiki's,
/// the wiki-rev study), is pinned with that revision as text.
#[tokio::test]
async fn a_numeric_revision_id_is_the_pins_revision() {
    let meta = r#"{"author":"Alice","revision_id":1229815335}"#;
    let rows = [row(1, "doc-a", CLOSED, meta)];
    let documents = SectionDocuments::from_chunk_rows([("sec_1", &[1u64][..])], &rows)
        .with_texts(&DocumentTexts::from([(
            "doc-a".to_string(),
            CLOSED.to_string(),
        )]))
        .with_metadata(&DocumentMetadata::from([(
            "doc-a".to_string(),
            serde_json::from_str::<serde_json::Map<String, Value>>(meta).unwrap(),
        )]));
    let chapter = ChapterInput {
        chapter_id: "sec_1".into(),
        title: "Issue thread".into(),
        approx_tokens: CLOSED.len() / 4,
        text: CLOSED.into(),
        metadata: HashMap::new(),
        source_documents: documents.documents_for_section("sec_1").to_vec(),
    };
    let temp = tempfile::tempdir().unwrap();
    let (chat, _) = counted();
    let run = reader_runner(temp.path(), &policies(), chat, true)
        .phase_1_extract_questions(
            &[chapter],
            &crate::enrichment::pipeline::ChapterSelection::Full,
            |_| {},
        )
        .await
        .unwrap();
    assert_eq!(pins(&run.output)[0]["revision"], "1229815335");
}

/// oc-eaagai (2026-11-22): two sections of one source share its doc_id and a
/// line, in different texts. The reader's claim quoting that line from the
/// second section (`d2`) is pinned to the second section: its ordinal, its
/// text and record, and a range that reopens its bytes. A wrong-section pin
/// could not pass, since both texts hold the quote.
#[tokio::test]
async fn a_claim_read_in_one_section_of_a_shared_source_is_pinned_to_that_section() {
    use crate::enrichment::atlas::{section_key, DocumentIdentity};
    let first = format!("{CLOSED}\nIt was the first report.");
    let second = format!("Later that week.\n{CLOSED}");
    let source = "https://en.wikipedia.org/wiki/Sea_lane";
    let meta = |name: &str| format!(r#"{{"section_name":"{name}","revision_id":7}}"#);
    let rows = [
        row(1, source, &first, &meta("History")),
        row(2, source, &second, &meta("Advantages")),
    ];
    let identity = DocumentIdentity {
        several: [source.to_string()].into_iter().collect(),
        ordinals: [(1u64, 0u32), (2, 1)].into_iter().collect(),
    };
    let record =
        |name: &str| serde_json::from_str::<serde_json::Map<String, Value>>(&meta(name)).unwrap();
    let documents =
        SectionDocuments::from_chunk_rows_identified([("sec_1", &[1u64, 2][..])], &rows, &identity)
            .with_texts(&DocumentTexts::from([
                (section_key(source, 0), first.clone()),
                (section_key(source, 1), second.clone()),
            ]))
            .with_metadata(&DocumentMetadata::from([
                (section_key(source, 0), record("History")),
                (section_key(source, 1), record("Advantages")),
            ]));
    let body = format!("{first}\n\n{second}");
    let chapter = ChapterInput {
        chapter_id: "sec_1".into(),
        title: "Issue thread".into(),
        approx_tokens: body.len() / 4,
        text: body,
        metadata: HashMap::new(),
        source_documents: documents.documents_for_section("sec_1").to_vec(),
    };
    assert_eq!(
        chapter.source_documents.len(),
        2,
        "one document per section"
    );
    let (chat, _) = scripted(vec![json!({
        "particulars": [{"ref": "p1", "type": "case", "name": "issue 842",
            "fields": {"number": {"value": "842", "quote": "Issue 842"}}}],
        "claims": [{"kind": "membership", "about": "p1", "document": "d2", "quote": CLOSED, "fields": {}}]})]);
    let temp = tempfile::tempdir().unwrap();
    let run = reader_runner(temp.path(), &policies(), chat, true)
        .phase_1_extract_questions(
            &[chapter],
            &crate::enrichment::pipeline::ChapterSelection::Full,
            |_| {},
        )
        .await
        .unwrap();
    let pins = pins(&run.output);
    assert_eq!(pins.len(), 1, "{pins:?}");
    let pin = &pins[0];
    assert_eq!(pin["document"], source);
    assert_eq!(pin["ordinal"], 1);
    assert_eq!(
        pin["text_sha256"],
        kernel_types::Sha256Hash::of_str(&second).to_hex()
    );
    assert_eq!(
        pin["record_sha256"],
        corpus_index::index::history::record_sha256(Some(&meta("Advantages")))
    );
    assert_eq!(pin["revision"], "7");
    let (s, e) = (
        pin["start"].as_u64().unwrap() as usize,
        pin["end"].as_u64().unwrap() as usize,
    );
    let reopened: String = second.chars().skip(s).take(e - s).collect();
    assert_eq!(reopened, CLOSED);
    assert!(
        s > 0,
        "the quote's place in section 2, not in section 1 (where it starts at 0)"
    );
}
