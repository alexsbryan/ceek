// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/corpus-engine/src/types.rs@4b029d3d0
//! corpus-engine's shared type vocabulary — a module record (lift-engine):
//! the re-export shims, the two stats structs the snapshot family reads, and
//! (the recipe-hub slice) `CorpusSpec`, whose `Inline` variant carries
//! `recipe::Recipe`. The `IngestResult` shim named below landed with the
//! engine slice — the ingest modules that produce it are declared in
//! `engine/mod.rs`.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

// The index row types are DEFINED in the `corpus-index` leaf.
pub use corpus_index::prompt::InferenceFn;
// The ingest run's outcome type, from the same leaf at its historical path
// (LIVE_INVENTORY decision 6 drops the port CONTRACT, not the data; the
// result type returned beside the engine's ingest modules).
pub use corpus_index::ingest_port::daemon::IngestResult;
pub use corpus_index::types::{
    BatchEmbedFn, BuiltinCorpus, ChunkRange, CorpusKind, DedupPicker, EmbedFn, IncompleteIngest,
    IndexInfo, RerankConfig, RerankFn, ScoredChunk, DEFAULT_EMBED_DIM,
}; // shim: moved by domains REVIEW-build-index-read-port // shim: moved by pb-cli-llm-ingest-move-remainder

// ─── Index Statistics ───────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IndexStats {
    pub corpus_id: String,
    pub total_chunks: u64,
    pub min_chunk_id: u64,
    pub max_chunk_id: u64,
    pub index_size_bytes: u64,
}

// ─── Shard Info ─────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShardInfo {
    pub path: PathBuf,
    pub chunk_range: ChunkRange,
    pub chunk_count: u64,
    pub size_bytes: u64,
}

// ─── Corpus Spec ────────────────────────────────────────

/// What to ingest: either a builtin corpus by ID, a recipe path, or
/// an in-memory recipe.
///
/// `Inline` is used by the on-demand catalog flow: the
/// [`crate::catalog::CatalogIngestService`] resolves a content
/// recipe (`gutenberg-work`), patches its `[corpus] id`, the acquire
/// URL, and the parent corpus id, then hands the mutated recipe to
/// `CorpusEngine::ingest()` without writing a per-work TOML to
/// disk.
#[derive(Debug, Clone)]
pub enum CorpusSpec {
    Builtin(String),
    RecipePath(PathBuf),
    Inline(Box<crate::recipe::Recipe>),
}
