//! Consent-bound acquisition: no grant, scope, release class, destination
//! policy, redirects, failures, truncation, debits, provenance and cancellation.
use ceek::acquisition::{
    Acquirer, AcquisitionError, AcquisitionPort, AdmitOriginal, Budget, FetchPort, FetchRequest,
    GapAcquisition, Grant, LocalOnly, Original, Provider, ReleaseClass, SearchHit, SearchPort,
    SearchRequest, Transport, TransportError, TransportRequest, TransportResponse,
};
use ceek_corpus::{Recipe, Snapshot, Store};
use ceek_research::{Budget as ResearchBudget, Estate, Parent, Plan, ResearchPort};
use corpus_protocol::{
    Answer, Citation, CorpusRef, Custody, Fact, Passage, Query, Read, Refusal, Row, SemanticSupport,
};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    fs,
    path::Path,
    rc::Rc,
    time::Duration,
};

#[derive(Clone)]
enum Reply {
    Response(TransportResponse),
    Error(String),
}

struct FakeState {
    calls: Vec<TransportRequest>,
    replies: VecDeque<Reply>,
}

#[derive(Clone)]
struct FakeTransport {
    state: Rc<RefCell<FakeState>>,
}

impl FakeTransport {
    fn new(replies: impl IntoIterator<Item = Reply>) -> Self {
        Self {
            state: Rc::new(RefCell::new(FakeState {
                calls: Vec::new(),
                replies: replies.into_iter().collect(),
            })),
        }
    }
    fn calls(&self) -> Vec<TransportRequest> {
        self.state.borrow().calls.clone()
    }
    fn count(&self) -> usize {
        self.state.borrow().calls.len()
    }
}

impl Transport for FakeTransport {
    fn send(&mut self, request: &TransportRequest) -> Result<TransportResponse, TransportError> {
        let mut state = self.state.borrow_mut();
        state.calls.push(request.clone());
        match state.replies.pop_front() {
            Some(Reply::Response(response)) => Ok(response),
            Some(Reply::Error(reason)) => Err(TransportError::new(reason)),
            None => Err(TransportError::new("unexpected fake call")),
        }
    }
}

fn response(status: u16, headers: &[(&str, &str)], body: &[u8]) -> TransportResponse {
    TransportResponse::new(
        status,
        headers
            .iter()
            .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
            .collect(),
        body.to_vec(),
    )
}

fn search_json(urls: &[&str]) -> Vec<u8> {
    let results: Vec<_> = urls
        .iter()
        .map(|url| json!({"url": url, "title": "Synthetic", "snippet": "Snippet"}))
        .collect();
    serde_json::to_vec(&json!({"results": results})).unwrap()
}

fn provider() -> Provider {
    Provider::new("fake-provider", "https://provider.example.test/search").unwrap()
}

fn grant() -> Grant {
    Grant {
        id: "grant-1".into(),
        provider: "fake-provider".into(),
        scope: "run-1".into(),
        release_floor: ReleaseClass::PublicWeb,
        destinations: vec!["provider.example.test".into(), "docs.example.test".into()],
    }
}

fn budget(searches: usize, fetches: usize) -> Budget {
    Budget { searches, fetches }
}

fn search_request(query: &str) -> SearchRequest {
    SearchRequest {
        scope: "run-1".into(),
        query: query.into(),
        release: ReleaseClass::PublicWeb,
        limit: 3,
    }
}

fn fetch_request(url: &str) -> FetchRequest {
    FetchRequest {
        scope: "run-1".into(),
        url: url.into(),
        release: ReleaseClass::PublicWeb,
    }
}

