// SPDX-License-Identifier: AGPL-3.0-or-later
//! The recipe-format Additions of 2026-11-07's third batch (operator: "get
//! ALL to working fully"; quality/evidence-studies/RECIPES.md, docs/
//! OPEN_LAYERS.md §10.1). Each test here was watched failing on the code
//! before its change:
//!
//! - `[acquire] members`, several members of a zip read as one folder
//!   (FiNER's three splits);
//! - `content_tokens` and `token_labels` on jsonl: a sentence's tokens read
//!   as text, and its IOB2 labels as spans;
//! - `parent_content_column` on an exploded parquet: the row's own document,
//!   its text stored once, not on every element (cold-cases' headmatter);
//! - `[[extract.join]]` on jsonl: fields from another member of the zip, or
//!   a file beside it, by key (ConvoKit's speakers and cases);
//! - page locators from a registered extractor's form feeds (a PDF's pages).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow::array::{ArrayRef, StringArray};
use arrow::datatypes::{DataType, Field, Schema};
use arrow::record_batch::RecordBatch;
use corpus_engine::{BuildUntil, CorpusEngine, CorpusSpec, Recipe};
use corpus_index::index::{for_each_document_row, DocumentRow};
use corpus_index::types::EmbedFn;
use parquet::arrow::ArrowWriter;

fn engine(dir: &Path) -> CorpusEngine {
    let embed: EmbedFn = Arc::new(|_text: &str| Box::pin(async { Ok(vec![0.5f32; 8]) }));
    CorpusEngine::new(dir.join("recipes"), dir.join("indexes"), embed)
        .with_embedding_model("test-mock")
}

fn recipe(id: &str, source: &Path, acquire_extra: &str, extract: &str) -> Recipe {
    let toml = format!(
        "[corpus]\nid = \"{id}\"\nname = \"Formats\"\nlicense = \"CC0-1.0\"\n\n\
         [acquire]\ntype = \"local_file\"\npath = \"{}\"\n{acquire_extra}\n\n[extract]\n{extract}\n\n\
         [chunk]\ntype = \"paragraph\"\nmax_chars = 2048\noverlap_chars = 0\n\n\
         [index]\nembedding_dimensions = 8\n",
        source.display()
    );
    Recipe::from_toml(&toml).unwrap_or_else(|e| panic!("recipe loads: {e}\n{toml}"))
}

/// What `install` and `validate` would refuse; a recipe that does not load
/// is its refusal.
fn refusals_of(dir: &Path, source: &Path, acquire_extra: &str, extract: &str) -> Vec<String> {
    let toml = format!(
        "[corpus]\nid = \"refused\"\nname = \"Formats\"\nlicense = \"CC0-1.0\"\n\n\
         [acquire]\ntype = \"local_file\"\npath = \"{}\"\n{acquire_extra}\n\n[extract]\n{extract}\n\n\
         [chunk]\ntype = \"paragraph\"\n\n[index]\nembedding_dimensions = 8\n",
        source.display()
    );
    match Recipe::from_toml(&toml) {
        Ok(r) => engine(dir).refusals(&r),
        Err(e) => vec![format!("does not load: {e}")],
    }
}

async fn documents_with(
    engine: CorpusEngine,
    recipe: Recipe,
) -> corpus_engine::Result<(corpus_engine::IngestResult, Vec<DocumentRow>)> {
    let id = recipe.corpus.id.clone();
    let result = engine
        .ingest_until(
            &CorpusSpec::Inline(Box::new(recipe)),
            None,
            Some(BuildUntil::Documents),
        )
        .await?;
    let partition = partition(engine.index_dir(), &id);
    let mut rows = Vec::new();
    for_each_document_row(&partition, |row| {
        rows.push(row);
        Ok(())
    })
    .unwrap();
    rows.sort_by(|a, b| a.doc_id.cmp(&b.doc_id));
    Ok((result, rows))
}

async fn documents(
    dir: &Path,
    recipe: Recipe,
) -> corpus_engine::Result<(corpus_engine::IngestResult, Vec<DocumentRow>)> {
    documents_with(engine(dir), recipe).await
}

fn partition(indexes: &Path, id: &str) -> PathBuf {
    std::fs::read_dir(indexes)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .find(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n == id || n.starts_with(&format!("{id}-partition-")))
        })
        .expect("the documents build left its partition")
}

