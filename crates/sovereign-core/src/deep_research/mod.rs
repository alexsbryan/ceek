// SPDX-License-Identifier: AGPL-3.0-or-later
//! The DR loop at its live path: dr-core's loop, and the live port that
//! runs it.
//!
//! Seam record (cec-dedup-dr, L6): the loop's one home is
//! `dr_core::deep_research` — the controller and its fifteen siblings moved
//! there at cec-s1-1-dr-loop, and this row deleted the twins this crate
//! carried. What stays here is the live port, `launch` (the host's
//! prepare/close) and `port` (`LiveResearchPort`, `build_port`): they reach
//! the host's `SetupConfig`, the remote model client, the `reqwest` egress
//! factories, `pdf-extract` and the U's corpus index, which dr-core links
//! none of, and they move to dr-live with cec-d1-live. Until then they sit
//! in the loop's namespace, so the glob below keeps their `super::` paths
//! (and the HTTP/CLI surfaces' `crate::deep_research::` ones) standing; the
//! glob goes when they do.
//!
//! The loop's model calls are dr-core's `InferenceProvider`; the live
//! port's providers are the contract crate's, so they cross into the loop
//! through `crate::dr_provider` (named at each crossing).

pub use dr_core::deep_research::*;

pub mod launch;
pub mod port;