#[test]
fn no_grant_is_local_only_and_makes_zero_calls() {
    let fake = FakeTransport::new([Reply::Response(response(
        200,
        &[],
        &search_json(&["https://docs.example.test/a"]),
    ))]);
    let mut acq = Acquirer::new(provider(), Box::new(fake.clone()), None, budget(3, 3)).unwrap();
    assert_eq!(
        acq.search(&search_request("synthetic query")),
        Err(AcquisitionError::NoGrant)
    );
    assert_eq!(
        acq.fetch(&fetch_request("https://docs.example.test/a")),
        Err(AcquisitionError::NoGrant)
    );
    assert_eq!(fake.count(), 0);
    assert_eq!(acq.spent(), Budget::default());
    assert_eq!(acq.remaining(), budget(3, 3));

    let mut local = LocalOnly;
    assert_eq!(
        local.search(&search_request("synthetic query")),
        Err(AcquisitionError::NoGrant)
    );
    assert_eq!(
        local.fetch(&fetch_request("https://docs.example.test/a")),
        Err(AcquisitionError::NoGrant)
    );
    fn assert_port(_: &mut impl AcquisitionPort) {}
    assert_port(&mut local);
    // The working HTTP adapter can be constructed offline and stays local-only
    // without a grant.
    let _ = ceek::acquisition::HttpTransport::new(Duration::from_secs(1));
    let mut http = Acquirer::http(provider(), None, budget(1, 1)).unwrap();
    assert_eq!(
        http.search(&search_request("synthetic query")),
        Err(AcquisitionError::NoGrant)
    );
}

#[test]
fn scope_release_and_destination_are_enforced_before_any_call() {
    let fake = FakeTransport::new([]);
    let mut acq = Acquirer::new(
        provider(),
        Box::new(fake.clone()),
        Some(grant()),
        budget(4, 4),
    )
    .unwrap();

    let mut request = search_request("synthetic query");
    request.scope = "run-2".into();
    assert_eq!(
        acq.search(&request),
        Err(AcquisitionError::ScopeMismatch {
            expected: "run-1".into(),
            got: "run-2".into(),
        })
    );

    let mut request = search_request("private payload");
    request.release = ReleaseClass::Personal;
    assert_eq!(
        acq.search(&request),
        Err(AcquisitionError::ReleaseDenied {
            requested: ReleaseClass::Personal,
            floor: ReleaseClass::PublicWeb,
        })
    );
    let mut request = fetch_request("https://docs.example.test/private");
    request.release = ReleaseClass::Personal;
    assert_eq!(
        acq.fetch(&request),
        Err(AcquisitionError::ReleaseDenied {
            requested: ReleaseClass::Personal,
            floor: ReleaseClass::PublicWeb,
        })
    );

    assert_eq!(
        acq.fetch(&fetch_request("https://evil.example.test/x")),
        Err(AcquisitionError::DestinationDenied {
            host: "evil.example.test".into(),
        })
    );
    assert!(matches!(
        acq.fetch(&fetch_request("https://user:pass@docs.example.test/x")),
        Err(AcquisitionError::InvalidDestination(_))
    ));

    let mut wrong = grant();
    wrong.provider = "other-provider".into();
    let error = Acquirer::new(
        provider(),
        Box::new(fake.clone()),
        Some(wrong),
        budget(4, 4),
    )
    .unwrap_err();
    assert_eq!(
        error,
        AcquisitionError::ProviderDenied {
            provider: "fake-provider".into(),
        }
    );

    let other_provider =
        Provider::new("fake-provider", "https://other.example.test/search").unwrap();
    let mut other_acq = Acquirer::new(
        other_provider,
        Box::new(fake.clone()),
        Some(grant()),
        budget(4, 4),
    )
    .unwrap();
    assert_eq!(
        other_acq.search(&search_request("synthetic query")),
        Err(AcquisitionError::DestinationDenied {
            host: "other.example.test".into(),
        })
    );

    assert_eq!(fake.count(), 0);
    assert_eq!(acq.spent(), Budget::default());
    assert_eq!(other_acq.spent(), Budget::default());
}

