// SPDX-License-Identifier: AGPL-3.0-or-later
//! `ceek-enrich disagreements <corpus> --against <store-dir> [--json]`: where
//! two readers of one corpus disagree, claim by claim. The operator's
//! Addition of 2026-11-26 (spec/ONTOLOGY.md 4.5), for promise 14.
//!
//! Why: a second reader's read is evidence about the first only if the two
//! can be laid side by side: which claims both made, which only one made, and
//! what the other reader did with that window. Without it a second read is a
//! second graph and nothing says where the two part.
//!
//! This store (`<corpus>` under `SOVEREIGN_DATA_DIR`) is reader B; the store
//! at `--against` is reader A. Both must be built from the same source
//! snapshot, recipe and window list, or the verb refuses and names what
//! differs: claims read from different texts or windows do not compare.
//!
//! A claim is **shared** when the other read holds a claim with the same
//! document (its pin's `document` and `text_sha256`), the same kind, the same
//! resolved subject and the same other ends (the records its declared `ref`
//! attributes resolved to), and a quote whose pinned span overlaps its own
//! (spans that only touch do not overlap). Each claim pairs at most once: by
//! greatest overlap, then by claim id.
//!
//! A side the bench derived (spec/ONTOLOGY.md 4.3) has no quote, so it is
//! compared by what it concludes and what it rests on (the operator's
//! extension of 4.5, 2026-11-26): its **conclusion** is its kind, subject,
//! other ends (the member) and side; its **grounding** is the opinion of the
//! Court's documents and the documents searched (`rests_on`), each a set of
//! document id and text sha256. Both equal: shared, no record. Same
//! conclusion on another grounding: a record on each side, `derived on other
//! papers`, naming both groundings. A conclusion the other did not derive: a
//! record, `not derived by the other`, naming what the other has for that
//! subject and member (another side, stated or derived; its bench pending
//! and why; or nothing). Only a claim with no pinned span that the bench did
//! not derive (a pin that gave a reason) is still counted not compared.
//!
//! Every unshared claim is one `disagreement` record in
//! `indexes/<corpus>/atlas/disagreements.jsonl`, after one head line: the
//! claim (its id in the store that holds it, kind, subject, other ends, quote,
//! pin), who holds it, its window and the window's documents, both readers'
//! identities on that window (each recorded answer to the window's question:
//! its key, the model that answered it and the server that served it) and the
//! other reader's outcome there, a closed set ([`OTHER`]).
//!
//! The head also lists, per side, where that read disagrees with itself: each
//! record its graph gives two or more values of an attribute the recipe
//! declares `exclusive` (one value per record), with the statements giving
//! each ([`EXCLUSIVE_CONFLICTS`]). Reported, never settled.
//!
//! Model-free: the window's question keys are composed as the read composed
//! them (`document_read::question_keys`) and looked up in each store's
//! answers. The comparison settles nothing into the graph: B's atoms and
//! edges are read, never written; the records sit beside them.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sovereign_enrichment_catalog::paths;

const USAGE: &str = "usage: ceek-enrich disagreements <corpus> --against <store-dir> [--json]";

/// The file the records are written to, beside `derived_decisions.jsonl`.
pub const FILE: &str = corpus_engine::publish::DISAGREEMENTS_FILE;
/// The record kind of a line.
pub const RECORD: &str = "disagreement";
/// The record kind of the head line.
pub const HEAD: &str = "disagreements_head";

/// The other reader's outcome on a claim it does not share: the closed set.
/// The first three are a read claim's, judged on its window; the last two a
/// derived side's, judged on the other's derived sides and bench.
pub const OTHER: [&str; 5] = [NOT_STATED, READ_FAILED, NOT_READ, NOT_DERIVED, OTHER_PAPERS];
/// The other read the window (the claim's document read, or judged as
/// stating nothing of the kinds it admits) and holds no claim sharing it.
pub const NOT_STATED: &str = "not stated by the other";
/// The other's read of the window failed, or could not judge the claim's
/// document.
pub const READ_FAILED: &str = "other read failed";
/// The other never read the window, or its read did not reach the claim's
/// document.
pub const NOT_READ: &str = "other not read";
/// A derived side whose conclusion (kind, subject, member, side) the other
/// did not derive: it derived another side, stated one, left the bench
/// pending, or has nothing for that subject and member.
pub const NOT_DERIVED: &str = "not derived by the other";
/// A derived side the other derived too, with the same conclusion, but
/// resting on other papers (another opinion of the Court, or another set of
/// documents searched).
pub const OTHER_PAPERS: &str = "derived on other papers";

/// The head's key, on each side, for the records that side's graph gives two
/// or more values of an attribute the recipe declares `exclusive`: a
/// conflict in the source as that reader read it, listed, never settled
/// (`ontology_query::exclusive_conflicts`; the operator's frame act,
/// 2026-12-06).
pub const EXCLUSIVE_CONFLICTS: &str = "exclusive_conflicts";

/// The bench's receipt of a derived side, on `derived_decisions.jsonl`
/// (`sovereign-enrichment-build` `DERIVED_FILE`, private there).
const DERIVED_FILE: &str = "derived_decisions.jsonl";

