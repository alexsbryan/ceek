//! The shared language between the two systems: the wire types, the
//! version, the refusals and the read-only client. This is the only crate
//! both systems depend on; it depends on nothing in the workspace
//! (`quality/ROLES.toml`, role `protocol`). The contract is
//! `docs/PROTOCOL.md`; the boundary charter is `docs/TWO_SYSTEMS.md` §5.
//!
//! # Shape
//!
//! Loopback HTTP/JSON is the real transport, served by the U's service
//! and consumed by the DR's corpus adapter. Both sit on the [`Transport`]
//! seam: the client encodes and decodes the wire bodies and hands the
//! transport one route, one method and one JSON body. The conformance
//! (`tests/conformance.rs`) runs the client against a fixture service on
//! that seam, so the wire is pinned without a socket; the socket is each
//! adapter's own thin layer.
//!
//! # The version
//!
//! [`PROTOCOL_VERSION`] is the wire version. The service names its version
//! in [`Capabilities::protocol_version`]; the client refuses anything but
//! an exact match ([`Refusal::UnsupportedProtocol`]). Wire 0.x carries no
//! compatibility promise, so "close enough" would be a silent downgrade —
//! the thing the protocol exists to make impossible. The semver rule
//! (a breaking change is a new major) arrives with the 1.0.0 freeze at
//! the campaign's P7.
//!
//! # Read-only for the DR
//!
//! The seven routes are reads and capabilities. There is no build, enrich,
//! snapshot or install route: the admin is the U's CLI/service, not this
//! protocol, and the client's surface makes an admin call unrepresentable.
//! The conformance holds that line against the fixture's route log.
//!
//! # What is deliberately not pinned yet
//!
//! A few wire fields carry free-form words today because their closed
//! sets land with the port rows that own the deciding code, and minting a
//! set here would be an unowned frame act: `Source::kind` and
//! `Record::kind` (the record kinds land with the typed records), and
//! `Progress::state` (the corpus/pass states land with the U core). Each
//! names its row in its field doc. The typed query's grammar is likewise
//! the U core's; wire v0 carries the question envelope ([`Query`]).

pub use crate::error::Refusal;
pub use crate::facts::{
    ChunkId, CorpusId, CorpusMeta, CorpusRef, EmbedSpace, OntologyRef, PrebuiltRef, RecipeRef,
    RecordId,
};
pub use crate::provenance::{Custody, ModelStamp, Provenance, Source};
pub use crate::reads::{
    Answer, Capabilities, Chunk, Progress, Query, Record, SearchHit, SearchRequest,
};
pub use crate::transport::{Transport, TransportError};

/// The wire version. An exact match is required; see the crate docs.
pub const PROTOCOL_VERSION: &str = "0.1.0";

/// The campaign's layers, for the `notbuilt` ratchet. A closed set: a new
/// layer is an Addition, the operator's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    U,
    Dr,
    Stores,
    Source,
    Pass,
    Serve,
    Live,
    Golden,
    Periphery,
}

/// A typed absence: an act the scaffold names but does not build yet. Every
/// unbuilt act returns one; the `notbuilt` ratchet counts them per layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotBuilt {
    layer: Layer,
    what: &'static str,
}

impl NotBuilt {
    /// The only constructor. A call site is what the ratchet counts.
    pub const fn new(layer: Layer, what: &'static str) -> Self {
        Self { layer, what }
    }

    pub const fn layer(&self) -> Layer {
        self.layer
    }

    pub const fn what(&self) -> &'static str {
        self.what
    }
}

mod error;
mod facts;
mod provenance;
mod reads;
mod transport;

pub mod client;
pub mod wire;
