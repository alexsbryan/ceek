// SPDX-License-Identifier: AGPL-3.0-or-later
//! `ceek-enrich records`: ask a corpus's typed records (`[records]`, operator
//! Addition, 2026-11-07, third batch; corpus_engine::records). Filter by a
//! column's value or range, group by a column, sum one: "AMD's
//! DerivativeNotionalAmount by period" is
//!
//! ```text
//! ceek-enrich records sec-tagged-facts --where cik=2488 \
//!   --where tag=DerivativeNotionalAmount --group-by end --sum value
//! ```
//!
//! `--table <name>` asks a `[[records.table]]` (fourth batch, 2026-11-07),
//! rows read straight from a file of their own: `ceek-enrich records scdb
//! --table votes --where caseId=1991-001 --group-by majority`.

use std::path::PathBuf;

use corpus_engine::records::{Answer, Query, Test, query_table, tables_in};
use sovereign_enrichment_catalog::paths;

pub const USAGE: &str = "usage: ceek-enrich records <corpus> [--table <name>] \
[--where <col>=<value>]... [--min <col>=<value>]... [--max <col>=<value>]... [--group-by <col>] \
[--sum <col>] [--json]";

/// A partition with records: the documents' own, or a table.
fn has_records(p: &std::path::Path) -> bool {
    !tables_in(p).is_empty()
}

/// The partition holding `corpus`'s records: the built corpus, else a
/// documents-only partition (`<corpus>-partition-*`).
fn partition_of(corpus: &str) -> Option<PathBuf> {
    let indexes = paths::indexes_dir();
    let built = indexes.join(corpus);
    if has_records(&built) {
        return Some(built);
    }
    let prefix = format!("{corpus}-partition-");
    let mut found: Vec<PathBuf> = std::fs::read_dir(&indexes)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(&prefix))
                && has_records(p)
        })
        .collect();
    found.sort();
    found.into_iter().next()
}

fn parse(args: &[String]) -> Result<(String, String, Query, bool), String> {
    let mut corpus = None;
    let mut table = "records".to_string();
    let mut q = Query::default();
    let mut json = false;
    let mut it = args.iter();
    let pair = |flag: &str, v: Option<&String>| -> Result<(String, String), String> {
        let v = v.ok_or_else(|| format!("{flag} needs <col>=<value>"))?;
        v.split_once('=')
            .map(|(c, x)| (c.to_string(), x.to_string()))
            .ok_or_else(|| format!("{flag} {v}: write <col>=<value>"))
    };
    while let Some(a) = it.next() {
        match a.as_str() {
            "--where" => {
                let (c, v) = pair(a, it.next())?;
                q.tests.push(Test::Equals(c, v));
            }
            "--min" => {
                let (c, v) = pair(a, it.next())?;
                q.tests.push(Test::AtLeast(c, v));
            }
            "--max" => {
                let (c, v) = pair(a, it.next())?;
                q.tests.push(Test::AtMost(c, v));
            }
            "--group-by" => q.group_by = Some(it.next().ok_or("--group-by needs <col>")?.clone()),
            "--sum" => q.sum = Some(it.next().ok_or("--sum needs <col>")?.clone()),
            "--json" => json = true,
            "--table" => table = it.next().ok_or("--table needs <name>")?.clone(),
            other if !other.starts_with("--") && corpus.is_none() => {
                corpus = Some(other.to_string())
            }
            other => return Err(format!("unexpected argument {other}")),
        }
    }
    Ok((corpus.ok_or("name the corpus")?, table, q, json))
}

fn render(answer: &Answer, json: bool) -> String {
    if json {
        let rows: Vec<serde_json::Value> = answer
            .rows
            .iter()
            .map(|r| {
                let mut m = serde_json::Map::new();
                for (c, v) in answer.columns.iter().zip(r) {
                    use corpus_engine::records::Typed;
                    let v = match v {
                        Typed::Null => serde_json::Value::Null,
                        Typed::Int(n) => (*n).into(),
                        Typed::Float(f) => serde_json::json!(f),
                        other => other.spelled().into(),
                    };
                    m.insert(c.clone(), v);
                }
                serde_json::Value::Object(m)
            })
            .collect();
        return serde_json::Value::Array(rows).to_string() + "\n";
    }
    let mut out = answer.columns.join("\t") + "\n";
    for r in &answer.rows {
        out.push_str(&r.iter().map(|v| v.spelled()).collect::<Vec<_>>().join("\t"));
        out.push('\n');
    }
    out.push_str(&format!("({} rows)\n", answer.rows.len()));
    out
}

pub fn run(args: &[String]) -> i32 {
    let (corpus, table, q, json) = match parse(args) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("error: {e}\n{USAGE}");
            return 2;
        }
    };
    let Some(partition) = partition_of(&corpus) else {
        eprintln!(
            "error: `{corpus}` has no records under {} (does its recipe state [records], and \
             has its documents build run?)",
            paths::indexes_dir().display()
        );
        return 1;
    };
    match query_table(&partition, &table, &q) {
        Ok(answer) => {
            print!("{}", render(&answer, json));
            0
        }
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}