pub fn run(args: &[String]) -> i32 {
    let json_out = args.iter().any(|a| a == "--json");
    let mut corpus = None;
    let mut against = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--json" => {}
            "--against" => against = it.next().cloned(),
            other if other.starts_with("--") => {
                eprintln!("ceek-enrich disagreements: unknown flag `{other}`\n{USAGE}");
                return 2;
            }
            other if corpus.is_none() => corpus = Some(other.to_string()),
            _ => {
                eprintln!("{USAGE}");
                return 2;
            }
        }
    }
    let (Some(corpus), Some(against)) = (corpus, against) else {
        eprintln!("{USAGE}");
        return 2;
    };
    match disagreements(&corpus, Path::new(&against)) {
        Ok(head) => {
            if json_out {
                println!("{head}");
            } else {
                print!("{}", render(&head));
            }
            0
        }
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

/// One store's paths: its data root, and its index and enrichment workspace
/// for the corpus.
struct Store {
    root: PathBuf,
    index: PathBuf,
    enrichment: PathBuf,
}

impl Store {
    /// The store at `dir`: a data root (it holds `indexes/<corpus>`), or a
    /// directory whose `data/` is one.
    fn at(dir: &Path, corpus: &str) -> Result<Self, String> {
        let root = [dir.to_path_buf(), dir.join("data")]
            .into_iter()
            .find(|d| d.join("indexes").join(corpus).is_dir())
            .ok_or_else(|| {
                format!(
                    "{} holds no store of {corpus} (no indexes/{corpus} in it or in its data/)",
                    dir.display()
                )
            })?;
        Ok(Self {
            root: root.clone(),
            index: root.join("indexes").join(corpus),
            enrichment: root.join("enrichment").join(corpus),
        })
    }

    fn atlas(&self) -> PathBuf {
        self.index.join("atlas")
    }
}

/// What two stores must share to be compared.
#[derive(Debug, Clone, PartialEq)]
pub struct Identity {
    pub source_snapshot: Option<String>,
    pub recipe_sha256: Option<String>,
    /// Each window's id and the chunks it reads, in manifest order.
    pub windows: Vec<(String, Vec<u64>)>,
}

/// The store's identity. Its recipe is the sha256 an install from layers
/// stamped, else that of the recipe registered under its data root (an
/// install from the source registers it and stamps nothing).
fn identity(store: &Store, corpus: &str) -> Result<Identity, String> {
    let source_snapshot = corpus_index::index::history::source_snapshot(&store.index)
        .map_err(|e| format!("{}: {e}", store.index.display()))?;
    let recipe_sha256 =
        corpus_index::corpus::Corpus::recipe_sha256_in(&store.index).or_else(|| {
            let path =
                corpus_engine::recipe_install::recipe_path_in(&store.root.join("recipes"), corpus);
            std::fs::read_to_string(path)
                .ok()
                .map(|text| corpus_index::corpus::recipe_sha256(&text))
        });
    let path = store.index.join("chapters.json");
    let manifest: Value = read_json(&path)?;
    let windows = manifest["chapters"]
        .as_array()
        .ok_or_else(|| format!("{} lists no chapters", path.display()))?
        .iter()
        .map(|c| {
            (
                c["id"].as_str().unwrap_or_default().to_string(),
                c["chunk_ids"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_u64)
                    .collect(),
            )
        })
        .collect();
    Ok(Identity {
        source_snapshot,
        recipe_sha256,
        windows,
    })
}

/// Refuse two stores that were not built from the same source snapshot,
/// recipe and window list, naming each that differs. A store with no
/// snapshot or no recipe stamp is refused too: an absence is not a match.
pub fn refuse_unless_same(a: &Identity, b: &Identity) -> Result<(), String> {
    let mut differs = Vec::new();
    match (&a.source_snapshot, &b.source_snapshot) {
        (Some(x), Some(y)) if x == y => {}
        (x, y) => differs.push(format!(
            "the source snapshot ({} against {})",
            x.as_deref().unwrap_or("none"),
            y.as_deref().unwrap_or("none")
        )),
    }
    match (&a.recipe_sha256, &b.recipe_sha256) {
        (Some(x), Some(y)) if x == y => {}
        (x, y) => differs.push(format!(
            "the recipe sha256 ({} against {})",
            x.as_deref().unwrap_or("no recipe stamp"),
            y.as_deref().unwrap_or("no recipe stamp")
        )),
    }
    if a.windows != b.windows {
        let first = a
            .windows
            .iter()
            .zip(&b.windows)
            .find(|(x, y)| x != y)
            .map(|(x, y)| format!("; first at {} against {}", x.0, y.0))
            .unwrap_or_default();
        differs.push(format!(
            "the window list ({} windows against {}{first})",
            a.windows.len(),
            b.windows.len()
        ));
    }
    if differs.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "refused: reader A and reader B differ in {}; reads of different texts or windows do not compare",
            differs.join(", ")
        ))
    }
}

/// A reader's outcome on one window, as its Phase 1 cache holds it.
#[derive(Debug, Clone, PartialEq)]
pub enum Read {
    /// The window was read: each document's status and reason.
    Read(HashMap<String, (String, Option<String>)>),
    /// The window's read failed, with why.
    Failed(String),
}

/// One reader as the comparison sees it.
#[derive(Debug, Default)]
pub struct Reader {
    /// The chat model the store's config names.
    pub chat_model: String,
    /// The store's claim atoms (atoms.json's `Claim` atoms), as JSON.
    pub claims: Vec<Value>,
    /// Entity id -> canonical name.
    pub names: HashMap<String, String>,
    /// Window id -> the reader's outcome there; absent: never read.
    pub reads: HashMap<String, Read>,
    /// Window question key -> each recorded answer (model, server).
    pub answers: HashMap<String, Vec<(Option<String>, Option<String>)>>,
    /// Subject record -> its bench line on `derived_decisions.jsonl` (the
    /// outcome, the members' sides and the reasons).
    pub benches: HashMap<String, Value>,
}

/// The fields of a bench's side kind (spec/ONTOLOGY.md 4.3, `[bench]`): its
/// `ref` naming the member and its field holding the side.
#[derive(Debug, Clone)]
pub struct BenchFields {
    pub member: String,
    pub side: String,
}

/// Each side kind a bench derives, by claim kind.
pub type Benches = HashMap<String, BenchFields>;

/// One window: its documents and the keys of the questions its read asks.
#[derive(Debug, Clone, Default)]
pub struct Window {
    pub documents: Vec<String>,
    pub keys: Vec<String>,
}

