//! Deterministic derived retrieval over one pinned revision.
//!
//! Word search derives its index from the snapshot's documents on each call.
//! Meaning search ranks explicit precomputed embeddings and never calls an
//! encoder. Both sides share one pin, report the number of passages inspected
//! and expose rank ties. Results are candidates only: evidence still reopens
//! through `Read::reopen`.
use crate::Snapshot;
use ceek_records::paragraphs;
use corpus_protocol::{CorpusRef, Document, Read, Refusal};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// How an encoder preprocessed its vectors. Both sides of a search must agree.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Normalization {
    /// Vectors are used as the encoder returned them.
    None,
    /// Vectors are L2-normalized by the encoder.
    L2,
}

/// The encoder identity, normalization, width and pinned revision that an
/// embedding set or query vector belongs to. All four fields are required.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EmbeddingStamp {
    pub encoder: String,
    pub normalization: Normalization,
    pub dimension: usize,
    pub pin: CorpusRef,
}

/// One explicit vector for one derived passage in the pinned snapshot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PassageEmbedding {
    pub document_id: String,
    pub passage_id: String,
    pub vector: Vec<f32>,
}

/// Complete explicit embeddings for every derived passage of one pinned
/// revision. No model is called to produce or complete them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Embeddings {
    pub stamp: EmbeddingStamp,
    pub vectors: Vec<PassageEmbedding>,
}

/// A query vector and its encoder stamp. `min_score` filters cosine scores
/// inclusively; absent means every inspected passage is ranked.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VectorQuery {
    pub stamp: EmbeddingStamp,
    pub vector: Vec<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_score: Option<f64>,
}

/// One combined word and meaning search over the snapshot's pinned revision.
/// `limit` bounds each side's returned hits and must be greater than zero.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchRequest {
    pub words: Option<String>,
    pub meaning: Option<VectorQuery>,
    pub embeddings: Option<Embeddings>,
    pub limit: usize,
}

/// A deterministic paragraph of one document, with Unicode scalar offsets.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Passage {
    pub document_id: String,
    pub passage_id: String,
    pub start: usize,
    pub end: usize,
    pub text: String,
}

/// Whether a retrieval side ran, and why it did not.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RetrievalState {
    /// The corpus side is absent: no embeddings were supplied for meaning search.
    Absent,
    /// The query side was omitted or tokenized to nothing, so it did not run.
    Skipped,
    /// The side ran over the pinned revision and matched no passage.
    ZeroHits,
    /// The side ran and returned at least one hit.
    Hits,
}

/// A word-index hit. `rank` is 1-based competition rank; equal scores share a
/// `rank`, a `tie_group` and the full `tie_size` even when `limit` cuts a tie.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WordHit {
    pub document_id: String,
    pub passage_id: String,
    pub start: usize,
    pub end: usize,
    pub score: usize,
    pub rank: usize,
    pub tie_group: usize,
    pub tie_size: usize,
}

/// A vector-ranking hit. Rank and tie fields have the same meaning as
/// [`WordHit`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeaningHit {
    pub document_id: String,
    pub passage_id: String,
    pub start: usize,
    pub end: usize,
    pub score: f64,
    pub rank: usize,
    pub tie_group: usize,
    pub tie_size: usize,
}

/// Word-search result over every passage of the pinned revision. Query and
/// passage text are split into lowercased Unicode alphanumeric tokens; the
/// score is the total occurrence count of the distinct query tokens in the
/// passage. Hits order by score descending, then document ID and offset.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WordSearch {
    pub state: RetrievalState,
    pub total_inspected: usize,
    pub total_hits: usize,
    pub hits: Vec<WordHit>,
}

/// Meaning-search result over every passage of the pinned revision. The score
/// is cosine similarity over finite, non-zero vectors; `min_score` is
/// inclusive. Hits order by score descending, then document ID and offset.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeaningSearch {
    pub state: RetrievalState,
    pub total_inspected: usize,
    pub total_hits: usize,
    pub hits: Vec<MeaningHit>,
}

/// Word and meaning candidates computed together over one pin.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchResult {
    pub pin: CorpusRef,
    pub word: WordSearch,
    pub meaning: MeaningSearch,
}

