// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/corpus-engine/src/update/mod.rs@4b029d3d0
pub mod delta;
pub mod from_source;
// Campaign cut (port-ingest-port): `newsworthy_watcher` (the portal-events
// watcher) is not lifted. It rebuilds the old meta atlas, which LIVE_INVENTORY
// §2 drops; `IngestPort::spawn_newsworthy_watcher` refuses by name.

#[cfg(feature = "treesitter")]
pub mod watch;

// watcher_coordinator + lint/test/project-index watchers moved to
// `corpus-engine-watchers` (R4 Step 1, DECOMPOSITION.md). Only the
// SCIP `watch::CodeWatcher` (genuinely tree-sitter-coupled) stays.
