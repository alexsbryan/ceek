// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai shared/crates/corpus-index/src/index/tests/texts_tests.rs@4b029d3d0
//! The text store's own laws: one writer, named refusals, a set of records,
//! a digest that moves only with texts, sources and extractors.

use super::*;
use crate::index::InsertChunk;

const DIM: usize = 4;

async fn fresh(dir: &Path, id: &str) -> CorpusIndex {
    CorpusIndex::create(&dir.join(id), id, id, "m", DIM, true, "MIT")
        .await
        .unwrap()
}

fn chunk(content: &str, text: Option<Sha256Hash>) -> (InsertChunk, Vec<f32>) {
    (
        InsertChunk {
            content: content.into(),
            title: None,
            url: None,
            metadata: None,
            content_hash: Some(kernel_types::ContentHash::of_str(content).to_hex()),
            source_doc_id: Some("doc".into()),
            source_file: None,
            code: Default::default(),
            unit_id: None,
            text_sha256: text,
            span: None,
            embed_hash: None,

            doc_ordinal: None,

            start_char: None,
            end_char: None,
        },
        vec![0.1; DIM],
    )
}

fn input<'a>(
    text: &'a str,
    source_id: &'a str,
    ordinal: u32,
    source: &'a DocSource,
) -> DocumentInput<'a> {
    DocumentInput {
        text,
        source_id,
        ordinal,
        source,
        metadata: None,
        title: None,
        url: None,
    }
}

#[tokio::test]
async fn a_stored_text_reads_back_by_its_name_with_its_record() {
    let dir = tempfile::tempdir().unwrap();
    let idx = fresh(dir.path(), "c").await;
    let file = dir.path().join("a.txt");
    std::fs::write(&file, b"raw source bytes").unwrap();
    let mut w = TextWriter::open(&idx, "plaintext@0.8.0", true)
        .await
        .unwrap();
    assert!(w.is_active(), "an empty index begins a store");

    // Stored as given, spacing and key order included: the writer never
    // re-serializes what it is handed.
    let meta = r#"{"k": "v",  "a": 1}"#;
    let source = DocSource::File(file.clone());
    let mut doc = input("the text", "a.txt", 0, &source);
    doc.metadata = Some(meta.into());
    let name = w.store_document(doc).unwrap().expect("named");
    assert_eq!(name, Sha256Hash::of_str("the text"));
    assert_eq!(w.flush(&idx).await.unwrap(), 1);
    let held = crate::index::documents::read_texts(idx.path(), &[name]).unwrap();
    assert_eq!(
        held.get(&name).map(|t| t.text.as_str()),
        Some("the text"),
        "the documents layer holds the bytes"
    );

    let got = idx.text(&name).await.unwrap().expect("held");
    assert_eq!(got.text, "the text");
    assert_eq!(got.documents.len(), 1);
    let rec = &got.documents[0];
    assert_eq!(rec.extractor, "plaintext@0.8.0");
    assert_eq!(rec.source_id, "a.txt");
    assert_eq!(rec.source_sha256, Some(Sha256Hash::of(b"raw source bytes")));
    assert_eq!(rec.metadata.as_deref(), Some(meta));
    assert!(rec.text_stored);
}

