// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/corpus-engine/src/enrichment/atlas/mod.rs@4b029d3d0
//! Atlas Open/Closed surface — campaign module record (lift-reader).
//!
//! Upstream `atlas/mod.rs` declares the whole atlas tree plus the
//! re-export shell that keeps every historical
//! `enrichment::atlas::<item>` path resolving. This row lands the TYPED
//! RECORDS / RESOLVE half (LIVE_INVENTORY "Typed records / RESOLVE" row)
//! with the pieces they name; the rest keeps its upstream cut record:
//!
//! Landed here:
//!
//! - [`resolution`], [`resolution_derived`], [`resolution_documents`],
//!   [`resolution_identity`], [`resolution_ontology`],
//!   [`resolution_placement`], [`resolution_records`],
//!   [`resolution_sources`], [`resolve_records`] — the typed-record
//!   resolution pipeline, verbatim;
//! - [`precision`] — the per-atom precision grades the derived reads
//!   carry;
//! - [`ann_store`] — the ANN write-side shim (the seeding contract the
//!   tests declare through; the table port itself is the atlas-reader
//!   leaf, landed with lift-atlas);
//! - [`analysis`] — the tension/classifier/configuration files the atlas
//!   pipelines' trait hooks and phase drivers reach (module record; the
//!   lift-reader interim single-file splice is superseded by the whole
//!   files) — landed with lift-build;
//! - lift-build's build/resolve closure: [`writer`], [`store`],
//!   [`summary`], [`seed_population`], [`context`], [`context_loader`],
//!   [`ingestion`], [`registry`], [`provider`] — the atlas store/writer
//!   row (LIVE_INVENTORY "Atlas store/writer": `store/*`, `writer.rs`,
//!   `ingestion.rs`, `seed_population.rs`) plus the write-side
//!   `summary`/`registry`/`provider` the store and the ANN backfill
//!   reach. `doc_to_atoms`/`typed_extension` (the same inventory row's
//!   remaining files) are NOT reached by a landed file and keep their
//!   cut record.
//!
//! Campaign cut, named (lift-build): `strategies::code_walk` (the old
//! code-intel vertical, E1), `schema_validation`/`vital_tier`/
//! `wiki_store`/`migrate_ids`/`ontology_coverage` and
//! the p3 `analysis` apps (`gaps`, `parcel_analytics`,
//! `patterns_adapter`, `sec_facts`, `starter_questions`) return beside
//! the rows that land them; `writer`'s `write_atlas_gaps`/
//! `write_atlas_pattern_findings` are cut with them (named in the
//! module). The leaf read periphery (`context_filter`, `ground`,
//! `inventory`, `cross_corpus`) resolves through the atlas-reader
//! re-export block below — `context_filter`/`context_loader`/`ground`/
//! `cross_corpus` landed in the leaf with lift-build. The inherited
//! tests that wrote a full atlas through `writer::write_atlas_full`
//! (three in `resolution_records/declared_document_read_tests.rs`, one
//! in `resolution_identity/source_subject_tests.rs`) are cut with the
//! writer's store-round-trip test module and return beside the store
//! row's remaining consumers.

pub mod analysis;
pub mod ann_store;
// `atoms` and `edges` live in the `understanding-vocab` leaf since
// 2026-09-03; re-exported here so the historical paths keep resolving.
pub use understanding_vocab::atoms;
// The atlas READ surface lives in the `corpus-engine-atlas-reader` leaf since
// 2026-09-21 (FIVE_PROGRAMS §12 decision 1); re-exported here so the
// historical paths keep resolving. Writers stay below. (`axis_catalog` is
// the understanding-vocab module here — upstream resolved it through the
// atlas-reader leaf's vocab re-exports; the campaign's atlas-reader record
// re-exports `atoms`/`edges` only, so the axis vocabulary comes straight
// from the leaf.)
pub use corpus_engine_atlas_reader::inventory::{AtlasInventory, RowFit, RowInert};
pub use corpus_engine_atlas_reader::party_bridge;
pub use corpus_engine_atlas_reader::{
    citation, context_filter, evidence_site, ground, inventory, projection, section_cache,
};
pub mod atoms_delta;
pub mod context;
pub mod context_loader;
pub mod cross_corpus;
pub mod doc_to_atoms;
pub mod ingestion;
pub mod ontology_coverage;
pub mod precision;
pub mod provider;
pub mod registry;
pub mod schema_validation;
pub mod seed_population;
pub mod store;
pub mod strategies;
pub mod summary;
pub mod writer;
pub use understanding_vocab::edges;
pub mod resolution;
pub mod resolution_admission;
pub mod resolution_attest;
pub mod resolution_copies;
pub mod resolution_derived;
pub mod resolution_documents;
pub mod resolution_field_relations;
pub mod resolution_fields;
pub mod resolution_identity;
pub mod resolution_lines;
pub mod resolution_ontology;
pub mod resolution_pairs;
pub mod resolution_periods;
pub mod resolution_placement;
pub mod resolution_records;
pub mod resolution_rules;
pub mod resolution_signs;
pub mod resolution_sources;
pub mod resolution_tables;
pub mod resolution_totals;
pub mod resolution_voices;
pub mod resolve_records;
pub use corpus_engine_atlas_reader::resolve;
pub use understanding_vocab::stable_key;

