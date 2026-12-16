// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/corpus-engine/src/enrichment/atlas/analysis/sec_facts/discovery.rs@4b029d3d0
//! Which installed corpora DECLARE the `sec_facts` typed store
//! authoritative — FINANCIAL_CORPORA.md §7.3.
//!
//! One implementation, called by every consumer (ARCH §10.6): the
//! `sec_facts` tool's claim index and the desktop coverage card both
//! resolve through the atlas reader's `authoritative_store_by`, so a corpus
//! cannot be answerable by one and invisible to the other. What is the
//! engine's is the recipe half — [`recipe_authority_tool`] — which the two
//! wrappers here hand it (pb-ingest-dial-tools).
//!
//! Campaign cut (port-tests-restore-engine): the recipe half only.
//! `CorpusEngine`'s `CorpusReadPort::declared_authority_tool` delegates
//! here, as upstream's does. The two store wrappers
//! (`authoritative_store`, `discover_authoritative_stores`) and their
//! tests read `corpus_engine_atlas_reader::sec_facts`, which the
//! atlas-reader lift cut with the p3 analysis apps (LIVE_INVENTORY
//! decision 2; PORT_INVENTORY `sec_facts/`); they return with that store.

/// The `[authority] tool` `corpus_id`'s recipe declares, if any.
pub fn recipe_authority_tool(recipes_dir: &std::path::Path, corpus_id: &str) -> Option<String> {
    // TWO SOURCES FOR THE RECIPE, BOTH LIVE, DISK FIRST — and the next
    // reader needs to know why both exist.
    //
    // The predicate is unchanged: the recipe AUTHOR declares `[authority]`
    // (§7.3). Only the LOOKUP changed. Disk-only was silently wrong for
    // every corpus installed from the CATALOG: that path resolves the
    // recipe through the registry (bundled, or fetched from `toml_url`)
    // and never writes it to `recipes_dir`. Only `setup-sec-corpus.sh`
    // materializes a recipe on disk, so "works from the script, refuses
    // from the catalog" was the observable symptom — the desktop coverage
    // card returned null for a store holding 20 concepts and a valid
    // as-of (order `sec-filings-last-mile`, e2e attempt 4).
    //
    // Disk is checked FIRST so a user override still wins outright,
    // including an override that REMOVES the declaration — the compiled-in
    // copy must never resurrect authority the user's own file dropped.
    // The bundled copy is consulted only when nothing is on disk.
    //
    // A sidecar STILL never grants authority on its own: an id with no
    // resolvable recipe, or one whose recipe declares nothing, is refused
    // exactly as before.
    let recipe_path = recipes_dir.join(corpus_id).join("recipe.toml");
    let from_disk = std::fs::read_to_string(&recipe_path)
        .ok()
        .and_then(|s| crate::Recipe::from_toml(&s).ok());
    let bundled = from_disk.is_none();
    let recipe = from_disk.or_else(|| {
        crate::recipe_source::default_source()
            .recipe_toml(corpus_id)
            .and_then(|toml| crate::Recipe::from_toml(toml).ok())
    });
    let tool = recipe.and_then(|r| r.authority).map(|a| a.tool);
    tracing::debug!(target: "sec_facts",
        corpus_id = %corpus_id, recipe = %recipe_path.display(),
        source = if bundled { "bundled" } else { "on-disk" },
        authority = ?tool,
        "sec_facts: recipe authority resolved");
    tool
}
