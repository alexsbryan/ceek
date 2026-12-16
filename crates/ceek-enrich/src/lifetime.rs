// SPDX-License-Identifier: AGPL-3.0-or-later
//! A claim's first and last snapshot: the first and the last state of the
//! source, in the order the index moved through them, in which the same claim
//! was held. The operator took this act on 2026-11-24 (EVIDENCE_BARS.md
//! section 9, `first_snapshot`, `last_snapshot`).
//!
//! Why: an archive per snapshot says what the store held at each state, but a
//! claim did not say how long it had held; "what changed since last night"
//! needed every archive opened by hand.
//!
//! - **The same claim** across reads is its kind, subject record, document and
//!   quote. A claim's id is not used: a re-read numbers its claims afresh. The
//!   subject record's id is derived from its name and type, so it holds
//!   across reads.
//! - **The states** are `revisions/snapshots/order.jsonl` (each update appends
//!   the state it left), then the current one. A state holds the claims of
//!   its archived `atlas` family; the current state holds the live store's.
//! - Nothing is guessed. An index that keeps no order gives no lifetimes. A
//!   state with no archive, or with two, is named in `unrecorded` and skipped,
//!   so a claim's first snapshot is the first *recorded* state holding it.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use corpus_engine::enrichment::atlas::atoms::AtomEnvelope;
use serde_json::{Value, json};

/// The identity of a claim atom, or `None` for any other atom.
pub fn identity(atom: &AtomEnvelope) -> Option<(String, String)> {
    let AtomEnvelope::Claim(_) = atom else {
        return None;
    };
    let v = serde_json::to_value(atom).ok()?;
    let d = &v["data"];
    let document = d["attributes"]["document_id"]
        .as_str()
        .or_else(|| d["evidence"][0]["source_doc_id"].as_str());
    let key = json!([
        d["claim_kind"],
        d["subject"],
        document,
        d["quotable_excerpt"]
    ]);
    Some((d["id"].as_str()?.to_string(), key.to_string()))
}

fn identities(atoms: &[AtomEnvelope]) -> HashSet<String> {
    atoms.iter().filter_map(identity).map(|(_, k)| k).collect()
}

/// The claim identities each archived `atlas` family holds, by its snapshot.
///
/// Why kept: an archive is written once and never changed (its directory is
/// named by the sha256 of its files), but every query read every archive's
/// atoms again to know which claims it held, about 2 s an archive on
/// llama.cpp's 57,000 atoms (rung 12's live harness, 2026-11-29: 8 s of a
/// 21 s query with three archives, and an hourly snapshot adds one an hour).
/// The identities of each are kept beside the Phase 1 cache under
/// `claim-identities/`, with the names, sizes and modification times of the
/// family's files: a family whose files differ from what the entry names is
/// read again, never served from it.
fn archived_identities(index_root: &Path) -> Result<HashMap<String, Vec<HashSet<String>>>, String> {
    use corpus_index::index::history;
    let mut archived: HashMap<String, Vec<HashSet<String>>> = HashMap::new();
    let root = history::snapshots_dir(index_root);
    if !root.is_dir() {
        return Ok(archived);
    }
    let corpus = index_root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let cache = sovereign_enrichment_catalog::paths::enrichment_root(&corpus)
        .join("cache")
        .join(IDENTITIES_DIR);
    for snapshot in dirs(&root)? {
        for archive in dirs(&root.join(&snapshot))? {
            let archive_root = root.join(&snapshot).join(&archive);
            let names =
                corpus_index::index::ontology_names(&archive_root).map_err(|e| e.to_string())?;
            if !names.iter().any(|n| n == "atlas") {
                continue;
            }
            let family = corpus_index::index::ontology_family_dir(&archive_root, "atlas");
            let key = listing(&family)?;
            let file = cache.join(format!("{snapshot}-{archive}.json"));
            let held = std::fs::read(&file)
                .ok()
                .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
                .filter(|v| v["format"] == IDENTITIES_FORMAT && v["files"] == key)
                .and_then(|v| {
                    v["identities"].as_array().map(|a| {
                        a.iter()
                            .filter_map(|x| x.as_str().map(str::to_string))
                            .collect::<HashSet<String>>()
                    })
                });
            let set = match held {
                Some(set) => set,
                None => {
                    let Some(layer) =
                        corpus_index::index::read_ontology_layer(&archive_root, "atlas")
                            .map_err(|e| e.to_string())?
                    else {
                        continue;
                    };
                    let atoms: Vec<AtomEnvelope> = layer
                        .rows
                        .iter()
                        .filter(|r| r.record_type == "atom")
                        .map(|r| {
                            serde_json::from_str(&r.payload)
                                .map_err(|e| format!("{}: {e}", r.record_id))
                        })
                        .collect::<Result<_, _>>()?;
                    let set = identities(&atoms);
                    let mut sorted: Vec<&String> = set.iter().collect();
                    sorted.sort();
                    let body =
                        json!({ "format": IDENTITIES_FORMAT, "files": key, "identities": sorted });
                    // A failure to keep it costs the next query a read, nothing else.
                    if std::fs::create_dir_all(&cache).is_ok() {
                        let tmp = file.with_extension("tmp");
                        if std::fs::write(&tmp, body.to_string()).is_ok() {
                            let _ = std::fs::rename(&tmp, &file);
                        }
                    }
                    set
                }
            };
            archived.entry(snapshot.clone()).or_default().push(set);
        }
    }
    Ok(archived)
}

