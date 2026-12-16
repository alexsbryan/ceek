// SPDX-License-Identifier: AGPL-3.0-or-later
//! The `http_api` Additions of 2026-11-07's third batch
//! (quality/evidence-studies/RECIPES.md; docs/OPEN_LAYERS.md §10.1), through
//! a recipe and an in-process server, as the install runs them:
//!
//! - `[[acquire.link]]`: a related resource's fields copied onto each record,
//!   the page's ids asked for in one request, each id fetched once;
//! - `daily_request_budget`: a spent budget stops the pull, and the next run
//!   resumes at the page it stopped on;
//! - `timeout_secs`: how long one request may take;
//! - `type = "body_cursor"`: the cursor rides in the POST body, so a
//!   GraphQL query pages;
//! - `content_template` on `json`, with a JSONPath field for a list.
//!
//! Each was watched failing on the code before it: the keys loaded and were
//! ignored (an unknown recipe key is not refused).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use corpus_engine::{BuildUntil, CorpusEngine, CorpusSpec, Recipe};
use corpus_index::index::{for_each_document_row, DocumentRow};
use corpus_index::types::EmbedFn;
use serde_json::json;
use wiremock::matchers::{body_string_contains, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn engine(dir: &Path) -> CorpusEngine {
    let embed: EmbedFn = Arc::new(|_text: &str| Box::pin(async { Ok(vec![0.5f32; 8]) }));
    CorpusEngine::new(dir.join("recipes"), dir.join("indexes"), embed)
        .with_embedding_model("test-mock")
}

fn recipe(id: &str, acquire: &str, extract: &str) -> Recipe {
    let toml = format!(
        "[corpus]\nid = \"{id}\"\nname = \"Links\"\nlicense = \"CC0-1.0\"\n\n\
         [acquire]\ntype = \"http_api\"\n{acquire}\n\n[extract]\n{extract}\n\n\
         [chunk]\ntype = \"paragraph\"\nmax_chars = 2048\noverlap_chars = 0\n\n\
         [index]\nembedding_dimensions = 8\n"
    );
    Recipe::from_toml(&toml).unwrap_or_else(|e| panic!("recipe loads: {e}\n{toml}"))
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

async fn install(dir: &Path, recipe: Recipe) -> corpus_engine::Result<Vec<DocumentRow>> {
    let id = recipe.corpus.id.clone();
    let engine = engine(dir);
    engine
        .ingest_until(
            &CorpusSpec::Inline(Box::new(recipe)),
            None,
            Some(BuildUntil::Documents),
        )
        .await?;
    let mut rows = Vec::new();
    for_each_document_row(&partition(engine.index_dir(), &id), |row| {
        rows.push(row);
        Ok(())
    })
    .unwrap();
    rows.sort_by(|a, b| a.doc_id.cmp(&b.doc_id));
    Ok(rows)
}

fn meta(row: &DocumentRow) -> serde_json::Value {
    row.metadata
        .as_deref()
        .map(|m| serde_json::from_str(m).unwrap())
        .unwrap_or(serde_json::Value::Null)
}

async fn hits(server: &MockServer, p: &str) -> Vec<String> {
    server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|r| r.url.path() == p)
        .map(|r| r.url.query().unwrap_or("").to_string())
        .collect()
}

/// Two opinion pages naming clusters 10, 10, 11 and none; each cluster
/// names docket 100.
async fn court(server: &MockServer) {
    let base = server.uri();
    let op = |id: u32, cluster: serde_json::Value| {
        json!({"id": id, "cluster_id": cluster, "type": "020lead",
               "absolute_url": format!("/opinion/{id}/"), "plain_text": format!("opinion {id}")})
    };
    Mock::given(method("GET"))
        .and(path("/opinions/"))
        .and(query_param("page", "1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "next": format!("{base}/opinions/?page=2"),
            "results": [op(1, json!(10)), op(2, json!(10))]
        })))
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/opinions/"))
        .and(query_param("page", "2"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "next": null,
            "results": [op(3, json!(11)), op(4, json!(null))]
        })))
        .mount(server)
        .await;
    for (id, name) in [("10", "Alpha v. Beta"), ("11", "Gamma v. Delta")] {
        Mock::given(method("GET"))
            .and(path("/clusters/"))
            .and(query_param("id__in", id))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "next": null,
                "results": [{"id": id.parse::<u32>().unwrap(), "case_name": name,
                             "date_filed": "2024-06-01", "docket_id": 100,
                             "citations": [{"volume": 601, "reporter": "U.S.", "page": "1"}],
                             "syllabus": "not kept"}]
            })))
            .mount(server)
            .await;
    }
    Mock::given(method("GET"))
        .and(path("/dockets/"))
        .and(query_param("id__in", "100"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "next": null, "results": [{"id": 100, "docket_number": "23-719"}]
        })))
        .mount(server)
        .await;
}

