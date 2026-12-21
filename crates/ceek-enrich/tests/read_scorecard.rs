// SPDX-License-Identifier: AGPL-3.0-or-later
//! The scorecard for a read of the wessex-hoard sample: what the read must
//! answer, taken from the sample's own words, asked of it as typed queries
//! with no model, and counted.
//!
//! The expectations are data, `wessex-hoard-doc/scorecard.json` beside the
//! sample. Each check ends in one of three verdicts (passed, failed, could
//! not judge); a check that did not run is never ran and is not printed as
//! any of them. The bar is every check passed.
//!
//! Two tests need a read and are ignored without one:
//!
//! ```text
//! CEEK_SCORECARD_ROOT=<data root> cargo test -p ceek-enrich --test read_scorecard \
//!     -- --ignored --nocapture a_read_under_the_named_root
//! cargo test -p ceek-enrich --test read_scorecard -- --ignored --nocapture the_shipped_read
//! ```
//!
//! The first scores the one record under `<data root>/indexes` (or the one
//! `CEEK_SCORECARD_ID` names) and prints the score; asking writes the door's
//! cache under that root and nothing else. No test here reaches a model: the
//! binary runs with an empty config folder and its service pointed at a port
//! nothing listens on.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Deserialize;
use serde_json::{Value, json};

const CARD: &str = include_str!("../../corpus-engine-recipes/wessex-hoard-doc/scorecard.json");
const SAMPLE: &str = include_str!("../../corpus-engine-recipes/wessex-hoard-doc/wessex-hoard.md");
const SHIPPED: &str = "wessex-hoard-read";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Card {
    schema: String,
    sample: String,
    about: String,
    bar: String,
    coins: Vec<Coin>,
    records: Vec<Named>,
    /// The entity types whose records are listed and counted.
    listed: Vec<String>,
    /// The claim kinds whose statements are listed, for the documents they
    /// are stated in.
    claims: Vec<String>,
    stated_in: StatedIn,
    queries: Vec<Query>,
}