#[tokio::test]
async fn dense_lookup_matches_binary_across_shards_and_missing_names() {
    let dir = tempfile::tempdir().unwrap();
    let idx = fresh(dir.path(), "lookup-parity").await;
    let mut layer = crate::index::DocumentsLayerWriter::open(idx.path()).unwrap();
    let make_row = |text: &str| crate::index::DocumentRow {
        doc_id: text.into(),
        text_sha256: Sha256Hash::of_str(text),
        title: None,
        url: None,
        text: text.into(),
        extractor: "test@1".into(),
        source_sha256: None,
        custody: None,
        metadata: None,
        locators: Some(format!("locator:{text}")),
        ordinal: 0,
    };
    layer.append([make_row("alpha"), make_row("beta")]);
    layer.flush().unwrap();
    layer.append([make_row("gamma"), make_row("delta")]);
    layer.flush().unwrap();
    let shards = crate::index::documents::shards(idx.path()).unwrap();
    assert_eq!(shards.len(), 2);
    std::fs::remove_file(shards[1].with_extension("lookup")).unwrap();

    let names = [
        Sha256Hash::of_str("alpha"),
        Sha256Hash::of_str("beta"),
        Sha256Hash::of_str("gamma"),
        Sha256Hash::of_str("delta"),
        Sha256Hash::of_str("absent"),
        Sha256Hash::of_str("alpha"),
    ];
    let dense = crate::index::documents::read_texts_with_bulk_min(idx.path(), &names, 2).unwrap();
    let binary =
        crate::index::documents::read_texts_with_bulk_min(idx.path(), &names, usize::MAX).unwrap();
    assert_eq!(dense, binary);
    assert_eq!(dense.len(), 4);
    assert_eq!(dense[&names[0]].locators.as_deref(), Some("locator:alpha"));

    // A valid lookup header can still point to the wrong Parquet row. Both
    // paths must reject that row and rebuild the cache once.
    let lookup_path = shards[0].with_extension("lookup");
    let original = std::fs::read(&lookup_path).unwrap();
    let mut stale = original.clone();
    let alpha = Sha256Hash::of_str("alpha");
    let entry = stale[24..]
        .chunks_exact_mut(36)
        .find(|entry| entry[..32] == *alpha.as_bytes())
        .unwrap();
    let held = u32::from_le_bytes(entry[32..36].try_into().unwrap());
    entry[32..36].copy_from_slice(&(1 - held).to_le_bytes());
    let requested = [alpha, Sha256Hash::of_str("absent")];
    std::fs::write(&lookup_path, &stale).unwrap();
    let dense_rebuilt =
        crate::index::documents::read_texts_with_bulk_min(idx.path(), &requested, 2).unwrap();
    std::fs::write(&lookup_path, &stale).unwrap();
    let binary_rebuilt =
        crate::index::documents::read_texts_with_bulk_min(idx.path(), &requested, usize::MAX)
            .unwrap();
    assert_eq!(dense_rebuilt, binary_rebuilt);
    assert_eq!(
        dense_rebuilt.get(&alpha).map(|t| t.text.as_str()),
        Some("alpha")
    );
}

/// A corpus reader asks for a set of texts, not one record-table scan per
/// document. Sharing text must retain both documents; absence is per name.
#[tokio::test]
async fn a_bulk_read_keeps_shared_records_and_each_named_absence() {
    let dir = tempfile::tempdir().unwrap();
    let idx = fresh(dir.path(), "bulk").await;
    let mut writer = TextWriter::open(&idx, "x@1", true).await.unwrap();
    let shared = writer
        .store_document(input("the same words", "a", 0, &DocSource::Record))
        .unwrap()
        .unwrap();
    writer
        .store_document(input("the same words", "b", 0, &DocSource::Record))
        .unwrap();
    let other = writer
        .store_document(input("other words", "c", 0, &DocSource::Record))
        .unwrap()
        .unwrap();
    writer.flush(&idx).await.unwrap();
    let mut withheld = TextWriter::open(&idx, "x@1", false).await.unwrap();
    let off = withheld
        .store_document(input("not stored", "d", 0, &DocSource::Record))
        .unwrap()
        .unwrap();
    withheld.flush(&idx).await.unwrap();
    let missing = Sha256Hash::of_str("not held");
    let got = idx
        .texts(&[shared, other, shared, off, missing])
        .await
        .unwrap();
    assert_eq!(got.len(), 4, "duplicate requests name one text");
    let text = got[&shared].as_ref().unwrap();
    assert_eq!(text.text, "the same words");
    assert_eq!(text.documents.len(), 2);
    assert_eq!(text.documents[0].source_id, "a");
    assert_eq!(text.documents[1].source_id, "b");
    assert_eq!(got[&other].as_ref().unwrap().text, "other words");
    assert_eq!(got[&off], Err(TextAbsence::TextNotStored));
    assert_eq!(got[&missing], Err(TextAbsence::NotHeld));
    assert!(idx.texts(&[]).await.unwrap().is_empty());
}