#[test]
fn release_floor_covers_downward_only_and_unknown_never_releases() {
    let fake = FakeTransport::new([
        Reply::Response(response(200, &[], &search_json(&[]))),
        Reply::Response(response(200, &[], &search_json(&[]))),
        Reply::Response(response(200, &[], b"private bytes")),
    ]);
    let mut peer = grant();
    peer.release_floor = ReleaseClass::Peer;
    let mut acq = Acquirer::new(
        provider(),
        Box::new(fake.clone()),
        Some(peer),
        budget(10, 10),
    )
    .unwrap();
    let mut request = search_request("public");
    assert!(acq.search(&request).is_ok());
    request.release = ReleaseClass::Peer;
    assert!(acq.search(&request).is_ok());
    request.release = ReleaseClass::Personal;
    assert_eq!(
        acq.search(&request),
        Err(AcquisitionError::ReleaseDenied {
            requested: ReleaseClass::Personal,
            floor: ReleaseClass::Peer,
        })
    );
    request.release = ReleaseClass::Unknown;
    assert_eq!(
        acq.search(&request),
        Err(AcquisitionError::ReleaseDenied {
            requested: ReleaseClass::Unknown,
            floor: ReleaseClass::Peer,
        })
    );

    let mut personal = grant();
    personal.release_floor = ReleaseClass::Personal;
    let mut acq_personal = Acquirer::new(
        provider(),
        Box::new(fake.clone()),
        Some(personal),
        budget(1, 2),
    )
    .unwrap();
    let mut request = fetch_request("https://docs.example.test/private");
    request.release = ReleaseClass::Personal;
    let original = acq_personal.fetch(&request).unwrap();
    assert_eq!(original.provenance.custody, Custody::Personal);
    assert_eq!(fake.count(), 3);
    assert_eq!(
        acq.spent(),
        Budget {
            searches: 2,
            fetches: 0,
        }
    );
    assert_eq!(
        acq_personal.spent(),
        Budget {
            searches: 0,
            fetches: 1,
        }
    );
}

#[test]
fn redirect_is_refused_without_following_or_leaking_location() {
    let fake = FakeTransport::new([Reply::Response(response(
        302,
        &[(
            "Location",
            "https://evil.example.test/secret?token=topsecret",
        )],
        b"",
    ))]);
    let mut acq = Acquirer::new(
        provider(),
        Box::new(fake.clone()),
        Some(grant()),
        budget(2, 2),
    )
    .unwrap();
    let error = acq
        .fetch(&fetch_request("https://docs.example.test/start"))
        .unwrap_err();
    assert_eq!(
        error,
        AcquisitionError::RedirectDenied {
            destination: Some("evil.example.test".into()),
        }
    );
    assert!(!error.to_string().contains("topsecret"));
    assert!(!error.to_string().contains("secret"));
    assert_eq!(fake.count(), 1);
    assert_eq!(
        acq.spent(),
        Budget {
            searches: 0,
            fetches: 1,
        }
    );

    let fake = FakeTransport::new([Reply::Response(response(
        301,
        &[("Location", "https://docs.example.test/other")],
        b"",
    ))]);
    let mut acq = Acquirer::new(
        provider(),
        Box::new(fake.clone()),
        Some(grant()),
        budget(1, 1),
    )
    .unwrap();
    assert_eq!(
        acq.fetch(&fetch_request("https://docs.example.test/start")),
        Err(AcquisitionError::RedirectDenied {
            destination: Some("docs.example.test".into()),
        })
    );
    assert_eq!(fake.count(), 1);
}

#[test]
fn failed_fetch_surfaces_transport_and_status_failures_with_debits() {
    let fake = FakeTransport::new([
        Reply::Error("connection refused".into()),
        Reply::Response(response(503, &[], b"unavailable")),
        Reply::Response(response(200, &[], b"ok bytes")),
    ]);
    let mut acq = Acquirer::new(
        provider(),
        Box::new(fake.clone()),
        Some(grant()),
        budget(0, 3),
    )
    .unwrap();
    assert_eq!(
        acq.fetch(&fetch_request("https://docs.example.test/a")),
        Err(AcquisitionError::Transport("connection refused".into()))
    );
    assert_eq!(
        acq.fetch(&fetch_request("https://docs.example.test/b")),
        Err(AcquisitionError::HttpStatus(503))
    );
    assert_eq!(
        acq.spent(),
        Budget {
            searches: 0,
            fetches: 2,
        }
    );
    assert_eq!(
        acq.remaining(),
        Budget {
            searches: 0,
            fetches: 1,
        }
    );
    let original = acq
        .fetch(&fetch_request("https://docs.example.test/c"))
        .unwrap();
    assert_eq!(original.bytes, b"ok bytes");
    assert_eq!(fake.count(), 3);
}

