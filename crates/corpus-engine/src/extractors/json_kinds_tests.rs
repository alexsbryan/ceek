// SPDX-License-Identifier: AGPL-3.0-or-later
use super::*;

/// A page as GitHub's GraphQL answers a repository's issues, with their
/// comments, and its pull requests.
const PAGE: &str = r#"{"data": {"repository": {
  "issues": {"nodes": [
    {"number": 5, "title": "Crash on load", "body": "It crashes.", "url": "https://x/issues/5",
     "createdAt": "2024-01-02T00:00:00Z", "author": {"login": "ana"},
     "comments": {"nodes": [
        {"id": "C1", "body": "Same here.", "author": {"login": "bo"}},
        {"id": "C2", "body": "", "author": {"login": "cy"}}]}},
    {"number": 6, "title": "Docs", "body": "Typo.", "url": "https://x/issues/6", "author": null,
     "comments": {"nodes": []}}]},
  "pullRequests": {"nodes": [
    {"number": 5, "title": "Fix load", "body": "Loads.", "url": "https://x/pull/5", "author": {"login": "bo"},
     "closingIssuesReferences": {"nodes": [{"number": 6}]},
     "files": {"nodes": [{"path": "src/a.c"}, {"path": "src/b.c"}]}}]}}}}"#;

fn kind(name: &str, path: &str) -> KindMapping {
    KindMapping {
        kind: name.into(),
        document_path: path.into(),
        each: None,
        content_field: None,
        content_template: Some(ContentTemplate::parse("{title}\n\n{body}").unwrap()),
        title_field: Some("title".into()),
        url_field: Some("url".into()),
        id_field: Some("number".into()),
        fields: BTreeMap::from([("author".to_string(), "$.author.login".to_string())]),
    }
}

fn run(kinds: Vec<KindMapping>) -> (Vec<ExtractedDoc>, SkipTally) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("p1.json"), PAGE).unwrap();
    let skips = SkipTally::default();
    let docs = JsonKindsExtractor { kinds }
        .extract_counted(dir.path(), &skips)
        .unwrap()
        .collect::<Result<Vec<_>>>()
        .unwrap();
    (docs, skips)
}

#[test]
fn one_pull_gives_each_kind_its_documents_ids_and_fields() {
    let comment = KindMapping {
        kind: "comment".into(),
        document_path: "$.data.repository.issues.nodes[*]".into(),
        each: Some("$.comments.nodes[*]".into()),
        content_field: Some("body".into()),
        content_template: None,
        title_field: None,
        url_field: None,
        id_field: Some("id".into()),
        fields: BTreeMap::from([
            ("issue".to_string(), "^.number".to_string()),
            ("author".to_string(), "$.author.login".to_string()),
        ]),
    };
    let mut change = kind("change", "$.data.repository.pullRequests.nodes[*]");
    change.fields.insert(
        "closes".into(),
        "$.closingIssuesReferences.nodes[*].number".into(),
    );
    change
        .fields
        .insert("files".into(), "$.files.nodes[*].path".into());
    let (docs, skips) = run(vec![
        kind("issue", "$.data.repository.issues.nodes[*]"),
        comment,
        change,
    ]);
    let ids: Vec<&str> = docs.iter().map(|d| d.source_id.as_str()).collect();
    // Issue 5 and change 5 share a number and stay two documents; the empty
    // comment is skipped and counted.
    assert_eq!(ids, ["issue:5", "issue:6", "comment:C1", "change:5"]);
    assert_eq!(skips.total(), 1, "{:?}", skips.counts());
    let meta = |i: usize| docs[i].metadata.clone().unwrap();
    assert_eq!(meta(0)["kind"], "issue");
    assert_eq!(meta(0)["id"], "issue:5");
    assert_eq!(meta(0)["author"], "ana");
    assert_eq!(meta(0)["createdAt"], "2024-01-02T00:00:00Z");
    assert!(
        meta(0).get("comments").is_none(),
        "a nested list is not passed through"
    );
    assert!(meta(0).get("title").is_none() && meta(0).get("number").is_none());
    assert!(
        meta(1).get("author").is_none(),
        "a null author makes no field"
    );
    assert_eq!(
        meta(2)["issue"],
        5,
        "a ^ field reads the record the comment came from"
    );
    assert_eq!(meta(2)["author"], "bo");
    // One match is a value, several a list.
    assert_eq!(meta(3)["closes"], 6);
    assert_eq!(meta(3)["files"], serde_json::json!(["src/a.c", "src/b.c"]));
    assert_eq!(docs[0].title.as_deref(), Some("Crash on load"));
    assert_eq!(docs[0].content, "Crash on load\n\nIt crashes.");
    assert_eq!(docs[3].url.as_deref(), Some("https://x/pull/5"));
}

#[test]
fn a_path_that_is_not_one_is_named_before_any_page() {
    let mut bad = kind("issue", "$.data.repository.issues.nodes[*]");
    bad.fields.insert("x".into(), "author.login".into());
    let dir = tempfile::tempdir().unwrap();
    let Err(e) = (JsonKindsExtractor { kinds: vec![bad] }).extract(dir.path()) else {
        panic!("a field that is not a JSONPath must be refused");
    };
    assert!(e.to_string().contains("`issue`: fields"), "{e}");
}
