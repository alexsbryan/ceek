// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai svrn/crates/sovereign-tools-base/src/web/mod.rs@4b029d3d0
//! The web workflow surface: URL fetch+extract and the search backends.
//!
//! Campaign record (lift-dr): the two modules the DR's port reaches —
//! `extract` (`fetch_and_extract_capped`, `extract_text_from_html`) and
//! `search` (the orchestrator the loop's web leg drives). The `Tool`
//! wrappers below them upstream (`WebSearchTool` / `WebFetchTool`, the
//! registry-facing workflow tools) are a named cut — their unit is the
//! tool registry, not the loop; they return with the row that lifts the
//! tools.

pub mod extract;
pub mod search;
