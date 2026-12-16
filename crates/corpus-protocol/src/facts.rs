//! The identity and facts half of the published language
//! (`docs/PROTOCOL.md` §3): the ids, the `CorpusRef` and the refs it
//! names, and the `CorpusMeta` that answers an `open`.
//!
//! The ids are opaque on this wire: identity policy (content-addressing,
//! stable hashes) is the U core's language; the protocol carries the
//! renderings and refuses when an `open` does not match what is installed.

use serde::{Deserialize, Serialize};

use crate::error::Refusal;

/// Which corpus. Opaque here; the U core gives it its content rule.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(transparent)]
pub struct CorpusId(String);

impl CorpusId {
    pub fn new(raw: impl Into<String>) -> Self {
        Self(raw.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for CorpusId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Which chunk of a corpus. Stable per law L3; opaque here.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(transparent)]
pub struct ChunkId(String);

impl ChunkId {
    pub fn new(raw: impl Into<String>) -> Self {
        Self(raw.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for ChunkId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Which record of a corpus. Opaque here.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(transparent)]
pub struct RecordId(String);

impl RecordId {
    pub fn new(raw: impl Into<String>) -> Self {
        Self(raw.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for RecordId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// The embed space a corpus is stamped with. A read cannot select another
/// (`docs/PROTOCOL.md` §2) — a request naming a different space is an
/// [`Refusal::EmbedSpaceMismatch`], and so is an `open` whose ref
/// disagrees with the installed corpus.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmbedSpace {
    /// The embed model the corpus was built with.
    pub model: String,
    /// The vector dimension the space was built with.
    pub dimension: u32,
    /// The space's alias, when the service names one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alias: Option<String>,
}

impl std::fmt::Display for EmbedSpace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}×{}", self.model, self.dimension)?;
        if let Some(alias) = &self.alias {
            write!(f, " ({alias})")?;
        }
        Ok(())
    }
}

/// Which recipe built the corpus. The body is U's; the DR never parses it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecipeRef {
    /// The recipe's id.
    pub id: String,
    /// The hash of the exact recipe the corpus was built from.
    pub hash: String,
    /// The recipe schema version the hash is taken under.
    pub schema_version: String,
}

/// Which ontology the records speak. The body is U's and is data (law L4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OntologyRef {
    /// The ontology version the corpus's records carry.
    pub version: String,
    /// The ontology body's hash, when the corpus pins one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
}

/// Which prebuilt image carries the corpus.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrebuiltRef {
    /// Where the prebuilt is published (a local path or a peer's share).
    pub repo: String,
    /// The archive's file name in that repo.
    pub filename: String,
    /// The archive's sha256.
    pub sha256: String,
}

/// The one way to name a corpus across the boundary: identity, recipe
/// hash, embed space, ontology version and — when the corpus is a
/// prebuilt — its sha. A report stamps this; a follow-up names the same
/// one; a mismatch on any field refuses before any read
/// (`docs/PROTOCOL.md` §5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CorpusRef {
    pub corpus_id: CorpusId,
    /// The recipe hash the corpus was built from.
    pub recipe_hash: String,
    /// The embed space the corpus is stamped with.
    pub embed_space: EmbedSpace,
    /// The ontology version the corpus's records carry.
    pub ontology_version: String,
    /// The prebuilt's sha, when the corpus is opened as a prebuilt.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prebuilt_sha: Option<String>,
}

impl CorpusRef {
    /// The first field where `self` and an opened corpus disagree, as the
    /// refusal that names it. Order: recipe hash, embed space, ontology
    /// version, prebuilt sha — deterministic, so a report's refusal is
    /// reproducible. A ref that names a prebuilt against a corpus without
    /// one is a mismatch, not an absence.
    pub fn mismatch(&self, opened: &CorpusRef) -> Option<Refusal> {
        if self.recipe_hash != opened.recipe_hash {
            return Some(Refusal::corpus_version_mismatch(
                "recipe hash",
                &self.recipe_hash,
                &opened.recipe_hash,
            ));
        }
        if self.embed_space != opened.embed_space {
            return Some(Refusal::embed_space_mismatch(
                &self.embed_space.to_string(),
                &opened.embed_space.to_string(),
            ));
        }
        if self.ontology_version != opened.ontology_version {
            return Some(Refusal::ontology_version_mismatch(
                &self.ontology_version,
                &opened.ontology_version,
            ));
        }
        if self.prebuilt_sha != opened.prebuilt_sha {
            return Some(Refusal::corpus_version_mismatch(
                "prebuilt sha",
                &self.prebuilt_sha.clone().unwrap_or_else(|| "none".into()),
                &opened.prebuilt_sha.clone().unwrap_or_else(|| "none".into()),
            ));
        }
        None
    }

    /// The query-string rendering for the one GET route (`status`), whose
    /// contract carries the ref in the URL. Ordered and explicit; the
    /// encoding is `wire`'s.
    pub(crate) fn to_query(&self) -> String {
        let mut query = format!(
            "corpus_id={}&recipe_hash={}&embed_model={}&embed_dimension={}&ontology_version={}",
            crate::wire::percent_encode(self.corpus_id.as_str()),
            crate::wire::percent_encode(&self.recipe_hash),
            crate::wire::percent_encode(&self.embed_space.model),
            self.embed_space.dimension,
            crate::wire::percent_encode(&self.ontology_version),
        );
        if let Some(alias) = &self.embed_space.alias {
            query.push_str("&embed_alias=");
            query.push_str(&crate::wire::percent_encode(alias));
        }
        if let Some(sha) = &self.prebuilt_sha {
            query.push_str("&prebuilt_sha=");
            query.push_str(&crate::wire::percent_encode(sha));
        }
        query
    }
}

/// What an `open` answers: the ref as installed, plus the one place the
/// counts live (`docs/PROTOCOL.md` §5). The client compares
/// `corpus_ref` against the requested ref before any read goes out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CorpusMeta {
    /// The ref as the corpus is actually installed.
    pub corpus_ref: CorpusRef,
    pub chunk_count: u64,
    pub record_count: u64,
    /// When the corpus was built (RFC 3339).
    pub created: String,
    /// The enrichment passes the corpus has run.
    pub passes: Vec<String>,
}
