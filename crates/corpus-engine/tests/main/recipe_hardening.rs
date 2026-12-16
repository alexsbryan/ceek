// SPDX-License-Identifier: AGPL-3.0-or-later
//! The recipe hardening of 2026-11-07 (quality/evidence-studies/RECIPES.md):
//! each test here was watched failing on the code before its change.
//!
//! - `[corpus] custody` reaches every document (operator Addition 1);
//! - `[[filter]] type = "field"` keeps rows by a metadata field or the text's
//!   length (operator Addition 2);
//! - a documents-only build that stores nothing is an error, not exit 0;
//! - document identity: a numeric jsonl `id`, the source file in metadata,
//!   parquet ids that do not collide when a label repeats;
//! - csv and parquet keep their other columns as metadata;
//! - a zip with one member is read by the extractor that reads its member.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow::array::{ListBuilder, StringArray, StringBuilder};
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

/// A recipe over `source` with `extract` and `extra` (filters, custody),
/// stopped after the documents layer.
fn recipe(id: &str, corpus_extra: &str, source: &Path, extract: &str, extra: &str) -> Recipe {
    let toml = format!(
        "[corpus]\nid = \"{id}\"\nname = \"Hardening\"\nlicense = \"CC0-1.0\"\n{corpus_extra}\n\n\
         [acquire]\ntype = \"local_file\"\npath = \"{}\"\n\n[extract]\n{extract}\n\n\
         [chunk]\ntype = \"paragraph\"\nmax_chars = 2048\noverlap_chars = 0\n\n\
         [index]\nembedding_dimensions = 8\n\n{extra}\n",
        source.display()
    );
    Recipe::from_toml(&toml).unwrap_or_else(|e| panic!("recipe loads: {e}\n{toml}"))
}

async fn documents(
    dir: &Path,
    recipe: Recipe,
) -> corpus_engine::Result<(corpus_engine::IngestResult, Vec<DocumentRow>)> {
    let id = recipe.corpus.id.clone();
    let engine = engine(dir);
    let result = engine
        .ingest_until(
            &CorpusSpec::Inline(Box::new(recipe)),
            None,
            Some(BuildUntil::Documents),
        )
        .await?;
    let partition = partition(&engine.index_dir().to_path_buf(), &id);
    let mut rows = Vec::new();
    for_each_document_row(&partition, |row| {
        rows.push(row);
        Ok(())
    })
    .unwrap();
    Ok((result, rows))
}

fn partition(indexes: &PathBuf, id: &str) -> PathBuf {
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

fn jsonl(dir: &Path, name: &str, records: &[serde_json::Value]) -> PathBuf {
    let path = dir.join(name);
    let body: String = records.iter().map(|r| format!("{r}\n")).collect();
    std::fs::write(&path, body).unwrap();
    path
}

fn meta(row: &DocumentRow) -> serde_json::Value {
    row.metadata
        .as_deref()
        .map(|m| serde_json::from_str(m).unwrap())
        .unwrap_or(serde_json::Value::Null)
}

const JSONL: &str = "type = \"jsonl\"\ncontent_field = \"body\"";

// ─── Addition 1: [corpus] custody ────────────────────────────────────────

#[tokio::test]
async fn a_recipe_custody_reaches_every_document_and_a_record_never_loosens_it() {
    let dir = tempfile::tempdir().unwrap();
    let source = jsonl(
        dir.path(),
        "custody.jsonl",
        &[
            serde_json::json!({"id": "a", "body": "Open text one."}),
            serde_json::json!({"id": "b", "body": "Open text two.", "custody": "personal"}),
        ],
    );
    let r = recipe(
        "custody-stated",
        "custody = \"public-web\"",
        &source,
        JSONL,
        "",
    );
    let (_, rows) = documents(dir.path(), r).await.unwrap();
    let mut custody: Vec<(String, Option<String>)> = rows
        .iter()
        .map(|r| (r.doc_id.clone(), r.custody.clone()))
        .collect();
    custody.sort();
    assert_eq!(
        custody,
        vec![
            ("a".into(), Some("public-web".into())),
            ("b".into(), Some("personal".into())),
        ],
        "the recipe's custody on every document; a stricter record keeps its own"
    );
}

#[tokio::test]
async fn a_recipe_without_custody_leaves_it_unknown() {
    let dir = tempfile::tempdir().unwrap();
    let source = jsonl(
        dir.path(),
        "plain.jsonl",
        &[serde_json::json!({"id": "a", "body": "Text with no custody."})],
    );
    let (_, rows) = documents(dir.path(), recipe("custody-absent", "", &source, JSONL, ""))
        .await
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].custody, None, "absent stays unknown: no default");
}

