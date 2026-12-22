use ceek_corpus::{Recipe, Store};
use corpus_protocol::{Custody, Query, Read, Status};
use std::{fs, path::Path};

fn recipe(split_headings: bool) -> Recipe {
    serde_json::from_value(serde_json::json!({
        "corpus": "synthetic-jsonl",
        "scope": "Synthetic prepared records",
        "custody": "Personal",
        "split_headings": split_headings,
        "ontology": {
            "fields": { "record.note": "Many" }
        },
        "rules": [
            {
                "field": "record.note",
                "pattern": "note (?<value>[a-z]+)",
                "subject": "record"
            }
        ]
    }))
    .unwrap()
}

fn write(path: &Path, body: &str) {
    fs::write(path, body).unwrap();
}

#[test]
fn jsonl_builds_records_and_reopens_original_bytes_after_reinstall() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("prepared.jsonl");
    write(
        &source,
        concat!(
            r#"{"id":"b","content":"Second note beta","url":"https://example.test/b","kind":"speech","count":2,"flag":true,"big":18446744073709551615,"low":-5}"#,
            "\n",
            r#"{"id":"a","content":"First note alpha","url":"https://example.test/a","kind":"trade","count":1,"flag":false,"title":"Alpha"}"#,
            "\n"
        ),
    );
    let recipe = recipe(false);
    let docs = recipe.sources(&source).unwrap();
    assert_eq!(docs.len(), 2);
    assert_eq!(docs[0].id, "a");
    assert_eq!(docs[1].id, "b");
    assert_eq!(docs[0].text, "First note alpha");
    assert_eq!(docs[0].origin, "https://example.test/a");
    assert_eq!(docs[0].custody, Custody::Personal);
    assert_eq!(
        docs[0].metadata.get("kind").map(String::as_str),
        Some("trade")
    );
    assert_eq!(docs[0].metadata.get("count").map(String::as_str), Some("1"));
    assert_eq!(
        docs[0].metadata.get("flag").map(String::as_str),
        Some("false")
    );
    assert_eq!(
        docs[0].metadata.get("title").map(String::as_str),
        Some("Alpha")
    );
    assert!(!docs[0].metadata.contains_key("id"));
    assert!(!docs[0].metadata.contains_key("content"));
    assert!(!docs[0].metadata.contains_key("url"));
    assert!(!docs[0].metadata.contains_key("missing"));
    assert_eq!(docs[1].metadata.get("count").map(String::as_str), Some("2"));
    assert_eq!(
        docs[1].metadata.get("flag").map(String::as_str),
        Some("true")
    );
    assert_eq!(
        docs[1].metadata.get("big").map(String::as_str),
        Some("18446744073709551615")
    );
    assert_eq!(docs[1].metadata.get("low").map(String::as_str), Some("-5"));

    let store = Store::new(temp.path().join("built"));
    let snapshot = store.build(&recipe, docs).unwrap();
    let answer = snapshot.query(&Query::field("record.note")).unwrap();
    assert_eq!(answer.status, Status::Stated);
    assert_eq!(answer.rows.len(), 2);
    let row = answer
        .rows
        .iter()
        .find(|r| r.cite.document == "a")
        .expect("citation for a");
    let original = snapshot.original(&row.cite).unwrap();
    assert_eq!(original.text, "First note alpha");
    assert_eq!(original.origin, "https://example.test/a");
    let passage = snapshot.reopen(&row.cite).unwrap();
    assert_eq!(passage.quote, "note alpha");
    assert_eq!(passage.origin, "https://example.test/a");
    assert_eq!(passage.custody, Custody::Personal);

    let package = temp.path().join("package");
    store.pack(snapshot.reference(), &package).unwrap();
    let other = Store::new(temp.path().join("installed"));
    let installed = other.install(&package, snapshot.reference()).unwrap();
    assert_eq!(installed.reference(), snapshot.reference());
    assert_eq!(installed.original(&row.cite).unwrap().text, original.text);
    assert_eq!(installed.reopen(&row.cite).unwrap(), passage);
    for (id, text, quote) in [
        ("a", "First note alpha", "note alpha"),
        ("b", "Second note beta", "note beta"),
    ] {
        let cite = &answer
            .rows
            .iter()
            .find(|r| r.cite.document == id)
            .expect("citation")
            .cite;
        assert_eq!(installed.original(cite).unwrap().text, text);
        assert_eq!(
            installed.original(cite).unwrap(),
            snapshot.original(cite).unwrap()
        );
        assert_eq!(installed.reopen(cite).unwrap().quote, quote);
    }

    let before = store.head().unwrap();
    write(
        &source,
        concat!(
            r#"{"id":"c","content":"Third note gamma","url":"https://example.test/c"}"#,
            "\n",
            r#"{"id":"d","content":"Broken record","url":"https://example.test/d""#,
            "\n"
        ),
    );
    let err = recipe
        .sources(&source)
        .and_then(|docs| store.build(&recipe, docs))
        .err()
        .expect("malformed replacement must fail");
    let text = format!("{err:#}");
    assert!(text.contains("line 2"), "{text}");
    assert_eq!(store.head().unwrap(), before);
    assert_eq!(
        store.current().unwrap().original(&row.cite).unwrap().text,
        original.text
    );
}

