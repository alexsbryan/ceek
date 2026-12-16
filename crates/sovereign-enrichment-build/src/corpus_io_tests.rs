// ported from commonwealth-ai ingest/crates/sovereign-enrichment-build/src/corpus_io_tests.rs@4b029d3d0
use super::*;
use corpus_engine::enrichment::pipeline::{ChapterEntry, ChapterManifest};

#[test]
fn corpus_hydration_keeps_same_title_text_documents_and_typed_context_distinct() {
    let body = "Issue 842 was discussed by a maintainer.";
    let rows = vec![
        corpus_index::index::EnrichmentChunkRow {
            id: 41,
            content: body.into(),
            title: Some("Same thread title".into()),
            url: Some("https://example.test/doc-a".into()),
            metadata_raw: Some(
                r#"{"author":"Alice","role":"member","date":"2026-02-03","kind":"comment","id":"raw-a","ordinal":3}"#.into(),
            ),
            source_doc_id: Some("doc-a".into()),
        },
        corpus_index::index::EnrichmentChunkRow {
            id: 42,
            content: body.into(),
            title: Some("Same thread title".into()),
            url: Some("https://example.test/doc-b".into()),
            metadata_raw: Some(
                r#"{"author":"Bob","role":"none","date":"2026-02-04","kind":"event","id":"raw-b","ordinal":4}"#.into(),
            ),
            source_doc_id: Some("doc-b".into()),
        },
    ];
    let manifest = ChapterManifest {
        corpus_id: "cases".into(),
        schema_version: ChapterManifest::SCHEMA_VERSION,
        chapters: vec![ChapterEntry {
            id: "sec_0001".into(),
            title: "Same thread title".into(),
            part: None,
            chapter: None,
            first_line: "Same thread title".into(),
            word_count: 12,
            chunk_ids: vec![41, 42],
            characters_present: Vec::new(),
            metadata: Default::default(),
        }],
    };

    let inputs = hydrate_corpus_chapters_from_rows(
        &manifest,
        &rows,
        &Default::default(),
        &Default::default(),
        &Default::default(),
    );
    assert_eq!(inputs.len(), 1);
    assert_eq!(inputs[0].text, format!("{body}\n\n{body}"));
    assert_eq!(inputs[0].source_documents.len(), 2);
    let [alice, bob] = inputs[0].source_documents.as_slice() else {
        panic!("each distinct source_doc_id must remain a separate document")
    };
    assert_eq!(alice.key(), "doc-a");
    assert_eq!(bob.key(), "doc-b");
    assert_eq!(alice.title(), Some("Same thread title"));
    assert_eq!(bob.title(), Some("Same thread title"));
    assert_eq!(alice.url(), Some("https://example.test/doc-a"));
    assert_eq!(bob.url(), Some("https://example.test/doc-b"));
    assert_eq!(alice.metadata()["author"], "Alice");
    assert_eq!(bob.metadata()["author"], "Bob");
    assert_eq!(alice.metadata()["role"], "member");
    assert_eq!(bob.metadata()["role"], "none");
    assert_eq!(alice.metadata()["date"], "2026-02-03");
    assert_eq!(bob.metadata()["kind"], "event");
    assert_eq!(alice.metadata()["ordinal"], 3);
    assert_eq!(alice.raw_body(), body);
    assert_eq!(bob.raw_body(), body);
}

#[tokio::test]
async fn scoped_canonical_loading_keeps_shared_text_identities_without_unrelated_bodies() {
    let scratch = tempfile::tempdir().unwrap();
    let source = scratch.path().join("source.jsonl");
    std::fs::write(
        &source,
        concat!(
            "{\"id\":\"a\",\"title\":\"first\",\"text\":\"Shared canonical words.\",\"author\":\"Alice\"}\n",
            "{\"id\":\"b\",\"title\":\"second\",\"text\":\"Shared canonical words.\",\"author\":\"Bob\"}\n",
            "{\"id\":\"outside\",\"title\":\"outside\",\"text\":\"An unrelated source must not be materialized.\",\"author\":\"Other\"}\n"
        ),
    )
    .unwrap();
    let recipe = corpus_engine::Recipe::from_toml(&format!(
        r#"[corpus]
id = "scoped-canonical"
name = "Scoped canonical sources"
custody = "public-web"
[acquire]
type = "local_file"
path = "{}"
[extract]
type = "jsonl"
content_field = "text"
title_field = "title"
[chunk]
type = "passthrough"
[index]
vector = false
fts = false
embedding_dimensions = 1
store_texts = true
"#,
        source.display()
    ))
    .unwrap();
    let embed: EmbedFn = Arc::new(|_| Box::pin(async { Ok(vec![1.0]) }));
    let engine = CorpusEngine::new(
        scratch.path().join("recipes"),
        scratch.path().join("indexes"),
        embed,
    )
    .with_embedding_model("fixture");
    engine
        .ingest(&corpus_engine::CorpusSpec::Inline(Box::new(recipe)), None)
        .await
        .unwrap();
    let index = engine
        .open_index_for_corpus("scoped-canonical")
        .await
        .unwrap();
    let wanted = ["a".to_string(), "b".to_string()].into_iter().collect();
    let (texts, metadata, _) = documents_in_scope(&index, &wanted).await.unwrap();
    assert_eq!(texts.len(), 2);
    assert_eq!(texts["a"], "Shared canonical words.");
    assert_eq!(texts["a"], texts["b"]);
    assert_eq!(metadata.len(), 2);
    assert_eq!(metadata["a"]["author"], "Alice");
    assert_eq!(metadata["b"]["author"], "Bob");
    assert!(!texts.contains_key("outside"));
    assert!(!metadata.contains_key("outside"));
}

