// SPDX-License-Identifier: AGPL-3.0-or-later
//! Install's part, in place of upstream's collaborative-ingest part
//! (`svrn/crates/sovereign-daemon/src/state/ingest.rs`@4b029d3d0). Campaign
//! code: upstream's part also holds the work queue, the ingest grants, the
//! peer pull loops and their verify reports, the mesh quiesce flag, the
//! throttle dial and the newsworthy tick — collaborative ingest across a
//! mesh, which the port does not carry. The two fields the OICP install and
//! progress routes read are kept at upstream's names.

use std::collections::{HashMap, HashSet};

use corpus_index::ingest_port::ingest_progress::IngestProgress;
use tokio::sync::RwLock;

/// Install's fields, held as `AppStateInner::ingest`.
#[derive(Default)]
pub struct IngestPart {
    /// Corpus ids with an install running on this host — a second install
    /// of one of them is `spawned: false`.
    pub active_ingests: RwLock<HashSet<String>>,
    /// The latest progress per corpus id, written by the install's progress
    /// callback and read by `/oicp/v1/corpus/progress`.
    pub corpus_progress: RwLock<HashMap<String, IngestProgress>>,
}
