// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai svrn/crates/sovereign-daemon/tests/main/common/mod.rs@4b029d3d0
//! Shared test helpers for sovereign-mesh integration tests.
//!
//! Used by tests under `tests/*.rs` via `mod common;`. Each helper
//! is intentionally small and parameterizable. Premature flexibility
//! is more expensive than a few duplicated lines per ARCH §10.3, so
//! the bar to add a knob here is "two callers need it" not "one
//! caller might".
//!
//! Rust's integration-test layout treats `tests/common/mod.rs` as a
//! shared module — NOT a separate test binary the way `tests/common.rs`
//! would be. Each consumer adds `mod common;` at the top of their
//! test file.

#![allow(dead_code)]
// Every test binary uses a different subset of these helpers; the
// `dead_code` lint would otherwise fire per-binary on the unused ones.
//
use corpus_index::ingest_port::double::IngestPortDouble;

// Campaign record (port-host, port-corpus-routes): the router spawner, the
// fixture library, `reading_double` and the service double so far.
// Upstream's other helpers (the corpus layout, the roster seed, the mesh
// member and peer doubles) are the mesh's or the unlifted routes'; each
// returns with the row that lifts its first caller.

pub use ceek_serve::double::spawn_router;
pub mod concept_embedder;
pub mod fixture_library;
pub mod service_double;

// ── Corpus fixtures ─────────────────────────────────────────────

/// Ingest's port double over the fixture indexes under `indexes`, reading
/// them with the leaf's own reader: the listings through `FsIndexSource`,
/// the opens through `CorpusIndex::open` — what the engine delegates both
/// to, so a test that reads fixture indexes builds no engine
/// (pb-ingest-dial-daemon-tests-reads). Chain more programming onto it.
pub fn reading_double(
    indexes: std::path::PathBuf,
    embed: corpus_index::types::EmbedFn,
) -> IngestPortDouble {
    IngestPortDouble::new()
        .with_index_dir(indexes)
        .listing_indexes_under_index_dir()
        .opening_indexes_under_index_dir()
        .with_embed_fn(embed)
}
