// SPDX-License-Identifier: AGPL-3.0-or-later
//! `ceek-enrich windows <corpus> --json`: the window answers a corpus's reads
//! have recorded so far, as a small, versioned surface (`cec-windows/1`), so
//! a periphery can measure a read while it runs, before there is an atlas to
//! ask, without parsing the answer store (operator Addition, 2026-11-14, for
//! cityhall's read checkpoints: `cityhall ownership` parsed `answers.jsonl`
//! and each answer's text itself).
//!
//! Each answer is read as the window read reads it
//! (`corpus_engine::…::document_read::recorded_answer`: what follows the
//! reasoning, its JSON block, an unclosed answer element by element), and
//! given as written, never judged: the envelope and the checks need the
//! window, which the store does not keep. So a claim here is what the model
//! wrote, not what the atlas holds; `ceek-enrich atlas` gives that.
//!
//! What it gives, and only this:
//! - each recorded `document_window` answer, in store order (a question asked
//!   of two models is two lines, each with its `model`): its key, its model,
//!   how many particulars and claims did not parse (`dropped`), and whether
//!   it stopped inside them (`cut`);
//! - its particulars: ref, type, name, fields as plain values;
//! - its claims: kind, about (the ref as written) and the particular it names
//!   in the same answer (`subject`, absent when it names none), document,
//!   quote, fields as plain values (a field written with no value is null);
//! - each answer that could not be read, with why (`unread`), and a last line
//!   still being written (`in_flight`, no newline yet), never read as a fault;
//! - the store's sha256 over the bytes read, so two measures can be compared.

use std::collections::HashMap;

use corpus_engine::enrichment::asker::{ANSWERS_FILE, Answer};
use corpus_engine::enrichment::pipeline::document_read::{RECORDED_PHASE, recorded_answer};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use sovereign_enrichment_catalog::paths;

use crate::atlas_json::plain;

pub const FORMAT: &str = "cec-windows/1";

pub fn run(args: &[String]) -> i32 {
    let Some(corpus) = args.first().filter(|a| !a.starts_with("--")) else {
        eprintln!("usage: ceek-enrich windows <corpus> --json");
        return 2;
    };
    if !args.iter().any(|a| a == "--json") {
        eprintln!(
            "usage: ceek-enrich windows <corpus> --json  (the answers are given as JSON only)"
        );
        return 2;
    }
    let path = paths::enrichment_root(corpus).join(ANSWERS_FILE);
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) => {
            eprintln!(
                "error: no recorded answers for `{corpus}` ({}: {e})",
                path.display()
            );
            return 1;
        }
    };
    match project(corpus, &bytes) {
        Ok(v) => {
            println!("{v}");
            0
        }
        Err(e) => {
            eprintln!("error: {}: {e}", path.display());
            1
        }
    }
}

/// The recorded window answers as `cec-windows/1`, from the store's bytes.
/// A complete line that is not an answer is an error, named by its line: the
/// store is the engine's, and a line it cannot read is not skipped.
pub fn project(corpus: &str, bytes: &[u8]) -> Result<Value, String> {
    let text = std::str::from_utf8(bytes).map_err(|e| e.to_string())?;
    // The store is appended a line at a time while a read runs: a last line
    // with no newline yet is still being written.
    let (complete, in_flight) = match text.rfind('\n') {
        Some(at) => (&text[..=at], !text[at + 1..].trim().is_empty()),
        None => ("", !text.trim().is_empty()),
    };
    let mut answers = Vec::new();
    let mut unread = Vec::new();
    for (n, line) in complete.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let a: Answer = serde_json::from_str(line).map_err(|e| format!("line {}: {e}", n + 1))?;
        if a.port != "chat" || a.phase.as_deref() != Some(RECORDED_PHASE) {
            continue;
        }
        let read = a
            .answer
            .as_str()
            .ok_or_else(|| "the answer is not text".to_string())
            .and_then(recorded_answer);
        match read {
            Ok(r) if r.unreadable => unread.push(json!({
                "key": a.key, "model": a.model,
                "reason": "the answer never closed, and no particular or statement could be read from it",
            })),
            Ok(r) => answers.push(answer(&a, &r.value, r.dropped, r.cut)),
            Err(why) => unread.push(json!({"key": a.key, "model": a.model, "reason": why})),
        }
    }
    Ok(json!({
        "format": FORMAT,
        "corpus": corpus,
        "store_sha256": format!("{:x}", Sha256::digest(complete.as_bytes())),
        "in_flight": in_flight,
        "answers": answers,
        "unread": unread,
    }))
}

