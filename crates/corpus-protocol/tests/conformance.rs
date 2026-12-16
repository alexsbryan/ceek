//! The conformance (`docs/PROTOCOL.md` §6): the fixture service and the
//! client, on the [`Transport`] seam. Every pass bar of the campaign's
//! protocol row is a test here, and each one's plant — the input that must
//! make it fail — has failed first (the landing commit names the plants).
//!
//! The cross-system run (the same suite from both repositories over a real
//! socket) is the campaign's P3/P6; this file pins the wire itself.

use std::cell::RefCell;

use serde::{Deserialize, Serialize};
use serde_json::json;

use corpus_protocol::client::ProtocolClient;
use corpus_protocol::wire::{
    self, ChunksBody, OpenRequest, QueryBody, RecordsBody, SearchBody, all_routes,
};
use corpus_protocol::{
    Answer, Capabilities, Chunk, ChunkId, CorpusId, CorpusMeta, CorpusRef, Custody, EmbedSpace,
    ModelStamp, PROTOCOL_VERSION, Progress, Provenance, Query, Record, RecordId, Refusal,
    SearchHit, SearchRequest, Source, Transport, TransportError,
};

// ─── the fixture corpus ─────────────────────────────────────────────────

/// The corpus as installed: two chunks, one record, the stamped ref.
fn served_ref() -> CorpusRef {
    CorpusRef {
        corpus_id: CorpusId::new("fixture-corpus"),
        recipe_hash: "recipe-sha-1".into(),
        embed_space: EmbedSpace {
            model: "fixture-embed".into(),
            dimension: 8,
            alias: None,
        },
        ontology_version: "ontology-v1".into(),
        prebuilt_sha: Some("prebuilt-sha-1".into()),
    }
}

/// A ref with one field bent — the mismatch cases.
fn bent_ref(bend: fn(&mut CorpusRef)) -> CorpusRef {
    let mut corpus = served_ref();
    bend(&mut corpus);
    corpus
}

fn fixture_source() -> Source {
    Source {
        id: "doc-1".into(),
        kind: "fixture".into(),
        uri: Some("file:///fixture/doc-1.md".into()),
        license: Some("CC0-1.0".into()),
        retrieved_at: None,
    }
}

fn fixture_provenance() -> Provenance {
    Provenance {
        source: fixture_source(),
        custody: Custody::Personal,
        derived: false,
        model: None,
        quote: Some("the fixture's own sentence".into()),
    }
}

fn fixture_chunk(id: &str, ordinal: u64) -> Chunk {
    Chunk {
        chunk_id: ChunkId::new(id),
        corpus_id: CorpusId::new("fixture-corpus"),
        doc_id: "doc-1".into(),
        text: format!("chunk {id} carries the needle for search"),
        content_hash: format!("sha256:{id}"),
        source: fixture_source(),
        custody: Custody::Personal,
        provenance: fixture_provenance(),
        ordinal,
    }
}

fn fixture_record() -> Record {
    Record {
        record_id: RecordId::new("record-1"),
        corpus_id: CorpusId::new("fixture-corpus"),
        kind: "fixture-fact".into(),
        fields: serde_json::Map::from_iter([(
            "statement".to_string(),
            json!("the fixture asserts one fact"),
        )]),
        per_document: json!({"doc-1": "one fact"}),
        derived: false,
        provenance: fixture_provenance(),
        custody: Custody::Personal,
        chunk_refs: vec![ChunkId::new("chunk-1")],
        ontology_version: "ontology-v1".into(),
    }
}

fn fixture_answer() -> Answer {
    Answer {
        records: vec![fixture_record()],
        chunks: vec![fixture_chunk("chunk-1", 0)],
        model_stamp: ModelStamp {
            model: "fixture-model".into(),
            alias: Some("reader".into()),
            version: None,
        },
        provenance: vec![fixture_provenance()],
    }
}