fn meta(row: &DocumentRow) -> serde_json::Value {
    row.metadata
        .as_deref()
        .map(|m| serde_json::from_str(m).unwrap())
        .unwrap_or(serde_json::Value::Null)
}

fn zip_of(path: &Path, members: &[(&str, &str)]) {
    use std::io::Write;
    let file = std::fs::File::create(path).unwrap();
    let mut zip = zip::ZipWriter::new(file);
    for (name, body) in members {
        zip.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(body.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
}

fn lines(records: &[serde_json::Value]) -> String {
    records.iter().map(|r| format!("{r}\n")).collect()
}

// ─── FiNER: three members, tokens and their labels ─────────────────────────

fn finer_zip(dir: &Path) -> PathBuf {
    use serde_json::json;
    let path = dir.join("finer139.zip");
    let train = lines(&[json!({
        "id": 0,
        "tokens": ["net", "gains", "of", "$", "11", "million", "and", "Credco", "’", "s", "rate", "of", "47.6", "percent", "."],
        "ner_tags": ["O", "O", "O", "O", "B-DebtInstrumentFaceAmount", "O", "O", "O", "O", "O", "O", "O", "B-EffectiveIncomeTaxRate", "I-EffectiveIncomeTaxRate", "O"]
    })]);
    let validation = lines(&[
        json!({"id": 1, "tokens": ["Long", "-", "term", "debt", "."], "ner_tags": ["O", "O", "O", "O", "O"]}),
    ]);
    let test = lines(&[
        json!({"id": 2, "tokens": ["13", "%", "of", "assets"], "ner_tags": ["B-ConcentrationRiskPercentage1", "O", "O", "O"]}),
    ]);
    zip_of(
        &path,
        &[
            ("validation.jsonl", validation.as_str()),
            ("test.jsonl", test.as_str()),
            ("train.jsonl", train.as_str()),
            ("__MACOSX/._train.jsonl", "resource fork"),
        ],
    );
    path
}

const FINER_EXTRACT: &str =
    "type = \"jsonl\"\ncontent_tokens = \"tokens\"\ntoken_labels = \"ner_tags\"";
const FINER_MEMBERS: &str = "members = [\"train.jsonl\", \"validation.jsonl\", \"test.jsonl\"]";

#[tokio::test]
async fn three_members_of_a_zip_are_read_and_tokens_read_as_text_with_labelled_spans() {
    let dir = tempfile::tempdir().unwrap();
    let path = finer_zip(dir.path());
    let (_, rows) = documents(
        dir.path(),
        recipe("finer", &path, FINER_MEMBERS, FINER_EXTRACT),
    )
    .await
    .unwrap();
    let got: Vec<(&str, &str)> = rows
        .iter()
        .map(|r| (r.doc_id.as_str(), r.text.as_str()))
        .collect();
    assert_eq!(
        got,
        vec![
            (
                "0",
                "net gains of $11 million and Credco’s rate of 47.6 percent."
            ),
            ("1", "Long-term debt."),
            ("2", "13% of assets"),
        ],
        "every split, its tokens joined by the rule"
    );
    let m = meta(&rows[0]);
    assert_eq!(m["source_file"], "train.jsonl", "{m}");
    assert_eq!(
        m["spans"],
        serde_json::json!([
            {"text": "11", "label": "DebtInstrumentFaceAmount", "start": 14, "end": 16},
            {"text": "47.6 percent", "label": "EffectiveIncomeTaxRate", "start": 46, "end": 58}
        ]),
        "{m}"
    );
    assert!(
        m.get("tokens").is_none() && m.get("ner_tags").is_none(),
        "the tokens and labels are the text and spans now, not repeated: {m}"
    );
    assert!(
        meta(&rows[1]).get("spans").is_none(),
        "a sentence with no label has no spans"
    );
}

#[test]
fn members_that_are_not_in_the_zip_or_beside_member_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = finer_zip(dir.path());
    let refused = refusals_of(
        dir.path(),
        &path,
        "members = [\"train.jsonl\", \"dev.jsonl\"]",
        FINER_EXTRACT,
    );
    assert!(
        refused
            .iter()
            .any(|r| r.contains("dev.jsonl") && r.contains("validation.jsonl")),
        "names the member asked for and those present: {refused:?}"
    );
    let refused = refusals_of(
        dir.path(),
        &path,
        "member = \"test.jsonl\"\nmembers = [\"train.jsonl\"]",
        FINER_EXTRACT,
    );
    assert!(
        refused
            .iter()
            .any(|r| r.contains("member") && r.contains("members")),
        "one of member and members: {refused:?}"
    );
    let refused = refusals_of(
        dir.path(),
        &path,
        FINER_MEMBERS,
        "type = \"jsonl\"\ncontent_tokens = \"tokens\"\ncontent_field = \"text\"",
    );
    assert!(
        refused.iter().any(|r| r.contains("content_tokens")),
        "content_tokens is the text, so not beside content_field: {refused:?}"
    );
    let refused = refusals_of(
        dir.path(),
        &path,
        FINER_MEMBERS,
        "type = \"jsonl\"\ncontent_field = \"text\"\ntoken_labels = \"ner_tags\"",
    );
    assert!(
        refused.iter().any(|r| r.contains("token_labels")),
        "token_labels labels content_tokens: {refused:?}"
    );
    let cases = dir.path().join("cases.parquet");
    cases_parquet(&cases);
    let refused = refusals_of(
        dir.path(),
        &cases,
        "",
        "type = \"parquet\"\ncontent_column = \"headmatter\"\nparent_content_column = \"headmatter\"",
    );
    assert!(
        refused
            .iter()
            .any(|r| r.contains("parent_content_column") && r.contains("explode")),
        "a parent is an exploded row's: {refused:?}"
    );
}

// ─── cold-cases: the case's headmatter stored once ─────────────────────────

fn cases_parquet(path: &Path) {
    use arrow::array::{Array, ListArray, StructArray};
    use arrow::buffer::OffsetBuffer;
    let author: ArrayRef = Arc::new(StringArray::from(vec![
        Some("Warren"),
        Some("Black"),
        Some("Reed"),
    ]));
    let text: ArrayRef = Arc::new(StringArray::from(vec![
        "Separate educational facilities are inherently unequal.",
        "I dissent.",
        "An opinion in a case with no headmatter.",
    ]));
    let fields = vec![
        Field::new("author_str", DataType::Utf8, true),
        Field::new("opinion_text", DataType::Utf8, true),
    ];
    let elements = StructArray::new(fields.into(), vec![author, text], None);
    let item = Arc::new(Field::new("item", elements.data_type().clone(), true));
    let offsets = OffsetBuffer::new(vec![0i32, 2, 3].into());
    let opinions = ListArray::new(item, offsets, Arc::new(elements), None);
    let columns: Vec<(&str, ArrayRef)> = vec![
        (
            "case_name",
            Arc::new(StringArray::from(vec!["Brown v. Board", "Roe v. Wade"])),
        ),
        (
            "headmatter",
            Arc::new(StringArray::from(vec![
                Some("BROWN ET AL. v. BOARD OF EDUCATION. Argued December 9, 1952."),
                None,
            ])),
        ),
        (
            "date_filed",
            Arc::new(StringArray::from(vec!["1954-05-17", "1973-01-22"])),
        ),
        ("opinions", Arc::new(opinions)),
    ];
    let schema = Arc::new(Schema::new(
        columns
            .iter()
            .map(|(n, a)| Field::new(*n, a.data_type().clone(), true))
            .collect::<Vec<_>>(),
    ));
    let batch = RecordBatch::try_new(
        schema.clone(),
        columns.into_iter().map(|(_, a)| a).collect(),
    )
    .unwrap();
    let mut writer =
        ArrowWriter::try_new(std::fs::File::create(path).unwrap(), schema, None).unwrap();
    writer.write(&batch).unwrap();
    writer.close().unwrap();
}

#[tokio::test]
async fn a_parent_document_holds_the_case_text_once_and_its_opinions_name_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cases.parquet");
    cases_parquet(&path);
    let (result, rows) = documents(
        dir.path(),
        recipe(
            "parent",
            &path,
            "",
            "type = \"parquet\"\nexplode = \"opinions\"\ncontent_column = \"opinion_text\"\n\
             label_column = \"case_name\"\nparent_content_column = \"headmatter\"",
        ),
    )
    .await
    .unwrap();
    let ids: Vec<&str> = rows.iter().map(|r| r.doc_id.as_str()).collect();
    assert_eq!(
        ids,
        vec![
            "brown-v-board",
            "brown-v-board:0",
            "brown-v-board:1",
            "roe-v-wade:0"
        ],
        "the case beside its opinions; a case with no headmatter has none"
    );
    let case = &rows[0];
    assert!(case.text.starts_with("BROWN ET AL."), "{}", case.text);
    assert_eq!(meta(case)["date_filed"], "1954-05-17");
    for row in &rows[1..] {
        let m = meta(row);
        assert!(
            m.get("headmatter").is_none(),
            "stored once, not on {}: {m}",
            row.doc_id
        );
        assert!(
            m.get("date_filed").is_some(),
            "the case's other columns ride: {m}"
        );
    }
    assert_eq!(meta(&rows[1])["parent_id"], "brown-v-board");
    assert!(
        meta(&rows[3]).get("parent_id").is_none(),
        "no parent document, so none is named"
    );
    assert_eq!(
        result.docs_skipped, 1,
        "Roe's missing headmatter is counted"
    );
}