#[test]
fn truncated_or_oversized_response_is_refused_not_silently_cut() {
    let fake = FakeTransport::new([
        Reply::Response(response(200, &[], b"0123456789abcdefX")),
        Reply::Response(response(200, &[("Content-Length", "999")], b"short")),
        Reply::Response(response(200, &[("Content-Length", "12")], b"0123456789")),
        Reply::Response(response(
            200,
            &[("Content-Length", "16")],
            b"0123456789abcdef",
        )),
    ]);
    let provider = provider().with_max_response_bytes(16);
    let mut acq = Acquirer::new(
        provider.clone(),
        Box::new(fake.clone()),
        Some(grant()),
        budget(0, 4),
    )
    .unwrap();
    for url in [
        "https://docs.example.test/a",
        "https://docs.example.test/b",
        "https://docs.example.test/c",
    ] {
        assert_eq!(
            acq.fetch(&fetch_request(url)),
            Err(AcquisitionError::Truncated { limit: 16 })
        );
    }
    let original = acq
        .fetch(&fetch_request("https://docs.example.test/d"))
        .unwrap();
    assert_eq!(original.bytes.len(), 16);
    assert_eq!(fake.count(), 4);

    let fake_search = FakeTransport::new([Reply::Response(response(
        200,
        &[],
        b"{\"results\":[]}padding",
    ))]);
    let mut acq_search = Acquirer::new(
        provider,
        Box::new(fake_search.clone()),
        Some(grant()),
        budget(1, 0),
    )
    .unwrap();
    assert_eq!(
        acq_search.search(&search_request("q")),
        Err(AcquisitionError::Truncated { limit: 16 })
    );
    assert_eq!(fake_search.count(), 1);
}

#[test]
fn budget_exhaustion_refuses_before_call_with_exact_fake_counts() {
    let fake = FakeTransport::new([
        Reply::Response(response(200, &[], &search_json(&[]))),
        Reply::Response(response(200, &[], &search_json(&[]))),
        Reply::Response(response(200, &[], b"one fetch")),
    ]);
    let mut acq = Acquirer::new(
        provider(),
        Box::new(fake.clone()),
        Some(grant()),
        budget(2, 1),
    )
    .unwrap();
    acq.search(&search_request("one")).unwrap();
    acq.search(&search_request("two")).unwrap();
    assert_eq!(
        acq.search(&search_request("three")),
        Err(AcquisitionError::BudgetExhausted {
            kind: "search".into(),
        })
    );
    assert_eq!(fake.count(), 2);
    acq.fetch(&fetch_request("https://docs.example.test/a"))
        .unwrap();
    assert_eq!(
        acq.fetch(&fetch_request("https://docs.example.test/b")),
        Err(AcquisitionError::BudgetExhausted {
            kind: "fetch".into(),
        })
    );
    assert_eq!(fake.count(), 3);
    assert_eq!(
        acq.spent(),
        Budget {
            searches: 2,
            fetches: 1,
        }
    );
    assert_eq!(
        acq.remaining(),
        Budget {
            searches: 0,
            fetches: 0,
        }
    );
    let calls = fake.calls();
    assert_eq!(calls[0].method, "POST");
    assert_eq!(calls[1].url, "https://provider.example.test/search");
    assert_eq!(calls[2].method, "GET");
    assert_eq!(calls[2].url, "https://docs.example.test/a");
}