/// One catalogue coin: the name the text gives it and the entry it is in.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Coin {
    id: String,
    reference: String,
    entry: u64,
    text: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Named {
    r#type: String,
    name: String,
    text: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct StatedIn {
    documents: Vec<u64>,
    why: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Query {
    asks: String,
    query: Value,
    answer: String,
    /// The catalogue coins the rows must be.
    coins: Vec<String>,
    /// Catalogue coins the text leaves open: a row or no row, either passes.
    #[serde(default)]
    either: Vec<String>,
    /// Values one cite of each expected row must carry.
    #[serde(default)]
    fields: BTreeMap<String, String>,
    /// Where the sample says it.
    #[serde(default)]
    text: Vec<String>,
    /// For an absence: why the sample says nothing of the kind.
    #[serde(default)]
    why: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Verdict {
    Passed,
    Failed(String),
    CouldNotJudge(String),
}

#[derive(Debug)]
struct Check {
    name: String,
    verdict: Verdict,
}

/// A scored read: its checks, and the counts printed beside them.
#[derive(Debug, Default)]
struct Score {
    checks: Vec<Check>,
    counts: Vec<String>,
}

impl Score {
    fn add(&mut self, name: impl Into<String>, verdict: Verdict) {
        self.checks.push(Check {
            name: name.into(),
            verdict,
        });
    }

    fn tally(&self) -> (usize, usize, usize) {
        let count = |f: fn(&Verdict) -> bool| self.checks.iter().filter(|c| f(&c.verdict)).count();
        (
            count(|v| matches!(v, Verdict::Passed)),
            count(|v| matches!(v, Verdict::Failed(_))),
            count(|v| matches!(v, Verdict::CouldNotJudge(_))),
        )
    }

    /// The checks that are not passed, by name.
    fn not_passed(&self) -> Vec<&str> {
        self.checks
            .iter()
            .filter(|c| c.verdict != Verdict::Passed)
            .map(|c| c.name.as_str())
            .collect()
    }

    fn print(&self, of: &str) {
        println!("scorecard for {of}");
        for c in &self.checks {
            match &c.verdict {
                Verdict::Passed => println!("  passed           {}", c.name),
                Verdict::Failed(why) => println!("  FAILED           {}: {why}", c.name),
                Verdict::CouldNotJudge(why) => println!("  could not judge  {}: {why}", c.name),
            }
        }
        let (passed, failed, unjudged) = self.tally();
        println!(
            "score: {passed} of {} passed, {failed} failed, {unjudged} could not judge",
            self.checks.len()
        );
        for line in &self.counts {
            println!("count: {line}");
        }
        println!(
            "bar (every check passed): {}",
            if passed == self.checks.len() {
                "met"
            } else {
                "not met"
            }
        );
    }
}

fn card() -> Card {
    serde_json::from_str(CARD).expect("scorecard.json is the scorecard's shape")
}

/// Text with every run of white space as one space: a quote may cross a line
/// end of the sample.
fn folded(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What one answer holds, as the checks read it.
struct Answer {
    word: String,
    rows: Vec<Row>,
    matched: u64,
}

struct Row {
    atom: String,
    name: String,
    cites: Vec<Value>,
}

/// An answer's rows, or why the read could not be asked this: the binary
/// wrote no JSON, or refused the query (a relation the read's declaration
/// does not have).
fn answer_of(
    ask: &dyn Fn(&Value) -> Result<Value, String>,
    query: &Value,
) -> Result<Answer, String> {
    let v = ask(query)?;
    if let Some(refusal) = v.get("refusal").and_then(Value::as_str) {
        return Err(format!(
            "the query was refused ({refusal}): {}",
            v["message"].as_str().unwrap_or_default()
        ));
    }
    let rows = v["rows"]
        .as_array()
        .ok_or_else(|| format!("the answer has no rows: {v}"))?
        .iter()
        .map(|r| Row {
            atom: r["atom_id"].as_str().unwrap_or_default().to_string(),
            name: r["name"].as_str().unwrap_or_default().to_string(),
            cites: r["cites"].as_array().cloned().unwrap_or_default(),
        })
        .collect();
    Ok(Answer {
        word: v["answer"].as_str().unwrap_or_default().to_string(),
        rows,
        matched: v["matched"].as_u64().unwrap_or_default(),
    })
}

/// One query's rows against what the card expects: the answer's word, then
/// the catalogue coins among the rows (`found`), then the values the cites of
/// the expected rows lack (`lacking`).
fn judge(
    expect: &Query,
    word: &str,
    rows: usize,
    found: &BTreeSet<String>,
    lacking: &[String],
) -> Verdict {
    if word != expect.answer {
        return Verdict::Failed(format!(
            "answered `{word}` with {rows} row(s), expected `{}`",
            expect.answer
        ));
    }
    if expect.answer != "stated" {
        return if rows == 0 {
            Verdict::Passed
        } else {
            Verdict::Failed(format!("{rows} row(s) where the sample states none"))
        };
    }
    let missing: Vec<&str> = expect
        .coins
        .iter()
        .filter(|c| !found.contains(*c))
        .map(String::as_str)
        .collect();
    let extra: Vec<&str> = found
        .iter()
        .filter(|c| !expect.coins.contains(c) && !expect.either.contains(c))
        .map(String::as_str)
        .collect();
    if !missing.is_empty() || !extra.is_empty() {
        return Verdict::Failed(format!(
            "expected {:?}; missing {missing:?}, not expected {extra:?}",
            expect.coins
        ));
    }
    if !lacking.is_empty() {
        return Verdict::Failed(format!("no cite carries {}", lacking.join("; ")));
    }
    Verdict::Passed
}

/// Whether one cite of the row carries every expected value: a field holding
/// the value's text, case ignored.
fn carries(row: &Row, fields: &BTreeMap<String, String>) -> bool {
    fields.is_empty()
        || row.cites.iter().any(|cite| {
            fields.iter().all(|(k, want)| {
                let held = match &cite["fields"][k] {
                    Value::String(s) => s.clone(),
                    Value::Null => return false,
                    other => other.to_string(),
                };
                held.to_lowercase().contains(&want.to_lowercase())
            })
        })
}

/// Score a read. `ask` answers one typed query as `ask --query --json` does;
/// `drops` is the read's account of what RESOLVE left out
/// (`atlas/resolution_failures.json`), `None` where there is none to read.
fn score(
    card: &Card,
    ask: &dyn Fn(&Value) -> Result<Value, String>,
    drops: Option<&Value>,
) -> Score {
    let mut score = Score::default();
    let mut quotes: Vec<String> = Vec::new();
    let mut keep_quotes = |a: &Answer| {
        for row in &a.rows {
            for cite in &row.cites {
                if let Some(q) = cite["quote"].as_str() {
                    quotes.push(q.to_string());
                }
            }
        }
    };

    // The catalogue coins: each is one record a reader can find by the
    // reference the text gives it. Failing that, the one record holding a
    // fact stated in its entry stands for it in the checks below, so one
    // naming miss is one failed check and not thirty.
    let facts = answer_of(
        ask,
        &json!({"target_type": "coin", "relations": [
            {"relation": "coin_fact.subject", "other_type": "coin_fact"}]}),
    );
    let mut atom_of: BTreeMap<String, String> = BTreeMap::new();
    for coin in &card.coins {
        let name = format!(
            "{} is one record, found by its catalogue reference",
            coin.id
        );
        let by_name = answer_of(
            ask,
            &json!({"target_type": "coin", "filters": [
                {"attribute": "name", "op": "contains", "value": coin.reference}]}),
        );
        let in_entry: Vec<&Row> = facts
            .as_ref()
            .map(|a| {
                a.rows
                    .iter()
                    .filter(|r| {
                        r.cites.iter().any(|c| {
                            c["kind"] == "coin_fact"
                                && c["pin"]["ordinal"].as_u64() == Some(coin.entry)
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let verdict = match by_name {
            Err(why) => Verdict::CouldNotJudge(why),
            Ok(a) if a.rows.len() == 1 => {
                atom_of.insert(coin.id.clone(), a.rows[0].atom.clone());
                Verdict::Passed
            }
            Ok(a) => {
                if let [only] = in_entry.as_slice() {
                    atom_of.insert(coin.id.clone(), only.atom.clone());
                }
                Verdict::Failed(format!(
                    "{} record(s) are named `{}`; entry {}'s facts are on {:?}",
                    a.rows.len(),
                    coin.reference,
                    coin.entry + 1,
                    in_entry.iter().map(|r| r.name.as_str()).collect::<Vec<_>>()
                ))
            }
        };
        score.add(name, verdict);
    }
    let mut held_by: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (coin, atom) in &atom_of {
        held_by.entry(atom).or_default().push(coin);
    }
    let merged: Vec<String> = held_by
        .values()
        .filter(|coins| coins.len() > 1)
        .map(|coins| coins.join("+"))
        .collect();
    score.add(
        "no record holds two catalogue coins",
        if merged.is_empty() {
            Verdict::Passed
        } else {
            Verdict::Failed(format!("one record each for {merged:?}"))
        },
    );
    let coin_of: BTreeMap<&str, &str> = atom_of
        .iter()
        .map(|(coin, atom)| (atom.as_str(), coin.as_str()))
        .collect();

    // The rulers, mints and people the text names: one record each.
    for record in &card.records {
        let name = format!("{} `{}` is one record", record.r#type, record.name);
        let verdict = match answer_of(
            ask,
            &json!({"target_type": record.r#type, "filters": [
                {"attribute": "name", "op": "eq", "value": record.name}]}),
        ) {
            Err(why) => Verdict::CouldNotJudge(why),
            Ok(a) if a.rows.len() == 1 => Verdict::Passed,
            Ok(a) => Verdict::Failed(format!("{} record(s) answer to the name", a.rows.len())),
        };
        score.add(name, verdict);
    }

    // The questions.
    for expect in &card.queries {
        let verdict = match answer_of(ask, &expect.query) {
            Err(why) => Verdict::CouldNotJudge(why),
            Ok(a) => {
                keep_quotes(&a);
                let found: BTreeSet<String> = a
                    .rows
                    .iter()
                    .filter_map(|r| coin_of.get(r.atom.as_str()).map(|c| (*c).to_string()))
                    .collect();
                let lacking: Vec<String> = a
                    .rows
                    .iter()
                    .filter(|r| {
                        coin_of
                            .get(r.atom.as_str())
                            .is_some_and(|c| expect.coins.iter().any(|e| e == c))
                    })
                    .filter(|r| !carries(r, &expect.fields))
                    .map(|r| format!("{:?} on `{}`", expect.fields, r.name))
                    .collect();
                judge(expect, &a.word, a.rows.len(), &found, &lacking)
            }
        };
        score.add(expect.asks.clone(), verdict);
    }

    // Records under one name twice.
    let mut doubled: Vec<String> = Vec::new();
    let mut held: Vec<String> = Vec::new();
    let mut unlisted: Option<String> = None;
    for ty in &card.listed {
        match answer_of(ask, &json!({"target_type": ty})) {
            Err(why) => unlisted = Some(format!("{ty}: {why}")),
            Ok(a) if a.matched as usize != a.rows.len() => {
                unlisted = Some(format!(
                    "{ty}: {} of {} rows listed",
                    a.rows.len(),
                    a.matched
                ));
            }
            Ok(a) => {
                held.push(format!("{ty} {}", a.rows.len()));
                let mut seen: BTreeMap<String, usize> = BTreeMap::new();
                for row in &a.rows {
                    *seen.entry(row.name.to_lowercase()).or_default() += 1;
                }
                doubled.extend(
                    seen.into_iter()
                        .filter(|(_, n)| *n > 1)
                        .map(|(name, n)| format!("{n} {ty} records named `{name}`")),
                );
            }
        }
    }
    score.counts.push(format!("records: {}", held.join(", ")));
    score.counts.push(format!(
        "names held by two records of one type: {}",
        doubled.len()
    ));
    score.add(
        "no two records of one type share a name",
        match unlisted {
            Some(why) => Verdict::CouldNotJudge(why),
            None if doubled.is_empty() => Verdict::Passed,
            None => Verdict::Failed(doubled.join("; ")),
        },
    );

    // The documents a typed statement was read from.
    let mut stated: BTreeSet<u64> = BTreeSet::new();
    let mut statements = 0;
    let mut unread: Option<String> = None;
    for kind in &card.claims {
        match answer_of(ask, &json!({"target_type": kind})) {
            Err(why) => unread = Some(format!("{kind}: {why}")),
            Ok(a) if a.matched as usize != a.rows.len() => {
                unread = Some(format!(
                    "{kind}: {} of {} rows listed",
                    a.rows.len(),
                    a.matched
                ));
            }
            Ok(a) => {
                keep_quotes(&a);
                statements += a.rows.len();
                stated.extend(
                    a.rows
                        .iter()
                        .flat_map(|r| &r.cites)
                        .filter_map(|c| c["pin"]["ordinal"].as_u64()),
                );
            }
        }
    }
    let documents = SAMPLE.lines().filter(|l| l.starts_with("# ")).count() as u64;
    let silent: Vec<u64> = (0..documents).filter(|d| !stated.contains(d)).collect();
    score.counts.push(format!(
        "{statements} typed statement(s); documents with none: {} of {documents} (ordinals {silent:?})",
        silent.len()
    ));
    let missing: Vec<&u64> = card
        .stated_in
        .documents
        .iter()
        .filter(|d| !stated.contains(d))
        .collect();
    score.add(
        "every catalogue entry and every scholar's article states something",
        match unread {
            Some(why) => Verdict::CouldNotJudge(why),
            None if missing.is_empty() => Verdict::Passed,
            None => Verdict::Failed(format!(
                "nothing typed was read from ordinal(s) {missing:?}"
            )),
        },
    );

    // Every quote an answer cited is the sample's.
    let sample = folded(SAMPLE);
    let foreign: Vec<&String> = quotes
        .iter()
        .filter(|q| !sample.contains(&folded(q)))
        .collect();
    score.add(
        "every quote cited is in the sample's words",
        if quotes.is_empty() {
            Verdict::CouldNotJudge("no answer cited a quote".into())
        } else if foreign.is_empty() {
            Verdict::Passed
        } else {
            Verdict::Failed(format!(
                "{} of {} are not: {:?}",
                foreign.len(),
                quotes.len(),
                foreign[0]
            ))
        },
    );

    // What RESOLVE left out.
    let verdict = match drops.map(|d| d["failures"].as_array()) {
        None => Verdict::CouldNotJudge(
            "no atlas/resolution_failures.json under this root (a record installed from layers carries none)"
                .into(),
        ),
        Some(None) => Verdict::CouldNotJudge("resolution_failures.json lists no `failures`".into()),
        Some(Some(failures)) => {
            let mut by_kind: BTreeMap<&str, usize> = BTreeMap::new();
            for f in failures {
                *by_kind.entry(f["kind"].as_str().unwrap_or("unnamed")).or_default() += 1;
            }
            score.counts.push(format!("drops: {} {by_kind:?}", failures.len()));
            if failures.is_empty() {
                Verdict::Passed
            } else {
                Verdict::Failed(format!("{} dropped: {by_kind:?}", failures.len()))
            }
        }
    };
    score.add("RESOLVE dropped nothing", verdict);
    score
}

/// The one record under a data root, or the one `CEEK_SCORECARD_ID` names.
fn record_under(root: &Path) -> Result<String, String> {
    if let Ok(id) = std::env::var("CEEK_SCORECARD_ID") {
        return Ok(id);
    }
    let indexes = root.join("indexes");
    let mut ids: Vec<String> = std::fs::read_dir(&indexes)
        .map_err(|e| format!("{}: {e}", indexes.display()))?
        .filter_map(Result::ok)
        .filter(|e| e.path().join("atlas").is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    ids.sort();
    match ids.as_slice() {
        [one] => Ok(one.clone()),
        _ => Err(format!(
            "{} holds {} record(s) with a graph ({ids:?}); name one with CEEK_SCORECARD_ID",
            indexes.display(),
            ids.len()
        )),
    }
}

/// The binary on a data root, with an empty config folder and no service.
fn binary(root: &Path, config: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ceek-enrich"));
    command
        .env("SOVEREIGN_DATA_DIR", root)
        .env("XDG_CONFIG_HOME", config)
        .env("SOVEREIGN_DAEMON_URL", "http://127.0.0.1:9")
        .env_remove("SVRNMESH_DATA_DIR")
        .env_remove("SVRNMESH_DAEMON_URL")
        .env_remove("CEEK_MODELS");
    command
}

/// Score the record `id` under `root` through the binary.
fn score_root(root: &Path, id: &str) -> Score {
    let config = tempfile::tempdir().unwrap();
    let ask = |query: &Value| -> Result<Value, String> {
        let out = binary(root, config.path())
            .args(["ask", id, "--query", &query.to_string(), "--json"])
            .output()
            .map_err(|e| e.to_string())?;
        serde_json::from_slice(&out.stdout).map_err(|_| {
            format!(
                "`ask --query` wrote no JSON (exit {:?}): {}",
                out.status.code(),
                String::from_utf8_lossy(&out.stderr).trim()
            )
        })
    };
    let drops: Option<Value> = std::fs::read(
        root.join("indexes")
            .join(id)
            .join("atlas")
            .join("resolution_failures.json"),
    )
    .ok()
    .and_then(|bytes| serde_json::from_slice(&bytes).ok());
    score(&card(), &ask, drops.as_ref())
}

/// Every expectation names where the sample says it, and the sample says it
/// there: the scorecard is drawn from the text, not from a read.
#[test]
fn every_expectation_is_in_the_samples_words() {
    let card = card();
    assert_eq!(card.schema, "ceek-read-scorecard/1");
    assert_eq!(card.sample, "wessex-hoard.md");
    assert!(!card.about.is_empty() && !card.bar.is_empty() && !card.stated_in.why.is_empty());
    let sample = folded(SAMPLE);
    let said = |quote: &str| sample.contains(&folded(quote));
    for coin in &card.coins {
        assert!(said(&coin.text), "not in the sample: {:?}", coin.text);
        assert!(coin.text.contains(&coin.reference), "{coin:?}");
    }
    for record in &card.records {
        assert!(said(&record.text), "not in the sample: {:?}", record.text);
        assert!(record.text.contains(&record.name), "{record:?}");
    }
    let ids: BTreeSet<&str> = card.coins.iter().map(|c| c.id.as_str()).collect();
    let mut absences = 0;
    for q in &card.queries {
        for coin in q.coins.iter().chain(&q.either) {
            assert!(
                ids.contains(coin.as_str()),
                "`{}` names no catalogue coin: {coin}",
                q.asks
            );
        }
        for quote in &q.text {
            assert!(said(quote), "`{}`: not in the sample: {quote:?}", q.asks);
        }
        match q.answer.as_str() {
            "stated" => assert!(
                !q.coins.is_empty() && q.text.len() >= q.coins.len(),
                "`{}`: each expected coin has the words that state it",
                q.asks
            ),
            "searched, not found" => {
                absences += 1;
                assert!(q.coins.is_empty() && q.why.is_some(), "`{}`", q.asks);
            }
            other => panic!(
                "`{}` expects an answer this scorecard does not know: {other}",
                q.asks
            ),
        }
    }
    assert!(
        absences >= 1,
        "the scorecard asks for at least one true absence"
    );
    let entries = SAMPLE.lines().filter(|l| l.starts_with("# ")).count() as u64;
    assert!(card.stated_in.documents.iter().all(|d| *d < entries));
}

/// The comparison itself, on planted faults: a missing coin, a coin the text
/// does not give, a wrong answer word, a row for an absence and a missing
/// value each fail; the exact rows pass, with or without a coin the text
/// leaves open.
#[test]
fn a_planted_fault_fails_the_query_it_is_planted_in() {
    let set = |ids: &[&str]| {
        ids.iter()
            .map(|s| (*s).to_string())
            .collect::<BTreeSet<_>>()
    };
    let mut gold: Query = serde_json::from_value(json!({
        "asks": "which coins are gold", "query": {}, "answer": "stated",
        "coins": ["wd4", "wd5"], "either": ["wd2"]}))
    .unwrap();
    assert_eq!(
        judge(&gold, "stated", 2, &set(&["wd4", "wd5"]), &[]),
        Verdict::Passed
    );
    assert_eq!(
        judge(&gold, "stated", 3, &set(&["wd2", "wd4", "wd5"]), &[]),
        Verdict::Passed
    );
    // A row that is no catalogue coin is in `rows` and not in `found`.
    assert_eq!(
        judge(&gold, "stated", 3, &set(&["wd4", "wd5"]), &[]),
        Verdict::Passed
    );
    for (word, rows, found) in [
        ("stated", 1, set(&["wd4"])),
        ("stated", 3, set(&["wd1", "wd4", "wd5"])),
        ("searched, not found", 0, set(&[])),
        ("not searched", 2, set(&["wd4", "wd5"])),
    ] {
        assert!(
            matches!(judge(&gold, word, rows, &found, &[]), Verdict::Failed(_)),
            "{word} {rows} {found:?}"
        );
    }
    assert!(matches!(
        judge(&gold, "stated", 2, &set(&["wd4", "wd5"]), &["grade".into()]),
        Verdict::Failed(_)
    ));
    gold.answer = "searched, not found".into();
    gold.coins.clear();
    assert_eq!(
        judge(&gold, "searched, not found", 0, &set(&[]), &[]),
        Verdict::Passed
    );
    assert!(matches!(
        judge(&gold, "searched, not found", 1, &set(&[]), &[]),
        Verdict::Failed(_)
    ));
    assert!(matches!(
        judge(&gold, "not searched", 0, &set(&[]), &[]),
        Verdict::Failed(_)
    ));
}

/// A read that cannot be asked is not a failed read: every check that needed
/// an answer could not be judged, none passed, and the drop count with no
/// account to read says so.
#[test]
fn a_read_that_cannot_be_asked_is_not_judged() {
    let score = score(&card(), &|_| Err("no record".into()), None);
    let (passed, failed, unjudged) = score.tally();
    assert_eq!(failed, 0, "{:?}", score.not_passed());
    // One check needs no answer of its own: no record holds two coins when
    // no coin has a record.
    assert_eq!((passed, unjudged), (1, score.checks.len() - 1));
}

/// Score a read of the sample under a data root of your own.
#[test]
#[ignore = "needs a read of the sample: CEEK_SCORECARD_ROOT=<data root> cargo test -p ceek-enrich --test read_scorecard -- --ignored --nocapture a_read_under_the_named_root"]
fn a_read_under_the_named_root_meets_the_bar() {
    let root = PathBuf::from(
        std::env::var("CEEK_SCORECARD_ROOT")
            .expect("could not judge: CEEK_SCORECARD_ROOT names no data root"),
    );
    let id = record_under(&root).unwrap_or_else(|why| panic!("could not judge: {why}"));
    let score = score_root(&root, &id);
    score.print(&format!("{id} under {}", root.display()));
    assert!(
        score.not_passed().is_empty(),
        "not passed: {:#?}",
        score.not_passed()
    );
}

/// The read that ships inside the program, installed from its layers as a
/// newcomer installs it. What layers do not carry (RESOLVE's account of
/// drops) could not be judged and is the one check allowed not to pass.
#[test]
#[ignore = "the read bundled on 2026-12-20 scores 44 of 53 (Deigmund has no record, the Coenwulf mancus's two arguments name no scholar, its declaration has no moneyer, and from layers every absence answers `not searched`): switch this on when wessex-hoard-read/layers are republished from a read that meets the bar. Run: cargo test -p ceek-enrich --test read_scorecard -- --ignored --nocapture the_shipped_read"]
fn the_shipped_read_meets_the_bar() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("data");
    let install = binary(&root, &dir.path().join("config"))
        .args(["install", SHIPPED])
        .output()
        .unwrap();
    assert!(
        install.status.success(),
        "install failed:\n{}\n{}",
        String::from_utf8_lossy(&install.stdout),
        String::from_utf8_lossy(&install.stderr)
    );
    let score = score_root(&root, SHIPPED);
    score.print(&format!(
        "{SHIPPED}, installed from the layers in this program"
    ));
    let allowed = ["RESOLVE dropped nothing"];
    let not_passed: Vec<&str> = score
        .not_passed()
        .into_iter()
        .filter(|name| !allowed.contains(name))
        .collect();
    assert!(not_passed.is_empty(), "not passed: {not_passed:#?}");
    assert!(
        score
            .checks
            .iter()
            .all(|c| !matches!(c.verdict, Verdict::Failed(_))),
        "a layer install that carries an account of drops must carry none"
    );
}
