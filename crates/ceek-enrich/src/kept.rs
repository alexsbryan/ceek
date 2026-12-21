// SPDX-License-Identifier: AGPL-3.0-or-later
//! Kept questions (docs/UI_LAYER_SPEC.md §2 move 3, "Keep it", and §7.3, "a
//! kept question is an engine verb, run after each update").
//!
//! A person keeps a question; after every update of the record the engine
//! runs it again and records whether the answer changed. The first user is
//! one person on their own computer, so nothing runs in the background: the
//! re-run is the last step of the verb that changed the record (`update`,
//! `reindex`, `refresh`) and of the verb that reads its graph again
//! (`resolve`, `build`).
//!
//! Why both: `update`, `reindex` and `refresh` change the documents, and on
//! a record with a graph they then read the graph again with the steps
//! `install` runs (`full_install::after_documents_changed`): the document
//! reader's changed windows, `resolve`, the export. The kept questions run
//! after those steps, so they answer from the new claims. When the graph
//! could not be read again (no reader model was given, or the record does
//! not say how its graph was resolved) it still holds what was read from
//! the old documents (its claims' pins say `not the current source` where
//! their document changed), and a re-run could report "unchanged" for a
//! fact the change moved; so each run records whether the graph was read
//! again since the record changed, and the door says so while it was not.
//!
//! Each kept question is one file, `<data root>/kept/<corpus>/<id>.json`,
//! `cec-kept/1`: the question, the typed query that answered it (so a re-run
//! needs no model), the answer as given (answer word, rows with their cited
//! words and tokens, the source snapshot), every run since with its result
//! beside the one before, and the answer the person last saw. "Changed since
//! you last looked" is the latest run against that one; marking it seen is
//! explicit (`kept seen`, or the door's `changed` with `mark_seen`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use corpus_engine::atlas_traversal::typed::TypedQuery;
use serde_json::{Value, json};
use sovereign_enrichment_catalog::paths;
use understanding_atlas::atlas_traversal::typed::NameMatch;

pub const FORMAT: &str = "cec-kept/1";

/// Random bytes in a kept question's id: an id names a file on this
/// computer, not a link, so it needs no more than to be distinct.
const ID_BYTES: usize = 8;

const USAGE: &str = "usage: ceek-enrich keep <corpus> --question <text> (--query '<typed query JSON>' | --file <path>) [--name-match exact|loose] [--json]
       ceek-enrich kept list|changed <corpus> [--json]
       ceek-enrich kept seen <corpus> [<id>]...
       ceek-enrich kept run <corpus>
       ceek-enrich kept forget <corpus> <id>";

/// What the verb a re-run follows did to the graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Graph {
    /// The verb read the graph again (`resolve`, `build`, `install`, or a
    /// documents verb that ran the graph steps).
    Read,
    /// The verb changed the documents and the graph was not read again; the
    /// note says why and names the command that brings it current.
    Behind(String),
    /// The verb left the graph as it was and changed nothing it was read from.
    Unchanged,
}

impl Graph {
    /// For a verb that says nothing more: one that reads the graph read it,
    /// one that changes the documents left it behind.
    pub(crate) fn of(corpus: &str, after: &str) -> Self {
        match after {
            "resolve" | "build" | "install" => Self::Read,
            "update" | "reindex" | "refresh" => Self::Behind(stale_graph_note(corpus, after)),
            _ => Self::Unchanged,
        }
    }
}

/// `<data root>/kept/<corpus>`.
pub(crate) fn dir(corpus: &str) -> PathBuf {
    paths::data_root().join("kept").join(corpus)
}

fn name_match_word(m: NameMatch) -> &'static str {
    match m {
        NameMatch::Exact => "exact",
        NameMatch::Loose => "loose",
    }
}

/// The current source snapshot of `corpus`, when one is recorded.
fn source_snapshot(corpus: &str) -> Option<String> {
    corpus_index::index::history::source_snapshot(paths::index_root(corpus))
        .ok()
        .flatten()
}

/// A row's name as the receipt shows it.
fn row_name(row: &Value) -> String {
    row["name"]
        .as_str()
        .or(row["atom_id"].as_str())
        .unwrap_or("")
        .to_string()
}

