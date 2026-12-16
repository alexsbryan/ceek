// SPDX-License-Identifier: AGPL-3.0-or-later
//! The `http_api` acquirer's hardening of 2026-11-07
//! (quality/evidence-studies/RECIPES.md gap 7 and the truncation half of gap
//! 4), against an in-process server: it retries a 429 after its
//! `Retry-After` and a 5xx with backoff; it journals each page as it lands,
//! so a stopped pull resumes without fetching a page again; and a pull it can
//! see is cut short (a `Link: rel="next"` the strategy does not read, a page
//! that repeats the one before) fails instead of reporting complete.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use corpus_engine::acquirers::http_api::HttpApiAcquirer;
use corpus_engine::{HttpMethod, PaginationStrategy, RequestTemplate, ResolvedParameters};
use serde_json::json;
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn acquirer(url: String, strategy: Option<PaginationStrategy>) -> HttpApiAcquirer {
    acquirer_with(url, HttpMethod::Get, None, strategy)
}

fn acquirer_with(
    url: String,
    method: HttpMethod,
    body: Option<String>,
    strategy: Option<PaginationStrategy>,
) -> HttpApiAcquirer {
    HttpApiAcquirer::new(
        String::new(),
        vec![RequestTemplate {
            url,
            method,
            body,
            for_each: vec![],
        }],
        strategy,
        None,
        None,
        None,
        None,
        ResolvedParameters {
            values: BTreeMap::new(),
        },
    )
    .unwrap()
}

async fn requests_to(server: &MockServer, p: &str) -> usize {
    server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|r| r.url.path() == p)
        .count()
}

#[tokio::test]
async fn a_429_is_retried_after_its_retry_after() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/opinions"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "1"))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/opinions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"results": [{"id": 1}]})))
        .mount(&server)
        .await;
    let dir = tempfile::tempdir().unwrap();
    let started = Instant::now();
    acquirer(format!("{}/opinions", server.uri()), None)
        .acquire(dir.path(), "c", &None)
        .await
        .expect("the 429 is retried, not the end of the pull");
    assert_eq!(requests_to(&server, "/opinions").await, 2);
    assert!(
        started.elapsed() >= Duration::from_secs(1),
        "it waited the Retry-After: {:?}",
        started.elapsed()
    );
}

#[tokio::test]
async fn a_5xx_is_retried_with_backoff_and_a_4xx_is_not() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/flaky"))
        .respond_with(ResponseTemplate::new(503))
        .up_to_n_times(2)
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/flaky"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"results": []})))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/missing"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;
    let dir = tempfile::tempdir().unwrap();
    acquirer(format!("{}/flaky", server.uri()), None)
        .acquire(dir.path(), "flaky", &None)
        .await
        .expect("two 503s, then an answer");
    assert_eq!(requests_to(&server, "/flaky").await, 3);
    let err = acquirer(format!("{}/missing", server.uri()), None)
        .acquire(dir.path(), "missing", &None)
        .await
        .expect_err("a 404 is final");
    assert!(err.to_string().contains("404"), "{err}");
    assert_eq!(requests_to(&server, "/missing").await, 1);
}

fn page(n: u32, next: Option<String>) -> serde_json::Value {
    json!({"next": next, "results": [{"id": n, "plain_text": format!("opinion {n}")}]})
}

