// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/corpus-engine/src/lib.rs@4b029d3d0
//! corpus-engine — shared corpus ingestion and index management.
//!
//! The lift lands one row of `docs/LIVE_INVENTORY.md` at a time; this crate
//! grows row by row and the module list below is the record of what has
//! landed. Upstream layout at `4b029d3d0`: `ingest/crates/corpus-engine`.
//!
//! Landed (lift-engine, first slice):
//!
//! - [`error`] — the engine's `Error`/`Result`, defined in the `corpus-index`
//!   leaf and re-exported at the historical path.
//! - [`extractors`] — the shared extraction vocabulary (`ExtractedDoc`, the
//!   `Extractor` trait, `DocSource`, the shared utilities, `strip_html`).
//!   The 34 format families are lift-source's slice.
//! - [`chunkers`] — the simple five (fixed/paragraph/passthrough/sectioned/
//!   sentence) plus the `chunk_delta` reindex vocabulary; semantic/threaded/
//!   portal are pass packs, not core.
//! - [`filters`] — the `DocumentFilter` pipeline and all six filters; the
//!   bundled `@bundled:` assets resolve through [`recipe_source`].
//! - [`recipe_source`] — the RecipeSource/AssetSource ports over the
//!   `corpus-engine-recipes` data leaf.
//! - [`recipe_schema`] — the recipe variant-catalog descriptor embed.
//!
//! Landed (lift-engine, the snapshot slice):
//!
//! - [`corpus`] — `Corpus`, defined in the `corpus-index` leaf, re-exported
//!   at the historical path (upstream's own shim, verbatim).
//! - [`types`] — module record: the index-row re-export shims plus
//!   `IndexStats`/`ShardInfo`; `IngestResult` (the dropped `ingest_port`,
//!   decision 6) and `CorpusSpec` (reaches `recipe::Recipe`) are cut by
//!   name, and land with the engine's ingest / recipe slices.
//! - [`engine`] — module record: `engine::ingest_prebuilt::cosine` only,
//!   because the snapshot restore decider calls it; `try_restore_prebuilt`
//!   and the `CorpusEngine` struct land with the engine slices.
//! - [`snapshot`], [`snapshot_compat`], [`snapshot_restore`] — the prebuilt
//!   snapshot format, the ONE restore-acceptance decision and the restorer,
//!   whole (inline tests run; `snapshot_restore_e2e` is `#[ignore]`, it
//!   reads a multi-GB local archive).
//!
//! Landed (lift-engine, the recipe-hub slice):
//!
//! - [`recipe`] — the recipe schema and its ONE load boundary
//!   (`Recipe::from_toml`), whole. Seams, each named at the site: the three
//!   extractor-const serde defaults stand as literals until lift-source
//!   (decision 7); `produces_enriched_atoms` and the
//!   `check_enrichment_type`/`check_enrichment_domain` guards are cut with
//!   the pass contract (lift-reader); `custom_atlas_spec` constructs the
//!   [`enrichment::pipeline::CustomAtlasSpec`] record. The inherited tests
//!   (inline) and `tests/main/{source_tree,recipe_back_compat,
//!   svrn_recipe_shapes}` run.
//! - [`recipe_parsing`] — the TOML parameter validation and error
//!   rewriting, with the two enrichment guards cut (lift-reader) and named.
//! - [`recipe_documents`] — the `[[document]]` blocks and the declared-
//!   metadata rule, whole (its `oicp-types` transcript edge landed in
//!   `crates/oicp-types`).
//! - [`recipe_ontology`] — the `[enrichment.ontology]` versioned block, its
//!   declaration languages (V0/V1), the lifecycle supply and the
//!   resolve-defaults vocabulary; `resolve_defaults::supply` and its tests
//!   are cut with lift-atlas/lift-reader/lift-build and named.
//! - [`enrichment`] — module record: the `CustomAtlasSpec` struct and the
//!   ontology re-export shell the recipe names; the pass contract and the
//!   v2 pipeline return with lift-reader.
//! - [`index`] — the retrieval read-port shim (`corpus_index::index::*` at
//!   the historical `crate::index::*` paths); `field_skeleton`/`raptor`
//!   return with the rows that reach them.
//! - [`extractors::column_aware`] — the two serde shapes the recipe's
//!   `[enrichment.reconciliation.column_aware]` names; the extractor that
//!   consumes them is lift-source's.
//!
//! Landed (lift-engine, the registry slice):
//!
//! - [`registry`] — the `RecipeRegistry` catalog and the `fetch_recipe`
//!   resolution ladder (override → dev dir → verified remote → bundled),
//!   whole with its resolution-policy and snapshot tests. One accessor cut:
//!   `default_local_recipes_dir` reached the `sovereign-contracts` leaf's
//!   `rebrand::svrnmesh_root()` host-path derivation; it returns with the
//!   rows that carry a host (named at the site).
//! - [`recipe_install`] — the write half of the registry (register /
//!   install_local_recipe / the atomic staged writes), whole.
//! - [`recipe_templates`] — the ontology-v1 template catalog over the
//!   recipe port, whole. Its inherited integration test
//!   (`tests/main/recipe_templates.rs`) is cut with the engine slice: it
//!   validates through `testing::validate_recipe_offline`, and `testing`
//!   lands with the engine. (Both back with port-ingest-port.)
//!
//! Landed (lift-engine, the engine-vocabulary slice):
//!
//! The ingest-port vocabulary the engine's files name (LIVE_INVENTORY
//! decision 6 drops the port CONTRACT, not the data): `corpus-index`
//! carries it again at `corpus_index::ingest_port` — the record/outcome/
//! status types, the cooperative-cancel registry and the `IngestProgress`
//! enum (ported from the `sovereign-contracts` wire, which is not a
//! campaign crate; the module's note names its re-home row). On top of it:
//!
//! - [`progress`] — the source-file manifest and the reconstruction report,
//!   whole; the progress-callback re-exports unchanged at their historical
//!   paths. One import seam: `sovereign_contracts::daemon_wire::IngestProgress`
//!   reads `corpus_index::ingest_port::ingest_progress::IngestProgress`.
//! - [`text_store`] — the engine's half of the text store (the extractor
//!   tag, the library digest through the one preimage, the merge rule),
//!   whole. `carry_texts`'s callers are the merge paths (sharding/update
//!   dropped; acquirers lift-source; ingest the next engine slice) — the
//!   third upstream test went with the sharding drop. (The file and that
//!   test are upstream's verbatim again since port-ingest-port.)
//! - `engine::{cancel, document_ledger, ingest_document, ingest_helpers,
//!   article_stats, yield_gate}` — the ingest loop's leaves, whose closure
//!   is the landed recipe pieces plus the extractors vocabulary. Two cuts,
//!   each named at the site: `ingest_helpers::mark_complete_shards` (reads
//!   the shard tags through `extractors::wikipedia_jsonl`, lift-source) and
//!   `CorpusEngine`-side callers. The leaves idle (dead-code warnings)
//!   until the ingest slice lands their caller — the warnings are the
//!   record of what is not wired yet.
//!
//! Landed (lift-engine, the engine slice):
//!
//! - [`engine`] — the `CorpusEngine` struct (its field list cut to what
//!   landed code touches, every cut field named in the module record), the
//!   constructor, the accessors/helpers the landed engine files call
//!   (`try_acquire_partition_lock`, `yield_hook`, `partition_path`,
//!   `corpus`, `expected_embedding_model`, `jsonl_source_shard_count`,
//!   `load_recipe`, `index_dir`, the node-id/cancel accessors), the
//!   `EMBED_BATCH_SIZE`/`INDEX_FLUSH_SIZE` constants and the
//!   `canonical_jsonl_shard_entries`/`blake3_hex` helpers, plus the module
//!   declarations for the preserved engine files: `ingest` (the ingest
//!   pipeline, its enrichment/prebuilt/sharding arms cut and named
//!   in-file), `ingest_factories` (acquire/extract dispatch refusing by
//!   name until lift-source; the chunker factory whole),
//!   `expand` (the filter re-expansion over an existing corpus),
//!   `install_prep` (upstream declared beside `daemon_port`, which is not
//!   landed — the declaration sits in the module record), and
//!   `install_vocab` (the campaign re-home of the dropped port's
//!   `InstallRefusal`/`PreparedInstall`/`json_params_to_toml`). Upstream's
//!   engine-mod tests for the landed surface run unchanged; the rest
//!   return beside the methods they exercise. The upstream
//!   `IndexSource`/`CorpusReadPort` impls and the index/enrichment/status
//!   method families have no landed caller yet — they are the record, in
//!   `engine/mod.rs`.
//!
//! Landed (lift-engine, the reindex/ports slice):
//!
//! - [`freshness`] — the per-document index-recency shim, whole (the data
//!   lives in the `corpus-index` leaf; upstream's own one-line shim,
//!   verbatim).
//! - `engine::reindex` — the document reindex path
//!   (`reindex_by_source_doc_id`, its text-writer and batch-embed
//!   helpers, `ReindexResult`) with its inherited missing-corpus test;
//!   the `CodeWatcher` file path and the portal bullet rescope are cut
//!   and named in the file.
//! - `engine::tool_ports` — the pure `patch_content_recipe` and its two
//!   inherited tests; the port impls are the dropped contract (decision
//!   6), named in the file.
//! - `engine::daemon_port` — the pure parameter-form helpers
//!   (`parameter_kind_label`, `toml_to_json`) and their inherited tests;
//!   the projection pair and the `IngestPort` impl are cut and named in
//!   the file.
//!
//! Landed (lift-source):
//!
//! - [`acquirers`] — the five source families (bulk_download, local_file,
//!   huggingface, inline, http_api with its pagination/follow/rate-limit/
//!   template quarters), whole. One re-home, named at the module: the
//!   `{name}` substitution half of `http_api::template` returns from the
//!   dropped sovereign-contracts leaf to
//!   `acquirers::http_api::url_template` (the engine is its one remaining
//!   consumer; the wrapper's signature is unchanged).
//! - [`extractors`] — the content families, verbatim: the xml pair
//!   (mediawiki/stackexchange, incl. the bzip2/sevenz arms), xml_sections,
//!   json/json_api, csv, parquet, plaintext, html/html_sections,
//!   gutenberg/wikipedia catalogs, the wikipedia family (types/structured/
//!   jsonl/api_article), the chat-export pair, alignment_workspace,
//!   custom_file, the email family (base_subject/segments/embedded +
//!   rfc5322), and the `markdown` feature pair (default-on, as upstream
//!   declares it). Cut, each named in `extractors/mod.rs`: `code` (E1),
//!   `tabular_atoms` + `column_aware`'s extractor half (the
//!   enrichment::atlas atoms — lift-reader), and the described-asset
//!   vertical `described_asset`/`docx`/`xlsx` (the dropped asset_store +
//!   the same atoms); `email_rfc5322` lands minus its optional attachment
//!   dispatch, cut at each site.
//! - [`engine::ingest_factories`] — the acquire/extract dispatch whole,
//!   with the `Code`/`TabularAtoms`/`DescribedAsset` arms refusing by
//!   name and the chunker pass-pack refusals kept. The engine struct
//!   gains the `custom_acquirers`/`custom_extractors` maps (the `custom`
//!   arms' registry, the closure types from the corpus-index leaf) and
//!   `expected_embed_quirks` + `with_embed_quirks`.
//! - `engine::ingest_prebuilt::try_restore_prebuilt` — the prebuilt
//!   short-circuit in `engine::ingest` lands beside the BulkDownloader;
//!   `ingest_helpers::mark_complete_shards` and its three call sites land
//!   beside the `wikipedia_jsonl` tag reader.
//! - `recipe`'s extractor-const defaults read their families again
//!   (email body cap, the wikipedia_structured pattern lists) — decision
//!   7's literals restored to the one decider; the described-asset cap
//!   stays a literal (the vertical is cut) and its seam note names that.
//! - The row's inherited e2e: `tests/main/{chatgpt_real_export,
//!   http_api_pagination_e2e}`; `parquet_ingest_e2e` waits for lift-reader
//!   (named in tests/main.rs).
//!
//! Landed (port-ingest-port; LIVE_INVENTORY decision 6, reversed):
//!
//! - `engine::{daemon_port, tool_ports}` whole — `CorpusEngine`'s
//!   `IngestPort`, `LocalCorpusPort`, `CatalogIngestPort`,
//!   `PartitionMergePort` and `IngestPluginPort` impls — with `engine::status`
//!   and the closure the impls call: [`testing`], [`canonical_sync`],
//!   [`sharding`] (whole), [`update`]`::delta`, [`alignment_projector`] and
//!   `enrichment::provider_inference`. Not lifted: `update::newsworthy_watcher`
//!   and the old `meta_atlas` (LIVE_INVENTORY §2). The port methods that
//!   reach them (`spawn_newsworthy_watcher`, the meta-atlas refresh in
//!   `apply_incremental` and the delta) refuse or skip by name at the site.
//!
//! Deferred, with the row that owes them:
//!
//! - `recipe_corpus_fields`, `recipe_tester` — the first's `check` entry
//!   is `CorpusEngine::recipe_extractor` but it reads stamps through
//!   `enrichment::atlas::read_stamp`; the second adapts
//!   `CorpusEngine::test_recipe` to the `sovereign-contracts`
//!   `recipe::testing` contract. Neither has a row yet.
//! - `engine::atlas_port` (`IngestAtlas`) — the atlas-reader analysis
//!   family; not this row's. `reindex`'s `CodeWatcher` file path stays
//!   cut: it is `extractors::code`, E1's source pack.
//! - the described-asset vertical (`extractors::{described_asset, docx,
//!   xlsx}`, `email_rfc5322`'s attachment dispatch, the engine's
//!   `asset_stores`/`asset_sub_extractors` pair, `recipe_corpus_fields`'s
//!   sibling `described_asset` const) — `asset_store` is on the
//!   LIVE_INVENTORY drop list ("p4 / drop") and the vertical's sidecars
//!   reach `enrichment::atlas` (lift-reader). Lands beside the store
//!   decision and the atoms; named in `extractors/mod.rs`.
//! - `sovereign_config` — the engine slice named it, and it turns out to
//!   reach past this row: `sovereign_config` is a one-line shim over
//!   `sovereign_contracts::config`, a non-campaign leaf, and waits on the
//!   same re-home decision as the `recipe::testing` contract above.

