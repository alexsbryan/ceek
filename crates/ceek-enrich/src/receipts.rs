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

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

pub const FORMAT: &str = "cec-receipt/1";

/// Random bytes in an id: 128 bits.
const ID_BYTES: usize = 16;

/// Where a door keeps its receipts, and the address its links start with.
pub(crate) struct Receipts {
    /// `None`: a door over stdio, which serves no page; its receipts are
    /// kept all the same (the map reads the checked ones), and a receipt's
    /// "link" is its file.
    base: Option<String>,
    dir: PathBuf,
}

impl Receipts {
    /// Receipts under `dir`, linked at `base` (`http://host:port`).
    pub(crate) fn new(base: String, dir: PathBuf) -> Self {
        Self {
            base: Some(base),
            dir,
        }
    }

    /// Receipts under `dir` with no page to link them: each is named by its file.
    pub(crate) fn on_disk(dir: PathBuf) -> Self {
        Self { base: None, dir }
    }

    /// Whether a kept receipt has a page to open (a door serving HTTP).
    pub(crate) fn links(&self) -> bool {
        self.base.is_some()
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
        Ok(match &self.base {
            Some(base) => format!("{base}/receipt/{id}"),
            None => self.dir.join(format!("{id}.json")).display().to_string(),
        })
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

/// An answer the door checked (a `check` receipt): the question, and the
/// documents its sentences cite by passage, as (record, key).
///
/// Why passages: a passage token names its document by the sha256 of its
/// text, which is the document's key (gather.rs, `KEY_HEX`), so a document
/// whose text changed has another key and the token no longer opens it. The
/// answers whose cited documents a record no longer holds as they were are
/// the answers a change of the source has put in doubt; the map draws them
/// and `update` names them ([`flagged`]).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Checked {
    pub id: String,
    pub corpus: String,
    pub question: String,
    pub kept_at: String,
    pub cites: Vec<(String, String)>,
    /// The source each cited document had when the answer was checked
    /// (`note_sources`), by (record, key): a mail's Message-ID, a file's
    /// path. A changed text keeps its source and takes another key, so the
    /// map finds the document's new text by it.
    pub sources: std::collections::BTreeMap<(String, String), String>,
}

/// Put on each passage a check cited its document's source, from the record
/// as it is at the check. A citation of a record not installed here, or of a
/// key it does not hold, is left as it was.
pub(crate) fn note_sources(checked: &mut Value) {
    let mut docs: std::collections::HashMap<
        String,
        Option<std::sync::Arc<Vec<crate::gather::Doc>>>,
    > = std::collections::HashMap::new();
    for s in checked["sentences"].as_array_mut().into_iter().flatten() {
        for c in s["cited"].as_array_mut().into_iter().flatten() {
            let Some((corpus, key)) = c["token"].as_str().and_then(passage_cite) else {
                continue;
            };
            let held = docs.entry(corpus.clone()).or_insert_with(|| {
                crate::gather::load_kept(&sovereign_enrichment_catalog::paths::index_root(&corpus))
                    .ok()
            });
            let mut hit = held.iter().flat_map(|d| d.iter()).filter(|d| {
                d.key == key || (key.len() < crate::gather::KEY_HEX && d.key.starts_with(&key))
            });
            if let (Some(d), None) = (hit.next(), hit.next()) {
                c["source"] = json!(d.source);
            }
        }
    }
}

/// (record, key) of a passage token, `cite:<record>:text:<key>:<start>-<end>`;
/// `None` for any other token.
pub(crate) fn passage_cite(token: &str) -> Option<(String, String)> {
    let (corpus, rest) = token.strip_prefix("cite:")?.split_once(":text:")?;
    let key = rest.split(':').next().filter(|k| !k.is_empty())?;
    Some((corpus.to_string(), key.to_string()))
}

/// Every `check` receipt under `dir`, oldest first, and the files that are
/// not one (named, not skipped in silence). No directory: none.
pub(crate) fn checked_answers(dir: &Path) -> (Vec<Checked>, Vec<String>) {
    let (mut out, mut unread) = (Vec::new(), Vec::new());
    let files: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension().is_some_and(|x| x == "json")
                && p.file_stem().and_then(|s| s.to_str()).is_some_and(is_id)
        })
        .collect();
    for f in files {
        let v: Value = match std::fs::read_to_string(&f)
            .map_err(|e| e.to_string())
            .and_then(|t| serde_json::from_str(&t).map_err(|e| e.to_string()))
        {
            Ok(v) => v,
            Err(e) => {
                unread.push(format!("{}: {e}", f.display()));
                continue;
            }
        };
        if v["format"] != FORMAT || v["tool"] != "check" {
            continue;
        }
        let record = &v["result"]["record"];
        let mut cites: Vec<(String, String)> = record["sentences"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|s| s["citations"].as_array().into_iter().flatten())
            .filter_map(|c| c["token"].as_str().and_then(passage_cite))
            .collect();
        cites.sort();
        cites.dedup();
        let sources = v["result"]["checked"]["sentences"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|s| s["cited"].as_array().into_iter().flatten())
            .filter_map(|c| {
                let at = c["token"].as_str().and_then(passage_cite)?;
                Some((at, c["source"].as_str()?.to_string()))
            })
            .collect();
        out.push(Checked {
            id: v["id"].as_str().unwrap_or_default().to_string(),
            corpus: v["corpus"].as_str().unwrap_or_default().to_string(),
            question: record["question"].as_str().unwrap_or_default().to_string(),
            kept_at: v["kept_at"].as_str().unwrap_or_default().to_string(),
            cites,
            sources,
        });
    }
    out.sort_by(|a, b| a.kept_at.cmp(&b.kept_at).then_with(|| a.id.cmp(&b.id)));
    unread.sort();
    (out, unread)
}

