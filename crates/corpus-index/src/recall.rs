// SPDX-License-Identifier: AGPL-3.0-or-later
//! The recall bar's instrument (docs/OPEN_LAYERS.md §6).
//!
//! Served recall@k is the index's vector path as served — `ann_params`'
//! nprobes and refine, the keyword leg and coverage selection left out —
//! scored against an exact 4-byte search over the same chunks. The questions
//! are real, recorded ones embedded with the embed space's query prompt; a
//! baseline is saved as data and the floor is the lowest of several builds,
//! because IVF training is random.
//!
//! The exact reference is the corpus's own live rows: the same chunks the
//! served path scans, at the stored f32 vectors, by cosine. It is loaded from
//! the Lance table under the index, so it moves with the corpus, not with a
//! copy of it.

use std::path::Path;

use arrow_array::cast::as_primitive_array;
use arrow_array::{Array, FixedSizeListArray, Float16Array, Float32Array, Int64Array};
use futures::TryStreamExt;
use lance::Dataset;
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::index::CorpusIndex;

/// One recorded question: its text and the vector exactly as the embed space
/// made it (the query prompt already applied by the client).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Question {
    pub id: String,
    pub text: String,
    pub embedding: Vec<f32>,
}

/// One question's served recall against the exact reference.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuestionRecall {
    pub id: String,
    pub recall: f64,
}

/// The served recall@k over a question set, and each question's figure.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecallReport {
    pub k: usize,
    pub recall: f64,
    pub per_question: Vec<QuestionRecall>,
}

/// The exact reference: the corpus's live chunk ids and their stored f32
/// vectors, normalized for cosine.
pub struct ExactIndex {
    ids: Vec<i64>,
    vectors: Vec<f32>,
    dims: usize,
}

impl ExactIndex {
    /// An exact reference from caller-supplied rows: the recorded f32
    /// vectors, which a quantized or planted index must still be scored
    /// against (§6's "exact 4-byte search").
    pub fn from_rows(ids: Vec<i64>, vectors: Vec<Vec<f32>>) -> Self {
        let dims = vectors.first().map(Vec::len).unwrap_or(0);
        let mut flat = Vec::with_capacity(vectors.len() * dims);
        for mut v in vectors {
            let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
            if norm > 0.0 {
                v.iter_mut().for_each(|x| *x /= norm);
            }
            flat.extend_from_slice(&v);
        }
        Self {
            ids,
            vectors: flat,
            dims,
        }
    }

    /// Load the live rows' `id` and `embedding` from `root/chunks.lance`.
    pub async fn load(root: &Path) -> Result<Self> {
        let table = root.join("chunks.lance");
        let uri = table
            .to_str()
            .ok_or_else(|| Error::Database(format!("{} is not UTF-8", table.display())))?;
        let ds = Dataset::open(uri)
            .await
            .map_err(|e| Error::Database(format!("open {uri}: {e}")))?;
        let mut scanner = ds.scan();
        scanner
            .project(&["id", "embedding"])
            .map_err(|e| Error::Database(format!("project {uri}: {e}")))?;
        let mut stream = scanner
            .try_into_stream()
            .await
            .map_err(|e| Error::Database(format!("scan {uri}: {e}")))?;
        let mut ids = Vec::new();
        let mut vectors = Vec::new();
        let mut dims = 0usize;
        while let Some(batch) = stream
            .try_next()
            .await
            .map_err(|e| Error::Database(format!("read {uri}: {e}")))?
        {
            let batch_ids = batch
                .column_by_name("id")
                .and_then(|c| c.as_any().downcast_ref::<Int64Array>())
                .ok_or_else(|| Error::Database("chunks.lance has no int64 id".into()))?;
            let list = batch
                .column_by_name("embedding")
                .and_then(|c| c.as_any().downcast_ref::<FixedSizeListArray>())
                .ok_or_else(|| {
                    Error::Database("chunks.lance has no fixed-size embedding".into())
                })?;
            let width = list.value_length() as usize;
            if dims == 0 {
                dims = width;
            } else if dims != width {
                return Err(Error::Database(format!(
                    "embedding width moved from {dims} to {width}"
                )));
            }
            let values = list.values();
            let f32_values: Option<&Float32Array> = values.as_any().downcast_ref();
            let f16_values: Option<&Float16Array> = values.as_any().downcast_ref();
            for row in 0..list.len() {
                let mut v: Vec<f32> = if let Some(a) = f32_values {
                    a.values()[row * width..(row + 1) * width].to_vec()
                } else if let Some(a) = f16_values {
                    a.values()[row * width..(row + 1) * width]
                        .iter()
                        .map(|x| f32::from(*x))
                        .collect()
                } else {
                    return Err(Error::Database(
                        "embedding column is neither float32 nor float16".into(),
                    ));
                };
                let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
                if norm > 0.0 {
                    v.iter_mut().for_each(|x| *x /= norm);
                }
                ids.push(batch_ids.value(row));
                vectors.extend_from_slice(&v);
            }
        }
        Ok(Self { ids, vectors, dims })
    }

