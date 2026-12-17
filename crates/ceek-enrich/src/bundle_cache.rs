// SPDX-License-Identifier: AGPL-3.0-or-later
//! The evidence query cache belongs to the host, not the read-only atlas
//! reader. A bundle is a view over exactly the atom/edge/ontology bytes its
//! snapshot names. Changing any input makes a different query; no model runs.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use corpus_engine_atlas_reader::bundle;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

// The rendering's version: it is hashed into every snapshot, so any change to
// what the cached JSON or text holds must bump it, or a cached view of the
// old rendering is served (v8 -> v9: a read voice's reader shown as a model
// name, caught when the cache kept serving the path; v10: resolved read voices
// marked as the reader's reading; v11: a line that only cites items, under
// Tensions, gets no author line; v12: claims refused by their kind are listed,
// and the failures file is a snapshot input; v13: the text's source/read scope
// is grouped by author, date and readings, with no per-document sha256, while
// the JSON is unchanged; v14: the text indexes a record's referenced items by
// kind and value, the JSON unchanged; v15: the text's source/read scope
// gives each reading in words, without its contract and context sha256, the
// JSON unchanged; v16: the atlas reader prints a quote identical to its
// item's text once, as "(quote: the text above; ...)", the JSON unchanged;
// that rendering is the reader's, pinned by its bundle tests, not here; v17:
// the JSON gains `source_snapshot`, each item's `pin` and `history` (the
// record's findings from archived revisions, bundle_history), and the text a
// History section; the documents layer and the archives are snapshot inputs;
// v18: each item and history line carries its citation token, or says it is not
// reopenable, and the JSON the atlas digest the current tokens are bound to).
const FORMAT: &str = "record-bundle-v18";
/// The host rendering of a fixed view under FORMAT, as (FORMAT, sha256). The
/// test the_host_rendering_changes_only_with_format holds the rule above: a
/// rendering change under an unchanged FORMAT fails it; a bumped FORMAT asks
/// for this pin to be redone.
#[cfg(test)]
const RENDERING_PIN: (&str, &str) = (
    "record-bundle-v18",
    "05b0ab5441d6355d0cefdca3f86a2435788f715f720b19131a01ba4178b699f2",
);

#[derive(Serialize, Deserialize)]
pub(super) struct CachedBundle {
    format: String,
    request: String,
    pub snapshot: String,
    pub json: Value,
    pub text: String,
}