#[test]
fn a_custody_outside_the_closed_set_does_not_load() {
    let toml = "[corpus]\nid = \"x\"\nname = \"x\"\ncustody = \"public\"\n\n[acquire]\n\
                type = \"local_file\"\npath = \"/x\"\n\n[extract]\ntype = \"jsonl\"\n\n\
                [chunk]\ntype = \"paragraph\"\n";
    let err = Recipe::from_toml(toml).expect_err("`public` is not a custody");
    assert!(err.to_string().contains("custody"), "{err}");
}

// ─── Addition 2: [[filter]] type = "field" ───────────────────────────────

fn court_rows() -> Vec<serde_json::Value> {
    vec![
        serde_json::json!({"id": "1", "court": "scotus", "cite": "347 U.S. 483", "body": "Brown v. Board of Education, a long opinion."}),
        serde_json::json!({"id": "2", "court": "scotus", "cite": "999 U.S. 1", "body": "An order not in the case list at all."}),
        serde_json::json!({"id": "3", "court": "ca9", "cite": "347 U.S. 483", "body": "A circuit court row with a listed cite."}),
        serde_json::json!({"id": "4", "court": "scotus", "cite": "410 U.S. 113", "body": "Short."}),
        serde_json::json!({"id": "5", "court": "scotus", "body": "No cite field on this Supreme Court row."}),
        serde_json::json!({"id": "6", "court": "scotus", "cite": ["1 U.S. 1", "410 U.S. 113"], "body": "A row whose cites are a list, one of them listed."}),
    ]
}

#[tokio::test]
async fn field_filters_keep_by_equals_a_list_file_and_a_minimum_length() {
    let dir = tempfile::tempdir().unwrap();
    let source = jsonl(dir.path(), "court.jsonl", &court_rows());
    let list = dir.path().join("cases.txt");
    std::fs::write(&list, "# SCDB usCite\n347 U.S. 483\n410 U.S. 113\n").unwrap();
    let filters = format!(
        "[filter_mode]\nmode = \"all\"\n\n\
         [[filter]]\ntype = \"field\"\nfield = \"court\"\nequals = \"scotus\"\n\n\
         [[filter]]\ntype = \"field\"\nfield = \"cite\"\nlist_file = \"{}\"\n\n\
         [[filter]]\ntype = \"field\"\nmin_chars = 20\n",
        list.display()
    );
    let (_, rows) = documents(
        dir.path(),
        recipe("field-filter", "", &source, JSONL, &filters),
    )
    .await
    .unwrap();
    let mut ids: Vec<String> = rows.iter().map(|r| r.doc_id.clone()).collect();
    ids.sort();
    assert_eq!(
        ids,
        vec!["1".to_string(), "6".to_string()],
        "court = scotus, cite in the list (any element of a list), text of 20 or more"
    );
}

#[tokio::test]
async fn a_field_filter_keeps_one_of_a_list() {
    let dir = tempfile::tempdir().unwrap();
    let source = jsonl(dir.path(), "court.jsonl", &court_rows());
    let filters = "[[filter]]\ntype = \"field\"\nfield = \"court\"\none_of = [\"ca9\", \"ca1\"]\n";
    let (_, rows) = documents(
        dir.path(),
        recipe("field-one-of", "", &source, JSONL, filters),
    )
    .await
    .unwrap();
    let ids: Vec<String> = rows.iter().map(|r| r.doc_id.clone()).collect();
    assert_eq!(ids, vec!["3".to_string()]);
}

#[test]
fn a_field_filter_counts_what_it_dropped_and_why() {
    use corpus_engine::filters::{build_filter_pipeline, ComposeMode, FilterConfig};
    let filters: Vec<FilterConfig> =
        vec![toml::from_str("type = \"field\"\nfield = \"court\"\nequals = \"scotus\"").unwrap()];
    let pipeline = build_filter_pipeline(&filters, ComposeMode::All, None).unwrap();
    for row in court_rows() {
        let doc = corpus_engine::extractors::ExtractedDoc {
            title: None,
            content: row["body"].as_str().unwrap().to_string(),
            url: None,
            source_id: row["id"].as_str().unwrap().to_string(),
            metadata: Some(row.clone()),
            source_file: None,
            embed_text: None,
            source: corpus_engine::extractors::DocSource::Record,
        };
        pipeline.accept(&doc);
    }
    let report = pipeline.report();
    assert_eq!((report.seen, report.kept), (6, 5), "{report:?}");
    assert!(
        report.to_string().contains("dropped 1 of 6"),
        "the report names the drop: {report}"
    );
}

