//! The wire's route names and request bodies — `docs/PROTOCOL.md` §2.
//! Seven routes, reads only. The route constants are the surface's spelling;
//! a service that serves a route not in [`all_routes`] is not this protocol.

use serde::{Deserialize, Serialize};

use crate::facts::{ChunkId, CorpusRef, RecordId};
use crate::reads::{Query, SearchRequest};

/// `GET /v1/capabilities` — the handshake's first call.
pub const CAPABILITIES: &str = "/v1/capabilities";
/// `POST /v1/corpora/open` — validate a [`CorpusRef`] against what is installed.
pub const CORPORA_OPEN: &str = "/v1/corpora/open";
/// `POST /v1/corpora/search` — search the corpus's stamped embed space.
pub const CORPORA_SEARCH: &str = "/v1/corpora/search";
/// `POST /v1/corpora/chunks` — a batched chunk read.
pub const CORPORA_CHUNKS: &str = "/v1/corpora/chunks";
/// `POST /v1/corpora/records` — a batched record read.
pub const CORPORA_RECORDS: &str = "/v1/corpora/records";
/// `POST /v1/corpora/query` — the typed read.
pub const CORPORA_QUERY: &str = "/v1/corpora/query";
/// `GET /v1/corpora/status?…` — the corpus's build/enrich progress.
pub const CORPORA_STATUS: &str = "/v1/corpora/status";

/// The seven routes, closed. A conformance run may assert a client's route
/// log against this list: the admin (build, enrich, snapshot, install) is
/// not here and the client cannot send it.
pub fn all_routes() -> [&'static str; 7] {
    [
        CAPABILITIES,
        CORPORA_OPEN,
        CORPORA_SEARCH,
        CORPORA_CHUNKS,
        CORPORA_RECORDS,
        CORPORA_QUERY,
        CORPORA_STATUS,
    ]
}

/// `POST /v1/corpora/open`'s body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenRequest {
    pub corpus: CorpusRef,
}

/// `POST /v1/corpora/search`'s body.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SearchBody {
    pub corpus: CorpusRef,
    pub request: SearchRequest,
}

/// `POST /v1/corpora/chunks`'s body. A batch names every id it wants; the
/// service answers with all of them or refuses the batch, naming the
/// absent one — a missing id is never dropped.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChunksBody {
    pub corpus: CorpusRef,
    pub chunk_ids: Vec<ChunkId>,
}

/// `POST /v1/corpora/records`'s body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordsBody {
    pub corpus: CorpusRef,
    pub record_ids: Vec<RecordId>,
}

/// `POST /v1/corpora/query`'s body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueryBody {
    pub corpus: CorpusRef,
    pub query: Query,
}

/// The typed error body (`docs/PROTOCOL.md` §4): a code and a message.
/// The client maps it to [`crate::Refusal`]; an unknown code maps to
/// [`crate::Refusal::Internal`], naming the code — never dropped.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorBody {
    pub code: String,
    pub message: String,
}

/// The one GET route carries the ref in the URL. Percent-encode everything
/// outside the unreserved set, so ids and hashes survive as themselves.
pub fn percent_encode(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for byte in raw.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'.' | b'_' | b'~' | b'-' => {
                out.push(byte as char);
            }
            other => {
                out.push('%');
                out.push_str(&format!("{other:02X}"));
            }
        }
    }
    out
}

/// The `status` URL for a ref: the route plus the ref's query rendering.
pub fn status_path(corpus: &CorpusRef) -> String {
    format!("{CORPORA_STATUS}?{}", corpus.to_query())
}