// ─── ConvoKit: utterances joined to their speaker and case ─────────────────

#[tokio::test]
async fn an_utterance_is_joined_to_its_speaker_from_the_zip_and_its_case_from_beside_it() {
    use serde_json::json;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("supreme-corpus.zip");
    let utterances = lines(&[
        json!({"id": "13127__0_000", "conversation_id": "13127", "text": "Number 71, Affronti versus United States.", "speaker": "j__earl_warren", "meta": {"case_id": "1955_71", "side": null}}),
        json!({"id": "13127__0_001", "conversation_id": "13127", "text": "May it please the Court.", "speaker": "harry_f_murphy", "meta": {"case_id": "1955_71", "side": 1}}),
        json!({"id": "99__0_000", "conversation_id": "99", "text": "A case not in cases.", "speaker": "nobody", "meta": {"case_id": "1900_1", "side": 0}}),
    ]);
    zip_of(
        &path,
        &[
            ("supreme-corpus/", ""),
            ("supreme-corpus/utterances.jsonl", utterances.as_str()),
            (
                "supreme-corpus/speakers.json",
                r#"{"j__earl_warren": {"name": "Earl Warren", "type": "J", "role": "justice"}, "harry_f_murphy": {"name": "Harry F. Murphy", "type": "A", "role": "advocate"}}"#,
            ),
        ],
    );
    std::fs::write(
        dir.path().join("cases.jsonl"),
        lines(&[json!({"id": "1955_71", "year": 1955, "title": "Affronti v. United States", "decided_date": "Dec 5, 1955", "transcripts": [{"id": 13127, "name": "Oral Argument - November 15, 1955"}]})]),
    )
    .unwrap();
    let extract = "type = \"jsonl\"\ncontent_field = \"text\"\ntitle_field = \"case_title\"\n\n\
        [[extract.join]]\nfile = \"speakers.json\"\non = \"speaker\"\nfields = { speaker_name = \"name\", speaker_role = \"role\" }\n\n\
        [[extract.join]]\nfile = \"cases.jsonl\"\non = \"meta.case_id\"\nfields = { case_title = \"title\", term = \"year\", decided = \"decided_date\" }\n\n\
        [[extract.join]]\nfile = \"cases.jsonl\"\non = \"conversation_id\"\nexplode = \"transcripts\"\nfields = { argument = \"name\" }";
    let (_, rows) = documents(
        dir.path(),
        recipe("joined", &path, "member = \"utterances.jsonl\"", extract),
    )
    .await
    .unwrap();
    assert_eq!(
        rows.len(),
        3,
        "a record finding no row is kept, not dropped"
    );
    let first = rows.iter().find(|r| r.doc_id == "13127__0_001").unwrap();
    assert_eq!(first.title.as_deref(), Some("Affronti v. United States"));
    assert_eq!(first.text, "May it please the Court.");
    let m = meta(first);
    assert_eq!(m["speaker_name"], "Harry F. Murphy", "{m}");
    assert_eq!(m["speaker_role"], "advocate", "{m}");
    assert_eq!(m["term"], 1955, "{m}");
    assert_eq!(m["decided"], "Dec 5, 1955", "{m}");
    assert_eq!(m["argument"], "Oral Argument - November 15, 1955", "{m}");
    assert_eq!(m["meta"]["side"], 1, "{m}");
    let lost = meta(rows.iter().find(|r| r.doc_id == "99__0_000").unwrap());
    assert!(
        lost.get("case_title").is_none() && lost.get("speaker_name").is_none(),
        "{lost}"
    );

    let refused = refusals_of(
        dir.path(),
        &path,
        "member = \"utterances.jsonl\"",
        "type = \"jsonl\"\ncontent_field = \"text\"\n\n[[extract.join]]\nfile = \"votes.json\"\non = \"speaker\"\nfields = { v = \"x\" }",
    );
    assert!(
        refused.iter().any(|r| r.contains("votes.json")),
        "a join file neither beside the zip nor in it is refused by name: {refused:?}"
    );
}