fn fixture_capabilities() -> Capabilities {
    Capabilities {
        protocol_version: PROTOCOL_VERSION.into(),
        corpora: vec![served_ref()],
        embed_spaces: vec![EmbedSpace {
            model: "fixture-embed".into(),
            dimension: 8,
            alias: None,
        }],
        ontology_versions: vec!["ontology-v1".into()],
        passes: vec!["document".into()],
        limits: [("max_batch".to_string(), 64)].into_iter().collect(),
        read_only: true,
    }
}

// ─── the fixture service ────────────────────────────────────────────────

/// The fixture service behind the client's [`Transport`]. It answers the
/// seven routes and nothing else.
///
/// `validate_open` is the service's own diligence on `open` (`docs/
/// PROTOCOL.md` §2: the service validates). Setting it false stands in a
/// misconfigured service, so the conformance can hold the *client* to its
/// half — it must refuse a mismatch itself (§5 step 3), not trust the
/// service to do it.
struct Fixture {
    protocol_version: String,
    validate_open: bool,
    seen: RefCell<Vec<String>>,
}

impl Fixture {
    fn new() -> Self {
        Self {
            protocol_version: PROTOCOL_VERSION.into(),
            validate_open: true,
            seen: RefCell::new(Vec::new()),
        }
    }

    fn with_version(version: &str) -> Self {
        Self {
            protocol_version: version.into(),
            ..Self::new()
        }
    }

    /// The misconfigured service: it accepts any ref at `open`.
    fn without_open_validation() -> Self {
        Self {
            validate_open: false,
            ..Self::new()
        }
    }

    fn refuse(&self, refusal: &Refusal) -> TransportError {
        TransportError::Status {
            status: 409,
            body: serde_json::to_string(&refusal.body()).expect("error body encodes"),
        }
    }

    fn capabilities(&self) -> Result<String, TransportError> {
        let mut capabilities = fixture_capabilities();
        capabilities.protocol_version = self.protocol_version.clone();
        self.answer(&capabilities)
    }

    fn open(&self, request: &OpenRequest) -> Result<String, TransportError> {
        let served = served_ref();
        if self.validate_open {
            if served.corpus_id != request.corpus.corpus_id {
                return Err(self.refuse(&Refusal::corpus_not_found(
                    request.corpus.corpus_id.as_str(),
                )));
            }
            if let Some(refusal) = request.corpus.mismatch(&served) {
                return Err(self.refuse(&refusal));
            }
        }
        let meta = CorpusMeta {
            corpus_ref: served,
            chunk_count: 2,
            record_count: 1,
            created: "2026-10-21T00:00:00Z".into(),
            passes: vec!["document".into()],
        };
        self.answer(&meta)
    }

    fn search(&self, request: &SearchRequest) -> Result<String, TransportError> {
        let hits: Vec<SearchHit> = if request.text.contains("needle") {
            vec![SearchHit {
                chunk_id: ChunkId::new("chunk-1"),
                score: 0.9,
                snippet: Some("the needle sentence".into()),
            }]
        } else {
            Vec::new()
        };
        self.answer(&hits)
    }

    fn chunks(&self, request: &ChunksBody) -> Result<String, TransportError> {
        let mut chunks = Vec::new();
        for id in &request.chunk_ids {
            match id.as_str() {
                "chunk-1" => chunks.push(fixture_chunk("chunk-1", 0)),
                "chunk-2" => chunks.push(fixture_chunk("chunk-2", 1)),
                absent => return Err(self.refuse(&Refusal::chunk_not_found(absent))),
            }
        }
        self.answer(&chunks)
    }

    fn records(&self, request: &RecordsBody) -> Result<String, TransportError> {
        for id in &request.record_ids {
            if id.as_str() != "record-1" {
                return Err(self.refuse(&Refusal::record_not_found(id.as_str())));
            }
        }
        let records: Vec<Record> = request
            .record_ids
            .iter()
            .map(|_| fixture_record())
            .collect();
        self.answer(&records)
    }

    fn query(&self, request: &QueryBody) -> Result<String, TransportError> {
        if request.query.text.trim().is_empty() {
            return Err(self.refuse(&Refusal::QueryInvalid {
                message: "the query names no question".into(),
            }));
        }
        self.answer(&fixture_answer())
    }