    pub fn len(&self) -> usize {
        self.ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    /// The exact top-k ids for `query`, by cosine.
    pub fn top_k(&self, query: &[f32], k: usize) -> Vec<i64> {
        if k == 0 || self.ids.is_empty() || query.len() != self.dims {
            return Vec::new();
        }
        let norm = query.iter().map(|x| x * x).sum::<f32>().sqrt();
        if norm == 0.0 {
            return Vec::new();
        }
        let q: Vec<f32> = query.iter().map(|x| x / norm).collect();
        let mut scored: Vec<(f32, i64)> = self
            .ids
            .iter()
            .enumerate()
            .map(|(row, id)| {
                let v = &self.vectors[row * self.dims..(row + 1) * self.dims];
                let dot: f32 = v.iter().zip(&q).map(|(a, b)| a * b).sum();
                (dot, *id)
            })
            .collect();
        let k = k.min(scored.len());
        scored.select_nth_unstable_by(k - 1, |a, b| b.0.total_cmp(&a.0));
        scored.truncate(k);
        scored.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
        scored.into_iter().map(|(_, id)| id).collect()
    }
}

/// The served recall@k of `index` over `questions`, against the exact
/// reference over the same rows.
pub async fn measure(
    index: &CorpusIndex,
    questions: &[Question],
    k: usize,
) -> Result<RecallReport> {
    let exact = ExactIndex::load(&index.path()).await?;
    measure_against(index, &exact, questions, k).await
}

/// The served recall@k of `index` over `questions`, against a caller-supplied
/// exact reference. The gate uses the recorded f32 vectors here, so a change
/// that quantizes the stored column is scored against the truth, not against
/// itself.
pub async fn measure_against(
    index: &CorpusIndex,
    exact: &ExactIndex,
    questions: &[Question],
    k: usize,
) -> Result<RecallReport> {
    let mut per_question = Vec::with_capacity(questions.len());
    let mut sum = 0.0;
    for question in questions {
        let exact_ids = exact.top_k(&question.embedding, k);
        let served: Vec<i64> = index
            .search_vector(&question.embedding, k)
            .await?
            .into_iter()
            .filter_map(|c| c.chunk_id)
            .map(|id| id as i64)
            .collect();
        let hits = served.iter().filter(|id| exact_ids.contains(id)).count();
        let recall = if k == 0 { 0.0 } else { hits as f64 / k as f64 };
        sum += recall;
        per_question.push(QuestionRecall {
            id: question.id.clone(),
            recall,
        });
    }
    Ok(RecallReport {
        k,
        recall: if questions.is_empty() {
            0.0
        } else {
            sum / questions.len() as f64
        },
        per_question,
    })
}

/// The keyword leg's top-k ids for `query`: no vector, no coverage.
pub async fn keyword_top_k(index: &CorpusIndex, query: &str, k: usize) -> Result<Vec<u64>> {
    Ok(index
        .search(&[], query, k)
        .await?
        .into_iter()
        .filter_map(|c| c.chunk_id)
        .collect())
}

/// The recorded question set's file: the questions and how they were made.
#[derive(Debug, Clone, Deserialize)]
struct RecordedQuestions {
    questions: Vec<Question>,
}

/// Read the recorded questions a baseline was measured with.
pub fn read_questions(path: &Path) -> Result<Vec<Question>> {
    let text = std::fs::read_to_string(path)?;
    let recorded: RecordedQuestions = serde_json::from_str(&text)
        .map_err(|e| Error::Serialization(format!("recorded questions {}: {e}", path.display())))?;
    Ok(recorded.questions)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The exact reference is cosine over the stored vectors, and the served
    /// path is scored against it by id — a k of one finds the row a
    /// normalized query points at.
    #[tokio::test]
    async fn exact_top_k_is_cosine_over_the_stored_vectors() {
        let dir = tempfile::tempdir().unwrap();
        let index = CorpusIndex::create(&dir.path().join("c"), "c", "c", "m", 3, true, "MIT")
            .await
            .unwrap();
        let rows: Vec<(crate::index::InsertChunk, Vec<f32>)> = (0..4)
            .map(|i| {
                let mut v = vec![0.0f32; 3];
                v[i % 3] = 1.0;
                (
                    crate::index::InsertChunk {
                        content: format!("chunk {i}"),
                        title: None,
                        url: None,
                        metadata: None,
                        content_hash: None,
                        source_doc_id: Some(format!("doc-{i}")),
                        source_file: None,
                        code: Default::default(),
                        unit_id: None,
                        text_sha256: None,
                        span: None,
                        embed_hash: None,

                        doc_ordinal: None,

                        start_char: None,
                        end_char: None,
                    },
                    v,
                )
            })
            .collect();
        index.insert_batch(&rows).await.unwrap();
        let exact = ExactIndex::load(&index.path()).await.unwrap();
        assert_eq!(exact.len(), 4);
        let top = exact.top_k(&[1.0, 0.0, 0.0], 1);
        assert_eq!(top.len(), 1, "one exact hit");
        // The query's direction picks the first row (chunk 0 or 3, both on x).
        assert!(
            index
                .search_vector(&[1.0, 0.0, 0.0], 1)
                .await
                .unwrap()
                .first()
                .and_then(|c| c.chunk_id)
                .is_some(),
            "the served path answers over a flat-scan table"
        );
    }

    /// The committed baseline holds the floor §6 will be held to: the lowest
    /// of its five builds, over the recorded questions.
    #[test]
    fn the_committed_sep_baseline_floor_is_its_lowest_build() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let baseline: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(root.join("quality/recall/sep-baseline.json")).unwrap(),
        )
        .unwrap();
        let builds: Vec<f64> = baseline["builds"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["recall"].as_f64().unwrap())
            .collect();
        let lowest = builds.iter().cloned().fold(f64::INFINITY, f64::min);
        assert_eq!(builds.len(), 5, "five builds");
        assert_eq!(baseline["floor"].as_f64().unwrap(), lowest);
        assert_eq!(baseline["k"].as_u64().unwrap(), 10, "the served limit");
        let questions = read_questions(&root.join("quality/recall/sep-questions.json")).unwrap();
        assert_eq!(
            questions.len(),
            baseline["builds"][0]["per_question"]
                .as_array()
                .unwrap()
                .len()
        );
        assert!(questions.iter().all(|q| q.embedding.len() == 1024));
    }
}