pub mod acquirers;
pub mod alignment_projector;
pub mod atlas_traversal;
pub mod canonical_sync;
pub mod chunkers;
pub mod corpus;
pub mod engine;
pub mod enrichment;
pub mod error;
// Upstream lib.rs re-exports the pair at the crate root (`pub use
// error::{Error, Result};`); the landed files name the module path, the
// typed-records tests name the root (lift-reader).
pub use error::{Error, Result};
pub mod extractors;
// port-serve-compose: cut to `compose`, which ceek-serve's `--data-dir`
// calls as the stock binary's composition does; the cut in its module note.
pub mod face;
pub mod filters;
pub mod freshness;
pub mod index;
// The journal is its own Tier-0 leaf (upstream lib.rs re-exports it under
// the old path so call sites did not move). Landed with lift-reader: the
// reconciliation tree's `oplog` journals its acts through `crate::oplog`.
pub use ::oplog;
pub mod install;
pub mod layer_paths;
pub mod migrate;
pub mod ontology;
pub mod progress;
pub mod publish;
pub mod read_account;
pub mod rebuild;
pub mod recipe;
pub mod recipe_documents;
pub mod recipe_install;
mod recipe_keys;
pub mod recipe_ontology;
mod recipe_parsing;
pub mod recipe_schema;
pub mod recipe_source;
pub mod recipe_templates;
pub mod seeds_layer;
// Typed rows beside the documents layer (`[records]`, operator Addition,
// 2026-11-07, third batch).
mod pinned;
pub mod records;
pub mod registry;
pub mod sharding;
pub mod snapshot;
pub mod snapshot_compat;
pub mod snapshot_restore;
pub mod testing;
pub mod text_store;
pub mod types;
pub mod update;

