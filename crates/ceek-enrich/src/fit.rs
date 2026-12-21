// SPDX-License-Identifier: AGPL-3.0-or-later
//! Fitting an `ask` result to what its reader can hold (docs/UI_LAYER_SPEC.md §6).
//!
//! A chat model reads the whole of a tool result, and a result's size is the
//! store's, not the question's: one `ask` for the 8 people named David in
//! sep-consciousness carried 125 coverage records (66 KB) and overflowed a
//! 32k context in Open WebUI (2026-12-04). So a result is measured, as the
//! reader will receive it, against a budget the caller gives: the `ask`
//! call's `budget`, else the door's `--result-budget`; for a turn, the
//! request's `max_tokens`.
//!
//! What gives way first is the supporting detail: the per-record coverage,
//! listed as far as it fits and the rest counted by judgement. Then a row's
//! mentions (the claims about a record nothing else cites), the same number
//! kept on every row and the rest counted on it. Then a row's own cites past
//! the first, the same number kept on every row and the rest counted on it
//! (`cites_not_listed`): a list answer shows its rows before all of one row's
//! evidence. "Did Ro Khanna speak on the floor about a company he traded?"
//! matched 4 companies and showed 1, its row carrying 18 cites (21 KB), the
//! other 3 counted (congress-khanna-mini, 2026-12-08). Then the rows, from the end: the result says how many more there are and where
//! the next one starts (`rows_from`), so a caller can page through all of
//! them. Nothing is dropped unnamed (rule 8). The answer word, the headline
//! and the counts are never cut, and at least one row is always shown, so a
//! budget too small to hold one still gets an answer, over budget, and says
//! so.

use serde_json::{Value, json};

/// Bytes per token, for turning a token budget into a size to measure
/// against. An estimate on the safe side: English prose runs near 4 bytes a
/// token in BPE tokenizers, but a result's JSON (hex ids, digests,
/// punctuation) runs denser, so 3.
pub const BYTES_PER_TOKEN: usize = 3;

/// Where the full coverage list is, for a result that counts part of it.
const ALL_COVERAGE_WITH: &str = "ceek-enrich ontology query --json";

/// Fit `out` (an `ask` result) to `budget_tokens` as `measure` sizes it,
/// showing the rows from `rows_from` on.
pub fn fit(
    out: &mut Value,
    budget_tokens: u64,
    rows_from: usize,
    measure: &dyn Fn(&Value) -> usize,
) {
    let Some(all_rows) = out["rows"].as_array().cloned() else {
        return; // a refusal: nothing to fit
    };
    let budget = usize::try_from(budget_tokens)
        .unwrap_or(usize::MAX)
        .saturating_mul(BYTES_PER_TOKEN);
    let total = all_rows.len();
    let from = rows_from.min(total);
    let window: Vec<Value> = all_rows[from..].to_vec();
    if from > 0 {
        out["rows_from"] = json!(from);
    }
    out["rows"] = json!(window);
    if measure(out) <= budget {
        return;
    }
    if let Some(records) = out["coverage"]["records"].as_array().cloned() {
        let fits = |k: usize| {
            let mut t = out.clone();
            set_records(&mut t, &records, k);
            measure(&t) <= budget
        };
        match largest(0, records.len(), fits) {
            Some(k) => {
                set_records(out, &records, k);
                return;
            }
            None => set_records(out, &records, 0),
        }
    }
    let most = window.iter().map(mentions).max().unwrap_or(0);
    if most > 0 {
        let fits = |m: usize| {
            let mut t = out.clone();
            t["rows"] = json!(
                window
                    .iter()
                    .map(|r| keep_mentions(r, m))
                    .collect::<Vec<_>>()
            );
            measure(&t) <= budget
        };
        let m = largest(0, most, fits).unwrap_or(0);
        let kept: Vec<Value> = window.iter().map(|r| keep_mentions(r, m)).collect();
        out["rows"] = json!(kept);
        if measure(out) <= budget {
            return;
        }
        return fit_cites(out, kept, from, budget, budget_tokens, measure);
    }
    fit_cites(out, window, from, budget, budget_tokens, measure)
}

/// Keep the same number of each row's own cites (at least one) on every
/// row, the rest counted on it, before any row gives way.
fn fit_cites(
    out: &mut Value,
    window: Vec<Value>,
    from: usize,
    budget: usize,
    budget_tokens: u64,
    measure: &dyn Fn(&Value) -> usize,
) {
    let most = window.iter().map(own_cites).max().unwrap_or(0);
    if most <= 1 {
        return fit_rows(out, window, from, budget, budget_tokens, measure);
    }
    let fits = |c: usize| {
        let mut t = out.clone();
        t["rows"] = json!(window.iter().map(|r| keep_cites(r, c)).collect::<Vec<_>>());
        measure(&t) <= budget
    };
    let c = largest(1, most, fits).unwrap_or(1);
    let kept: Vec<Value> = window.iter().map(|r| keep_cites(r, c)).collect();
    out["rows"] = json!(kept);
    if measure(out) <= budget {
        return;
    }
    fit_rows(out, kept, from, budget, budget_tokens, measure)
}