/// The canonical `action=parse` response of one article whose sections are
/// `sections` (heading, body), the lead first: what the wikipedia-article
/// recipe's acquirer fetches for one revision.
fn parse_response(revid: u64, lead: &str, sections: &[(&str, &str)]) -> String {
    let mut wikitext = format!("{lead}\n\n");
    let mut heads = Vec::new();
    for (i, (heading, body)) in sections.iter().enumerate() {
        heads.push(
            serde_json::json!({"line": heading, "level": "2", "number": (i + 1).to_string(),
            "index": (i + 1).to_string(), "byteoffset": wikitext.len()}),
        );
        wikitext.push_str(&format!("=={heading}==\n{body}\n\n"));
    }
    serde_json::json!({"parse": {"title": "Sea lane", "pageid": 2918120, "revid": revid,
        "wikitext": wikitext, "sections": heads, "links": [], "properties": []}})
    .to_string()
}

/// One Wikipedia article at one revision, installed through the platform's
/// Wikipedia path (the wikipedia_api_article extractor, store_texts): the
/// index, and every chunk row.
async fn wikipedia_article(
    scratch: &std::path::Path,
    response: &str,
) -> (
    corpus_index::index::CorpusIndex,
    Vec<corpus_index::index::EnrichmentChunkRow>,
) {
    let source = scratch.join("api_response.json");
    std::fs::write(&source, response).unwrap();
    let recipe = corpus_engine::Recipe::from_toml(&format!(
        r#"[corpus]
id = "wiki-sections"
name = "One article"
custody = "public-web"
[acquire]
type = "local_file"
path = "{}"
[extract]
type = "wikipedia_api_article"
[chunk]
type = "paragraph"
max_chars = 4096
overlap_chars = 0
[index]
vector = false
fts = false
embedding_dimensions = 1
store_texts = true
"#,
        source.display()
    ))
    .unwrap();
    let embed: EmbedFn = Arc::new(|_| Box::pin(async { Ok(vec![1.0]) }));
    let engine = CorpusEngine::new(scratch.join("recipes"), scratch.join("indexes"), embed)
        .with_embedding_model("fixture");
    engine
        .ingest(&corpus_engine::CorpusSpec::Inline(Box::new(recipe)), None)
        .await
        .unwrap();
    let index = engine.open_index_for_corpus("wiki-sections").await.unwrap();
    let rows = index.all_chunks_full().await.unwrap();
    (index, rows)
}

const URL: &str = "https://en.wikipedia.org/wiki/Sea_lane";
/// The short quote two sections share, each in another text.
const SHARED: &str = "Ships keep to the lane";
/// The text two sections hold exactly.
const CHARTS: &str = "See the charts kept by the harbour office for each season.";