#[test]
fn a_field_filter_with_no_test_does_not_load() {
    use corpus_engine::filters::{build_filter_pipeline, ComposeMode, FilterConfig};
    let filters: Vec<FilterConfig> =
        vec![toml::from_str("type = \"field\"\nfield = \"court\"").unwrap()];
    let err = match build_filter_pipeline(&filters, ComposeMode::All, None) {
        Err(e) => e,
        Ok(_) => panic!("a field filter that tests nothing keeps everything; refuse it"),
    };
    assert!(err.to_string().contains("equals"), "{err}");
}

// ─── A failed pull fails ─────────────────────────────────────────────────

#[tokio::test]
async fn a_documents_build_that_stores_nothing_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    // `tokens` is a list, as FiNER's are: no record has text.
    let source = jsonl(
        dir.path(),
        "tokens.jsonl",
        &[serde_json::json!({"id": 0, "tokens": ["Revenue", "rose"]})],
    );
    let err = documents(
        dir.path(),
        recipe(
            "zero-docs",
            "",
            &source,
            "type = \"jsonl\"\ncontent_field = \"tokens\"",
            "",
        ),
    )
    .await
    .expect_err("0 documents is a failed pull, not a built layer");
    let text = err.to_string();
    assert!(text.contains("0 documents"), "{text}");
    assert!(
        text.contains("1 record"),
        "the error says how many records were skipped: {text}"
    );
}

#[tokio::test]
async fn records_the_extractor_skips_are_counted() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mixed.jsonl");
    std::fs::write(
        &path,
        "{\"id\": \"a\", \"body\": \"Kept text.\"}\n\
         {\"id\": \"b\", \"body\": \"\"}\n\
         not json at all\n",
    )
    .unwrap();
    let (result, rows) = documents(dir.path(), recipe("skips", "", &path, JSONL, ""))
        .await
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        result.docs_skipped, 2,
        "an empty record and an unparseable line are counted"
    );
}

// ─── Document identity ───────────────────────────────────────────────────

#[tokio::test]
async fn a_numeric_jsonl_id_is_the_document_id() {
    let dir = tempfile::tempdir().unwrap();
    let source = jsonl(
        dir.path(),
        "issues.jsonl",
        &[
            serde_json::json!({"id": 1742, "body": "Issue one."}),
            serde_json::json!({"id": 1743, "body": "Issue two."}),
        ],
    );
    let (_, rows) = documents(dir.path(), recipe("numeric-id", "", &source, JSONL, ""))
        .await
        .unwrap();
    let mut ids: Vec<String> = rows.iter().map(|r| r.doc_id.clone()).collect();
    ids.sort();
    assert_eq!(ids, vec!["1742".to_string(), "1743".to_string()]);
}

#[tokio::test]
async fn a_record_keeps_the_name_of_the_file_it_came_from() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("filings");
    std::fs::create_dir_all(&folder).unwrap();
    jsonl(
        &folder,
        "3M_2018_10K.jsonl",
        &[serde_json::json!({"page": 0, "body": "3M first page."})],
    );
    jsonl(
        &folder,
        "AMD_2022_10K.jsonl",
        &[serde_json::json!({"page": 0, "body": "AMD first page."})],
    );
    let (_, rows) = documents(dir.path(), recipe("source-file", "", &folder, JSONL, ""))
        .await
        .unwrap();
    let mut files: Vec<String> = rows
        .iter()
        .map(|r| meta(r)["source_file"].as_str().unwrap_or("").to_string())
        .collect();
    files.sort();
    assert_eq!(files, vec!["3M_2018_10K.jsonl", "AMD_2022_10K.jsonl"]);
    let mut ids: Vec<String> = rows.iter().map(|r| r.doc_id.clone()).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(
        ids.len(),
        2,
        "two filings' pages are two documents: {ids:?}"
    );
}

fn parquet(path: &Path, columns: Vec<(&str, Arc<dyn arrow::array::Array>)>) {
    let fields: Vec<Field> = columns
        .iter()
        .map(|(n, a)| Field::new(*n, a.data_type().clone(), true))
        .collect();
    let schema = Arc::new(Schema::new(fields));
    let batch = RecordBatch::try_new(
        schema.clone(),
        columns.into_iter().map(|(_, a)| a).collect(),
    )
    .unwrap();
    let file = std::fs::File::create(path).unwrap();
    let mut writer = ArrowWriter::try_new(file, schema, None).unwrap();
    writer.write(&batch).unwrap();
    writer.close().unwrap();
}