/// The `ref` attributes of each claim kind, by name: what a claim's other
/// ends are read from.
pub type Refs = HashMap<String, Vec<String>>;

/// What a claim is compared by, and its span.
struct Sig {
    group: String,
    span: (u64, u64),
}

fn other_ends(attrs: &Value, refs: &[String]) -> Vec<(String, Vec<String>)> {
    let mut out: Vec<(String, Vec<String>)> = refs
        .iter()
        .map(|name| {
            let mut v: Vec<String> = match &attrs[name] {
                Value::String(s) => vec![s.clone()],
                Value::Array(a) => a
                    .iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect(),
                _ => Vec::new(),
            };
            v.sort();
            (name.clone(), v)
        })
        .collect();
    out.sort();
    out
}

fn sig(claim: &Value, refs: &Refs) -> Option<Sig> {
    let d = &claim["data"];
    let pin = &d["attributes"][corpus_engine::enrichment::atlas::resolution_rules::PIN_ATTRIBUTE];
    let (start, end) = (pin["start"].as_u64()?, pin["end"].as_u64()?);
    if end <= start {
        return None;
    }
    let kind = d["claim_kind"].as_str().unwrap_or_default();
    let ends = other_ends(
        &d["attributes"],
        refs.get(kind).map(Vec::as_slice).unwrap_or_default(),
    );
    let group = serde_json::to_string(&json!([
        pin["document"],
        pin["text_sha256"],
        kind,
        d["subject"],
        ends,
    ]))
    .unwrap_or_default();
    Some(Sig {
        group,
        span: (start, end),
    })
}

/// How far two spans overlap: zero when they are apart or only touch.
pub fn overlap(a: (u64, u64), b: (u64, u64)) -> u64 {
    a.1.min(b.1).saturating_sub(a.0.max(b.0))
}

fn id_of(claim: &Value) -> &str {
    claim["data"]["id"].as_str().unwrap_or_default()
}

fn kind_of(claim: &Value) -> &str {
    claim["data"]["claim_kind"].as_str().unwrap_or_default()
}

/// The pairs of shared claims, as indexes into `a` and `b`: candidates are
/// claims of one group whose spans overlap; each claim pairs at most once, by
/// greatest overlap, then by B's claim id, then by A's.
fn pair(a: &[(usize, Sig)], b: &[(usize, Sig)], ca: &[Value], cb: &[Value]) -> Vec<(usize, usize)> {
    let mut by_group: HashMap<&str, Vec<&(usize, Sig)>> = HashMap::new();
    for x in a {
        by_group.entry(x.1.group.as_str()).or_default().push(x);
    }
    let mut candidates: Vec<(u64, &str, &str, usize, usize)> = Vec::new();
    for y in b {
        for x in by_group.get(y.1.group.as_str()).into_iter().flatten() {
            let o = overlap(x.1.span, y.1.span);
            if o > 0 {
                candidates.push((o, id_of(&cb[y.0]), id_of(&ca[x.0]), x.0, y.0));
            }
        }
    }
    candidates.sort_by(|p, q| q.0.cmp(&p.0).then(p.1.cmp(q.1)).then(p.2.cmp(q.2)));
    let (mut used_a, mut used_b) = (HashSet::new(), HashSet::new());
    let mut out = Vec::new();
    for (_, _, _, ia, ib) in candidates {
        if used_a.contains(&ia) || used_b.contains(&ib) {
            continue;
        }
        used_a.insert(ia);
        used_b.insert(ib);
        out.push((ia, ib));
    }
    out
}

/// The window a claim was read in: its evidence's chunk when that is a
/// window, else the one window holding its document.
fn window_of(claim: &Value, windows: &BTreeMap<String, Window>) -> Option<String> {
    let d = &claim["data"];
    if let Some(w) = d["evidence"][0]["chunk_id"]
        .as_str()
        .filter(|w| windows.contains_key(*w))
    {
        return Some(w.to_string());
    }
    let doc = d["attributes"][corpus_engine::enrichment::atlas::resolution_rules::PIN_ATTRIBUTE]
        ["document"]
        .as_str()?;
    let holding: Vec<&String> = windows
        .iter()
        .filter(|(_, w)| w.documents.iter().any(|x| x == doc))
        .map(|(id, _)| id)
        .collect();
    match holding.as_slice() {
        [one] => Some((*one).clone()),
        _ => None,
    }
}

/// The other reader's outcome on `window` for `document`, and why.
pub fn outcome(
    reads: &HashMap<String, Read>,
    window: Option<&str>,
    document: &str,
) -> (&'static str, Option<String>) {
    let Some(read) = window.and_then(|w| reads.get(w)) else {
        return (NOT_READ, None);
    };
    match read {
        Read::Failed(why) => (READ_FAILED, Some(why.clone())),
        Read::Read(docs) => match docs.get(document) {
            Some((status, why)) => match status.as_str() {
                "read" | "nothing_applicable" => (NOT_STATED, why.clone()),
                "could_not_judge" => (READ_FAILED, why.clone()),
                _ => (NOT_READ, why.clone()),
            },
            None => (
                NOT_READ,
                Some("the read of its window holds no outcome for this document".into()),
            ),
        },
    }
}

fn reader_on(reader: &Reader, window: Option<&Window>) -> Value {
    let answers: Vec<Value> = window
        .into_iter()
        .flat_map(|w| w.keys.iter())
        .flat_map(|k| {
            reader
                .answers
                .get(k)
                .into_iter()
                .flatten()
                .map(move |(m, s)| json!({ "key": k, "answered_by": m, "served_by": s }))
        })
        .collect();
    let mut v = json!({ "chat_model": reader.chat_model, "answers": answers });
    if answers_empty(&v) {
        v["why"] = json!(
            "the store records no answer to this window's question as this binary composes it"
        );
    }
    v
}

