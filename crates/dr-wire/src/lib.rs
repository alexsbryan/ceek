// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai shared/crates/sovereign-contracts/src/daemon_wire.rs@4b029d3d0
//! The research wire: the request/frame/progress/report shapes of the DR's
//! `/v1/research` surface, at `dr_wire`.
//!
//! Campaign record (cec-s1-1-dr-loop; the row's wire unit, PORT_INVENTORY
//! "sovereign-contracts/src/daemon_wire/research.rs → dr-wire, adapt"):
//! upstream this file declares ~21 per-family wire modules and carries the
//! local-corpus/context-window bodies inline; the campaign crate carries
//! only the research family, verbatim in `research.rs`. The other family
//! records and the inline bodies are the named cut — each returns with the
//! row that lifts its route family; their absence here is the record.

// Per-family files, re-exported flat so every wire shape keeps the one
// path `dr_wire::Name` (the size ratchet is per crate, not per file; the
// split is for the reader).
pub mod research;
pub use research::*;