/// Rows that share a label one after another are one document's parts (SEP's
/// sections, the scope fixture's paragraphs); the same label after another
/// label is another document, and gets its own id.
#[tokio::test]
async fn parquet_ids_do_not_collide_when_a_label_repeats() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cases.parquet");
    parquet(
        &path,
        vec![
            (
                "text",
                Arc::new(StringArray::from(vec![
                    "Smith, part one.",
                    "Smith, part two.",
                    "Jones.",
                    "Another case named Smith.",
                ])),
            ),
            (
                "name",
                Arc::new(StringArray::from(vec![
                    "United States v. Smith",
                    "United States v. Smith",
                    "United States v. Jones",
                    "United States v. Smith",
                ])),
            ),
        ],
    );
    let (_, rows) = documents(
        dir.path(),
        recipe(
            "parquet-ids",
            "",
            &path,
            "type = \"parquet\"\ncontent_column = \"text\"\nlabel_column = \"name\"",
            "",
        ),
    )
    .await
    .unwrap();
    let ids: Vec<(String, u32)> = rows.iter().map(|r| (r.doc_id.clone(), r.ordinal)).collect();
    assert_eq!(
        ids,
        vec![
            ("united-states-v-smith".to_string(), 0),
            ("united-states-v-smith".to_string(), 1),
            ("united-states-v-jones".to_string(), 0),
            ("united-states-v-smith~2".to_string(), 0),
        ],
        "a label that recurs after another is a second document"
    );
}

// ─── csv and parquet keep other columns ──────────────────────────────────

#[tokio::test]
async fn csv_keeps_its_other_columns_as_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("scdb.csv");
    std::fs::write(
        &path,
        "caseId,caseName,usCite,majVotes\n1946-001,HALLIBURTON OIL WELL CO. v. WALKER,329 U.S. 1,8\n",
    )
    .unwrap();
    let (_, rows) = documents(
        dir.path(),
        recipe(
            "csv-meta",
            "",
            &path,
            "type = \"csv\"\ncontent_column = \"caseName\"",
            "",
        ),
    )
    .await
    .unwrap();
    assert_eq!(rows.len(), 1);
    let m = meta(&rows[0]);
    assert_eq!(m["usCite"], "329 U.S. 1", "{m}");
    assert_eq!(m["majVotes"], "8", "{m}");
    assert!(m.get("caseName").is_none(), "the text is not repeated: {m}");
}

#[tokio::test]
async fn parquet_keeps_its_other_columns_as_metadata_and_a_list_of_strings() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("opinions.parquet");
    let mut cites = ListBuilder::new(StringBuilder::new());
    cites.values().append_value("347 U.S. 483");
    cites.append(true);
    parquet(
        &path,
        vec![
            ("text", Arc::new(StringArray::from(vec!["The opinion."]))),
            ("court_id", Arc::new(StringArray::from(vec!["scotus"]))),
            (
                "date_filed",
                Arc::new(arrow::array::Int64Array::from(vec![1954])),
            ),
            ("citations", Arc::new(cites.finish())),
        ],
    );
    let (_, rows) = documents(
        dir.path(),
        recipe(
            "parquet-meta",
            "",
            &path,
            "type = \"parquet\"\ncontent_column = \"text\"",
            "",
        ),
    )
    .await
    .unwrap();
    let m = meta(&rows[0]);
    assert_eq!(m["court_id"], "scotus", "{m}");
    assert_eq!(m["date_filed"], 1954, "{m}");
    assert_eq!(m["citations"], serde_json::json!(["347 U.S. 483"]), "{m}");
}

// ─── A single-member zip ─────────────────────────────────────────────────

#[tokio::test]
async fn a_zip_with_one_member_is_read_by_the_extractor_of_its_member() {
    use std::io::Write;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("utterances.zip");
    let file = std::fs::File::create(&path).unwrap();
    let mut zip = zip::ZipWriter::new(file);
    zip.start_file("utterances.jsonl", zip::write::SimpleFileOptions::default())
        .unwrap();
    zip.write_all(b"{\"id\": \"u1\", \"body\": \"MR. SMITH: May it please the Court.\"}\n")
        .unwrap();
    zip.finish().unwrap();
    let (_, rows) = documents(dir.path(), recipe("zip-one", "", &path, JSONL, ""))
        .await
        .unwrap();
    assert_eq!(rows.len(), 1, "the member's one record");
    assert_eq!(rows[0].doc_id, "u1");
}

// ─── The recipe-format Additions of 2026-11-07, second batch ─────────────
//
// The operator approved three more (docs/OPEN_LAYERS.md §10.1): a content
// template on jsonl, csv and parquet; `explode` on parquet, one document per
// element of a list of structs; and `[acquire] member`, one named member of a
// zip of several. And a Fill: `validate` reads a jsonl file's first records,
// so a content field that is a list (FiNER's `tokens`) is refused before
// install reads the whole file.