fn answers_empty(v: &Value) -> bool {
    v["answers"].as_array().is_none_or(Vec::is_empty)
}

fn is_derived(claim: &Value) -> bool {
    claim["data"]["attributes"]
        .get(understanding_vocab::ontology::tenure::BENCH_DERIVED_ATTRIBUTE)
        .is_some()
}

fn side_of<'c>(claim: &'c Value, benches: &Benches) -> Option<&'c str> {
    let f = benches.get(kind_of(claim))?;
    claim["data"]["attributes"][&f.side].as_str()
}

/// A derived side's conclusion: its kind, subject, other ends (the member)
/// and side. Two derived sides with equal conclusions say the same thing.
fn conclusion(claim: &Value, refs: &Refs, benches: &Benches) -> String {
    let d = &claim["data"];
    let kind = kind_of(claim);
    let ends = other_ends(
        &d["attributes"],
        refs.get(kind).map(Vec::as_slice).unwrap_or_default(),
    );
    serde_json::to_string(&json!([kind, d["subject"], ends, side_of(claim, benches)]))
        .unwrap_or_default()
}

/// A derived side's grounding, from its receipt (`__derived_by_bench`): the
/// opinion of the Court's documents and the documents it rests on
/// (`rests_on`), each sorted by document id with its text sha256. The two
/// are kept apart: the documents searched hold the opinion's own, so their
/// union would hide a side grounded in another opinion of the Court.
fn grounding(claim: &Value) -> Value {
    let receipt = &claim["data"]["attributes"]
        [understanding_vocab::ontology::tenure::BENCH_DERIVED_ATTRIBUTE];
    let pin = &claim["data"]["attributes"]
        [corpus_engine::enrichment::atlas::resolution_rules::PIN_ATTRIBUTE];
    let rests: BTreeMap<String, Value> = receipt["rests_on"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            Some((
                r["document"].as_str()?.to_string(),
                r["text_sha256"].clone(),
            ))
        })
        .collect();
    let sha = |doc: &str| match rests.get(doc) {
        Some(s) => s.clone(),
        None if pin["document"].as_str() == Some(doc) => pin["text_sha256"].clone(),
        None => Value::Null,
    };
    let court: BTreeMap<String, Value> = receipt["court"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| c["document"].as_str())
        .map(|doc| (doc.to_string(), sha(doc)))
        .collect();
    let list = |m: &BTreeMap<String, Value>| -> Vec<Value> {
        m.iter()
            .map(|(d, s)| json!({"document": d, "text_sha256": s}))
            .collect()
    };
    json!({ "opinion_of_the_court": list(&court), "rests_on": list(&rests) })
}

/// How two derived sides pair, as indexes into `a` and `b`: one to one,
/// within a conclusion; first those with equal grounding (shared), then the
/// rest of the conclusion (each `derived on other papers`); each in claim id
/// order, A's then B's.
fn pair_derived(
    da: &[usize],
    db: &[usize],
    ca: &[Value],
    cb: &[Value],
    refs: &Refs,
    benches: &Benches,
) -> (Vec<(usize, usize)>, Vec<(usize, usize)>) {
    let mut groups: BTreeMap<String, (Vec<usize>, Vec<usize>)> = BTreeMap::new();
    for &i in da {
        groups
            .entry(conclusion(&ca[i], refs, benches))
            .or_default()
            .0
            .push(i);
    }
    for &i in db {
        groups
            .entry(conclusion(&cb[i], refs, benches))
            .or_default()
            .1
            .push(i);
    }
    let (mut shared, mut other_papers) = (Vec::new(), Vec::new());
    for (_, (mut ga, mut gb)) in groups {
        ga.sort_by(|x, y| id_of(&ca[*x]).cmp(id_of(&ca[*y])));
        gb.sort_by(|x, y| id_of(&cb[*x]).cmp(id_of(&cb[*y])));
        let mut used_b = HashSet::new();
        let mut rest_a = Vec::new();
        for &ia in &ga {
            let g = grounding(&ca[ia]);
            match gb
                .iter()
                .find(|ib| !used_b.contains(*ib) && grounding(&cb[**ib]) == g)
            {
                Some(&ib) => {
                    used_b.insert(ib);
                    shared.push((ia, ib));
                }
                None => rest_a.push(ia),
            }
        }
        let rest_b = gb.iter().filter(|ib| !used_b.contains(*ib));
        other_papers.extend(rest_a.into_iter().zip(rest_b.copied()));
    }
    (shared, other_papers)
}