/// How many of a row's cites are its own (not mentions).
fn own_cites(row: &Value) -> usize {
    row["cites"]
        .as_array()
        .map_or(0, |c| c.iter().filter(|c| c["mention"] != true).count())
}

/// `row` with at most `c` of its own cites, the rest counted on it.
fn keep_cites(row: &Value, c: usize) -> Value {
    let mut row = row.clone();
    let all = own_cites(&row);
    if all <= c {
        return row;
    }
    let mut seen = 0;
    if let Some(cites) = row["cites"].as_array_mut() {
        cites.retain(|x| {
            if x["mention"] == true {
                return true;
            }
            seen += 1;
            seen <= c
        });
    }
    row["cites_not_listed"] = json!(all - c);
    row
}

fn fit_rows(
    out: &mut Value,
    window: Vec<Value>,
    from: usize,
    budget: usize,
    budget_tokens: u64,
    measure: &dyn Fn(&Value) -> usize,
) {
    let fits = |r: usize| {
        let mut t = out.clone();
        set_rows(&mut t, &window, r, from);
        measure(&t) <= budget
    };
    let shown = largest(1, window.len(), fits).unwrap_or(window.len().min(1));
    set_rows(out, &window, shown, from);
    if measure(out) > budget {
        out["over_budget"] = json!(format!(
            "this result is larger than the budget of {budget_tokens} token(s) even with one row; give a larger `budget`"
        ));
    }
}

/// How many of a row's cites are mentions.
fn mentions(row: &Value) -> usize {
    row["cites"]
        .as_array()
        .map_or(0, |c| c.iter().filter(|c| c["mention"] == true).count())
}

/// `row` with at most `m` of its mentions, the rest counted on it.
fn keep_mentions(row: &Value, m: usize) -> Value {
    let mut row = row.clone();
    let all = mentions(&row);
    if all <= m {
        return row;
    }
    let mut seen = 0;
    if let Some(c) = row["cites"].as_array_mut() {
        c.retain(|c| {
            if c["mention"] != true {
                return true;
            }
            seen += 1;
            seen <= m
        });
    }
    row["mentions_not_listed"] = json!(all - m);
    row
}

/// The largest `n` in `lo..=hi` for which `fits(n)` holds, when `fits` is
/// monotone (fewer items never measure larger). `None` when not even `lo`
/// fits.
fn largest(lo: usize, hi: usize, fits: impl Fn(usize) -> bool) -> Option<usize> {
    if lo > hi || !fits(lo) {
        return None;
    }
    let (mut ok, mut bad) = (lo, hi + 1);
    while bad - ok > 1 {
        let mid = ok + (bad - ok) / 2;
        if fits(mid) {
            ok = mid;
        } else {
            bad = mid;
        }
    }
    Some(ok)
}

/// List the first `k` coverage records; count the rest by judgement.
fn set_records(out: &mut Value, records: &[Value], k: usize) {
    let k = k.min(records.len());
    out["coverage"]["records"] = json!(records[..k]);
    let rest = &records[k..];
    if rest.is_empty() {
        if let Some(c) = out["coverage"].as_object_mut() {
            c.remove("records_not_listed");
        }
        return;
    }
    let mut by: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    for r in rest {
        *by.entry(r["judged"].as_str().unwrap_or("unknown").to_string())
            .or_default() += 1;
    }
    out["coverage"]["records_not_listed"] = json!({
        "count": rest.len(),
        "by_judgement": by,
        "all_with": crate::program::spell(ALL_COVERAGE_WITH),
    });
}