pub use atoms::{
    AtomEnvelope, AtomId, AtomType, AtomsFile, ChunkRef, Claim, Configuration, Entity, Event,
    Question, Relation, ResolutionStatus, SectionPosition, SectionRange, State,
};
pub use axis_catalog::{
    all_axes, axes_for_mode, axis_by_key, AxisAtomShape, GatingField, TypedAxis, AXIS_CATALOG,
};
pub use citation::{apply_citation, SourceCitation};
pub use corpus_engine_atlas_reader::raw::atoms_content_hash;
pub use corpus_engine_atlas_reader::schema_report::read_schema_validation_report;
pub use edges::{Edge, EdgeId, EdgeProvenance, EdgeType, EdgesFile};
pub use ingestion::{AtlasData, AtlasIngestion, AtlasIngestionConfig};
pub use registry::AtlasIngestionRegistry;
pub use resolution::{
    fold, resolve_entities_and_events, resolve_entities_and_events_with, resolve_step_3b,
    resolve_step_3b_with, ResolutionOutput, Step3bOutput, Trajectory, TrajectoryState,
    TrajectoryTransition,
};
pub use resolution_documents::{
    read_stamp, section_key, stamp_claim_documents, DocumentIdentity, DocumentMetadata,
    DocumentStampReport, DocumentTexts, MetadataOnlyDocument, SectionDocuments, SourceDocument,
};
pub use resolution_ontology::ResolutionPolicy;
pub use resolution_placement::{place_index_chunks, PlacementReport, Unplaced};
pub use resolution_sources::{
    identity_rulings_path, next_entity_index, project_source_atoms, project_source_atoms_ruled,
    same_as_errors, IdentityRulings, Participants, SameAsReport, SourceFoldReport,
    SourceProjection, SourceReport, IDENTITY_RULINGS_FILE, MENTIONED_ATTRIBUTE, RULED_BY_ATTRIBUTE,
    RULED_DIFFERENT_ATTRIBUTE, SAME_AS_ATTRIBUTE,
};
pub use resolve::{resolve_evidence, EvidenceFetcher, ResolveLedger, ResolvedChunk};
pub use schema_validation::{
    build_report as build_schema_validation_report, compare_across_corpora, count_open_questions,
    count_transitions_without_trigger, count_ungrounded_claims, SchemaComparison,
    SchemaValidationInput, SchemaValidationReport,
};
pub use stable_key::StableAtomKey;
pub use summary::{
    compute_summary as compute_atlas_summary, read_current_summary as read_current_atlas_summary,
    read_or_compute_summary as read_or_compute_atlas_summary, AnnSummary, AtlasSummary,
    OntologySummary,
};
pub use understanding_vocab::axis_catalog;
pub use writer::{
    append_atoms_and_edges, read_atlas_atoms, read_atlas_cross_corpus_edges, read_atlas_edges,
    read_atlas_ontology, read_tension_candidates, write_atlas, write_atlas_atoms,
    write_atlas_configurations, write_atlas_cross_corpus_edges, write_atlas_edges,
    write_atlas_failures, write_atlas_full, write_atlas_gaps, write_atlas_ontology,
    write_atlas_pattern_findings, write_tension_candidates, AtlasOntologyFile, AtlasWritten,
    ResolutionFailuresFile, TrajectoriesFile, ATLAS_DIRNAME,
};

use std::path::Path;