/// What the other reader has for the subject and member of a derived side it
/// did not derive: its other sides of that kind (derived or stated), its
/// bench line for the subject (the outcome, the reasons, the member's place
/// on it), and why in one line.
fn other_has(claim: &Value, other: &Reader, refs: &Refs, benches: &Benches) -> (Value, String) {
    let d = &claim["data"];
    let kind = kind_of(claim);
    let subject = d["subject"].as_str().unwrap_or_default();
    let refs_of = refs.get(kind).map(Vec::as_slice).unwrap_or_default();
    let ends = other_ends(&d["attributes"], refs_of);
    let member = benches
        .get(kind)
        .and_then(|f| d["attributes"][&f.member].as_str())
        .unwrap_or_default();
    let mut derived = Vec::new();
    let mut stated = Vec::new();
    for c in &other.claims {
        let o = &c["data"];
        if kind_of(c) != kind
            || o["subject"].as_str() != Some(subject)
            || other_ends(&o["attributes"], refs_of) != ends
        {
            continue;
        }
        let side = side_of(c, benches);
        if is_derived(c) {
            derived.push(json!({"id": id_of(c), "side": side, "grounding": grounding(c)}));
        } else {
            let pin =
                &o["attributes"][corpus_engine::enrichment::atlas::resolution_rules::PIN_ATTRIBUTE];
            stated.push(json!({"id": id_of(c), "side": side, "document": pin["document"]}));
        }
    }
    let mut why = Vec::new();
    for x in &derived {
        why.push(format!(
            "the other derived the side {} ({})",
            x["side"],
            x["id"].as_str().unwrap_or_default()
        ));
    }
    for x in &stated {
        why.push(format!(
            "the other states the side {} ({})",
            x["side"],
            x["id"].as_str().unwrap_or_default()
        ));
    }
    let bench = match other.benches.get(subject) {
        None => {
            why.push("the other has no bench line for the subject".into());
            Value::Null
        }
        Some(line) => {
            let outcome = line["outcome"].as_str().unwrap_or_default();
            let reasons: Vec<&str> = line["reasons"]
                .as_array()
                .or(line["bench"]["reasons"].as_array())
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            let seat = ["members", "absent"]
                .iter()
                .flat_map(|k| line["bench"][*k].as_array().into_iter().flatten())
                .find(|m| m["record"].as_str() == Some(member));
            match (outcome, seat) {
                ("pending", _) => why.push(format!(
                    "the other's bench for the subject is pending: {}",
                    reasons.join("; ")
                )),
                (_, Some(m)) if derived.is_empty() && stated.is_empty() => why.push(format!(
                    "the other's bench seats the member as `{}`{}",
                    m["how"].as_str().unwrap_or_default(),
                    m["sides"]
                        .as_array()
                        .filter(|s| !s.is_empty())
                        .map(|s| format!(" with sides {}", Value::Array(s.clone())))
                        .unwrap_or_default()
                )),
                (_, None) => why.push(format!(
                    "the other's bench for the subject ({outcome}) does not seat the member"
                )),
                _ => {}
            }
            json!({
                "outcome": outcome,
                "reasons": reasons,
                "member": seat.map(|m| json!({"how": m["how"], "sides": m["sides"]})),
            })
        }
    };
    (
        json!({ "derived": derived, "stated": stated, "bench": bench }),
        why.join("; "),
    )
}

/// The record of one unshared claim, before its outcome: the claim, who
/// holds it, its window and both readers' answers there.
fn record_of(
    holder: &Reader,
    other: &Reader,
    held: &str,
    c: &Value,
    windows: &BTreeMap<String, Window>,
    refs: &Refs,
) -> Value {
    let d = &c["data"];
    let kind = kind_of(c);
    let window = window_of(c, windows);
    let pin = &d["attributes"][corpus_engine::enrichment::atlas::resolution_rules::PIN_ATTRIBUTE];
    let name = |id: &str| holder.names.get(id).cloned();
    let subject = d["subject"].as_str().unwrap_or_default();
    let ends: Vec<Value> = other_ends(
        &d["attributes"],
        refs.get(kind).map(Vec::as_slice).unwrap_or_default(),
    )
    .into_iter()
    .map(|(attr, ids)| {
        json!({
            "attribute": attr,
            "records": ids.iter().map(|id| json!({"id": id, "name": name(id)})).collect::<Vec<_>>(),
        })
    })
    .collect();
    let w = window.as_deref().and_then(|w| windows.get(w));
    let (ra, rb) = if held == "A" {
        (holder, other)
    } else {
        (other, holder)
    };
    json!({
        "record": RECORD,
        "id": format!("disagreement-{held}-{}", id_of(c)),
        "held_by": held,
        "claim": {
            "id": id_of(c),
            "kind": kind,
            "subject": { "id": subject, "name": name(subject) },
            "other_end": ends,
            "quote": d["quotable_excerpt"].as_str().or(d["anchor"].as_str()),
            "pin": pin,
        },
        "window": {
            "chapter": window,
            "documents": w.map(|w| w.documents.clone()).unwrap_or_default(),
        },
        "readers": { "A": reader_on(ra, w), "B": reader_on(rb, w) },
    })
}

