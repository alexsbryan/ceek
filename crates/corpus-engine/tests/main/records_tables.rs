// SPDX-License-Identifier: AGPL-3.0-or-later
//! The fourth batch's Additions (2026-11-07; quality/evidence-studies/
//! RECIPES.md, docs/OPEN_LAYERS.md §10.1), each watched failing on the code
//! before it:
//!
//! - `[[records.table]]`: typed rows read straight from a file of their own,
//!   no document made of them, at `records/<name>.parquet` (SCDB's votes, one
//!   row a justice's vote in a case; the SEC mirror's 122M facts);
//! - `sha256` on `[acquire]` `local_file` and `bulk_download`, and on a
//!   table: the file the recipe reads is the one it names, or it is refused.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow::array::{ArrayRef, Int64Array, StringArray};
use arrow::datatypes::{Field, Schema};
use arrow::record_batch::RecordBatch;
use corpus_engine::records::{query, query_table, Query, Test, Typed};
use corpus_engine::{BuildUntil, CorpusEngine, CorpusSpec, Recipe};
use corpus_index::types::EmbedFn;
use parquet::arrow::ArrowWriter;
use sha2::Digest;

fn engine(dir: &Path) -> CorpusEngine {
    let embed: EmbedFn = Arc::new(|_text: &str| Box::pin(async { Ok(vec![0.5f32; 8]) }));
    CorpusEngine::new(dir.join("recipes"), dir.join("indexes"), embed)
        .with_embedding_model("test-mock")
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

async fn build(dir: &Path, toml: &str) -> corpus_engine::Result<PathBuf> {
    let recipe = Recipe::from_toml(toml).unwrap_or_else(|e| panic!("loads: {e}\n{toml}"));
    let id = recipe.corpus.id.clone();
    let engine = engine(dir);
    engine
        .ingest_until(
            &CorpusSpec::Inline(Box::new(recipe)),
            None,
            Some(BuildUntil::Documents),
        )
        .await?;
    Ok(partition(engine.index_dir(), &id))
}

fn hex_of(bytes: &[u8]) -> String {
    sha2::Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn sha256_of(path: &Path) -> String {
    hex_of(&std::fs::read(path).unwrap())
}

/// SCDB's two files, small: cases (one row each) and votes (one row a
/// justice's vote), the votes as the one CSV in a zip, as SCDB ships it.
fn scdb(dir: &Path) -> (PathBuf, PathBuf) {
    let cases = dir.join("cases.csv");
    std::fs::write(
        &cases,
        "caseId,caseName,term,majVotes,minVotes\n\
         1991-001,Roe v. Doe,1991,5,4\n\
         1991-002,Smith v. Jones,1991,9,0\n",
    )
    .unwrap();
    let votes = dir.join("votes.csv.zip");
    let mut z = zip::ZipWriter::new(std::fs::File::create(&votes).unwrap());
    z.start_file("votes.csv", zip::write::SimpleFileOptions::default())
        .unwrap();
    let mut csv = String::from("caseId,justiceName,vote,majority\n");
    for (i, j) in ["A", "B", "C", "D", "E", "F", "G", "H", "I"]
        .iter()
        .enumerate()
    {
        // Case 1 is 5-4: the first five in the majority (2), the rest not (1).
        csv.push_str(&format!(
            "1991-001,{j},{},{}\n",
            i % 2 + 1,
            if i < 5 { 2 } else { 1 }
        ));
        csv.push_str(&format!("1991-002,{j},1,2\n"));
    }
    csv.push_str("1991-002,X,,\n"); // no vote recorded: null, counted absent
    z.write_all(csv.as_bytes()).unwrap();
    z.finish().unwrap();
    (cases, votes)
}

fn scdb_recipe(cases: &Path, acquire_extra: &str, table: &str) -> String {
    format!(
        "[corpus]\nid = \"scdb\"\nname = \"SCDB\"\nlicense = \"\"\n\n\
         [acquire]\ntype = \"local_file\"\npath = \"{}\"\n{acquire_extra}\n\n\
         [extract]\ntype = \"csv\"\ncontent_column = \"caseName\"\ntitle_column = \"caseId\"\n\n\
         [chunk]\ntype = \"passthrough\"\n\n[index]\nembedding_dimensions = 8\n\n\
         [records]\n\
         [[records.column]]\nname = \"caseId\"\nfrom = \"caseId\"\ntype = \"string\"\n\
         [[records.column]]\nname = \"majVotes\"\nfrom = \"majVotes\"\ntype = \"int\"\n\
         [[records.column]]\nname = \"minVotes\"\nfrom = \"minVotes\"\ntype = \"int\"\n\
         {table}",
        cases.display()
    )
}

fn votes_table(path: &Path, extra: &str) -> String {
    format!(
        "\n[[records.table]]\nname = \"votes\"\npath = \"{}\"\n{extra}\n\
         [[records.table.column]]\nname = \"caseId\"\nfrom = \"caseId\"\ntype = \"string\"\n\
         [[records.table.column]]\nname = \"justice\"\nfrom = \"justiceName\"\ntype = \"string\"\n\
         [[records.table.column]]\nname = \"vote\"\nfrom = \"vote\"\ntype = \"int\"\n\
         [[records.table.column]]\nname = \"majority\"\nfrom = \"majority\"\ntype = \"int\"\n",
        path.display()
    )
}

#[tokio::test]
async fn votes_are_a_table_of_their_own_beside_the_case_records() {
    let dir = tempfile::tempdir().unwrap();
    let (cases, votes) = scdb(dir.path());
    let p = build(
        dir.path(),
        &scdb_recipe(&cases, "", &votes_table(&votes, "")),
    )
    .await
    .expect("cases and votes");
    // The cases are documents and records, one row each.
    let cases = query(&p, &Query::default()).unwrap();
    assert_eq!(cases.rows.len(), 2);
    // The votes are rows of their own: 19, no document made of them.
    assert!(p.join("records").join("votes.parquet").is_file());
    let all = query_table(&p, "votes", &Query::default()).unwrap();
    assert_eq!(all.columns, ["caseId", "justice", "vote", "majority"]);
    assert_eq!(all.rows.len(), 19);
    // The 5-4 split of case 1, from the votes.
    let split = query_table(
        &p,
        "votes",
        &Query {
            tests: vec![Test::Equals("caseId".into(), "1991-001".into())],
            group_by: Some("majority".into()),
            sum: None,
        },
    )
    .unwrap();
    assert_eq!(
        split.rows,
        vec![
            vec![Typed::Str("1".into()), Typed::Int(4)],
            vec![Typed::Str("2".into()), Typed::Int(5)],
        ]
    );
    // The justice with no vote recorded is a null, not a zero.
    let x = query_table(
        &p,
        "votes",
        &Query {
            tests: vec![Test::Equals("justice".into(), "X".into())],
            ..Query::default()
        },
    )
    .unwrap();
    assert_eq!(x.rows[0][2], Typed::Null);
    // A table the records lack is named, with those they have.
    let err = query_table(&p, "ballots", &Query::default()).unwrap_err();
    assert!(err.to_string().contains("votes"), "{err}");
}

/// A table that names no columns takes `[records]`' own (the SEC mirror's
/// files share the one fact shape).
#[tokio::test]
async fn a_table_with_no_columns_takes_the_records_columns() {
    let dir = tempfile::tempdir().unwrap();
    let (cases, _) = scdb(dir.path());
    let more = dir.path().join("more.csv");
    std::fs::write(
        &more,
        "caseId,caseName,majVotes,minVotes\n2001-001,A v. B,6,3\n",
    )
    .unwrap();
    let table = format!(
        "\n[[records.table]]\nname = \"more\"\npath = \"{}\"\n",
        more.display()
    );
    let p = build(dir.path(), &scdb_recipe(&cases, "", &table))
        .await
        .unwrap();
    let more = query_table(&p, "more", &Query::default()).unwrap();
    assert_eq!(more.columns, ["caseId", "majVotes", "minVotes"]);
    assert_eq!(
        more.rows,
        vec![vec![
            Typed::Str("2001-001".into()),
            Typed::Int(6),
            Typed::Int(3)
        ]]
    );
}

/// A parquet table, read by its columns, with a pattern.
#[tokio::test]
async fn a_parquet_table_is_read_by_its_columns() {
    let dir = tempfile::tempdir().unwrap();
    let (cases, _) = scdb(dir.path());
    let facts = dir.path().join("facts.parquet");
    let cols: Vec<(&str, ArrayRef)> = vec![
        (
            "source_folder",
            Arc::new(StringArray::from(vec![
                "CIK0000002488_AMD",
                "CIK0000000320_APPLE",
            ])),
        ),
        ("fy", Arc::new(Int64Array::from(vec![Some(2013), None]))),
        // A column of no type, all null (Facts_IfrsFull's `label`).
        ("label", Arc::new(arrow::array::NullArray::new(2))),
    ];
    let schema = Arc::new(Schema::new(
        cols.iter()
            .map(|(n, a)| Field::new(*n, a.data_type().clone(), true))
            .collect::<Vec<_>>(),
    ));
    let batch =
        RecordBatch::try_new(schema.clone(), cols.into_iter().map(|(_, a)| a).collect()).unwrap();
    let mut w = ArrowWriter::try_new(std::fs::File::create(&facts).unwrap(), schema, None).unwrap();
    w.write(&batch).unwrap();
    w.close().unwrap();
    let table = format!(
        "\n[[records.table]]\nname = \"facts\"\npath = \"{}\"\nsha256 = \"{}\"\n\
         [[records.table.column]]\nname = \"cik\"\nfrom = \"source_folder\"\ntype = \"int\"\npattern = \"^CIK(\\\\d+)_\"\n\
         [[records.table.column]]\nname = \"fy\"\nfrom = \"fy\"\ntype = \"int\"\n\
         [[records.table.column]]\nname = \"label\"\nfrom = \"label\"\ntype = \"string\"\n",
        facts.display(),
        sha256_of(&facts)
    );
    let p = build(dir.path(), &scdb_recipe(&cases, "", &table))
        .await
        .unwrap();
    let rows = query_table(&p, "facts", &Query::default()).unwrap().rows;
    assert_eq!(
        rows,
        vec![
            vec![Typed::Int(2488), Typed::Int(2013), Typed::Null],
            vec![Typed::Int(320), Typed::Null, Typed::Null]
        ]
    );
    // An all-null column is counted absent, not present and unreadable.
    let recipe = Recipe::from_toml(&scdb_recipe(&cases, "", &table)).unwrap();
    let out = tempfile::tempdir().unwrap();
    let reports = corpus_engine::records::build_tables(
        out.path(),
        recipe.records.as_ref().unwrap(),
        out.path(),
        "scdb",
    )
    .await
    .unwrap();
    let label = &reports[0].1.columns[2];
    assert_eq!(
        label,
        &("label".to_string(), 0, 2, 0),
        "read, absent, unreadable"
    );
}

#[tokio::test]
async fn a_file_that_is_not_the_one_pinned_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let (cases, votes) = scdb(dir.path());
    let wrong = "0".repeat(64);
    // The source the acquirer reads.
    let pinned = format!("sha256 = \"{}\"", sha256_of(&cases));
    build(dir.path(), &scdb_recipe(&cases, &pinned, ""))
        .await
        .expect("the pinned file is read");
    let err = build(
        dir.path(),
        &scdb_recipe(&cases, &format!("sha256 = \"{wrong}\""), ""),
    )
    .await
    .unwrap_err()
    .to_string();
    assert!(
        err.contains(&wrong) && err.contains(&sha256_of(&cases)),
        "{err}"
    );
    // A table's file.
    let err = build(
        dir.path(),
        &scdb_recipe(
            &cases,
            "",
            &votes_table(&votes, &format!("sha256 = \"{wrong}\"")),
        ),
    )
    .await
    .unwrap_err()
    .to_string();
    assert!(
        err.contains(&wrong) && err.contains(&sha256_of(&votes)),
        "{err}"
    );
}

/// `validate` refuses what the build would: a table it cannot build, and a
/// local file that is not the one pinned.
#[test]
fn a_table_that_cannot_be_built_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let (cases, votes) = scdb(dir.path());
    let v = votes.display();
    for (extra, why) in [
        (
            format!("\n[[records.table]]\nname = \"records\"\npath = \"{v}\"\n"),
            "not `records`, which is the documents' own",
        ),
        (
            votes_table(&votes, "sha256 = \"abc\""),
            "is not a SHA-256 (64 hex digits)",
        ),
        (
            format!("{}{}", votes_table(&votes, ""), votes_table(&votes, "")),
            "named twice",
        ),
        (
            "\n[[records.table]]\nname = \"votes\"\n".to_string(),
            "one of `path` and `url`",
        ),
        (
            format!(
                "\n[[records.table]]\nname = \"votes\"\npath = \"{v}\"\nurl = \"http://x/v.csv\"\n"
            ),
            "one of `path` and `url`",
        ),
        (
            votes_table(&votes, "").replace("from = \"justiceName\"", "from = \"justice_name\""),
            "justiceName",
        ),
        (
            votes_table(&dir.path().join("nowhere.csv"), ""),
            "nowhere.csv",
        ),
        (
            votes_table(&votes, &format!("sha256 = \"{}\"", "1".repeat(64))),
            &"1".repeat(64),
        ),
    ] {
        let toml = scdb_recipe(&cases, "", &extra);
        let refused = match Recipe::from_toml(&toml) {
            Ok(r) => engine(dir.path()).refusals(&r),
            Err(e) => vec![format!("does not load: {e}")],
        };
        assert!(
            refused.iter().any(|r| r.contains(why)),
            "{why}: {refused:?}"
        );
    }
    let toml = scdb_recipe(&cases, &format!("sha256 = \"{}\"", "2".repeat(64)), "");
    let refused = engine(dir.path()).refusals(&Recipe::from_toml(&toml).unwrap());
    assert!(
        refused.iter().any(|r| r.contains(&"2".repeat(64))),
        "{refused:?}"
    );
}

