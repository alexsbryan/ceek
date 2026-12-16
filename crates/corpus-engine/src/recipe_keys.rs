// SPDX-License-Identifier: AGPL-3.0-or-later
//! An unknown recipe key is refused at load, naming the key, its place and
//! the nearest valid key there (fourth batch, 2026-11-07;
//! quality/evidence-studies/RECIPES.md). Before, serde dropped a key no type
//! names, so a misspelt or unsupported key loaded and did nothing.
//!
//! The rule needs no second list of keys: the loaded [`Recipe`] is written
//! back as JSON, and each table the author wrote is compared with the one the
//! types kept. A key the author wrote and the types did not keep is unknown.
//! JSON, not TOML, so an optional field left unset is still present (as
//! `null`) and can be offered as the nearest key. A place whose kept value is
//! not a table (a free-form map is kept whole, so it matches) is not
//! compared, so the rule cannot refuse a key the types read.

use serde_json::{Map, Value};

use crate::error::{Error, Result};
use crate::recipe::Recipe;

/// Refuse `toml_str` if it holds a key `recipe` (its load) did not keep.
pub(crate) fn check_unknown_keys(toml_str: &str, recipe: &Recipe) -> Result<()> {
    let written: toml::Value =
        toml::from_str(toml_str).map_err(|e| Error::Recipe(format!("recipe is not TOML: {e}")))?;
    let written = serde_json::to_value(&written)
        .map_err(|e| Error::Recipe(format!("recipe could not be read as a table: {e}")))?;
    let kept = serde_json::to_value(recipe)
        .map_err(|e| Error::Recipe(format!("recipe could not be written back: {e}")))?;
    let mut unknown = Vec::new();
    compare(&written, &kept, &mut Vec::new(), &mut unknown);
    if unknown.is_empty() {
        return Ok(());
    }
    Err(Error::Recipe(format!(
        "{} unknown recipe key{}, which this build would ignore: {}",
        unknown.len(),
        if unknown.len() == 1 { "" } else { "s" },
        unknown.join("; ")
    )))
}

/// One step of a key's place: a table key, or an element of an array of
/// tables (1-based, as an author counts them).
enum Step {
    Key(String),
    Element(String, usize),
}

fn place(path: &[Step]) -> String {
    if path.is_empty() {
        return "the top level".into();
    }
    // The innermost array element names its table, `[[filter]] 2`; the
    // keys around it are dotted, as the author writes the header.
    let mut keys: Vec<&str> = Vec::new();
    let mut element = None;
    for step in path {
        match step {
            Step::Key(k) => keys.push(k),
            Step::Element(k, i) => {
                keys.push(k);
                element = Some((keys.join("."), *i));
            }
        }
    }
    match element {
        Some((array, i)) if keys.join(".") == array => format!("[[{array}]] {i}"),
        Some((array, i)) => format!("[{}] of [[{array}]] {i}", keys.join(".")),
        None => format!("[{}]", keys.join(".")),
    }
}

fn compare(written: &Value, kept: &Value, path: &mut Vec<Step>, unknown: &mut Vec<String>) {
    let (Value::Object(w), Value::Object(k)) = (written, kept) else {
        return;
    };
    for (key, value) in w {
        match k.get(key) {
            None => unknown.push(describe(key, k, path)),
            Some(kept_value) => match (value, kept_value) {
                (Value::Object(_), Value::Object(_)) => {
                    path.push(Step::Key(key.clone()));
                    compare(value, kept_value, path, unknown);
                    path.pop();
                }
                (Value::Array(ws), Value::Array(ks)) => {
                    for (i, (we, ke)) in ws.iter().zip(ks).enumerate() {
                        if we.is_object() {
                            path.push(Step::Element(key.clone(), i + 1));
                            compare(we, ke, path, unknown);
                            path.pop();
                        }
                    }
                }
                _ => {}
            },
        }
    }
}

/// Keys the recipe types leave out when written back unset
/// (`skip_serializing_if`), by the table that takes them (its last key; `""`
/// the top level), so a near miss of one is still offered. The test
/// `every_key_left_out_when_unset_is_valid_where_it_is_listed` loads each.
const LEFT_OUT_WHEN_UNSET: &[(&str, &str)] = &[
    ("", "document"),
    ("corpus", "custody"),
    ("corpus", "mutable_merge"),
    ("update", "ingest_driver"),
    ("filter", "field"),
    ("filter", "equals"),
    ("filter", "one_of"),
    ("filter", "list_file"),
    ("filter", "min_chars"),
];

