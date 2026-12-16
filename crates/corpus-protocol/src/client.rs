//! The read-only client — the handshake and the seven reads
//! (`docs/PROTOCOL.md` §5). The client holds the contract's client side:
//! it refuses an unsupported version, refuses a ref that does not match
//! the opened corpus *before any read goes out*, and maps every error body
//! to the [`Refusal`] vocabulary — a missing id arrives named, never as an
//! empty success.
//!
//! It is generic over [`Transport`], so the conformance runs it against a
//! fixture service and the DR's adapter runs it over loopback HTTP.

use serde::de::DeserializeOwned;

use crate::PROTOCOL_VERSION;
use crate::error::Refusal;
use crate::facts::{ChunkId, CorpusMeta, CorpusRef, RecordId};
use crate::reads::{Answer, Capabilities, Progress, Query, SearchHit, SearchRequest};
use crate::transport::{Transport, TransportError};
use crate::wire::{self, ChunksBody, OpenRequest, QueryBody, RecordsBody, SearchBody};

/// The DR-side half of the protocol. Every method either answers the
/// contract's type or refuses with the named reason.
pub struct ProtocolClient<T: Transport> {
    transport: T,
}

impl<T: Transport> ProtocolClient<T> {
    pub fn new(transport: T) -> Self {
        Self { transport }
    }

    /// The transport behind the client, for a conformance run's route log.
    pub fn transport(&self) -> &T {
        &self.transport
    }

    /// `GET /v1/capabilities`, with the version check (`docs/PROTOCOL.md`
    /// §5 step 1). An exact version match is required; see the crate docs.
    pub fn capabilities(&self) -> Result<Capabilities, Refusal> {
        let capabilities: Capabilities = self.round_trip("GET", wire::CAPABILITIES, None::<()>)?;
        if capabilities.protocol_version != PROTOCOL_VERSION {
            return Err(Refusal::unsupported_protocol(
                &capabilities.protocol_version,
            ));
        }
        Ok(capabilities)
    }

    /// `POST /v1/corpora/open`, with the full handshake: the version check,
    /// the corpus's presence in the capabilities, the open itself, and the
    /// field-by-field comparison of the installed ref against the requested
    /// one (`docs/PROTOCOL.md` §5). A mismatch refuses here, before any
    /// search, chunk, record or query can go out.
    pub fn open(&self, corpus: &CorpusRef) -> Result<CorpusMeta, Refusal> {
        let capabilities = self.capabilities()?;
        if !capabilities
            .corpora
            .iter()
            .any(|installed| installed.corpus_id == corpus.corpus_id)
        {
            return Err(Refusal::corpus_not_found(corpus.corpus_id.as_str()));
        }
        let meta: CorpusMeta = self.round_trip(
            "POST",
            wire::CORPORA_OPEN,
            Some(OpenRequest {
                corpus: corpus.clone(),
            }),
        )?;
        if let Some(refusal) = corpus.mismatch(&meta.corpus_ref) {
            return Err(refusal);
        }
        Ok(meta)
    }

    /// `POST /v1/corpora/search`. The corpus's stamped embed space decides;
    /// a ref that does not match what is installed refuses at [`Self::open`].
    pub fn search(
        &self,
        corpus: &CorpusRef,
        request: &SearchRequest,
    ) -> Result<Vec<SearchHit>, Refusal> {
        self.round_trip(
            "POST",
            wire::CORPORA_SEARCH,
            Some(SearchBody {
                corpus: corpus.clone(),
                request: request.clone(),
            }),
        )
    }

    /// `POST /v1/corpora/chunks`. The batch answers whole or refuses
    /// naming the absent id; the client never filters a service's silence.
    pub fn chunks(
        &self,
        corpus: &CorpusRef,
        chunk_ids: &[ChunkId],
    ) -> Result<Vec<crate::Chunk>, Refusal> {
        self.round_trip(
            "POST",
            wire::CORPORA_CHUNKS,
            Some(ChunksBody {
                corpus: corpus.clone(),
                chunk_ids: chunk_ids.to_vec(),
            }),
        )
    }

    /// `POST /v1/corpora/records`. As [`Self::chunks`]: whole or named.
    pub fn records(
        &self,
        corpus: &CorpusRef,
        record_ids: &[RecordId],
    ) -> Result<Vec<crate::Record>, Refusal> {
        self.round_trip(
            "POST",
            wire::CORPORA_RECORDS,
            Some(RecordsBody {
                corpus: corpus.clone(),
                record_ids: record_ids.to_vec(),
            }),
        )
    }

    /// `POST /v1/corpora/query` — the typed read.
    pub fn query(&self, corpus: &CorpusRef, query: &Query) -> Result<Answer, Refusal> {
        self.round_trip(
            "POST",
            wire::CORPORA_QUERY,
            Some(QueryBody {
                corpus: corpus.clone(),
                query: query.clone(),
            }),
        )
    }

    /// `GET /v1/corpora/status?…` — the corpus's build/enrich progress.
    pub fn status(&self, corpus: &CorpusRef) -> Result<Progress, Refusal> {
        self.round_trip("GET", &wire::status_path(corpus), None::<()>)
    }

    /// One wire exchange: encode, carry, and map whatever came back to
    /// either the contract's type or the refusal that names the failure.
    fn round_trip<B: serde::Serialize, R: DeserializeOwned>(
        &self,
        method: &'static str,
        path: &str,
        body: Option<B>,
    ) -> Result<R, Refusal> {
        let json = body
            .map(|body| {
                serde_json::to_string(&body).map_err(|error| Refusal::Internal {
                    message: format!("the request did not encode: {error}"),
                })
            })
            .transpose()?;
        let response = self
            .transport
            .call(method, path, json)
            .map_err(|transport_error| match transport_error {
                TransportError::Failed(reason) => Refusal::Internal {
                    message: format!("the call to {path} failed: {reason}"),
                },
                TransportError::Status { status, body } => match serde_json::from_str(&body) {
                    Ok(error_body) => Refusal::from_body(error_body),
                    Err(_) => Refusal::Internal {
                        message: format!(
                            "the service answered {status} with a body that is not an error body: {body}"
                        ),
                    },
                },
            })?;
        serde_json::from_str(&response).map_err(|error| Refusal::Internal {
            message: format!(
                "the service answered {path} with a body this protocol cannot read: {error}"
            ),
        })
    }
}
