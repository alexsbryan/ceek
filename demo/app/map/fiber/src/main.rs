// SPDX-License-Identifier: AGPL-3.0-or-later
//! fiber: bars 1 (reach) and 2 (convergence) of BARS.md.
//!
//! usage: fiber <map.json> <notebook.jsonl>...
//!
//! Reach reads the map's own placements (`matters[].cited`: key, conversation,
//! day) so a conversation here is exactly the map's (the 14-day runs).
//! Convergence replays the notebook files in the order each question was
//! first noted, with the map's matter rule (MATTER_SHARED, MATTER_SHARE).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::Value;

const MATTER_SHARED: usize = 4;
const MATTER_SHARE: f64 = 0.2;
/// Matters with fewer cited documents are reported, not counted (bar 1).
const REACH_MIN_DOCS: usize = 5;
const REACH_SHARE: f64 = 0.3;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some((map_path, notebooks)) = args.split_first() else {
        eprintln!("usage: fiber <map.json> <notebook.jsonl>...");
        std::process::exit(2);
    };
    let map: Value = serde_json::from_str(&std::fs::read_to_string(map_path).expect("map.json")).expect("map.json parses");
    let passed1 = reach(&map);
    let passed2 = convergence(notebooks);
    println!("\nbar 1 reach: {}\nbar 2 convergence: {}", verdict(passed1), verdict(passed2));
}

fn verdict(p: Option<bool>) -> &'static str {
    match p {
        Some(true) => "passed",
        Some(false) => "failed",
        None => "could not judge",
    }
}

/// Bar 1. Per matter: its main conversation (most cited documents), that
/// conversation's span (its drawn documents' first and last day), and how
/// many cited documents lie in neither. An undated document is not counted
/// beyond: it cannot be shown outside the span.
fn reach(map: &Value) -> Option<bool> {
    let recs = map["records"].as_array()?;
    let index: HashMap<&str, usize> = recs.iter().enumerate().filter_map(|(i, r)| Some((r["corpus"].as_str()?, i))).collect();
    // (record, conversation) -> (first, last) day of its drawn documents.
    let mut span: HashMap<(usize, u64), (f64, f64)> = HashMap::new();
    for (ri, r) in recs.iter().enumerate() {
        let (g, t) = (r["g"].as_array()?, r["t"].as_array()?);
        for (g, t) in g.iter().zip(t) {
            let (g, t) = (g.as_u64()?, t.as_f64()?);
            let s = span.entry((ri, g)).or_insert((t, t));
            s.0 = s.0.min(t);
            s.1 = s.1.max(t);
        }
    }
    let label = |ri: usize, g: u64| recs[ri]["groups"][g as usize][0].as_str().unwrap_or("?").chars().take(60).collect::<String>();
    println!("== bar 1: reach (beyond = not in the main conversation, not dated inside its span)");
    println!("{:>5} {:>6} {:>5}  matter  [main conversation]", "docs", "beyond", "%");
    let (mut counted, mut over) = (0usize, 0usize);
    for m in map["matters"].as_array()? {
        let mut placed: Vec<(usize, u64, Option<f64>)> = Vec::new();
        for (corpus, docs) in m["cited"].as_object()? {
            let ri = index[corpus.as_str()];
            for d in docs.as_array()? {
                placed.push((ri, d[1].as_u64()?, d[2].as_f64()));
            }
        }
        let mut per: BTreeMap<(usize, u64), usize> = BTreeMap::new();
        for (ri, g, _) in &placed {
            *per.entry((*ri, *g)).or_default() += 1;
        }
        let Some((&main, _)) = per.iter().max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0))) else { continue };
        let (first, last) = span.get(&main).copied().unwrap_or((f64::NAN, f64::NAN));
        let beyond = placed
            .iter()
            .filter(|(ri, g, t)| (*ri, *g) != main && t.is_some_and(|t| t < first || t > last))
            .count();
        let n = placed.len();
        let share = beyond as f64 / n.max(1) as f64;
        let mark = if n < REACH_MIN_DOCS {
            "  (under 5, not counted)"
        } else {
            counted += 1;
            if share >= REACH_SHARE {
                over += 1;
            }
            ""
        };
        println!(
            "{n:>5} {beyond:>6} {:>4.0}%  {}  [{} · {} cited · {} days]{mark}",
            share * 100.0,
            m["name"].as_str().unwrap_or("?").chars().take(50).collect::<String>(),
            label(main.0, main.1),
            per[&main],
            (last - first).round()
        );
    }
    println!("matters counted: {counted}; with at least 30% beyond: {over}; bar: at least half");
    (counted > 0).then_some(over * 2 >= counted)
}