#[tokio::test]
async fn a_stopped_pull_resumes_at_the_page_it_stopped_on() {
    let server = MockServer::start().await;
    let base = server.uri();
    for n in 1..=2u32 {
        Mock::given(method("GET"))
            .and(path("/p"))
            .and(query_param("page", n.to_string()))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(page(n, Some(format!("{base}/p?page={}", n + 1)))),
            )
            .mount(&server)
            .await;
    }
    // Page 3 fails once (the stop), then answers as the last page.
    Mock::given(method("GET"))
        .and(path("/p"))
        .and(query_param("page", "3"))
        .respond_with(ResponseTemplate::new(404))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/p"))
        .and(query_param("page", "3"))
        .respond_with(ResponseTemplate::new(200).set_body_json(page(3, None)))
        .mount(&server)
        .await;
    let strategy = PaginationStrategy::NextUrl {
        response_path: "$.next".into(),
    };
    let dir = tempfile::tempdir().unwrap();
    let acq = acquirer(format!("{base}/p?page=1"), Some(strategy));
    acq.acquire(dir.path(), "resume", &None)
        .await
        .expect_err("page 3 stopped the first run");
    let journal = std::fs::read_to_string(dir.path().join("resume/_progress.json"))
        .expect("the pages that landed are journaled before the stop");
    assert!(journal.contains("page=2"), "{journal}");
    acq.acquire(dir.path(), "resume", &None)
        .await
        .expect("the second run finishes");
    let got: Vec<String> = server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .map(|r| r.url.query().unwrap_or("").to_string())
        .collect();
    assert_eq!(
        got,
        vec!["page=1", "page=2", "page=3", "page=3"],
        "pages 1 and 2 are read from disk, not fetched again"
    );
    let pages = std::fs::read_dir(dir.path().join("resume/docs"))
        .unwrap()
        .count();
    assert_eq!(pages, 3);
}

#[tokio::test]
async fn a_next_page_in_the_link_header_is_not_a_complete_pull() {
    let server = MockServer::start().await;
    let base = server.uri();
    Mock::given(method("GET"))
        .and(path("/issues"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header(
                    "Link",
                    format!("<{base}/issues?page=2>; rel=\"next\", <{base}/issues?page=9>; rel=\"last\"")
                        .as_str(),
                )
                .set_body_json(json!([{"number": 1, "body": "an issue"}])),
        )
        .mount(&server)
        .await;
    let dir = tempfile::tempdir().unwrap();
    let err = acquirer(
        format!("{base}/issues?page=1"),
        Some(PaginationStrategy::NextUrl {
            response_path: "$.next".into(),
        }),
    )
    .acquire(dir.path(), "gh", &None)
    .await
    .expect_err("the server says there is a next page");
    assert!(err.to_string().contains("Link"), "{err}");
}

#[tokio::test]
async fn a_page_that_repeats_the_one_before_is_not_a_complete_pull() {
    let server = MockServer::start().await;
    // A GraphQL endpoint: the cursor belongs in the POST body, so moving it
    // on the URL returns page 1 again.
    Mock::given(method("POST"))
        .and(path("/graphql"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": {"pullRequests": {"pageInfo": {"endCursor": "Y3Vyc29yOjI="},
                     "nodes": [{"number": 7}]}}
        })))
        .mount(&server)
        .await;
    let dir = tempfile::tempdir().unwrap();
    let err = acquirer_with(
        format!("{}/graphql", server.uri()),
        HttpMethod::Post,
        Some("{\"query\": \"{ x }\"}".into()),
        Some(PaginationStrategy::Cursor {
            param: "after".into(),
            response_path: "$.data.pullRequests.pageInfo.endCursor".into(),
        }),
    )
    .acquire(dir.path(), "gql", &None)
    .await
    .expect_err("page 2 is page 1 again");
    assert!(err.to_string().contains("repeats"), "{err}");
}

/// `page_number` declares its last page, so stopping there is the recipe's
/// stated scope, not a cut-short pull, whatever the Link header says (found
/// by the capped GitHub rerun, 2026-11-07).
#[tokio::test]
async fn a_declared_last_page_is_complete_whatever_the_link_header_says() {
    let server = MockServer::start().await;
    let base = server.uri();
    Mock::given(method("GET"))
        .and(path("/issues"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header(
                    "Link",
                    format!("<{base}/issues?page=2>; rel=\"next\"").as_str(),
                )
                .set_body_json(json!([{"number": 1, "body": "an issue"}])),
        )
        .mount(&server)
        .await;
    let dir = tempfile::tempdir().unwrap();
    acquirer(
        format!("{base}/issues?page=1"),
        Some(PaginationStrategy::PageNumber {
            param: "page".into(),
            start: 1,
            end: 1,
        }),
    )
    .acquire(dir.path(), "capped", &None)
    .await
    .expect("pages 1..=1 were asked for and fetched");
}
