// SPDX-License-Identifier: AGPL-3.0-or-later
//! The slim state, in place of upstream sovereign-daemon's `AppState`
//! (`svrn/crates/sovereign-daemon/src/state.rs`@4b029d3d0) for the routes
//! ceek-serve mounts. Campaign code, not a lift: upstream's state is the
//! node, the mesh fabric, the stores, the guest doors and the inference
//! plan; step one serves a corpus engine and a research job surface on one
//! member's computer (docs/LIFT_PLAN.md §0), so this carries what those
//! routes read and nothing of the mesh.
//!
//! Upstream's shape is kept where a handler names it: `state.inner` over an
//! `Arc`, and the three parts the corpus routes read — `inner.node` (the
//! engine, the client token), `inner.ingest` (install progress, the active
//! installs) and `inner.serving` (the in-process inference service) — at
//! upstream's field paths, so a lifted handler's diff is the fields it reads
//! that are gone (the mesh's Fabric and Store parts), named at their site.
//! A part grows a field when the row lifting its reader lands.

use std::sync::Arc;

use corpus_index::ingest_port::daemon::IngestPort;

pub mod ingest;
pub mod node;
pub mod serving;

/// At upstream's path (`state::NodeSeed`), which lifted tests import.
pub use node::NodeSeed;
pub use sovereign_contracts::local_inference::LocalInferenceService;

/// What the host serves for its whole life. Cheap to clone; every handler
/// takes it by value as upstream's handlers take theirs.
#[derive(Clone)]
pub struct AppState {
    pub inner: Arc<AppStateInner>,
}

pub struct AppStateInner {
    /// The node's part (upstream `state/node.rs`): the corpus engine and the
    /// client token.
    pub node: node::NodePart,
    /// Install's part (upstream `state/ingest.rs`): progress per corpus and
    /// the installs in flight.
    pub ingest: ingest::IngestPart,
    /// Serving's part (upstream `state/serving/part.rs`): the in-process
    /// inference service, when one is handed in.
    pub serving: serving::ServingPart,
    /// The model service: inference stays svrn's, over HTTP.
    pub models: ModelClient,
    /// The fixed manifest `/oicp/v1/capabilities` answers with.
    pub manifest: Manifest,
    /// The identity report (OICP v0.8 §2.21): the boot fixed here, and the
    /// record every verify, align and consult reply is named under.
    pub identity: crate::routes_oicp_identity::Identity,
}

/// The model client's address: the daemon at `SOVEREIGN_DAEMON_URL`
/// (or `SVRNMESH_DAEMON_URL`, else the operator's `SetupConfig` client
/// port — `sovereign_contracts::setup_config::client_daemon_base`, the
/// same one resolution the DR's launch uses).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelClient {
    /// `Err` carries why there is no model service; a route that needs a
    /// model reports it rather than defaulting one (AGENTS.md rule 8).
    pub base: Result<String, String>,
    /// The model verify's checker judges with: the operator's draft model,
    /// by the one resolution the DR's launch uses
    /// (`deep_research::launch::daemon_targets`). `Err` says why there is
    /// none, and the checker tier answers `no checker` by name.
    pub judge_model: Result<String, String>,
    /// Where the model service serves (OICP v0.8 §2.23), as the operator
    /// declares it ([`crate::served::MODEL_LOCUS_ENV`]); undeclared unless
    /// declared, whatever its address.
    pub locus: crate::served::Declared,
}

impl ModelClient {
    /// The operator's model service, its judge model and its declared
    /// locus. `Err` refuses the host's start: a locus declaration that names
    /// no locus, or names this machine for an address off loopback.
    pub fn resolve() -> Result<Self, String> {
        let base = sovereign_contracts::setup_config::client_daemon_base();
        let locus = crate::served::Declared::from_env(
            crate::served::MODEL_LOCUS_ENV,
            base.as_deref().unwrap_or_default(),
        )?;
        Ok(Self {
            base,
            judge_model: sovereign_core::deep_research::launch::daemon_targets()
                .map(|(_, draft_model, _)| draft_model),
            locus,
        })
    }

    /// A model service at `base` with no judge model named and no locus
    /// declared.
    pub fn at(base: impl Into<String>) -> Self {
        Self {
            base: Ok(base.into()),
            judge_model: Err("no judge model named (ModelClient::at)".to_string()),
            locus: crate::served::Declared::UNDECLARED,
        }
    }