fn table_name(path: &[Step]) -> &str {
    match path.last() {
        None => "",
        Some(Step::Key(k)) | Some(Step::Element(k, _)) => k,
    }
}

fn describe(key: &str, valid: &Map<String, Value>, path: &[Step]) -> String {
    let at = place(path);
    let table = table_name(path);
    let mut known: Vec<&str> = valid.keys().map(String::as_str).collect();
    for (t, k) in LEFT_OUT_WHEN_UNSET {
        if *t == table && !known.contains(k) {
            known.push(k);
        }
    }
    known.sort_unstable();
    match nearest(key, known.iter().copied()) {
        Some(near) => format!("`{key}` in {at} (the nearest valid key there is `{near}`)"),
        None => format!(
            "`{key}` in {at} (no valid key there is near it; it takes {})",
            known.join(", ")
        ),
    }
}

/// The valid key closest to `key` by edit distance, if it is close: within a
/// third of the longer name, and at least 1 (a case or one-letter slip).
fn nearest<'a>(key: &str, valid: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    valid
        .map(|v| (edit_distance(key, v), v))
        .filter(|(d, v)| *d <= (key.chars().count().max(v.chars().count()) / 3).max(1))
        .min_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(b.1)))
        .map(|(_, v)| v)
}

/// Levenshtein distance over chars.
fn edit_distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let here = row[j + 1];
            row[j + 1] = if ca == *cb {
                prev
            } else {
                1 + prev.min(here).min(row[j])
            };
            prev = here;
        }
    }
    row[b.len()]
}

#[cfg(test)]
mod tests {
    use super::{edit_distance, nearest, LEFT_OUT_WHEN_UNSET};

    /// Each key the list offers is one the table takes: a recipe setting it
    /// there loads.
    #[test]
    fn every_key_left_out_when_unset_is_valid_where_it_is_listed() {
        let base = "[corpus]\nid = \"k\"\nname = \"k\"\nlicense = \"CC0-1.0\"\n";
        let rest = "\n[acquire]\ntype = \"local_file\"\npath = \"/x\"\n\n\
                    [extract]\ntype = \"plaintext\"\n\n[chunk]\ntype = \"passthrough\"\n";
        for (table, key) in LEFT_OUT_WHEN_UNSET {
            let toml = match (*table, *key) {
                ("", "document") => format!("{base}{rest}\n[[document]]\nsource = \"a.txt\"\n"),
                ("corpus", "custody") => format!("{base}custody = \"public-web\"\n{rest}"),
                ("corpus", "mutable_merge") => {
                    format!("{base}mutable_merge = \"source_doc_id_newest_mtime\"\n{rest}")
                }
                ("update", "ingest_driver") => {
                    format!("{base}{rest}\n[update]\nmanifest_url = \"http://x/m\"\ningest_driver = \"watcher\"\n")
                }
                ("filter", k) => {
                    let v = match k {
                        "one_of" => "[\"a\"]",
                        "min_chars" => "1",
                        _ => "\"a\"",
                    };
                    let field = if k == "field" { "" } else { "field = \"f\"\n" };
                    let test = if k == "field" { "equals = \"a\"\n" } else { "" };
                    format!("{base}{rest}\n[[filter]]\ntype = \"field\"\n{field}{test}{k} = {v}\n")
                }
                other => panic!("no recipe for {other:?}"),
            };
            if let Err(e) = crate::recipe::Recipe::from_toml(&toml) {
                panic!("{table}.{key} does not load: {e}\n{toml}");
            }
        }
    }

    #[test]
    fn the_nearest_key_is_close_or_none() {
        assert_eq!(edit_distance("respone_path", "response_path"), 1);
        assert_eq!(
            nearest(
                "strip_think_block",
                ["strip_think_blocks", "license"].into_iter()
            ),
            Some("strip_think_blocks")
        );
        assert_eq!(nearest("zzzzzzzz", ["max_chars", "type"].into_iter()), None);
    }
}
