// SPDX-License-Identifier: AGPL-3.0-or-later
//! `[[extract.join]]` on the jsonl extractor (operator Addition, 2026-11-07,
//! third batch; docs/OPEN_LAYERS.md §10.1). A ConvoKit utterance names its
//! speaker and its case by id; the speaker's name is in `speakers.json`, the
//! case's title and term in `cases.jsonl`, and the argument's date in that
//! case's `transcripts`. A join reads one such file once and gives each
//! record the fields it names, before the text, title and metadata are made.
//!
//! The file is read from beside the records: the folder of the file read, or
//! another member of the same zip, unpacked beside it, or a file downloaded
//! beside the zip (`zip_member::place_sidecar`). JSON Lines is one row a
//! line, keyed by `key` (default `id`); a `.json` file is an object keyed by
//! its own keys (ConvoKit's `speakers.json`). With `explode`, each element of
//! that list field of a row is a row of its own, keyed by the element's
//! `key`, the row's fields beside it (a case's transcripts, each keyed by the
//! conversation id). A field is named by a dotted path (`meta.case_id`),
//! an element's before its row's. A key is matched as text, so the number
//! 13127 meets the string "13127".
//!
//! A record whose key is missing or finds no row keeps no joined field and
//! is counted, never dropped or filled; a record's own field of a joined
//! name stands. The counts are printed when the records are read.

use std::collections::HashMap;
use std::io::BufRead;
use std::path::Path;

use serde_json::Value;

use crate::error::{Error, Result};
pub use crate::recipe::JoinConfig;

/// A join's rows, keyed, read once.
#[derive(Debug)]
pub struct JoinTable {
    config: JoinConfig,
    rows: HashMap<String, (std::sync::Arc<Value>, Option<Value>)>,
    /// Records whose key was missing or found no row.
    pub(crate) misses: u64,
    /// Records read.
    pub(crate) seen: u64,
}

/// `value`'s field at the dotted `path`.
pub(crate) fn dotted<'v>(value: &'v Value, path: &str) -> Option<&'v Value> {
    path.split('.').try_fold(value, |v, part| v.get(part))
}

/// A key as text: a string as itself, an integer in its digits.
fn spelled(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) if n.is_i64() || n.is_u64() => Some(n.to_string()),
        Value::Number(n) => n
            .as_f64()
            .filter(|f| f.fract() == 0.0)
            .map(|f| format!("{f:.0}")),
        _ => None,
    }
}