fn fields(v: &Value) -> Map<String, Value> {
    v.as_object()
        .into_iter()
        .flatten()
        .map(|(k, f)| (k.clone(), plain(f).unwrap_or(Value::Null)))
        .collect()
}

fn answer(a: &Answer, v: &Value, dropped: usize, cut: bool) -> Value {
    let particulars: Vec<Value> = v["particulars"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| {
            json!({
                "ref": p["ref"], "type": p["type"], "name": p["name"],
                "fields": fields(&p["fields"]),
            })
        })
        .collect();
    let by_ref: HashMap<&str, &Value> = particulars
        .iter()
        .filter_map(|p| p["ref"].as_str().map(|r| (r, p)))
        .collect();
    let claims: Vec<Value> = v["claims"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| {
            let mut out = json!({
                "kind": c["kind"], "about": c["about"], "document": c["document"],
                "quote": c["quote"], "fields": fields(&c["fields"]),
            });
            if let Some(p) = c["about"].as_str().and_then(|r| by_ref.get(r)) {
                out["subject"] = (*p).clone();
            }
            out
        })
        .collect();
    json!({
        "key": a.key, "model": a.model, "dropped": dropped, "cut": cut,
        "particulars": particulars, "claims": claims,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(phase: &str, answer: Value) -> String {
        serde_json::to_string(
            &json!({"key": "k", "port": "chat", "phase": phase, "model": "m", "answer": answer}),
        )
        .unwrap()
    }

    #[test]
    fn a_recorded_window_answer_gives_its_claims_with_the_particular_they_name() {
        let window = json!({
            "particulars": [{"ref": "p1", "type": "item", "name": "File 261103",
                "fields": {"file_number": [{"value": "261103", "quote": "File No. 261103"}]}}],
            "claims": [
                {"about": "p1", "kind": "effect", "document": "d1", "quote": "amending the Code",
                 "fields": {"concern": "housing and tenants", "affected": null}},
                {"about": "p9", "kind": "effect", "document": "d1", "quote": "x", "fields": {}}
            ]
        });
        // Reasoning before the answer is not the answer.
        let raw = format!("<think>drafts</think>{window}");
        let store = [
            line("document_window", Value::String(raw)),
            line("resolve_cards", Value::String("{}".into())),
            line("document_window", Value::String("not json at all".into())),
        ]
        .join("\n")
            + "\n{\"key\": \"half-writ";
        let v = project("c", store.as_bytes()).unwrap();
        assert_eq!(v["format"], FORMAT);
        assert_eq!(
            v["in_flight"], true,
            "a last line with no newline is being written"
        );
        let answers = v["answers"].as_array().unwrap();
        assert_eq!(answers.len(), 1, "another phase's answer is not a window's");
        let c = &answers[0]["claims"][0];
        assert_eq!(
            c["subject"]["fields"]["file_number"][0], "261103",
            "a {{value}} list flattened"
        );
        assert_eq!(c["fields"]["concern"], "housing and tenants");
        assert!(c["fields"]["affected"].is_null());
        assert!(
            answers[0]["claims"][1].get("subject").is_none(),
            "a ref no particular holds names none"
        );
        assert_eq!(
            v["unread"].as_array().unwrap().len(),
            1,
            "an answer that is not JSON is named, not skipped"
        );
        assert_eq!(v["store_sha256"].as_str().unwrap().len(), 64);
    }

    #[test]
    fn a_complete_line_that_is_not_an_answer_is_an_error() {
        assert!(project("c", b"{\"nope\": 1}\n").is_err());
    }
}
