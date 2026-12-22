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
    validate(docs, fields, contains, limit)?;
    let mut ids = Vec::new();
    for doc in docs {
        if !matches(doc, fields, contains) {
            continue;
        }
        ids.push(doc.id.clone());
    }
    let total = ids.len();
    ids.sort();
    ids.truncate(limit);
    Ok(Selection { total, ids })
}

/// Shared validation for selection and grouping.
pub(crate) fn validate(
    docs: &[Document],
    fields: &BTreeMap<String, String>,
    contains: Option<&str>,
    limit: usize,
) -> Result<(), Refusal> {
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
        known_key(docs, key)?;
    }
    if contains == Some("") {
        return Err(Refusal::Invalid("text literal must not be empty".into()));
    }
    if limit == 0 {
        return Err(Refusal::Invalid("limit must be greater than zero".into()));
    }
    Ok(())
}

/// A metadata key is known only when at least one document carries it.
pub(crate) fn known_key(docs: &[Document], key: &str) -> Result<(), Refusal> {
    if docs.iter().any(|doc| doc.metadata.contains_key(key)) {
        Ok(())
    } else {
        Err(Refusal::Unknown(String::from(key)))
    }
}

/// Shared exact metadata conjunction and optional case-sensitive literal match.
pub(crate) fn matches(
    doc: &Document,
    fields: &BTreeMap<String, String>,
    contains: Option<&str>,
) -> bool {
    fields
        .iter()
        .all(|(key, value)| doc.metadata.get(key) == Some(value))
        && contains.is_none_or(|literal| doc.text.contains(literal))
}