#[tokio::test]
async fn a_large_named_read_matches_the_paged_read_and_excludes_other_rows() {
    let dir = tempfile::tempdir().unwrap();
    let idx = fresh(dir.path(), "large-named").await;
    let mut writer = TextWriter::open(&idx, "x@1", true).await.unwrap();
    let wanted = writer
        .store_document(input("wanted text", "wanted", 0, &DocSource::Record))
        .unwrap()
        .unwrap();
    let other = writer
        .store_document(input("other text", "other", 0, &DocSource::Record))
        .unwrap()
        .unwrap();
    writer.flush(&idx).await.unwrap();

    let small = idx.documents_for(&[wanted]).await.unwrap().unwrap();
    let mut names: Vec<_> = (0..10_000)
        .map(|i| Sha256Hash::of_str(&format!("missing-{i}")))
        .collect();
    names.push(wanted);
    let large = idx.documents_for(&names).await.unwrap().unwrap();
    assert_eq!(large.len(), 1);
    assert_eq!(large[&wanted], small[&wanted]);
    assert!(!large.contains_key(&other));
}

#[tokio::test]
async fn a_hashed_source_states_its_own_extractor_and_a_record_has_no_source_hash() {
    let dir = tempfile::tempdir().unwrap();
    let idx = fresh(dir.path(), "c").await;
    let mut w = TextWriter::open(&idx, "jsonl@0.8.0", true).await.unwrap();
    let stated = DocSource::Hashed {
        sha256: Sha256Hash::of(b"pdf bytes"),
        extractor: "local-stage:pdf@0.8.0".into(),
    };
    let a = w
        .store_document(input("from a pdf", "p.pdf", 0, &stated))
        .unwrap()
        .unwrap();
    let b = w
        .store_document(input("a row", "row-7", 0, &DocSource::Record))
        .unwrap()
        .unwrap();
    w.flush(&idx).await.unwrap();
    let by = idx.documents_for(&[a, b]).await.unwrap().unwrap();
    assert_eq!(by[&a][0].extractor, "local-stage:pdf@0.8.0");
    assert_eq!(by[&a][0].source_sha256, Some(Sha256Hash::of(b"pdf bytes")));
    assert_eq!(by[&b][0].extractor, "jsonl@0.8.0");
    assert_eq!(by[&b][0].source_sha256, None, "a record is said by name");
}

#[tokio::test]
async fn every_refusal_is_named() {
    let dir = tempfile::tempdir().unwrap();

    // Held nowhere.
    let idx = fresh(dir.path(), "held").await;
    let mut w = TextWriter::open(&idx, "x@1", true).await.unwrap();
    w.store_document(input("t", "s", 0, &DocSource::Record))
        .unwrap();
    w.flush(&idx).await.unwrap();
    let other = Sha256Hash::of_str("never ingested");
    assert_eq!(idx.text(&other).await.unwrap(), Err(TextAbsence::NotHeld));

    // store_texts = false: named, recorded, not stored.
    let off = fresh(dir.path(), "off").await;
    let mut w = TextWriter::open(&off, "x@1", false).await.unwrap();
    let name = w
        .store_document(input("t", "s", 0, &DocSource::Record))
        .unwrap()
        .unwrap();
    w.flush(&off).await.unwrap();
    assert_eq!(
        off.text(&name).await.unwrap(),
        Err(TextAbsence::TextNotStored)
    );
    assert!(!Corpus::texts_in(off.path()).join(name.to_hex()).exists());

    // An index that already held chunks before any writer: texts not stored,
    // and a writer opened on it stores nothing rather than a partial store.
    let old = fresh(dir.path(), "old").await;
    old.insert_batch(&[chunk("legacy", None)]).await.unwrap();
    let mut w = TextWriter::open(&old, "x@1", true).await.unwrap();
    assert!(!w.is_active());
    assert_eq!(
        w.store_document(input("t", "s", 0, &DocSource::Record))
            .unwrap(),
        None
    );
    assert_eq!(
        old.text(&name).await.unwrap(),
        Err(TextAbsence::TextsNotStored)
    );
    assert_eq!(
        old.documents().await.unwrap().map(|(_, rows)| rows.len()),
        Err(TextAbsence::TextsNotStored)
    );
    assert_eq!(
        old.documents_for(&[name]).await.unwrap().map(|m| m.len()),
        Err(TextAbsence::TextsNotStored)
    );
}

