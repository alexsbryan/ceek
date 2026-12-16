// SPDX-License-Identifier: AGPL-3.0-or-later
//! An unknown recipe key is refused, naming the key, where it is, and the
//! nearest valid key there (fourth batch, 2026-11-07;
//! quality/evidence-studies/RECIPES.md). Before, a misspelt or unsupported key
//! loaded and did nothing: the second batch's `content_template`, `explode`
//! and `member` tests each ran on a build that ignored them.

use corpus_engine::Recipe;

const BASE: &str = "[corpus]\nid = \"k\"\nname = \"k\"\nlicense = \"CC0-1.0\"\n\n\
    [acquire]\ntype = \"http_api\"\nbase_url = \"http://x\"\n\n\
    [[acquire.requests]]\nurl = \"{base_url}/p\"\n\n\
    [acquire.pagination]\ntype = \"next_url\"\nresponse_path = \"$.next\"\n\n\
    [extract]\ntype = \"json\"\ndocument_path = \"$.results[*]\"\ncontent_field = \"text\"\n\n\
    [chunk]\ntype = \"paragraph\"\nmax_chars = 2048\n\n\
    [[filter]]\ntype = \"field\"\nfield = \"court\"\nequals = \"scotus\"\n";

fn refused(toml: &str) -> String {
    match Recipe::from_toml(toml) {
        Ok(_) => panic!("loaded:\n{toml}"),
        Err(e) => e.to_string(),
    }
}

#[test]
fn the_base_recipe_loads() {
    Recipe::from_toml(BASE).expect("every key is known");
}

#[test]
fn a_misspelt_key_is_refused_naming_it_and_the_nearest_valid_key() {
    let err = refused(&BASE.replace(
        "license = \"CC0-1.0\"\n",
        "license = \"CC0-1.0\"\nstrip_think_block = false\n",
    ));
    assert!(err.contains("`strip_think_block`"), "{err}");
    assert!(err.contains("[corpus]"), "{err}");
    assert!(err.contains("`strip_think_blocks`"), "{err}");
}

/// Inside a tagged section (`[extract] type = ...`) and a nested table.
#[test]
fn an_unknown_key_in_a_tagged_or_nested_table_is_refused() {
    let err = refused(&BASE.replace(
        "content_field = \"text\"\n",
        "content_field = \"text\"\ncontent_templat = \"{text}\"\n",
    ));
    assert!(
        err.contains("`content_templat`") && err.contains("[extract]"),
        "{err}"
    );
    assert!(err.contains("`content_template`"), "{err}");

    let err = refused(&BASE.replace(
        "response_path = ",
        "respone_path = \"$.n\"\nresponse_path = ",
    ));
    assert!(
        err.contains("`respone_path`") && err.contains("[acquire.pagination]"),
        "{err}"
    );
    assert!(err.contains("`response_path`"), "{err}");
}

/// In an array of tables, each element is its own place.
#[test]
fn an_unknown_key_in_an_array_of_tables_is_refused() {
    let err = refused(&BASE.replace(
        "equals = \"scotus\"\n",
        "equals = \"scotus\"\nequal = \"x\"\n",
    ));
    assert!(
        err.contains("`equal`") && err.contains("[[filter]] 1"),
        "{err}"
    );
    assert!(err.contains("`equals`"), "{err}");
    let err = refused(&BASE.replace(
        "url = \"{base_url}/p\"\n",
        "url = \"{base_url}/p\"\nmethd = \"POST\"\n",
    ));
    assert!(
        err.contains("`methd`") && err.contains("[[acquire.requests]] 1"),
        "{err}"
    );
    assert!(err.contains("`method`"), "{err}");
}

/// A key far from every valid one is named with the keys the place takes.
#[test]
fn a_key_near_no_valid_one_lists_the_keys_there() {
    let err = refused(&BASE.replace("max_chars = 2048\n", "max_chars = 2048\nzzzzzzzz = 1\n"));
    assert!(
        err.contains("`zzzzzzzz`") && err.contains("[chunk]"),
        "{err}"
    );
    assert!(err.contains("max_chars"), "{err}");
}

/// A free-form table (headers, parameters) takes any key.
#[test]
fn a_free_form_table_takes_any_key() {
    Recipe::from_toml(&BASE.replace(
        "base_url = \"http://x\"\n",
        "base_url = \"http://x\"\n\n[acquire.headers]\nX-Anything-At-All = \"1\"\n",
    ))
    .expect("headers are the recipe's own");
}