// ─── A registered extractor's pages: page locators ─────────────────────────

#[tokio::test]
async fn form_feeds_from_a_registered_extractor_are_pages_located_in_the_stored_text() {
    let dir = tempfile::tempdir().unwrap();
    let pdfs = dir.path().join("pdfs");
    std::fs::create_dir_all(&pdfs).unwrap();
    std::fs::write(pdfs.join("3M_2018_10K.pdf"), b"%PDF stand-in").unwrap();
    let engine = engine(dir.path());
    engine.register_extractor(
        "pdf",
        Arc::new(|_p: &Path| Ok("Page one text.\x0c\x0cPage three text.".to_string())),
    );
    let (_, rows) = documents_with(
        engine,
        recipe(
            "pages",
            &pdfs,
            "",
            "type = \"custom\"\nkind = \"pdf\"\nextension = \"pdf\"",
        ),
    )
    .await
    .unwrap();
    assert_eq!(rows.len(), 1, "one document per filing");
    let row = &rows[0];
    assert_eq!(row.text, "Page one text.\n\n\n\nPage three text.");
    assert_eq!(meta(row)["pages"], 3, "the empty second page is counted");
    let located: serde_json::Value =
        serde_json::from_str(row.locators.as_deref().expect("page locators")).unwrap();
    assert_eq!(
        located,
        serde_json::json!([
            {"at": 0, "locator": {"kind": "page", "page": 1}},
            {"at": 16, "locator": {"kind": "page", "page": 2}},
            {"at": 18, "locator": {"kind": "page", "page": 3}}
        ])
    );
}

