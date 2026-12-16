//! Provenance and custody — the facts a citation needs
//! (`docs/PROTOCOL.md` §3, law L4, gate X-5). Every chunk and record
//! carries its source, custody and provenance; an absent field is an
//! error, never a default.

use serde::{Deserialize, Serialize};

/// Where a piece of content stands for sharing. A closed set of three
/// (`docs/TWO_SYSTEMS.md` §5.4): the DR's consent is keyed on it, and a
/// publish releases only what the grant covers. There is no "unknown"
/// here: content whose provenance cannot be determined never reaches this
/// wire — the stamping side refuses it first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Custody {
    /// Fetched from the open web.
    PublicWeb,
    /// Arrived from a peer's share.
    Peer,
    /// The member's own material.
    Personal,
}

impl Custody {
    /// The exact wire spelling — the one implementation of the strings.
    pub fn as_str(self) -> &'static str {
        match self {
            Custody::PublicWeb => "public-web",
            Custody::Peer => "peer",
            Custody::Personal => "personal",
        }
    }
}

impl std::fmt::Display for Custody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Where a chunk or record came from.
///
/// `kind` is a free-form word on this wire version on purpose: the source
/// kinds are a closed set the frame pins when the source packs land (the
/// campaign's `u2` row), and minting the set here would be an unowned
/// frame act. The licence is not free-form — gate X-5 refuses a publish
/// whose licence is unnamed — but the naming rule is the steward's, not
/// the wire's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    /// The source's id, as the corpus's manifest names it.
    pub id: String,
    /// The source kind (see the type docs: unpinned on this version).
    pub kind: String,
    /// Where it was fetched from, when it has a location.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uri: Option<String>,
    /// The licence the source carries, when one is named.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    /// When the content was retrieved (RFC 3339), for fetched sources.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retrieved_at: Option<String>,
}

/// What model produced a derived answer or record, and under which name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelStamp {
    /// The model's identity.
    pub model: String,
    /// The role alias it served under (judge, draft, ...).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alias: Option<String>,
    /// The model version, when the service names one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

/// The full provenance chain of a chunk, record or answer: the source it
/// came from, the custody it stands in, whether it is derived, and — for
/// derived content — which model and which quote produced it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Provenance {
    pub source: Source,
    pub custody: Custody,
    /// True when the content is derived (a pass wrote it) rather than
    /// extracted from the source text.
    pub derived: bool,
    /// The model that produced the content, for derived content.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<ModelStamp>,
    /// The exact quote of the source the content rests on, when the
    /// content is grounded in one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quote: Option<String>,
}
