// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/corpus-engine/src/extractors/column_aware.rs@4b029d3d0
//! The column-aware extractor's recipe-facing configuration (lift-engine,
//! the recipe-hub slice).
//!
//! `EnrichmentConfig.reconciliation.column_aware` (`recipe.rs`) names these
//! two serde shapes, so they land ahead of the extractor that consumes them
//! (lift-source owns this file whole). Everything else of upstream
//! `column_aware.rs` — `ColumnHeaderMap::classify` (returns the enrichment
//! `EntityType`, lift-reader's), the embedding-centroid classifier, the
//! parquet column signal reader — is cut with that row; every absent item
//! is the record.

use serde::{Deserialize, Serialize};

/// Per-header → entity-type hint. The default map covers the headers
/// most likely to appear in Enron-style finance/operations
/// spreadsheets; recipe-authors extend it via the
/// `[enrichment.reconciliation.column_aware]` TOML block.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ColumnHeaderMap {
    pub person_headers: Vec<String>,
    pub organization_headers: Vec<String>,
    pub place_headers: Vec<String>,
}

impl Default for ColumnHeaderMap {
    fn default() -> Self {
        Self {
            person_headers: vec![
                "employee".into(),
                "person".into(),
                "name".into(),
                "trader".into(),
                "owner".into(),
                "contact".into(),
                "attendee".into(),
                // Person-bearing roles common in org charts, budgets,
                // and rosters — the cell value is a human's name. The
                // classifier substring-matches, so "Engineering
                // Manager" / "Reports To" / "Project Sponsor" all hit.
                "manager".into(),
                "reports to".into(),
                "reports_to".into(),
                "sponsor".into(),
                "supervisor".into(),
                "approver".into(),
                "requestor".into(),
            ],
            organization_headers: vec![
                "counterparty".into(),
                "customer".into(),
                "vendor".into(),
                "supplier".into(),
                "company".into(),
                "organization".into(),
                "client".into(),
                "broker".into(),
            ],
            place_headers: vec![
                "city".into(),
                "state".into(),
                "country".into(),
                "location".into(),
            ],
        }
    }
}

/// Configuration the recipe's `[enrichment.reconciliation]` block
/// passes through.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ColumnAwareConfig {
    #[serde(default)]
    pub column_headers: ColumnHeaderMap,
    /// Maximum entities to emit per sheet × header pair. Caps the
    /// noise on long lists (e.g. a 30k-row counterparty ledger).
    /// Zero = no cap.
    #[serde(default)]
    pub max_entities_per_column: usize,
}
