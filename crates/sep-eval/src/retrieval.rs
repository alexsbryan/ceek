// SPDX-License-Identifier: AGPL-3.0-or-later
//! The retrieval-only lane (docs/SEP_EVAL_PLAN.md step 6): hybrid search top
//! `limit` for every bank question, then score the retrieved chunks' facts
//! and titles. No answer model and no judge; this is the retrieval the later
//! passes inherit.
//!
//! The query vectors come from the stored daemon vectors
//! (`quality/recall/sep-questions.json`): the exact query-prompt-plus-EOS
//! vectors the old baseline used. A missing vector is refused by name, never
//! re-embedded with a different prompt.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::bank::LoadedBank;
use crate::score::{score_facts_in_text, score_sources_titles, FactScore, SourceScore};

/// The saved question vectors.
#[derive(Debug, Clone, Deserialize)]
pub struct StoredVectors {
    pub questions: Vec<StoredVector>,
}

/// One question's stored vector.
#[derive(Debug, Clone, Deserialize)]
pub struct StoredVector {
    pub id: String,
    pub text: String,
    pub embedding: Vec<f32>,
}

/// One question's retrieval-only result.
#[derive(Debug, Clone, Serialize)]
pub struct RetrievalRow {
    pub question_id: String,
    pub question: String,
    pub fact: FactScore,
    pub source: SourceScore,
    pub retrieved: Vec<RetrievedChunk>,
}

/// One retrieved chunk, kept for the run record.
#[derive(Debug, Clone, Serialize)]
pub struct RetrievedChunk {
    pub chunk_id: Option<u64>,
    pub title: Option<String>,
    pub score: f32,
    pub content: String,
}

/// The whole retrieval-only run.
#[derive(Debug, Clone, Serialize)]
pub struct RetrievalRun {
    pub bank: String,
    pub bank_sha: String,
    pub corpus: String,
    pub limit: usize,
    pub vectors: String,
    pub index: String,
    pub rows: Vec<RetrievalRow>,
    pub fact_mean: Option<f32>,
    pub source_mean: Option<f32>,
    pub baseline_fact: f32,
    pub baseline_source: f32,
    pub halt: bool,
    pub halt_reason: Option<String>,
}

/// Read the stored vectors.
pub fn load_vectors(path: &Path) -> Result<StoredVectors, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// Where and how to run the retrieval lane.
#[derive(Debug, Clone)]
pub struct RetrievalConfig {
    pub indexes: std::path::PathBuf,
    pub corpus: String,
    pub limit: usize,
    /// The saved retrieval baseline's per-question fact mean (0.956).
    pub baseline_fact: f32,
    /// The saved retrieval baseline's per-question source mean (0.882).
    pub baseline_source: f32,
    /// The halt rule: a fact mean farther than this from `baseline_fact`
    /// stops before the answer pass (0.03).
    pub halt_by: f32,
}

/// Run hybrid search for every question and score the result.
pub async fn run(
    loaded: &LoadedBank,
    vectors: &StoredVectors,
    config: &RetrievalConfig,
) -> Result<RetrievalRun, String> {
    let root = config.indexes.join(&config.corpus);
    let index = corpus_index::index::CorpusIndex::open(&root)
        .await
        .map_err(|e| format!("{}: {e}", root.display()))?;
    let mut rows = Vec::with_capacity(loaded.bank.questions.len());
    for question in &loaded.bank.questions {
        let vector = vectors
            .questions
            .iter()
            .find(|v| v.id == question.id)
            .ok_or_else(|| format!("no stored vector for question `{}`", question.id))?;
        if vector.text != question.question {
            return Err(format!(
                "question `{}`: the stored vector is for different text",
                question.id
            ));
        }
        let retrieved = index
            .search(&vector.embedding, &question.question, config.limit)
            .await
            .map_err(|e| format!("question `{}`: {e}", question.id))?;
        rows.push(score_retrieved(question, retrieved));
    }
    let fact_mean = mean(rows.iter().filter_map(|row| row.fact.ratio()));
    let source_mean = mean(rows.iter().filter_map(|row| row.source.ratio()));
    let halt_reason = match fact_mean {
        Some(mean) if (mean - config.baseline_fact).abs() > config.halt_by => Some(format!(
            "chunk-fact mean {mean:.4} differs from the baseline {:.4} by \
             {:.4}, more than the {:.4} halt rule",
            config.baseline_fact,
            (mean - config.baseline_fact).abs(),
            config.halt_by
        )),
        None => Some("no question had a scorable fact".to_string()),
        _ => None,
    };
    Ok(RetrievalRun {
        bank: loaded.bank.bank.name.clone(),
        bank_sha: loaded.sha.clone(),
        corpus: config.corpus.clone(),
        limit: config.limit,
        vectors: "quality/recall/sep-questions.json".to_string(),
        index: root.display().to_string(),
        rows,
        fact_mean,
        source_mean,
        baseline_fact: config.baseline_fact,
        baseline_source: config.baseline_source,
        halt: halt_reason.is_some(),
        halt_reason,
    })
}

fn score_retrieved(
    question: &crate::bank::Question,
    retrieved: Vec<corpus_index::types::ScoredChunk>,
) -> RetrievalRow {
    let text = retrieved
        .iter()
        .map(|chunk| chunk.content.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let titles: Vec<&str> = retrieved
        .iter()
        .filter_map(|chunk| chunk.title.as_deref())
        .collect();
    RetrievalRow {
        question_id: question.id.clone(),
        question: question.question.clone(),
        fact: score_facts_in_text(&question.expected_facts, &text),
        source: score_sources_titles(&question.expected_sources, &titles),
        retrieved: retrieved
            .into_iter()
            .map(|chunk| RetrievedChunk {
                chunk_id: chunk.chunk_id,
                title: chunk.title,
                score: chunk.score,
                content: chunk.content,
            })
            .collect(),
    }
}

fn mean(values: impl Iterator<Item = f32>) -> Option<f32> {
    let mut count = 0usize;
    let mut sum = 0.0f32;
    for value in values {
        count += 1;
        sum += value;
    }
    (count > 0).then(|| sum / count as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mean_is_over_the_scorable_questions() {
        assert_eq!(mean([1.0, 0.5].into_iter()), Some(0.75));
        assert_eq!(mean(std::iter::empty()), None);
    }
}