// ─── Crate-root re-exports (the historical `corpus_engine::*` paths) ──────
//
// Upstream lib.rs re-exports each module's public surface at the crate root;
// the blocks below carry the lines of the landed modules. A block returns
// whole when its module lands whole; a name missing from a block here has
// its row named at the module.

pub use corpus::{Corpus, CORPUS_META_FILENAME};

// The retrieval read-port leaf's types at their historical crate-root paths,
// through the `index` shim, as upstream re-exports them (`Evidence` is the
// type tests/evidence_reds.rs holds to one door).
pub use index::{
    read_provenance, set_provenance, CorpusIndex, CorpusProvenance, DedupeReport,
    EnrichmentChunkRow, Evidence, FilterOverride, InsertChunk, MaintenanceStats, NeighborWindow,
    Retention, ScopeMeta, StoredChunk, StoredChunkWithMetadata,
};

// The yield seam, whole. `YieldHook` answers "stand aside right now?" and has
// no notion of how long you have already stood aside; `DeferralBudget` is the
// bound that makes parking on it safe. Re-exported together, from the crate
// consumers already depend on, so a consumer cannot pick up the predicate
// without the bound in reach (and need not take a second direct dep on the
// leaf — ARCH §8.3). Landed with the engine-vocabulary slice (yield_gate).
pub use corpus_engine_yield::{
    DeferralBudget, DeferralStep, ForegroundLease, ForegroundSignal, YieldHook,
    MAX_FOREGROUND_DEFERRAL,
};

