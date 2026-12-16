// SPDX-License-Identifier: AGPL-3.0-or-later
//! `[[acquire.link]]`: the fields of a related resource copied onto each
//! record of a page (operator Addition, 2026-11-07, third batch;
//! docs/OPEN_LAYERS.md §10.1). A CourtListener opinion names its cluster by
//! `cluster_id`; the cluster holds the case name, date filed and citations,
//! and names its docket, which holds the docket number. Without this an
//! opinion's title was a URL path.
//!
//! One request per page asks for the page's ids together (`{ids}`,
//! comma-joined), each id at most once: a related resource is kept under
//! `linked/` and read from there by every later page and run, so a cluster
//! shared by five opinions is fetched once. A record without the field
//! (an opinion with no author) is counted and left as it is; an id asked for
//! and not answered is not a complete page and stops the pull (AGENTS.md
//! rule 8).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::error::{Error, Result};
use crate::recipe::LinkConfig;

/// A record's id for `field`, as the request spells it: a string as itself,
/// a number in its JSON spelling. `None` when absent, null or empty.
pub(super) fn record_id(record: &Value, field: &str) -> Option<String> {
    match record.get(field)? {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// Where a related resource is kept: one file per (link request, id), so two
/// links never share an entry and an edit of `keep` re-reads, not re-fetches.
pub(super) fn cache_path(linked_dir: &Path, link: &LinkConfig, id: &str) -> PathBuf {
    let mut h = Sha256::new();
    h.update(link.url.as_bytes());
    h.update([0]);
    h.update(id.as_bytes());
    let hex: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    linked_dir.join(format!("{hex}.json"))
}

/// The records `link.records` selects on `page`, as JSON pointers, so they
/// can be changed in place.
pub(super) fn record_pointers(page: &Value, link: &LinkConfig) -> Result<Vec<String>> {
    use jsonpath_rust::JsonPath;
    let path = JsonPath::try_from(link.records.as_str()).map_err(|e| {
        Error::Recipe(format!(
            "invalid link.records JSONPath `{}`: {e}",
            link.records
        ))
    })?;
    Ok(path
        .find_as_path(page)
        .iter()
        .map(|p| normalized_to_pointer(p))
        .collect())
}

/// jsonpath-rust's `$.['results'][3]` → `/results/3`.
fn normalized_to_pointer(path: &str) -> String {
    let mut out = String::new();
    let mut rest = path.strip_prefix('$').unwrap_or(path);
    while let Some(r) = rest.trim_start_matches('.').strip_prefix('[') {
        let end = if let Some(q) = r.strip_prefix('\'') {
            let close = q.find("']").unwrap_or(q.len());
            out.push('/');
            out.push_str(&q[..close].replace('~', "~0").replace('/', "~1"));
            close + 3
        } else {
            let close = r.find(']').unwrap_or(r.len());
            out.push('/');
            out.push_str(&r[..close]);
            close + 1
        };
        rest = &r[end.min(r.len())..];
    }
    out
}

/// The related resources in one link response, by their `key`.
pub(super) fn answered(body: &Value, link: &LinkConfig) -> Result<BTreeMap<String, Value>> {
    use jsonpath_rust::JsonPath;
    let path = JsonPath::try_from(link.results.as_str()).map_err(|e| {
        Error::Recipe(format!(
            "invalid link.results JSONPath `{}`: {e}",
            link.results
        ))
    })?;
    let mut out = BTreeMap::new();
    if let Value::Array(hits) = path.find(body) {
        for hit in hits {
            if let Some(id) = record_id(&hit, &link.key) {
                out.insert(id, hit);
            }
        }
    }
    Ok(out)
}

/// Copy `keep` from `related` onto `record`, each as `<prefix><name>`; a
/// field the related resource lacks is copied as null, so a template or
/// filter that names it sees it missing rather than stale.
pub(super) fn copy_fields(record: &mut Value, related: &Value, link: &LinkConfig) {
    if let Value::Object(map) = record {
        for name in &link.keep {
            let v = related.get(name).cloned().unwrap_or(Value::Null);
            map.insert(format!("{}{name}", link.prefix), v);
        }
    }
}

/// What a page's links did, for the log and the refusal.
#[derive(Debug, Default)]
pub(super) struct LinkTally {
    /// Records with no id in the field, so nothing to link.
    pub without_field: usize,
    /// Related resources read from `linked/`.
    pub cached: usize,
    /// Related resources fetched.
    pub fetched: usize,
}

/// The ids on a page that are not yet kept, in order, each once.
pub(super) fn uncached(
    ids: &[Option<String>],
    linked_dir: &Path,
    link: &LinkConfig,
) -> Vec<String> {
    let mut seen = BTreeSet::new();
    ids.iter()
        .flatten()
        .filter(|id| seen.insert((*id).clone()))
        .filter(|id| !cache_path(linked_dir, link, id).exists())
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_normalized_path_becomes_a_pointer() {
        assert_eq!(normalized_to_pointer("$.['results'][3]"), "/results/3");
        assert_eq!(normalized_to_pointer("$[0]"), "/0");
        assert_eq!(
            normalized_to_pointer("$.['data'].['a/b'][1]"),
            "/data/a~1b/1"
        );
    }

    #[test]
    fn an_id_is_a_string_or_a_number() {
        let r = serde_json::json!({"a": 7, "b": "x", "c": null, "d": ""});
        assert_eq!(record_id(&r, "a").as_deref(), Some("7"));
        assert_eq!(record_id(&r, "b").as_deref(), Some("x"));
        assert_eq!(record_id(&r, "c"), None);
        assert_eq!(record_id(&r, "d"), None);
        assert_eq!(record_id(&r, "e"), None);
    }
}