// ─── SEC facts: typed records beside the documents ─────────────────────────

fn facts_parquet(path: &Path) {
    let col = |v: Vec<Option<&str>>| -> ArrayRef { Arc::new(StringArray::from(v)) };
    let columns: Vec<(&str, ArrayRef)> = vec![
        (
            "source_folder",
            col(vec![
                Some("CIK0000002488_ADVANCED_MICRO_DEVICES_INC"),
                Some("CIK0000002488_ADVANCED_MICRO_DEVICES_INC"),
                Some("CIK0000002488_ADVANCED_MICRO_DEVICES_INC"),
                Some("CIK0000001961_GEMAXEL_INC"),
            ]),
        ),
        (
            "item",
            col(vec![
                Some("DerivativeNotionalAmount"),
                Some("DerivativeNotionalAmount"),
                Some("DerivativeNotionalAmount"),
                Some("DerivativeNotionalAmount"),
            ]),
        ),
        (
            "val_dec",
            col(vec![
                Some("142000000.000000000"),
                Some("8000000.5"),
                Some("n/a"),
                Some("1.000000000"),
            ]),
        ),
        ("start", col(vec![None, Some("2012-01-01"), None, None])),
        (
            "end",
            col(vec![
                Some("2012-12-29"),
                Some("2012-12-29"),
                Some("2013-03-30"),
                Some("2012-12-29"),
            ]),
        ),
        (
            "fy",
            Arc::new(arrow::array::Int64Array::from(vec![2013, 2013, 2013, 2012])),
        ),
    ];
    let schema = Arc::new(Schema::new(
        columns
            .iter()
            .map(|(n, a)| Field::new(*n, a.data_type().clone(), true))
            .collect::<Vec<_>>(),
    ));
    let batch = RecordBatch::try_new(
        schema.clone(),
        columns.into_iter().map(|(_, a)| a).collect(),
    )
    .unwrap();
    let mut writer =
        ArrowWriter::try_new(std::fs::File::create(path).unwrap(), schema, None).unwrap();
    writer.write(&batch).unwrap();
    writer.close().unwrap();
}

const RECORDS: &str = "\n[records]\n\
    [[records.column]]\nname = \"cik\"\nfrom = \"source_folder\"\ntype = \"int\"\npattern = \"^CIK(\\\\d+)_\"\n\
    [[records.column]]\nname = \"tag\"\nfrom = \"item\"\ntype = \"string\"\n\
    [[records.column]]\nname = \"value\"\nfrom = \"val_dec\"\ntype = \"float\"\n\
    [[records.column]]\nname = \"start\"\nfrom = \"start\"\ntype = \"date\"\n\
    [[records.column]]\nname = \"end\"\nfrom = \"end\"\ntype = \"date\"\n\
    [[records.column]]\nname = \"fy\"\nfrom = \"fy\"\ntype = \"int\"\n";