/// oc-eaagai's regression (2026-11-22): the sections of one article share its
/// doc_id. Each is its own document by `(doc_id, ordinal)`: its own canonical
/// text and record, so a claim quoting a line two sections share is pinned to
/// the section it was read in, and that range reopens that section's bytes.
#[tokio::test]
async fn each_section_of_one_source_is_its_own_document_and_pin() {
    let scratch = tempfile::tempdir().unwrap();
    let response = parse_response(
        1229815335,
        "A sea lane is a regularly used route for large ships on the open sea.",
        &[
            (
                "History",
                "Ships keep to the lane in old charts drawn by the first harbour pilots.",
            ),
            (
                "Advantages",
                "In fog, Ships keep to the lane and save fuel on the longer crossings.",
            ),
            ("Routes", CHARTS),
            ("Seasons", CHARTS),
        ],
    );
    let (index, rows) = wikipedia_article(scratch.path(), &response).await;
    let wanted = [URL.to_string()].into_iter().collect();
    let (texts, meta, identity) = documents_in_scope(&index, &wanted).await.unwrap();
    assert!(identity.several.contains(URL), "{:?}", identity.several);
    assert!(
        !texts.contains_key(URL),
        "no one text stands for the source"
    );
    assert_eq!(texts.len(), 5, "{:?}", texts.keys().collect::<Vec<_>>());

    let manifest = ChapterManifest {
        corpus_id: "wiki-sections".into(),
        schema_version: ChapterManifest::SCHEMA_VERSION,
        chapters: vec![ChapterEntry {
            id: "sec_0001".into(),
            title: "Sea lane".into(),
            part: None,
            chapter: None,
            first_line: "Sea lane".into(),
            word_count: 40,
            chunk_ids: rows.iter().map(|r| r.id).collect(),
            characters_present: Vec::new(),
            metadata: Default::default(),
        }],
    };
    let documents = manifest_documents(&manifest, &rows, &texts, &meta, &identity);
    let docs = documents.documents_for_section("sec_0001");
    // Ingest keeps one chunk for one content: the section holding the same
    // text as another (Seasons, ordinal 4) has no chunk of its own, so a
    // window holds four documents; its text is still in the store.
    assert_eq!(texts.len(), 5);
    assert_eq!(docs.len(), 4, "one document per section with a chunk");
    let by_ordinal = |o: u32| docs.iter().find(|d| d.ordinal() == Some(o)).unwrap();

    // The documents layer's rows, by ordinal: what a pin must name exactly.
    let Ok((_, records)) = index.documents().await.unwrap() else {
        panic!("no documents layer")
    };
    let record = |o: u32| records.iter().find(|r| r.ordinal == o).unwrap();
    let pin_of = |o: u32, quote: &str| {
        corpus_engine::enrichment::atlas::resolution_rules::source_pin(by_ordinal(o), quote)
            .unwrap()
    };

    // The shared quote, read in section 2 (Advantages): section 2's pin.
    let (history, advantages) = (record(1).ordinal, record(2).ordinal);
    let pin = pin_of(advantages, SHARED);
    assert_eq!(
        pin["document"], URL,
        "the pin names the source, not the window key"
    );
    assert_eq!(pin["ordinal"], advantages);
    assert_eq!(pin["text_sha256"], record(2).text_sha256.to_hex());
    assert_eq!(
        pin["record_sha256"],
        corpus_index::index::history::record_sha256(record(2).metadata.as_deref())
    );
    let text = by_ordinal(advantages).stored_text().unwrap();
    let (s, e) = (
        pin["start"].as_u64().unwrap() as usize,
        pin["end"].as_u64().unwrap() as usize,
    );
    let reopened: String = text.chars().skip(s).take(e - s).collect();
    assert_eq!(reopened, SHARED);
    assert!(text.contains("save fuel"), "section 2's own text: {text}");
    // The same quote read in section 1 is section 1's, another text.
    let other = pin_of(history, SHARED);
    assert_eq!(other["ordinal"], history);
    assert_ne!(other["text_sha256"], pin["text_sha256"]);

    // Two sections holding the same text are two rows: the same text name,
    // other records. A read of the one chunk they share is pinned to the row
    // that chunk was cut from (Routes, ordinal 3), never to the other.
    assert_eq!(record(3).text_sha256, record(4).text_sha256);
    let routes = pin_of(3, CHARTS);
    assert_eq!(routes["ordinal"], 3);
    assert_eq!(
        routes["record_sha256"],
        corpus_index::index::history::record_sha256(record(3).metadata.as_deref())
    );
    assert_ne!(
        routes["record_sha256"],
        corpus_index::index::history::record_sha256(record(4).metadata.as_deref())
    );
    assert!(docs.iter().all(|d| d.ordinal() != Some(4)));

    // A chunk whose ordinal is not known names none of the source's
    // documents: no canonical text, so no pin, never a sibling's.
    let mut blind = identity.clone();
    let chunk = by_ordinal(advantages).chunk_ids()[0];
    blind.ordinals.remove(&chunk);
    let documents = manifest_documents(&manifest, &rows, &texts, &meta, &blind);
    let unnamed = documents
        .documents_for_section("sec_0001")
        .iter()
        .find(|d| d.chunk_ids().contains(&chunk))
        .unwrap();
    assert_eq!(unnamed.ordinal(), None);
    assert!(
        corpus_engine::enrichment::atlas::resolution_rules::source_pin(unnamed, SHARED).is_none()
    );
}