#[test]
fn fetched_bytes_bind_to_provenance_and_artifacts_have_no_secrets() {
    let fake = FakeTransport::new([
        Reply::Response(response(
            200,
            &[],
            &search_json(&["https://docs.example.test/a"]),
        )),
        Reply::Response(response(
            200,
            &[("Content-Type", "text/plain")],
            b"synthetic original bytes",
        )),
        Reply::Response(response(200, &[], b"second original")),
    ]);
    let provider = provider().with_credential("Bearer top-secret-token");
    let mut acq = Acquirer::new(
        provider.clone(),
        Box::new(fake.clone()),
        Some(grant()),
        budget(1, 2),
    )
    .unwrap();
    let response = acq
        .search(&search_request("private query sentinel"))
        .unwrap();
    assert_eq!(
        response.hits,
        vec![SearchHit {
            url: "https://docs.example.test/a".into(),
            title: "Synthetic".into(),
            snippet: "Snippet".into(),
        }]
    );
    let calls = fake.calls();
    assert_eq!(
        calls[0]
            .headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("authorization"))
            .map(|(_, value)| value.as_str()),
        Some("Bearer top-secret-token")
    );
    assert!(
        String::from_utf8_lossy(calls[0].body.as_deref().unwrap())
            .contains("private query sentinel")
    );

    let original = acq
        .fetch(&fetch_request("https://docs.example.test/a"))
        .unwrap();
    let calls = fake.calls();
    assert!(
        calls[1]
            .headers
            .iter()
            .all(|(name, _)| !name.eq_ignore_ascii_case("authorization"))
    );
    assert_eq!(original.provenance.provider, "fake-provider");
    assert_eq!(original.provenance.scope, "run-1");
    assert_eq!(original.provenance.origin, "https://docs.example.test/a");
    assert_eq!(original.provenance.release, ReleaseClass::PublicWeb);
    assert_eq!(original.provenance.custody, Custody::Public);
    assert_eq!(
        original.provenance.content_type.as_deref(),
        Some("text/plain")
    );
    assert_eq!(
        original.provenance.length,
        b"synthetic original bytes".len()
    );
    assert_eq!(
        original.provenance.sha256,
        format!("{:x}", Sha256::digest(b"synthetic original bytes"))
    );
    original.verify().unwrap();
    let document = original.document("doc-a").unwrap();
    assert_eq!(document.origin, "https://docs.example.test/a");
    assert_eq!(document.text, "synthetic original bytes");
    assert_eq!(document.custody, Custody::Public);

    let mut tampered = original.clone();
    tampered.bytes[0] ^= 1;
    assert_eq!(tampered.verify(), Err(AcquisitionError::DigestMismatch));

    let grant_json = serde_json::to_string(&grant()).unwrap();
    let original_json = serde_json::to_string(&original).unwrap();
    let response_json = serde_json::to_string(&response).unwrap();
    let provider_debug = format!("{provider:?}");
    let request_debug = format!("{:?}", calls[0]);
    let denied = acq
        .search(&search_request("private query sentinel"))
        .unwrap_err();
    let denied_json = serde_json::to_string(&denied).unwrap();
    for artifact in [
        &grant_json,
        &original_json,
        &response_json,
        &provider_debug,
        &request_debug,
        &denied_json,
        &denied.to_string(),
    ] {
        assert!(!artifact.contains("top-secret-token"), "{artifact}");
        assert!(!artifact.contains("private query sentinel"), "{artifact}");
    }

    let second = acq
        .fetch(&fetch_request("https://docs.example.test/b"))
        .unwrap();
    assert_eq!(second.bytes, b"second original");
    assert_eq!(fake.count(), 3);
}

#[test]
fn cancellation_surfaces_before_call_and_after_a_committed_debit() {
    let fake = FakeTransport::new([]);
    let mut acq = Acquirer::new(
        provider(),
        Box::new(fake.clone()),
        Some(grant()),
        budget(2, 1),
    )
    .unwrap();
    let cancel = acq.cancellation();
    cancel.cancel();
    assert_eq!(
        acq.search(&search_request("blocked")),
        Err(AcquisitionError::Cancelled)
    );
    assert_eq!(
        acq.fetch(&fetch_request("https://docs.example.test/a")),
        Err(AcquisitionError::Cancelled)
    );
    assert_eq!(fake.count(), 0);
    assert_eq!(acq.spent(), Budget::default());

    let fake = FakeTransport::new([
        Reply::Response(response(200, &[], &search_json(&[]))),
        Reply::Response(response(200, &[], &search_json(&[]))),
    ]);
    let mut acq = Acquirer::new(
        provider(),
        Box::new(fake.clone()),
        Some(grant()),
        budget(2, 1),
    )
    .unwrap();
    let cancel = acq.cancellation();
    acq.search(&search_request("allowed")).unwrap();
    cancel.cancel();
    assert_eq!(
        acq.search(&search_request("cancelled")),
        Err(AcquisitionError::Cancelled)
    );
    assert_eq!(fake.count(), 1);
    assert_eq!(
        acq.spent(),
        Budget {
            searches: 1,
            fetches: 0,
        }
    );
}

