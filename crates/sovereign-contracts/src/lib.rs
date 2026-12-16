// SPDX-License-Identifier: AGPL-3.0-or-later
//! `sovereign-contracts` — the slice the build row's closure reaches, from
//! the daemon↔package contract crate at `shared/crates/sovereign-contracts`.
//!
//! Upstream the leaf is ~51k lines and ~70 modules; the lift lifts slices,
//! not crates, so this crate carries the modules the enrichment build, the
//! catalog and `oicp-client` name, with their tests, at their historical
//! paths (error, egress, traits' two behavioural contracts, the four types
//! submodules, the tool-manifest catalog with its family files, the rebrand
//! path SSOT, the client daemon dial, and the three wire-vocabulary leaves
//! `chat_wire` reads: decode_allowlist, structured_output, engine_config's
//! `GrammarSupport`). What is cut is named in each file's header — the
//! oracle/store/planner traits, the `SetupConfig` schema (with its config
//! leg of the daemon dial), launch.rs (`EXIT_CANCELLED` re-homed into the
//! build crate), the session/projects path accessors, and the route
//! taxonomy. `oicp` is upstream's `pub use oicp_types as oicp`, so contract
//! types still spell protocol types `crate::oicp::*`; `embed_quirks`
//! re-exports the copy that landed in `oicp-types` (lift-evidence) rather
//! than carrying a second one.
//!
//! The tool-manifest catalog keeps all five family files, so the manifest
//! tests run verbatim (`catalog_parses_and_every_row_is_well_formed`'s ≥50
//! rows and the `callers`-tool tests both need them).
//!
//! `Tool::family` / `DeclaredTool::with_family` are the one API cut inside a
//! kept module: their return type lives in `tool_bundle`, whose closure
//! (`registry::ToolRegistry`) is daemon runtime, not contract. No landed
//! module calls either.

#![warn(missing_docs)]

/// The OICP protocol types, re-exported so contract types can reference
/// `crate::oicp::*` exactly as they did inside `sovereign-core`.
pub use oicp_types as oicp;

/// The embed-input table, landed in `oicp-types` by lift-evidence because
/// this leaf was not yet a campaign crate; re-exported at its historical
/// `sovereign_contracts::embed_quirks` path so `outbound` and the build
/// crate's closures resolve without a second copy.
pub use oicp_types::embed_quirks;

// port-evidence-routes: the shed wire and its 503 renderer, which
// ceek-serve's verify answers a model-queue shed with.
pub mod admission_wire;
pub mod daemon_wire;
/// `TestProvider`, the builder-style `InferenceProvider` double.
#[cfg(feature = "test-fixtures")]
pub mod double;

pub mod decode_allowlist;
pub mod egress;
pub mod engine_config;
pub mod engine_observe;
pub mod engine_state;
pub mod error;
pub mod index_layout;
pub mod openai_http;
// port-serve-compose: the FIM renderer and edit-slot status oicp-client's
// OpenAI passthrough forwards through (upstream lib.rs line 79).
pub mod fim_http;
// -- port-corpus-routes growth: the OICP read surface's caller and the
// request priority the knowledge routes carry (upstream lib.rs lines 166-186).
/// Who is asking — the identity a request resolves to before admission, and
/// the key of the daemon's one `principal -> Scope` table. Published language
/// rather than the daemon's, because Serving's package and Answering both key
/// on it and neither may name the daemon (`quality/DAEMON_CORE.md` §3.3).
pub mod principal;
pub mod rebrand;
/// Who waits on the request a call serves (OICP v0.6 §2.17), carried with
/// the call to where the engine starts model work.
pub mod request_priority;
pub mod setup_config;
// -- lift-dr growth: the DR loop's contract closure. Upstream
// `sovereign-core` re-exports these at the same `sovereign_core::` paths
// (its lib.rs lines 62-69), so the loop's `crate::{traits,types,error,…}`
// imports stand once sovereign-core points the re-export here. The row's
// named cuts inside the landed files (the `Runtime` god object and the
// gate side-arms that only it constructs) are named beside themselves.
pub mod guest_pages;
pub mod health;
pub mod intent_policy;
pub mod local_inference;
pub mod mcp_config;
pub mod memory_config;
pub mod observer;
pub mod recipe;
pub mod registry;
pub mod setup_config_iroh;
pub mod skills;
pub mod slot_policy;
pub mod structured_output;
pub mod tool_bundle;
pub mod tool_manifest;
pub mod tool_result_cache;
pub mod traits;
pub mod types;

pub use error::{Error, Result};
pub use traits::*;
pub use types::*;

/// Test-only support shared across this crate's modules.
///
/// ported from commonwealth-ai shared/crates/sovereign-contracts/src/lib.rs@4b029d3d0 (lib.rs lines 244-271).
#[cfg(test)]
pub(crate) mod test_support {
    /// One process-wide lock for tests that read *or* mutate the **global**
    /// `HOME` env var. `rebrand`'s `projects_json_prefers_populated_branded_home`
    /// points `HOME` at a tempdir; `setup_config`'s tilde-expansion tests read
    /// `dirs::home_dir()` and assert against the REAL home. They compile into
    /// the SAME test binary and run concurrently, so the writer swaps `HOME`
    /// out from under the readers and they resolve a tempdir instead — observed
    /// 2026-08-10 as `extra_slots_expand_home_at_load` expecting
    /// `/Users/<me>/dev/big.gguf` and getting `/var/folders/.../svrnmesh-projects-json-<pid>/dev/big.gguf`.
    ///
    /// READERS must take it too, not just writers: excluding them is what makes
    /// this look like an unreproducible flake. Mirrors the same lock in
    /// `sovereign-desktop`'s `test_support`. Any new HOME-touching test in this
    /// crate must take it — census run 2026-09-04, every one of them now does.
    /// Three were reading HOME unserialised and passing on luck; the fourth,
    /// `rebrand::sessions_root_precedence_is_one_decider`, was failing 3 runs
    /// in 40 and took the better fix instead — the root it needed is a
    /// parameter now, so that arm reads no environment at all. Prefer that
    /// where the seam exists: a lock is remembered, a parameter is not.
    ///
    /// Poison is ignored on purpose — a panicking test must not cascade into
    /// every other test in the binary.
    pub fn home_env_lock() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();
        LOCK.get_or_init(|| std::sync::Mutex::new(()))
            .lock()
            .unwrap_or_else(|p| p.into_inner())
    }
}