// The engine's crate-root block (upstream also carries IngestAtlas here —
// `engine::atlas_port`, not landed).
pub use engine::{
    ArticleStats, BuildUntil, CancellationFlag, CancellationRegistry, CorpusDiskStatus,
    CorpusEngine, CustomAcquirerFn, CustomExtractorFn, DocumentScope, FolderTiered,
};
pub use enrichment::atlas::atlas_teardown;
pub use enrichment::reprocess_skeleton_failures;
pub use sharding::{
    append_partition_to_canonical, finalize_canonical, merge_partitions_into_canonical,
    AppendReport, MergePhaseProgress, PartitionMergeReport,
};
pub use testing::{
    AcquisitionResult, ChunkingResult, CorpusEstimate, ExtractionResult, FailedRecord, SampleChunk,
    TestOptions, TestQueryResult, TestReport, ValidationResult,
};

// `Evidence`'s value types, from the crate consumers already depend on. A
// caller cannot hold an `Evidence` without being able to read its `Origin` and
// `Custody`, so re-exporting them here is what stops every consumer taking a
// second direct dep on the kernel leaf (ARCH §8.3) — the same reasoning as the
// `YieldHook` + `DeferralBudget` block above.
pub use kernel_types::{ContentHash, CorpusId, Custody, Grain, Locator, Origin, Server, Source};

