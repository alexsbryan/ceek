//! Metadata grouping over every selected match.
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;
use corpus_protocol::{Document, Refusal};
use serde::{Deserialize, Serialize};

use crate::select::{known_key, matches, validate};

/// Grouped metadata counts with totals that cover every matched document.
///
/// `matched` counts all documents matching the filters before group paging.
/// `missing` counts matched documents that lack the `by` key; a present empty
/// value is its own group. `total_groups` counts every distinct present key.
/// `counts` holds the requested page of `(key, count)` pairs ordered by key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Groups {
    pub matched: usize,
    pub missing: usize,
    pub total_groups: usize,
    pub counts: Vec<(String, usize)>,
}

/// Count metadata values across every matched document and page the groups.
///
/// Validation and matching are the same as [`crate::select`]. `by` must name a
/// metadata key carried by at least one document. `offset` skips groups in key
/// order and `limit` caps the returned page; neither changes the totals.
pub fn groups(
    docs: &[Document],
    fields: &BTreeMap<String, String>,
    contains: Option<&str>,
    by: &str,
    offset: usize,
    limit: usize,
) -> Result<Groups, Refusal> {
    validate(docs, fields, contains, limit)?;
    known_key(docs, by)?;
    let mut matched = 0;
    let mut missing = 0;
    let mut all: BTreeMap<&str, usize> = BTreeMap::new();
    for doc in docs {
        if !matches(doc, fields, contains) {
            continue;
        }
        matched += 1;
        match doc.metadata.get(by) {
            Some(value) => *all.entry(value.as_str()).or_default() += 1,
            None => missing += 1,
        }
    }
    let total_groups = all.len();
    let counts = all
        .into_iter()
        .skip(offset)
        .take(limit)
        .map(|(key, count)| (String::from(key), count))
        .collect();
    Ok(Groups {
        matched,
        missing,
        total_groups,
        counts,
    })
}
