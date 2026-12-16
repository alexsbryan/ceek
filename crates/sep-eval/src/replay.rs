// SPDX-License-Identifier: AGPL-3.0-or-later
//! Replay: score a saved run's answers with the ported scorer, with no model.
//! The gate is twofold. The scorer must reproduce the saved per-question fact
//! lists, and the mean must reproduce the figure the run reported. A replay
//! that disagrees with the saved run is a scorer or bank drift, and it stops
//! the eval until it is explained.

use serde_json::Value;

use crate::bank::Bank;
use crate::score::{score_facts_in_text, FactScore};

#[derive(Debug, Clone, PartialEq)]
pub struct Replay {
    pub rows: Vec<RowReplay>,
    /// Mean of the per-question ratios, over questions where a ratio exists.
    pub mean: Option<f32>,
    /// Matched facts over scorable facts, across all questions.
    pub pooled: Option<f32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RowReplay {
    pub question_id: String,
    pub ratio: Option<f32>,
    /// True when the saved row's matched and missing lists equal this replay's.
    pub agrees_with_saved: bool,
}

/// Replay a synth run. Each row's answer is `synth.answer`, scored against the
/// bank question with the same `question_id`.
pub fn replay_synth(bank: &Bank, saved: &Value) -> Result<Replay, String> {
    let results = saved
        .get("results")
        .and_then(Value::as_array)
        .ok_or("the baseline has no `results` array")?;
    let mut rows = Vec::with_capacity(results.len());
    let (mut sum, mut counted) = (0.0f32, 0usize);
    let (mut matched_total, mut scorable_total) = (0usize, 0usize);
    for row in results {
        let id = row
            .get("question_id")
            .and_then(Value::as_str)
            .ok_or("a result row has no `question_id`")?;
        let question = bank
            .questions
            .iter()
            .find(|q| q.id == id)
            .ok_or_else(|| format!("question `{id}` is not in the bank"))?;
        let answer = row
            .pointer("/synth/answer")
            .and_then(Value::as_str)
            .unwrap_or("");
        let ours = score_facts_in_text(&question.expected_facts, answer);
        if let Some(r) = ours.ratio() {
            sum += r;
            counted += 1;
        }
        matched_total += ours.matched.len();
        scorable_total += ours.scorable();
        rows.push(RowReplay {
            question_id: id.to_string(),
            ratio: ours.ratio(),
            agrees_with_saved: agrees_with_saved(row.get("fact_score"), &ours),
        });
    }
    Ok(Replay {
        rows,
        mean: (counted > 0).then(|| sum / counted as f32),
        pooled: (scorable_total > 0).then(|| matched_total as f32 / scorable_total as f32),
    })
}

/// Compare as sets: the saved lists are ordered by the bank, and the replay's are
/// ordered the same way, but the comparison should not depend on that.
fn agrees_with_saved(saved: Option<&Value>, ours: &FactScore) -> bool {
    let Some(saved) = saved else { return false };
    let list = |key: &str| -> Option<Vec<String>> {
        let mut v: Vec<String> = saved
            .get(key)?
            .as_array()?
            .iter()
            .filter_map(|x| x.as_str().map(str::to_string))
            .collect();
        v.sort();
        Some(v)
    };
    let sorted = |v: &[String]| {
        let mut v = v.to_vec();
        v.sort();
        v
    };
    match (list("matched"), list("missing")) {
        (Some(m), Some(x)) => m == sorted(&ours.matched) && x == sorted(&ours.missing),
        _ => false,
    }
}