const IDENTITIES_DIR: &str = "claim-identities";
const IDENTITIES_FORMAT: &str = "claim-identities-v1";

fn dirs(dir: &Path) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| {
            e.file_name()
                .to_str()
                .filter(|n| !n.starts_with('.'))
                .map(str::to_string)
        })
        .collect();
    out.sort();
    Ok(out)
}

/// Every file under `dir` with its size and modification time, sorted.
pub(crate) fn listing(dir: &Path) -> Result<Value, String> {
    let mut out = Vec::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d)
            .map_err(|e| format!("{}: {e}", d.display()))?
            .flatten()
        {
            let p = e.path();
            let m = e.metadata().map_err(|e| format!("{}: {e}", p.display()))?;
            if m.is_dir() {
                todo.push(p);
            } else {
                let rel = p
                    .strip_prefix(dir)
                    .unwrap_or(&p)
                    .to_string_lossy()
                    .into_owned();
                let t = m
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_nanos() as u64)
                    .unwrap_or(0);
                out.push(json!([rel, m.len(), t]));
            }
        }
    }
    out.sort_by_key(|v| v.to_string());
    Ok(Value::Array(out))
}

/// The states and what each held.
pub struct Lifetimes {
    states: Vec<(String, Option<HashSet<String>>)>,
}

impl Lifetimes {
    /// `None` when the index keeps no snapshot order.
    pub fn of(index_root: &Path, live: &[AtomEnvelope]) -> Result<Option<Self>, String> {
        use corpus_index::index::history;
        let Some(order) = history::snapshot_order(index_root).map_err(|e| e.to_string())? else {
            return Ok(None);
        };
        let archived = archived_identities(index_root)?;
        let mut states: Vec<(String, Option<HashSet<String>>)> = order
            .into_iter()
            .map(|s| {
                let held = match archived.get(&s).map(Vec::as_slice) {
                    Some([one]) => Some(one.clone()),
                    _ => None,
                };
                (s, held)
            })
            .collect();
        let current = history::source_snapshot(index_root).map_err(|e| e.to_string())?;
        if let Some(c) = current {
            // After an update in place (`update`, `reindex`) the live records
            // store is still the one read at the departing snapshot until the
            // corpus is read again: it says nothing of the current documents,
            // so the current state is unrecorded rather than holding the old
            // claims. Told by `ontology/atlas` bound to another snapshot whose
            // archived claims are exactly the live ones (a re-read that
            // happened to state the very same claims reads as unrecorded too,
            // which errs toward saying less).
            let live_set = identities(live);
            let stale = history::bound_snapshot(index_root, "atlas")
                .map_err(|e| e.to_string())?
                .filter(|b| *b != c)
                .and_then(|b| archived.get(&b))
                .is_some_and(|sets| sets.iter().any(|s| *s == live_set));
            states.push((c, (!stale).then_some(live_set)));
        }
        Ok(Some(Self { states }))
    }

    /// The first and last state holding claim identity `key`.
    pub fn span(&self, key: &str) -> (Option<&str>, Option<&str>) {
        let mut held = self
            .states
            .iter()
            .filter(|(_, set)| set.as_ref().is_some_and(|s| s.contains(key)))
            .map(|(s, _)| s.as_str());
        let first = held.next();
        let last = held.last().or(first);
        (first, last)
    }

    /// The states whose claims are not known (no archive, or two).
    pub fn unrecorded(&self) -> Vec<&str> {
        self.states
            .iter()
            .filter(|(_, set)| set.is_none())
            .map(|(s, _)| s.as_str())
            .collect()
    }

    /// Every state, oldest first.
    pub fn order(&self) -> Vec<&str> {
        self.states.iter().map(|(s, _)| s.as_str()).collect()
    }
}

/// Put `first_snapshot` and `last_snapshot` on each cite of `out`'s rows, and
/// the order and the unrecorded states on `out["lifetime"]`. `atoms` are the
/// atoms the query ran over (an archive's, under `--snapshot`); `live` the
/// current store's.
pub fn attach(
    out: &mut Value,
    index_root: &Path,
    atoms: &[AtomEnvelope],
    live: &[AtomEnvelope],
) -> Result<(), String> {
    let Some(lifetimes) = Lifetimes::of(index_root, live)? else {
        out["lifetime"] = json!({
            "not_judged": "the index keeps no snapshot order (built before 2026-11-24, or never updated)"
        });
        return Ok(());
    };
    let keys: HashMap<String, String> = atoms.iter().filter_map(identity).collect();
    for row in out["rows"].as_array_mut().into_iter().flatten() {
        for cite in row["cites"].as_array_mut().into_iter().flatten() {
            let span = cite["claim"]
                .as_str()
                .and_then(|id| keys.get(id))
                .map(|k| lifetimes.span(k));
            let (first, last) = span.unwrap_or((None, None));
            cite["first_snapshot"] = json!(first);
            cite["last_snapshot"] = json!(last);
        }
    }
    out["lifetime"] = json!({
        "order": lifetimes.order(),
        "unrecorded": lifetimes.unrecorded(),
    });
    Ok(())
}