/// A recipe whose `[acquire]` carries `acquire_extra` lines after its path.
fn recipe_acquiring(id: &str, source: &Path, acquire_extra: &str, extract: &str) -> Recipe {
    let toml = format!(
        "[corpus]\nid = \"{id}\"\nname = \"Formats\"\nlicense = \"CC0-1.0\"\n\n\
         [acquire]\ntype = \"local_file\"\npath = \"{}\"\n{acquire_extra}\n\n[extract]\n{extract}\n\n\
         [chunk]\ntype = \"paragraph\"\nmax_chars = 2048\noverlap_chars = 0\n\n\
         [index]\nembedding_dimensions = 8\n",
        source.display()
    );
    Recipe::from_toml(&toml).unwrap_or_else(|e| panic!("recipe loads: {e}\n{toml}"))
}

/// What `install` and `validate` would refuse of `extract` over `source`. A
/// recipe that does not load is its refusal, so a test written before a key
/// exists fails on the refusal it expects, not on a panic.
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

fn texts(rows: &[DocumentRow]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = rows
        .iter()
        .map(|r| (r.doc_id.clone(), r.text.clone()))
        .collect();
    out.sort();
    out
}

fn facts() -> Vec<serde_json::Value> {
    vec![
        serde_json::json!({"id": "f1", "entity": "Acme Corp", "tag": "Revenues", "val": 1200, "unit": "USD", "tokens": ["Revenue", "rose", "5", "%"]}),
        serde_json::json!({"id": "f2", "entity": "Acme Corp", "tag": "Assets", "val": 9, "tokens": ["No", "unit"]}),
        serde_json::json!({"id": "f3", "entity": "Beta Inc", "tag": "Assets", "val": 3, "unit": null, "tokens": ["Null", "unit"]}),
    ]
}

const FACT_TEMPLATE: &str = "{entity} reported {tag} = {val} {unit}: {tokens}";

// Addition 3: a content template.

#[tokio::test]
async fn a_content_template_renders_a_jsonl_record_and_joins_a_list_of_strings() {
    let dir = tempfile::tempdir().unwrap();
    let source = jsonl(dir.path(), "facts.jsonl", &facts());
    let r = recipe_acquiring(
        "template-jsonl",
        &source,
        "",
        &format!("type = \"jsonl\"\ncontent_template = \"{FACT_TEMPLATE}\""),
    );
    let (result, rows) = documents(dir.path(), r).await.unwrap();
    assert_eq!(
        texts(&rows),
        vec![(
            "f1".to_string(),
            "Acme Corp reported Revenues = 1200 USD: Revenue rose 5 %".to_string()
        )],
        "the record rendered, its list of strings joined by one space"
    );
    assert_eq!(
        result.docs_skipped, 2,
        "a missing and a null `unit` are skips, not empty text"
    );
}

#[tokio::test]
async fn a_template_field_missing_from_every_record_is_named_in_the_failure() {
    let dir = tempfile::tempdir().unwrap();
    let source = jsonl(dir.path(), "facts.jsonl", &facts()[1..]);
    let r = recipe_acquiring(
        "template-missing",
        &source,
        "",
        &format!("type = \"jsonl\"\ncontent_template = \"{FACT_TEMPLATE}\""),
    );
    let err = documents(dir.path(), r)
        .await
        .expect_err("every record lacks `unit`");
    let text = err.to_string();
    assert!(
        text.contains("`unit`") && text.contains("missing or null"),
        "the skip reason names the field: {text}"
    );
}

#[tokio::test]
async fn a_content_template_renders_csv_and_parquet_rows() {
    let dir = tempfile::tempdir().unwrap();
    let csv = dir.path().join("facts.csv");
    std::fs::write(
        &csv,
        "entity,tag,val,unit\nAcme Corp,Revenues,1200,USD\nBeta Inc,Assets,3,\n",
    )
    .unwrap();
    let (result, rows) = documents(
        dir.path(),
        recipe_acquiring(
            "template-csv",
            &csv,
            "",
            "type = \"csv\"\ncontent_template = \"{entity}: {tag} {val} {unit}\"",
        ),
    )
    .await
    .unwrap();
    let rendered: Vec<String> = rows.iter().map(|r| r.text.clone()).collect();
    assert_eq!(rendered, vec!["Acme Corp: Revenues 1200 USD".to_string()]);
    assert_eq!(result.docs_skipped, 1, "an empty cell is a missing field");

    let pq = dir.path().join("facts.parquet");
    let mut tokens = ListBuilder::new(StringBuilder::new());
    tokens.values().append_value("Revenue");
    tokens.values().append_value("rose");
    tokens.append(true);
    parquet(
        &pq,
        vec![
            ("entity", Arc::new(StringArray::from(vec!["Acme Corp"]))),
            ("val", Arc::new(arrow::array::Int64Array::from(vec![1200]))),
            ("tokens", Arc::new(tokens.finish())),
        ],
    );
    let (_, rows) = documents(
        dir.path(),
        recipe_acquiring(
            "template-parquet",
            &pq,
            "",
            "type = \"parquet\"\ncontent_template = \"{entity} {val}: {tokens}\"",
        ),
    )
    .await
    .unwrap();
    let rendered: Vec<String> = rows.iter().map(|r| r.text.clone()).collect();
    assert_eq!(rendered, vec!["Acme Corp 1200: Revenue rose".to_string()]);
}