/// A downloaded file is checked as a local one is.
#[tokio::test]
async fn a_download_that_is_not_the_one_pinned_is_refused() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};
    let server = MockServer::start().await;
    let body = b"caseId,caseName\n1,A v. B\n".to_vec();
    Mock::given(method("GET"))
        .and(path("/cases.csv"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(body.clone()))
        .mount(&server)
        .await;
    let good = hex_of(&body);
    let toml = |pin: &str| {
        format!(
            "[corpus]\nid = \"dl\"\nname = \"dl\"\nlicense = \"\"\n\n\
             [acquire]\ntype = \"bulk_download\"\nurl = \"{}/cases.csv\"\nsha256 = \"{pin}\"\n\n\
             [extract]\ntype = \"csv\"\ncontent_column = \"caseName\"\n\n\
             [chunk]\ntype = \"passthrough\"\n\n[index]\nembedding_dimensions = 8\n",
            server.uri()
        )
    };
    let dir = tempfile::tempdir().unwrap();
    let err = build(dir.path(), &toml(&"3".repeat(64)))
        .await
        .unwrap_err()
        .to_string();
    assert!(
        err.contains(&"3".repeat(64)) && err.contains(&good),
        "{err}"
    );
    let dir = tempfile::tempdir().unwrap();
    build(dir.path(), &toml(&good))
        .await
        .expect("the pinned download");
}