/// The comparison: the head line and one record for every unshared claim,
/// B's records before A's, each in claim id order.
pub fn compare(
    a: &Reader,
    b: &Reader,
    windows: &BTreeMap<String, Window>,
    refs: &Refs,
    benches: &Benches,
) -> (Value, Vec<Value>) {
    let split = |r: &Reader| {
        let mut compared = Vec::new();
        let mut derived = Vec::new();
        let mut not = BTreeMap::<String, usize>::new();
        for (i, c) in r.claims.iter().enumerate() {
            if is_derived(c) {
                derived.push(i);
                continue;
            }
            match sig(c, refs) {
                Some(s) => compared.push((i, s)),
                None => *not.entry(kind_of(c).to_string()).or_default() += 1,
            }
        }
        (compared, derived, not)
    };
    let (sa, da, not_a) = split(a);
    let (sb, db, not_b) = split(b);
    let pairs = pair(&sa, &sb, &a.claims, &b.claims);
    let (derived_shared, other_papers) =
        pair_derived(&da, &db, &a.claims, &b.claims, refs, benches);
    let shared_a: HashSet<usize> = pairs.iter().chain(&derived_shared).map(|p| p.0).collect();
    let shared_b: HashSet<usize> = pairs.iter().chain(&derived_shared).map(|p| p.1).collect();
    // Each claim's partner of the same conclusion on other papers.
    let partner_a: HashMap<usize, usize> = other_papers.iter().map(|&(x, y)| (x, y)).collect();
    let partner_b: HashMap<usize, usize> = other_papers.iter().map(|&(x, y)| (y, x)).collect();
    #[derive(Default, Clone, Copy)]
    struct Count {
        shared: usize,
        only_a: usize,
        only_b: usize,
    }
    let as_json = |c: &Count| json!({"shared": c.shared, "only_a": c.only_a, "only_b": c.only_b});
    let mut by_kind: BTreeMap<String, Count> = BTreeMap::new();
    let mut by_window: BTreeMap<String, Count> = BTreeMap::new();
    let mut derived_by_kind: BTreeMap<String, Count> = BTreeMap::new();
    let window_key = |c: &Value| window_of(c, windows).unwrap_or_else(|| "(no window)".into());
    for &(_, ib) in pairs.iter().chain(&derived_shared) {
        let c = &b.claims[ib];
        by_kind.entry(kind_of(c).into()).or_default().shared += 1;
        by_window.entry(window_key(c)).or_default().shared += 1;
    }
    for &(_, ib) in &derived_shared {
        derived_by_kind
            .entry(kind_of(&b.claims[ib]).into())
            .or_default()
            .shared += 1;
    }
    let mut records = Vec::new();
    let mut derived_outcomes: BTreeMap<&str, BTreeMap<&str, usize>> = BTreeMap::new();
    let mut unshared = |holder: &Reader,
                        other: &Reader,
                        held: &'static str,
                        ids: Vec<usize>,
                        shared: &HashSet<usize>,
                        partner: &HashMap<usize, usize>| {
        let mut ids: Vec<usize> = ids.into_iter().filter(|i| !shared.contains(i)).collect();
        ids.sort_by(|x, y| id_of(&holder.claims[*x]).cmp(id_of(&holder.claims[*y])));
        for i in ids {
            let c = &holder.claims[i];
            let kind = kind_of(c);
            let entry_k = by_kind.entry(kind.into()).or_default();
            let entry_w = by_window.entry(window_key(c)).or_default();
            if held == "A" {
                entry_k.only_a += 1;
                entry_w.only_a += 1;
            } else {
                entry_k.only_b += 1;
                entry_w.only_b += 1;
            }
            let mut rec = record_of(holder, other, held, c, windows, refs);
            let (said, why) = if is_derived(c) {
                let entry_d = derived_by_kind.entry(kind.into()).or_default();
                if held == "A" {
                    entry_d.only_a += 1;
                } else {
                    entry_d.only_b += 1;
                }
                let other_held = if held == "A" { "B" } else { "A" };
                match partner.get(&i) {
                    Some(&j) => {
                        let o = &other.claims[j];
                        rec["partner"] = json!({"held_by": other_held, "id": id_of(o)});
                        rec["grounding"] = json!({ held: grounding(c), other_held: grounding(o) });
                        (
                            OTHER_PAPERS,
                            Some(format!(
                                "the other derived the same side ({}) resting on other papers",
                                id_of(o)
                            )),
                        )
                    }
                    None => {
                        let (has, why) = other_has(c, other, refs, benches);
                        rec["grounding"] = json!({ held: grounding(c) });
                        rec["other_has"] = has;
                        (NOT_DERIVED, Some(why))
                    }
                }
            } else {
                let pin = &c["data"]["attributes"]
                    [corpus_engine::enrichment::atlas::resolution_rules::PIN_ATTRIBUTE];
                let doc = pin["document"].as_str().unwrap_or_default();
                outcome(&other.reads, window_of(c, windows).as_deref(), doc)
            };
            debug_assert!(OTHER.contains(&said), "{said} is outside the closed set");
            if is_derived(c) {
                *derived_outcomes
                    .entry(held)
                    .or_default()
                    .entry(said)
                    .or_default() += 1;
            }
            rec["other"] = json!(said);
            if let Some(why) = why {
                rec["other_why"] = json!(why);
            }
            records.push(rec);
        }
    };
    let ids = |s: &[(usize, Sig)], d: &[usize]| -> Vec<usize> {
        s.iter().map(|x| x.0).chain(d.iter().copied()).collect()
    };
    unshared(b, a, "B", ids(&sb, &db), &shared_b, &partner_b);
    unshared(a, b, "A", ids(&sa, &da), &shared_a, &partner_a);
    let only_a = records.iter().filter(|r| r["held_by"] == "A").count();
    let only_b = records.len() - only_a;
    let outcomes_of = |held: &str| {
        let m = derived_outcomes.get(held);
        [NOT_DERIVED, OTHER_PAPERS]
            .iter()
            .map(|o| {
                (
                    o.to_string(),
                    json!(m.and_then(|m| m.get(o)).copied().unwrap_or(0)),
                )
            })
            .collect::<serde_json::Map<_, _>>()
    };
    let head = json!({
        "record": HEAD,
        "a": { "chat_model": a.chat_model, "claims": a.claims.len(), "compared": sa.len() + da.len() },
        "b": { "chat_model": b.chat_model, "claims": b.claims.len(), "compared": sb.len() + db.len() },
        "windows": windows.len(),
        "shared": pairs.len() + derived_shared.len(),
        "only_a": only_a,
        "only_b": only_b,
        "derived": {
            "why": "sides the bench derived (spec/ONTOLOGY.md 4.3), compared by conclusion (kind, subject, member, side) and grounding (the opinion of the Court's documents and the documents rested on, by id and text sha256)",
            "a": da.len(),
            "b": db.len(),
            "shared": derived_shared.len(),
            "only_a": outcomes_of("A"),
            "only_b": outcomes_of("B"),
            "by_kind": derived_by_kind.iter().map(|(k, c)| (k.clone(), as_json(c))).collect::<serde_json::Map<_, _>>(),
        },
        "not_compared": {
            "why": "no pinned span and not derived by the bench: a pin that gave a reason; such a claim has no quote and no conclusion to compare",
            "a": not_a,
            "b": not_b,
        },
        "by_kind": by_kind.iter().map(|(k, c)| (k.clone(), as_json(c))).collect::<serde_json::Map<_, _>>(),
        "by_window": by_window.iter().map(|(k, c)| (k.clone(), as_json(c))).collect::<serde_json::Map<_, _>>(),
    });
    (head, records)
}

fn read_json(path: &Path) -> Result<Value, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))
}

