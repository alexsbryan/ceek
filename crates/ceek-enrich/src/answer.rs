// SPDX-License-Identifier: AGPL-3.0-or-later
//! The answer record and its checker (promise 6, a stranger's audit). The
//! operator took both acts on 2026-11-24 (EVIDENCE_BARS.md section 9: "an
//! answer record in the engine" and "a verb that checks an answer").
//!
//! - `ceek-enrich answer <corpus> --question <text> --text <answer.txt>
//!   [--query <query.json>] [--out <file>]` writes one record, `cec-answer/1`:
//!   the question, the typed query and the rows it returned (when given), the
//!   snapshot the answer was written against, and the answer's sentences,
//!   each with the citations it carries.
//! - `ceek-enrich verify <answer.json> <package> [--json]` checks a record
//!   against a published package (`ceek-enrich publish`) and nothing else: no
//!   store, no model, no network. It exits 0 when it found no fault, 3 when
//!   it found one, 1 on an error.
//!
//! A citation is written in the answer's text as `[cite:<corpus>:atlas:<atoms
//! sha256>:<claim>]` (a current finding, the token the record bundle issues)
//! or `[cite:<corpus>:archive:<archive>:<claim>]` (an archived one), and may
//! state what it cites: `|rev=<revision>` and `|span=<start>-<end>` (code
//! points). A citation standing alone after a sentence's full stop belongs to
//! that sentence.
//!
//! The faults the checker names, each a closed word:
//! - `uncited`: a sentence carries no citation;
//! - `token never issued`: the token's corpus, records-store digest
//!   (the manifest's `atlas.atoms_sha256`) or archive, or its claim, is not in
//!   the package;
//! - `cites an archived revision`: the token opens a claim of an archive, not
//!   of the current records;
//! - `wrong span`: the span the citation states is not the claim's pinned
//!   span, or the pinned span of the stored text is not the claim's quote;
//! - `wrong revision`: the revision the citation states is not the one the
//!   claim was read at;
//! - `cannot be reopened`: the claim has no span, or its text is not in the
//!   package.
//!
//! A token may name a table relation (a relation a table row made) as well as
//! a claim, the operator's act of 2026-11-28: its span is its row, opened in
//! the package's `tables/` (`publish` writes them), at the pinned row while the
//! table is the pinned bytes and else wherever the pinned row's content
//! stands (`check_table_relation`; VERIFY_SPEC.md, "table relations").
//!
//! A token may name a derived claim (a bench's side, spec/ONTOLOGY.md 4.3),
//! whose pin is its receipt set, `receipts` (ledger row 50 (2a)): no words of
//! its own stand anywhere, so each receipt is opened in its place, and must be
//! a claim of the same family whose own span reopens to its quote. A receipt
//! missing from the package or with no span of its own is `cannot be
//! reopened`, one whose span holds other words `wrong span`; each receipt's
//! fault is shown beside it (`check_receipts`; VERIFY_SPEC.md, "derived
//! claims").
//!
//! A token may name a passage of a document's text, with no claim:
//! `[cite:<corpus>:text:<text sha256>:<start>-<end>]` (code points), the
//! token the door's `documents` and `read` put on each passage they return
//! (the operator's Addition of 2026-12-10, with those two tools). No claim
//! states its words, so what the sentence quotes is what is checked: each
//! phrase it puts in double quotes must stand in the span, else `wrong span`
//! (`check_passage`; VERIFY_SPEC.md, "passages").
//!
//! Whether a sentence follows from its span is not judged: the checker
//! prints the two side by side (EVIDENCE_BARS.md, promise 6).

use std::collections::{HashMap, HashSet};
use std::path::Path;

use corpus_engine::enrichment::atlas::resolution_rules::{PIN_ATTRIBUTE, RECEIPTS_PIN_KEY};
use corpus_engine::enrichment::atlas::resolution_tables::{TableNow, row_sha256};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sovereign_enrichment_catalog::paths;

pub const FORMAT: &str = "cec-answer/1";
pub const EXIT_FAULTS: i32 = 3;

const ANSWER_USAGE: &str = "usage: ceek-enrich answer <corpus> --question <text> --text <answer.txt> [--query <query.json>] [--out <file>]";
const VERIFY_USAGE: &str = "usage: ceek-enrich verify <answer.json> <package> [--json]";

/// One citation as written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Citation {
    pub token: String,
    pub corpus: String,
    pub kind: String,
    pub digest: String,
    pub claim: String,
    pub revision: Option<String>,
    pub span: Option<(u64, u64)>,
}

fn parse_citation(inner: &str) -> Option<Citation> {
    let mut parts = inner.split('|');
    let token = parts.next()?.trim().to_string();
    let fields: Vec<&str> = token.split(':').collect();
    let [cite, corpus, kind, digest, claim] = fields.as_slice() else {
        return None;
    };
    if *cite != "cite" || !matches!(*kind, "atlas" | "archive" | "text") {
        return None;
    }
    let (mut revision, mut span) = (None, None);
    for p in parts {
        let p = p.trim();
        if let Some(r) = p.strip_prefix("rev=") {
            revision = Some(r.to_string());
        } else if let Some(s) = p.strip_prefix("span=") {
            let (a, b) = s.split_once('-')?;
            span = Some((a.trim().parse().ok()?, b.trim().parse().ok()?));
        }
    }
    Some(Citation {
        token: token.clone(),
        corpus: corpus.to_string(),
        kind: kind.to_string(),
        digest: digest.to_string(),
        claim: claim.to_string(),
        revision,
        span,
    })
}

/// The answer's sentences, each with its citations and its words less them.
pub fn sentences(text: &str) -> Vec<(String, Vec<Citation>)> {
    // Split after . ! ? followed by whitespace; the citations are pulled out
    // of each piece, and a piece that is only citations joins the one before.
    // A full stop inside a double-quoted passage does not end the sentence:
    // "Apple, Google ... and Tesla. Let's raise taxes on them." [cite] is one
    // quote held by one citation, and split it left its first half uncited
    // (Q4 through the door, 2026-12-10). A quote left open for
    // QUOTE_RUN characters is read as a stray mark, and splitting resumes.
    const QUOTE_RUN: usize = 600;
    let mut pieces: Vec<String> = Vec::new();
    let mut cur = String::new();
    let chars: Vec<char> = text.chars().collect();
    let mut open_at: Option<usize> = None;
    let mut i = 0;
    while i < chars.len() {
        cur.push(chars[i]);
        match (chars[i], open_at) {
            ('"', Some(_)) | ('\u{201D}', _) => open_at = None,
            ('"' | '\u{201C}', None) => open_at = Some(i),
            _ => {}
        }
        if open_at.is_some_and(|at| i - at > QUOTE_RUN) {
            open_at = None;
        }
        // A sentence ends at . ! ? before whitespace, or at the quote mark
        // that closes right after one (`... on them."`).
        let closes_after_stop = matches!(chars[i], '"' | '\u{201D}')
            && i > 0
            && matches!(chars[i - 1], '.' | '!' | '?');
        // A full stop after one capital letter that begins a word is a
        // name's initial ("Andrew S. Gordon", "W. V. O. Quine"): split there,
        // "Andrew S." was a sentence with no citation and its answer was
        // faulted `uncited` (the SEP gate, 2026-12-18, 2 of 20 tokens).
        let initial = chars[i] == '.'
            && i > 0
            && chars[i - 1].is_uppercase()
            && (i == 1 || !chars[i - 2].is_alphanumeric());
        if (matches!(chars[i], '.' | '!' | '?') || closes_after_stop)
            && chars.get(i + 1).is_some_and(|c| c.is_whitespace())
            && !cur.ends_with("..")
            && !initial
            && open_at.is_none()
        {
            pieces.push(std::mem::take(&mut cur));
        }
        i += 1;
    }
    if !cur.trim().is_empty() {
        pieces.push(cur);
    }
    let mut out: Vec<(String, Vec<Citation>)> = Vec::new();
    for piece in pieces {
        let mut words = String::new();
        let mut cites = Vec::new();
        let mut rest = piece.as_str();
        while let Some(open) = rest.find("[cite:") {
            words.push_str(&rest[..open]);
            let after = &rest[open + 1..];
            match after.find(']') {
                Some(close) => {
                    if let Some(c) = parse_citation(&after[..close]) {
                        // A citation before any of this piece's words follows
                        // the sentence before's full stop: it is that one's.
                        let leading = words.trim().is_empty();
                        match out.last_mut() {
                            Some(last) if leading => last.1.push(c),
                            _ => cites.push(c),
                        }
                    } else {
                        words.push_str(&rest[open..open + 1 + close + 1]);
                    }
                    rest = &after[close + 1..];
                }
                None => {
                    words.push_str(&rest[open..]);
                    rest = "";
                }
            }
        }
        words.push_str(rest);
        let mut words = words.split_whitespace().collect::<Vec<_>>().join(" ");
        // The space a removed citation left before the punctuation it preceded.
        for p in [" .", " ,", " ;", " :", " !", " ?"] {
            words = words.replace(p, &p[1..]);
        }
        let bare = words.trim_matches(|c: char| c.is_ascii_punctuation() || c.is_whitespace());
        match out.last_mut() {
            Some(last) if bare.is_empty() => last.1.extend(cites),
            _ if bare.is_empty() && cites.is_empty() => {}
            _ => out.push((words, cites)),
        }
    }
    out
}

