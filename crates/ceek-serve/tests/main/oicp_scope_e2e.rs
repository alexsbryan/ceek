// SPDX-License-Identifier: AGPL-3.0-or-later
//! Scope (OICP v0.8 §2.22, `evidence:scoped`; order cec-p1-contract, row
//! cec-p1-scope), end to end with the network down.
//!
//! The law, PL5 as corpus-engine-core's own: under `documents` and
//! `exclude`, no span of a search, an align or a verify reply comes from a
//! text outside `documents`, and none overlaps an excluded range; a named
//! text no corpus read holds is named in `documents_unavailable`, never
//! answered from the rest of the corpus. And an align scoped to a text reads
//! it whole, so a quotation the lexical step ranks below its `k` is found.
//!
//! The library: the quotation stands word for word in the ledger and in the
//! account, and the ledger's is the range a request excludes (where the
//! writer's own words stand, in zoracite's L6); the chronicle shares its
//! words and not the quotation. Every text is invented for the test.

use std::net::SocketAddr;

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode};
use ceek_serve::server::client_router;
use ceek_serve::state::AppState;
use kernel_types::Sha256Hash;
use oicp_types::evidence::{AlignResponse, Span};
use oicp_types::verify::VerifyResponse;
use oicp_types::KnowledgeSearchResponse;
use serde_json::{json, Value};
use tower::ServiceExt;

use crate::common::concept_embedder::{sentences_indexed, state_with_concepts};
use crate::common::fixture_library::{install, Doc};

const CORPUS: &str = "scope-harbour";
const QUOTE: &str = "The ferry master blamed the tide tables for the delays in 1880.";
const LEDGER: &str =
    "The harbour ledger was kept by the harbour master, who recorded every sailing.\n\n\
The ferry master blamed the tide tables for the delays in 1880.\n\n\
The gulls nested on the breakwater all through the spring.\n";
const ACCOUNT: &str = "I kept the ferry for twenty years, and I sailed by the tables.\n\n\
The ferry master blamed the tide tables for the delays in 1880.\n\n\
The lighthouse keepers were paid in shillings by the harbour board.\n";
const CHRONICLE: &str = "The harbour master recorded every sailing in the ledger.\n\n\
The tide tables were printed in the spring, and the ferry master read them late.\n";
/// A text no corpus holds.
const UNHELD: &str = "The tide tables were never printed.";

fn name(text: &str) -> String {
    Sha256Hash::of_str(text).to_hex()
}

/// Where the quotation stands in the ledger, in code points: the range a
/// request excludes.
fn excluded() -> Value {
    let at = LEDGER.find(QUOTE).unwrap();
    let start = LEDGER[..at].chars().count();
    json!([{"text_sha256": name(LEDGER), "start": start, "end": start + QUOTE.chars().count()}])
}

async fn harbour(extra: &[Doc]) -> (tempfile::TempDir, AppState) {
    let tmp = tempfile::tempdir().unwrap();
    let indexes = tmp.path().join("indexes");
    std::fs::create_dir_all(&indexes).unwrap();
    let doc = |n: &str, text: &str| Doc {
        name: n.into(),
        metadata: None,
        text: text.into(),
    };
    let mut docs = vec![
        doc("ledger", LEDGER),
        doc("account", ACCOUNT),
        doc("chronicle", CHRONICLE),
    ];
    docs.extend(extra.iter().map(|d| doc(&d.name, &d.text)));
    install(&indexes, CORPUS, &docs, true).await;
    let state = state_with_concepts(indexes).await;
    sentences_indexed(&state, CORPUS).await;
    (tmp, state)
}

async fn post(state: &AppState, path: &str, body: Value) -> (StatusCode, Value) {
    let mut req = Request::post(path)
        .header("content-type", "application/json")
        .header("host", "127.0.0.1:9741")
        .body(Body::from(body.to_string()))
        .unwrap();
    let addr: SocketAddr = "127.0.0.1:55013".parse().unwrap();
    req.extensions_mut().insert(ConnectInfo(addr));
    let resp = client_router(state.clone()).oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), 1 << 22)
        .await
        .unwrap();
    let body = serde_json::from_slice(&bytes)
        .unwrap_or_else(|e| panic!("{path}: {e}: {}", String::from_utf8_lossy(&bytes)));
    (status, body)
}

