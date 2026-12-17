// SPDX-License-Identifier: AGPL-3.0-or-later
//! Several kinds of document from one JSON pull (`[[extract.documents]]`,
//! operator Addition, approved 2026-12-17; docs/RECIPES.md).
//!
//! One GraphQL pull of a repository holds issues, each with its comments, and
//! pull requests; a graph over them needs each as a document of its own kind
//! in one record. Each mapping names its `kind`, the JSONPath of its records
//! in a page (`document_path`) and, with `each`, a JSONPath of documents
//! inside each record (an issue's comments): a field of such a document that
//! starts with `^` reads the record it came from (`^.number`). Its text is a
//! field or a template, as [`super::json_api`]'s is.
//!
//! A document's id is `<kind>:<id>`, so two kinds may share a number space
//! (GitHub numbers issues and pull requests together, but a comment's id is
//! its own). Its fields: `kind`, `id` (that id), each `fields` entry (a JSONPath into its
//! object, or `^` into its record: one match is the value, several a list,
//! none no field), and its object's own scalar fields, other than those its
//! text, title, url and id are read from. A nested object or list is not
//! passed through: an issue's comments are documents of their own, not a
//! field of the issue; a recipe names what it needs of them in `fields`.

use std::collections::BTreeMap;
use std::path::Path;

use jsonpath_rust::JsonPath;
use serde_json::{Map, Value};

use super::template::ContentTemplate;
use super::{ExtractedDoc, Extractor, SkipTally};
use crate::error::{Error, Result};

/// One kind of document: where its records are and how each is read.
#[derive(Debug, Clone)]
pub struct KindMapping {
    pub kind: String,
    pub document_path: String,
    pub each: Option<String>,
    pub content_field: Option<String>,
    pub content_template: Option<ContentTemplate>,
    pub title_field: Option<String>,
    pub url_field: Option<String>,
    pub id_field: Option<String>,
    pub fields: BTreeMap<String, String>,
}

/// Every kind's documents from each page of a JSON pull.
pub struct JsonKindsExtractor {
    pub kinds: Vec<KindMapping>,
}

impl Extractor for JsonKindsExtractor {
    fn extract(
        &self,
        source_path: &Path,
    ) -> Result<Box<dyn Iterator<Item = Result<ExtractedDoc>> + Send>> {
        self.extract_counted(source_path, &SkipTally::default())
    }

    fn extract_counted(
        &self,
        source_path: &Path,
        skips: &SkipTally,
    ) -> Result<Box<dyn Iterator<Item = Result<ExtractedDoc>> + Send>> {
        // Every path is checked before the first page, so a bad recipe is
        // named at once, not as zero documents.
        for k in &self.kinds {
            let paths = std::iter::once(("document_path", k.document_path.as_str()))
                .chain(k.each.as_deref().map(|e| ("each", e)))
                .chain(k.fields.values().map(|f| ("fields", f.as_str())));
            for (key, p) in paths {
                jsonpath(p).map_err(|e| {
                    Error::Extraction(format!("extract.documents `{}`: {key} {e}", k.kind))
                })?;
            }
        }
        let files = super::json_api::collect_json_files(source_path)?;
        let kinds = self.kinds.clone();
        let skips = skips.clone();
        Ok(Box::new(files.into_iter().flat_map(
            move |f| match page_docs(&f, &kinds, &skips) {
                Ok(docs) => docs.into_iter().map(Ok).collect::<Vec<_>>(),
                Err(e) => vec![Err(e)],
            },
        )))
    }
}

/// A JSONPath, `^.x` read as `$.x` (on the record a document came from).
fn jsonpath(p: &str) -> std::result::Result<JsonPath<Value>, String> {
    let p = match p.strip_prefix('^') {
        Some(rest) => format!("${rest}"),
        None => p.to_string(),
    };
    if !p.starts_with('$') {
        return Err(format!("`{p}` is not a JSONPath (it starts with $ or ^)"));
    }
    JsonPath::try_from(p.as_str()).map_err(|e| format!("`{p}` is not a valid JSONPath: {e}"))
}

/// Every match of `path` in `v`; none when it matches nothing.
fn matches(path: &str, v: &Value) -> Vec<Value> {
    let Ok(p) = jsonpath(path) else {
        return Vec::new();
    };
    p.find_slice_ptr(v)
        .into_iter()
        .map(|m| match m {
            jsonpath_rust::JsonPtr::Slice(v) => v.clone(),
            jsonpath_rust::JsonPtr::NewValue(v) => v,
        })
        .filter(|v| !v.is_null())
        .collect()
}

