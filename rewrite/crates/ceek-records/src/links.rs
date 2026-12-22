//! Exact metadata equijoin over two pinned document slices.
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use corpus_protocol::{CorpusRef, Document, Refusal};
use serde::{Deserialize, Serialize};

use crate::select::known_key;

/// One deduplicated join edge between a left and a right document ID.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub left: String,
    pub right: String,
}

/// Exact metadata equijoin result with both source pins and totals before paging.
///
/// `left_missing` and `right_missing` count documents on each side that lack
/// the join field; an absent key is not a value. `left_unmatched` and
/// `right_unmatched` count documents that carry the field but have no partner
/// with the same value, including a blank value with no blank partner.
/// `total` counts every distinct edge before `offset` and `limit`; `edges`
/// holds the requested page ordered by `(left, right)`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Links {
    pub left: CorpusRef,
    pub right: CorpusRef,
    pub left_missing: usize,
    pub right_missing: usize,
    pub left_unmatched: usize,
    pub right_unmatched: usize,
    pub total: usize,
    pub edges: Vec<Link>,
}

/// Join two pinned document slices on exact metadata values.
///
/// `left_field` and `right_field` name metadata keys carried by at least one
/// document on their side. A present blank value is its own exact key and
/// joins only another blank value; an absent key is counted as missing and
/// never joined. Duplicate document IDs within either slice, unknown fields
/// and a zero `limit` are refused. The returned pins are the caller's pins.
#[allow(clippy::too_many_arguments)]
pub fn links(
    left_pin: &CorpusRef,
    left: &[Document],
    right_pin: &CorpusRef,
    right: &[Document],
    left_field: &str,
    right_field: &str,
    offset: usize,
    limit: usize,
) -> Result<Links, Refusal> {
    check_ids(left, "left")?;
    check_ids(right, "right")?;
    known_key(left, left_field)?;
    known_key(right, right_field)?;
    if limit == 0 {
        return Err(Refusal::Invalid("limit must be greater than zero".into()));
    }

    let mut right_by_value: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut right_values: BTreeSet<&str> = BTreeSet::new();
    let mut right_missing = 0;
    let mut right_unmatched = 0;
    let mut left_values: BTreeSet<&str> = BTreeSet::new();
    let mut left_missing = 0;
    let mut left_unmatched = 0;

    for doc in left {
        match doc.metadata.get(left_field) {
            Some(value) => {
                left_values.insert(value.as_str());
            }
            None => left_missing += 1,
        }
    }
    for doc in right {
        match doc.metadata.get(right_field) {
            Some(value) => {
                right_values.insert(value.as_str());
                right_by_value
                    .entry(value.as_str())
                    .or_default()
                    .push(doc.id.as_str());
            }
            None => right_missing += 1,
        }
    }
    for doc in left {
        if let Some(value) = doc.metadata.get(left_field)
            && !right_values.contains(value.as_str())
        {
            left_unmatched += 1;
        }
    }
    for doc in right {
        if let Some(value) = doc.metadata.get(right_field)
            && !left_values.contains(value.as_str())
        {
            right_unmatched += 1;
        }
    }

    let mut edges: BTreeSet<(String, String)> = BTreeSet::new();
    for left_doc in left {
        let Some(value) = left_doc.metadata.get(left_field) else {
            continue;
        };
        if let Some(matches) = right_by_value.get(value.as_str()) {
            for right_id in matches {
                edges.insert((left_doc.id.clone(), String::from(*right_id)));
            }
        }
    }

    let total = edges.len();
    let page = edges
        .into_iter()
        .skip(offset)
        .take(limit)
        .map(|(left, right)| Link { left, right })
        .collect();
    Ok(Links {
        left: left_pin.clone(),
        right: right_pin.clone(),
        left_missing,
        right_missing,
        left_unmatched,
        right_unmatched,
        total,
        edges: page,
    })
}

fn check_ids(docs: &[Document], side: &str) -> Result<(), Refusal> {
    let mut seen = BTreeSet::new();
    for doc in docs {
        if !seen.insert(doc.id.as_str()) {
            return Err(Refusal::Invalid(format!(
                "duplicate {side} document id: {}",
                doc.id
            )));
        }
    }
    Ok(())
}