#[test]
fn search_response_is_validated_and_bounded() {
    let fake = FakeTransport::new([
        Reply::Response(response(200, &[], b"not json")),
        Reply::Response(response(
            200,
            &[],
            &search_json(&["https://docs.example.test/a", "https://docs.example.test/b"]),
        )),
        Reply::Response(response(200, &[], &search_json(&["not a url"]))),
    ]);
    let mut acq = Acquirer::new(
        provider(),
        Box::new(fake.clone()),
        Some(grant()),
        budget(3, 0),
    )
    .unwrap();
    let mut request = search_request("q");
    request.limit = 1;
    assert!(matches!(
        acq.search(&request),
        Err(AcquisitionError::InvalidResponse(_))
    ));
    assert!(matches!(
        acq.search(&request),
        Err(AcquisitionError::InvalidResponse(_))
    ));
    assert!(matches!(
        acq.search(&request),
        Err(AcquisitionError::InvalidDestination(_))
    ));
    assert_eq!(fake.count(), 3);

    let fake = FakeTransport::new([]);
    let mut acq = Acquirer::new(
        provider(),
        Box::new(fake.clone()),
        Some(grant()),
        budget(1, 0),
    )
    .unwrap();
    let mut request = search_request("q");
    request.limit = 0;
    assert!(matches!(
        acq.search(&request),
        Err(AcquisitionError::InvalidRequest(_))
    ));
    assert_eq!(fake.count(), 0);
    assert_eq!(acq.spent(), Budget::default());
}

fn build_corpus(dir: &Path, corpus: &str, records: &[(&str, &str, &str)]) -> Snapshot {
    fs::create_dir_all(dir).unwrap();
    let recipe_path = dir.join("recipe.json");
    fs::write(
        &recipe_path,
        serde_json::to_vec(&json!({
            "corpus": corpus,
            "scope": format!("Synthetic records for {corpus}"),
            "custody": "Personal",
            "split_headings": false,
            "ontology": { "fields": { "record.cost": "One" } },
            "rules": [{
                "field": "record.cost",
                "pattern": "cost (?<value>£[0-9]+)",
                "subject": "record"
            }]
        }))
        .unwrap(),
    )
    .unwrap();
    let records_path = dir.join("records.jsonl");
    let mut body = String::new();
    for (id, content, url) in records {
        let line = json!({ "id": id, "content": content, "url": url });
        body.push_str(&serde_json::to_string(&line).unwrap());
        body.push('\n');
    }
    fs::write(&records_path, body).unwrap();
    let recipe = Recipe::load(&recipe_path).unwrap();
    let docs = recipe.sources(&records_path).unwrap();
    Store::new(dir.join("store")).build(&recipe, docs).unwrap()
}

struct Port<'a>(&'a Snapshot);
impl Read for Port<'_> {
    fn reference(&self) -> &CorpusRef {
        self.0.reference()
    }
    fn query(&self, query: &Query) -> Result<Answer, Refusal> {
        self.0.query(query)
    }
    fn reopen(&self, citation: &Citation) -> Result<Passage, Refusal> {
        self.0.reopen(citation)
    }
}
impl ResearchPort for Port<'_> {
    fn support(&self, claim: &Fact, passage: &Passage) -> SemanticSupport {
        ceek_evidence::support(passage, claim)
    }
}