impl Snapshot {
    /// Derive the stable passage list for this pinned snapshot. Passages follow
    /// the document reader's paragraph segmentation (`\n\n`), in document ID
    /// order, skipping whitespace-only paragraphs. A whitespace-only document
    /// keeps one passage covering its whole text. IDs are stable for a revision.
    pub fn passages(&self) -> Vec<Passage> {
        let mut docs: Vec<&Document> = self.documents().iter().collect();
        docs.sort_by(|a, b| a.id.cmp(&b.id));
        let mut passages = Vec::new();
        for doc in docs {
            let mut found = false;
            for (index, (start, part)) in paragraphs(&doc.text).enumerate() {
                if part.trim().is_empty() {
                    continue;
                }
                let end = start + part.chars().count();
                passages.push(Passage {
                    document_id: doc.id.clone(),
                    passage_id: format!("{}#paragraph-{}", doc.id, index + 1),
                    start,
                    end,
                    text: part.to_string(),
                });
                found = true;
            }
            if !found {
                passages.push(Passage {
                    document_id: doc.id.clone(),
                    passage_id: format!("{}#paragraph-1", doc.id),
                    start: 0,
                    end: doc.text.chars().count(),
                    text: doc.text.clone(),
                });
            }
        }
        passages
    }

    /// Combine word and meaning search over this snapshot's one pinned
    /// revision. Embeddings, when present, must cover every derived passage
    /// exactly once and carry the same encoder identity, normalization,
    /// dimension and pin as the query. Missing corpus embeddings are `Absent`;
    /// an omitted or empty query is `Skipped`; a completed search with no
    /// matches is `ZeroHits`.
    pub fn search(&self, request: &SearchRequest) -> Result<SearchResult, Refusal> {
        if request.limit == 0 {
            return Err(Refusal::Invalid(
                "search limit must be greater than zero".into(),
            ));
        }
        let pin = self.reference().clone();
        let passages = self.passages();
        let corpus = match &request.embeddings {
            Some(embeddings) => Some(prepare_embeddings(embeddings, &passages, &pin)?),
            None => None,
        };
        let query = match &request.meaning {
            Some(meaning) => Some(prepare_query(meaning, &pin)?),
            None => None,
        };
        let word = word_search(&passages, request.words.as_deref(), request.limit);
        let meaning = meaning_search(&passages, corpus.as_ref(), query.as_ref(), request.limit)?;
        Ok(SearchResult { pin, word, meaning })
    }
}

struct PreparedEmbeddings {
    stamp: EmbeddingStamp,
    vectors: Vec<Vec<f32>>,
    norms: Vec<f64>,
}

struct PreparedQuery {
    stamp: EmbeddingStamp,
    vector: Vec<f32>,
    norm: f64,
    min_score: Option<f64>,
}

fn validate_stamp(stamp: &EmbeddingStamp, pin: &CorpusRef, side: &str) -> Result<(), Refusal> {
    if stamp.encoder.trim().is_empty() {
        return Err(Refusal::Invalid(format!(
            "{side} encoder identity is missing"
        )));
    }
    if stamp.dimension == 0 {
        return Err(Refusal::Invalid(format!(
            "{side} embedding dimension must be positive"
        )));
    }
    if &stamp.pin != pin {
        return Err(Refusal::Snapshot);
    }
    Ok(())
}

fn validate_vector(vector: &[f32], dimension: usize, label: &str) -> Result<f64, Refusal> {
    if vector.len() != dimension {
        return Err(Refusal::Invalid(format!(
            "{label} has {} values, expected {dimension}",
            vector.len()
        )));
    }
    let mut sum = 0.0f64;
    for (index, value) in vector.iter().enumerate() {
        if !value.is_finite() {
            return Err(Refusal::Invalid(format!(
                "{label} has a non-finite value at index {index}"
            )));
        }
        let value = f64::from(*value);
        sum += value * value;
    }
    if sum == 0.0 {
        return Err(Refusal::Invalid(format!("{label} has zero norm")));
    }
    Ok(sum.sqrt())
}

