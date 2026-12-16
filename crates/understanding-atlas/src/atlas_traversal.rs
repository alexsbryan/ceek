// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/understanding-atlas/src/atlas_traversal.rs@4b029d3d0
//! Atlas query traversal — the typed half.
//!
//! Campaign record (lift-atlas): the typed query — classify into a plan,
//! check it against the declared ontology, match, group, and render the
//! prompt — plus `spans`, the deterministic atom-span detector the atlas
//! port names. `brief` rides as closure: the atlas reader's
//! `render_call_chain_brief` reaches `brief::depth_frame_records`, and the
//! file is pure over types the slice already holds. Cut with the row:
//! `meta_atlas/` (the old meta atlas — LIVE_INVENTORY §2).
//!
//! The pure children live here; `question_kind` (host — it embeds) stays in
//! the atlas reader, lifted with that crate.

pub mod brief;
pub mod classifier;
pub mod engine;
pub mod spans;
pub mod typed;
mod typed_check;
mod typed_group;
mod typed_match;
pub mod typed_prompt;

// The declared-ontology fixture the classifier and traversal tests use in
// place of `corpus-engine`'s `recipe_templates::numismatics_policies` (a
// recipe-TOML parser, hence host). Built from language types so the pure tier
// keeps no corpus-engine edge, even in tests.
#[cfg(test)]
pub(crate) mod test_fixtures;