struct CountingAdmit {
    calls: Rc<Cell<usize>>,
}
impl AdmitOriginal for CountingAdmit {
    fn admit(&mut self, _original: &Original) -> Result<Vec<Row>, AcquisitionError> {
        self.calls.set(self.calls.get() + 1);
        Ok(Vec::new())
    }
}

#[test]
fn estate_budget_exhausted_gaps_make_zero_fake_calls() {
    let temp = tempfile::tempdir().unwrap();
    let snapshot = build_corpus(
        &temp.path().join("corpus"),
        "synthetic",
        &[("a1", "Record cost £10", "https://example.test/a")],
    );
    let port = Port(&snapshot);
    let estate = Estate::new(vec![&port]).unwrap();
    let fake = FakeTransport::new([Reply::Response(response(200, &[], &search_json(&[])))]);
    let acq = Acquirer::new(
        provider(),
        Box::new(fake.clone()),
        Some(grant()),
        budget(4, 4),
    )
    .unwrap();
    let admitted = Rc::new(Cell::new(0));
    let mut gap = GapAcquisition::new(
        acq,
        CountingAdmit {
            calls: admitted.clone(),
        },
        "run-1",
        ReleaseClass::PublicWeb,
    );
    let mut parent = Parent::new(
        &estate,
        "parent",
        ResearchBudget {
            searches: 4,
            fetches: 4,
            rounds: 2,
        },
    )
    .unwrap();

    // The target was never surveyed locally: every gap is budget-exhausted.
    let plan = Plan {
        question: "zero".into(),
        targets: vec![Query::field("record.cost")],
        searches: 0,
        fetches: 1,
        rounds: 1,
    };
    let outcome = estate.follow_up(&mut parent, plan, &mut gap).unwrap();
    assert!(
        outcome
            .gaps
            .iter()
            .all(|gap| gap.contains("search budget exhausted")),
        "{:?}",
        outcome.gaps
    );
    assert!(outcome.acquisition_requested);
    assert_eq!(fake.count(), 0);
    assert_eq!(admitted.get(), 0);

    // One local survey consumes the plan's single search, so a non-exhausted
    // gap for that target still makes no external call.
    let plan = Plan {
        question: "one".into(),
        targets: vec![
            Query {
                field: "record.cost".into(),
                subject: Some("missing".into()),
                value: None,
            },
            Query::field("record.cost"),
        ],
        searches: 1,
        fetches: 1,
        rounds: 1,
    };
    let outcome = estate.follow_up(&mut parent, plan, &mut gap).unwrap();
    assert_eq!(outcome.gaps.len(), 2);
    assert!(
        outcome.gaps[0].contains("SearchedNotFound"),
        "{:?}",
        outcome.gaps
    );
    assert!(
        outcome.gaps[1].contains("search budget exhausted"),
        "{:?}",
        outcome.gaps
    );
    assert_eq!(fake.count(), 0);
    assert_eq!(admitted.get(), 0);
}

#[test]
fn gap_acquisition_uses_remaining_plan_search_after_local_survey() {
    let temp = tempfile::tempdir().unwrap();
    let snapshot = build_corpus(
        &temp.path().join("corpus"),
        "synthetic",
        &[("a1", "Record cost £10", "https://example.test/a")],
    );
    let port = Port(&snapshot);
    let estate = Estate::new(vec![&port]).unwrap();
    let fake = FakeTransport::new([
        Reply::Response(response(
            200,
            &[],
            &search_json(&["https://docs.example.test/a"]),
        )),
        Reply::Response(response(200, &[], b"external original")),
    ]);
    let acq = Acquirer::new(
        provider(),
        Box::new(fake.clone()),
        Some(grant()),
        budget(4, 4),
    )
    .unwrap();
    let admitted = Rc::new(Cell::new(0));
    let mut gap = GapAcquisition::new(
        acq,
        CountingAdmit {
            calls: admitted.clone(),
        },
        "run-1",
        ReleaseClass::PublicWeb,
    );
    let mut parent = Parent::new(
        &estate,
        "parent",
        ResearchBudget {
            searches: 4,
            fetches: 4,
            rounds: 2,
        },
    )
    .unwrap();
    let plan = Plan {
        question: "external".into(),
        targets: vec![Query {
            field: "record.cost".into(),
            subject: Some("missing".into()),
            value: None,
        }],
        searches: 3,
        fetches: 1,
        rounds: 1,
    };
    let outcome = estate.follow_up(&mut parent, plan, &mut gap).unwrap();
    assert!(outcome.acquisition_requested);
    assert_eq!(fake.count(), 2);
    assert_eq!(admitted.get(), 1);
    let calls = fake.calls();
    assert_eq!(calls[0].method, "POST");
    assert_eq!(calls[1].url, "https://docs.example.test/a");
    assert_eq!(
        gap.acquirer().spent(),
        Budget {
            searches: 1,
            fetches: 1,
        }
    );
}

