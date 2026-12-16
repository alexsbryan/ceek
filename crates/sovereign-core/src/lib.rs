// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai svrn/crates/sovereign-core/src/lib.rs@4b029d3d0
//! The DR's live port and HTTP/CLI surfaces over dr-core's loop, and the
//! gate/quote-align slices the Evidence line reaches.
//!
//! Campaign record (lift-dr): upstream lib.rs is a ~60-module record over
//! the whole daemon core; this file is the seam record for the modules the
//! lift-dr row landed, carrying their crate-root declaration and re-export
//! lines verbatim.
//!
//! The contract modules (error, egress, traits, types, observer,
//! local_inference, setup_config, rebrand, slot_policy, daemon_wire, health,
//! skills, intent_policy, mcp_config, guest_pages, memory_config,
//! tool_bundle, registry) live in `sovereign-contracts` — the one copy in
//! the workspace — and are re-exported here at their historical
//! `sovereign_core::` paths exactly as upstream re-exports them (its
//! lib.rs lines 62-69). The lift-dr as-found commit had carried in-crate
//! copies because the contracts leaf was not yet a campaign crate; this row
//! deleted them so a contract type has ONE definition (ARCH principle 8).
//!
//! Named cuts, with the row that carries each back: the `Runtime` god
//! object and with it the answering/router/executor/memory/classifier
//! modules and the gate's Runtime-side side-arms (their unit is the
//! sovereign daemon core); with Runtime went `runtime/grounding`'s
//! `impl Runtime` constructor and the conversation/asset sealing helpers
//! only a Runtime-held gate calls — the reached judge/config/value-presence/
//! call-census/search slices land under `runtime::grounding`. The
//! `model_family`/`models_manifest`/`identity`/`in_flight`/`self_claims`/
//! `peer`/`notes`/`middleware` re-exports and the `launch` module are not
//! reached by the loop; their absence here is the record.
//!
//! The loop's one home (cec-dedup-dr, L6): the loop, the gate's judge and
//! the slices cec-s1-1-dr-loop landed in dr-core (`deep_research`'s
//! fifteen modules; `runtime`'s judge slice, `number_words` and
//! `admission`; `claim_class_classifier`, `router_axis`, `time`) were
//! deleted here, and their callers name `dr_core`. This crate keeps the
//! live port and the HTTP/CLI surfaces (cec-d1-live's), and the Evidence
//! line's quote guard and native grounding (they reach `quote-align`).

// The DR loop at its live path — dr-core's loop and the live port that runs
// it (`launch`, `port`), which moves to dr-live with cec-d1-live; see the
// record in deep_research/mod.rs.
pub mod deep_research;

// The models' bridge into the loop: the live port's providers are the
// contract crate's, the loop's and the judge's are dr-core's (cec-dedup-dr).
pub mod dr_provider;

// The caller's corpus scope (port-corpus-routes: the PrincipalScope slice of
// upstream `context.rs`; the OICP read surface decides with it).
pub mod context;
pub mod role;
pub mod runtime;
pub mod title;

// The gate/quote-align slices (LIVE_INVENTORY's Evidence row: "the DR's
// gate/quote-align"; ports.py names sovereign-core as their unit and this
// row as their carrier).
pub mod quote_verification;

// The DR's HTTP/CLI surfaces, re-homed beside the loop they drive (upstream
// `sovereign-daemon/src/research_http.rs` and
// `sovereign-cli/src/deep_research_cmd.rs`; `http_response` is the daemon's
// 120-line error-shape helper they share).
pub mod deep_research_cmd;
pub mod dr_cli;
pub mod http_response;
pub mod research_http;

// The daemon↔package contract slices the loop reaches, re-exported from
// `sovereign-contracts` at exactly these paths (upstream lib.rs lines
// 62-69), so every `sovereign_core::{types, error, ...}` import stands.
pub use sovereign_contracts::{
    daemon_wire, egress, error, guest_pages, health, intent_policy, local_inference, mcp_config,
    memory_config, observer, rebrand, registry, setup_config, skills, slot_policy, tool_bundle,
    traits, types,
};

// The OICP vocabulary, at its historical `sovereign_core::oicp` path.
pub use oicp_types as oicp;

// Re-export commonly used items at the crate root.
//
// `traits::*` / `types::*` are BOUNDED globs (quality program R1,
// 2026-07-11): they alias the contract modules whose surfaces are explicit
// lists, so this root widens only via a reviewable edit there.
pub use error::{Error, Result};
pub use traits::*;
pub use types::*;