/// The answer as kept: the word (or the refusal), why, each row's name with
/// the words it cites (quote, document, revision, currency, token), and the
/// source snapshot it was asked at. A query result is `out`, as
/// `ontology_query::query_value` gives it, before it is fitted to a reader.
pub(crate) fn snap(out: &Value, snapshot: Option<&str>) -> Value {
    let rows: Vec<Value> = out["rows"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| {
            let cites: Vec<Value> = r["cites"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|c| {
                    json!({
                        "quote": c["quote"], "doc": c["doc"], "revision": c["pin"]["revision"],
                        "pin_status": c["pin_status"], "token": c["token"],
                    })
                })
                .collect();
            json!({ "name": row_name(r), "cites": cites })
        })
        .collect();
    json!({
        "source_snapshot": snapshot,
        "answer": out["answer"],
        "refusal": out["refusal"],
        "why": if out["refusal"].is_string() { out["message"].clone() } else { out["answer_why"].clone() },
        "rows": rows,
    })
}

/// A run that could not be made: said, never shown as an answer.
fn not_run(why: &str, snapshot: Option<&str>) -> Value {
    json!({ "source_snapshot": snapshot, "error": why, "rows": [] })
}

/// The answer word of a kept answer, in plain words.
pub(crate) fn word(s: &Value) -> String {
    if let Some(e) = s["error"].as_str() {
        format!("could not be run ({e})")
    } else if let Some(r) = s["refusal"].as_str() {
        format!("refused ({r})")
    } else {
        s["answer"].as_str().unwrap_or("").to_string()
    }
}

/// The rows of a kept answer by name; a name met again is told apart by its
/// place among those of that name.
fn keyed(s: &Value) -> BTreeMap<String, &Value> {
    let mut out = BTreeMap::new();
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for r in s["rows"].as_array().into_iter().flatten() {
        let name = r["name"].as_str().unwrap_or("").to_string();
        let n = seen.entry(name.clone()).or_default();
        *n += 1;
        let key = if *n == 1 {
            name
        } else {
            format!("{name} #{n}")
        };
        out.insert(key, r);
    }
    out
}

/// What a row's citations say, without their tokens: a token names the
/// store's digest, which every reading of the graph changes, so a token alone
/// is no change to what the answer rests on.
fn cited_words(row: &Value) -> Vec<(String, String, String, String)> {
    let mut v: Vec<_> = row["cites"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| {
            let s = |k: &str| c[k].as_str().unwrap_or("").trim().to_string();
            (s("quote"), s("doc"), s("revision"), s("pin_status"))
        })
        .collect();
    v.sort();
    v
}

/// One kept answer beside another: the answer word before and now, the rows
/// added and removed, and the rows whose cited words (or their currency)
/// changed. `changed` is whether any of these differ.
pub(crate) fn diff(before: &Value, now: &Value) -> Value {
    let (b, n) = (keyed(before), keyed(now));
    let added: Vec<&Value> = n
        .iter()
        .filter(|(k, _)| !b.contains_key(*k))
        .map(|(_, r)| *r)
        .collect();
    let removed: Vec<&Value> = b
        .iter()
        .filter(|(k, _)| !n.contains_key(*k))
        .map(|(_, r)| *r)
        .collect();
    let cites: Vec<Value> = b
        .iter()
        .filter_map(|(k, rb)| {
            let rn = n.get(k)?;
            (cited_words(rb) != cited_words(rn))
                .then(|| json!({ "row": k, "before": rb["cites"], "now": rn["cites"] }))
        })
        .collect();
    let (wb, wn) = (word(before), word(now));
    let changed = wb != wn || !added.is_empty() || !removed.is_empty() || !cites.is_empty();
    json!({
        "changed": changed,
        "answer": { "before": wb, "now": wn },
        "rows_added": added,
        "rows_removed": removed,
        "cites_changed": cites,
    })
}

/// The latest answer of a kept question: its last run's, or as kept.
fn latest(entry: &Value) -> &Value {
    entry["runs"]
        .as_array()
        .and_then(|r| r.last())
        .map_or(&entry["kept"], |r| &r["answer"])
}

