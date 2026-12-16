// SPDX-License-Identifier: AGPL-3.0-or-later
//! Join a record view to the existing source store and accountable reader
//! checkpoint. This is a view, not a second document/coverage store: author
//! metadata remains distinct from the speaker of a read claim.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use corpus_engine::enrichment::atlas::project_source_atoms;
use corpus_engine::enrichment::pipeline::{Phase1Output, PipelinePhase};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sovereign_enrichment_catalog::config::EnrichConfig;

/// Invert only the whitespace folding the existing reader validates. Keep
/// every occurrence and the exact source bytes; do not silently turn a
/// normalised quotation into a verbatim one, or guess among repeated spans.
fn quote_spans(body: &str, quote: &str) -> Vec<Value> {
    if quote.is_empty() {
        return Vec::new();
    }
    let exact: Vec<_> = body
        .match_indices(quote)
        .map(|(start, found)| {
            json!({
                "start_byte": start, "end_byte": start + found.len(),
                "source_excerpt": found, "matching": "verbatim"
            })
        })
        .collect();
    if !exact.is_empty() {
        return exact;
    }
    let wanted: Vec<_> = quote.split_whitespace().collect();
    if wanted.is_empty() {
        return Vec::new();
    }
    let mut words = Vec::new();
    let mut start = None;
    for (i, c) in body.char_indices() {
        if c.is_whitespace() {
            if let Some(a) = start.take() {
                words.push((a, i));
            }
        } else if start.is_none() {
            start = Some(i);
        }
    }
    if let Some(a) = start {
        words.push((a, body.len()));
    }
    words
        .windows(wanted.len())
        .filter(|window| {
            window
                .iter()
                .zip(&wanted)
                .all(|(&(a, b), want)| &body[a..b] == *want)
        })
        .map(|window| {
            let a = window[0].0;
            let b = window[window.len() - 1].1;
            json!({ "start_byte": a, "end_byte": b, "source_excerpt": &body[a..b],
                    "matching": "whitespace_equivalent" })
        })
        .collect()
}

/// A document's declared facts, as the recipe's `change.document` declaration
/// names them (date, thread, id, author): each with its value and provenance.
/// `declared`: the named field holds a value; `declared empty`: it is present
/// but empty; `not declared`: the document lacks it. A concern the declaration
/// does not name is left out, never defaulted. Role, side and any other field
/// stay out: the declaration does not name them (operator, 2026-11-12).
pub(super) fn declared_facts(
    metadata: &serde_json::Map<String, Value>,
    named: &[(&str, Option<&String>)],
) -> Value {
    let mut out = serde_json::Map::new();
    for &(concern, field) in named {
        let Some(field) = field else { continue };
        let (value, provenance) = match metadata.get(field) {
            None | Some(Value::Null) => (Value::Null, "not declared"),
            Some(Value::String(s)) if s.trim().is_empty() => (Value::Null, "declared empty"),
            Some(v) => (v.clone(), "declared"),
        };
        out.insert(
            concern.into(),
            json!({ "field": field, "value": value, "provenance": provenance }),
        );
    }
    Value::Object(out)
}

/// Claims the reader read on these documents and RESOLVE refused because their
/// kind's `documents` do not admit the document (claim_document_not_admitted).
/// The reading is kept and named, never silently dropped (rule 8): a turn
/// whose speaker the transcript does not record is refused as `argument`, and
/// the view says so (FINDINGS, the role filter).
pub(super) fn refused_by_kind(failures: &Value, held: &BTreeMap<String, Value>) -> Vec<Value> {
    let list = failures
        .get("failures")
        .and_then(Value::as_array)
        .or_else(|| failures.as_array());
    let mut out = Vec::new();
    for f in list.into_iter().flatten() {
        if f["kind"] != "claim_document_not_admitted" {
            continue;
        }
        let Some(doc) = f["subject"]
            .as_str()
            .and_then(|s| s.rsplit_once('@'))
            .map(|(_, d)| d)
        else {
            continue;
        };
        let Some(held_doc) = held.get(doc) else {
            continue;
        };
        let reason = f["reason"].as_str().unwrap_or_default();
        let kind = reason
            .strip_prefix("a `")
            .and_then(|r| r.split_once('`'))
            .map(|(k, _)| k.to_string());
        let content = reason
            .split_once("does not admit: ")
            .map(|(_, c)| c.trim().trim_matches('"').to_string());
        out.push(json!({
            "kind": kind, "document": doc, "content": content,
            "author": held_doc["declared"].get("author").cloned().unwrap_or(Value::Null),
        }));
    }
    out
}