fn court_acquire(base: &str, extra: &str) -> String {
    format!(
        "base_url = \"{base}\"\n{extra}\n\
         [[acquire.requests]]\nurl = \"{{base_url}}/opinions/?page=1\"\n\n\
         [acquire.pagination]\ntype = \"next_url\"\nresponse_path = \"$.next\"\n\n\
         [[acquire.link]]\nrecords = \"$.results[*]\"\nfield = \"cluster_id\"\n\
         url = \"{{base_url}}/clusters/?id__in={{ids}}\"\nresults = \"$.results[*]\"\n\
         keep = [\"case_name\", \"date_filed\", \"citations\", \"docket_id\"]\nprefix = \"cluster_\"\n\n\
         [[acquire.link]]\nrecords = \"$.results[*]\"\nfield = \"cluster_docket_id\"\n\
         url = \"{{base_url}}/dockets/?id__in={{ids}}\"\nresults = \"$.results[*]\"\n\
         keep = [\"docket_number\"]\nprefix = \"docket_\"\n"
    )
}

const COURT_EXTRACT: &str = "type = \"json\"\ndocument_path = \"$.results[*]\"\n\
    content_field = \"plain_text\"\ntitle_field = \"cluster_case_name\"\nid_field = \"id\"";

#[tokio::test]
async fn a_link_copies_the_related_fields_onto_each_record_and_fetches_each_id_once() {
    let server = MockServer::start().await;
    court(&server).await;
    let dir = tempfile::tempdir().unwrap();
    let rows = install(
        dir.path(),
        recipe("court", &court_acquire(&server.uri(), ""), COURT_EXTRACT),
    )
    .await
    .expect("the pull and its links land");
    let got: Vec<(String, Option<String>, serde_json::Value, serde_json::Value)> = rows
        .iter()
        .map(|r| {
            let m = meta(r);
            (
                r.doc_id.clone(),
                r.title.clone(),
                m["cluster_date_filed"].clone(),
                m["docket_docket_number"].clone(),
            )
        })
        .collect();
    assert_eq!(
        got,
        vec![
            (
                "1".into(),
                Some("Alpha v. Beta".into()),
                json!("2024-06-01"),
                json!("23-719")
            ),
            (
                "2".into(),
                Some("Alpha v. Beta".into()),
                json!("2024-06-01"),
                json!("23-719")
            ),
            (
                "3".into(),
                Some("Gamma v. Delta".into()),
                json!("2024-06-01"),
                json!("23-719")
            ),
            // No cluster named: nothing linked, nothing invented.
            (
                "4".into(),
                None,
                serde_json::Value::Null,
                serde_json::Value::Null
            ),
        ]
    );
    let first = meta(&rows[0]);
    assert_eq!(first["cluster_citations"][0]["reporter"], "U.S.");
    assert!(
        first.get("cluster_syllabus").is_none(),
        "only `keep` is copied"
    );
    assert_eq!(
        hits(&server, "/clusters/").await,
        vec!["id__in=10", "id__in=11"]
    );
    assert_eq!(
        hits(&server, "/dockets/").await,
        vec!["id__in=100"],
        "docket 100 is fetched once, then read from linked/"
    );
    // A second run reads every page and resource from disk.
    let before = server.received_requests().await.unwrap().len();
    install(
        dir.path(),
        recipe("court", &court_acquire(&server.uri(), ""), COURT_EXTRACT),
    )
    .await
    .unwrap();
    assert_eq!(server.received_requests().await.unwrap().len(), before);
}