/// Keep `question` over `corpus`, answered by `query` as `out` (the result
/// `query_value` gave, before it was fitted). Returns the kept entry.
pub(crate) fn keep(
    corpus: &str,
    question: &str,
    query: &Value,
    matching: NameMatch,
    out: &Value,
    receipt_url: Option<&str>,
) -> Result<Value, String> {
    serde_json::from_value::<TypedQuery>(query.clone())
        .map_err(|e| format!("the query is not a typed query: {e}"))?;
    if out["refusal"].is_string() {
        return Err(format!(
            "the query was refused ({}), so there is no answer to keep",
            out["refusal"].as_str().unwrap_or_default()
        ));
    }
    let id = crate::door_access::random_hex(ID_BYTES)?;
    let now = now();
    let kept = snap(out, source_snapshot(corpus).as_deref());
    let entry = json!({
        "format": FORMAT,
        "id": id,
        "corpus": corpus,
        "question": question,
        "query": query,
        "name_match": name_match_word(matching),
        "kept_at": now,
        "receipt_url": receipt_url,
        "kept": kept,
        "runs": [],
        "seen": { "at": now, "answer": kept },
    });
    write(&dir(corpus), &id, &entry)?;
    Ok(entry)
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// Every kept question of `corpus`, oldest first. A file that is not one is
/// an error, named, never skipped.
pub(crate) fn list(corpus: &str) -> Result<Vec<Value>, String> {
    let d = dir(corpus);
    if !d.is_dir() {
        return Ok(Vec::new());
    }
    let mut files: Vec<PathBuf> = std::fs::read_dir(&d)
        .map_err(|e| format!("{}: {e}", d.display()))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    let mut out = Vec::new();
    for f in files {
        let text = std::fs::read_to_string(&f).map_err(|e| format!("{}: {e}", f.display()))?;
        let v: Value = serde_json::from_str(&text)
            .map_err(|e| format!("{} is not a kept question: {e}", f.display()))?;
        if v["format"] != FORMAT {
            return Err(format!("{} is not {FORMAT}", f.display()));
        }
        out.push(v);
    }
    out.sort_by(|a, b| {
        (a["kept_at"].as_str(), a["id"].as_str()).cmp(&(b["kept_at"].as_str(), b["id"].as_str()))
    });
    Ok(out)
}

/// Run every kept question of `corpus` again with its stored query, after
/// verb `after`, and record each result beside the one before. Returns one
/// line per question, and a last line on the graph when `after` changed the
/// documents but not the graph. A question that cannot be run is recorded as
/// such, never as an answer.
pub(crate) fn run_again(corpus: &str, after: &str, graph: &Graph) -> Result<Vec<String>, String> {
    let entries = list(corpus)?;
    if entries.is_empty() {
        return Ok(Vec::new());
    }
    let snapshot = source_snapshot(corpus);
    let graph = match graph {
        Graph::Read => {
            json!({ "read_again": true, "note": format!("the graph was read again by `{after}`") })
        }
        Graph::Behind(note) => json!({ "read_again": false, "note": note }),
        Graph::Unchanged => {
            json!({ "read_again": Value::Null, "note": format!("run by `{after}`; the graph is as it was") })
        }
    };
    let mut lines = Vec::new();
    let mut changed = 0usize;
    for mut entry in entries {
        let answer = match answer_now(corpus, &entry, snapshot.as_deref()) {
            Ok(a) => a,
            Err(why) => not_run(&why, snapshot.as_deref()),
        };
        let since = diff(latest(&entry), &answer);
        if since["changed"] == true {
            changed += 1;
        }
        lines.push(format!(
            "kept {corpus}: \"{}\": {}",
            entry["question"].as_str().unwrap_or_default(),
            summary(&since)
        ));
        let run = json!({
            "at": now(), "after": after, "source_snapshot": snapshot, "graph": graph,
            "answer": answer, "since_previous": since,
        });
        match entry["runs"].as_array_mut() {
            Some(runs) => runs.push(run),
            None => entry["runs"] = json!([run]),
        }
        let id = entry["id"].as_str().unwrap_or_default().to_string();
        write(&dir(corpus), &id, &entry)?;
    }
    lines.push(format!(
        "kept {corpus}: {} kept question(s) run again after `{after}`; {changed} answer(s) changed",
        lines.len()
    ));
    if graph["read_again"] == false {
        lines.push(format!(
            "kept {corpus}: {}",
            graph["note"].as_str().unwrap_or_default()
        ));
    }
    Ok(lines)
}

/// What a re-run after a verb that left the graph as it was must say.
fn stale_graph_note(corpus: &str, after: &str) -> String {
    crate::program::spell(&format!(
        "`{after}` changed the documents but not the graph, which still holds what was read before; a \
         kept answer may change again when it is read: run `ceek-enrich resolve {corpus}` (after `extract` \
         where a reader reads the record), and kept questions run again after it"
    ))
}

/// The kept question's answer now, from its stored query: no model.
fn answer_now(corpus: &str, entry: &Value, snapshot: Option<&str>) -> Result<Value, String> {
    let q: TypedQuery = serde_json::from_value(entry["query"].clone())
        .map_err(|e| format!("the kept query is not a typed query: {e}"))?;
    let matching = match entry["name_match"].as_str() {
        Some("exact") => NameMatch::Exact,
        _ => NameMatch::Loose,
    };
    let out = crate::ontology_query::query_value_asked(
        corpus,
        &q,
        entry["question"].as_str(),
        None,
        matching,
    )?;
    Ok(snap(&out, snapshot))
}

/// One line for a comparison: unchanged, or what changed.
pub(crate) fn summary(d: &Value) -> String {
    if d["changed"] != true {
        return format!(
            "unchanged ({})",
            d["answer"]["now"].as_str().unwrap_or_default()
        );
    }
    let mut parts = Vec::new();
    let (b, n) = (
        d["answer"]["before"].as_str().unwrap_or_default(),
        d["answer"]["now"].as_str().unwrap_or_default(),
    );
    if b != n {
        parts.push(format!("the answer was {b}, now {n}"));
    } else {
        parts.push(format!("still {n}"));
    }
    let count = |k: &str| d[k].as_array().map_or(0, Vec::len);
    if count("rows_added") > 0 {
        parts.push(format!("{} row(s) added", count("rows_added")));
    }
    if count("rows_removed") > 0 {
        parts.push(format!("{} row(s) removed", count("rows_removed")));
    }
    if count("cites_changed") > 0 {
        parts.push(format!(
            "the cited words of {} row(s) changed",
            count("cites_changed")
        ));
    }
    format!("CHANGED: {}", parts.join("; "))
}

/// The kept questions of `corpus` whose answer changed since the person last
/// looked: each with its question, the answer seen and the one now, and
/// what changed between them.
pub(crate) fn changed_since_seen(corpus: &str) -> Result<Vec<Value>, String> {
    Ok(list(corpus)?
        .into_iter()
        .filter_map(|e| {
            let d = diff(&e["seen"]["answer"], latest(&e));
            (d["changed"] == true).then(|| {
                let last = e["runs"].as_array().and_then(|r| r.last());
                json!({
                    "id": e["id"], "question": e["question"], "query": e["query"],
                    "seen_at": e["seen"]["at"],
                    "run_at": last.map(|r| r["at"].clone()),
                    "after": last.map(|r| r["after"].clone()),
                    "before": e["seen"]["answer"], "now": latest(&e), "changes": d,
                })
            })
        })
        .collect())
}

/// How many kept questions `corpus` has, and how many changed since the
/// person last looked. A store that cannot be read counts none, and says why.
pub(crate) fn counts(corpus: &str) -> Result<(usize, usize), String> {
    let all = list(corpus)?;
    let changed = all
        .iter()
        .filter(|e| diff(&e["seen"]["answer"], latest(e))["changed"] == true)
        .count();
    Ok((all.len(), changed))
}

/// The note on the graph when the last run of a kept question of `corpus`
/// came after a verb that changed the documents and not the graph.
pub(crate) fn graph_not_read_again(corpus: &str) -> Result<Option<String>, String> {
    Ok(list(corpus)?.iter().find_map(|e| {
        let last = e["runs"].as_array()?.last()?;
        (last["graph"]["read_again"] == false).then(|| {
            last["graph"]["note"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
    }))
}

/// Mark the kept answers named (every one when `ids` is empty) as seen: the
/// answer now becomes the one later runs are compared with. Returns how many
/// were marked; an id that names none is an error.
pub(crate) fn mark_seen(corpus: &str, ids: &[String]) -> Result<usize, String> {
    let entries = list(corpus)?;
    for id in ids {
        if !entries.iter().any(|e| e["id"] == id.as_str()) {
            return Err(format!("{corpus} keeps no question `{id}`"));
        }
    }
    let mut n = 0;
    for mut e in entries {
        let id = e["id"].as_str().unwrap_or_default().to_string();
        if !ids.is_empty() && !ids.contains(&id) {
            continue;
        }
        e["seen"] = json!({ "at": now(), "answer": latest(&e).clone() });
        write(&dir(corpus), &id, &e)?;
        n += 1;
    }
    Ok(n)
}

/// The changed kept answers as plain words: per question, the answer seen
/// and the one now, the rows added and removed, and the cited words that
/// changed.
pub(crate) fn render_changed(corpus: &str, changed: &[Value], graph: Option<&str>) -> String {
    let mut t = if changed.is_empty() {
        format!("None of your saved answers on {corpus} changed since you last looked.\n")
    } else {
        format!(
            "{} of your saved answers on {corpus} changed since you last looked.\n",
            changed.len()
        )
    };
    for c in changed {
        let d = &c["changes"];
        t.push_str(&format!(
            "\n**{}** (kept question `{}`)\n",
            c["question"].as_str().unwrap_or_default(),
            c["id"].as_str().unwrap_or_default()
        ));
        t.push_str(&format!(
            "- before: {}; now: {}{}\n",
            d["answer"]["before"].as_str().unwrap_or_default(),
            d["answer"]["now"].as_str().unwrap_or_default(),
            c["after"]
                .as_str()
                .map(|a| format!(" (run again after `{a}`)"))
                .unwrap_or_default()
        ));
        for (k, label) in [
            ("rows_added", "added"),
            ("rows_removed", "no longer in the answer"),
        ] {
            for r in d[k].as_array().into_iter().flatten() {
                let name = one_line(r["name"].as_str().unwrap_or_default());
                let cited = quotes(&r["cites"]);
                // A claim's row is named by its own words: said once.
                let name = if cited.starts_with(&format!(" \"{name}\"")) {
                    String::new()
                } else {
                    name
                };
                t.push_str(&format!("- {label}: {}\n", format!("{name}{cited}").trim()));
            }
        }
        for r in d["cites_changed"].as_array().into_iter().flatten() {
            t.push_str(&format!(
                "- {}: the words it cites were{}; now{}\n",
                one_line(r["row"].as_str().unwrap_or_default()),
                quotes(&r["before"]),
                quotes(&r["now"])
            ));
        }
    }
    if let Some(g) = graph {
        t.push_str(&format!("\nNote: {g}.\n"));
    }
    t
}

fn quotes(cites: &Value) -> String {
    let v: Vec<String> = cites
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| {
            let mut s = format!("\"{}\"", one_line(c["quote"].as_str().unwrap_or_default()));
            let mut at = Vec::new();
            if let Some(d) = c["doc"].as_str() {
                at.push(format!("in {d}"));
            }
            if let Some(r) = c["revision"].as_str() {
                at.push(format!("revision {r}"));
            }
            if let Some(p) = c["pin_status"].as_str().filter(|p| *p != "current") {
                at.push(p.to_string());
            }
            if !at.is_empty() {
                s.push_str(&format!(" ({})", at.join(", ")));
            }
            s
        })
        .collect();
    if v.is_empty() {
        String::new()
    } else {
        format!(" {}", v.join("; "))
    }
}

/// Words on one line: a quote's line breaks and runs of space folded.
fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Write `<dir>/<id>.json` whole or not at all.
fn write(dir: &Path, id: &str, entry: &Value) -> Result<(), String> {
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("`{id}` is not a kept question's id"));
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let tmp = dir.join(format!(".{id}.tmp"));
    let at = dir.join(format!("{id}.json"));
    let body = serde_json::to_string_pretty(entry).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, body).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, &at).map_err(|e| format!("{}: {e}", at.display()))
}