    fn status(&self, query: &str) -> Result<String, TransportError> {
        for pair in query.split('&') {
            let Some((key, value)) = pair.split_once('=') else {
                continue;
            };
            if key == "corpus_id" && value != "fixture-corpus" {
                return Err(self.refuse(&Refusal::corpus_not_found(value)));
            }
        }
        self.answer(&Progress {
            state: "ready".into(),
            processed: 2,
            total: 2,
            message: None,
        })
    }

    fn answer<S: Serialize>(&self, value: &S) -> Result<String, TransportError> {
        Ok(serde_json::to_string(value).expect("fixture body encodes"))
    }
}

impl Transport for Fixture {
    fn call(
        &self,
        method: &'static str,
        path: &str,
        body: Option<String>,
    ) -> Result<String, TransportError> {
        self.seen.borrow_mut().push(format!("{method} {path}"));
        let (route, query) = path.split_once('?').unwrap_or((path, ""));
        match (method, route) {
            ("GET", wire::CAPABILITIES) => self.capabilities(),
            ("POST", wire::CORPORA_OPEN) => self.open(&self.parse(&body)?),
            ("POST", wire::CORPORA_SEARCH) => {
                self.search(&self.parse::<SearchBody>(&body)?.request)
            }
            ("POST", wire::CORPORA_CHUNKS) => self.chunks(&self.parse(&body)?),
            ("POST", wire::CORPORA_RECORDS) => self.records(&self.parse(&body)?),
            ("POST", wire::CORPORA_QUERY) => self.query(&self.parse(&body)?),
            ("GET", wire::CORPORA_STATUS) => self.status(query),
            _ => Err(self.refuse(&Refusal::CapabilityUnavailable {
                message: format!("{method} {route} is not this protocol"),
            })),
        }
    }
}

impl Fixture {
    fn parse<B: for<'de> Deserialize<'de>>(
        &self,
        body: &Option<String>,
    ) -> Result<B, TransportError> {
        let bad_request = |message: String| TransportError::Status {
            status: 400,
            body: serde_json::to_string(&Refusal::Internal { message }.body())
                .expect("error body encodes"),
        };
        let Some(body) = body else {
            return Err(bad_request("the route needs a body".into()));
        };
        serde_json::from_str(body)
            .map_err(|error| bad_request(format!("the body does not parse: {error}")))
    }
}

// ─── the client under test ──────────────────────────────────────────────

fn client() -> ProtocolClient<Fixture> {
    ProtocolClient::new(Fixture::new())
}

fn lax_client() -> ProtocolClient<Fixture> {
    ProtocolClient::new(Fixture::without_open_validation())
}

/// A transport that never reaches a service.
struct Dead;

impl Transport for Dead {
    fn call(
        &self,
        _method: &'static str,
        _path: &str,
        _body: Option<String>,
    ) -> Result<String, TransportError> {
        Err(TransportError::Failed("connection refused".into()))
    }
}

// ─── the conformance ────────────────────────────────────────────────────

#[test]
fn the_round_trip_serves_every_read() {
    let dr = client();
    let capabilities = dr.capabilities().expect("capabilities");
    assert_eq!(capabilities.protocol_version, PROTOCOL_VERSION);
    assert!(capabilities.read_only);
    assert_eq!(capabilities.corpora.len(), 1);

    let meta = dr.open(&served_ref()).expect("open");
    assert_eq!(meta.chunk_count, 2);
    assert_eq!(meta.record_count, 1);
    assert_eq!(meta.corpus_ref, served_ref());

    let hits = dr
        .search(&served_ref(), &SearchRequest::new("the needle", 5))
        .expect("search");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].chunk_id, ChunkId::new("chunk-1"));

    let chunks = dr
        .chunks(
            &served_ref(),
            &[ChunkId::new("chunk-1"), ChunkId::new("chunk-2")],
        )
        .expect("chunks");
    assert_eq!(chunks.len(), 2);
    assert_eq!(chunks[1].ordinal, 1);
    assert_eq!(chunks[0].custody, Custody::Personal);
    assert_eq!(chunks[0].source.license.as_deref(), Some("CC0-1.0"));

    let records = dr
        .records(&served_ref(), &[RecordId::new("record-1")])
        .expect("records");
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].chunk_refs, vec![ChunkId::new("chunk-1")]);

    let answer = dr
        .query(
            &served_ref(),
            &Query {
                text: "what does the fixture assert?".into(),
                limit: Some(4),
            },
        )
        .expect("query");
    assert_eq!(answer.records.len(), 1);
    assert_eq!(answer.model_stamp.model, "fixture-model");

    let progress = dr.status(&served_ref()).expect("status");
    assert_eq!(progress.state, "ready");
    assert_eq!(progress.processed, 2);
}