#[test]
fn a_content_template_beside_a_content_field_or_neither_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let source = jsonl(dir.path(), "facts.jsonl", &facts());
    let csv = dir.path().join("facts.csv");
    std::fs::write(&csv, "entity,tag\nAcme Corp,Revenues\n").unwrap();
    let cases: Vec<(&str, &Path, String, &str)> = vec![
        (
            "jsonl both",
            &source,
            "type = \"jsonl\"\ncontent_field = \"tag\"\ncontent_template = \"{tag}\"".into(),
            "not both",
        ),
        (
            "csv both",
            &csv,
            "type = \"csv\"\ncontent_column = \"tag\"\ncontent_template = \"{tag}\"".into(),
            "not both",
        ),
        (
            "csv neither",
            &csv,
            "type = \"csv\"".into(),
            "content_column or content_template",
        ),
        (
            "unclosed",
            &csv,
            "type = \"csv\"\ncontent_template = \"{entity\"".into(),
            "content_template",
        ),
        (
            "csv column absent",
            &csv,
            "type = \"csv\"\ncontent_template = \"{entity} filed {filed}\"".into(),
            "`filed`",
        ),
    ];
    for (name, source, extract, reason) in cases {
        let refused = refusals_of(dir.path(), source, "", &extract);
        assert!(
            refused.iter().any(|r| r.contains(reason)),
            "{name}: refused naming `{reason}`: {refused:?}"
        );
    }
    let fine = refusals_of(
        dir.path(),
        &csv,
        "",
        "type = \"csv\"\ncontent_template = \"{entity}: {tag}\"",
    );
    assert!(fine.is_empty(), "{fine:?}");
}

// Addition 4: explode a list column on parquet.

/// Four cases as cold-cases holds them: `opinions` a list of structs. Brown
/// has three opinions, a second case of the same name follows it with one,
/// Roe's one opinion has no text, and the last case has none.
fn opinions_parquet(path: &Path) {
    use arrow::array::{Array, ArrayRef, ListArray, StructArray};
    use arrow::buffer::OffsetBuffer;
    let author: ArrayRef = Arc::new(StringArray::from(vec![
        Some("Warren"),
        Some("Black"),
        None,
        Some("Reed"),
        Some("Burger"),
    ]));
    let kind: ArrayRef = Arc::new(StringArray::from(vec![
        "majority",
        "dissent",
        "concurrence",
        "majority",
        "majority",
    ]));
    let text: ArrayRef = Arc::new(StringArray::from(vec![
        Some("Separate educational facilities are inherently unequal."),
        Some("I dissent."),
        Some("I concur."),
        Some("A second case called Brown."),
        None,
    ]));
    let fields = vec![
        Field::new("author_str", DataType::Utf8, true),
        Field::new("type", DataType::Utf8, true),
        Field::new("opinion_text", DataType::Utf8, true),
    ];
    let elements = StructArray::new(fields.into(), vec![author, kind, text], None);
    let item = Arc::new(Field::new("item", elements.data_type().clone(), true));
    let offsets = OffsetBuffer::new(vec![0i32, 3, 4, 5, 5].into());
    let opinions = ListArray::new(item, offsets, Arc::new(elements), None);
    let mut cites = ListBuilder::new(StringBuilder::new());
    for c in ["347 U.S. 483", "349 U.S. 294", "410 U.S. 113", "1 U.S. 1"] {
        cites.values().append_value(c);
        cites.append(true);
    }
    parquet(
        path,
        vec![
            (
                "case_name",
                Arc::new(StringArray::from(vec![
                    "Brown v. Board of Education",
                    "Brown v. Board of Education",
                    "Roe v. Wade",
                    "An order with no opinion",
                ])),
            ),
            (
                "court_full_name",
                Arc::new(StringArray::from(vec!["scotus"; 4])),
            ),
            ("citations", Arc::new(cites.finish())),
            ("opinions", Arc::new(opinions)),
        ],
    );
}