#[tokio::test]
async fn a_text_that_does_not_match_its_name_is_an_error_never_evidence() {
    let dir = tempfile::tempdir().unwrap();
    let idx = fresh(dir.path(), "c").await;
    let mut w = TextWriter::open(&idx, "x@1", true).await.unwrap();
    let name = w
        .store_document(input("true words", "s", 0, &DocSource::Record))
        .unwrap()
        .unwrap();
    w.flush(&idx).await.unwrap();
    // Replace the layer's row with words that do not hash to the name: the
    // reader rehashes, so this is an error, never evidence.
    for shard in crate::index::documents::shards(idx.path()).unwrap() {
        std::fs::remove_file(&shard).unwrap();
        let _ = std::fs::remove_file(shard.with_extension("lookup"));
    }
    let mut layer = crate::index::DocumentsLayerWriter::open(idx.path()).unwrap();
    layer.append([crate::index::DocumentRow {
        doc_id: "s".into(),
        text_sha256: name,
        title: None,
        url: None,
        text: "altered words".into(),
        extractor: "x@1".into(),
        source_sha256: None,
        custody: None,
        metadata: None,
        locators: None,
        ordinal: 0,
    }]);
    layer.flush().unwrap();
    assert!(idx.text(&name).await.is_err());
    assert!(idx.texts(&[name]).await.is_err());
}

#[tokio::test]
async fn replacing_a_source_swaps_its_records_and_drops_texts_no_one_names() {
    let dir = tempfile::tempdir().unwrap();
    let idx = fresh(dir.path(), "c").await;
    let mut w = TextWriter::open(&idx, "x@1", true).await.unwrap();
    let v1 = w
        .store_document(input("version one", "f.md", 0, &DocSource::Record))
        .unwrap()
        .unwrap();
    let shared = w
        .store_document(input("boilerplate", "f.md", 1, &DocSource::Record))
        .unwrap()
        .unwrap();
    w.store_document(input("boilerplate", "g.md", 0, &DocSource::Record))
        .unwrap();
    w.flush(&idx).await.unwrap();

    let v2 = w
        .store_document(input("version two", "f.md", 0, &DocSource::Record))
        .unwrap()
        .unwrap();
    w.replace_source(&idx, "f.md").await.unwrap();

    let held = crate::index::documents::read_texts(idx.path(), &[v1, shared]).unwrap();
    assert!(
        !held.contains_key(&v1),
        "a superseded text leaves the layer"
    );
    assert_eq!(
        held.get(&shared).map(|t| t.text.as_str()),
        Some("boilerplate"),
        "g.md still names it"
    );
    assert_eq!(idx.text(&v1).await.unwrap(), Err(TextAbsence::NotHeld));
    assert_eq!(
        idx.text(&v2).await.unwrap().unwrap().documents[0].source_id,
        "f.md"
    );
    let shared_docs = idx.text(&shared).await.unwrap().unwrap().documents;
    assert_eq!(shared_docs.len(), 1, "f.md's record of it was replaced");
    assert_eq!(shared_docs[0].source_id, "g.md");
}

/// The record table is a set: a record a resumed ingest re-flushes is one
/// record, and the version moves with every write.
#[tokio::test]
async fn a_repeated_record_is_one_record() {
    let dir = tempfile::tempdir().unwrap();
    let idx = fresh(dir.path(), "c").await;
    let mut w = TextWriter::open(&idx, "x@1", true).await.unwrap();
    assert_eq!(idx.documents().await.unwrap().unwrap(), (None, Vec::new()));
    w.store_document(input("beta", "b", 0, &DocSource::Record))
        .unwrap();
    w.flush(&idx).await.unwrap();
    let (v1, rows) = idx.documents().await.unwrap().unwrap();
    assert_eq!(rows.len(), 1);
    w.store_document(input("beta", "b", 0, &DocSource::Record))
        .unwrap();
    w.flush(&idx).await.unwrap();
    let (v2, rows) = idx.documents().await.unwrap().unwrap();
    assert_eq!(rows.len(), 1, "identical rows collapse");
    assert_ne!(v1, v2, "a write moves the version a digest memo keys on");
}