#[tokio::test]
async fn an_id_the_link_response_does_not_answer_is_not_a_complete_pull() {
    let server = MockServer::start().await;
    let base = server.uri();
    Mock::given(method("GET"))
        .and(path("/opinions/"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "next": null,
            "results": [{"id": 1, "cluster_id": 77, "plain_text": "x"}]
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/clusters/"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"results": []})))
        .mount(&server)
        .await;
    let acquire = format!(
        "base_url = \"{base}\"\n[[acquire.requests]]\nurl = \"{{base_url}}/opinions/\"\n\n\
         [[acquire.link]]\nrecords = \"$.results[*]\"\nfield = \"cluster_id\"\n\
         url = \"{{base_url}}/clusters/?id__in={{ids}}\"\nresults = \"$.results[*]\"\n\
         keep = [\"case_name\"]\nprefix = \"cluster_\"\n"
    );
    let dir = tempfile::tempdir().unwrap();
    let err = install(dir.path(), recipe("unanswered", &acquire, COURT_EXTRACT))
        .await
        .expect_err("cluster 77 was asked for and not answered");
    let err = err.to_string();
    assert!(err.contains("77") && err.contains("cluster_id"), "{err}");
}

/// CourtListener's clusters take no list of ids; its search takes
/// `cluster_id:(10 OR 11)`, so `ids_separator` joins them.
#[tokio::test]
async fn a_link_joins_its_ids_with_the_separator_it_names() {
    let server = MockServer::start().await;
    let base = server.uri();
    Mock::given(method("GET"))
        .and(path("/opinions/"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "next": null,
            "results": [{"id": 1, "cluster_id": 10, "plain_text": "x"},
                        {"id": 2, "cluster_id": 11, "plain_text": "y"}]
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/search/"))
        .and(query_param("q", "cluster_id:(10 OR 11)"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"results": [
            {"cluster_id": 10, "caseName": "A v. B", "docketNumber": "08-651"},
            {"cluster_id": 11, "caseName": "C v. D", "docketNumber": "08-1008"}]})))
        .mount(&server)
        .await;
    let acquire = format!(
        "base_url = \"{base}\"\n[[acquire.requests]]\nurl = \"{{base_url}}/opinions/\"\n\n\
         [[acquire.link]]\nrecords = \"$.results[*]\"\nfield = \"cluster_id\"\n\
         url = \"{{base_url}}/search/?type=o&q=cluster_id:({{ids}})\"\nids_separator = \" OR \"\n\
         results = \"$.results[*]\"\nkey = \"cluster_id\"\n\
         keep = [\"caseName\", \"docketNumber\"]\nprefix = \"cluster_\"\n"
    );
    let extract = "type = \"json\"\ndocument_path = \"$.results[*]\"\n\
        content_field = \"plain_text\"\ntitle_field = \"cluster_caseName\"\nid_field = \"id\"";
    let dir = tempfile::tempdir().unwrap();
    let rows = install(dir.path(), recipe("search", &acquire, extract))
        .await
        .expect("one search answers both ids");
    let got: Vec<(Option<String>, serde_json::Value)> = rows
        .iter()
        .map(|r| (r.title.clone(), meta(r)["cluster_docketNumber"].clone()))
        .collect();
    assert_eq!(
        got,
        vec![
            (Some("A v. B".into()), json!("08-651")),
            (Some("C v. D".into()), json!("08-1008"))
        ]
    );
    assert_eq!(hits(&server, "/search/").await.len(), 1);
}

/// Three pages of one opinion each, `page=1..3`.
async fn three_pages(server: &MockServer) {
    let base = server.uri();
    for n in 1..=3u32 {
        let next = (n < 3).then(|| format!("{base}/p?page={}", n + 1));
        Mock::given(method("GET"))
            .and(path("/p"))
            .and(query_param("page", n.to_string()))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "next": next, "results": [{"id": n, "plain_text": format!("opinion {n}")}]
            })))
            .mount(server)
            .await;
    }
}

fn paged(base: &str, extra: &str) -> String {
    format!(
        "base_url = \"{base}\"\n{extra}\n[[acquire.requests]]\nurl = \"{{base_url}}/p?page=1\"\n\n\
         [acquire.pagination]\ntype = \"next_url\"\nresponse_path = \"$.next\"\n"
    )
}

const PAGED_EXTRACT: &str = "type = \"json\"\ndocument_path = \"$.results[*]\"\n\
    content_field = \"plain_text\"\nid_field = \"id\"";