/// A named field's value on a document: a plain name is its object's key; a
/// `$` path reads its object, a `^` path the record it came from. One match
/// is the value, several a list, none `None`.
fn value(obj: &Value, parent: Option<&Value>, name: &str) -> Option<Value> {
    let on = match name.chars().next() {
        Some('^') => parent?,
        Some('$') => obj,
        _ => return obj.get(name).filter(|v| !v.is_null()).cloned(),
    };
    let mut hits = matches(name, on);
    match hits.len() {
        0 => None,
        1 => hits.pop(),
        _ => Some(Value::Array(hits)),
    }
}

fn id_string(v: &Value) -> Option<String> {
    match v {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// The documents of one page, every kind in the order the recipe names them.
fn page_docs(path: &Path, kinds: &[KindMapping], skips: &SkipTally) -> Result<Vec<ExtractedDoc>> {
    let bytes = std::fs::read(path)
        .map_err(|e| Error::Extraction(format!("Failed to read {}: {e}", path.display())))?;
    let body: Value = serde_json::from_slice(&bytes)
        .map_err(|e| Error::Extraction(format!("{} is not valid JSON: {e}", path.display())))?;
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("page");
    let mut out = Vec::new();
    for k in kinds {
        let mut pos = 0usize;
        for record in matches(&k.document_path, &body) {
            let items: Vec<(Value, Option<&Value>)> = match &k.each {
                None => vec![(record.clone(), None)],
                Some(each) => matches(each, &record)
                    .into_iter()
                    .map(|i| (i, Some(&record)))
                    .collect(),
            };
            for (obj, parent) in items {
                pos += 1;
                match one_doc(k, &obj, parent, stem, pos) {
                    Ok(d) => out.push(d),
                    Err(reason) => skips.add(reason),
                }
            }
        }
    }
    Ok(out)
}

fn one_doc(
    k: &KindMapping,
    obj: &Value,
    parent: Option<&Value>,
    stem: &str,
    pos: usize,
) -> std::result::Result<ExtractedDoc, String> {
    let Some(map) = obj.as_object() else {
        return Err(format!("a `{}` match is not an object", k.kind));
    };
    let text = match (&k.content_template, &k.content_field) {
        (Some(t), _) => t
            .render(|n| value(obj, parent, n))
            .map_err(|r| format!("{}: {r}", k.kind))?,
        (None, Some(f)) => value(obj, parent, f)
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_default(),
        (None, None) => String::new(),
    };
    let text = text.trim().to_string();
    if text.is_empty() {
        return Err(format!("a `{}` record has no text", k.kind));
    }
    let text_of = |f: &Option<String>| {
        f.as_deref()
            .and_then(|f| value(obj, parent, f))
            .and_then(|v| v.as_str().map(str::to_string))
    };
    let id = k
        .id_field
        .as_deref()
        .and_then(|f| value(obj, parent, f))
        .and_then(|v| id_string(&v))
        .unwrap_or_else(|| format!("{stem}-{pos}"));
    // The object's own scalar fields, then `kind` and the declared fields
    // (a declared field of the same name wins: the recipe named it).
    let read_from: Vec<&str> = [&k.content_field, &k.title_field, &k.url_field, &k.id_field]
        .into_iter()
        .filter_map(|f| f.as_deref())
        .collect();
    let mut meta = Map::new();
    for (key, v) in map {
        let scalar = matches!(v, Value::String(_) | Value::Number(_) | Value::Bool(_));
        if scalar && !read_from.contains(&key.as_str()) {
            meta.insert(key.clone(), v.clone());
        }
    }
    meta.insert("kind".into(), Value::String(k.kind.clone()));
    meta.insert("id".into(), Value::String(format!("{}:{id}", k.kind)));
    for (name, path) in &k.fields {
        if let Some(v) = value(obj, parent, path) {
            meta.insert(name.clone(), v);
        }
    }
    Ok(ExtractedDoc {
        title: text_of(&k.title_field),
        content: text,
        url: text_of(&k.url_field),
        source_id: format!("{}:{id}", k.kind),
        metadata: Some(Value::Object(meta)),
        source_file: None,
        embed_text: None,
        source: super::DocSource::Record,
    })
}

#[cfg(test)]
#[path = "json_kinds_tests.rs"]
mod tests;