/// A route's reply to `body`, asserted `200`.
async fn ok<T: serde::de::DeserializeOwned>(state: &AppState, path: &str, body: Value) -> T {
    let (status, reply) = post(state, path, body).await;
    assert_eq!(status, StatusCode::OK, "{path}: {reply}");
    serde_json::from_value(reply.clone()).unwrap_or_else(|e| panic!("{path}: {e}: {reply}"))
}

/// What a scope admits, read from the request alone: the law's own
/// statement, apart from the host's.
struct Admits {
    documents: Vec<String>,
    exclude: Vec<(String, u64, u64)>,
}

impl Admits {
    fn of(scope: &Value) -> Self {
        let documents = scope["documents"]
            .as_array()
            .map(|d| d.iter().map(|n| n.as_str().unwrap().to_string()).collect())
            .unwrap_or_default();
        let exclude = scope["exclude"]
            .as_array()
            .map(|x| {
                x.iter()
                    .map(|r| {
                        (
                            r["text_sha256"].as_str().unwrap().to_string(),
                            r["start"].as_u64().unwrap(),
                            r["end"].as_u64().unwrap(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        Admits { documents, exclude }
    }

    /// PL5 on one span: its text named (or none is), no excluded range of
    /// its text sharing a code point with it.
    fn holds(&self, span: &Span, route: &str) {
        let text = &span.document.text_sha256;
        assert!(
            self.documents.is_empty() || self.documents.contains(text),
            "{route}: a span from {} ({text}), outside `documents`",
            span.document.source.id
        );
        for (t, a, b) in &self.exclude {
            assert!(
                !(t == text && span.start.max(*a) < span.end.min(*b)),
                "{route}: {}..{} of {} overlaps the excluded {a}..{b}",
                span.start,
                span.end,
                span.document.source.id
            );
        }
    }
}

/// `body` with the scope's members added.
fn scoped(mut body: Value, scope: &Value) -> Value {
    for k in ["documents", "exclude"] {
        if let Some(v) = scope.get(k) {
            body[k] = v.clone();
        }
    }
    body
}

/// Every span of every route's reply under `scope`, each checked by PL5,
/// and the sources the quotation was aligned in.
async fn every_span_holds(state: &AppState, scope: &Value) -> Vec<String> {
    let admits = Admits::of(scope);
    let mut spans: Vec<(String, Span)> = Vec::new();
    for granularity in ["passage", "sentence"] {
        let search: KnowledgeSearchResponse = ok(
            state,
            "/v1/knowledge/search",
            scoped(
                json!({"query": "ferry master tide tables", "corpora": [CORPUS], "limit": 10, "granularity": granularity}),
                scope,
            ),
        )
        .await;
        assert!(!search.results.is_empty(), "{granularity} search: no hit");
        for hit in search.results {
            let span = hit
                .span
                .unwrap_or_else(|| panic!("{granularity}: a hit with no span"));
            spans.push((format!("{granularity} search"), span));
        }
    }
    let aligned: AlignResponse = ok(
        state,
        "/oicp/v1/align",
        scoped(
            json!({"quote": QUOTE, "corpora": [CORPUS], "limit": 10}),
            scope,
        ),
    )
    .await;
    let sources: Vec<String> = aligned
        .alignments
        .iter()
        .map(|a| a.span.document.source.id.clone())
        .collect();
    spans.extend(
        aligned
            .alignments
            .into_iter()
            .map(|a| ("align".into(), a.span)),
    );
    let verified: VerifyResponse = ok(
        state,
        "/oicp/v1/verify",
        scoped(
            json!({"unit": QUOTE, "corpora": [CORPUS], "tier": "fast"}),
            scope,
        ),
    )
    .await;
    let [claim] = verified.claims.as_slice() else {
        panic!("one claim: {verified:?}");
    };
    assert!(
        !matches!(
            claim.verdict,
            oicp_types::verify::VerifyVerdict::CouldNotJudge { .. }
        ),
        "verify judged it: {claim:?}"
    );
    assert!(
        !claim.evidence.is_empty(),
        "verify read a passage: {claim:?}"
    );
    for e in &claim.evidence {
        spans.push(("verify".into(), e.span.clone().expect("a sentence's span")));
    }
    for (route, span) in &spans {
        admits.holds(span, route);
    }
    sources
}

/// PL5 across search (passages and sentences), align and verify, under each
/// scope a client sends: the account alone; the library less the ledger's
/// quotation; the ledger and the account less it. In each the quotation is
/// still aligned where it stands in scope, the account, and verify still
/// reads it there. Failing input: a span from the ledger or the chronicle
/// under `documents`, or one overlapping the excluded range.
#[tokio::test]
async fn no_span_of_a_scoped_reply_is_outside_its_texts_or_inside_an_excluded_range() {
    let (_tmp, state) = harbour(&[]).await;
    let scopes = [
        json!({"documents": [name(ACCOUNT)]}),
        json!({"exclude": excluded()}),
        json!({"documents": [name(LEDGER), name(ACCOUNT)], "exclude": excluded()}),
    ];
    for scope in &scopes {
        let sources = every_span_holds(&state, scope).await;
        assert_eq!(
            sources,
            ["account"],
            "aligned where it stands in scope: {scope}"
        );
    }
    // Unscoped, the quotation stands in both.
    let whole: AlignResponse = ok(
        &state,
        "/oicp/v1/align",
        json!({"quote": QUOTE, "corpora": [CORPUS], "limit": 10}),
    )
    .await;
    let mut sources: Vec<&str> = whole
        .alignments
        .iter()
        .map(|a| a.span.document.source.id.as_str())
        .collect();
    sources.sort_unstable();
    assert_eq!(sources, ["account", "ledger"]);
    assert!(whole.documents_unavailable.is_empty());
}

/// A named text no corpus holds is named, `text not held`, on every route,
/// and nothing of the rest of the corpus answers for it; a scope whose only
/// text holds the quotation inside its excluded range aligns nothing, never
/// the account's. Failing input: an unheld name answered silently, or an
/// alignment from outside `documents`.
#[tokio::test]
async fn a_named_text_no_corpus_holds_is_named_never_widened_to_the_corpus() {
    let (_tmp, state) = harbour(&[]).await;
    let unheld = name(UNHELD);
    let named = json!([{"text_sha256": unheld, "reason": "text not held"}]);
    let scope = json!({"documents": [unheld, name(ACCOUNT)]});
    for (path, body) in [
        (
            "/v1/knowledge/search",
            json!({"query": "ferry", "corpora": [CORPUS]}),
        ),
        (
            "/v1/knowledge/search",
            json!({"query": "ferry", "corpora": [CORPUS], "granularity": "sentence"}),
        ),
        (
            "/oicp/v1/align",
            json!({"quote": QUOTE, "corpora": [CORPUS]}),
        ),
        (
            "/oicp/v1/verify",
            json!({"unit": QUOTE, "corpora": [CORPUS], "tier": "fast"}),
        ),
    ] {
        let (status, reply) = post(&state, path, scoped(body, &scope)).await;
        assert_eq!(status, StatusCode::OK, "{path}: {reply}");
        assert_eq!(reply["documents_unavailable"], named, "{path}: {reply}");
    }
    let only_unheld = json!({"documents": [unheld]});
    let aligned: AlignResponse = ok(
        &state,
        "/oicp/v1/align",
        scoped(json!({"quote": QUOTE, "corpora": [CORPUS]}), &only_unheld),
    )
    .await;
    assert!(aligned.alignments.is_empty(), "{aligned:?}");
    assert_eq!(
        serde_json::to_value(&aligned.documents_unavailable).unwrap(),
        named
    );
    let verified: VerifyResponse = ok(
        &state,
        "/oicp/v1/verify",
        scoped(
            json!({"unit": QUOTE, "corpora": [CORPUS], "tier": "fast"}),
            &only_unheld,
        ),
    )
    .await;
    assert!(
        verified.claims.iter().all(|c| c.evidence.is_empty()),
        "{verified:?}"
    );

    let ledger_less = json!({"documents": [name(LEDGER)], "exclude": excluded()});
    let aligned: AlignResponse = ok(
        &state,
        "/oicp/v1/align",
        scoped(json!({"quote": QUOTE, "corpora": [CORPUS]}), &ledger_less),
    )
    .await;
    assert!(
        aligned.alignments.is_empty(),
        "the ledger holds it only where excluded: {aligned:?}"
    );
    assert!(aligned.documents_unavailable.is_empty());
}

/// An align scoped to a text reads it whole: a misquotation of the memoir,
/// where the quotation stands deep in a long paragraph that the lexical step
/// ranks below its `k` (the ledger, the account and eight short decoys
/// standing the quotation alone outrank it), and that no verbatim recall
/// finds (the misquotation's words are not the memoir's), is aligned there,
/// with its difference, once the memoir is named.
#[tokio::test]
async fn an_align_scoped_to_a_text_reads_it_whole_past_the_lexical_k() {
    let filler = "The weather that year was mild and the river ran high and slow past the mills. "
        .repeat(12);
    let memoir = format!("{filler}{QUOTE} {filler}\n");
    let mut extra: Vec<Doc> = (0..8)
        .map(|i| Doc {
            name: format!("decoy-{i}"),
            metadata: None,
            text: format!("{QUOTE} Decoy {i}.\n"),
        })
        .collect();
    extra.push(Doc {
        name: "memoir".into(),
        metadata: None,
        text: memoir.clone(),
    });
    let (_tmp, state) = harbour(&extra).await;
    let misquoted = "The ferry master faulted the tide tables for the delays in 1880.";
    let unscoped: AlignResponse = ok(
        &state,
        "/oicp/v1/align",
        json!({"quote": misquoted, "corpora": [CORPUS], "limit": 20}),
    )
    .await;
    assert!(!unscoped.alignments.is_empty(), "{unscoped:?}");
    assert!(
        unscoped
            .alignments
            .iter()
            .all(|a| a.span.document.source.id != "memoir"),
        "the lexical step ranks the memoir below k: {unscoped:?}"
    );
    let named: AlignResponse = ok(
        &state,
        "/oicp/v1/align",
        json!({"quote": misquoted, "corpora": [CORPUS], "documents": [name(&memoir)]}),
    )
    .await;
    let [found] = named.alignments.as_slice() else {
        panic!("one alignment, in the memoir: {named:?}");
    };
    assert_eq!(found.span.document.source.id, "memoir");
    assert_eq!(found.span.exact, QUOTE);
    assert!(
        found
            .differences
            .iter()
            .any(|d| d.kind == oicp_types::evidence::DifferenceKind::Substituted),
        "{found:?}"
    );
}

/// A malformed scope is refused by name before any work, never read as no
/// scope; search's refusal stays v0.6 §2.8's (`400`, an empty reply).
#[tokio::test]
async fn a_malformed_scope_is_refused_by_name() {
    let (_tmp, state) = harbour(&[]).await;
    let backwards = json!([{"text_sha256": name(LEDGER), "start": 9, "end": 3}]);
    for (path, body, reason) in [
        (
            "/oicp/v1/align",
            json!({"quote": QUOTE, "documents": ["okafor2019"]}),
            "not a text name",
        ),
        (
            "/oicp/v1/verify",
            json!({"unit": QUOTE, "tier": "fast", "exclude": [{"text_sha256": "x", "start": 0, "end": 1}]}),
            "not a text name",
        ),
        (
            "/oicp/v1/align",
            json!({"quote": QUOTE, "exclude": backwards}),
            "range outside text",
        ),
    ] {
        let (status, reply) = post(&state, path, body).await;
        assert_eq!(
            (status, reply["error"].as_str()),
            (StatusCode::BAD_REQUEST, Some(reason)),
            "{path}: {reply}"
        );
    }
    let (status, reply) = post(
        &state,
        "/v1/knowledge/search",
        json!({"query": "ferry", "exclude": backwards}),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{reply}");
    assert_eq!(reply["results"], json!([]));
}