#[tokio::test]
async fn a_spent_daily_budget_stops_the_pull_and_the_next_day_resumes_it() {
    let server = MockServer::start().await;
    three_pages(&server).await;
    let dir = tempfile::tempdir().unwrap();
    let acquire = paged(&server.uri(), "daily_request_budget = 2");
    let err = install(dir.path(), recipe("budget", &acquire, PAGED_EXTRACT))
        .await
        .expect_err("two requests are the day's budget");
    assert!(err.to_string().contains("budget is spent"), "{err}");
    assert_eq!(hits(&server, "/p").await, vec!["page=1", "page=2"]);
    // A day later the window has freed both requests.
    let spent = std::fs::read_dir(dir.path().join("indexes"))
        .unwrap()
        .flatten()
        .flat_map(|e| walk(&e.path()))
        .find(|p| p.ends_with("_budget.json"))
        .expect("the budget is kept beside the journal");
    std::fs::write(&spent, "{\"sent\": [1, 2]}").unwrap();
    let rows = install(dir.path(), recipe("budget", &acquire, PAGED_EXTRACT))
        .await
        .expect("the next run finishes");
    assert_eq!(
        hits(&server, "/p").await,
        vec!["page=1", "page=2", "page=3"],
        "pages 1 and 2 are read from disk"
    );
    assert_eq!(rows.len(), 3);
}

fn walk(p: &Path) -> Vec<PathBuf> {
    if p.is_dir() {
        std::fs::read_dir(p)
            .unwrap()
            .flatten()
            .flat_map(|e| walk(&e.path()))
            .collect()
    } else {
        vec![p.to_path_buf()]
    }
}

#[tokio::test]
async fn a_timeout_key_ends_a_slow_request_and_asks_again() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/slow"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_delay(std::time::Duration::from_secs(3))
                .set_body_json(json!({"results": [{"id": 1, "plain_text": "late"}]})),
        )
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/slow"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"results": [{"id": 1, "plain_text": "on time"}]})),
        )
        .mount(&server)
        .await;
    let acquire = format!(
        "base_url = \"{}\"\ntimeout_secs = 1\n[[acquire.requests]]\nurl = \"{{base_url}}/slow\"\n",
        server.uri()
    );
    let dir = tempfile::tempdir().unwrap();
    let rows = install(dir.path(), recipe("slow", &acquire, PAGED_EXTRACT))
        .await
        .expect("the second request answers in time");
    assert_eq!(hits(&server, "/slow").await.len(), 2, "the first timed out");
    assert_eq!(rows[0].text, "on time");
}

fn issues_page(cursor: Option<&str>, numbers: &[u32]) -> serde_json::Value {
    let nodes: Vec<serde_json::Value> = numbers
        .iter()
        .map(|n| {
            json!({"number": n, "title": format!("Issue {n}"), "body": format!("Body {n}."),
                   "url": format!("https://github.com/o/r/issues/{n}"),
                   "comments": {"totalCount": 2, "nodes": [
                       {"author": {"login": "a"}, "body": format!("First on {n}.")},
                       {"author": {"login": "b"}, "body": format!("Second on {n}.")}]}})
        })
        .collect();
    json!({"data": {"repository": {"issues": {
        "pageInfo": {"endCursor": cursor}, "nodes": nodes}}}})
}

const GRAPHQL_BODY: &str = r#"body = '''{"query": "query($after: String) { repository { issues(first: 2, after: $after) { pageInfo { endCursor } nodes { number } } } }", "variables": {"after": {after}}}'''"#;

fn graphql_acquire(base: &str) -> String {
    format!(
        "base_url = \"{base}\"\n[[acquire.requests]]\nurl = \"{{base_url}}/graphql\"\nmethod = \"POST\"\n\
         {GRAPHQL_BODY}\n\n[acquire.pagination]\ntype = \"body_cursor\"\nparam = \"after\"\n\
         response_path = \"$.data.repository.issues.pageInfo.endCursor\"\n"
    )
}

const ISSUES_EXTRACT: &str = "type = \"json\"\n\
    document_path = \"$.data.repository.issues.nodes[*]\"\n\
    content_template = \"{title}\\n\\n{body}\\n\\n{$.comments.nodes[*].body}\"\n\
    title_field = \"title\"\nurl_field = \"url\"\nid_field = \"number\"";