#[tokio::test]
async fn explode_makes_one_document_per_opinion_with_who_wrote_it_and_its_kind() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cases.parquet");
    opinions_parquet(&path);
    let (result, rows) = documents(
        dir.path(),
        recipe_acquiring(
            "explode",
            &path,
            "",
            "type = \"parquet\"\nexplode = \"opinions\"\ncontent_column = \"opinion_text\"\n\
             label_column = \"case_name\"",
        ),
    )
    .await
    .unwrap();
    let ids: Vec<String> = texts(&rows).into_iter().map(|(id, _)| id).collect();
    assert_eq!(
        ids,
        vec![
            "brown-v-board-of-education:0",
            "brown-v-board-of-education:1",
            "brown-v-board-of-education:2",
            "brown-v-board-of-education~2:0",
        ],
        "the parent's id and the element's index; a second case of one name is its own parent"
    );
    assert_eq!(
        result.docs_skipped, 2,
        "Roe's opinion with no text and the case with no opinion are counted"
    );
    let first = rows
        .iter()
        .find(|r| r.doc_id == "brown-v-board-of-education:0")
        .unwrap();
    assert_eq!(
        first.text,
        "Separate educational facilities are inherently unequal."
    );
    assert_eq!(first.title.as_deref(), Some("Brown v. Board of Education"));
    let m = meta(first);
    assert_eq!(m["author_str"], "Warren", "{m}");
    assert_eq!(m["type"], "majority", "{m}");
    assert_eq!(m["court_full_name"], "scotus", "{m}");
    assert_eq!(m["citations"], serde_json::json!(["347 U.S. 483"]), "{m}");
    assert!(
        m.get("opinion_text").is_none(),
        "the text is not repeated: {m}"
    );
    assert!(m.get("opinions").is_none(), "the list is not repeated: {m}");
    let third = rows
        .iter()
        .find(|r| r.doc_id == "brown-v-board-of-education:2")
        .unwrap();
    assert!(
        meta(third).get("author_str").is_none(),
        "a null element field is left out"
    );
}

#[tokio::test]
async fn an_exploded_element_renders_through_a_content_template() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cases.parquet");
    opinions_parquet(&path);
    let (result, rows) = documents(
        dir.path(),
        recipe_acquiring(
            "explode-template",
            &path,
            "",
            "type = \"parquet\"\nexplode = \"opinions\"\nlabel_column = \"case_name\"\n\
             content_template = \"{case_name}, {type} by {author_str}: {opinion_text}\"",
        ),
    )
    .await
    .unwrap();
    assert_eq!(
        texts(&rows),
        vec![
            (
                "brown-v-board-of-education:0".to_string(),
                "Brown v. Board of Education, majority by Warren: Separate educational \
                 facilities are inherently unequal."
                    .to_string()
            ),
            (
                "brown-v-board-of-education:1".to_string(),
                "Brown v. Board of Education, dissent by Black: I dissent.".to_string()
            ),
            (
                "brown-v-board-of-education~2:0".to_string(),
                "Brown v. Board of Education, majority by Reed: A second case called Brown."
                    .to_string()
            ),
        ]
    );
    assert_eq!(
        result.docs_skipped, 3,
        "no author, no text, no opinion: each a skip"
    );
}

#[test]
fn explode_is_refused_on_a_column_that_is_not_a_list_of_structs_or_a_field_it_lacks() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cases.parquet");
    opinions_parquet(&path);
    let cases = [
        (
            "type = \"parquet\"\nexplode = \"court_full_name\"\ncontent_column = \"opinion_text\"",
            "not a list of structs",
        ),
        (
            "type = \"parquet\"\nexplode = \"citations\"\ncontent_column = \"opinion_text\"",
            "not a list of structs",
        ),
        (
            "type = \"parquet\"\nexplode = \"opinions\"\ncontent_column = \"opinion_body\"",
            "opinion_body",
        ),
        (
            "type = \"parquet\"\nexplode = \"absent\"\ncontent_column = \"opinion_text\"",
            "absent",
        ),
        (
            "type = \"parquet\"\nexplode = \"opinions\"\ncontent_template = \"{type} by {judge}\"",
            "`judge`",
        ),
    ];
    for (extract, reason) in cases {
        let refused = refusals_of(dir.path(), &path, "", extract);
        assert!(
            refused.iter().any(|r| r.contains(reason)),
            "{extract}: refused naming `{reason}`: {refused:?}"
        );
    }
    let fine = refusals_of(
        dir.path(),
        &path,
        "",
        "type = \"parquet\"\nexplode = \"opinions\"\ncontent_column = \"opinion_text\"",
    );
    assert!(fine.is_empty(), "{fine:?}");
}

