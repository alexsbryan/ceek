// SPDX-License-Identifier: AGPL-3.0-or-later
//! F1's equivalence test (zoracite order c5-facts, row F1): the falsifier
//! line's recorded ruler run, decided again by [`ceek_serve::falsify`] from
//! the same searches and the same model replies, moves no shown set,
//! verdict, confirm or cited passage.
//!
//! `fixtures/falsify/` is zoracite's
//! `explorations/support-judgment/diagnosis/out/falsifier_rulerc_trace.jsonl`
//! (the ruler's 291 development rows, `falsifier_books.py --sets ruler
//! --order search --judge-tokens 8192 --confirm --trace` on run rulerc1's
//! caches), converted by `diagnosis/to_cec_falsify.py`, which checks that
//! Python cuts every recorded shown set again from what it keeps:
//! - `ruler.jsonl`: per row the claim, its searches (each pool cut to the
//!   hits the line read) and what the line recorded;
//! - `ruler.answers.jsonl`: every judge, queries and repair reply, keyed as
//!   CEC's Z.ai backend keys the request it sends, so a prompt that differs
//!   from the Python's by one character is refused, not answered;
//! - `ruler.texts.jsonl`: the paragraphs the passages were cut from, the
//!   rest of each text newlines.
//!
//! The files are pinned by sha256 here.

use std::collections::HashMap;
use std::path::PathBuf;

use async_trait::async_trait;
use ceek_serve::falsify::{self, Candidate, Falsified, Judged, Library, Rescue, Shown, Text};
use kernel_types::Sha256Hash;
use oicp_client::zai::Zai;
use serde_json::{json, Value};

/// `python3 to_cec_falsify.py` printed them when it wrote the fixture.
const PINNED: &[(&str, &str)] = &[
    (
        "ruler.jsonl",
        "a42088d403ed46b0e7e2a4e09835f4a2ac505e942d9bd9117f52086b558b354a",
    ),
    (
        "ruler.answers.jsonl",
        "613df34fd7c13b173cc386f54cfce1ba15346fa806adb91e06d4e1b9177bc803",
    ),
    (
        "ruler.texts.jsonl",
        "7413d335d470e371178531c5170a3783972df4f3ba65bf0c268c4bfcf54a5a92",
    ),
];

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/falsify")
}

fn lines(name: &str) -> Vec<Value> {
    let text = std::fs::read_to_string(fixtures().join(name)).expect("the fixture is in the tree");
    let pinned = PINNED
        .iter()
        .find(|(n, _)| *n == name)
        .expect("every fixture is pinned")
        .1;
    assert_eq!(
        Sha256Hash::of_str(&text).to_hex(),
        pinned,
        "{name} is not the fixture pinned"
    );
    text.lines()
        .map(|l| serde_json::from_str(l).expect("a JSON line"))
        .collect()
}

/// One row's library: the searches it made, and the kept texts of its
/// corpus.
struct Recorded<'a> {
    corpus: String,
    pools: HashMap<(String, usize), Vec<Candidate>>,
    texts: &'a HashMap<(String, String), Text>,
}

#[async_trait]
impl Library for Recorded<'_> {
    async fn search(&self, query: &str, limit: usize) -> Result<Vec<Candidate>, String> {
        self.pools
            .get(&(query.to_string(), limit))
            .cloned()
            .ok_or_else(|| format!("a search the recorded run never made: {query:?} at {limit}"))
    }

    fn text(&self, doc: &str) -> Option<&Text> {
        self.texts.get(&(self.corpus.clone(), doc.to_string()))
    }
}

fn shown(s: &[Shown]) -> Value {
    json!(s
        .iter()
        .map(|p| json!([p.doc, p.range.0, p.range.1]))
        .collect::<Vec<_>>())
}

fn judged(j: &Judged) -> Value {
    json!({"verdict": j.verdict.as_str(), "why": j.why})
}

