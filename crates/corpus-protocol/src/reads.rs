//! The read surface — `docs/PROTOCOL.md` §2–3: what a client may ask a
//! corpus and what comes back. Reads only; the admin is not on this wire.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::facts::{ChunkId, CorpusId, CorpusRef, RecordId};
use crate::provenance::{ModelStamp, Provenance, Source};

/// A search over the corpus's stamped embed space. The request cannot
/// select another space — the corpus's stamp decides (`docs/PROTOCOL.md`
/// §2); a ref mismatch refuses at `open` before any search goes out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchRequest {
    /// The query text, embedded on the service side.
    pub text: String,
    /// How many hits to return; the service may serve fewer.
    pub limit: u32,
    /// Named filters the corpus's manifest declares; `None` names none. A
    /// filter the corpus does not declare is
    /// [`crate::Refusal::QueryInvalid`], not silence.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filters: Option<BTreeMap<String, String>>,
}

impl SearchRequest {
    /// A request with no filters.
    pub fn new(text: impl Into<String>, limit: u32) -> Self {
        Self {
            text: text.into(),
            limit,
            filters: None,
        }
    }

    /// A request with named filters.
    pub fn filtered(
        text: impl Into<String>,
        limit: u32,
        filters: BTreeMap<String, String>,
    ) -> Self {
        Self {
            text: text.into(),
            limit,
            filters: Some(filters),
        }
    }
}

/// One search hit: the chunk, its score in the corpus's space, and the
/// snippet the service chose to show.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SearchHit {
    pub chunk_id: ChunkId,
    pub score: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snippet: Option<String>,
}

/// A chunk: the unit a citation resolves to (gate X-1). It carries its
/// provenance and custody; an absent field is an error, never a default.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chunk {
    pub chunk_id: ChunkId,
    pub corpus_id: CorpusId,
    /// The document the chunk was cut from, as the corpus's manifest names it.
    pub doc_id: String,
    /// The chunk's text.
    pub text: String,
    /// The content hash the corpus built the chunk under (law L3).
    pub content_hash: String,
    /// The source the chunk came from.
    pub source: Source,
    /// The custody the chunk stands in.
    pub custody: crate::Custody,
    /// The full provenance chain.
    pub provenance: Provenance,
    /// The chunk's position in its document.
    pub ordinal: u64,
}

/// A typed record: the enrichment's statement about the corpus, written by
/// a pass. `fields` and `per_document` carry the record's typed value as
/// JSON; the typed field model itself is the U core's language — this wire
/// carries what a read needs to resolve a citation or an answer.
///
/// `kind` is a free-form word on this wire version: the record kinds are a
/// closed set the frame pins with the typed records (the campaign's
/// `cec-s1-2` row); minting the set here would be an unowned frame act.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub record_id: RecordId,
    pub corpus_id: CorpusId,
    /// The record kind (see the type docs: unpinned on this version).
    pub kind: String,
    /// The record's typed fields.
    pub fields: serde_json::Map<String, serde_json::Value>,
    /// The per-document value the record carries (law L4).
    pub per_document: serde_json::Value,
    /// True when the record is derived rather than primary.
    pub derived: bool,
    pub provenance: Provenance,
    pub custody: crate::Custody,
    /// The chunks the record cites. A record with none refuses on the
    /// write side (law L3); this wire carries the citation list as read.
    pub chunk_refs: Vec<ChunkId>,
    /// The ontology version the record was written under.
    pub ontology_version: String,
}

/// The typed read: a question put to the corpus's records.
///
/// Wire v0 carries the question envelope only — text and an optional
/// limit. The typed query's grammar (its kinds and shape) is the U core's
/// language and lands with the `cec-s1-2` row; a corpus that cannot serve
/// a query refuses [`crate::Refusal::QueryInvalid`] rather than answering
/// a shape it does not know. The analysis and brief kinds are apps, not
/// this protocol (`docs/PROTOCOL.md` §2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Query {
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

/// What a `query` answers: the records and chunks the answer draws on, the
/// model stamp naming what produced it (law L6), and the provenance of the
/// material it used. It carries no report verdict and no claim — those are
/// the DR's.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Answer {
    pub records: Vec<Record>,
    pub chunks: Vec<Chunk>,
    pub model_stamp: ModelStamp,
    pub provenance: Vec<Provenance>,
}

/// A corpus's build/enrich progress, as `status` answers.
///
/// `state` is the service's own state word on this wire version: the
/// corpus and pass states are U-frame closed sets landing with the U core
/// (the campaign's `cec-s1-2` row). The DR displays this; it does not
/// branch on it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    /// The service's state word (see the type docs: unpinned on this
    /// version).
    pub state: String,
    pub processed: u64,
    pub total: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// What the service exposes: the version it speaks, the corpora it serves
/// (as installed refs — the handshake's first check), the embed spaces and
/// ontology versions it can answer in, the passes it has run, its named
/// read limits, and the read-only flag that is the whole of this
/// protocol's contract (`docs/PROTOCOL.md` §1, §3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capabilities {
    pub protocol_version: String,
    pub corpora: Vec<CorpusRef>,
    pub embed_spaces: Vec<crate::EmbedSpace>,
    pub ontology_versions: Vec<String>,
    pub passes: Vec<String>,
    /// Named read limits (for example a batch size), as the service
    /// declares them.
    pub limits: BTreeMap<String, u64>,
    /// Always true on this protocol: reads and capabilities only.
    pub read_only: bool,
}