fn snapshot(atlas: &Path, cache: &Path) -> Result<String, String> {
    let mut hash = Sha256::new();
    hash.update(FORMAT.as_bytes());
    for name in ["atoms.json", "edges.json", "ontology.json"] {
        hash.update(name.as_bytes());
        match std::fs::read(atlas.join(name)) {
            Ok(bytes) => {
                hash.update([1]);
                hash.update((bytes.len() as u64).to_le_bytes());
                hash.update(bytes);
            }
            // Old atlases have no declared ontology; that explicit absence
            // is an input too. Missing atoms/edges are errors in read_atlas.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && name == "ontology.json" => {
                hash.update([0]);
            }
            Err(e) => return Err(format!("{}: {e}", atlas.join(name).display())),
        }
    }
    let index_root = atlas.parent().unwrap_or(atlas);
    let mut inputs = crate::bundle_sources::inputs(atlas, cache)?;
    inputs.extend(crate::bundle_history::inputs(index_root));
    for (role, path) in inputs {
        hash.update(role.as_bytes());
        if role == crate::bundle_history::ARCHIVE_ROLE {
            // An archive is stamped by its path (its directory is named by the
            // sha256 of its files), size and modification time, not its bytes:
            // hashing every archive's bytes twice a bundle grew with each
            // snapshot (rung 12's live harness, 2026-12-01: 672 MB at 44).
            hash.update(
                path.strip_prefix(index_root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .as_bytes(),
            );
            match std::fs::metadata(&path) {
                Ok(m) => {
                    let t = m
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map_or(0, |d| d.as_nanos() as u64);
                    hash.update([1]);
                    hash.update(m.len().to_le_bytes());
                    hash.update(t.to_le_bytes());
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => hash.update([0]),
                Err(e) => return Err(format!("{}: {e}", path.display())),
            }
            continue;
        }
        match std::fs::read(&path) {
            Ok(bytes) => {
                hash.update([1]);
                hash.update((bytes.len() as u64).to_le_bytes());
                hash.update(bytes);
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => hash.update([0]),
            Err(e) => return Err(format!("{}: {e}", path.display())),
        }
    }
    Ok(format!("{:x}", hash.finalize()))
}

/// The author line shown beside an item, from its document's declared facts;
/// none when the declaration does not name an author.
fn author_line(declared: &Value) -> Option<String> {
    if declared.get("source").is_some() {
        return Some("{author unknown: the document is not in the source view}".into());
    }
    let a = declared.get("author")?;
    Some(match a["provenance"].as_str() {
        Some("declared") => format!(
            "{{author={} (declared)}}",
            a["value"]
                .as_str()
                .map_or_else(|| a["value"].to_string(), str::to_string)
        ),
        Some(p) => format!("{{author {p}}}"),
        None => return None,
    })
}

/// A configured reader as a name, not a path: the file name without its
/// extension or shard suffix ("…/Qwen3.8-Flash-Next-UD-Q4_K_XL-00001-of-00004.gguf"
/// → "Qwen3.8-Flash-Next-UD-Q4_K_XL"). The JSON keeps the value as configured.
/// The text view's source/read scope: the documents that share an author, a
/// date and the same readings are one line, followed by their ids. Until v13
/// each document was its own line with its text's sha256 and its readings, and
/// for a justice in the court corpus that was 98% of the view: 353,538 of
/// Hugo L. Black's 357,862 bytes, 738 documents, about 190,000 tokens that the
/// model was still prefilling when the whole-game answer budget ran out
/// (2026-11-15). The JSON bundle keeps every field of every document, sha256
/// included; the text keeps every id, its author, its date when it has one,
/// and what was read of it.
///
/// Since v15 each reading is a line of words, not its JSON: the reading's
/// `contract` and `context` sha256, its empty `refused` list and its keys
/// were most of the scope's bytes (the JSON keeps them all, unchanged). The
/// hashes are the reading window's, shared by its documents, so grouping was
/// not what they cost: on the 213 records of wg-base the groups are 4,144
/// before and after, and the views' text fell from 3,412,172 to 2,473,090
/// bytes (2026-11-17, `bundle-v15-sizes.tsv`). What an absence answer needs
/// stays: every document id, and for each of its readings the section, the
/// class (`read`, `nothing_applicable`, `could_not_judge`), the claim and
/// refusal counts, why each refusal was, and the reason.
fn render_scope(documents: &[Value]) -> String {
    let mut groups: Vec<(String, Vec<String>)> = Vec::new();
    for doc in documents {
        let mut key = format!("author={}", doc["author"]);
        if !doc["date"].is_null() {
            key.push_str(&format!(" date={}", doc["date"]));
        }
        let readings = doc["readings"].as_array().map_or_else(
            || doc["readings"].to_string(),
            |rs| rs.iter().map(render_reading).collect::<Vec<_>>().join("; "),
        );
        key.push_str(&format!(" readings: {readings}"));
        let id = doc["id"]
            .as_str()
            .map_or_else(|| doc["id"].to_string(), String::from);
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, ids)) => ids.push(id),
            None => groups.push((key, vec![id])),
        }
    }
    let mut text = format!(
        "\nSource/read scope (not a full-thread absence proof): {} document(s) in {} group(s) of the same author, date and readings\n",
        documents.len(),
        groups.len()
    );
    for (key, ids) in &groups {
        text.push_str(&format!(
            "  {key}\n    {} document(s): {}\n",
            ids.len(),
            ids.join(" ")
        ));
    }
    text
}

/// One reading in words: "sec_00002 read, 4 claim(s)", then the refusals
/// with their reasons, then the reading's reason. The provenance hashes
/// (`contract`, `context`) are left to the JSON; any other field is shown as
/// `key=value`, so a field this renderer does not know is never dropped.
fn render_reading(reading: &Value) -> String {
    let Some(r) = reading.as_object() else {
        return reading.to_string();
    };
    let word = |k: &str| {
        r.get(k).map_or_else(
            || "?".into(),
            |v| v.as_str().map_or_else(|| v.to_string(), String::from),
        )
    };
    let mut s = format!("{} {}", word("section"), word("status"));
    if let Some(n) = r.get("claims") {
        s.push_str(&format!(", {n} claim(s)"));
    }
    let refused = r.get("refused").and_then(Value::as_array);
    match r.get("refused_count") {
        Some(n) if n.as_u64() != Some(0) => s.push_str(&format!(", {n} refused")),
        _ => {}
    }
    if let Some(refused) = refused.filter(|x| !x.is_empty()) {
        let why: Vec<String> = refused
            .iter()
            .map(|x| match (x["kind"].as_str(), x["reason"].as_str()) {
                (Some(k), Some(why)) if x.as_object().is_some_and(|o| o.len() == 2) => {
                    format!("{k}: {why}")
                }
                _ => x.to_string(),
            })
            .collect();
        s.push_str(&format!(" [{}]", why.join(" | ")));
    }
    if let Some(reason) = r.get("reason").filter(|v| !v.is_null()) {
        s.push_str(&format!(
            " ({})",
            reason
                .as_str()
                .map_or_else(|| reason.to_string(), String::from)
        ));
    }
    for (k, v) in r {
        if ![
            "section",
            "status",
            "claims",
            "refused_count",
            "refused",
            "reason",
            "contract",
            "context",
        ]
        .contains(&k.as_str())
        {
            s.push_str(&format!(" {k}={v}"));
        }
    }
    s
}

