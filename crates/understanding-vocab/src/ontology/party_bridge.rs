// SPDX-License-Identifier: AGPL-3.0-or-later
//! A pinned table of numeric SEC-to-court party proofs.

use serde::{Deserialize, Serialize};

/// `[enrichment.ontology.party_bridges]` in a corpus recipe. The file is
/// installed beside the recipe and its bytes are part of that version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PartyBridgesDecl {
    pub path: String,
    pub sha256: String,
}