    /// Verify's checker judge: the judge model at the model service's `/v1`
    /// root (the DR's `launch::daemon_endpoint` shape), over HTTP. `Err`
    /// names the missing half.
    pub fn verify_judge(&self) -> Result<crate::routes_oicp_verify::VerifyJudge, String> {
        let base = self
            .base
            .as_ref()
            .map_err(|e| format!("no model service: {e}"))?;
        let model = self
            .judge_model
            .as_ref()
            .map_err(|e| format!("no judge model: {e}"))?;
        Ok(crate::routes_oicp_verify::VerifyJudge(
            Arc::new(oicp_client::RemoteApiProvider::new(
                &format!("{base}/v1"),
                None,
                model,
                8192,
            )),
            self.locus,
        ))
    }
}

/// The host's fixed manifest: who is answering and which route families it
/// mounts. Fixed at start — the port has no mesh to learn a peer's from.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Manifest {
    pub name: String,
    pub version: String,
    pub mounts: Vec<String>,
}

impl Manifest {
    pub fn this_host(mounts: &[&str]) -> Self {
        Self {
            name: env!("CARGO_PKG_NAME").to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            mounts: mounts.iter().map(|m| m.to_string()).collect(),
        }
    }
}

impl AppState {
    /// The host's one constructor: every part from its seed, as upstream's
    /// `assemble_with_fabric` builds them, without Fabric and Store.
    pub fn assemble(
        corpus_engine: Option<Arc<dyn IngestPort>>,
        models: ModelClient,
        manifest: Manifest,
        serving_seed: serving::ServingSeed,
        node_seed: node::NodeSeed,
    ) -> Self {
        Self {
            inner: Arc::new(AppStateInner {
                node: node::NodePart::new(corpus_engine, node_seed),
                ingest: ingest::IngestPart::default(),
                serving: serving::ServingPart::new(serving_seed),
                models,
                manifest,
                identity: Default::default(),
            }),
        }
    }

    /// Upstream's accessor of the same name.
    pub fn client_token(&self) -> Option<&str> {
        self.inner.node.client_token.as_deref()
    }

    /// This node's embed model, at upstream's name and shape. Upstream reads
    /// the rails inference store, whose `Err` is the ledger's absence; the
    /// port reads the model handed in at start
    /// ([`serving::ServingSeed::embed_model`]), which is never absent.
    pub async fn local_embed_model(
        &self,
    ) -> Result<Option<oicp_types::EmbedModelInfo>, std::convert::Infallible> {
        Ok(self.inner.serving.embed_model.clone())
    }
}

/// Upstream's test-support constructors, at their names and argument
/// order, so a lifted e2e test builds its state unchanged. Each takes the
/// node id upstream's tests pass; the port has no mesh identity to give it,
/// so it is accepted for the call shape and not kept. The model client is
/// one no test dials (`127.0.0.1:1`) and the manifest this host's.
#[cfg(feature = "test-doubles")]
impl AppState {
    pub fn new_with_platform_and_engine(
        _self_node_id: kernel_types::NodeId,
        corpus_engine: Option<Arc<dyn IngestPort>>,
    ) -> Self {
        Self::new_with_platform_and_engine_and_serving(
            _self_node_id,
            corpus_engine,
            serving::ServingSeed::default(),
        )
    }

    pub fn new_with_platform_and_engine_and_serving(
        _self_node_id: kernel_types::NodeId,
        corpus_engine: Option<Arc<dyn IngestPort>>,
        serving_seed: serving::ServingSeed,
    ) -> Self {
        Self::new_with_platform_and_engine_and_serving_and_node(
            _self_node_id,
            corpus_engine,
            serving_seed,
            node::NodeSeed::default(),
        )
    }

    /// Upstream's `new_with_platform_and_engine_and_gauge_and_fabric_and_serving_and_node`
    /// without the gauge and the Fabric seed, which are the mesh's: a lifted
    /// test that seeds the node part (its record fetch, its token) calls this.
    pub fn new_with_platform_and_engine_and_serving_and_node(
        _self_node_id: kernel_types::NodeId,
        corpus_engine: Option<Arc<dyn IngestPort>>,
        serving_seed: serving::ServingSeed,
        node_seed: node::NodeSeed,
    ) -> Self {
        Self::assemble(
            corpus_engine,
            ModelClient::at("http://127.0.0.1:1"),
            Manifest::this_host(crate::MOUNTS),
            serving_seed,
            node_seed,
        )
    }
}