#[tokio::test]
async fn a_cursor_in_the_body_pages_a_graphql_query_and_a_template_joins_the_thread() {
    let server = MockServer::start().await;
    for (asked, answer) in [
        ("\"after\": null", issues_page(Some("c1"), &[1, 2])),
        ("\"after\": \"c1\"", issues_page(Some("c2"), &[3])),
        ("\"after\": \"c2\"", issues_page(None, &[])),
    ] {
        Mock::given(method("POST"))
            .and(path("/graphql"))
            .and(body_string_contains(asked))
            .respond_with(ResponseTemplate::new(200).set_body_json(answer))
            .mount(&server)
            .await;
    }
    let dir = tempfile::tempdir().unwrap();
    let rows = install(
        dir.path(),
        recipe("gql", &graphql_acquire(&server.uri()), ISSUES_EXTRACT),
    )
    .await
    .expect("three pages, the last empty");
    assert_eq!(server.received_requests().await.unwrap().len(), 3);
    let texts: Vec<&str> = rows.iter().map(|r| r.text.as_str()).collect();
    assert_eq!(texts.len(), 3);
    assert_eq!(
        texts[0],
        "Issue 1\n\nBody 1.\n\nFirst on 1.\n\nSecond on 1."
    );
    assert_eq!(
        meta(&rows[0])["comments"]["nodes"][1]["author"]["login"],
        "b"
    );
}

#[tokio::test]
async fn a_graphql_error_with_no_cursor_is_not_a_complete_pull() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/graphql"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "errors": [{"type": "RATE_LIMITED", "message": "API rate limit exceeded"}]
        })))
        .mount(&server)
        .await;
    let dir = tempfile::tempdir().unwrap();
    let err = install(
        dir.path(),
        recipe("gqlerr", &graphql_acquire(&server.uri()), ISSUES_EXTRACT),
    )
    .await
    .expect_err("an error page has no cursor");
    let err = err.to_string();
    assert!(
        err.contains("RATE_LIMITED") || err.contains("errors"),
        "{err}"
    );
}

/// An issue about reasoning models quotes `<think>` and `</think>`; the
/// ingest strips what lies between them from every text (model-made datasets
/// carry such blocks), which on 2026-11-07 cut the text of 178 llama.cpp
/// issues, whole comments with it. `[corpus] strip_think_blocks = false`
/// keeps the text as written.
#[tokio::test]
async fn a_recipe_can_keep_the_think_tags_its_text_quotes() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/issues"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"results": [
            {"id": 1, "body": "The model prints <think>, then\n\nanother comment\n\n</think> after."}]})))
        .mount(&server)
        .await;
    let acquire = format!(
        "base_url = \"{}\"\n[[acquire.requests]]\nurl = \"{{base_url}}/issues\"\n",
        server.uri()
    );
    let extract =
        "type = \"json\"\ndocument_path = \"$.results[*]\"\ncontent_field = \"body\"\nid_field = \"id\"";
    let dir = tempfile::tempdir().unwrap();
    let stripped = install(dir.path(), recipe("think-default", &acquire, extract))
        .await
        .unwrap();
    assert_eq!(
        stripped[0].text, "The model prints  after.",
        "the default, as before"
    );
    let toml = format!(
        "[corpus]\nid = \"think-kept\"\nname = \"Links\"\nlicense = \"CC0-1.0\"\n\
         strip_think_blocks = false\n\n\
         [acquire]\ntype = \"http_api\"\n{acquire}\n\n[extract]\n{extract}\n\n\
         [chunk]\ntype = \"paragraph\"\nmax_chars = 2048\noverlap_chars = 0\n\n\
         [index]\nembedding_dimensions = 8\n"
    );
    let kept = install(dir.path(), Recipe::from_toml(&toml).unwrap())
        .await
        .unwrap();
    assert_eq!(
        kept[0].text,
        "The model prints <think>, then\n\nanother comment\n\n</think> after."
    );
}