fn arg<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

/// `ceek-enrich answer`.
pub fn record(args: &[String]) -> i32 {
    let corpus = args.first().filter(|a| !a.starts_with("--"));
    let (Some(corpus), Some(question), Some(text_file)) =
        (corpus, arg(args, "--question"), arg(args, "--text"))
    else {
        eprintln!("{ANSWER_USAGE}");
        return 2;
    };
    match build_record(corpus, question, text_file, arg(args, "--query")) {
        Ok(rec) => {
            let body = serde_json::to_string_pretty(&rec).unwrap_or_default();
            match arg(args, "--out") {
                Some(out) => {
                    if let Err(e) = std::fs::write(out, body + "\n") {
                        eprintln!("error: {out}: {e}");
                        return 1;
                    }
                    println!("  answer record: {out}");
                }
                None => println!("{body}"),
            }
            0
        }
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

fn build_record(
    corpus: &str,
    question: &str,
    text_file: &str,
    query_file: Option<&str>,
) -> Result<Value, String> {
    let text = std::fs::read_to_string(text_file).map_err(|e| format!("{text_file}: {e}"))?;
    let query = match query_file {
        None => None,
        Some(f) => {
            let q_text = std::fs::read_to_string(f).map_err(|e| format!("{f}: {e}"))?;
            Some(serde_json::from_str::<Value>(&q_text).map_err(|e| format!("{f}: {e}"))?)
        }
    };
    record_value(corpus, question, &text, query.as_ref())
}

/// The `cec-answer/1` record of `text`, an answer to `question` over
/// `corpus`'s installed store, with the typed query it was written from and
/// that query's rows when `query` is given. Why a value: `answer` writes it
/// to a file and the MCP door's `check` verifies it in place (`mcp.rs`), one
/// record either way.
pub fn record_value(
    corpus: &str,
    question: &str,
    text: &str,
    query: Option<&Value>,
) -> Result<Value, String> {
    let root = paths::index_root(corpus);
    let atlas = root.join("atlas");
    // A record with no graph has no records store; an answer citing only
    // passages of its text is still recorded and checked, with no digest.
    let atoms_sha256 = match std::fs::read(atlas.join("atoms.json")) {
        Ok(bytes) => Some(format!("{:x}", Sha256::digest(&bytes))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && query.is_none() => None,
        Err(e) => return Err(format!("{}: {e}", atlas.join("atoms.json").display())),
    };
    let source = corpus_index::index::history::source_snapshot(&root).map_err(|e| e.to_string())?;
    let (query, rows) = match query {
        None => (Value::Null, Value::Null),
        Some(q_value) => {
            let q: corpus_engine::atlas_traversal::typed::TypedQuery =
                serde_json::from_value(q_value.clone())
                    .map_err(|e| format!("not a typed query: {e}"))?;
            let (atoms, edges, policies) = corpus_engine_atlas_reader::bundle::read_atlas(&atlas)?;
            let (out, _) =
                crate::ontology_query::run_reached(&q, &atoms, &edges, policies.as_ref());
            (q_value.clone(), out["rows"].clone())
        }
    };
    let sentences: Vec<Value> = sentences(text)
        .into_iter()
        .map(|(words, cites)| {
            json!({
                "text": words,
                "citations": cites.iter().map(|c| json!({
                    "token": c.token,
                    "revision": c.revision,
                    "span": c.span.map(|(s, e)| json!([s, e])),
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    Ok(json!({
        "format": FORMAT,
        "corpus": corpus,
        "question": question,
        "query": query,
        "rows": rows,
        "snapshot": { "atoms_sha256": atoms_sha256, "source": source },
        "sentences": sentences,
    }))
}

/// What a package holds for checking: its corpus, the digest of the records
/// store it serves, the claims of its current family and of each archive, and
/// every text it carries by name.
struct Package {
    corpus: String,
    atoms_sha256: Option<String>,
    current: HashMap<String, Value>,
    archives: HashMap<String, HashMap<String, Value>>,
    texts: HashMap<String, String>,
    /// The tables the package carries (`tables/<table>`), by name; for a
    /// corpus index, the tables its current relations' pins name.
    tables: HashMap<String, TableNow>,
    /// Each document row's record (its metadata), current and revised, by
    /// its record sha256: what a field relation's pin reopens
    /// (spec/ONTOLOGY.md 4.13).
    records: HashMap<String, Value>,
    /// Every record that can hold a claim, by id: what `wrong holder` reads a
    /// sentence for (VERIFY_SPEC.md fault 7).
    holders: HashMap<String, Holder>,
}

/// A record a claim can be held by (its `subject`): its type, its name, and
/// every name a sentence may call it by.
struct Holder {
    kind: String,
    name: String,
    names: Vec<String>,
}

/// An entity as a holder: its canonical name, its aliases, and, for a name of
/// several words whose last is capitalised and three letters or more, that
/// last word alone ("Searle" for "John Searle"), as prose names a person.
fn holder_of(atom: &Value) -> Option<(String, Holder)> {
    if atom["atom_type"] != "Entity" {
        return None;
    }
    let d = &atom["data"];
    let id = d["id"].as_str()?;
    let name = d["canonical_name"].as_str()?.trim().to_string();
    let kind = match &d["entity_type"] {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    let mut names = vec![name.clone()];
    names.extend(
        d["aliases"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|a| a.trim().to_string()),
    );
    let words: Vec<&str> = name.split_whitespace().collect();
    if let [_, .., last] = words.as_slice() {
        if last.chars().count() >= 3 && last.chars().next().is_some_and(char::is_uppercase) {
            names.push(last.to_string());
        }
    }
    names.retain(|n| !n.is_empty());
    names.sort();
    names.dedup();
    Some((id.to_string(), Holder { kind, name, names }))
}

/// Whether `name` stands in `text` as a whole word or words: the characters
/// beside it are not letters or digits. Case counts, as names are capitalised.
fn names_in(text: &str, name: &str) -> bool {
    text.match_indices(name).any(|(i, _)| {
        let before = text[..i].chars().next_back();
        let after = text[i + name.len()..].chars().next();
        !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
    })
}

/// A family's claims by id. A claim id names one claim in a family
/// (VERIFY_SPEC.md); a family holding one id twice is two families written
/// together, and is refused rather than read by whichever row comes last
/// (EVIDENCE_LEDGER rung 9: an archived family beside the current one, four
/// ids naming different claims).
fn claims_of(
    layer: &corpus_index::index::OntologyLayer,
    what: &str,
) -> Result<HashMap<String, Value>, String> {
    let mut out = HashMap::new();
    for v in layer
        .rows
        .iter()
        .filter(|r| r.record_type == "atom")
        .filter_map(|r| serde_json::from_str::<Value>(&r.payload).ok())
        .filter(citable)
    {
        let Some(id) = v["data"]["id"].as_str() else {
            continue;
        };
        if out.insert(id.to_string(), v["data"].clone()).is_some() {
            return Err(format!(
                "{what} holds record id {id} twice: it is not one family, and is refused"
            ));
        }
    }
    Ok(out)
}

/// What a token can name: a claim, or a relation a table row made (its pin
/// names a table; VERIFY_SPEC.md, "table relations") or a document's field
/// states (its pin names the field; spec/ONTOLOGY.md 4.13).
fn citable(atom: &Value) -> bool {
    let pin = &atom["data"]["attributes"][PIN_ATTRIBUTE];
    atom["atom_type"] == "Claim"
        || (atom["atom_type"] == "Relation"
            && (pin["table"].is_string() || pin["field"].is_string()))
}

/// Which archives [`open_package`] reads.
enum Archives<'a> {
    /// Every archive the package holds.
    #[cfg(test)]
    All,
    /// Only these archive ids: the ones an answer's `archive` tokens name.
    /// Why: an archive's claims are read only to open a token bound to it, and
    /// every refresh adds an archive. Reading all of them made `verify` grow by
    /// about 4 s for each archived snapshot (rung 12's live harness,
    /// 2026-12-01: about 20 s at 2 archives and 190 s at 44, for answers
    /// citing none).
    Named(&'a HashSet<String>),
}

/// A published package (`cec-manifest.json`), or a corpus index itself (its
/// `_corpus_meta.json` and records store), which has the same layout: the
/// current claims are then the records store's, by its own digest.
fn open_package(dir: &Path, wanted: Archives) -> Result<Package, String> {
    let mut holders = HashMap::new();
    let mut hold = |atoms: &mut dyn Iterator<Item = Value>| {
        for (id, h) in atoms.filter_map(|a| holder_of(&a)) {
            holders.entry(id).or_insert(h);
        }
    };
    let layer_atoms = |l: &corpus_index::index::OntologyLayer| -> Vec<Value> {
        l.rows
            .iter()
            .filter(|r| r.record_type == "atom")
            .filter_map(|r| serde_json::from_str::<Value>(&r.payload).ok())
            .collect()
    };
    let (corpus, atoms_sha256, current) = if dir.join("cec-manifest.json").is_file() {
        let manifest: Value = std::fs::read(dir.join("cec-manifest.json"))
            .map_err(|e| format!("{}: {e}", dir.join("cec-manifest.json").display()))
            .and_then(|b| {
                serde_json::from_slice(&b).map_err(|e| format!("cec-manifest.json: {e}"))
            })?;
        let corpus = manifest["corpus_id"]
            .as_str()
            .ok_or("the manifest names no corpus_id")?
            .to_string();
        let digest = manifest["atlas"]["atoms_sha256"]
            .as_str()
            .map(str::to_string);
        let layer =
            corpus_index::index::read_ontology_layer(dir, "atlas").map_err(|e| e.to_string())?;
        if let Some(l) = &layer {
            hold(&mut layer_atoms(l).into_iter());
        }
        let current = layer
            .map(|l| claims_of(&l, "the package's ontology/atlas"))
            .transpose()?
            .unwrap_or_default();
        (corpus, digest, current)
    } else if dir.join("_corpus_meta.json").is_file() {
        let meta: Value = std::fs::read(dir.join("_corpus_meta.json"))
            .map_err(|e| e.to_string())
            .and_then(|b| serde_json::from_slice(&b).map_err(|e| e.to_string()))?;
        let corpus = meta["corpus_id"]
            .as_str()
            .ok_or("_corpus_meta.json names no corpus_id")?
            .to_string();
        let atoms = dir.join("atlas").join("atoms.json");
        let (digest, current) = match std::fs::read(&atoms) {
            Ok(bytes) => {
                let v: Value = serde_json::from_slice(&bytes)
                    .map_err(|e| format!("{}: {e}", atoms.display()))?;
                hold(&mut v["atoms"].as_array().into_iter().flatten().cloned());
                let current = v["atoms"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|a| citable(a))
                    .filter_map(|a| {
                        Some((a["data"]["id"].as_str()?.to_string(), a["data"].clone()))
                    })
                    .collect();
                (Some(format!("{:x}", Sha256::digest(&bytes))), current)
            }
            Err(_) => (None, HashMap::new()),
        };
        (corpus, digest, current)
    } else {
        return Err(format!(
            "{} is neither a published package (cec-manifest.json) nor a corpus index (_corpus_meta.json)",
            dir.display()
        ));
    };
    let mut archives = HashMap::new();
    for id in corpus_index::index::history::archive_ids(dir).map_err(|e| e.to_string())? {
        let read = match &wanted {
            #[cfg(test)]
            Archives::All => true,
            Archives::Named(ids) => ids.contains(&id.archive),
        };
        if id.family != "atlas" || !read {
            continue;
        }
        if let Some(layer) =
            corpus_index::index::history::archived_family(dir, &id).map_err(|e| e.to_string())?
        {
            let claims = claims_of(&layer, &format!("archive {}", id.archive))?;
            hold(&mut layer_atoms(&layer).into_iter());
            archives.insert(id.archive.clone(), claims);
        }
    }
    let mut texts = HashMap::new();
    let mut records = HashMap::new();
    for root in [dir.to_path_buf(), corpus_index::index::revisions_dir(dir)] {
        corpus_index::index::for_each_document_row(&root, |row| {
            texts.insert(row.text_sha256.to_hex(), row.text.clone());
            let record = row
                .metadata
                .as_deref()
                .and_then(|m| serde_json::from_str::<Value>(m).ok())
                .unwrap_or(Value::Null);
            records.insert(
                corpus_index::index::history::record_sha256(row.metadata.as_deref()),
                record,
            );
            Ok(())
        })
        .map_err(|e| e.to_string())?;
    }
    let mut tables = HashMap::new();
    let carried = dir.join(corpus_engine::publish::TABLES_DIRNAME);
    if carried.is_dir() {
        for entry in
            std::fs::read_dir(&carried).map_err(|e| format!("{}: {e}", carried.display()))?
        {
            let path = entry.map_err(|e| e.to_string())?.path();
            let Some(name) = path
                .file_name()
                .and_then(|n| n.to_str())
                .map(str::to_string)
            else {
                continue;
            };
            tables.insert(name, TableNow::read(&path.to_string_lossy())?);
        }
    } else {
        for record in current.values() {
            let pin = &record["attributes"][PIN_ATTRIBUTE];
            if let (Some(name), Some(path)) = (pin["table"].as_str(), pin["path"].as_str()) {
                if !tables.contains_key(name) {
                    if let Ok(t) = TableNow::read(path) {
                        tables.insert(name.to_string(), t);
                    }
                }
            }
        }
    }
    Ok(Package {
        corpus,
        atoms_sha256,
        current,
        archives,
        texts,
        tables,
        records,
        holders,
    })
}

fn fold(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A claim's own span reopened in the package's texts: its pinned span, the
/// words there, and the fault, if any (`cannot be reopened` with no span or no
/// text, `wrong span` when the words there are not its quote).
fn reopen_span(
    pkg: &Package,
    claim: &Value,
) -> (Option<(u64, u64)>, Option<String>, Option<&'static str>) {
    let pin = &claim["attributes"][PIN_ATTRIBUTE];
    let quote = claim["quotable_excerpt"].as_str().unwrap_or_default();
    let pinned_span = match (pin["start"].as_u64(), pin["end"].as_u64()) {
        (Some(s), Some(e)) => Some((s, e)),
        _ => None,
    };
    let text = pin["text_sha256"].as_str().and_then(|t| pkg.texts.get(t));
    match (pinned_span, text) {
        (Some((s, e)), Some(t)) => {
            let span: String = t
                .chars()
                .skip(s as usize)
                .take(e.saturating_sub(s) as usize)
                .collect();
            let fault = (fold(&span) != fold(quote)).then_some("wrong span");
            (pinned_span, Some(span), fault)
        }
        _ => (pinned_span, None, Some("cannot be reopened")),
    }
}

/// The phrases a sentence puts in double quotes (straight or curly), each
/// split at an ellipsis into the pieces that must stand in order. An
/// unmatched quote mark opens nothing.
fn quoted_phrases(sentence: &str) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    let mut open: Option<String> = None;
    for ch in sentence.chars() {
        match (ch, open.as_mut()) {
            ('"' | '\u{201C}' | '\u{201D}', Some(buf)) if ch != '\u{201C}' => {
                let pieces: Vec<String> = buf
                    .replace('\u{2026}', "...")
                    .split("...")
                    .map(fold)
                    .filter(|p| p.chars().any(char::is_alphanumeric))
                    .collect();
                if !pieces.is_empty() {
                    out.push(pieces);
                }
                open = None;
            }
            ('"' | '\u{201C}', None) => open = Some(String::new()),
            (_, Some(buf)) => buf.push(ch),
            _ => {}
        }
    }
    out
}

/// Straight apostrophes and quote marks for curly ones, whitespace folded
/// and case folded: the text's typography is not what a quote is checked
/// for, and a quote's first word is capitalised to fit the sentence it is in.
fn plain(s: &str) -> String {
    fold(
        &s.replace(['\u{2018}', '\u{2019}'], "'")
            .replace(['\u{201C}', '\u{201D}'], "\""),
    )
    .to_lowercase()
}

/// A passage's citation (VERIFY_SPEC.md, "passages"): the token names a text
/// by its sha256 and a span of it, and no claim. The span is opened in the
/// package's texts; each phrase `sentence` quotes must stand in it (its
/// pieces in order, across an ellipsis), else `wrong span`. A text the
/// package does not hold, or a span past its end, is `cannot be reopened`. A
/// stated span must be the token's own; a passage has no revision, so a
/// stated one is `wrong revision`.
fn check_passage(pkg: &Package, c: &Citation, sentence: &str) -> (Vec<String>, Value) {
    let span = c
        .claim
        .split_once('-')
        .and_then(|(a, b)| Some((a.parse::<u64>().ok()?, b.parse::<u64>().ok()?)))
        .filter(|(a, b)| a < b);
    let well_formed =
        (16..=64).contains(&c.digest.len()) && c.digest.chars().all(|h| h.is_ascii_hexdigit());
    let (Some((s, e)), true, true) = (span, well_formed, c.corpus == pkg.corpus) else {
        return (
            vec!["token never issued".to_string()],
            json!({ "token": c.token }),
        );
    };
    let mut faults = Vec::new();
    // The text whose sha256 is the token's digest or, for a shorter one, the
    // one text whose sha256 starts with it; a prefix two texts share opens none.
    let text = pkg.texts.get(&c.digest).or_else(|| {
        let mut hits = pkg
            .texts
            .iter()
            .filter(|(k, _)| k.starts_with(c.digest.as_str()));
        match (hits.next(), hits.next()) {
            (Some((_, t)), None) => Some(t),
            _ => None,
        }
    });
    let opened: Option<String> = text.and_then(|t| {
        let words: String = t.chars().skip(s as usize).take((e - s) as usize).collect();
        (words.chars().count() as u64 == e - s).then_some(words)
    });
    let mut quotes = Vec::new();
    match &opened {
        None => faults.push("cannot be reopened".to_string()),
        Some(words) => {
            let hay = plain(words);
            for pieces in quoted_phrases(sentence) {
                let mut at = 0usize;
                let found = pieces.iter().all(|p| match hay[at..].find(&plain(p)) {
                    Some(i) => {
                        at += i + plain(p).len();
                        true
                    }
                    None => false,
                });
                if !found {
                    faults.push("wrong span".to_string());
                }
                quotes.push(json!({ "quote": pieces.join(" ... "), "in_span": found }));
            }
        }
    }
    if c.span.is_some_and(|stated| stated != (s, e)) {
        faults.push("wrong span".to_string());
    }
    if c.revision.is_some() {
        faults.push("wrong revision".to_string());
    }
    faults.sort();
    faults.dedup();
    (
        faults,
        json!({
            "token": c.token,
            "claim": Value::Null,
            "document": c.digest,
            "span": [s, e],
            "opened": opened,
            "quotes": quotes,
        }),
    )
}

/// The faults of one citation, and what it opened. A passage's words are
/// checked against the sentence that cites them, so `sentence` is read only
/// for a `text` token.
/// The family an issued `atlas` or `archive` token opens (the current records,
/// or one archive; a derived claim's receipts are claims of the same family)
/// and the record it names there.
fn cited<'a>(pkg: &'a Package, c: &Citation) -> Option<(&'a HashMap<String, Value>, &'a Value)> {
    if c.corpus != pkg.corpus {
        return None;
    }
    let family = if c.kind == "atlas" {
        (pkg.atoms_sha256.as_deref() == Some(c.digest.as_str())).then_some(&pkg.current)?
    } else {
        pkg.archives.get(&c.digest)?
    };
    Some((family, family.get(&c.claim)?))
}

/// Fault 7, `wrong holder` (VERIFY_SPEC.md; an operator Addition,
/// 2026-12-17): the sentence names none of the holders of the claims it cites
/// and names another record of a holder's type. "Dennett argued that a
/// program cannot understand [Searle's claim]" names Dennett, a person, and
/// not Searle, the claim's holder. A sentence naming the holder anywhere
/// ("Dennett replied to Searle's claim that …") is not judged further, and
/// neither is one naming no record of a holder's type: whom a sentence means
/// without a name is not read. Returns the records named and the holders
/// cited, by name.
fn wrong_holder(pkg: &Package, text: &str, held_by: &[&str]) -> Option<(Vec<String>, Vec<String>)> {
    let holders: Vec<&Holder> = held_by.iter().filter_map(|h| pkg.holders.get(*h)).collect();
    if holders.is_empty()
        || holders
            .iter()
            .any(|h| h.names.iter().any(|n| names_in(text, n)))
    {
        return None;
    }
    let mut named: Vec<String> = pkg
        .holders
        .iter()
        .filter(|(id, h)| {
            !held_by.contains(&id.as_str())
                && holders.iter().any(|c| c.kind == h.kind)
                && h.names.iter().any(|n| names_in(text, n))
        })
        .map(|(_, h)| h.name.clone())
        .collect();
    if named.is_empty() {
        return None;
    }
    named.sort();
    named.dedup();
    let mut cited: Vec<String> = holders.iter().map(|h| h.name.clone()).collect();
    cited.sort();
    cited.dedup();
    Some((named, cited))
}

fn check_citation(pkg: &Package, c: &Citation) -> (Vec<String>, Value) {
    if c.kind == "text" {
        return check_passage(pkg, c, "");
    }
    let mut faults = Vec::new();
    let Some((family, claim)) = cited(pkg, c) else {
        faults.push("token never issued".to_string());
        return (faults, json!({ "token": c.token }));
    };
    if c.kind == "archive" {
        faults.push("cites an archived revision".to_string());
    }
    if claim["attributes"][PIN_ATTRIBUTE]["table"].is_string() {
        return check_table_relation(pkg, c, claim, faults);
    }
    if claim["attributes"][PIN_ATTRIBUTE]["field"].is_string() {
        return check_field_relation(pkg, c, claim, faults);
    }
    if claim["attributes"][PIN_ATTRIBUTE]
        .get(RECEIPTS_PIN_KEY)
        .is_some()
    {
        return check_receipts(pkg, family, c, claim, faults);
    }
    let pin = &claim["attributes"][PIN_ATTRIBUTE];
    let quote = claim["quotable_excerpt"].as_str().unwrap_or_default();
    let (pinned_span, opened, fault) = reopen_span(pkg, claim);
    faults.extend(fault.map(str::to_string));
    if let (Some(stated), Some(pinned)) = (c.span, pinned_span) {
        if stated != pinned && !faults.iter().any(|f| f == "wrong span") {
            faults.push("wrong span".to_string());
        }
    }
    if let Some(stated) = &c.revision {
        if pin["revision"].as_str() != Some(stated.as_str()) {
            faults.push("wrong revision".to_string());
        }
    }
    (
        faults,
        json!({
            "token": c.token,
            "claim": c.claim,
            "document": pin["document"],
            "revision": pin["revision"],
            "span": pinned_span.map(|(s, e)| json!([s, e])),
            "opened": opened,
            "quote": quote,
        }),
    )
}

/// A derived claim's citation (its pin is its receipt set, `receipts`; ledger
/// row 50 (2a)): no words of its own stand anywhere, so each receipt is opened
/// in its place. Every receipt must be a claim of the same family whose own
/// span reopens to its quote. A receipt that is no such claim, that has no span
/// of its own (no `start`/`end`, a reason, a table row or receipts of its own),
/// or whose text is gone is `cannot be reopened`; one whose span holds other
/// words is `wrong span`; an empty set is `cannot be reopened`. A stated span
/// is `wrong span`, since the claim has none. Each receipt's own fault is named
/// beside it under `receipts`, so the premise that failed is shown.
fn check_receipts(
    pkg: &Package,
    family: &HashMap<String, Value>,
    c: &Citation,
    claim: &Value,
    mut faults: Vec<String>,
) -> (Vec<String>, Value) {
    let pin = &claim["attributes"][PIN_ATTRIBUTE];
    let ids: Option<Vec<&str>> = pin[RECEIPTS_PIN_KEY]
        .as_array()
        .and_then(|a| a.iter().map(Value::as_str).collect());
    let mut opened = Vec::new();
    match ids.filter(|ids| !ids.is_empty()) {
        None => faults.push("cannot be reopened".to_string()),
        Some(ids) => {
            for id in ids {
                let (fault, why, span, words, quote) = match family.get(id) {
                    None => (
                        Some("cannot be reopened"),
                        Some("the receipt names no claim in the package"),
                        None,
                        None,
                        None,
                    ),
                    Some(premise) => {
                        let ppin = &premise["attributes"][PIN_ATTRIBUTE];
                        let quote = premise["quotable_excerpt"].as_str();
                        if ppin.get(RECEIPTS_PIN_KEY).is_some() || ppin["table"].is_string() {
                            (
                                Some("cannot be reopened"),
                                Some("the receipt is not pinned to words of its own"),
                                None,
                                None,
                                quote,
                            )
                        } else {
                            let (span, words, fault) = reopen_span(pkg, premise);
                            let why = match fault {
                                Some("wrong span") => {
                                    Some("the receipt's span does not hold its quote")
                                }
                                Some(_) if span.is_none() => {
                                    Some("the receipt has no span of its own")
                                }
                                Some(_) => Some("the receipt's text is not in the package"),
                                None => None,
                            };
                            (fault, why, span, words, quote)
                        }
                    }
                };
                faults.extend(fault.map(str::to_string));
                opened.push(json!({
                    "claim": id,
                    "fault": fault,
                    "why": why,
                    "span": span.map(|(s, e)| json!([s, e])),
                    "opened": words,
                    "quote": quote,
                }));
            }
        }
    }
    if c.span.is_some() && !faults.iter().any(|f| f == "wrong span") {
        faults.push("wrong span".to_string());
    }
    if let Some(stated) = &c.revision {
        if pin["revision"].as_str() != Some(stated.as_str()) {
            faults.push("wrong revision".to_string());
        }
    }
    faults.sort();
    faults.dedup();
    (
        faults,
        json!({
            "token": c.token,
            "claim": c.claim,
            "document": pin["document"],
            "revision": pin["revision"],
            "span": Value::Null,
            "opened": Value::Null,
            "receipts": opened,
            "quote": claim["content"],
        }),
    )
}

/// A table relation's citation (VERIFY_SPEC.md, "table relations"): its row is
/// opened in the package's table of that name, at the pinned row when the
/// table is the pinned bytes, else wherever a row with the pinned row's
/// content stands (a table that gained rows since an archived relation was
/// read). The row is the relation's span: a row whose content is not the
/// pinned row's is `wrong span`, a row found nowhere `cannot be reopened`, and
/// a stated span must be `<row>-<row>`.
fn check_table_relation(
    pkg: &Package,
    c: &Citation,
    relation: &Value,
    mut faults: Vec<String>,
) -> (Vec<String>, Value) {
    let pin = &relation["attributes"][PIN_ATTRIBUTE];
    let row = pin["row"].as_u64();
    let digest = pin["row_sha256"].as_str();
    let table = pin["table"].as_str().and_then(|t| pkg.tables.get(t));
    let opened = match (table, row) {
        (Some(t), Some(n)) if t.sha256 == pin["table_sha256"].as_str().unwrap_or_default() => {
            match t.rows.get((n as usize).wrapping_sub(1)).filter(|_| n > 0) {
                Some(r) => {
                    if digest.is_some_and(|d| d != row_sha256(r)) {
                        faults.push("wrong span".to_string());
                    }
                    Some(r.clone())
                }
                None => None,
            }
        }
        (Some(t), _) => digest.and_then(|d| t.rows.iter().find(|r| row_sha256(r) == d).cloned()),
        _ => None,
    };
    if opened.is_none() {
        faults.push("cannot be reopened".to_string());
    }
    if let (Some(stated), Some(n)) = (c.span, row) {
        if stated != (n, n) && !faults.iter().any(|f| f == "wrong span") {
            faults.push("wrong span".to_string());
        }
    }
    if let Some(stated) = &c.revision {
        if pin["revision"].as_str() != Some(stated.as_str()) {
            faults.push("wrong revision".to_string());
        }
    }
    (
        faults,
        json!({
            "token": c.token,
            "claim": c.claim,
            "table": pin["table"],
            "row": row,
            "revision": pin["revision"],
            "opened": opened,
            "quote": relation["label"],
        }),
    )
}

/// A relation a document's field states (spec/ONTOLOGY.md 4.13): its pin's
/// record, reopened by its sha256 among the package's document rows (current
/// and revised), must hold the pinned value in the pinned field. A record
/// found nowhere is `cannot be reopened`; one whose field holds another value
/// is `wrong span`; a field relation has no character span, so a stated span
/// is `wrong span` too.
fn check_field_relation(
    pkg: &Package,
    c: &Citation,
    relation: &Value,
    mut faults: Vec<String>,
) -> (Vec<String>, Value) {
    let pin = &relation["attributes"][PIN_ATTRIBUTE];
    let field = pin["field"].as_str().unwrap_or_default();
    let value = pin["value"].as_str().unwrap_or_default();
    let record = pin["record_sha256"]
        .as_str()
        .and_then(|h| pkg.records.get(h));
    fn spelled(v: &Value) -> Vec<String> {
        match v {
            Value::Array(items) => items.iter().flat_map(spelled).collect(),
            Value::String(s) => vec![s.clone()],
            Value::Number(n) => vec![n.to_string()],
            Value::Bool(b) => vec![b.to_string()],
            _ => Vec::new(),
        }
    }
    let opened = record.map(|r| spelled(&r[field]));
    match &opened {
        None => faults.push("cannot be reopened".to_string()),
        Some(held) if !held.iter().any(|h| h == value) => faults.push("wrong span".to_string()),
        Some(_) => {}
    }
    if c.span.is_some() && !faults.iter().any(|f| f == "wrong span") {
        faults.push("wrong span".to_string());
    }
    if let Some(stated) = &c.revision {
        if pin["revision"].as_str() != Some(stated.as_str()) {
            faults.push("wrong revision".to_string());
        }
    }
    (
        faults,
        json!({
            "token": c.token,
            "claim": c.claim,
            "document": pin["document"],
            "field": field,
            "value": value,
            "opened": opened,
            "quote": relation["label"],
        }),
    )
}

/// Check one `cec-answer/1` record against `package` (a published package or
/// a corpus index): each sentence's faults and what each citation opened to.
/// Why a value: `verify` prints it and the MCP door's `check` returns it.
pub fn verify_value(rec: &Value, package: &Path) -> Result<Value, String> {
    if rec["format"] != FORMAT {
        return Err(format!("the answer is not a {FORMAT} record"));
    }
    // The archives this answer's tokens name: only they are read.
    let named: HashSet<String> = rec["sentences"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|s| s["citations"].as_array().cloned().unwrap_or_default())
        .filter_map(|c| parse_citation(c["token"].as_str()?))
        .filter(|c| c.kind == "archive")
        .map(|c| c.digest)
        .collect();
    let pkg = open_package(package, Archives::Named(&named))?;
    let mut out_sentences = Vec::new();
    let mut faults_total = 0usize;
    for s in rec["sentences"].as_array().into_iter().flatten() {
        let (mut faults, opened) = sentence_faults(&pkg, s);
        faults.sort();
        faults.dedup();
        faults_total += faults.len();
        out_sentences.push(json!({ "text": s["text"], "faults": faults, "cited": opened }));
    }
    Ok(json!({
        "package": package.display().to_string(),
        "corpus": pkg.corpus,
        "sentences": out_sentences,
        "faults": faults_total,
    }))
}

/// One sentence's faults and what its citations opened.
fn sentence_faults(pkg: &Package, s: &Value) -> (Vec<String>, Vec<Value>) {
    let mut faults: Vec<String> = Vec::new();
    let mut opened = Vec::new();
    let cites = s["citations"].as_array().cloned().unwrap_or_default();
    if cites.is_empty() {
        faults.push("uncited".into());
    }
    // The passages this sentence cites, each with its faults and its
    // stated-span mismatch: a quote need be held by one of them, not by
    // every one. Q5 through the door (Qwen4, 2026-12-10) quoted Khanna
    // twice, each quote with its own token and no full stop between, and
    // both were marked wrong span against the other passage.
    let mut passages: Vec<(Vec<String>, Value, bool)> = Vec::new();
    // The holders (`subject`) of the issued claims the sentence cites.
    let mut held_by: Vec<String> = Vec::new();
    for c in &cites {
        let mut inner = c["token"].as_str().unwrap_or_default().to_string();
        if let Some(r) = c["revision"].as_str() {
            inner.push_str(&format!("|rev={r}"));
        }
        if let (Some(a), Some(b)) = (c["span"][0].as_u64(), c["span"][1].as_u64()) {
            inner.push_str(&format!("|span={a}-{b}"));
        }
        match parse_citation(&inner) {
            Some(c) => {
                if c.kind == "text" {
                    let (f, o) = check_passage(&pkg, &c, s["text"].as_str().unwrap_or_default());
                    let stated_off = c.span.is_some()
                        && o["span"] != json!([c.span.map(|x| x.0), c.span.map(|x| x.1)]);
                    passages.push((f, o, stated_off));
                    continue;
                }
                if let Some(h) = cited(pkg, &c).and_then(|(_, claim)| claim["subject"].as_str()) {
                    held_by.push(h.to_string());
                }
                let (f, o) = check_citation(&pkg, &c);
                faults.extend(f);
                opened.push(o);
            }
            None => faults.push("token never issued".into()),
        }
    }
    let held_somewhere = |q: &Value| {
        passages.iter().any(|(_, o, _)| {
            o["quotes"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|x| x["quote"] == q["quote"] && x["in_span"] == true)
        })
    };
    for (f, o, stated_off) in &passages {
        for x in f {
            let quotes_held = o["quotes"]
                .as_array()
                .into_iter()
                .flatten()
                .all(held_somewhere);
            if x == "wrong span" && quotes_held && !stated_off {
                continue;
            }
            faults.push(x.clone());
        }
        opened.push(o.clone());
    }
    let held: Vec<&str> = held_by.iter().map(String::as_str).collect();
    if let Some((named, holders)) = wrong_holder(pkg, s["text"].as_str().unwrap_or_default(), &held)
    {
        faults.push("wrong holder".into());
        opened.push(json!({ "wrong_holder": { "named": named, "held_by": holders } }));
    }
    (faults, opened)
}

/// `ceek-enrich verify`.
pub fn verify(args: &[String]) -> i32 {
    let json_out = args.iter().any(|a| a == "--json");
    let positional: Vec<&str> = args
        .iter()
        .map(String::as_str)
        .filter(|a| !a.starts_with("--"))
        .collect();
    let [answer, package] = positional.as_slice() else {
        eprintln!("{VERIFY_USAGE}");
        return 2;
    };
    let result = std::fs::read(answer)
        .map_err(|e| format!("{answer}: {e}"))
        .and_then(|b| serde_json::from_slice::<Value>(&b).map_err(|e| format!("{answer}: {e}")))
        .and_then(|rec| verify_value(&rec, Path::new(package)))
        .map(|mut out| {
            out["answer"] = json!(answer);
            out["package"] = json!(package);
            out
        });
    match result {
        Ok(out) => {
            if json_out {
                println!("{out}");
            } else {
                for s in out["sentences"].as_array().into_iter().flatten() {
                    let faults: Vec<&str> = s["faults"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .collect();
                    println!(
                        "{} {}",
                        if faults.is_empty() { "ok   " } else { "FAULT" },
                        s["text"].as_str().unwrap_or_default()
                    );
                    for f in &faults {
                        println!("        {f}");
                    }
                    for c in s["cited"].as_array().into_iter().flatten() {
                        // A claim opens to its span's words; a table relation
                        // to its row, printed beside the relation it names.
                        let opened = match &c["opened"] {
                            Value::String(t) => format!("\"{t}\""),
                            Value::Object(_) => format!(
                                "row {} {} ({})",
                                c["row"],
                                c["opened"],
                                c["quote"].as_str().unwrap_or("?")
                            ),
                            _ => "(not opened)".to_string(),
                        };
                        println!(
                            "        cites {}: {opened}",
                            c["claim"].as_str().unwrap_or("?")
                        );
                        // A derived claim opens through its receipts.
                        for r in c["receipts"].as_array().into_iter().flatten() {
                            println!(
                                "          rests on {}: {}{}",
                                r["claim"].as_str().unwrap_or("?"),
                                r["opened"]
                                    .as_str()
                                    .map(|t| format!("\"{t}\""))
                                    .unwrap_or_else(|| "(not opened)".into()),
                                r["why"]
                                    .as_str()
                                    .map(|w| format!(" ({w})"))
                                    .unwrap_or_default()
                            );
                        }
                    }
                }
                println!("{} fault(s)", out["faults"]);
            }
            if out["faults"].as_u64().unwrap_or(0) > 0 {
                EXIT_FAULTS
            } else {
                0
            }
        }
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: &str =
        "cite:c:atlas:6d0038b0ee317fbb1151eed61626782fe86e06ad6536dd235d8838d73c178725:claim-0017";

    #[test]
    fn sentences_carry_their_citations_and_a_trailing_one_joins_the_sentence_before() {
        let text = format!(
            "The server sets a default header [{T}]. It names llama.cpp. [{T}|rev=e32d|span=2192-2244] No citation here."
        );
        let s = sentences(&text);
        assert_eq!(s.len(), 3, "{s:?}");
        assert_eq!(s[0].0, "The server sets a default header.");
        assert_eq!(s[0].1.len(), 1);
        assert_eq!(
            s[1].1.len(),
            1,
            "the citation after the full stop is the sentence's"
        );
        assert_eq!(s[1].1[0].revision.as_deref(), Some("e32d"));
        assert_eq!(s[1].1[0].span, Some((2192, 2244)));
        assert!(s[2].1.is_empty());
    }

    #[test]
    fn a_names_initial_does_not_end_the_sentence() {
        let text = format!(
            "Andrew S. Gordon holds a view [{T}]. W. V. O. Quine argued against it [{T}]. It ends at B."
        );
        let s = sentences(&text);
        assert_eq!(s.len(), 3, "{s:?}");
        assert_eq!(s[0].0, "Andrew S. Gordon holds a view.");
        assert_eq!(s[1].0, "W. V. O. Quine argued against it.");
        assert!(s.iter().take(2).all(|(_, c)| c.len() == 1), "{s:?}");
    }

    /// A passage token opens a span of a text by its sha256; what the
    /// sentence quotes must stand there. Planted: a quote the span does not
    /// hold, a span past the text's end, another corpus, a malformed span, a
    /// stated span that is not the token's, a stated revision.
    #[test]
    fn a_passage_holds_only_the_words_its_sentence_quotes_from_it() {
        let text = "We must protect Medicaid. Cuts to it hurt families.";
        let sha = format!("{:x}", Sha256::digest(text.as_bytes()));
        let pkg = Package {
            corpus: "c".into(),
            atoms_sha256: None,
            current: HashMap::new(),
            archives: HashMap::new(),
            texts: [(sha.clone(), text.to_string())].into_iter().collect(),
            tables: HashMap::new(),
            records: HashMap::new(),
            holders: HashMap::new(),
        };
        let faults = |tok: &str, sentence: &str| {
            let s = sentences(&format!("{sentence} [{tok}]"));
            let c = &s[0].1[0];
            check_passage(&pkg, c, &s[0].0).0
        };
        let t = format!("cite:c:text:{sha}:0-51");
        assert!(faults(&t, "She said \u{201C}we must protect Medicaid\u{201D}.").is_empty());
        assert!(faults(&t, "She said \"We must protect Medicaid\".").is_empty());
        assert!(faults(&t, "She said \"We must ... hurt families\".").is_empty());
        assert_eq!(faults(&t, "She said \"Medicaid must go\"."), ["wrong span"]);
        assert!(faults(&t, "She spoke of Medicaid, with no quote.").is_empty());
        let short = format!("cite:c:text:{sha}:26-51");
        assert_eq!(
            faults(&short, "She said \"We must protect\"."),
            ["wrong span"]
        );
        let past = format!("cite:c:text:{sha}:0-52");
        assert_eq!(faults(&past, "x."), ["cannot be reopened"]);
        let other = format!("cite:d:text:{sha}:0-51");
        assert_eq!(faults(&other, "x."), ["token never issued"]);
        let bad = format!("cite:c:text:{sha}:9-3");
        assert_eq!(faults(&bad, "x."), ["token never issued"]);
        assert_eq!(faults(&format!("{t}|span=0-5"), "x."), ["wrong span"]);
        assert_eq!(faults(&format!("{t}|rev=v1"), "x."), ["wrong revision"]);
        // A key of 16 or more hex digits opens the one text whose sha256 starts
        // with it, as the door's `documents` issues it.
        let short = format!("cite:c:text:{}:0-51", &sha[..16]);
        assert!(faults(&short, "She said \"We must protect Medicaid\".").is_empty());
        let too_short = format!("cite:c:text:{}:0-51", &sha[..15]);
        assert_eq!(faults(&too_short, "x."), ["token never issued"]);
    }

    #[test]
    fn a_quote_is_held_by_any_passage_its_sentence_cites() {
        let a = "We must protect Medicaid.";
        let b = "Lower drug prices now.";
        let sha = |t: &str| format!("{:x}", Sha256::digest(t.as_bytes()));
        let pkg = Package {
            corpus: "c".into(),
            atoms_sha256: None,
            current: HashMap::new(),
            archives: HashMap::new(),
            texts: [(sha(a), a.to_string()), (sha(b), b.to_string())]
                .into_iter()
                .collect(),
            tables: HashMap::new(),
            records: HashMap::new(),
            holders: HashMap::new(),
        };
        let ta = format!("cite:c:text:{}:0-25", sha(a));
        let tb = format!("cite:c:text:{}:0-22", sha(b));
        let s = |text: &str| json!({"text": text, "citations": [{"token": ta}, {"token": tb}]});
        let (f, opened) = sentence_faults(
            &pkg,
            &s("She said \"we must protect Medicaid\" and \"lower drug prices\""),
        );
        assert!(f.is_empty(), "{f:?}");
        assert_eq!(opened.len(), 2);
        let (f, _) = sentence_faults(
            &pkg,
            &s("She said \"we must protect Medicaid\" and \"raise drug prices\""),
        );
        // Once per passage; verify_value dedups.
        assert!(
            !f.is_empty() && f.iter().all(|x| x == "wrong span"),
            "a quote in neither passage: {f:?}"
        );
    }

    #[test]
    fn a_full_stop_inside_a_quote_does_not_end_the_sentence() {
        let s = sentences(&format!(
            "He said \"Apple and Tesla. Raise taxes on them.\" [{T}] Next one."
        ));
        assert_eq!(s.len(), 2, "{s:?}");
        assert!(s[0].0.contains("Raise taxes"));
        assert_eq!(s[0].1.len(), 1);
        // A stray mark does not swallow the rest of the answer.
        let long = format!("A \"stray. {} End. Last.", "word ".repeat(200));
        assert!(sentences(&long).len() >= 2);
    }

    #[test]
    fn a_token_that_is_not_a_cite_token_is_left_in_the_words() {
        let s = sentences("See [cite:c:summary:x:y] for more.");
        assert!(s[0].1.is_empty());
        assert!(s[0].0.contains("[cite:c:summary:x:y]"));
    }

    /// A derived claim's pin is its receipt set (ledger row 50 (2a)): it
    /// reopens only through every receipt's own span. Planted: a receipt
    /// naming no claim, a receipt whose span is shifted one code point, a
    /// receipt with a reason and no span, an empty set, a receipt that is
    /// itself derived, and a stated span. Each is a fault; the clean one is not.
    #[test]
    fn a_derived_claim_reopens_through_its_receipts() {
        let text = "CY delivered the opinion of the Court. DEE dissents.";
        let sha = format!("{:x}", Sha256::digest(text.as_bytes()));
        let spanned = |id: &str, quote: &str, start: u64| {
            let end = start + quote.chars().count() as u64;
            (
                id.to_string(),
                json!({ "id": id, "quotable_excerpt": quote,
                "attributes": { PIN_ATTRIBUTE: { "document": "r1", "text_sha256": sha,
                    "revision": "v1", "start": start, "end": end } } }),
            )
        };
        let derived = |id: &str, receipts: Value| {
            (
                id.to_string(),
                json!({ "id": id, "content": "ANN takes the side `majority`",
                "attributes": { PIN_ATTRIBUTE: { "document": "r1", "text_sha256": sha,
                    "revision": "v1", "receipts": receipts } } }),
            )
        };
        let current: HashMap<String, Value> = [
            spanned("s-court", "CY delivered the opinion of the Court.", 0),
            spanned("s-shifted", "CY delivered the opinion of the Court.", 1),
            (
                "s-reason".to_string(),
                json!({ "id": "s-reason", "quotable_excerpt": "x", "attributes": { PIN_ATTRIBUTE:
                    { "document": "r1", "text_sha256": sha, "range": "not established: x" } } }),
            ),
            derived("d-clean", json!(["s-court"])),
            derived("d-missing", json!(["s-court", "s-gone"])),
            derived("d-shifted", json!(["s-shifted"])),
            derived("d-reason", json!(["s-reason"])),
            derived("d-empty", json!([])),
            derived("d-chain", json!(["d-clean"])),
        ]
        .into_iter()
        .collect();
        let pkg = Package {
            corpus: "c".into(),
            atoms_sha256: Some("a".into()),
            current,
            archives: HashMap::new(),
            texts: [(sha.clone(), text.to_string())].into_iter().collect(),
            tables: HashMap::new(),
            records: HashMap::new(),
            holders: HashMap::new(),
        };
        let faults = |id: &str, extra: &str| {
            check_citation(
                &pkg,
                &parse_citation(&format!("cite:c:atlas:a:{id}{extra}")).unwrap(),
            )
            .0
        };
        assert!(faults("d-clean", "").is_empty());
        assert!(faults("d-clean", "|rev=v1").is_empty());
        assert_eq!(faults("d-clean", "|rev=v2"), ["wrong revision"]);
        assert_eq!(faults("d-clean", "|span=0-38"), ["wrong span"]);
        assert_eq!(faults("d-missing", ""), ["cannot be reopened"]);
        assert_eq!(faults("d-shifted", ""), ["wrong span"]);
        assert_eq!(faults("d-reason", ""), ["cannot be reopened"]);
        assert_eq!(faults("d-empty", ""), ["cannot be reopened"]);
        assert_eq!(faults("d-chain", ""), ["cannot be reopened"]);
        // The failing receipt is named beside the derived claim.
        let (_, opened) =
            check_citation(&pkg, &parse_citation("cite:c:atlas:a:d-missing").unwrap());
        assert_eq!(opened["receipts"][0]["fault"], Value::Null);
        assert_eq!(opened["receipts"][1]["claim"], "s-gone");
        assert_eq!(opened["receipts"][1]["fault"], "cannot be reopened");
    }

    /// A table relation is cited and opened as a claim is (VERIFY_SPEC.md,
    /// "table relations"): its row, at the pinned place while the table is the
    /// pinned bytes, else wherever the pinned row's content stands; a changed
    /// row is `wrong span`, a row found nowhere `cannot be reopened`.
    #[test]
    fn a_table_relation_reopens_to_its_row() {
        let dir = tempfile::tempdir().unwrap();
        let table = dir.path().join("fixes.csv");
        let original = "change,issue\n10,1\n20,2\n";
        std::fs::write(&table, original).unwrap();
        let rows = corpus_engine::records::rows_of(&table).unwrap();
        let pin = |row: u64, digest: String| {
            json!({ "table": "fixes.csv", "path": table.to_string_lossy(),
                    "table_sha256": format!("{:x}", Sha256::digest(original.as_bytes())),
                    "row": row, "row_sha256": digest })
        };
        let atoms = json!({ "atoms": [
            { "atom_type": "Relation", "data": { "id": "relation-0002", "label": "20 fixes 2",
              "attributes": { PIN_ATTRIBUTE: pin(2, row_sha256(&rows[1])) } } },
            { "atom_type": "Relation", "data": { "id": "relation-0009", "label": "20 fixes 2",
              "attributes": { PIN_ATTRIBUTE: pin(2, row_sha256(&rows[0])) } } },
        ]});
        let index = dir.path().join("index");
        std::fs::create_dir_all(index.join("atlas")).unwrap();
        std::fs::write(index.join("_corpus_meta.json"), r#"{"corpus_id":"c"}"#).unwrap();
        let bytes = serde_json::to_vec(&atoms).unwrap();
        std::fs::write(index.join("atlas/atoms.json"), &bytes).unwrap();
        let digest = format!("{:x}", Sha256::digest(&bytes));
        let cite = |id: &str, extra: &str| {
            parse_citation(&format!("cite:c:atlas:{digest}:{id}{extra}")).unwrap()
        };
        let faults = |pkg: &Package, c: &Citation| check_citation(pkg, c).0;
        let pkg = open_package(&index, Archives::All).unwrap();
        assert!(faults(&pkg, &cite("relation-0002", "")).is_empty());
        assert!(faults(&pkg, &cite("relation-0002", "|span=2-2")).is_empty());
        assert_eq!(
            faults(&pkg, &cite("relation-0002", "|span=1-2")),
            ["wrong span"]
        );
        assert_eq!(
            faults(&pkg, &cite("relation-0009", "")),
            ["wrong span"],
            "the row is not the pinned row"
        );
        assert_eq!(
            faults(&pkg, &cite("relation-0002", "|rev=x")),
            ["wrong revision"]
        );
        assert_eq!(
            faults(&pkg, &cite("relation-0003", "")),
            ["token never issued"]
        );
        // The table gained a row above the pinned one: the row stands, moved.
        std::fs::write(&table, "change,issue\n5,9\n10,1\n20,2\n").unwrap();
        let pkg = open_package(&index, Archives::All).unwrap();
        assert!(
            faults(&pkg, &cite("relation-0002", "")).is_empty(),
            "the row moved, unchanged"
        );
        // The pinned row was edited: no row holds its content.
        std::fs::write(&table, "change,issue\n10,1\n21,2\n").unwrap();
        let pkg = open_package(&index, Archives::All).unwrap();
        assert_eq!(
            faults(&pkg, &cite("relation-0002", "")),
            ["cannot be reopened"]
        );
    }

    /// Only the archives an answer's tokens name are read: an archive no token
    /// names is never opened, so it costs nothing however many there are. The
    /// archive here is unreadable, which shows whether it was read.
    #[test]
    fn verify_reads_only_the_archives_its_tokens_name() {
        let dir = tempfile::tempdir().unwrap();
        let index = dir.path().join("index");
        std::fs::create_dir_all(index.join("atlas")).unwrap();
        std::fs::write(index.join("_corpus_meta.json"), r#"{"corpus_id":"c"}"#).unwrap();
        std::fs::write(index.join("atlas/atoms.json"), r#"{"atoms":[]}"#).unwrap();
        let family = corpus_index::index::history::snapshots_dir(&index)
            .join("s1")
            .join("a1")
            .join("ontology")
            .join("atlas");
        std::fs::create_dir_all(&family).unwrap();
        std::fs::write(family.join("part-00000.parquet"), b"not a shard").unwrap();
        let none = HashSet::new();
        assert!(
            open_package(&index, Archives::Named(&none)).is_ok(),
            "an answer naming no archive opens none"
        );
        let other: HashSet<String> = ["a2".to_string()].into();
        assert!(open_package(&index, Archives::Named(&other)).is_ok());
        let named: HashSet<String> = ["a1".to_string()].into();
        assert!(
            open_package(&index, Archives::Named(&named)).is_err(),
            "the archive a token names is read"
        );
        assert!(open_package(&index, Archives::All).is_err());
    }

    /// Fault 7 (VERIFY_SPEC.md): a sentence naming another person and not the
    /// cited claim's holder is `wrong holder`; naming the holder anywhere, by
    /// full name or surname, or naming no one, or naming only a record of
    /// another type, is not.
    #[test]
    fn a_sentence_naming_another_person_than_the_claims_holder_is_wrong_holder() {
        let entity = |id: &str, name: &str, kind: &str| {
            json!({ "atom_type": "Entity",
                    "data": { "id": id, "canonical_name": name, "entity_type": kind, "aliases": [] } })
        };
        let pkg = Package {
            corpus: "c".into(),
            atoms_sha256: None,
            current: HashMap::new(),
            archives: HashMap::new(),
            texts: HashMap::new(),
            tables: HashMap::new(),
            records: HashMap::new(),
            holders: [
                entity("e1", "John Searle", "person"),
                entity("e2", "Daniel Dennett", "person"),
                entity("e3", "Functionalism", "theory"),
            ]
            .iter()
            .filter_map(holder_of)
            .collect(),
        };
        let judge = |text: &str| wrong_holder(&pkg, text, &["e1"]);
        assert_eq!(
            judge("Dennett argued that a program cannot understand. [cite:c:atlas:x:claim-0001]"),
            Some((
                vec!["Daniel Dennett".to_string()],
                vec!["John Searle".to_string()]
            ))
        );
        assert!(judge("Dennett’s view is that a program cannot understand.").is_some());
        assert_eq!(
            judge("Dennett replied to Searle’s claim that a program cannot understand."),
            None
        );
        assert_eq!(
            judge("John Searle argued that a program cannot understand."),
            None
        );
        assert_eq!(
            judge("The argument concludes that a program cannot understand."),
            None
        );
        assert_eq!(
            judge("Functionalism is refuted, the argument concludes."),
            None
        );
        assert_eq!(
            judge("The Dennetts argued it."),
            None,
            "a name inside a longer word"
        );
        assert_eq!(
            wrong_holder(&pkg, "Dennett argued it.", &[]),
            None,
            "no holder cited"
        );
    }

    /// A field relation's pin reopens in its document's record (spec/ONTOLOGY.md
    /// 4.13): the record holding the value passes; holding another value is
    /// `wrong span`; a record the package lacks is `cannot be reopened`; a
    /// stated span is `wrong span` (a field has none).
    #[test]
    fn a_field_relation_is_held_to_its_documents_record() {
        let record = json!({ "kind": "change", "closes": [6, 9], "author": "cy" });
        let digest = corpus_index::index::history::record_sha256(Some(&record.to_string()));
        let pkg = Package {
            corpus: "c".into(),
            atoms_sha256: None,
            current: HashMap::new(),
            archives: HashMap::new(),
            texts: HashMap::new(),
            tables: HashMap::new(),
            records: [(digest.clone(), record)].into_iter().collect(),
            holders: HashMap::new(),
        };
        let relation = |value: &str, sha: &str| {
            json!({ "label": "8 fixes 6", "attributes": { PIN_ATTRIBUTE: {
                "document": "change:8", "record_sha256": sha, "field": "closes", "value": value } } })
        };
        let cite = |extra: &str| {
            parse_citation(&format!("cite:c:atlas:abc:relation-0002{extra}")).unwrap()
        };
        let faults = |c: &Citation, r: &Value| check_field_relation(&pkg, c, r, Vec::new()).0;
        assert_eq!(
            faults(&cite(""), &relation("6", &digest)),
            Vec::<String>::new()
        );
        assert_eq!(
            faults(&cite(""), &relation("9", &digest)),
            Vec::<String>::new()
        );
        assert_eq!(
            faults(&cite(""), &relation("7", &digest)),
            vec!["wrong span"]
        );
        assert_eq!(
            faults(&cite(""), &relation("6", "0000")),
            vec!["cannot be reopened"]
        );
        assert_eq!(
            faults(&cite("|span=1-2"), &relation("6", &digest)),
            vec!["wrong span"]
        );
    }
}