// Addition 5: a zip member.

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

fn finer_zip(dir: &Path) -> PathBuf {
    let path = dir.join("finer139.zip");
    zip_of(
        &path,
        &[
            ("train.jsonl", "{\"id\": \"tr1\", \"body\": \"Train one.\"}\n{\"id\": \"tr2\", \"body\": \"Train two.\"}\n"),
            ("test.jsonl", "{\"id\": \"te1\", \"body\": \"Test one.\"}\n"),
            ("__MACOSX/._train.jsonl", "resource fork"),
        ],
    );
    path
}

#[tokio::test]
async fn a_named_member_of_a_zip_of_several_is_read() {
    let dir = tempfile::tempdir().unwrap();
    let path = finer_zip(dir.path());
    let (_, rows) = documents(
        dir.path(),
        recipe_acquiring("member", &path, "member = \"test.jsonl\"", JSONL),
    )
    .await
    .unwrap();
    let ids: Vec<String> = rows.iter().map(|r| r.doc_id.clone()).collect();
    assert_eq!(ids, vec!["te1".to_string()], "only the named member");

    // A member inside a folder is named by its path, or by its file name
    // when that is unique (ConvoKit's `supreme-corpus/utterances.jsonl`).
    let nested = dir.path().join("supreme-corpus.zip");
    zip_of(
        &nested,
        &[
            ("supreme-corpus/", ""),
            (
                "supreme-corpus/utterances.jsonl",
                "{\"id\": \"u1\", \"body\": \"May it please the Court.\"}\n",
            ),
            (
                "supreme-corpus/info.parsed.jsonl",
                "{\"id\": \"p1\", \"body\": \"Parsed.\"}\n",
            ),
        ],
    );
    let (_, rows) = documents(
        dir.path(),
        recipe_acquiring(
            "member-nested",
            &nested,
            "member = \"utterances.jsonl\"",
            JSONL,
        ),
    )
    .await
    .unwrap();
    let ids: Vec<String> = rows.iter().map(|r| r.doc_id.clone()).collect();
    assert_eq!(ids, vec!["u1".to_string()]);
}

#[tokio::test]
async fn an_unknown_member_is_refused_naming_the_members_present() {
    let dir = tempfile::tempdir().unwrap();
    let path = finer_zip(dir.path());
    let refused = refusals_of(dir.path(), &path, "member = \"valid.jsonl\"", JSONL);
    assert!(
        refused.iter().any(|r| r.contains("valid.jsonl")
            && r.contains("train.jsonl")
            && r.contains("test.jsonl")
            && !r.contains("__MACOSX")),
        "validate names the members present: {refused:?}"
    );
    let err = documents(
        dir.path(),
        recipe_acquiring("member-unknown", &path, "member = \"valid.jsonl\"", JSONL),
    )
    .await
    .expect_err("install refuses an unknown member too");
    assert!(err.to_string().contains("train.jsonl"), "{err}");

    let plain = jsonl(dir.path(), "plain.jsonl", &facts());
    let refused = refusals_of(dir.path(), &plain, "member = \"test.jsonl\"", JSONL);
    assert!(
        refused.iter().any(|r| r.contains("not a zip")),
        "a member of a file that is no zip: {refused:?}"
    );
}

// The Fill: validate sees a jsonl content field that is a list.

#[test]
fn validate_refuses_a_jsonl_content_field_that_is_a_list_in_the_first_records() {
    let dir = tempfile::tempdir().unwrap();
    let source = jsonl(
        dir.path(),
        "finer.jsonl",
        &[
            serde_json::json!({"id": 0, "tokens": ["Revenue", "rose"], "ner_tags": [0, 0]}),
            serde_json::json!({"id": 1, "tokens": ["Assets", "fell"], "ner_tags": [0, 0]}),
        ],
    );
    let refused = refusals_of(
        dir.path(),
        &source,
        "",
        "type = \"jsonl\"\ncontent_field = \"tokens\"",
    );
    assert!(
        refused
            .iter()
            .any(|r| r.contains("`tokens`") && r.contains("list")),
        "{refused:?}"
    );
    let fine = refusals_of(
        dir.path(),
        &source,
        "",
        "type = \"jsonl\"\ncontent_template = \"{tokens}\"",
    );
    assert!(fine.is_empty(), "the template reads the list: {fine:?}");
}
