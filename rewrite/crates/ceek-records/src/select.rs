//! Candidate document selection over declared metadata and literal text.
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use corpus_protocol::{Document, Refusal};
use serde::{Deserialize, Serialize};

/// Candidate document IDs with the full count before any limit.
///
/// `total` counts every matching document before `limit` is applied, so a
/// limited view cannot be read as proof that no other candidate exists.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub total: usize,
    pub ids: Vec<String>,
}

/// Select candidate documents matching exact metadata and a literal substring.
///
/// Every `fields` entry must equal the document's metadata value, and
/// `contains`, when given, is a non-empty case-sensitive literal in `text`.
/// Matching IDs are ordered by ID and limited to `limit`; `total` still counts
/// all matches. Duplicate document IDs, keys no document carries, empty
/// literals and a zero limit are refused rather than treated as an empty
/// result.
pub fn select(
    docs: &[Document],
    fields: &BTreeMap<String, String>,
    contains: Option<&str>,
    limit: usize,
) -> Result<Selection, Refusal> {
    let mut seen = BTreeSet::new();
    for doc in docs {
        if !seen.insert(doc.id.as_str()) {
            return Err(Refusal::Invalid(format!(
                "duplicate document id: {}",
                doc.id
            )));
        }
    }
    for key in fields.keys() {
        if !docs.iter().any(|doc| doc.metadata.contains_key(key)) {
            return Err(Refusal::Unknown(key.clone()));
        }
    }
    if contains == Some("") {
        return Err(Refusal::Invalid("text literal must not be empty".into()));
    }
    if limit == 0 {
        return Err(Refusal::Invalid("limit must be greater than zero".into()));
    }
    let mut ids = Vec::new();
    for doc in docs {
        if !fields
            .iter()
            .all(|(key, value)| doc.metadata.get(key) == Some(value))
        {
            continue;
        }
        if contains.is_some_and(|literal| !doc.text.contains(literal)) {
            continue;
        }
        ids.push(doc.id.clone());
    }
    let total = ids.len();
    ids.sort();
    ids.truncate(limit);
    Ok(Selection { total, ids })
}