fn facts_recipe(path: &Path, records: &str) -> String {
    format!(
        "[corpus]\nid = \"facts\"\nname = \"Facts\"\nlicense = \"CC0-1.0\"\n\n\
         [acquire]\ntype = \"local_file\"\npath = \"{}\"\n\n[extract]\ntype = \"parquet\"\n\
         content_template = \"{{source_folder}} reported {{item}} = {{val_dec}}\"\n\n\
         [chunk]\ntype = \"passthrough\"\n\n[index]\nembedding_dimensions = 8\n{records}",
        path.display()
    )
}

#[tokio::test]
async fn facts_become_typed_records_that_can_be_filtered_grouped_and_summed() {
    use corpus_engine::records::{query, Query, Test, Typed};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("facts.parquet");
    facts_parquet(&path);
    let recipe = Recipe::from_toml(&facts_recipe(&path, RECORDS)).unwrap();
    let engine = engine(dir.path());
    engine
        .ingest_until(
            &CorpusSpec::Inline(Box::new(recipe)),
            None,
            Some(BuildUntil::Documents),
        )
        .await
        .unwrap();
    let partition = partition(engine.index_dir(), "facts");
    let records = partition.join("records").join("records.parquet");
    assert!(records.is_file(), "the records sit beside the documents");

    let file = std::fs::File::open(&records).unwrap();
    let reader =
        parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder::try_new(file).unwrap();
    let types: Vec<(String, DataType)> = reader
        .schema()
        .fields()
        .iter()
        .map(|f| (f.name().clone(), f.data_type().clone()))
        .collect();
    assert_eq!(
        types,
        vec![
            ("doc_id".into(), DataType::Utf8),
            ("cik".into(), DataType::Int64),
            ("tag".into(), DataType::Utf8),
            ("value".into(), DataType::Float64),
            ("start".into(), DataType::Date32),
            ("end".into(), DataType::Date32),
            ("fy".into(), DataType::Int64),
        ]
    );

    let amd = query(
        &partition,
        &Query {
            tests: vec![
                Test::Equals("cik".into(), "2488".into()),
                Test::Equals("tag".into(), "DerivativeNotionalAmount".into()),
            ],
            group_by: Some("end".into()),
            sum: Some("value".into()),
        },
    )
    .unwrap();
    assert_eq!(amd.columns, vec!["end", "rows", "sum"]);
    assert_eq!(
        amd.rows,
        vec![
            vec![
                Typed::Str("2012-12-29".into()),
                Typed::Int(2),
                Typed::Float(150000000.5)
            ],
            vec![
                Typed::Str("2013-03-30".into()),
                Typed::Int(1),
                Typed::Float(0.0)
            ],
        ],
        "AMD's notional by period end; the unreadable value sums as nothing"
    );
    let big = query(
        &partition,
        &Query {
            tests: vec![Test::AtLeast("value".into(), "1000000".into())],
            ..Query::default()
        },
    )
    .unwrap();
    assert_eq!(big.rows.len(), 2, "filtered by value");
    let err = query(
        &partition,
        &Query {
            group_by: Some("period".into()),
            ..Query::default()
        },
    )
    .unwrap_err();
    assert!(
        err.to_string().contains("cik, tag"),
        "names the columns: {err}"
    );
}

#[test]
fn a_records_block_that_cannot_be_built_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("facts.parquet");
    facts_parquet(&path);
    for (block, why) in [
        (
            "\n[records]\n[[records.column]]\nname = \"cik\"\nfrom = \"source_folder\"\ntype = \"int\"\npattern = \"^CIK\\\\d+_\"\n",
            "capture group",
        ),
        (
            "\n[records]\n[[records.column]]\nname = \"doc_id\"\nfrom = \"item\"\ntype = \"string\"\n",
            "doc_id",
        ),
        (
            "\n[records]\n[[records.column]]\nname = \"v\"\nfrom = \"val_dec\"\ntype = \"decimal\"\n",
            "decimal",
        ),
    ] {
        let refused = match Recipe::from_toml(&facts_recipe(&path, block)) {
            Ok(r) => engine(dir.path()).refusals(&r),
            Err(e) => vec![format!("does not load: {e}")],
        };
        assert!(refused.iter().any(|r| r.contains(why)), "{why}: {refused:?}");
    }
}
