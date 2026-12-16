// SPDX-License-Identifier: AGPL-3.0-or-later
//! Serving's part and its seed, in place of upstream's
//! (`svrn/crates/sovereign-daemon/src/state/serving.rs` and
//! `serving/part.rs`@4b029d3d0). Campaign code: upstream's part is the
//! model, pipeline and slot aliases, the admission schedulers, the tallies
//! and the in-flight gauge — the serving of chat to a mesh. The corpus
//! routes read one field of it, the in-process inference service that
//! embeds a text-only query; it is kept at upstream's name.

use std::sync::Arc;

use super::LocalInferenceService;

/// What Serving's part is built with (upstream `ServingSeed`, verbatim in
/// shape). A test takes `Default`.
#[derive(Default)]
pub struct ServingSeed {
    /// The in-process inference service, when this host has one. `None`:
    /// a route that must embed a query names the absence (upstream's 503).
    pub local_inference: Option<Arc<dyn LocalInferenceService>>,
    /// The embed model this host publishes: the space its manifest names and
    /// a text-only knowledge query is embedded in. The provider prepares the
    /// query side (the space's instruction and EOS) — see
    /// `main.rs`'s compose. Upstream reads it from the rails inference store
    /// (`AppState::local_embed_model`); the port has no rails ledger, so it is
    /// handed in at start. `None`: no prefix, as upstream's absent row reads.
    pub embed_model: Option<oicp_types::EmbedModelInfo>,
    /// Where the in-process service's calls and the corpus engine's are
    /// served (OICP v0.8 §2.23): `main.rs` composes both over the one model
    /// service, so this is that service's declared locus. A test that hands
    /// in an embedder of its own says where it serves. Default: undeclared.
    pub locus: crate::served::Declared,
}

/// Serving's field, held as `AppStateInner::serving`.
pub struct ServingPart {
    pub local_inference: Option<Arc<dyn LocalInferenceService>>,
    pub embed_model: Option<oicp_types::EmbedModelInfo>,
    /// [`ServingSeed::locus`].
    pub locus: crate::served::Declared,
}

impl ServingPart {
    pub fn new(seed: ServingSeed) -> Self {
        Self {
            local_inference: seed.local_inference,
            embed_model: seed.embed_model,
            locus: seed.locus,
        }
    }
}
