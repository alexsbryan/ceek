// SPDX-License-Identifier: AGPL-3.0-or-later
//! The receipts a door hands out, kept on disk (docs/UI_LAYER_SPEC.md §6).
//!
//! The receipt is the answer of record, so its link must outlive the door
//! process that made it: until 2026-12-06 the door kept the last 256 in
//! memory and every link died with a restart. Each receipt is now one file,
//! `<data root>/receipts/<id>.json`, written when the answer is given and
//! never removed by the engine. The id is 16 random bytes in hex, so a link
//! cannot be guessed, and the page holds nothing without it.
//!
//! The file is `cec-receipt/1`: the tool that answered (`ask` or `check`),
//! the corpus, when, and the whole result as the tool made it, before it was
//! fitted to a reader's budget. Why not `cec-answer/1` (answer.rs) itself:
//! that record is a written answer's sentences and their citations, and an
//! `ask` has no prose; its answer word, coverage, `asked_as` and notes have no
//! place in it. A `check` result already carries its `cec-answer/1` record
//! (`result.record`), so `ceek-enrich verify` reads it from the receipt as is.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

pub const FORMAT: &str = "cec-receipt/1";

/// Random bytes in an id: 128 bits.
const ID_BYTES: usize = 16;

/// Where a door keeps its receipts, and the address its links start with.
pub(crate) struct Receipts {
    base: String,
    dir: PathBuf,
}

impl Receipts {
    /// Receipts under `dir`, linked at `base` (`http://host:port`).
    pub(crate) fn new(base: String, dir: PathBuf) -> Self {
        Self { base, dir }
    }

    /// `<data root>/receipts`.
    pub(crate) fn default_dir() -> PathBuf {
        sovereign_enrichment_catalog::paths::data_root().join("receipts")
    }

    /// Keep `result`, the answer `tool` gave over `corpus`, and return its
    /// link. `Err` names why it could not be kept.
    pub(crate) fn keep(&self, tool: &str, corpus: &str, result: &Value) -> Result<String, String> {
        let id = crate::door_access::random_hex(ID_BYTES)?;
        std::fs::create_dir_all(&self.dir).map_err(|e| format!("{}: {e}", self.dir.display()))?;
        let body = json!({
            "format": FORMAT,
            "id": id,
            "kept_at": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            "tool": tool,
            "corpus": corpus,
            "result": result,
        });
        write_new(&self.dir, &id, &body.to_string())?;
        Ok(format!("{}/receipt/{id}", self.base))
    }

    /// The result kept as `id`, or `None` when no receipt is kept by that id
    /// (or the id is not one this door makes).
    pub(crate) fn get(&self, id: &str) -> Option<Value> {
        if !is_id(id) {
            return None;
        }
        let text = std::fs::read_to_string(self.dir.join(format!("{id}.json"))).ok()?;
        let v: Value = serde_json::from_str(&text).ok()?;
        (v["format"] == FORMAT).then(|| v["result"].clone())
    }

    pub(crate) fn dir(&self) -> &Path {
        &self.dir
    }
}

/// Only an id this door could have made reaches the disk: lower-case hex of
/// the right length, so no path can be named through it.
fn is_id(id: &str) -> bool {
    id.len() == ID_BYTES * 2
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Write `<dir>/<id>.json` whole or not at all: to a temporary name, then
/// renamed, so a link never opens half a receipt.
fn write_new(dir: &Path, id: &str, body: &str) -> Result<(), String> {
    let tmp = dir.join(format!(".{id}.tmp"));
    let at = dir.join(format!("{id}.json"));
    std::fs::write(&tmp, body).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, &at).map_err(|e| format!("{}: {e}", at.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kept_receipt_is_read_back_by_a_new_keeper_and_only_by_its_id() {
        let dir = tempfile::tempdir().unwrap();
        let result = json!({ "answer": "stated", "rows": [{ "name": "x" }] });
        let link = Receipts::new("http://127.0.0.1:1".into(), dir.path().join("receipts"))
            .keep("ask", "c", &result)
            .unwrap();
        let id = link.rsplit('/').next().unwrap();
        assert!(link.starts_with("http://127.0.0.1:1/receipt/"));
        // Another keeper over the same directory: a door started again.
        let again = Receipts::new("http://127.0.0.1:2".into(), dir.path().join("receipts"));
        assert_eq!(again.get(id), Some(result));
        let on_disk: Value = serde_json::from_str(
            &std::fs::read_to_string(dir.path().join("receipts").join(format!("{id}.json")))
                .unwrap(),
        )
        .unwrap();
        assert_eq!(on_disk["format"], FORMAT);
        assert_eq!(on_disk["tool"], "ask");
        assert_eq!(again.get(&"0".repeat(32)), None);
        assert_eq!(again.get("../receipts/x"), None);
        assert_eq!(again.get(&id.to_uppercase()), None);
    }
}
