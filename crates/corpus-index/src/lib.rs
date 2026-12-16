// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai shared/crates/corpus-index/src/lib.rs@4b029d3d0
//! `corpus-index` — the retrieval read-port leaf.
//!
//! The read surface the host and the engine both reach DOWN to: the shape of
//! an index directory, the hybrid search over it, and the rows it persists.
//! Carved out of `corpus-engine` by domains `REVIEW-build-index-read-port`
//! (DE "The read-port leaf, measured again"; DT retrieval cluster dest) so a
//! thin host can open an index by corpus id without linking the engine that
//! produced it.
//!
//! Modules:
//!
//! - [`index`] — `CorpusIndex`, `IndexMeta`, `IndexInfo`-shaped search and the
//!   evidence/provenance read surface.
//! - [`types`] — the index row types (`IndexInfo`, `ScoredChunk`,
//!   `RerankConfig`, `EmbedFn`, …).
//! - [`error`] — the engine's `Error`/`Result`, moved whole so every `?` and
//!   every `From<corpus_engine::Error>` in the monorepo keeps one type
//!   identity.
//! - [`corpus`] — `Corpus`, "which corpus, and where does it live".
//! - [`recipe`] — the persisted setting types the recipe embeds
//!   (`DisplayMeta`, `MutableMergePolicy`).
//! - [`filters`] — `FilterConfig` / `ComposeMode` and the two per-filter
//!   configs.
//! - [`stream_axes`] — the per-corpus stability metadata.
//! - [`chunkers`] — `CommittedChunk`, the `{id, content_hash}` row.
//!
//! The engine re-exports every item at its historical path, so no importer in
//! the monorepo changed.
//!
//! Campaign cut (lift-index): the store only. `ingest_port` is dropped
//! (LIVE_INVENTORY decision 6); `embed_fn`/`embed_http`/`host`/`v1_models`
//! are deferred with `sovereign-contracts` — they exist to reach an
//! inference provider, which the store does not.
//!
//! Lift-engine returned half of that cut (the engine-vocabulary slice): the
//! ingest_port's DATA vocabulary — the record/outcome/status types and the
//! progress callback the engine's ingest names — is back at its historical
//! path ([`ingest_port`]), because the engine's files name it there and
//! decision 6 drops the port CONTRACT (the `IngestPort` traits and the test
//! doubles), not the data the engine carries.
//!
//! port-ingest-port returned the rest (decision 6 reversed by the operator,
//! 2026-10-22): the `IngestPort` trait and its supertraits, with the `merge`
//! and `newsworthy` families, are back verbatim. Only the `double` test
//! doubles stay out (named in [`ingest_port`]).

pub mod chunkers;
pub mod corpus;
pub mod enrichment_state;
pub mod error;
pub mod filters;
pub mod footprint;
pub mod freshness;
pub mod fs_source;
pub mod index;
pub mod ingest_port;
pub mod prompt;
pub mod recall;
pub mod recipe;
pub mod source;
pub mod stream_axes;
pub mod types;
pub mod v1_models;

pub use error::{Error, Result};
