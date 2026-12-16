// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai shared/crates/sovereign-contracts/src/daemon_wire/ingest.rs@4b029d3d0
//! The engine's ingest progress-event vocabulary — the payload of
//! [`super::ProgressCallback`].
//!
//! Upstream home: the `sovereign-contracts` leaf (`daemon_wire::ingest`),
//! defined there since 2026-09-11 (thin-desktop order) so a client that
//! parses the daemon's progress feed could name it without linking the
//! engine; `corpus_engine::IngestProgress` re-exports it, so the engine,
//! its `ProgressCallback` and commonwealth-api are unchanged. The contracts
//! leaf is not a campaign crate and this one cannot name another crate, so
//! the enum landed beside the callback it closes over. It re-homes with the
//! line's wire crate (corpus-serve, LIFT_PLAN L2).
//!
//! Cut, named: upstream's `IngestProgressView`/`IngestPhaseView`/
//! `IngestOutcomeView` (the client's read of the local-corpus outcome file,
//! a different route's answer) and their `IngestStats` stay with the DR and
//! line rows. Distinct from `oicp_types::ingest::CorpusIngestProgress`
//! (the OICP §5.2 poll shape) — different protocol, same concept; the two
//! names are upstream's.

use serde::{Deserialize, Serialize};

/// Progress updates during corpus ingestion — the engine's progress
/// callback payload AND the wire shape of `CorpusStatusEntry.progress` in
/// commonwealth-api's `GET /internal/corpus/progress`, externally tagged by
/// variant name. Pure serde over primitives; no engine type closes over it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum IngestProgress {
    Downloading {
        percent: f32,
        bytes_downloaded: u64,
        bytes_total: Option<u64>,
    },
    Extracting {
        documents_processed: u64,
    },
    Chunking {
        chunks_created: u64,
    },
    Embedding {
        chunks_embedded: u64,
        /// Total chunks expected. Zero means unknown (e.g. streaming extraction).
        total: u64,
        /// Number of source documents processed so far.
        docs_processed: u64,
        /// Embedding throughput in chunks per second over the last batch.
        chunks_per_sec: f32,
        /// Best-effort upper bound on the number of source documents the
        /// active filter expects to accept (e.g. ~51K for Wikipedia +
        /// `vital_articles_l5`). `None` for unfiltered ingests, where
        /// the natural denominator is shard-scan progress instead.
        ///
        /// When `Some`, the desktop UI prefers `docs_processed /
        /// expected_docs` over the shard-based estimate — that ratio is
        /// the only honest signal for filtered ingests, where the
        /// extractor must scan the entire source ZIP regardless of how
        /// few documents the filter accepts.
        expected_docs: Option<u64>,
    },
    Indexing {
        chunks_indexed: u64,
        total: u64,
    },
    /// Background IVF-PQ rebuild after a delta expansion. Surfaces as
    /// "Optimizing search index…" in the UI; search remains live
    /// throughout. Emitted by `CorpusEngine::expand_corpus` after the
    /// new vectors land — the centroids trained at the original (smaller)
    /// scope are suboptimal at the new scale, so the index is rebuilt
    /// in place.
    ///
    /// `current_chunks` is the chunk count at rebuild start (also the
    /// total since rebuilds run on a frozen snapshot — partitions are
    /// re-trained against the existing data, no chunks are added).
    OptimizingIndex {
        current_chunks: u64,
    },
    /// Post-embed enrichment phases (skeleton extraction, entity
    /// extraction, embedding clustering, cluster labeling, atlas
    /// build). Emitted by the field engine via the enrichment progress
    /// callback after the embed/index pipeline finishes; the desktop
    /// UI maps `phase` to a human-readable label and shows
    /// `detail` verbatim.
    ///
    /// Without this variant, the desktop polled `/internal/corpus/progress`
    /// and saw the last `Embedding` event from before enrichment
    /// started — so any ingest with enrichment enabled (conversations-
    /// anthropic, atlas-bearing recipes) appeared to hang at
    /// "Embedding chunks…" while clustering or entity extraction
    /// burned CPU silently. Observed 2026-05-20 mid-conversations
    /// ingest.
    ///
    /// `phase` is a stable machine token (`skeleton-extraction`,
    /// `entity-extraction`, `clustering`, `cluster-labeling`,
    /// `phase-skipped`, `resuming`). `detail` carries the same
    /// human-readable text the daemon already eprintln's. `fraction`
    /// is set when the underlying phase reports a numeric ratio
    /// (Phase 1b batch progress); `None` otherwise.
    Enriching {
        phase: String,
        detail: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fraction: Option<f32>,
    },
    Complete {
        total_chunks: u64,
        duration_secs: u64,
    },
    /// Terminal failure: the ingest returned `Err` and committed
    /// nothing. Deliberately not emitted for
    /// `corpus_engine::Error::Cancelled` — a user-requested stop is not a
    /// failure, and the daemon clears that corpus's progress entry
    /// rather than recording one.
    ///
    /// This variant exists because the vocabulary could previously
    /// express success but not failure, so a failed ingest had nowhere
    /// to be recorded. `spawn_corpus_install` logged a `tracing::warn!`
    /// and removed the corpus from `active_ingests`; the corpus then
    /// vanished from `/internal/corpus/status`, and the Desktop
    /// poller's "entry disappeared from the snapshot" branch reported
    /// the disappearance as `complete` at 100% ("Done"). Every ingest
    /// failure — a 401 on a gated snapshot, a sha256 mismatch, a full
    /// disk — rendered as a successful install that installed nothing.
    /// Observed against `sep` (the gated `svrnmesh/sep-index` dataset)
    /// on 2026-07-26.
    ///
    /// `message` is the `Display` form of the `Error` that ended the
    /// ingest and is shown to the user verbatim, so errors that can
    /// reach here should read as guidance rather than as a bare status
    /// code (see `corpus_engine::Error::DownloadUnauthorized`).
    Failed {
        message: String,
    },
}
