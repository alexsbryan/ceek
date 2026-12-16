// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai svrn/crates/sovereign-daemon/tests/main.rs@4b029d3d0
//! One integration-test binary for this crate.
//!
//! Each former `tests/<name>.rs` is now `tests/main/<name>.rs`, declared
//! below, so cargo links ONE executable instead of one per file. Every
//! test still runs; its name gains the module path as a prefix, so a
//! filter that named a file now names a module:
//!
//!     cargo test -p <crate> --test main <module>::
//!
//! `#[path]` is load-bearing: `tests/main.rs` is a CRATE ROOT, so a bare
//! `mod foo;` resolves to `tests/foo.rs` — which cargo would then also
//! link as its own test binary, which is the thing this file exists to
//! stop. The attribute keeps the sources in `tests/main/`, a directory
//! cargo does not scan for targets.
//!
//! Files still sitting directly in `tests/` are there on purpose — they
//! need process isolation, or a `.config/nextest.toml` override keys on
//! their binary name. Do not fold those in.

//!
//! Campaign record (port-host, port-corpus-routes, port-evidence-routes):
//! the modules lifted so far — `common`, `oicp_align_e2e`, `oicp_evidence_e2e`,
//! `oicp_install_recipe_e2e`, `oicp_locator_e2e`,
//! `oicp_records_e2e`, `oicp_sentences_e2e`, `oicp_verify_e2e`,
//! `oicp_verify_sentences_e2e`,
//! `oicp_search_e2e` and `research_surface_e2e`. Upstream's other modules land with the rows that
//! lift their routes (port-corpus-routes, port-evidence-routes) or stay
//! upstream with the code they drive.

#[path = "main/common/mod.rs"]
mod common;
#[path = "main/embed_query_prompt_e2e.rs"]
mod embed_query_prompt_e2e;
#[path = "main/install_reach_e2e.rs"]
mod install_reach_e2e;
#[path = "main/oicp_align_e2e.rs"]
mod oicp_align_e2e;
#[path = "main/oicp_consult_e2e.rs"]
mod oicp_consult_e2e;
#[path = "main/oicp_consult_flight_e2e.rs"]
mod oicp_consult_flight_e2e;
#[path = "main/oicp_evidence_e2e.rs"]
mod oicp_evidence_e2e;
#[path = "main/oicp_identity_e2e.rs"]
mod oicp_identity_e2e;
#[path = "main/oicp_install_recipe_e2e.rs"]
mod oicp_install_recipe_e2e;
#[path = "main/oicp_locator_e2e.rs"]
mod oicp_locator_e2e;
#[path = "main/oicp_records_e2e.rs"]
mod oicp_records_e2e;
#[path = "main/oicp_scope_e2e.rs"]
mod oicp_scope_e2e;
#[path = "main/oicp_search_e2e.rs"]
mod oicp_search_e2e;
#[path = "main/oicp_sentences_e2e.rs"]
mod oicp_sentences_e2e;
#[path = "main/oicp_served_e2e.rs"]
mod oicp_served_e2e;
#[path = "main/oicp_verify_e2e.rs"]
mod oicp_verify_e2e;
#[path = "main/oicp_verify_falsify_e2e.rs"]
mod oicp_verify_falsify_e2e;
#[path = "main/oicp_verify_prove_e2e.rs"]
mod oicp_verify_prove_e2e;
#[path = "main/oicp_verify_sentences_e2e.rs"]
mod oicp_verify_sentences_e2e;
#[path = "main/research_surface_e2e.rs"]
mod research_surface_e2e;