/// Run the kept questions of `corpus` after `after` and print what each
/// gave. `false` when they could not be read; each question that could not
/// be run is recorded as such and printed.
pub(crate) fn after(corpus: &str, after: &str) -> bool {
    after_with(corpus, after, &Graph::of(corpus, after))
}

/// [`after`], with what the verb did to the graph said by the verb.
pub(crate) fn after_with(corpus: &str, after: &str, graph: &Graph) -> bool {
    match run_again(corpus, after, graph) {
        Ok(lines) => {
            for l in lines {
                println!("  {l}");
            }
            true
        }
        Err(e) => {
            eprintln!("error: the kept questions of {corpus} were not run again: {e}");
            false
        }
    }
}

/// `ceek-enrich keep ...`.
pub fn run_keep(args: &[String]) -> i32 {
    let mut corpus = None;
    let mut question = None;
    let mut query = None;
    let mut file = None;
    let mut matching = NameMatch::Loose;
    let mut as_json = false;
    let mut i = 0;
    while i < args.len() {
        let v = args.get(i + 1).map(String::as_str);
        match (args[i].as_str(), v) {
            ("--json", _) => {
                as_json = true;
                i += 1;
                continue;
            }
            ("--question", Some(v)) => question = Some(v.to_string()),
            ("--query", Some(v)) => query = Some(v.to_string()),
            ("--file", Some(v)) => file = Some(v.to_string()),
            ("--name-match", Some(v)) => match crate::ontology_query::name_match(v) {
                Ok(m) => matching = m,
                Err(e) => {
                    eprintln!("error: {e}");
                    return 2;
                }
            },
            (other, _) if corpus.is_none() && !other.starts_with("--") => {
                corpus = Some(other.to_string());
                i += 1;
                continue;
            }
            _ => {
                eprintln!("{USAGE}");
                return 2;
            }
        }
        i += 2;
    }
    let text = match (query, file) {
        (Some(q), None) => q,
        (None, Some(f)) => match std::fs::read_to_string(&f) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("error: {f}: {e}");
                return 1;
            }
        },
        _ => {
            eprintln!("{USAGE}");
            return 2;
        }
    };
    let (Some(corpus), Some(question)) = (corpus, question) else {
        eprintln!("{USAGE}");
        return 2;
    };
    let result = (|| -> Result<Value, String> {
        let query: Value =
            serde_json::from_str(&text).map_err(|e| format!("the query is not JSON: {e}"))?;
        let q: TypedQuery = serde_json::from_value(query.clone())
            .map_err(|e| format!("the query is not a typed query: {e}"))?;
        let out =
            crate::ontology_query::query_value_asked(&corpus, &q, Some(&question), None, matching)?;
        keep(&corpus, &question, &query, matching, &out, None)
    })();
    match result {
        Ok(entry) => {
            if as_json {
                println!("{entry}");
            } else {
                println!(
                    "kept {corpus}: \"{question}\" as `{}`: {} ({} row(s)); it runs again after every update of the record",
                    entry["id"].as_str().unwrap_or_default(),
                    word(&entry["kept"]),
                    entry["kept"]["rows"].as_array().map_or(0, Vec::len)
                );
            }
            0
        }
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

/// `ceek-enrich kept list|changed|seen|run|forget <corpus> ...`.
pub fn run_kept(args: &[String]) -> i32 {
    let as_json = args.iter().any(|a| a == "--json");
    let rest: Vec<&str> = args
        .iter()
        .map(String::as_str)
        .filter(|a| *a != "--json")
        .collect();
    let Some((verb, [corpus, ids @ ..])) = rest.split_first() else {
        eprintln!("{USAGE}");
        return 2;
    };
    let ids: Vec<String> = ids.iter().map(|s| s.to_string()).collect();
    let done = match *verb {
        "list" if ids.is_empty() => list(corpus).map(|all| {
            if as_json {
                println!("{}", Value::Array(all));
            } else if all.is_empty() {
                println!("{corpus} keeps no questions");
            } else {
                for e in &all {
                    let d = diff(&e["seen"]["answer"], latest(e));
                    println!(
                        "{}  \"{}\": {}{}",
                        e["id"].as_str().unwrap_or_default(),
                        e["question"].as_str().unwrap_or_default(),
                        word(latest(e)),
                        if d["changed"] == true {
                            " (changed since you last looked)"
                        } else {
                            ""
                        }
                    );
                }
            }
        }),
        "changed" if ids.is_empty() => changed_since_seen(corpus).and_then(|c| {
            let graph = graph_not_read_again(corpus)?;
            if as_json {
                println!(
                    "{}",
                    json!({ "corpus": corpus, "changed": c, "graph_not_read_again": graph })
                );
            } else {
                print!("{}", render_changed(corpus, &c, graph.as_deref()));
            }
            Ok(())
        }),
        "seen" => {
            mark_seen(corpus, &ids).map(|n| println!("{n} kept answer(s) of {corpus} marked seen"))
        }
        "run" if ids.is_empty() => run_again(corpus, "kept run", &Graph::Unchanged).map(|lines| {
            if lines.is_empty() {
                println!("{corpus} keeps no questions");
            }
            for l in lines {
                println!("{l}");
            }
        }),
        "forget" if ids.len() == 1 => {
            let id = &ids[0];
            let at = dir(corpus).join(format!("{id}.json"));
            if !id.bytes().all(|b| b.is_ascii_hexdigit()) || !at.is_file() {
                Err(format!("{corpus} keeps no question `{id}`"))
            } else {
                std::fs::remove_file(&at)
                    .map_err(|e| format!("{}: {e}", at.display()))
                    .map(|()| println!("forgot {corpus} kept question {id}"))
            }
        }
        _ => {
            eprintln!("{USAGE}");
            return 2;
        }
    };
    match done {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(word: &str, rows: &[(&str, &str, &str)]) -> Value {
        let rows: Vec<Value> = rows
            .iter()
            .map(|(name, quote, status)| {
                json!({ "name": name, "cites": [{ "quote": quote, "doc": "d", "pin_status": status, "token": format!("cite:{name}") }] })
            })
            .collect();
        json!({ "answer": word, "rows": rows })
    }

    #[test]
    fn the_same_answer_with_new_tokens_is_unchanged() {
        let a = answer("stated", &[("x", "int timeout = 5;", "current")]);
        let mut b = a.clone();
        b["rows"][0]["cites"][0]["token"] = json!("cite:other-digest");
        assert_eq!(diff(&a, &b)["changed"], false);
    }

    #[test]
    fn a_changed_word_row_or_quote_is_a_change_and_says_which() {
        let a = answer("stated", &[("x", "int timeout = 5;", "current")]);
        let words = diff(&a, &answer("searched, not found", &[]));
        assert_eq!(words["changed"], true);
        assert_eq!(words["answer"]["before"], "stated");
        assert_eq!(words["rows_removed"][0]["name"], "x");
        let quote = diff(
            &a,
            &answer("stated", &[("x", "int timeout = 30;", "current")]),
        );
        assert_eq!(quote["changed"], true);
        assert_eq!(quote["cites_changed"][0]["row"], "x");
        assert_eq!(quote["rows_added"], json!([]));
        // The same words no longer from the current source: a change.
        let stale = diff(
            &a,
            &answer(
                "stated",
                &[("x", "int timeout = 5;", "not the current source")],
            ),
        );
        assert_eq!(stale["changed"], true);
        let added = diff(
            &a,
            &answer(
                "stated",
                &[("x", "int timeout = 5;", "current"), ("y", "q", "current")],
            ),
        );
        assert_eq!(added["rows_added"][0]["name"], "y");
        assert!(summary(&added).contains("1 row(s) added"));
    }

    #[test]
    fn a_run_that_could_not_be_made_is_never_shown_as_an_answer() {
        let a = answer("stated", &[("x", "q", "current")]);
        let d = diff(&a, &not_run("no atlas", None));
        assert_eq!(d["changed"], true);
        assert_eq!(d["answer"]["now"], "could not be run (no atlas)");
    }
}