#[tokio::test]
async fn a_union_is_idempotent() {
    let dir = tempfile::tempdir().unwrap();
    let src = fresh(dir.path(), "src").await;
    let mut w = TextWriter::open(&src, "x@1", true).await.unwrap();
    let name = w
        .store_document(input("one text", "s", 0, &DocSource::Record))
        .unwrap()
        .unwrap();
    w.flush(&src).await.unwrap();

    let dst = fresh(dir.path(), "dst").await;
    dst.set_text_store(true).unwrap();
    assert_eq!(dst.union_texts_from(&src.path()).await.unwrap(), 1);
    assert_eq!(
        dst.union_texts_from(&src.path()).await.unwrap(),
        0,
        "names are content hashes"
    );
    let got = dst.text(&name).await.unwrap().unwrap();
    assert_eq!((got.text.as_str(), got.documents.len()), ("one text", 1));
}

#[tokio::test]
async fn chunks_carry_their_text_name_through_schema_v4() {
    let dir = tempfile::tempdir().unwrap();
    let idx = fresh(dir.path(), "c").await;
    let name = Sha256Hash::of_str("the text");
    idx.insert_batch(&[chunk("cut from it", Some(name)), chunk("no text", None)])
        .await
        .unwrap();
    let names = idx.chunk_text_sha256s(&[1, 2]).await.unwrap();
    assert_eq!(names.get(&1), Some(&name));
    assert_eq!(names.get(&2), None);
}

/// A v3 index (no `text_sha256` column) migrates additively on open.
#[tokio::test]
async fn a_v3_index_gains_the_text_name_column_on_open() {
    let dir = tempfile::tempdir().unwrap();
    let idx = fresh(dir.path(), "c").await;
    idx.insert_batch(&[chunk("old row", None)]).await.unwrap();
    idx.table().drop_columns(&["text_sha256"]).await.unwrap();
    let path = idx.path();
    drop(idx);
    let meta_path = Corpus::meta_in(&path);
    let mut meta: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&meta_path).unwrap()).unwrap();
    meta["schema_version"] = 3.into();
    std::fs::write(&meta_path, meta.to_string()).unwrap();

    let idx = CorpusIndex::open(&path).await.unwrap();
    let name = Sha256Hash::of_str("t");
    idx.insert_batch(&[chunk("new row", Some(name))])
        .await
        .unwrap();
    assert_eq!(
        idx.chunk_text_sha256s(&[1, 2]).await.unwrap().get(&2),
        Some(&name)
    );
    assert_eq!(read_meta(&path).unwrap().schema_version, 4);
}

/// The documents layer's layout is a contract: a shard without its `cec`
/// footer, or with a layout this reader does not know, is refused by name.
#[test]
fn a_documents_shard_without_its_layout_or_with_an_unknown_one_is_refused() {
    use std::fs::File;

    use parquet::arrow::ArrowWriter;
    use parquet::file::metadata::KeyValue;
    use parquet::file::properties::WriterProperties;

    let row = crate::index::DocumentRow {
        doc_id: "d".into(),
        text_sha256: Sha256Hash::of_str("t"),
        title: None,
        url: None,
        text: "t".into(),
        extractor: "x@1".into(),
        source_sha256: None,
        custody: None,
        metadata: None,
        locators: None,
        ordinal: 0,
    };
    let write = |path: &Path, layout: Option<u32>| {
        let file = File::create(path).unwrap();
        let kv = layout.map(|layout| {
            vec![KeyValue::new(
                "cec".to_string(),
                format!(r#"{{"layout":{layout},"layer":"documents"}}"#),
            )]
        });
        let props = WriterProperties::builder()
            .set_key_value_metadata(kv)
            .build();
        let mut writer =
            ArrowWriter::try_new(file, crate::index::documents::schema(), Some(props)).unwrap();
        writer
            .write(&crate::index::documents::rows_to_batch(&[row.clone()]).unwrap())
            .unwrap();
        writer.close().unwrap();
    };
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("missing.parquet");
    write(&missing, None);
    assert!(
        crate::index::documents::read_shard(&missing).is_err(),
        "a shard without the cec footer is refused"
    );
    let unknown = dir.path().join("unknown.parquet");
    write(&unknown, Some(2));
    let error = crate::index::documents::read_shard(&unknown).unwrap_err();
    assert!(
        error.to_string().contains("layout 2"),
        "the refusal names the unknown layout: {error}"
    );
}