impl JoinTable {
    /// Read `config.file` from `dir`. A file that is missing or does not
    /// parse, or a `key` the rows never hold, is refused by name.
    pub fn load(config: &JoinConfig, dir: &Path) -> Result<Self> {
        let path = dir.join(&config.file);
        let bad = |why: String| {
            Error::Extraction(format!(
                "[[extract.join]] file = \"{}\": {why}",
                config.file
            ))
        };
        if config.fields.is_empty() {
            return Err(bad("it names no fields to give".into()));
        }
        let object_file = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("json"));
        if object_file && config.key.is_some() && config.explode.is_none() {
            return Err(bad(
                "a .json file is keyed by its own keys; `key` names a field of a .jsonl row \
                 or of an exploded element"
                    .into(),
            ));
        }
        let file = std::fs::File::open(&path).map_err(|e| {
            bad(format!(
                "not found beside the records ({}): {e}",
                path.display()
            ))
        })?;
        let mut keyed: Vec<(Option<String>, Value)> = Vec::new();
        if object_file {
            let whole: Value = serde_json::from_reader(std::io::BufReader::new(file))
                .map_err(|e| bad(format!("does not parse as JSON: {e}")))?;
            let Value::Object(map) = whole else {
                return Err(bad("is not a JSON object keyed by row key".into()));
            };
            keyed.extend(map.into_iter().map(|(k, v)| (Some(k), v)));
        } else {
            for (n, line) in std::io::BufReader::new(file).lines().enumerate() {
                let line = line.map_err(|e| bad(format!("line {}: {e}", n + 1)))?;
                if line.trim().is_empty() {
                    continue;
                }
                let row: Value = serde_json::from_str(&line)
                    .map_err(|e| bad(format!("line {} does not parse: {e}", n + 1)))?;
                keyed.push((None, row));
            }
        }
        let key = config.key.as_deref().unwrap_or("id");
        let mut rows = HashMap::new();
        for (own, row) in keyed {
            let row = std::sync::Arc::new(row);
            match &config.explode {
                None => {
                    let k = own.or_else(|| dotted(&row, key).and_then(spelled));
                    if let Some(k) = k {
                        rows.insert(k, (row.clone(), None));
                    }
                }
                Some(list) => {
                    for element in dotted(&row, list)
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                    {
                        if let Some(k) = dotted(element, key).and_then(spelled) {
                            rows.insert(k, (row.clone(), Some(element.clone())));
                        }
                    }
                }
            }
        }
        if rows.is_empty() {
            return Err(bad(format!(
                "no row holds a key (`{key}`{})",
                config
                    .explode
                    .as_deref()
                    .map(|e| format!(" in the elements of `{e}`"))
                    .unwrap_or_default()
            )));
        }
        tracing::info!(file = %config.file, rows = rows.len(), "join: rows read");
        Ok(Self {
            config: config.clone(),
            rows,
            misses: 0,
            seen: 0,
        })
    }

    /// Give `record` the configured fields of its row. `false` when its key
    /// is missing or finds no row (counted).
    pub fn apply(&mut self, record: &mut Value) -> bool {
        self.seen += 1;
        let Some(key) = dotted(record, &self.config.on).and_then(spelled) else {
            self.misses += 1;
            return false;
        };
        let Some((row, element)) = self.rows.get(&key) else {
            self.misses += 1;
            return false;
        };
        let Some(map) = record.as_object_mut() else {
            self.misses += 1;
            return false;
        };
        for (name, from) in &self.config.fields {
            if map.contains_key(name) {
                continue;
            }
            let value = element
                .as_ref()
                .and_then(|e| dotted(e, from))
                .or_else(|| dotted(row, from));
            if let Some(v) = value.filter(|v| !v.is_null()) {
                map.insert(name.clone(), v.clone());
            }
        }
        true
    }

    /// The line the ingest prints for this join once the records are read.
    pub fn summary(&self) -> String {
        format!(
            "join {} on {}: {} of {} records found no row",
            self.config.file, self.config.on, self.misses, self.seen
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn cfg(
        file: &str,
        on: &str,
        key: Option<&str>,
        explode: Option<&str>,
        fields: &[(&str, &str)],
    ) -> JoinConfig {
        JoinConfig {
            file: file.into(),
            on: on.into(),
            key: key.map(Into::into),
            explode: explode.map(Into::into),
            fields: fields
                .iter()
                .map(|(a, b)| (a.to_string(), b.to_string()))
                .collect(),
        }
    }

    #[test]
    fn an_object_file_a_jsonl_file_and_an_exploded_list_each_join() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("speakers.json"),
            r#"{"j__x": {"name": "Justice X", "type": "J"}}"#,
        )
        .unwrap();
        std::fs::write(
            dir.path().join("cases.jsonl"),
            "{\"id\": \"1955_71\", \"title\": \"A v. B\", \"year\": 1955, \"transcripts\": [{\"id\": 13127, \"name\": \"Oral Argument - November 15, 1955\"}]}\n",
        )
        .unwrap();
        let mut speakers = JoinTable::load(
            &cfg(
                "speakers.json",
                "speaker",
                None,
                None,
                &[("speaker_name", "name")],
            ),
            dir.path(),
        )
        .unwrap();
        let mut cases = JoinTable::load(
            &cfg(
                "cases.jsonl",
                "meta.case_id",
                None,
                None,
                &[("case_title", "title"), ("term", "year")],
            ),
            dir.path(),
        )
        .unwrap();
        let mut args = JoinTable::load(
            &cfg(
                "cases.jsonl",
                "conversation_id",
                Some("id"),
                Some("transcripts"),
                &[("argument", "name"), ("case_title", "title")],
            ),
            dir.path(),
        )
        .unwrap();
        let mut rec = json!({"speaker": "j__x", "conversation_id": "13127", "meta": {"case_id": "1955_71"}, "term": "own"});
        assert!(speakers.apply(&mut rec));
        assert!(cases.apply(&mut rec));
        assert!(args.apply(&mut rec));
        assert_eq!(rec["speaker_name"], "Justice X");
        assert_eq!(rec["case_title"], "A v. B");
        assert_eq!(rec["term"], "own", "a record's own field stands");
        assert_eq!(rec["argument"], "Oral Argument - November 15, 1955");
        let mut lost = json!({"speaker": "nobody"});
        assert!(!speakers.apply(&mut lost));
        assert_eq!(speakers.misses, 1);
        assert!(speakers.summary().contains("1 of 2 records"));
    }

    #[test]
    fn a_missing_file_or_a_key_on_an_object_file_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let err = JoinTable::load(
            &cfg("nope.jsonl", "id", None, None, &[("a", "b")]),
            dir.path(),
        )
        .unwrap_err();
        assert!(err.to_string().contains("nope.jsonl"), "{err}");
        std::fs::write(dir.path().join("s.json"), "{}").unwrap();
        let err = JoinTable::load(
            &cfg("s.json", "id", Some("id"), None, &[("a", "b")]),
            dir.path(),
        )
        .unwrap_err();
        assert!(err.to_string().contains("own keys"), "{err}");
    }
}