#[test]
fn an_unsupported_version_refuses() {
    let dr = ProtocolClient::new(Fixture::with_version("0.0.1"));
    let refusal = dr.capabilities().expect_err("version mismatch refuses");
    assert!(matches!(refusal, Refusal::UnsupportedProtocol { .. }));
    assert!(refusal.message().contains("0.0.1"));
    assert!(refusal.message().contains(PROTOCOL_VERSION));
}

#[test]
fn an_unknown_corpus_refuses() {
    let refusal = client()
        .open(&bent_ref(|corpus| {
            corpus.corpus_id = CorpusId::new("no-such-corpus");
        }))
        .expect_err("unknown corpus refuses");
    assert!(matches!(refusal, Refusal::CorpusNotFound { .. }));
    assert!(refusal.message().contains("no-such-corpus"));
}

#[test]
fn a_recipe_mismatch_refuses() {
    let refusal = client()
        .open(&bent_ref(|corpus| {
            corpus.recipe_hash = "other-recipe".into()
        }))
        .expect_err("recipe mismatch refuses");
    assert!(matches!(refusal, Refusal::CorpusVersionMismatch { .. }));
    assert!(refusal.message().contains("other-recipe"));
}

#[test]
fn an_embed_space_mismatch_refuses() {
    let refusal = client()
        .open(&bent_ref(|corpus| {
            corpus.embed_space.model = "other-embed".into();
        }))
        .expect_err("embed mismatch refuses");
    assert!(matches!(refusal, Refusal::EmbedSpaceMismatch { .. }));
    assert!(refusal.message().contains("other-embed"));
}

#[test]
fn an_ontology_version_mismatch_refuses() {
    let refusal = client()
        .open(&bent_ref(|corpus| {
            corpus.ontology_version = "other-ontology".into()
        }))
        .expect_err("ontology mismatch refuses");
    assert!(matches!(refusal, Refusal::OntologyVersionMismatch { .. }));
    assert!(refusal.message().contains("other-ontology"));
}

#[test]
fn a_prebuilt_sha_mismatch_refuses() {
    let refusal = client()
        .open(&bent_ref(|corpus| {
            corpus.prebuilt_sha = Some("other-sha".into())
        }))
        .expect_err("prebuilt mismatch refuses");
    assert!(matches!(refusal, Refusal::CorpusVersionMismatch { .. }));
    assert!(refusal.message().contains("other-sha"));
}

/// §5 step 3 is the client's own duty: a service that accepts any ref
/// does not weaken the refusal.
#[test]
fn the_client_refuses_a_mismatch_even_when_the_service_does_not() {
    let dr = lax_client();

    let refusal = dr
        .open(&bent_ref(|corpus| {
            corpus.recipe_hash = "other-recipe".into()
        }))
        .expect_err("the client's own compare refuses");
    assert_eq!(refusal.code(), "corpus_version_mismatch", "{refusal}");

    let refusal = dr
        .open(&bent_ref(|corpus| {
            corpus.embed_space.model = "other-embed".into();
        }))
        .expect_err("the client's own compare refuses");
    assert_eq!(refusal.code(), "embed_space_mismatch", "{refusal}");

    let refusal = dr
        .open(&bent_ref(|corpus| {
            corpus.ontology_version = "other-ontology".into()
        }))
        .expect_err("the client's own compare refuses");
    assert_eq!(refusal.code(), "ontology_version_mismatch", "{refusal}");

    let refusal = dr
        .open(&bent_ref(|corpus| {
            corpus.prebuilt_sha = Some("other-sha".into())
        }))
        .expect_err("the client's own compare refuses");
    assert_eq!(refusal.code(), "corpus_version_mismatch", "{refusal}");
}