fn prepare_embeddings(
    embeddings: &Embeddings,
    passages: &[Passage],
    pin: &CorpusRef,
) -> Result<PreparedEmbeddings, Refusal> {
    validate_stamp(&embeddings.stamp, pin, "corpus")?;
    let by_id: BTreeMap<&str, usize> = passages
        .iter()
        .enumerate()
        .map(|(index, passage)| (passage.passage_id.as_str(), index))
        .collect();
    let mut vectors: Vec<Option<Vec<f32>>> = vec![None; passages.len()];
    let mut norms = vec![0.0f64; passages.len()];
    for item in &embeddings.vectors {
        let &index = by_id
            .get(item.passage_id.as_str())
            .ok_or_else(|| Refusal::Invalid(format!("unknown passage id {}", item.passage_id)))?;
        let passage = &passages[index];
        if item.document_id != passage.document_id {
            return Err(Refusal::Invalid(format!(
                "passage {} belongs to {}, not {}",
                item.passage_id, passage.document_id, item.document_id
            )));
        }
        if vectors[index].is_some() {
            return Err(Refusal::Invalid(format!(
                "duplicate embedding for passage {}",
                item.passage_id
            )));
        }
        let label = format!("embedding for {}", item.passage_id);
        let norm = validate_vector(&item.vector, embeddings.stamp.dimension, &label)?;
        vectors[index] = Some(item.vector.clone());
        norms[index] = norm;
    }
    let mut prepared = Vec::with_capacity(passages.len());
    for (index, slot) in vectors.into_iter().enumerate() {
        let vector = slot.ok_or_else(|| {
            Refusal::Invalid(format!(
                "missing embedding for passage {}",
                passages[index].passage_id
            ))
        })?;
        prepared.push(vector);
    }
    Ok(PreparedEmbeddings {
        stamp: embeddings.stamp.clone(),
        vectors: prepared,
        norms,
    })
}

fn prepare_query(query: &VectorQuery, pin: &CorpusRef) -> Result<PreparedQuery, Refusal> {
    validate_stamp(&query.stamp, pin, "query")?;
    if let Some(min_score) = query.min_score
        && !min_score.is_finite()
    {
        return Err(Refusal::Invalid("minimum score must be finite".into()));
    }
    let norm = validate_vector(&query.vector, query.stamp.dimension, "query vector")?;
    Ok(PreparedQuery {
        stamp: query.stamp.clone(),
        vector: query.vector.clone(),
        norm,
        min_score: query.min_score,
    })
}

fn cosine(a: &[f32], a_norm: f64, b: &[f32], b_norm: f64) -> f64 {
    let dot: f64 = a
        .iter()
        .zip(b)
        .map(|(x, y)| f64::from(*x) * f64::from(*y))
        .sum();
    dot / (a_norm * b_norm)
}

fn meaning_search(
    passages: &[Passage],
    embeddings: Option<&PreparedEmbeddings>,
    query: Option<&PreparedQuery>,
    limit: usize,
) -> Result<MeaningSearch, Refusal> {
    let Some(embeddings) = embeddings else {
        return Ok(MeaningSearch {
            state: RetrievalState::Absent,
            total_inspected: 0,
            total_hits: 0,
            hits: Vec::new(),
        });
    };
    let Some(query) = query else {
        return Ok(MeaningSearch {
            state: RetrievalState::Skipped,
            total_inspected: 0,
            total_hits: 0,
            hits: Vec::new(),
        });
    };
    if embeddings.stamp.encoder != query.stamp.encoder {
        return Err(Refusal::Invalid(format!(
            "encoder mismatch: corpus {}, query {}",
            embeddings.stamp.encoder, query.stamp.encoder
        )));
    }
    if embeddings.stamp.normalization != query.stamp.normalization {
        return Err(Refusal::Invalid(format!(
            "normalization mismatch: corpus {:?}, query {:?}",
            embeddings.stamp.normalization, query.stamp.normalization
        )));
    }
    if embeddings.stamp.dimension != query.stamp.dimension {
        return Err(Refusal::Invalid(format!(
            "dimension mismatch: corpus {}, query {}",
            embeddings.stamp.dimension, query.stamp.dimension
        )));
    }
    let mut scored: Vec<(usize, f64)> = Vec::new();
    for (index, _) in passages.iter().enumerate() {
        let score = cosine(
            &query.vector,
            query.norm,
            &embeddings.vectors[index],
            embeddings.norms[index],
        );
        if !score.is_finite() {
            return Err(Refusal::Invalid("cosine score is not finite".into()));
        }
        if query.min_score.is_none_or(|minimum| score >= minimum) {
            scored.push((index, score));
        }
    }
    scored.sort_by(|a, b| {
        b.1.partial_cmp(&a.1)
            .expect("finite cosine score")
            .then_with(|| passages[a.0].document_id.cmp(&passages[b.0].document_id))
            .then_with(|| passages[a.0].start.cmp(&passages[b.0].start))
            .then_with(|| passages[a.0].passage_id.cmp(&passages[b.0].passage_id))
    });
    let total_inspected = passages.len();
    let total_hits = scored.len();
    let state = if total_hits == 0 {
        RetrievalState::ZeroHits
    } else {
        RetrievalState::Hits
    };
    let mut hits = Vec::new();
    let mut tie_group = 0usize;
    let mut index = 0usize;
    while index < scored.len() && hits.len() < limit {
        let score = scored[index].1;
        let group_start = index;
        while index < scored.len() && scored[index].1 == score {
            index += 1;
        }
        tie_group += 1;
        let rank = group_start + 1;
        let tie_size = index - group_start;
        for &(passage_index, score) in &scored[group_start..index] {
            if hits.len() >= limit {
                break;
            }
            let passage = &passages[passage_index];
            hits.push(MeaningHit {
                document_id: passage.document_id.clone(),
                passage_id: passage.passage_id.clone(),
                start: passage.start,
                end: passage.end,
                score,
                rank,
                tie_group,
                tie_size,
            });
        }
    }
    Ok(MeaningSearch {
        state,
        total_inspected,
        total_hits,
        hits,
    })
}