// The progress module's crate-root block, verbatim from upstream lib.rs
// (every `corpus_engine::IngestProgress` path unchanged).
pub use progress::{
    IngestProgress, ManifestReconstructionReport, ProgressCallback, ReconstructionMethod,
    SourceFileManifest, SourceFileRecord, SourceFileStatus,
};

// The recipe schema's crate-root block, verbatim from upstream lib.rs
// (`DisplayMeta` is the corpus-index leaf shim recipe.rs re-exports).
pub use recipe::{
    AuthorityConfig, Comparison, DisplayMeta, DocFormat, EnrichmentConfig, EntityTypeDecl,
    FollowConfig, HttpMethod, PaginationStrategy, ParameterKind, ParameterSpec, ParameterValue,
    PatternDecl, PrebuiltConfig, Recipe, RelationshipTypeDecl, RequestTemplate, ResolvedParameters,
    RetrievalConfig,
};

pub use snapshot::{
    default_snapshot_filename, prebuilt_toml_snippet, publish_snapshot, read_local_index_meta,
    read_manifest_from_archive, snapshot_enrichment_path, snapshot_index_path,
    LocalIndexMetaSummary, PublishOptions, PublishOutcome, SnapshotManifest,
    SNAPSHOT_ENRICHMENT_PREFIX, SNAPSHOT_INDEX_PREFIX, SNAPSHOT_MANIFEST_FILENAME,
    SNAPSHOT_SCHEMA_VERSION,
};
pub use snapshot_compat::{
    decide_publish_declaration, judge_restored_snapshot, probe_embedding_space_at,
    PublishDeclaration, SnapshotAcceptance,
};
pub use snapshot_restore::{restore_snapshot_archive, RestoreOutcome};
pub use types::{
    BatchEmbedFn, BuiltinCorpus, ChunkRange, CorpusKind, CorpusSpec, DedupPicker, EmbedFn,
    IncompleteIngest, IndexInfo, IndexStats, InferenceFn, IngestResult, RerankConfig, RerankFn,
    ScoredChunk, ShardInfo, DEFAULT_EMBED_DIM,
};

// The registry's crate-root block, verbatim from upstream lib.rs.
pub use registry::{RecipeRegistry, RegistryEntry, RegistryPrebuilt, RegistrySnapshot};

// The extractors' crate-root block, verbatim from upstream lib.rs — both
// modules landed whole with lift-source (html_sections, wikipedia_types).
pub use extractors::html_sections::MissReport as SectionMissReport;
pub use extractors::wikipedia_types::{WikiLink, WikipediaChunkMetadata};
pub use filters::{
    build_filter_pipeline, compute_signature as compute_filter_signature, ComposeMode,
    DocumentFilter, FilterConfig, FilterPipeline, PageviewRankFilter, TitleListFilter,
};