/// Show the first `r` rows of the window that starts at `from`; name the rest
/// and where the next window starts.
fn set_rows(out: &mut Value, window: &[Value], r: usize, from: usize) {
    let r = r.min(window.len());
    out["rows"] = json!(window[..r]);
    if r < window.len() {
        out["rows_not_listed"] = json!({
            "count": window.len() - r,
            "next_rows_from": from + r,
        });
    } else if let Some(o) = out.as_object_mut() {
        o.remove("rows_not_listed");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result(rows: usize, records: usize) -> Value {
        json!({
            "answer": "stated", "headline": "h",
            "rows": (0..rows).map(|i| json!({ "name": format!("row {i:04}"), "pad": "x".repeat(100) })).collect::<Vec<_>>(),
            "coverage": { "records": (0..records).map(|i| json!({
                "id": format!("rec {i:04}"), "judged": if i % 2 == 0 { "fully" } else { "no read coverage stamped" },
                "pad": "y".repeat(100) })).collect::<Vec<_>>() }
        })
    }

    fn size(v: &Value) -> usize {
        v.to_string().len()
    }

    #[test]
    fn a_result_that_fits_is_untouched() {
        let mut out = result(5, 5);
        let before = out.clone();
        fit(&mut out, 1_000_000, 0, &size);
        assert_eq!(out, before);
    }

    #[test]
    fn coverage_gives_way_before_rows_and_is_counted() {
        let mut out = result(5, 200);
        // Room for the rows and some of the coverage.
        let budget = (size(&result(5, 40)) / BYTES_PER_TOKEN) as u64;
        fit(&mut out, budget, 0, &size);
        assert!(size(&out) <= budget as usize * BYTES_PER_TOKEN);
        assert_eq!(out["rows"].as_array().unwrap().len(), 5);
        assert!(out.get("rows_not_listed").is_none());
        let listed = out["coverage"]["records"].as_array().unwrap().len();
        assert!(listed > 0 && listed < 200, "{listed}");
        let rest = &out["coverage"]["records_not_listed"];
        assert_eq!(rest["count"], 200 - listed);
        let by = rest["by_judgement"].as_object().unwrap();
        assert_eq!(
            by.values().map(|v| v.as_u64().unwrap()).sum::<u64>() as usize,
            200 - listed
        );
    }

    /// A person asked for by itself cites its mentions; when they do not all
    /// fit, every row keeps the same number and counts the rest, and no row
    /// is dropped before that. A row's own cites are never cut this way.
    #[test]
    fn mentions_give_way_before_rows_and_are_counted() {
        let mention = |i: usize| json!({ "quote": format!("passage {i} {}", "z".repeat(80)), "mention": true });
        let mut out = json!({
            "answer": "stated", "headline": "h",
            "rows": (0..5).map(|r| json!({ "name": format!("person {r}"),
                "cites": if r == 0 { vec![json!({ "quote": "own" })] } else { (0..30).map(mention).collect() } }))
                .collect::<Vec<_>>(),
        });
        let budget = 2_000 / BYTES_PER_TOKEN as u64;
        fit(&mut out, budget, 0, &size);
        assert!(size(&out) <= budget as usize * BYTES_PER_TOKEN);
        let rows = out["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 5, "no row dropped");
        assert!(out.get("rows_not_listed").is_none());
        assert_eq!(rows[0]["cites"][0]["quote"], "own");
        assert!(rows[0].get("mentions_not_listed").is_none());
        for r in &rows[1..] {
            let kept = r["cites"].as_array().unwrap().len();
            assert!(kept < 30);
            assert_eq!(r["mentions_not_listed"], 30 - kept);
        }
    }

    #[test]
    fn own_cites_give_way_before_rows_and_are_counted() {
        let cite = |i: usize| json!({ "quote": format!("own cite {i} {}", "x".repeat(200)) });
        let mut out = json!({
            "answer": "stated",
            "rows": (0..4).map(|r| json!({ "name": format!("row {r}"), "cites": (0..18).map(cite).collect::<Vec<_>>() })).collect::<Vec<_>>(),
        });
        let budget = (size(&out) / 4 / BYTES_PER_TOKEN) as u64;
        fit(&mut out, budget, 0, &size);
        let rows = out["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 4, "every row is shown before a row gives way");
        for r in rows {
            let kept = r["cites"].as_array().unwrap().len();
            assert!(kept >= 1);
            assert_eq!(kept + r["cites_not_listed"].as_u64().unwrap() as usize, 18);
        }
    }

    #[test]
    fn rows_page_with_nothing_lost() {
        let total = 300;
        let budget = (size(&result(40, 0)) / BYTES_PER_TOKEN) as u64;
        let mut seen = Vec::new();
        let mut from = 0;
        loop {
            let mut out = result(total, 50);
            fit(&mut out, budget, from, &size);
            assert!(size(&out) <= budget as usize * BYTES_PER_TOKEN);
            for r in out["rows"].as_array().unwrap() {
                seen.push(r["name"].as_str().unwrap().to_string());
            }
            match out["rows_not_listed"]["next_rows_from"].as_u64() {
                Some(next) => {
                    assert!(next as usize > from);
                    from = next as usize;
                }
                None => break,
            }
        }
        let want: Vec<String> = (0..total).map(|i| format!("row {i:04}")).collect();
        assert_eq!(seen, want);
    }

    #[test]
    fn a_tiny_budget_still_answers_with_one_row_and_says_so() {
        let mut out = result(10, 10);
        fit(&mut out, 1, 0, &size);
        assert_eq!(out["rows"].as_array().unwrap().len(), 1);
        assert_eq!(out["rows_not_listed"]["count"], 9);
        assert!(out["over_budget"].is_string());
        assert_eq!(out["answer"], "stated");
    }

    #[test]
    fn a_refusal_is_left_alone() {
        let mut out = json!({ "refusal": "query_invalid", "message": "m" });
        fit(&mut out, 1, 0, &size);
        assert_eq!(out, json!({ "refusal": "query_invalid", "message": "m" }));
    }
}