fn tokenize(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    for ch in text.chars() {
        if ch.is_alphanumeric() {
            current.extend(ch.to_lowercase());
        } else if !current.is_empty() {
            tokens.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

/// Deterministic inverted index derived from the snapshot's passages on every
/// search; it is never stored as evidence.
struct WordIndex {
    postings: BTreeMap<String, BTreeMap<usize, usize>>,
}

impl WordIndex {
    fn derive(passages: &[Passage]) -> Self {
        let mut postings: BTreeMap<String, BTreeMap<usize, usize>> = BTreeMap::new();
        for (index, passage) in passages.iter().enumerate() {
            for token in tokenize(&passage.text) {
                *postings.entry(token).or_default().entry(index).or_insert(0) += 1;
            }
        }
        Self { postings }
    }

    fn scores(&self, query: &BTreeSet<String>, passages: usize) -> Vec<(usize, usize)> {
        let mut scores = vec![0usize; passages];
        for token in query {
            if let Some(postings) = self.postings.get(token) {
                for (&index, &count) in postings {
                    scores[index] += count;
                }
            }
        }
        scores
            .into_iter()
            .enumerate()
            .filter(|(_, score)| *score > 0)
            .collect()
    }
}

fn word_search(passages: &[Passage], words: Option<&str>, limit: usize) -> WordSearch {
    let query: BTreeSet<String> = words
        .map(tokenize)
        .unwrap_or_default()
        .into_iter()
        .collect();
    if query.is_empty() {
        return WordSearch {
            state: RetrievalState::Skipped,
            total_inspected: 0,
            total_hits: 0,
            hits: Vec::new(),
        };
    }
    let index = WordIndex::derive(passages);
    let mut scored = index.scores(&query, passages.len());
    scored.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then_with(|| passages[a.0].document_id.cmp(&passages[b.0].document_id))
            .then_with(|| passages[a.0].start.cmp(&passages[b.0].start))
            .then_with(|| passages[a.0].passage_id.cmp(&passages[b.0].passage_id))
    });
    let total_inspected = passages.len();
    let total_hits = scored.len();
    let state = if total_hits == 0 {
        RetrievalState::ZeroHits
    } else {
        RetrievalState::Hits
    };
    let mut hits = Vec::new();
    let mut tie_group = 0usize;
    let mut index = 0usize;
    while index < scored.len() && hits.len() < limit {
        let score = scored[index].1;
        let group_start = index;
        while index < scored.len() && scored[index].1 == score {
            index += 1;
        }
        tie_group += 1;
        let rank = group_start + 1;
        let tie_size = index - group_start;
        for &(passage_index, score) in &scored[group_start..index] {
            if hits.len() >= limit {
                break;
            }
            let passage = &passages[passage_index];
            hits.push(WordHit {
                document_id: passage.document_id.clone(),
                passage_id: passage.passage_id.clone(),
                start: passage.start,
                end: passage.end,
                score,
                rank,
                tie_group,
                tie_size,
            });
        }
    }
    WordSearch {
        state,
        total_inspected,
        total_hits,
        hits,
    }
}
