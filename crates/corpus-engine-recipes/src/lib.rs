// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/sovereign-recipes/src/lib.rs@4b029d3d0
//! The bundled recipe definitions as static data (five-programs-52).
//!
//! Every list is hand-written, one line per directory; the tree test below
//! names any directory a list is missing, and any entry with no directory.

macro_rules! recipe {
    ($id:literal) => {
        ($id, include_str!(concat!("../", $id, "/recipe.toml")))
    };
}

macro_rules! template {
    ($name:literal) => {
        (
            $name,
            include_str!(concat!("../_templates/ontology-v1/", $name, "/recipe.toml")),
        )
    };
}

/// The catalogued recipes: exactly the ids `registry.toml` lists.
pub const RECIPES: &[(&str, &str)] = &[
    recipe!("wikipedia"),
    recipe!("wikipedia-simple"),
    recipe!("stackexchange"),
    recipe!("stackexchange-knowledge"),
    recipe!("openalex"),
    recipe!("gutenberg"),
    recipe!("gutenberg-work"),
    recipe!("wikipedia-catalog"),
    recipe!("wikipedia-article"),
    recipe!("wikipedia-newsworthy"),
    recipe!("sep"),
    recipe!("crs_reports"),
    recipe!("federal-register-presidential"),
    recipe!("us-code"),
    recipe!("olc-opinions"),
    recipe!("scotus-opinions"),
    recipe!("conversations-anthropic"),
    recipe!("conversations-chatgpt"),
    recipe!("enron-sample"),
    recipe!("enron-sample-onemailbox"),
    recipe!("enron-sample-tiny"),
    recipe!("enron-sample-multi-tiny"),
    recipe!("enron-sample-multi-wide"),
    recipe!("uap-blue-book"),
    recipe!("uap-blue-book-scans"),
    recipe!("uap-blue-book-index"),
    recipe!("email-archive"),
    recipe!("brothers-karamazov-book-1"),
    recipe!("sec-filings-company"),
    recipe!("federalist-starter"),
    recipe!("scotus-opinions-bulk"),
    recipe!("scotus-oral-arguments"),
    recipe!("scdb"),
    recipe!("llama-cpp-code"),
    recipe!("llama-cpp-issues"),
    recipe!("llama-cpp-merged-changes"),
    recipe!("github-repository"),
    recipe!("financebench-filings"),
    recipe!("sec-tagged-facts"),
    recipe!("finer-139"),
    recipe!("wessex-hoard-doc"),
    recipe!("sep-consciousness-doc"),
    recipe!("sep-zombies-doc"),
    recipe!("federalist-10-51-doc"),
    recipe!("civil-disobedience-doc"),
    recipe!("communist-manifesto-doc"),
    recipe!("areopagitica-doc"),
    recipe!("common-sense-doc"),
    recipe!("brothers-karamazov-book-1-doc"),
    recipe!("titanic-collision-doc"),
];

macro_rules! source {
    ($id:literal, $file:literal) => {
        ($id, $file, include_str!(concat!("../", $id, "/", $file)))
    };
}

/// The local sources that ship beside a catalogued recipe: `(id, file, text)`,
/// the file named as the recipe's relative `[acquire] path` names it. An
/// install by id writes them beside the registered recipe, so the recipe is
/// all it takes (docs/UI_LAYER_SPEC.md §7.1).
pub const SOURCES: &[(&str, &str, &str)] = &[
    source!("wessex-hoard-doc", "wessex-hoard.md"),
    source!("federalist-10-51-doc", "federalist-10-51.md"),
    source!("civil-disobedience-doc", "civil-disobedience.md"),
    source!("communist-manifesto-doc", "communist-manifesto.md"),
    source!("areopagitica-doc", "areopagitica.md"),
    source!("common-sense-doc", "common-sense.md"),
    source!(
        "brothers-karamazov-book-1-doc",
        "brothers-karamazov-book-1.md"
    ),
    // Two accounts in a folder read as a directory, one document each.
    source!("titanic-collision-doc", "accounts/beesley-collision.md"),
    source!("titanic-collision-doc", "accounts/gracie-iceberg.md"),
];

/// Recipe directories outside the catalog. Kept apart from [`RECIPES`]: the
/// registry's offline fallback resolves any id it is handed, so bundling
/// these there would change what an offline lookup answers.
pub const UNCATALOGED: &[(&str, &str)] = &[
    recipe!("agent-sessions"),
    recipe!("agent-sessions-atlas"),
    recipe!("arch-principles"),
    recipe!("chaos-saltgrass"),
    recipe!("chaos-secret-agent"),
    recipe!("climb-ostrom"),
    recipe!("codebase"),
    recipe!("maple-house"),
    recipe!("proxy-company"),
    recipe!("sf-assessor-roll"),
    recipe!("system-overview"),
    recipe!("wessex-hoard"),
];

/// `<id>/truth.json` for every recipe that carries one.
pub const TRUTH: &[(&str, &str)] = &[
    ("maple-house", include_str!("../maple-house/truth.json")),
    ("wessex-hoard", include_str!("../wessex-hoard/truth.json")),
];

