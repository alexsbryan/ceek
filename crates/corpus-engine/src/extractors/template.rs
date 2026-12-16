// SPDX-License-Identifier: AGPL-3.0-or-later
//! `content_template` on the jsonl, csv and parquet extractors (operator
//! Addition, 2026-11-07, second batch; docs/OPEN_LAYERS.md §10.1). A
//! document's text rendered from its record's fields, where one field had
//! been the text: an SEC fact as a sentence naming its company, tag, value,
//! unit and period, a FiNER sentence from its tokens, an opinion headed by
//! its author and kind.
//!
//! `{name}` is a field; `{{` and `}}` are literal braces. A string renders as
//! itself, a number or boolean in its JSON spelling, and a list of those
//! joined by one space. A field the template names that is missing or null
//! is not rendered empty: the record is skipped and counted under a reason
//! naming the field (AGENTS.md rule 8), as is a field holding a struct.

use std::borrow::Cow;

use crate::error::{Error, Result};

#[derive(Debug, Clone)]
enum Part {
    Text(String),
    Field(usize),
}

/// A parsed `content_template`.
#[derive(Debug, Clone)]
pub struct ContentTemplate {
    parts: Vec<Part>,
    fields: Vec<String>,
}

impl ContentTemplate {
    /// Parse `source`; an unclosed or empty `{}`, a stray `}`, or a template
    /// that names no field is refused, naming the key.
    pub fn parse(source: &str) -> Result<Self> {
        let bad = |why: &str| {
            Error::Recipe(format!(
                "content_template {source:?}: {why} (write a field as {{name}}, a brace as {{{{ or }}}})"
            ))
        };
        let mut parts = Vec::new();
        let mut fields: Vec<String> = Vec::new();
        let mut text = String::new();
        let mut chars = source.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '{' if chars.peek() == Some(&'{') => {
                    chars.next();
                    text.push('{');
                }
                '}' if chars.peek() == Some(&'}') => {
                    chars.next();
                    text.push('}');
                }
                '{' => {
                    let mut name = String::new();
                    loop {
                        match chars.next() {
                            Some('}') => break,
                            Some('{') | None => return Err(bad("a `{` is not closed")),
                            Some(c) => name.push(c),
                        }
                    }
                    let name = name.trim().to_string();
                    if name.is_empty() {
                        return Err(bad("`{}` names no field"));
                    }
                    if !text.is_empty() {
                        parts.push(Part::Text(std::mem::take(&mut text)));
                    }
                    let index = match fields.iter().position(|f| *f == name) {
                        Some(i) => i,
                        None => {
                            fields.push(name);
                            fields.len() - 1
                        }
                    };
                    parts.push(Part::Field(index));
                }
                '}' => return Err(bad("a `}` closes nothing")),
                c => text.push(c),
            }
        }
        if !text.is_empty() {
            parts.push(Part::Text(text));
        }
        if fields.is_empty() {
            return Err(bad(
                "it names no field, so every document would be the same text",
            ));
        }
        Ok(Self { parts, fields })
    }

    /// The fields the template names, each once, in order of first use.
    pub fn fields(&self) -> &[String] {
        &self.fields
    }

    /// The text for one record, `lookup` giving a field's value (`None` when
    /// the record lacks it). `Err` is the skip reason.
    pub fn render(
        &self,
        lookup: impl Fn(&str) -> Option<serde_json::Value>,
    ) -> std::result::Result<String, Cow<'static, str>> {
        let mut values = Vec::with_capacity(self.fields.len());
        for name in &self.fields {
            let value = match lookup(name) {
                None | Some(serde_json::Value::Null) => {
                    return Err(
                        format!("content template field `{name}` is missing or null").into(),
                    )
                }
                Some(v) => v,
            };
            values.push(spell(&value).ok_or_else(|| {
                Cow::Owned(format!(
                    "content template field `{name}` is not text, a number or a list of them"
                ))
            })?);
        }
        let mut out = String::new();
        for part in &self.parts {
            match part {
                Part::Text(t) => out.push_str(t),
                Part::Field(i) => out.push_str(&values[*i]),
            }
        }
        if out.trim().is_empty() {
            return Err("content template rendered empty text".into());
        }
        Ok(out)
    }
}

/// An extractor's text source as a recipe states it: the field or column
/// (`key`) or a `content_template`, not both. `required` when the extractor
/// has no fallback field, as csv and parquet have none; jsonl falls back to
/// `content`, then `text`.
pub(crate) fn text_source(
    kind: &str,
    key: &str,
    column: Option<&str>,
    template: Option<&str>,
    required: bool,
) -> Result<(Option<String>, Option<ContentTemplate>)> {
    match (column, template) {
        (Some(_), Some(_)) => Err(Error::Recipe(format!(
            "`[extract] type = \"{kind}\"` sets {key} and content_template: set one, not both"
        ))),
        (None, None) if required => Err(Error::Recipe(format!(
            "`[extract] type = \"{kind}\"` needs {key} or content_template"
        ))),
        (column, None) => Ok((column.map(str::to_string), None)),
        (None, Some(t)) => Ok((None, Some(ContentTemplate::parse(t)?))),
    }
}

/// A value as the template writes it; `None` for a struct or a nested list.
fn spell(value: &serde_json::Value) -> Option<String> {
    use serde_json::Value;
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        Value::Array(items) => {
            let mut words = Vec::with_capacity(items.len());
            for item in items {
                match item {
                    Value::Null => {}
                    Value::Array(_) | Value::Object(_) => return None,
                    scalar => words.push(spell(scalar)?),
                }
            }
            Some(words.join(" "))
        }
        Value::Null | Value::Object(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn render(t: &str, record: serde_json::Value) -> std::result::Result<String, String> {
        ContentTemplate::parse(t)
            .unwrap()
            .render(|f| record.get(f).cloned())
            .map_err(|e| e.into_owned())
    }

    #[test]
    fn fields_render_and_lists_join_by_one_space() {
        assert_eq!(
            render(
                "{a} = {n} ({ok}) {{x}}: {words}",
                json!({"a": "Revenue", "n": 1.5, "ok": true, "words": ["one", "two", 3]})
            ),
            Ok("Revenue = 1.5 (true) {x}: one two 3".to_string())
        );
    }

    #[test]
    fn a_missing_or_null_field_is_a_skip_naming_it() {
        let missing = render("{a} {b}", json!({"a": "x"})).unwrap_err();
        assert!(missing.contains("`b`"), "{missing}");
        let null = render("{a} {b}", json!({"a": "x", "b": null})).unwrap_err();
        assert!(null.contains("missing or null"), "{null}");
        let nested = render("{a}", json!({"a": {"k": 1}})).unwrap_err();
        assert!(nested.contains("not text"), "{nested}");
    }

    #[test]
    fn a_malformed_template_is_refused() {
        for t in ["{a", "a}", "{}", "no fields", "{a{b}}"] {
            assert!(ContentTemplate::parse(t).is_err(), "{t}");
        }
    }
}