/// What the line decided, in the recorded row's shape.
fn as_recorded(f: &Falsified) -> Value {
    let rescue = match &f.rescue {
        None => Value::Null,
        Some(Rescue::NoQueries) => {
            json!({"queries": [], "verdict": null, "why": "no queries", "shown": null})
        }
        Some(Rescue::EmptyPool(q)) => {
            json!({"queries": q, "verdict": null, "why": "empty pool", "shown": null})
        }
        Some(Rescue::Judged(q, s)) => {
            json!({"queries": q, "verdict": s.judged.verdict.as_str(), "why": s.judged.why, "shown": shown(&s.shown)})
        }
    };
    json!({
        "composed": {"verdict": f.composed.judged.verdict.as_str(), "why": f.composed.judged.why, "shown": shown(&f.composed.shown)},
        "rescue": rescue,
        "found": f.found.as_str(),
        "confirm": f.confirm.as_ref().map(judged),
        "verdict": f.verdict.as_str(),
        "cited": f.cited.as_ref().map(|c| json!([c.doc, c.range.0, c.range.1])),
    })
}

#[tokio::test]
async fn the_recorded_ruler_run_decided_again_moves_nothing() {
    let mut texts = HashMap::new();
    for t in lines("ruler.texts.jsonl") {
        let mut chars = vec!['\n'; t["len"].as_u64().expect("a length") as usize];
        for piece in t["pieces"].as_array().expect("pieces") {
            let at = piece[0].as_u64().expect("an offset") as usize;
            for (i, c) in piece[1].as_str().expect("a text").chars().enumerate() {
                chars[at + i] = c;
            }
        }
        let key = (
            t["corpus"].as_str().unwrap().to_string(),
            t["doc"].as_str().unwrap().to_string(),
        );
        texts.insert(key, Text::new(&chars.into_iter().collect::<String>()));
    }
    let zai = Zai::replay(&fixtures().join("ruler.answers.jsonl")).expect("the answer store");
    let rows = lines("ruler.jsonl");
    let (mut same, mut moved) = (0, Vec::new());
    let mut tally: HashMap<(String, String), usize> = HashMap::new();
    for row in &rows {
        let pools = row["pools"]
            .as_array()
            .expect("pools")
            .iter()
            .map(|p| {
                let hits = serde_json::from_value(p["results"].clone()).expect("hits");
                (
                    (
                        p["query"].as_str().unwrap().to_string(),
                        p["limit"].as_u64().unwrap() as usize,
                    ),
                    hits,
                )
            })
            .collect();
        let library = Recorded {
            corpus: row["corpus"].as_str().unwrap().into(),
            pools,
            texts: &texts,
        };
        let id = row["id"].as_str().unwrap();
        let recorded = &row["recorded"];
        match falsify::falsify(&zai, &library, row["claim"].as_str().unwrap()).await {
            Ok(f) => {
                let got = as_recorded(&f);
                *tally
                    .entry((recorded["verdict"].to_string(), got["verdict"].to_string()))
                    .or_default() += 1;
                if &got == recorded {
                    same += 1;
                } else {
                    let fields: Vec<_> =
                        ["composed", "rescue", "found", "confirm", "verdict", "cited"]
                            .into_iter()
                            .filter(|k| got[k] != recorded[k])
                            .map(|k| format!("{k}: recorded {} got {}", recorded[k], got[k]))
                            .collect();
                    moved.push(format!("{id}: {}", fields.join("; ")));
                }
            }
            Err(why) => moved.push(format!("{id}: could not be decided again: {why}")),
        }
    }
    let mut tally: Vec<_> = tally.into_iter().collect();
    tally.sort();
    println!("rows {}: same {same}, moved {}", rows.len(), moved.len());
    for ((r, g), n) in tally {
        println!("  recorded {r} -> {g}: {n}");
    }
    for m in &moved {
        println!("  moved {m}");
    }
    assert_eq!(rows.len(), 291);
    assert!(moved.is_empty(), "{} rows moved", moved.len());
    assert_eq!(zai.counts().0, 0, "no request reached Z.ai");
}
