//! The refusals — `docs/PROTOCOL.md` §4. A closed set: a new refusal is an
//! Addition, the operator's frame act. Every refusal is a typed body with
//! a code and a message; a service emits the body, the client maps it back
//! to the variant. An absent field, id or corpus is named here, never
//! defaulted (law L7: no missing input is defaulted).

use crate::wire::ErrorBody;

/// The one error vocabulary of the wire. The `message` names the specific
/// absence or mismatch; the variant is the contract.
///
/// | Variant | Code | When |
/// |---|---|---|
/// | [`Refusal::UnsupportedProtocol`] | `unsupported_protocol` | the service's version is not the client's |
/// | [`Refusal::CorpusNotFound`] | `corpus_not_found` | the `CorpusRef` is unknown to the service |
/// | [`Refusal::CorpusVersionMismatch`] | `corpus_version_mismatch` | the recipe or prebuilt does not match the ref |
/// | [`Refusal::EmbedSpaceMismatch`] | `embed_space_mismatch` | the read would cross embed spaces |
/// | [`Refusal::OntologyVersionMismatch`] | `ontology_version_mismatch` | the ontology version is unsupported |
/// | [`Refusal::ChunkNotFound`] | `chunk_not_found` | a requested chunk id is absent |
/// | [`Refusal::RecordNotFound`] | `record_not_found` | a requested record id is absent |
/// | [`Refusal::QueryInvalid`] | `query_invalid` | the typed query is not valid for the corpus |
/// | [`Refusal::CapabilityUnavailable`] | `capability_unavailable` | a requested read is not exposed |
/// | [`Refusal::Internal`] | `internal` | a named service failure; never a silent empty |
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// The service's `protocol_version` is not [`crate::PROTOCOL_VERSION`].
    UnsupportedProtocol { message: String },
    /// The `CorpusRef` is unknown to the service.
    CorpusNotFound { message: String },
    /// The opened corpus's recipe hash or prebuilt sha does not match the
    /// requested `CorpusRef`.
    CorpusVersionMismatch { message: String },
    /// The opened corpus's embed space does not match the requested one.
    EmbedSpaceMismatch { message: String },
    /// The opened corpus's ontology version does not match the requested
    /// one, or is unsupported by the service.
    OntologyVersionMismatch { message: String },
    /// A requested chunk id is absent. Named, never dropped from a batch.
    ChunkNotFound { message: String },
    /// A requested record id is absent. Named, never dropped from a batch.
    RecordNotFound { message: String },
    /// The typed query is not valid for the corpus.
    QueryInvalid { message: String },
    /// A requested read is not exposed by this service.
    CapabilityUnavailable { message: String },
    /// A named service failure — including a body this wire version cannot
    /// parse, which is a protocol failure and never an empty success.
    Internal { message: String },
}

impl Refusal {
    /// The wire code for each variant (the table in the type docs).
    pub fn code(&self) -> &'static str {
        match self {
            Refusal::UnsupportedProtocol { .. } => "unsupported_protocol",
            Refusal::CorpusNotFound { .. } => "corpus_not_found",
            Refusal::CorpusVersionMismatch { .. } => "corpus_version_mismatch",
            Refusal::EmbedSpaceMismatch { .. } => "embed_space_mismatch",
            Refusal::OntologyVersionMismatch { .. } => "ontology_version_mismatch",
            Refusal::ChunkNotFound { .. } => "chunk_not_found",
            Refusal::RecordNotFound { .. } => "record_not_found",
            Refusal::QueryInvalid { .. } => "query_invalid",
            Refusal::CapabilityUnavailable { .. } => "capability_unavailable",
            Refusal::Internal { .. } => "internal",
        }
    }

    /// The named detail of the refusal.
    pub fn message(&self) -> &str {
        match self {
            Refusal::UnsupportedProtocol { message }
            | Refusal::CorpusNotFound { message }
            | Refusal::CorpusVersionMismatch { message }
            | Refusal::EmbedSpaceMismatch { message }
            | Refusal::OntologyVersionMismatch { message }
            | Refusal::ChunkNotFound { message }
            | Refusal::RecordNotFound { message }
            | Refusal::QueryInvalid { message }
            | Refusal::CapabilityUnavailable { message }
            | Refusal::Internal { message } => message,
        }
    }

    /// The error body a service puts on the wire.
    pub fn body(&self) -> ErrorBody {
        ErrorBody {
            code: self.code().to_string(),
            message: self.message().to_string(),
        }
    }

    /// The client-side map of an error body back to the vocabulary. A code
    /// this wire version does not know is an [`Refusal::Internal`] naming
    /// the raw code — never dropped, never guessed.
    pub fn from_body(body: ErrorBody) -> Refusal {
        match body.code.as_str() {
            "unsupported_protocol" => Refusal::UnsupportedProtocol {
                message: body.message,
            },
            "corpus_not_found" => Refusal::CorpusNotFound {
                message: body.message,
            },
            "corpus_version_mismatch" => Refusal::CorpusVersionMismatch {
                message: body.message,
            },
            "embed_space_mismatch" => Refusal::EmbedSpaceMismatch {
                message: body.message,
            },
            "ontology_version_mismatch" => Refusal::OntologyVersionMismatch {
                message: body.message,
            },
            "chunk_not_found" => Refusal::ChunkNotFound {
                message: body.message,
            },
            "record_not_found" => Refusal::RecordNotFound {
                message: body.message,
            },
            "query_invalid" => Refusal::QueryInvalid {
                message: body.message,
            },
            "capability_unavailable" => Refusal::CapabilityUnavailable {
                message: body.message,
            },
            other => Refusal::Internal {
                message: format!(
                    "the service answered an unknown error code {other:?}: {}",
                    body.message
                ),
            },
        }
    }

    /// A service-side refusal of a version mismatch.
    pub fn unsupported_protocol(seen: &str) -> Refusal {
        Refusal::UnsupportedProtocol {
            message: format!(
                "the service speaks {seen}, the protocol version is {}",
                crate::PROTOCOL_VERSION
            ),
        }
    }

    /// A service-side refusal of an unknown corpus.
    pub fn corpus_not_found(corpus_id: &str) -> Refusal {
        Refusal::CorpusNotFound {
            message: format!("no corpus {corpus_id:?} is installed"),
        }
    }

    /// A mismatch of the recipe hash or the prebuilt sha.
    pub fn corpus_version_mismatch(field: &str, expected: &str, found: &str) -> Refusal {
        Refusal::CorpusVersionMismatch {
            message: format!("the corpus's {field} is {found:?}, the ref names {expected:?}"),
        }
    }

    /// A mismatch of the embed space.
    pub fn embed_space_mismatch(expected: &str, found: &str) -> Refusal {
        Refusal::EmbedSpaceMismatch {
            message: format!("the corpus is embedded in {found}, the ref names {expected}"),
        }
    }

    /// A mismatch of the ontology version.
    pub fn ontology_version_mismatch(expected: &str, found: &str) -> Refusal {
        Refusal::OntologyVersionMismatch {
            message: format!("the corpus's ontology is {found:?}, the ref names {expected:?}"),
        }
    }

    /// A batch read named an absent chunk id.
    pub fn chunk_not_found(chunk_id: &str) -> Refusal {
        Refusal::ChunkNotFound {
            message: format!("no chunk {chunk_id:?} in this corpus"),
        }
    }

    /// A batch read named an absent record id.
    pub fn record_not_found(record_id: &str) -> Refusal {
        Refusal::RecordNotFound {
            message: format!("no record {record_id:?} in this corpus"),
        }
    }
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.code(), self.message())
    }
}

impl std::error::Error for Refusal {}