fn sha256_of(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

/// A store's reader: its config's chat model, its claims and entity names,
/// its Phase 1 reads and its recorded answers to the windows' questions.
fn reader(store: &Store, keys: &HashSet<&str>) -> Result<Reader, String> {
    let config = read_json(&store.enrichment.join("config.json"))?;
    let atoms = read_json(&store.atlas().join("atoms.json"))?;
    let atoms = atoms["atoms"]
        .as_array()
        .ok_or_else(|| format!("{} holds no atoms", store.atlas().display()))?;
    let claims = atoms
        .iter()
        .filter(|a| a["atom_type"] == "Claim")
        .cloned()
        .collect();
    let names = atoms
        .iter()
        .filter(|a| a["atom_type"] == "Entity")
        .filter_map(|a| {
            Some((
                a["data"]["id"].as_str()?.to_string(),
                a["data"]["canonical_name"].as_str()?.to_string(),
            ))
        })
        .collect();
    let cache =
        corpus_engine::enrichment::pipeline::PhaseCache::new(store.enrichment.join("cache"))
            .path(corpus_engine::enrichment::pipeline::PipelinePhase::Questions);
    let mut reads = HashMap::new();
    if cache.is_file() {
        let p1 = read_json(&cache)?;
        for q in p1["questions_by_chapter"].as_array().into_iter().flatten() {
            let docs = q["section_extraction"]["document_read"]["documents"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|o| {
                    Some((
                        o["document_id"].as_str()?.to_string(),
                        (
                            o["status"].as_str().unwrap_or_default().to_string(),
                            o["reason"].as_str().map(str::to_string),
                        ),
                    ))
                })
                .collect();
            if let Some(id) = q["chapter_id"].as_str() {
                reads.insert(id.to_string(), Read::Read(docs));
            }
        }
        for f in p1["failures"].as_array().into_iter().flatten() {
            if let Some(id) = f["chapter_id"].as_str() {
                reads.insert(
                    id.to_string(),
                    Read::Failed(f["reason"].as_str().unwrap_or_default().to_string()),
                );
            }
        }
    }
    let mut benches = HashMap::new();
    let derived = store.atlas().join(DERIVED_FILE);
    if let Ok(text) = std::fs::read_to_string(&derived) {
        for (n, line) in text
            .lines()
            .enumerate()
            .filter(|(_, l)| !l.trim().is_empty())
        {
            let v: Value = serde_json::from_str(line)
                .map_err(|e| format!("{} line {}: {e}", derived.display(), n + 1))?;
            if v["derived"] == understanding_vocab::ontology::tenure::BENCH {
                if let Some(subject) = v["atom"].as_str() {
                    benches.insert(subject.to_string(), v);
                }
            }
        }
    }
    let answers = recorded(
        &store
            .enrichment
            .join(corpus_engine::enrichment::asker::ANSWERS_FILE),
        keys,
    )?;
    Ok(Reader {
        chat_model: config["chat_model"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
        claims,
        names,
        reads,
        answers,
        benches,
    })
}

/// The store's recorded answers to the given questions: key -> each
/// (model, server). Read a line at a time, the answer text skipped.
fn recorded(
    path: &Path,
    keys: &HashSet<&str>,
) -> Result<HashMap<String, Vec<(Option<String>, Option<String>)>>, String> {
    use std::io::BufRead;
    #[derive(serde::Deserialize)]
    struct Line {
        key: String,
        #[serde(default)]
        model: Option<String>,
        #[serde(default)]
        server: Option<String>,
    }
    let mut out: HashMap<String, Vec<_>> = HashMap::new();
    let Ok(file) = std::fs::File::open(path) else {
        return Ok(out);
    };
    for (n, line) in std::io::BufReader::new(file).lines().enumerate() {
        let line = line.map_err(|e| format!("{}: {e}", path.display()))?;
        if line.trim().is_empty() {
            continue;
        }
        let Ok(l) = serde_json::from_str::<Line>(&line) else {
            return Err(format!("{} line {}: not an answer", path.display(), n + 1));
        };
        if keys.contains(l.key.as_str()) {
            out.entry(l.key).or_default().push((l.model, l.server));
        }
    }
    Ok(out)
}

/// The windows as this store's documents give them, each with the keys of
/// the questions its read asks; the `ref` attributes of each claim kind; and
/// each bench's side kind, with its member and side fields.
fn windows_and_refs(corpus: &str) -> Result<(BTreeMap<String, Window>, Refs, Benches), String> {
    use corpus_engine::enrichment::ontology::{AttrFamily, TypeIndex};
    use corpus_engine::enrichment::pipeline::document_read::{
        LineClasses, question_keys, statement_attributes,
    };
    let cfg = sovereign_enrichment_catalog::config::EnrichConfig::load(corpus)
        .map_err(|e| format!("the enrichment config of {corpus} cannot be read: {e}"))?
        .ok_or_else(|| format!("{corpus} has no enrichment config"))?;
    let policies = cfg
        .ontology
        .as_ref()
        .map(|p| p.policies())
        .unwrap_or_default();
    let (chapters, _) = sovereign_enrichment_build::corpus_io::rebuild_corpus_state(&cfg)
        .map_err(|e| format!("the windows of {corpus} cannot be rebuilt: {e}"))?;
    let classes = if policies.reads_documents() {
        LineClasses::of(
            chapters.iter().flat_map(|c| c.source_documents.iter()),
            &policies,
        )
    } else {
        LineClasses::default()
    };
    let windows = chapters
        .iter()
        .map(|c| {
            (
                c.chapter_id.clone(),
                Window {
                    documents: c
                        .source_documents
                        .iter()
                        .map(|d| d.key().to_string())
                        .collect(),
                    keys: if policies.reads_documents() {
                        question_keys(c, &policies, &classes)
                    } else {
                        Vec::new()
                    },
                },
            )
        })
        .collect();
    let index = TypeIndex::from_policies(&policies);
    let refs = policies
        .claim_types()
        .map(|t| {
            (
                t.name.clone(),
                statement_attributes(&index, t)
                    .iter()
                    .filter(|a| matches!(a.family, AttrFamily::Ref { .. }))
                    .map(|a| a.name.clone())
                    .collect(),
            )
        })
        .collect();
    let benches = policies
        .derivation
        .tenures
        .iter()
        .filter_map(|t| t.bench.as_ref())
        .map(|b| {
            (
                b.claim_kind.clone(),
                BenchFields {
                    member: b.member.clone(),
                    side: b.side.clone(),
                },
            )
        })
        .collect();
    Ok((windows, refs, benches))
}

pub fn disagreements(corpus: &str, against: &Path) -> Result<Value, String> {
    let b_store = Store {
        root: paths::data_root(),
        index: paths::index_root(corpus),
        enrichment: paths::enrichment_root(corpus),
    };
    let a_store = Store::at(against, corpus)?;
    if a_store.index.canonicalize().ok() == b_store.index.canonicalize().ok() {
        return Err(format!(
            "refused: --against names this store itself ({})",
            b_store.index.display()
        ));
    }
    let (ia, ib) = (identity(&a_store, corpus)?, identity(&b_store, corpus)?);
    refuse_unless_same(&ia, &ib)?;
    let (windows, refs, benches) = windows_and_refs(corpus)?;
    let keys: HashSet<&str> = windows
        .values()
        .flat_map(|w| w.keys.iter().map(String::as_str))
        .collect();
    let a = reader(&a_store, &keys)?;
    let b = reader(&b_store, &keys)?;
    let (mut head, records) = compare(&a, &b, &windows, &refs, &benches);
    let unanswered = |r: &Reader| {
        windows
            .values()
            .filter(|w| !w.keys.is_empty() && !w.keys.iter().any(|k| r.answers.contains_key(k)))
            .count()
    };
    head["corpus"] = json!(corpus);
    head["source_snapshot"] = json!(ib.source_snapshot);
    head["recipe_sha256"] = json!(ib.recipe_sha256);
    for (side, store, r) in [("a", &a_store, &a), ("b", &b_store, &b)] {
        head[side]["store"] = json!(store.index.display().to_string());
        head[side]["atoms_sha256"] = json!(sha256_of(&store.atlas().join("atoms.json"))?);
        head[side]["windows_read"] = json!(
            r.reads
                .values()
                .filter(|x| matches!(x, Read::Read(_)))
                .count()
        );
        head[side]["windows_failed"] = json!(
            r.reads
                .values()
                .filter(|x| matches!(x, Read::Failed(_)))
                .count()
        );
        head[side]["windows_with_no_recorded_answer"] = json!(unanswered(r));
        // Where one read's own graph disagrees with itself: a record given two
        // values of an attribute the recipe declares exclusive.
        head[side][EXCLUSIVE_CONFLICTS] =
            json!(crate::ontology_query::exclusive_conflicts(&store.atlas())?);
    }
    let path = write_beside(&b_store.atlas(), &head, &records)?;
    head["written"] = json!(path.display().to_string());
    Ok(head)
}

/// Write the head and the records to `atlas/disagreements.jsonl`, and only
/// there: the comparison settles nothing into the graph (spec/ONTOLOGY.md
/// 4.5, D2), so B's atoms and edges are never written.
pub fn write_beside(atlas: &Path, head: &Value, records: &[Value]) -> Result<PathBuf, String> {
    let mut text = String::new();
    for line in std::iter::once(head).chain(records) {
        text.push_str(&serde_json::to_string(line).map_err(|e| e.to_string())?);
        text.push('\n');
    }
    let path = atlas.join(FILE);
    let tmp = path.with_extension("jsonl.tmp");
    std::fs::write(&tmp, text).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, &path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}

fn render(head: &Value) -> String {
    let mut out = format!(
        "disagreements of {} (B {}) against A {}\n  B {}  A {}\n  shared {}, only A {}, only B {} (not compared: A {}, B {})\n",
        head["corpus"].as_str().unwrap_or_default(),
        head["b"]["store"].as_str().unwrap_or_default(),
        head["a"]["store"].as_str().unwrap_or_default(),
        head["b"]["chat_model"],
        head["a"]["chat_model"],
        head["shared"],
        head["only_a"],
        head["only_b"],
        head["not_compared"]["a"],
        head["not_compared"]["b"],
    );
    let d = &head["derived"];
    out.push_str(&format!(
        "  derived: A {}, B {}; shared {}; only A {} {}, {} {}; only B {} {}, {} {}\n",
        d["a"],
        d["b"],
        d["shared"],
        d["only_a"][NOT_DERIVED],
        NOT_DERIVED,
        d["only_a"][OTHER_PAPERS],
        OTHER_PAPERS,
        d["only_b"][NOT_DERIVED],
        NOT_DERIVED,
        d["only_b"][OTHER_PAPERS],
        OTHER_PAPERS,
    ));
    for (kind, c) in head["by_kind"].as_object().into_iter().flatten() {
        out.push_str(&format!(
            "  {kind:<16} shared {:>5}  only A {:>5}  only B {:>5}\n",
            c["shared"], c["only_a"], c["only_b"]
        ));
    }
    for side in ["a", "b"] {
        let conflicts = head[side][EXCLUSIVE_CONFLICTS]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        out.push_str(&format!(
            "  {} {}: {}\n",
            side.to_uppercase(),
            EXCLUSIVE_CONFLICTS.replace('_', " "),
            conflicts.len()
        ));
        for c in conflicts {
            out.push_str(&format!("    {}\n", c["note"].as_str().unwrap_or_default()));
        }
    }
    out.push_str(&format!(
        "  written {}\n",
        head["written"].as_str().unwrap_or_default()
    ));
    out
}

#[cfg(test)]
#[path = "disagreements_tests.rs"]
mod tests;