#[test]
fn backslash_in_url_is_refused_before_any_call() {
    // WHATWG parsers (ureq's included) end an http(s) authority at `\`, so
    // `attacker.test\x.example.test` would connect to attacker.test while a
    // suffix check on the raw authority sees a host under *.example.test.
    let fake = FakeTransport::new([]);
    let mut wide = grant();
    wide.destinations = vec!["provider.example.test".into(), "*.example.test".into()];
    let mut acq =
        Acquirer::new(provider(), Box::new(fake.clone()), Some(wide), budget(4, 4)).unwrap();
    for url in [
        "http://attacker.test\\x.example.test/",
        "https://attacker.test\\.docs.example.test/a",
        "https://docs.example.test\\@attacker.test/",
        "https://docs.example.test/a\\b",
    ] {
        assert!(
            matches!(
                acq.fetch(&fetch_request(url)),
                Err(AcquisitionError::InvalidDestination(_))
            ),
            "{url}"
        );
    }
    assert_eq!(fake.count(), 0);
    assert_eq!(acq.spent(), Budget::default());
}

#[test]
fn gap_acquisition_caps_external_fetches_at_the_child_plan() {
    let temp = tempfile::tempdir().unwrap();
    let snapshot = build_corpus(
        &temp.path().join("corpus"),
        "synthetic",
        &[("a1", "Record cost £10", "https://example.test/a")],
    );
    let port = Port(&snapshot);
    let estate = Estate::new(vec![&port]).unwrap();
    let fake = FakeTransport::new([
        Reply::Response(response(
            200,
            &[],
            &search_json(&[
                "https://docs.example.test/a",
                "https://docs.example.test/b",
                "https://docs.example.test/c",
            ]),
        )),
        Reply::Response(response(200, &[], b"original a")),
        Reply::Response(response(200, &[], b"original b")),
        Reply::Response(response(200, &[], b"original c")),
    ]);
    let acq = Acquirer::new(
        provider(),
        Box::new(fake.clone()),
        Some(grant()),
        budget(4, 4),
    )
    .unwrap();
    let admitted = Rc::new(Cell::new(0));
    let mut gap = GapAcquisition::new(
        acq,
        CountingAdmit {
            calls: admitted.clone(),
        },
        "run-1",
        ReleaseClass::PublicWeb,
    )
    .with_limits(5, 3);
    let mut parent = Parent::new(
        &estate,
        "parent",
        ResearchBudget {
            searches: 4,
            fetches: 4,
            rounds: 2,
        },
    )
    .unwrap();
    // The child debits one fetch from its parent, so it makes one external
    // fetch even though the grant and the per-search limit would allow three.
    let plan = Plan {
        question: "capped".into(),
        targets: vec![Query {
            field: "record.cost".into(),
            subject: Some("missing".into()),
            value: None,
        }],
        searches: 3,
        fetches: 1,
        rounds: 1,
    };
    let outcome = estate.follow_up(&mut parent, plan, &mut gap).unwrap();
    assert!(outcome.acquisition_requested);
    assert_eq!(fake.count(), 2);
    assert_eq!(admitted.get(), 1);
    assert_eq!(
        gap.acquirer().spent(),
        Budget {
            searches: 1,
            fetches: 1,
        }
    );
}
