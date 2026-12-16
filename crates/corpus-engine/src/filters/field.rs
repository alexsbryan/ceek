// SPDX-License-Identifier: AGPL-3.0-or-later
//! `[[filter]] type = "field"` (operator Addition, 2026-11-07): keep a
//! document by one of its metadata fields, or by its text's length. The
//! cases that asked for it (quality/evidence-studies/RECIPES.md gap 5): keep
//! the Supreme Court's rows of a many-court dump (`court_id` equals
//! `scotus`), keep only the cases in a case list (a citation in the Supreme
//! Court Database's `usCite` list), drop short orders (a minimum length),
//! keep merged changes or issues that are not pull requests.

use std::collections::HashSet;
use std::io::{BufRead, BufReader};
use std::path::Path;

use crate::error::{Error, Result};
use crate::extractors::ExtractedDoc;
use crate::filters::{DocumentFilter, FieldFilterConfig};

pub struct FieldFilter {
    field: Option<String>,
    equals: Option<String>,
    one_of: Option<HashSet<String>>,
    listed: Option<HashSet<String>>,
    min_chars: Option<usize>,
    description: String,
}

impl FieldFilter {
    /// Build from its config; `list` is the already-resolved list file and
    /// its label. Refuses an entry that names no test: it would keep every
    /// document while reading as a scope.
    pub fn new(cfg: &FieldFilterConfig, list: Option<(&Path, String)>) -> Result<Self> {
        if cfg.equals.is_none()
            && cfg.one_of.is_none()
            && cfg.list_file.is_none()
            && cfg.min_chars.is_none()
        {
            return Err(Error::Recipe(format!(
                "[[filter]] type = \"field\"{} names no test: give it `equals`, `one_of`, \
                 `list_file` or `min_chars`",
                cfg.field
                    .as_deref()
                    .map(|f| format!(" on `{f}`"))
                    .unwrap_or_default()
            )));
        }
        let listed = match list {
            Some((path, _)) => Some(read_list(path)?),
            None => None,
        };
        let subject = match &cfg.field {
            Some(f) => format!("field `{f}`"),
            None => "the text".to_string(),
        };
        let mut tests = Vec::new();
        if let Some(v) = &cfg.equals {
            tests.push(format!("equals `{v}`"));
        }
        if let Some(v) = &cfg.one_of {
            tests.push(format!("is one of {} values", v.len()));
        }
        if let (Some(set), Some((_, label))) = (&listed, list) {
            tests.push(format!("is in `{label}` ({} values)", set.len()));
        }
        if let Some(n) = cfg.min_chars {
            tests.push(format!("has at least {n} characters"));
        }
        Ok(Self {
            field: cfg.field.clone(),
            equals: cfg.equals.clone(),
            one_of: cfg
                .one_of
                .as_ref()
                .map(|v| v.iter().map(|s| s.trim().to_string()).collect()),
            listed,
            min_chars: cfg.min_chars,
            description: format!("{subject} {}", tests.join(" and ")),
        })
    }

    /// The values the tests read: the text, or the field's value, or each
    /// element of a list value. A missing or null field has none.
    fn values(&self, doc: &ExtractedDoc) -> Vec<String> {
        let Some(field) = &self.field else {
            return vec![doc.content.clone()];
        };
        let value = doc.metadata.as_ref().and_then(|m| m.get(field));
        match value {
            Some(v) => flatten(v),
            None => match field.as_str() {
                "title" => doc.title.clone().into_iter().collect(),
                "url" => doc.url.clone().into_iter().collect(),
                _ => Vec::new(),
            },
        }
    }
}

fn flatten(v: &serde_json::Value) -> Vec<String> {
    match v {
        serde_json::Value::Null => Vec::new(),
        serde_json::Value::String(s) => vec![s.trim().to_string()],
        serde_json::Value::Array(items) => items.iter().flat_map(flatten).collect(),
        other => vec![other.to_string()],
    }
}

fn read_list(path: &Path) -> Result<HashSet<String>> {
    let file = std::fs::File::open(path).map_err(|e| {
        Error::Recipe(format!(
            "[[filter]] type = \"field\": list_file {} does not open: {e}",
            path.display()
        ))
    })?;
    let mut out = HashSet::new();
    for line in BufReader::new(file).lines() {
        let line = line.map_err(Error::Io)?;
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        out.insert(t.to_string());
    }
    if out.is_empty() {
        return Err(Error::Recipe(format!(
            "[[filter]] type = \"field\": list_file {} holds no values; it would drop everything",
            path.display()
        )));
    }
    Ok(out)
}

impl DocumentFilter for FieldFilter {
    fn accept(&self, doc: &ExtractedDoc) -> bool {
        let values = self.values(doc);
        if values.is_empty() {
            return false;
        }
        let any = |test: &dyn Fn(&str) -> bool| values.iter().any(|v| test(v));
        if let Some(e) = &self.equals {
            if !any(&|v| v == e.trim()) {
                return false;
            }
        }
        if let Some(set) = &self.one_of {
            if !any(&|v| set.contains(v)) {
                return false;
            }
        }
        if let Some(set) = &self.listed {
            if !any(&|v| set.contains(v)) {
                return false;
            }
        }
        if let Some(n) = self.min_chars {
            if !any(&|v| v.chars().count() >= n) {
                return false;
            }
        }
        true
    }

    fn description(&self) -> String {
        self.description.clone()
    }
}