/// GraphQL caps a nested list at 100 a request: 11 llama.cpp issues have
/// longer threads (the longest 210 comments). `[[acquire.nested]]` asks for
/// the rest of a record's connection, page by page, until `hasNextPage` is
/// false, and adds them to the record before it is kept.
#[tokio::test]
async fn a_nested_connection_is_paged_to_its_end() {
    let server = MockServer::start().await;
    let comment = |n: u32| json!({"body": format!("Comment {n}.")});
    let issue = json!({"data": {"repository": {"issues": {
        "pageInfo": {"endCursor": null},
        "nodes": [{"number": 7, "title": "Long thread", "body": "Body.",
                   "url": "https://github.com/o/r/issues/7",
                   "comments": {"totalCount": 5,
                                "pageInfo": {"hasNextPage": true, "endCursor": "k2"},
                                "nodes": [comment(1), comment(2)]}}]}}}});
    let more = |nodes: Vec<serde_json::Value>, next: Option<&str>| {
        json!({"data": {"repository": {"issue": {"comments": {
            "pageInfo": {"hasNextPage": next.is_some(), "endCursor": next},
            "nodes": nodes}}}}})
    };
    for (asked, answer) in [
        ("issues(first", issue),
        (
            "\"after\": \"k2\"",
            more(vec![comment(3), comment(4)], Some("k4")),
        ),
        ("\"after\": \"k4\"", more(vec![comment(5)], None)),
    ] {
        Mock::given(method("POST"))
            .and(path("/graphql"))
            .and(body_string_contains(asked))
            .respond_with(ResponseTemplate::new(200).set_body_json(answer))
            .mount(&server)
            .await;
    }
    let acquire = format!(
        "{}\n[[acquire.nested]]\nrecords = \"$.data.repository.issues.nodes[*]\"\n\
         connection = \"comments\"\nkey = \"number\"\n\
         body = '''{{\"query\": \"query($n: Int!, $after: String) {{ repository {{ issue(number: $n) \
         {{ comments(first: 2, after: $after) {{ pageInfo {{ hasNextPage endCursor }} nodes {{ body }} }} }} }} }}\", \
         \"variables\": {{\"n\": {{record}}, \"after\": {{after}}}}}}'''\n\
         response = \"$.data.repository.issue.comments\"\n",
        graphql_acquire(&server.uri())
    );
    let dir = tempfile::tempdir().unwrap();
    let rows = install(dir.path(), recipe("nested", &acquire, ISSUES_EXTRACT))
        .await
        .expect("the thread is paged to its end");
    assert_eq!(
        rows[0].text,
        "Long thread\n\nBody.\n\nComment 1.\n\nComment 2.\n\nComment 3.\n\nComment 4.\n\nComment 5."
    );
    assert_eq!(server.received_requests().await.unwrap().len(), 3);
}

/// A page is journaled by the body it was asked with, not only its URL and
/// cursor (fourth batch, 2026-11-07): a recipe whose query changed reads its
/// pages again, where the journal had handed back the old query's pages (the
/// lane B issues pull was cleared by hand to re-run with `pageInfo`).
#[tokio::test]
async fn a_changed_graphql_query_is_asked_again_not_read_from_the_journal() {
    let server = MockServer::start().await;
    for (asked, answer) in [
        ("nodes { number }", issues_page(None, &[1])),
        ("nodes { number labels }", issues_page(None, &[7])),
    ] {
        Mock::given(method("POST"))
            .and(path("/graphql"))
            .and(body_string_contains(asked))
            .respond_with(ResponseTemplate::new(200).set_body_json(answer))
            .mount(&server)
            .await;
    }
    let dir = tempfile::tempdir().unwrap();
    let first = install(
        dir.path(),
        recipe("gqlq", &graphql_acquire(&server.uri()), ISSUES_EXTRACT),
    )
    .await
    .expect("the first query");
    assert_eq!(first[0].title.as_deref(), Some("Issue 1"));
    let changed =
        graphql_acquire(&server.uri()).replace("nodes { number }", "nodes { number labels }");
    let second = install(dir.path(), recipe("gqlq", &changed, ISSUES_EXTRACT))
        .await
        .expect("the changed query");
    assert_eq!(
        server.received_requests().await.unwrap().len(),
        2,
        "asked again"
    );
    assert!(
        second.iter().any(|r| r.title.as_deref() == Some("Issue 7")),
        "the changed query's answer is read"
    );
    // The folder the extractor reads holds this query's page alone: the old
    // query's page left it, and its name left the journal.
    let docs = dir.path().join("indexes/_downloads/gqlq/docs");
    let pages: Vec<String> = std::fs::read_dir(&docs)
        .unwrap()
        .flatten()
        .map(|e| std::fs::read_to_string(e.path()).unwrap())
        .collect();
    assert_eq!(pages.len(), 1, "{pages:?}");
    assert!(pages[0].contains("Issue 7"), "{}", pages[0]);
    let journal =
        std::fs::read_to_string(dir.path().join("indexes/_downloads/gqlq/_progress.json")).unwrap();
    let journal: serde_json::Value = serde_json::from_str(&journal).unwrap();
    assert_eq!(
        journal["completed_pages"].as_array().unwrap().len(),
        1,
        "{journal}"
    );
}