fn model_name(reader: &str) -> String {
    let name = Path::new(reader)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(reader);
    let name = name.strip_suffix(".gguf").unwrap_or(name);
    let shard = name
        .len()
        .checked_sub("-00001-of-00004".len())
        .filter(|&i| {
            let t = &name[i..];
            t.starts_with('-')
                && t[1..6].bytes().all(|b| b.is_ascii_digit())
                && &t[6..10] == "-of-"
                && t[10..].bytes().all(|b| b.is_ascii_digit())
        });
    shard.map_or(name, |i| &name[..i]).to_string()
}

/// Rewrite an unresolved read voice, "voice [words]", as what it is: words a
/// reader wrote that no person was resolved from.
fn mark_read_voices(original: &str, reader: &str) -> String {
    let text = original;
    // a resolved voice on a line the model read: "voice X; read by model" ->
    // "voice X, as the reader named it; read by model"
    let mut text = text
        .lines()
        .map(|l| match (l.find("; voice "), l.find("; read by model")) {
            (Some(v), Some(r)) if v < r && !l[v + 8..].starts_with('[') => {
                format!("{}, as the reader named it{}", &l[..r], &l[r..])
            }
            _ => l.to_string(),
        })
        .collect::<Vec<_>>()
        .join("\n");
    if original.ends_with('\n') {
        text.push('\n');
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    while let Some(at) = rest.find("voice [") {
        let after = &rest[at + "voice [".len()..];
        let Some(end) = after.find(']').filter(|&e| !after[..e].contains('\n')) else {
            out.push_str(&rest[..at + "voice [".len()]);
            rest = after;
            continue;
        };
        out.push_str(&rest[..at]);
        out.push_str(&format!(
            "voice read as \"{}\" by {reader}, not resolved to a person",
            &after[..end]
        ));
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

/// Insert each item's line after the item's own block (its `[E#]` line and
/// the indented lines under it) in the rendered view.
fn annotate(text: &str, lines: &BTreeMap<u64, String>) -> String {
    // An item block is its "[E#]" line and at least one indented line under
    // it. A line that only cites items ("  [E1] <-> [E4]" under Tensions) has
    // no block, and gets no author line (after the merge, Key showed one).
    let mut out = Vec::new();
    let mut open: Option<u64> = None;
    let mut body = false;
    let flush = |open: &mut Option<u64>, body: bool, out: &mut Vec<String>| {
        if let Some(line) = open.take().filter(|_| body).and_then(|n| lines.get(&n)) {
            out.push(format!("        {line}"));
        }
    };
    for l in text.lines() {
        if open.is_some() {
            if l.starts_with("        ") {
                body = true;
            } else {
                flush(&mut open, body, &mut out);
            }
        }
        out.push(l.to_string());
        if let Some(rest) = l.strip_prefix("  [E") {
            open = rest.split(']').next().and_then(|n| n.parse().ok());
            body = false;
        }
    }
    flush(&mut open, body, &mut out);
    let mut s = out.join("\n");
    if text.ends_with('\n') {
        s.push('\n');
    }
    s
}

pub(super) fn read_or_build(
    atlas: &Path,
    cache: &Path,
    request: &str,
) -> Result<(CachedBundle, bool), String> {
    let stamp = snapshot(atlas, cache)?;
    let key = format!("{:x}", Sha256::digest(format!("{stamp}\0{request}")));
    let path = cache.join(format!("{key}.json"));
    match std::fs::read(&path) {
        Ok(bytes) => {
            let held: CachedBundle = serde_json::from_slice(&bytes)
                .map_err(|e| format!("evidence cache {} is unreadable: {e}", path.display()))?;
            if held.format != FORMAT || held.request != request || held.snapshot != stamp {
                return Err(format!(
                    "evidence cache {} names another query or snapshot",
                    path.display()
                ));
            }
            return Ok((held, true));
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("evidence cache {}: {e}", path.display())),
    }
    let (atoms, edges, policies) = bundle::read_atlas(atlas)?;
    let subject = bundle::find_subject(&atoms, policies.as_ref(), request)?;
    let mut view = bundle::bundle(&atoms, &edges, policies.as_ref(), subject.id.as_str())?;
    // A table relation is cited as a claim is, by the records store's digest
    // and its id: `verify` reopens its table row in the package (VERIFY_SPEC.md,
    // "table relations"; the operator's act of 2026-11-28), and a field
    // relation's document record (spec/ONTOLOGY.md 4.13). A relation with
    // neither pin is not offered a token.
    {
        let corpus = atlas
            .parent()
            .and_then(|r| r.file_name())
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_string();
        let digest = format!(
            "{:x}",
            Sha256::digest(
                std::fs::read(atlas.join("atoms.json"))
                    .map_err(|e| format!("{}: {e}", atlas.join("atoms.json").display()))?
            )
        );
        let table_pinned: HashMap<String, ()> = atoms
            .iter()
            .filter_map(|a| serde_json::to_value(a).ok())
            .filter(|a| a["atom_type"] == "Relation")
            .filter_map(|a| {
                let pin = &a["data"]["attributes"]
                    [corpus_engine::enrichment::atlas::resolution_rules::PIN_ATTRIBUTE];
                // A table row, or a document's field (spec/ONTOLOGY.md 4.13):
                // either reopens in the package.
                let table = pin["table"].is_string() && pin["row"].is_u64();
                let field = pin["field"].is_string() && pin["record_sha256"].is_string();
                (table || field).then_some(())?;
                Some((a["data"]["id"].as_str()?.to_string(), ()))
            })
            .collect();
        for c in &mut view.coverage {
            if table_pinned.contains_key(&c.relation) {
                c.cite = Some(format!("cite:{corpus}:atlas:{digest}:{}", c.relation));
            }
        }
    }
    let sources = crate::bundle_sources::view(atlas, cache, subject.id.as_str(), &view.items)?;
    if snapshot(atlas, cache)? != stamp {
        return Err(
            "graph/source/read inputs changed while their evidence bundle was being assembled; ask again".into(),
        );
    }
    let mut json = serde_json::to_value(&view).map_err(|e| e.to_string())?;
    json["snapshot"] = Value::String(stamp.clone());
    // The source the current items were read from, each item's pin to it, and
    // the record's findings from revisions the corpus has moved past, apart
    // from the current items (bundle_history; option (A), 2026-11-22).
    let index_root = atlas.parent().unwrap_or(atlas);
    json["source_snapshot"] = crate::bundle_history::current_snapshot(index_root)?;
    let claim_atoms: Vec<Value> = atoms
        .iter()
        .filter_map(|a| serde_json::to_value(a).ok())
        .filter(|a| a["atom_type"] == "Claim")
        .collect();
    let pins = crate::bundle_history::pins(&claim_atoms);
    let current_records = crate::bundle_history::current_records(index_root)?;
    // A current item's citation is bound to the exact claims this graph holds,
    // the atlas digest, not to the sources alone: re-resolving the same
    // documents under another rule or reader renumbers claims, and a token
    // from before must not open a different claim (oc-eaagai). The host
    // resolves it through this view's JSON and GET text, and refuses it when
    // the digest is not the graph's current one.
    let corpus = index_root
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_string();
    let atlas_sha256 = format!(
        "{:x}",
        Sha256::digest(
            std::fs::read(atlas.join("atoms.json"))
                .map_err(|e| format!("{}: {e}", atlas.join("atoms.json").display()))?
        )
    );
    json["atlas_sha256"] = Value::String(atlas_sha256.clone());
    let mut cite_lines: BTreeMap<u64, String> = BTreeMap::new();
    if let Some(items) = json.get_mut("items").and_then(Value::as_array_mut) {
        for item in items {
            let n = item["n"].as_u64();
            let pin = item["claim"].as_str().and_then(|c| pins.get(c)).cloned();
            let line = match &pin {
                Some(pin) => {
                    item["pin_status"] = Value::String(
                        crate::bundle_history::pin_status(&current_records, pin).into(),
                    );
                    item["pin"] = pin.clone();
                    match (
                        pin["start"].as_u64(),
                        pin["end"].as_u64(),
                        item["claim"].as_str(),
                    ) {
                        (Some(s), Some(e), Some(claim)) => {
                            let token = format!("cite:{corpus}:atlas:{atlas_sha256}:{claim}");
                            item["cite"] = Value::String(token.clone());
                            format!(
                                "    cite {token} (revision {}; text {} [{s}, {e}))",
                                pin["revision"].as_str().unwrap_or("not recorded"),
                                pin["text_sha256"].as_str().unwrap_or("?")
                            )
                        }
                        // A derived claim's pin is its receipt set: citable,
                        // and `verify` reopens each receipt in its place.
                        (_, _, Some(claim)) if pin["receipts"].is_array() => {
                            let token = format!("cite:{corpus}:atlas:{atlas_sha256}:{claim}");
                            item["cite"] = Value::String(token.clone());
                            let receipts: Vec<&str> = pin["receipts"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .filter_map(Value::as_str)
                                .collect();
                            format!(
                                "    cite {token} (derived; rests on {})",
                                receipts.join(", ")
                            )
                        }
                        _ => format!(
                            "    not reopenable: {}",
                            pin["range"].as_str().unwrap_or("the pin has no range")
                        ),
                    }
                }
                None => "    not reopenable: no pin to the source it was read from".to_string(),
            };
            if let Some(n) = n {
                cite_lines.insert(n, line);
            }
        }
    }
    let subject_json = serde_json::to_value(subject).map_err(|e| e.to_string())?;
    // The identities of the current findings about this record, so an archived
    // claim is left out only as a duplicate of one of them.
    let about: Vec<&Value> = claim_atoms
        .iter()
        .filter(|a| a["data"]["subject"] == subject_json["id"])
        .collect();
    let wanted: std::collections::HashSet<&str> = about
        .iter()
        .flat_map(|a| {
            [
                a["data"]["subject"].as_str(),
                a["data"]["attributed_to"].as_str(),
            ]
        })
        .flatten()
        .collect();
    let entities: HashMap<String, Value> = atoms
        .iter()
        .filter(|a| wanted.contains(a.id().as_str()))
        .filter_map(|a| serde_json::to_value(a).ok())
        .filter(|a| a["atom_type"] == "Entity")
        .filter_map(|a| Some((a["data"]["id"].as_str()?.to_string(), a["data"].clone())))
        .collect();
    let entity = |id: &str| entities.get(id).cloned();
    let current_findings: std::collections::HashSet<String> = about
        .iter()
        .map(|a| crate::bundle_history::finding_identity(&a["data"], &entity))
        .collect();
    let history_cache = cache
        .parent()
        .map(|root| root.join("cache").join(crate::bundle_history::HISTORY_DIR));
    json["history"] = crate::bundle_history::history(
        index_root,
        history_cache.as_deref(),
        subject_json["entity_type"].as_str().unwrap_or_default(),
        subject_json["canonical_name"].as_str().unwrap_or_default(),
        &current_findings,
    )?;
    json["reading_scope"] = sources.clone();
    json["absence_basis"] = serde_json::json!({
        "kind": "schema_category_only",
        "semantic_absence_proved": false,
        "meaning": "An unrepresented declared kind is not evidence that a fact is absent; related statements can use another kind"
    });
    // Each item carries its document's declared facts (the recipe's
    // change.document concerns, bundle_sources::declared_facts) in the JSON,
    // and the author beside the item in the text: the join moved from the
    // trailing table to the item it attributes (FINDINGS §36: the table was
    // missed on the largest view). Date, thread and id are already stamped on
    // each item's attributes, so only the author line is added to the text.
    let by_doc: BTreeMap<String, Value> = sources
        .get("documents")
        .and_then(Value::as_array)
        .map(|docs| {
            docs.iter()
                .filter_map(|d| Some((d["id"].as_str()?.to_string(), d["declared"].clone())))
                .collect()
        })
        .unwrap_or_default();
    let mut author_lines = BTreeMap::new();
    if sources.get("documents").is_some() {
        if let Some(items) = json.get_mut("items").and_then(Value::as_array_mut) {
            for item in items {
                let Some(doc) = item
                    .get("document")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                else {
                    continue;
                };
                let declared = by_doc.get(&doc).cloned().unwrap_or_else(
                    || serde_json::json!({ "source": "this document is not in the source view" }),
                );
                if let (Some(n), Some(line)) = (item["n"].as_u64(), author_line(&declared)) {
                    author_lines.insert(n, line);
                }
                item["declared"] = declared;
            }
        }
    }
    // A voice the reader wrote and resolution could not tie to a person is a
    // read, not a name: bundle.rs prints it as "voice [words]", and an answer
    // copied "[Mr. Chief Justice] argued" (FINDINGS §36). The view says what it
    // is, and who read it ("absent parts reported as absent", the strategy).
    let reader = sources
        .get("configured_reader")
        .and_then(Value::as_str)
        .unwrap_or("not recorded")
        .to_string();
    if let Some(items) = json.get_mut("items").and_then(Value::as_array_mut) {
        for item in items {
            let by_model = item.get("read_by").and_then(Value::as_str) == Some("model");
            let Some(voice) = item
                .get("voice")
                .and_then(Value::as_str)
                .map(str::to_string)
            else {
                continue;
            };
            // A voice on a claim the model read is the reader's reading of who
            // says it, resolved or not; a rule's voice is the document's own
            // (its heading or declared author, §25) and is left as it is.
            if let Some(words) = voice.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
                item["voice_read"] = serde_json::json!({
                    "words": words, "resolved": false, "reader": reader
                });
            } else if by_model {
                item["voice_read"] = serde_json::json!({
                    "name": voice, "resolved": true, "reader": reader
                });
            }
        }
    }
    // The citation line goes under each item, after its author line.
    for (n, line) in cite_lines {
        author_lines
            .entry(n)
            .and_modify(|l: &mut String| {
                l.push('\n');
                l.push_str(&line);
            })
            .or_insert(line);
    }
    let mut text = format!(
        "Snapshot: {stamp}\nCitations below are the `cite ...` tokens; an item label (E1, ...) numbers this view only and is not a citation.\n{}",
        mark_read_voices(
            &annotate(&view.render(), &author_lines),
            &model_name(&reader)
        )
    );
    // Read on this record's documents and refused by their kind: the reading
    // is kept and said, so a refusal is never a silent loss (rule 8).
    if let Some(refused) = sources
        .get("refused_by_kind")
        .and_then(Value::as_array)
        .filter(|r| !r.is_empty())
    {
        text.push_str("\nRead, not admitted as their kind (the kind's documents do not admit the document):\n");
        for r in refused {
            let author = &r["author"];
            let who = match author["provenance"].as_str() {
                Some("declared") => format!(
                    "author={} (declared)",
                    author["value"].as_str().unwrap_or("")
                ),
                Some(p) => format!("author {p}"),
                None => "author not named by the declaration".into(),
            };
            text.push_str(&format!(
                "  {} from {} ({who}): \"{}\"\n",
                r["kind"].as_str().unwrap_or("?"),
                r["document"].as_str().unwrap_or("?"),
                r["content"].as_str().unwrap_or("")
            ));
        }
    }
    if let Some(history) = json["history"].as_array().filter(|h| !h.is_empty()) {
        text.push_str(
            "\nHistory (findings from source revisions this corpus has moved past; not current):\n",
        );
        for h in history {
            let pin = &h["pin"];
            let at = match (pin["start"].as_u64(), pin["end"].as_u64()) {
                (Some(s), Some(e)) => format!(
                    "text {} [{s}, {e})",
                    pin["text_sha256"].as_str().unwrap_or("?")
                ),
                _ => pin["range"]
                    .as_str()
                    .unwrap_or("no citation range")
                    .to_string(),
            };
            text.push_str(&format!(
                "  [{}] \"{}\" ({}; {}{}; snapshot {}; {at})\n",
                h["status"].as_str().unwrap_or("?"),
                h["quote"].as_str().unwrap_or(""),
                h["voice"].as_str().unwrap_or("no voice"),
                pin["document"].as_str().unwrap_or("unpinned"),
                pin["revision"]
                    .as_str()
                    .map(|r| format!(" at revision {r}"))
                    .unwrap_or_default(),
                h["snapshot"].as_str().unwrap_or("?"),
            ));
            match h["cite"].as_str() {
                Some(token) => text.push_str(&format!("    cite {token}\n")),
                None => text.push_str("    not reopenable: no pin range\n"),
            }
        }
    }
    if let Some(documents) = sources.get("documents").and_then(Value::as_array) {
        text.push_str(&render_scope(documents));
    } else {
        text.push_str(&format!(
            "\nSource/read scope unavailable: {}\n",
            sources["reason"]
        ));
    }
    let held = CachedBundle {
        format: FORMAT.into(),
        request: request.into(),
        snapshot: stamp.clone(),
        json,
        text,
    };
    std::fs::create_dir_all(cache).map_err(|e| format!("{}: {e}", cache.display()))?;
    let bytes = serde_json::to_vec_pretty(&held).map_err(|e| e.to_string())?;
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&tmp, bytes).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, &path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok((held, false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn atlas(path: &Path, revision: u64) {
        let atoms = json!({ "atoms": [{ "atom_type": "Entity", "data": {
            "id": "entity-thread", "canonical_name": "Thread", "entity_type": "issue",
            "first_appearance": { "chunk_id": "s1" }, "description": "", "salience": 0.0,
            "enrichment_depth": "structural", "attributes": { "revision": revision }
        }}] });
        std::fs::write(path.join("atoms.json"), serde_json::to_vec(&atoms).unwrap()).unwrap();
        std::fs::write(path.join("edges.json"), br#"{"edges":[]}"#).unwrap();
    }

    #[test]
    fn the_same_query_reuses_evidence_but_an_edited_graph_never_does() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("cache");
        atlas(dir.path(), 1);
        let (first, hit) = read_or_build(dir.path(), &cache, "Thread").unwrap();
        assert!(!hit);
        let (again, hit) = read_or_build(dir.path(), &cache, "Thread").unwrap();
        assert!(hit);
        assert_eq!(first.json, again.json);
        assert_eq!(first.text, again.text);
        atlas(dir.path(), 2);
        let (edited, hit) = read_or_build(dir.path(), &cache, "Thread").unwrap();
        assert!(!hit, "old evidence must not answer a changed graph");
        assert_ne!(first.snapshot, edited.snapshot);
        assert_eq!(edited.json["subject"]["attributes"]["revision"], 2);
    }

    #[test]
    fn an_items_author_line_goes_after_its_own_block_and_nowhere_else() {
        let text = "argument:\n  [E1] a {t=1}\n        \"a\" (in d1; read by model)\n  [E2] b\n        \"b\" (in d2)\n\nvote:\n  [E3] c\n        \"c\" (in d3)\n";
        let lines = BTreeMap::from([
            (1, "{author=X (declared)}".to_string()),
            (3, "{author not declared}".to_string()),
        ]);
        let got = annotate(text, &lines);
        assert_eq!(
            got,
            "argument:\n  [E1] a {t=1}\n        \"a\" (in d1; read by model)\n        {author=X (declared)}\n  [E2] b\n        \"b\" (in d2)\n\nvote:\n  [E3] c\n        \"c\" (in d3)\n        {author not declared}\n"
        );
        assert_eq!(
            annotate(text, &BTreeMap::new()),
            text,
            "no declared facts: the view is unchanged"
        );
        let tensions = "  [E1] a\n        \"a\" (in d1)\n\nTensions:\n  [E1] <-> [E3]\n";
        assert_eq!(
            annotate(tensions, &lines),
            "  [E1] a\n        \"a\" (in d1)\n        {author=X (declared)}\n\nTensions:\n  [E1] <-> [E3]\n",
            "a line that only cites items is no item block"
        );
        assert_eq!(
            author_line(&json!({ "date": { "provenance": "declared" } })),
            None,
            "no author named: no line"
        );
        assert_eq!(
            author_line(&json!({ "author": { "value": null, "provenance": "not declared" } }))
                .unwrap(),
            "{author not declared}"
        );
    }

    #[test]
    fn an_unresolved_read_voice_is_shown_as_a_read_not_a_name() {
        let text = "  [E37] x\n        \"x\" (in 18437__0_040; voice [Mr. Chief Justice]; read by model)\n  [E4] y\n        \"y\" (in k; voice Potter Stewart; read by model)\n";
        let got = mark_read_voices(text, "flash");
        assert!(got.contains("(in 18437__0_040; voice read as \"Mr. Chief Justice\" by flash, not resolved to a person; read by model)"));
        assert!(
            got.contains("voice Potter Stewart, as the reader named it; read by model)"),
            "a resolved voice the model read is marked as its reading"
        );
        let rule = "        \"z\" (in k; voice Potter Stewart; read by rule:delivered)\n";
        assert_eq!(
            mark_read_voices(rule, "flash"),
            rule,
            "a rule's voice is the document's own, left as it is"
        );
        assert!(!got.contains("[Mr. Chief Justice]"));
        assert_eq!(
            mark_read_voices("no voices here", "flash"),
            "no voices here"
        );
        assert_eq!(
            model_name("/m/Qwen3.8-Flash-Next/Qwen3.8-Flash-Next-UD-Q4_K_XL-00001-of-00004.gguf"),
            "Qwen3.8-Flash-Next-UD-Q4_K_XL"
        );
        assert_eq!(model_name("flash"), "flash");
        assert_eq!(model_name("/m/qwen-7b.gguf"), "qwen-7b");
    }

    #[test]
    fn the_host_rendering_changes_only_with_format() {
        let view = "argument:\n  [E1] a\n        \"a\" (in d1; voice [Mr. X]; read by model)\n  [E2] b\n        \"b\" (in d2; voice Y; read by model)\n  [E3] c\n        \"c\" (in d3; voice Z; read by rule:r)\n\nTensions:\n  [E1] <-> [E3]\n";
        let lines = BTreeMap::from([
            (
                1,
                author_line(
                    &json!({ "author": { "value": "<INAUDIBLE>", "provenance": "declared" } }),
                )
                .unwrap(),
            ),
            (
                2,
                author_line(&json!({ "author": { "value": null, "provenance": "not declared" } }))
                    .unwrap(),
            ),
            (
                3,
                author_line(
                    &json!({ "author": { "value": null, "provenance": "declared empty" } }),
                )
                .unwrap(),
            ),
        ]);
        // The source/read scope is host rendering too (v13, v15), so it is pinned with the items.
        let docs = [
            json!({ "id": "d1", "author": "A", "date": null, "readings": [{ "section": "s1", "status": "read", "reason": null, "claims": 2, "refused_count": 1, "refused": [{ "kind": "vote", "reason": "why" }], "contract": "c", "context": "x" }] }),
            json!({ "id": "d2", "author": "A", "date": "1970-01-02", "readings": [{ "section": "s1", "status": "nothing_applicable", "reason": "none stated", "claims": 0, "refused_count": 0, "refused": [], "contract": "c", "context": "y" }] }),
        ];
        let shown = mark_read_voices(
            &annotate(view, &lines),
            &model_name("/m/R-00001-of-00002.gguf"),
        ) + &render_scope(&docs);
        let hash = format!("{:x}", Sha256::digest(shown.as_bytes()));
        if FORMAT == RENDERING_PIN.0 {
            assert_eq!(
                hash, RENDERING_PIN.1,
                "the host rendering changed under an unchanged FORMAT ({FORMAT}): bump FORMAT, then re-pin RENDERING_PIN.\n{shown}"
            );
        } else {
            panic!("FORMAT is {FORMAT}: re-pin RENDERING_PIN to (\"{FORMAT}\", \"{hash}\")");
        }
    }

    #[test]
    fn the_grouped_scope_names_every_document_once_with_its_own_readings() {
        // Readings as the store writes them: each carries its contract and
        // context sha256, which differ by document (v14 grouped none of them).
        let read = |status: &str, claims: u64, ctx: &str| {
            json!([{ "section": "sec_1", "status": status, "reason": "r", "claims": claims,
                     "refused_count": 0, "refused": [], "contract": "k", "context": ctx }])
        };
        let mut docs = vec![
            json!({ "id": "d1", "author": "A", "date": null, "canonical_text_sha256": "aa", "readings": read("nothing_applicable", 0, "c1") }),
            json!({ "id": "d2", "author": "A", "date": null, "canonical_text_sha256": "bb", "readings": read("read", 3, "c2") }),
            json!({ "id": "d3", "author": "A", "date": null, "canonical_text_sha256": "cc", "readings": read("nothing_applicable", 0, "c3") }),
            json!({ "id": "d4", "author": "B", "date": "1970-01-02", "canonical_text_sha256": "dd", "readings": read("nothing_applicable", 0, "c4") }),
            json!({ "id": "d5", "author": "A", "date": "1970-01-02", "canonical_text_sha256": "ee", "readings": read("could_not_judge", 0, "c5") }),
        ];
        docs.push(json!({ "id": "d6", "author": "A", "date": null, "readings": [
            { "section": "sec_1", "status": "read", "reason": null, "claims": 1, "refused_count": 2,
              "refused": [{ "kind": "vote", "reason": "not an exact passage" }, { "kind": "argument", "reason": "no field" }],
              "contract": "k", "context": "c6", "pass": "late" },
            { "section": "sec_2", "status": "nothing_applicable", "reason": "none stated", "claims": 0,
              "refused_count": 0, "refused": [], "contract": "k", "context": "c7" }] }));
        let text = render_scope(&docs);
        // Each document id is named exactly once, under the line holding its own author, date and readings.
        let mut seen = BTreeMap::new();
        let mut key = "";
        for line in text.lines() {
            if let Some(ids) = line
                .trim_start()
                .split_once(" document(s): ")
                .map(|(_, ids)| ids)
            {
                for id in ids.split(' ') {
                    assert!(
                        seen.insert(id.to_string(), key.to_string()).is_none(),
                        "{id} named twice:\n{text}"
                    );
                }
            } else if line.starts_with("  ") {
                key = line.trim_start();
            }
        }
        assert_eq!(seen.len(), docs.len(), "{text}");
        // What an absence answer needs, per document: its author and date, and
        // for each reading its section, class, claim and refusal counts, each
        // refusal's reason and the reading's reason.
        for doc in &docs {
            let key = &seen[doc["id"].as_str().unwrap()];
            assert!(key.contains(&format!("author={}", doc["author"])), "{key}");
            assert_eq!(key.contains("date="), !doc["date"].is_null(), "{key}");
            for r in doc["readings"].as_array().unwrap() {
                let line = format!(
                    "{} {}, {} claim(s)",
                    r["section"].as_str().unwrap(),
                    r["status"].as_str().unwrap(),
                    r["claims"]
                );
                assert!(key.contains(&line), "{line} not in {key}");
                if let Some(reason) = r["reason"].as_str() {
                    assert!(key.contains(&format!("({reason})")), "{key}");
                }
                if r["refused_count"] != 0 {
                    assert!(
                        key.contains(&format!(", {} refused", r["refused_count"])),
                        "{key}"
                    );
                }
                for x in r["refused"].as_array().unwrap() {
                    let why = format!(
                        "{}: {}",
                        x["kind"].as_str().unwrap(),
                        x["reason"].as_str().unwrap()
                    );
                    assert!(key.contains(&why), "{why} not in {key}");
                }
            }
        }
        assert!(
            seen["d6"].contains("pass=\"late\""),
            "a field the renderer does not know is shown, not dropped: {}",
            seen["d6"]
        );
        // The hashes are the JSON's: without them documents read alike group together.
        assert!(text.contains("6 document(s) in 5 group(s)"), "{text}");
        assert_eq!(seen["d1"], seen["d3"], "{text}");
        for h in ["sha256", "contract", "context", "\"k\"", "c1"] {
            assert!(!text.contains(h), "{h} in {text}");
        }
    }

    #[test]
    fn an_unknown_record_is_not_cached_as_an_empty_answer() {
        let dir = tempfile::tempdir().unwrap();
        atlas(dir.path(), 1);
        assert!(read_or_build(dir.path(), &dir.path().join("cache"), "missing").is_err());
        assert!(!dir.path().join("cache").exists());
    }
}