/// Folder-ingest v1 §3.3 — atomically remove a corpus's
/// `atlas/` directory under its index root. Used when the user
/// disables enrichment on a watched-folder corpus, or when a
/// failed build leaves partial state behind.
///
/// "Atomic" here means: rename the live directory to a `.retired-
/// <ts>` sibling first, then `remove_dir_all` the renamed copy.
/// A concurrent reader that resolved the path before the rename
/// still sees a consistent atlas state (under the renamed path);
/// a reader that resolves after the rename sees no atlas dir.
/// The actual remove is best-effort — if it fails (permissions,
/// race, etc.), the renamed directory is left on disk for the
/// operator to inspect; subsequent calls re-rename to a fresh
/// timestamp so we never block on stale debris.
///
/// Idempotent: a missing `atlas/` dir returns `Ok(())` rather
/// than `Err`. Callers can drive teardown without first checking
/// existence.
///
/// # Examples
/// ```
/// # use std::fs;
/// # let dir = tempfile::tempdir().unwrap();
/// // No-op when the dir doesn't exist.
/// corpus_engine::atlas_teardown(dir.path(), "missing-corpus").unwrap();
/// ```
pub fn atlas_teardown(index_dir: &Path, corpus_id: &str) -> std::io::Result<()> {
    let atlas_dir = index_dir.join(corpus_id).join(ATLAS_DIRNAME);
    if !atlas_dir.exists() {
        return Ok(());
    }
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let retired = index_dir
        .join(corpus_id)
        .join(format!(".atlas-retired-{ts}"));
    std::fs::rename(&atlas_dir, &retired)?;
    // Best-effort delete. Failure here is logged, not fatal —
    // the rename already succeeded so the corpus is in the
    // post-teardown state from any reader's perspective.
    if let Err(e) = std::fs::remove_dir_all(&retired) {
        tracing::warn!(
            retired = %retired.display(),
            "atlas_teardown: rename succeeded but remove_dir_all failed: {e}"
        );
    }
    Ok(())
}

#[cfg(test)]
mod teardown_tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn teardown_missing_dir_is_ok() {
        // Idempotent: calling teardown on a corpus that has no
        // atlas/ subdir is a no-op success.
        let dir = tempdir().unwrap();
        atlas_teardown(dir.path(), "no-such-corpus").unwrap();
    }

    #[test]
    fn teardown_removes_atlas_directory() {
        let index = tempdir().unwrap();
        let atlas = index.path().join("c1").join(ATLAS_DIRNAME);
        fs::create_dir_all(&atlas).unwrap();
        fs::write(atlas.join("atoms.json"), "[]").unwrap();
        fs::write(atlas.join("edges.json"), "[]").unwrap();

        atlas_teardown(index.path(), "c1").unwrap();

        assert!(!atlas.exists(), "atlas dir should be gone");
        // The corpus's index dir survives — only `atlas/` was
        // removed. Other corpus state (chunks, manifest) lives
        // alongside and stays untouched.
        assert!(index.path().join("c1").exists());
    }

    #[test]
    fn teardown_is_atomic_via_rename() {
        // The teardown renames the atlas dir to a `.atlas-
        // retired-<ts>` sibling before deletion. Even if the
        // remove fails (e.g. a file is in use on Windows), the
        // canonical `atlas/` path is gone — readers that
        // resolve the path post-rename see no atlas state. The
        // retired sibling may linger but is not the canonical
        // location any reader looks at.
        let index = tempdir().unwrap();
        let atlas = index.path().join("c1").join(ATLAS_DIRNAME);
        fs::create_dir_all(&atlas).unwrap();
        fs::write(atlas.join("atoms.json"), "[]").unwrap();

        atlas_teardown(index.path(), "c1").unwrap();
        assert!(!atlas.exists(), "canonical atlas dir gone after teardown");
    }

    #[test]
    fn teardown_can_be_called_twice() {
        // Calling teardown after a successful teardown is a
        // no-op (the dir is already gone). This matters because
        // the watched-folder manager calls teardown on disable;
        // a user who clicks Disable then Disable-again must not
        // see an error.
        let index = tempdir().unwrap();
        let atlas = index.path().join("c1").join(ATLAS_DIRNAME);
        fs::create_dir_all(&atlas).unwrap();
        atlas_teardown(index.path(), "c1").unwrap();
        atlas_teardown(index.path(), "c1").unwrap();
    }
}