pub(super) fn config(cache: &Path) -> Result<Option<EnrichConfig>, String> {
    let root = cache
        .parent()
        .ok_or("evidence cache has no corpus directory")?;
    let path = root.join("config.json");
    if !path.exists() {
        return Ok(None);
    }
    let id = root
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("corpus directory has no name")?;
    if sovereign_enrichment_catalog::paths::config_path(id) != path {
        return Err(format!(
            "{} is outside the configured enrichment root",
            path.display()
        ));
    }
    // Use the catalog's one schema-version/config validator, not an
    // unchecked deserializer that would disagree with extract/resolve.
    EnrichConfig::load(id).map_err(|e| e.to_string())
}

pub(super) fn view(
    atlas: &Path,
    cache: &Path,
    subject: &str,
    items: &[corpus_engine_atlas_reader::bundle::BundleItem],
) -> Result<Value, String> {
    let Some(cfg) = config(cache)? else {
        return Ok(
            json!({ "available": false, "reason": "No enrichment config; source/read scope is not known" }),
        );
    };
    let policies = cfg
        .ontology
        .as_ref()
        .map(|p| p.policies())
        .unwrap_or_default();
    let docs = sovereign_enrichment_build::corpus_io::section_documents(&cfg)
        .map_err(|e| e.to_string())?;
    let projection = project_source_atoms(&docs, &policies, &cfg.corpus_id)?;
    let mut selected: BTreeSet<String> = projection
        .participants
        .iter()
        .filter(|(_, participants)| participants.iter().any(|p| p.id.as_str() == subject))
        .map(|(id, _)| id.clone())
        .collect();
    selected.extend(items.iter().filter_map(|item| item.document.clone()));
    selected.extend(
        items
            .iter()
            .flat_map(|item| item.evidence.iter())
            .filter_map(|evidence| evidence.source_doc_id.clone()),
    );
    let phase: Option<Phase1Output> = cfg
        .phase_cache()
        .read(PipelinePhase::Questions)
        .map_err(|e| e.to_string())?;
    let mut readings: BTreeMap<&str, Vec<Value>> = BTreeMap::new();
    if let Some(phase) = &phase {
        for section in &phase.questions_by_chapter {
            if let Some(read) = section
                .section_extraction
                .as_ref()
                .and_then(|s| s.document_read.as_ref())
            {
                for doc in &read.documents {
                    readings.entry(&doc.document_id).or_default().push(json!({
                        "section": section.chapter_id, "status": doc.status, "reason": doc.reason,
                        "claims": doc.claims.len(), "refused_count": doc.refused.len(),
                        "refused": doc.refused,
                        "contract": read.contract_fingerprint, "context": read.context_fingerprint
                    }));
                }
            }
        }
    }
    let stamp = policies.change.document.as_ref();
    let mut held = BTreeMap::new();
    let mut spans = Vec::new();
    for section in docs.sections() {
        for doc in docs
            .documents_for_section(section)
            .iter()
            .filter(|d| selected.contains(d.key()))
        {
            let text = doc.stored_text();
            let metadata = doc.metadata();
            let field = |name: Option<&String>| name.and_then(|n| metadata.get(n)).cloned();
            for item in items.iter().filter(|item| {
                item.document.as_deref() == Some(doc.key())
                    || item
                        .evidence
                        .iter()
                        .any(|e| e.source_doc_id.as_deref() == Some(doc.key()))
            }) {
                if let (Some(body), Some(quote)) =
                    (text, item.quote.as_deref().filter(|q| !q.is_empty()))
                {
                    let matches = quote_spans(body, quote);
                    if !spans
                        .iter()
                        .any(|s: &Value| s["item"] == item.n && s["document"] == doc.key())
                    {
                        spans.push(
                            json!({ "item": item.n, "document": doc.key(), "matches": matches }),
                        );
                    }
                }
            }
            held.entry(doc.key().to_string()).or_insert_with(|| json!({
                "id": doc.key(), "title": doc.title(), "url": doc.url(),
                "source_doc_id": doc.source_doc_id(), "first_index_chunk": doc.first_chunk(),
                "canonical_text_sha256": text.map(|s| format!("{:x}", Sha256::digest(s.as_bytes()))),
                "canonical_text_available": text.is_some(),
                "fields": metadata,
                "author": field(stamp.and_then(|s| s.author.as_ref())),
                "declared": declared_facts(metadata, &[
                    ("author", stamp.and_then(|s| s.author.as_ref())),
                    ("date", stamp.and_then(|s| s.date.as_ref())),
                    ("thread", stamp.and_then(|s| s.thread.as_ref())),
                    ("id", stamp.and_then(|s| s.id.as_ref())),
                ]),
                "date": field(stamp.and_then(|s| s.date.as_ref())),
                "thread": field(stamp.and_then(|s| s.thread.as_ref())),
                "readings": readings.get(doc.key()).cloned().unwrap_or_default(),
                "read_scope_known": readings.contains_key(doc.key())
            }));
        }
    }
    let failures = match std::fs::read(atlas.join("resolution_failures.json")) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|e| format!("{}: {e}", atlas.join("resolution_failures.json").display()))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Value::Null,
        Err(e) => {
            return Err(format!(
                "{}: {e}",
                atlas.join("resolution_failures.json").display()
            ));
        }
    };
    let refused = refused_by_kind(&failures, &held);
    Ok(json!({ "available": true,
        "configured_reader": cfg.chat_model,
        "refused_by_kind": refused,
        "selection": "Documents whose metadata names this record, or containing claims in this view; not a full-corpus or full-thread absence proof",
        "item_spans": spans,
        "documents": held.into_values().collect::<Vec<_>>() }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_whitespace_flattened_quote_still_names_exact_unicode_source_bytes() {
        let body = "évidence: first\r\n  line — then\tsecond.";
        let spans = quote_spans(body, "first line — then second.");
        assert_eq!(spans.len(), 1);
        let span = &spans[0];
        let a = span["start_byte"].as_u64().unwrap() as usize;
        let b = span["end_byte"].as_u64().unwrap() as usize;
        assert_eq!(&body[a..b], span["source_excerpt"].as_str().unwrap());
        assert_eq!(span["matching"], "whitespace_equivalent");
        assert!(quote_spans(body, "First line — then second.").is_empty());
        assert!(quote_spans(body, "first line - then second.").is_empty());
    }

    #[test]
    fn declared_facts_keep_present_empty_and_missing_apart_and_never_default() {
        let author = "author".to_string();
        let date = "date".to_string();
        let thread = "thread".to_string();
        // a court utterance: author declared, thread declared, date empty, id not named
        let turn = json!({ "author": "Floyd Willis, III", "thread": "16283", "date": "",
                           "role": "advocate", "side": "petitioner" });
        let named = [
            ("author", Some(&author)),
            ("date", Some(&date)),
            ("thread", Some(&thread)),
            ("id", None),
        ];
        let got = declared_facts(turn.as_object().unwrap(), &named);
        assert_eq!(got["author"]["provenance"], "declared");
        assert_eq!(got["author"]["value"], "Floyd Willis, III");
        assert_eq!(got["date"]["provenance"], "declared empty");
        assert!(
            got.get("id").is_none(),
            "a concern the declaration does not name is left out"
        );
        assert!(
            got.get("role").is_none() && got.get("side").is_none(),
            "undeclared fields are not rendered"
        );
        // an issue-shaped document from another source: author only, no date or thread field
        let issue = json!({ "author": "slaren", "number": 519 });
        let got = declared_facts(issue.as_object().unwrap(), &named);
        assert_eq!(got["author"]["value"], "slaren");
        assert_eq!(got["date"]["provenance"], "not declared");
        assert_eq!(got["thread"]["provenance"], "not declared");
        assert!(
            got["date"]["value"].is_null(),
            "an absence is reported, never filled"
        );
        // no declaration at all: nothing is rendered
        assert_eq!(declared_facts(issue.as_object().unwrap(), &[]), json!({}));
    }

    #[test]
    fn a_claim_refused_by_its_kind_is_listed_with_its_document_and_author() {
        let failures = json!({ "schema_version": 1, "failures": [
            { "phase": "resolve", "subject": "sketch:claim:sec_00062@t1", "kind": "claim_document_not_admitted",
              "reason": "a `argument` from document `t1`, which `argument`'s `documents` does not admit: \"We think the risk was on the depositor.\"" },
            { "phase": "resolve", "subject": "sketch:claim:sec_00001@elsewhere", "kind": "claim_document_not_admitted",
              "reason": "a `holding` from document `elsewhere`, which ..." },
            { "phase": "resolve", "subject": "atom:x", "kind": "unresolved_claim_subject", "reason": "..." }
        ]});
        let held = BTreeMap::from([(
            "t1".to_string(),
            json!({ "declared": {
            "author": { "field": "author", "value": "<INAUDIBLE>", "provenance": "declared" } } }),
        )]);
        let got = refused_by_kind(&failures, &held);
        assert_eq!(
            got.len(),
            1,
            "only refusals on this record's documents, and only refusals by kind"
        );
        assert_eq!(got[0]["kind"], "argument");
        assert_eq!(got[0]["document"], "t1");
        assert_eq!(got[0]["content"], "We think the risk was on the depositor.");
        assert_eq!(got[0]["author"]["value"], "<INAUDIBLE>");
        assert!(
            refused_by_kind(&Value::Null, &held).is_empty(),
            "no failures file: nothing listed"
        );
    }

    #[test]
    fn repeated_quote_occurrences_stay_ambiguous_instead_of_choosing_one() {
        assert_eq!(
            quote_spans("not\nfixed; not\tfixed;", "not fixed;").len(),
            2
        );
        assert!(quote_spans("body", "  ").is_empty());
    }
}

/// Version inputs the source/read join depends on. Source tables use Lance's
/// immutable manifest names; source text hashes are verified by the bulk read.
pub(super) fn inputs(
    atlas: &Path,
    cache: &Path,
) -> Result<Vec<(String, std::path::PathBuf)>, String> {
    let root = cache
        .parent()
        .ok_or("evidence cache has no corpus directory")?;
    let mut files = vec![
        ("config".into(), root.join("config.json")),
        // the refusals the view lists (refused_by_kind) are an input too
        (
            "atlas/failures".into(),
            atlas.join("resolution_failures.json"),
        ),
        ("reader".into(), root.join("cache/questions.json")),
        (
            "reader_identity".into(),
            root.join("cache/questions.model.json"),
        ),
        (
            "sections".into(),
            atlas
                .parent()
                .ok_or("atlas has no corpus directory")?
                .join("chapters.json"),
        ),
    ];
    if let Some(cfg) = config(cache)? {
        if let Some(source) = cfg.source_path.to_string_lossy().strip_prefix("corpus:") {
            let indexes = atlas
                .parent()
                .and_then(Path::parent)
                .ok_or("atlas has no indexes directory")?;
            let index = indexes.join(source);
            files.push(("source/index".into(), index.join("_corpus_meta.json")));
            for table in ["documents.lance", "chunks.lance"] {
                let versions = index.join(table).join("_versions");
                if versions.exists() {
                    let mut names = std::fs::read_dir(&versions)
                        .map_err(|e| e.to_string())?
                        .map(|r| r.map(|e| e.path()))
                        .collect::<Result<Vec<_>, _>>()
                        .map_err(|e| e.to_string())?;
                    names.sort();
                    files.extend(names.into_iter().filter(|p| p.is_file()).map(|p| {
                        (
                            format!(
                                "source/{table}/{}",
                                p.file_name().unwrap_or_default().to_string_lossy()
                            ),
                            p,
                        )
                    }));
                }
            }
        }
    }
    Ok(files)
}