/// What the receipts under `dir` are now, for a map that is made again only
/// when they move: how many files, and the latest change.
pub(crate) fn stamp(dir: &Path) -> (usize, Option<std::time::SystemTime>) {
    let mut n = 0;
    let mut last = None;
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        n += 1;
        let m = e.metadata().ok().and_then(|m| m.modified().ok());
        last = last.max(m);
    }
    (n, last)
}

/// Does `key` name a document of `keys`? A token's key may be shorter than
/// a document's (answer.rs opens "the one text whose sha256 starts with
/// it"), so a shorter one names the one key it starts.
pub(crate) fn holds(keys: &HashSet<&str>, key: &str) -> bool {
    keys.contains(key)
        || (key.len() < crate::gather::KEY_HEX
            && keys.iter().filter(|k| k.starts_with(key)).count() == 1)
}

/// The checked answers under `dir` that cite a document of `corpus` it no
/// longer holds as it was (`keys`, the record's documents now): each with the
/// documents it cites that have changed or gone.
pub(crate) fn flagged(
    dir: &Path,
    corpus: &str,
    keys: &HashSet<&str>,
) -> (Vec<(Checked, Vec<String>)>, Vec<String>) {
    let (answers, unread) = checked_answers(dir);
    let out = answers
        .into_iter()
        .filter_map(|c| {
            let gone: Vec<String> = c
                .cites
                .iter()
                .filter(|(r, k)| r == corpus && !holds(keys, k))
                .map(|(_, k)| k.clone())
                .collect();
            (!gone.is_empty()).then_some((c, gone))
        })
        .collect();
    (out, unread)
}

/// After `verb` changed `corpus`'s documents: say which checked answers cite
/// a document it no longer holds as it was. Those answers rest on words the
/// record no longer has; the person is told at the change, by the verb that
/// made it (no daemon), and the map draws them flagged (map.rs).
pub(crate) fn report_flagged(corpus: &str, verb: &str) {
    let root = sovereign_enrichment_catalog::paths::index_root(corpus);
    let docs = match crate::gather::load_kept(&root) {
        Ok(d) => d,
        Err(e) => {
            println!(
                "  {verb} {corpus}: could not judge which checked answers this change touches: {e}"
            );
            return;
        }
    };
    let keys: HashSet<&str> = docs.iter().map(|d| d.key.as_str()).collect();
    let (flagged, unread) = flagged(&Receipts::default_dir(), corpus, &keys);
    for u in &unread {
        println!("  {verb} {corpus}: a receipt that could not be read: {u}");
    }
    if flagged.is_empty() {
        println!("  {verb} {corpus}: no checked answer cites a document that changed");
        return;
    }
    println!(
        "  {verb} {corpus}: {} checked answer(s) cite documents the record no longer holds as they were; each is flagged until it is checked again:",
        flagged.len()
    );
    for (c, gone) in &flagged {
        println!(
            "    receipt {} ({}): \"{}\" cites {} changed or gone: {}",
            c.id,
            c.kept_at,
            c.question,
            gone.len(),
            gone.join(", ")
        );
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

    #[test]
    fn a_passage_token_names_its_record_and_document_and_no_other_token_does() {
        assert_eq!(
            passage_cite("cite:quic-mail:text:e85510dcc0d8b217:15310-15814"),
            Some(("quic-mail".into(), "e85510dcc0d8b217".into()))
        );
        assert_eq!(passage_cite("cite:c:atlas:abc:claim-1"), None);
        assert_eq!(passage_cite("cite:c:text::1-2"), None);
        assert_eq!(passage_cite("c:text:k:1-2"), None);
        // A shorter key names the one document it starts.
        let keys: HashSet<&str> = ["e85510dcc0d8b217", "e85599aa00000000"]
            .into_iter()
            .collect();
        assert!(holds(&keys, "e85510dcc0d8b217"));
        assert!(holds(&keys, "e85510"));
        assert!(!holds(&keys, "e855"));
        assert!(!holds(&keys, "ffff"));
    }
}