/// The documents a note rests on, as "record key": `cites` and `docs`.
fn cited(e: &Value) -> Vec<String> {
    let mut out = Vec::new();
    for c in e["cites"].as_array().into_iter().flatten() {
        if let (Some(r), Some(d)) = (c["record"].as_str(), c["doc"].as_str()) {
            out.push(format!("{r} {d}"));
        }
    }
    for d in e["docs"].as_array().into_iter().flatten() {
        if let Some(s) = d.as_str() {
            out.push(s.trim().to_string());
        }
    }
    out
}

/// Bar 2. Replays questions in first-noted order; each joins a matter when
/// it meets the rule with any question already asked, else opens one.
fn convergence(files: &[String]) -> Option<bool> {
    let mut first: HashMap<String, String> = HashMap::new();
    let mut docs: HashMap<String, BTreeSet<String>> = HashMap::new();
    for f in files {
        let text = std::fs::read_to_string(f).unwrap_or_else(|e| panic!("{f}: {e}"));
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            let e: Value = serde_json::from_str(line).unwrap_or_else(|e| panic!("{f}: {e}"));
            let (Some(q), Some(kind)) = (e["question"].as_str(), e["kind"].as_str()) else { continue };
            if kind == "question" {
                continue;
            }
            if let Some(at) = e["at"].as_str() {
                let slot = first.entry(q.to_string()).or_insert_with(|| at.to_string());
                if at < slot.as_str() {
                    *slot = at.to_string();
                }
            }
            docs.entry(q.to_string()).or_default().extend(cited(&e));
        }
    }
    let mut order: Vec<(&String, &String)> = first.iter().map(|(q, at)| (at, q)).collect();
    order.sort();
    println!("\n== bar 2: convergence (questions in first-noted order)");
    let meets = |a: &BTreeSet<String>, b: &BTreeSet<String>| {
        let shared = a.intersection(b).count();
        shared >= MATTER_SHARED && shared as f64 >= MATTER_SHARE * a.len().min(b.len()).max(1) as f64
    };
    let mut seen: Vec<&String> = Vec::new();
    let mut holdout: Vec<(String, bool)> = Vec::new();
    for (at, q) in order {
        let d = &docs[q];
        if d.len() < MATTER_SHARED {
            println!("  {at} {q:<16} {:>3} docs  left out (under 4)", d.len());
            continue;
        }
        let joined: Vec<&String> = seen.iter().copied().filter(|p| meets(d, &docs[*p])).collect();
        println!(
            "  {at} {q:<16} {:>3} docs  {}",
            d.len(),
            if joined.is_empty() { "opens".to_string() } else { format!("joins {}", joined.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")) }
        );
        if q.starts_with("quic-q") {
            holdout.push((q.clone(), joined.is_empty()));
        }
        seen.push(q);
    }
    let half = holdout.len() / 2;
    let opens = |s: &[(String, bool)]| s.iter().filter(|(_, o)| *o).count();
    let (a, b) = (opens(&holdout[..half]), opens(&holdout[holdout.len() - half..]));
    println!(
        "independent (quic-q*) counted: {}; first {half} open {a}, last {half} open {b}{}; bar: last half opens fewer",
        holdout.len(),
        if holdout.len() % 2 == 1 { " (the middle one in neither)" } else { "" }
    );
    (half > 0).then_some(b < a)
}
