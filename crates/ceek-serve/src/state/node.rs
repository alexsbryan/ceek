// SPDX-License-Identifier: AGPL-3.0-or-later
//! The node's part, in place of upstream's
//! (`svrn/crates/sovereign-daemon/src/state/node.rs`@4b029d3d0). Campaign
//! code: upstream's part holds the guest doors, the named tokens, the
//! internal-port posture, the rails base, the foreground-yield signal, the
//! storage budget and the activity emitter — the mesh's and the desktop's.
//! This holds the fields the mounted routes read, at upstream's names.

use std::sync::Arc;

use corpus_index::ingest_port::daemon::IngestPort;

/// What the node's part is built with (upstream `NodeSeed`, the fields the
/// port keeps). A test takes `Default`.
#[derive(Default)]
pub struct NodeSeed {
    /// The client-API bearer token. `None` means "no token configured": the
    /// [`crate::auth`] layer admits loopback callers only.
    pub client_token: Option<Arc<str>>,
    /// The turn runtime's corpus resolver, which the OICP read surface asks
    /// what a caller may read (`oicp_evidence::readable_corpora`). `None` is
    /// the port's single-user host: every corpus the caller's kind reaches.
    pub corpus_principal: Option<Arc<dyn sovereign_contracts::traits::PrincipalResolver>>,
    /// Where an install's identifier lookups leave (OICP v0.6 §2.16). `None`
    /// is the network, through the egress boundary
    /// (`records_by_identifier::web`); a test hands in recorded replies.
    pub record_fetch: Option<Arc<dyn crate::records_by_identifier::RecordFetch>>,
}

/// The node's fields, held as `AppStateInner::node`.
pub struct NodePart {
    /// Bearer token required of non-loopback callers (upstream's field and
    /// meaning; see [`crate::auth`]).
    pub client_token: Option<Arc<str>>,
    /// The corpus engine. `None` is a host started with no data root: the
    /// corpus routes answer it by name (503), never with an empty corpus.
    pub corpus_engine: Option<Arc<dyn IngestPort>>,
    /// The turn's corpus resolver ([`NodeSeed::corpus_principal`]).
    pub corpus_principal: Option<Arc<dyn sovereign_contracts::traits::PrincipalResolver>>,
    /// The sentence index (OICP v0.6 §2.11), built in the background.
    pub sentences: crate::sentence_index::SentenceIndex,
    /// Where identifier lookups leave ([`NodeSeed::record_fetch`]).
    pub record_fetch: Arc<dyn crate::records_by_identifier::RecordFetch>,
}

impl NodePart {
    pub fn new(corpus_engine: Option<Arc<dyn IngestPort>>, seed: NodeSeed) -> Self {
        Self {
            client_token: seed.client_token,
            corpus_engine,
            corpus_principal: seed.corpus_principal,
            sentences: Default::default(),
            record_fetch: seed
                .record_fetch
                .unwrap_or_else(crate::records_by_identifier::web),
        }
    }
}