#[test]
fn a_missing_chunk_is_named() {
    let refusal = client()
        .chunks(
            &served_ref(),
            &[ChunkId::new("chunk-1"), ChunkId::new("chunk-9")],
        )
        .expect_err("the absent chunk is named");
    assert!(matches!(refusal, Refusal::ChunkNotFound { .. }));
    assert!(refusal.message().contains("chunk-9"), "{refusal}");
}

#[test]
fn a_missing_record_is_named() {
    let refusal = client()
        .records(&served_ref(), &[RecordId::new("record-9")])
        .expect_err("the absent record is named");
    assert!(matches!(refusal, Refusal::RecordNotFound { .. }));
    assert!(refusal.message().contains("record-9"), "{refusal}");
}

#[test]
fn an_empty_search_is_an_empty_list_not_an_error() {
    let hits = client()
        .search(
            &served_ref(),
            &SearchRequest::new("nothing matches this", 5),
        )
        .expect("an empty search is a valid empty list");
    assert!(hits.is_empty());
}

#[test]
fn an_invalid_query_is_named() {
    let refusal = client()
        .query(
            &served_ref(),
            &Query {
                text: "   ".into(),
                limit: None,
            },
        )
        .expect_err("an invalid query is named");
    assert!(matches!(refusal, Refusal::QueryInvalid { .. }));
}

#[test]
fn a_transport_failure_is_named_never_empty() {
    let refusal = ProtocolClient::new(Dead)
        .capabilities()
        .expect_err("a dead transport is named");
    assert!(matches!(refusal, Refusal::Internal { .. }));
    assert!(
        refusal.message().contains("connection refused"),
        "{refusal}"
    );
}

/// An error code this wire version does not know is a protocol failure the
/// client names — never dropped into a generic silence.
#[test]
fn an_unknown_error_code_is_named() {
    struct Strange;
    impl Transport for Strange {
        fn call(
            &self,
            _method: &'static str,
            _path: &str,
            _body: Option<String>,
        ) -> Result<String, TransportError> {
            Err(TransportError::Status {
                status: 599,
                body: json!({"code": "warp_breach", "message": "the nacelles are offline"})
                    .to_string(),
            })
        }
    }
    let refusal = ProtocolClient::new(Strange)
        .capabilities()
        .expect_err("the strange code is named");
    assert!(matches!(refusal, Refusal::Internal { .. }));
    assert!(refusal.message().contains("warp_breach"), "{refusal}");
}

/// The route log is the read-only contract: every call the client makes is
/// one of the seven routes (`docs/PROTOCOL.md` §6). The admin — build,
/// enrich, snapshot, install — is not representable on this client.
#[test]
fn the_client_never_leaves_the_seven_routes() {
    let fixture = Fixture::new();
    let dr = ProtocolClient::new(fixture);
    let served = served_ref();
    let reads_served = [
        dr.capabilities().is_ok(),
        dr.open(&served).is_ok(),
        dr.search(&served, &SearchRequest::new("the needle", 5))
            .is_ok(),
        dr.chunks(&served, &[ChunkId::new("chunk-1")]).is_ok(),
        dr.records(&served, &[RecordId::new("record-1")]).is_ok(),
        dr.query(
            &served,
            &Query {
                text: "what does the fixture assert?".into(),
                limit: None,
            },
        )
        .is_ok(),
        dr.status(&served).is_ok(),
    ];
    assert!(
        reads_served.iter().all(|answered| *answered),
        "every read answers on the fixture"
    );

    for call in dr.transport().seen.borrow().iter() {
        let route = call.split(' ').nth(1).expect("the log names the route");
        let base = route.split('?').next().expect("a route");
        assert!(
            all_routes().contains(&base),
            "the client called {route}, which is not the protocol"
        );
    }
}
