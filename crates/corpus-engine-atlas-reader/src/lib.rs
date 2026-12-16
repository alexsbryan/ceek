// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai shared/crates/corpus-engine-atlas-reader/src/lib.rs@4b029d3d0
//! The resolved-atlas READ surface — the read/store slice.
//!
//! Campaign record (lift-atlas; queue.toml `lift_atlas`): LIVE_INVENTORY's
//! "Record read" row — `records`/`store`/`opener`/`resolve`/`citation`/
//! `evidence_site`/`question_kind`/`projection`/`raw`/`schema_report`/
//! `section_cache`/`field_model`/`ann_store`/`linalg`/`provider`/`ports` —
//! plus the closure the slice's own fields name, the way the evidence row's
//! `knowledge`/`record` rode: `context` (the `AtlasGraph`/views the opener,
//! provider and resolver reach; minus `typed`, below), `inventory` (the
//! store's census field), `summary` (the port's summary row), `raptor_read`
//! (the port's summary-row type), `chapter_manifest` (the section join),
//! `wikipedia_columnar`/`wikipedia_graph`/`wiki_store` (the opener's
//! store family).
//!
//! Cut with the row (LIVE_INVENTORY decision 2 — the analysis stays p3):
//! `ground/`, `context/typed.rs`, `atlas_navigate_ann` (the grounding walk),
//! `context_filter`, `context_loader`, `cross_corpus`, `governance*`,
//! `investigation_graph`, `parcel_analytics`, `sec_facts`, `meta_atlas`,
//! and the checked-in `fixtures`/`testdata` store fixtures (no campaign
//! consumer; nothing references them). Upstream's `pub use
//! understanding_atlas::oplog` shim rode the governance modules only.
//!
//! `understanding-vocab` keeps the vocabulary door it already had (`atoms`,
//! `edges`); the store (lancedb/arrow/memmap) does not widen it. The write
//! half of this surface lands with lift-reader's rows.

pub mod ann_store;
pub mod bundle;
pub mod chapter_manifest;
pub mod citation;
pub mod context;
pub mod context_filter;
pub mod context_loader;
pub mod cross_corpus;
pub mod evidence_site;
pub mod field_model;
pub mod ground;
pub mod index_fetcher;
pub mod inventory;
pub mod investigation_graph;
pub mod linalg;
pub mod opener;
pub mod party_bridge;
pub mod ports;
pub mod projection;
pub mod provider;
pub mod question_kind;
pub mod raptor_read;
pub mod raw;
pub mod records;
pub mod resolve;
pub mod schema_report;
pub mod section_cache;
// The `StarterQuestion` wire shape, re-homed out of `sovereign-contracts`
// (`daemon_wire/enrich.rs`) — the one contract reach the slice carried;
// the line's wire crate is the re-home row (LIFT_PLAN L2).
pub mod starter_question;
pub mod store;
pub mod summary;
pub mod wiki_store;
pub mod wikipedia_columnar;
pub mod wikipedia_graph;

// The vocabulary door, re-exported so carved modules can say `crate::atoms`.
pub use understanding_vocab::{atoms, edges};