#[test]
fn jsonl_refuses_duplicates_nested_bad_records_and_heading_split() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("bad.jsonl");
    let valid = r#"{"id":"a","content":"First note alpha","url":"https://example.test/a"}"#;
    let cases: &[(&str, &str)] = &[
        (&format!("{valid}\n{valid}\n"), "duplicate id a"),
        (
            r#"{"id":"a","content":"First note alpha","url":"https://example.test/a","nested":{"x":1}}"#,
            "nested field nested",
        ),
        (
            r#"{"id":"a","content":"First note alpha","url":"https://example.test/a","list":[1,2]}"#,
            "nested field list",
        ),
        (
            r#"{"id":"a","content":"First note alpha","url":"https://example.test/a","missing":null}"#,
            "field missing has no scalar value",
        ),
        (&format!("{valid}\n{{\"id\":\"b\"\n"), "invalid JSON"),
        (r#"{"id":"a","content":"First note alpha"}"#, "missing url"),
        (
            r#"{"id":"a","url":"https://example.test/a"}"#,
            "missing content",
        ),
        (
            r#"{"id":"","content":"First note alpha","url":"https://example.test/a"}"#,
            "empty id",
        ),
        (&format!("{valid}\n\n{valid}\n"), "line 2"),
        (
            r#"{"id":"a","content":"First note alpha","url":"https://example.test/a","id":"b"}"#,
            "duplicate key id",
        ),
        (
            r#"{"id":"a","content":"First note alpha","url":"https://example.test/a","kind":"one","kind":"two"}"#,
            "duplicate key kind",
        ),
        (
            r#"{"id":"a","content":"First note alpha","url":"https://example.test/a","n":1e2}"#,
            "number field n is not an exact integer",
        ),
        (
            r#"{"id":"a","content":"First note alpha","url":"https://example.test/a","n":18446744073709551616}"#,
            "number field n is not an exact integer",
        ),
        (
            r#"{"id":"a","content":"First note alpha","url":"https://example.test/a","n":-0}"#,
            "number field n is not an exact integer",
        ),
        (
            r#"{"id":" ","content":"First note alpha","url":"https://example.test/a"}"#,
            "empty id",
        ),
    ];
    for (body, needle) in cases {
        write(&source, body);
        let err = recipe(false).sources(&source).unwrap_err();
        let text = format!("{err:#}");
        assert!(text.contains(needle), "{needle:?} missing from {text:?}");
        if *needle != "missing url" && *needle != "missing content" {
            assert!(text.contains("line 1") || text.contains("line 2"), "{text}");
        }
    }
    write(&source, valid);
    let err = recipe(true).sources(&source).unwrap_err();
    assert!(format!("{err:#}").contains("split_headings"), "{err:#}");
    write(&source, "");
    let err = recipe(false).sources(&source).unwrap_err();
    assert!(format!("{err:#}").contains("no documents"), "{err:#}");
}