/// The `_templates/ontology-v1/` templates, sorted by name.
pub const TEMPLATES: &[(&str, &str)] = &[
    template!("contracts"),
    template!("due-diligence"),
    template!("engineering-org"),
    template!("governance"),
    template!("literary"),
    template!("materials-lab"),
    template!("numismatics"),
    template!("patient-community"),
    template!("product-support"),
    template!("research-notebook"),
];

/// The registry catalog.
pub const REGISTRY_TOML: &str = include_str!("../registry.toml");

pub const VITAL_ARTICLES_L1: &[u8] = include_bytes!("../wikipedia/data/vital_articles_l1.txt");
pub const VITAL_ARTICLES_L2: &[u8] = include_bytes!("../wikipedia/data/vital_articles_l2.txt");
pub const VITAL_ARTICLES_L3: &[u8] = include_bytes!("../wikipedia/data/vital_articles_l3.txt");
pub const VITAL_ARTICLES_L4: &[u8] = include_bytes!("../wikipedia/data/vital_articles_l4.txt");
pub const VITAL_ARTICLES_L5: &[u8] = include_bytes!("../wikipedia/data/vital_articles_l5.txt");

/// Domains whose addresses name no organization (`_assets/build_mailbox_providers.py`).
pub const MAILBOX_PROVIDERS: &[u8] = include_bytes!("../_assets/mailbox_providers.txt");

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::path::{Path, PathBuf};

    fn root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
    }

    fn dirs_holding(parent: &Path, file: &str) -> BTreeSet<String> {
        std::fs::read_dir(parent)
            .unwrap_or_else(|e| panic!("read_dir {}: {e}", parent.display()))
            .map(|e| e.expect("dir entry").path())
            .filter(|p| p.join(file).is_file())
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect()
    }

    fn ids(list: &[(&str, &str)]) -> BTreeSet<String> {
        list.iter().map(|(id, _)| id.to_string()).collect()
    }

    fn assert_same(what: &str, listed: &BTreeSet<String>, on_disk: &BTreeSet<String>) {
        let missing: Vec<_> = on_disk.difference(listed).collect();
        let extra: Vec<_> = listed.difference(on_disk).collect();
        assert!(
            missing.is_empty() && extra.is_empty(),
            "{what}: missing from src/lib.rs {missing:?}; listed with no directory {extra:?}"
        );
    }

    #[test]
    fn every_recipe_dir_is_listed_once() {
        let recipes = ids(RECIPES);
        let uncataloged = ids(UNCATALOGED);
        let both: Vec<_> = recipes.intersection(&uncataloged).collect();
        assert!(both.is_empty(), "in RECIPES and UNCATALOGED: {both:?}");
        let listed = recipes.union(&uncataloged).cloned().collect();
        assert_same(
            "RECIPES ∪ UNCATALOGED",
            &listed,
            &dirs_holding(&root(), "recipe.toml"),
        );
    }

    #[test]
    fn recipes_are_the_registry_catalog() {
        let registry: toml::Value = toml::from_str(REGISTRY_TOML).expect("registry.toml parses");
        let catalog = registry["recipes"]
            .as_array()
            .expect("[[recipes]]")
            .iter()
            .map(|r| r["id"].as_str().expect("recipe id").to_string())
            .collect();
        assert_same("RECIPES vs registry.toml", &ids(RECIPES), &catalog);
    }

    /// Each shipped source is a catalogued recipe's, and is the file its
    /// `[acquire] path` names.
    #[test]
    fn every_source_is_its_recipes_acquire_path() {
        for (id, file, _) in SOURCES {
            let recipe = RECIPES
                .iter()
                .find(|(r, _)| r == id)
                .unwrap_or_else(|| panic!("SOURCES names {id}, which RECIPES does not"));
            let doc: toml::Value = toml::from_str(recipe.1).expect("recipe parses");
            assert_eq!(doc["acquire"]["type"].as_str(), Some("local_file"), "{id}");
            // The source is the acquire path, or a file directly in the
            // folder the acquire path names (a record of several documents,
            // titanic-collision-doc's accounts/).
            let path = doc["acquire"]["path"].as_str().unwrap_or_default();
            let in_folder = file
                .strip_prefix(path)
                .and_then(|r| r.strip_prefix('/'))
                .is_some_and(|r| !r.is_empty() && !r.contains('/'));
            assert!(*file == path || in_folder, "{id}: {file} is not {path}");
        }
    }

    #[test]
    fn every_truth_json_is_listed() {
        assert_same("TRUTH", &ids(TRUTH), &dirs_holding(&root(), "truth.json"));
    }

    #[test]
    fn every_ontology_template_is_listed_sorted() {
        let names: Vec<&str> = TEMPLATES.iter().map(|(n, _)| *n).collect();
        let mut sorted = names.clone();
        sorted.sort_unstable();
        assert_eq!(names, sorted, "TEMPLATES must be sorted by name");
        assert_same(
            "TEMPLATES",
            &ids(TEMPLATES),
            &dirs_holding(&root().join("_templates/ontology-v1"), "recipe.toml"),
        );
    }
}
