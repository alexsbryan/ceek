//! Retrieval over one pinned revision: a deterministic derived word index,
//! bounded vector ranking over explicit embeddings, and distinct absence,
//! skipping and zero-hit states.
use ceek_corpus::retrieval::{
    EmbeddingStamp, Embeddings, Normalization, PassageEmbedding, RetrievalState, SearchRequest,
    VectorQuery,
};
use ceek_corpus::{Recipe, Snapshot, Store};
use corpus_protocol::{CorpusRef, Custody, Document, Read, Refusal};
use std::collections::BTreeMap;

fn doc(id: &str, text: &str) -> Document {
    Document {
        id: id.into(),
        origin: format!("{id}.md"),
        custody: Custody::Public,
        metadata: BTreeMap::new(),
        text: text.into(),
    }
}

fn recipe() -> Recipe {
    serde_json::from_value(serde_json::json!({
        "corpus": "retrieval-toy",
        "scope": "Synthetic retrieval tests",
        "custody": "Public",
        "split_headings": false,
        "ontology": { "fields": { "record.note": "Many" } },
        "rules": []
    }))
    .unwrap()
}

fn build_snapshot(docs: Vec<Document>) -> Snapshot {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::new(temp.path().join("root"));
    store.build(&recipe(), docs).unwrap()
}

fn stamp(
    snapshot: &Snapshot,
    encoder: &str,
    normalization: Normalization,
    dimension: usize,
) -> EmbeddingStamp {
    EmbeddingStamp {
        encoder: encoder.into(),
        normalization,
        dimension,
        pin: snapshot.reference().clone(),
    }
}

fn embeddings(
    snapshot: &Snapshot,
    encoder: &str,
    dimension: usize,
    vectors: Vec<Vec<f32>>,
) -> Embeddings {
    let passages = snapshot.passages();
    assert_eq!(passages.len(), vectors.len());
    Embeddings {
        stamp: stamp(snapshot, encoder, Normalization::L2, dimension),
        vectors: passages
            .into_iter()
            .zip(vectors)
            .map(|(passage, vector)| PassageEmbedding {
                document_id: passage.document_id,
                passage_id: passage.passage_id,
                vector,
            })
            .collect(),
    }
}

fn query(snapshot: &Snapshot, encoder: &str, vector: Vec<f32>) -> VectorQuery {
    VectorQuery {
        stamp: stamp(snapshot, encoder, Normalization::L2, vector.len()),
        vector,
        min_score: None,
    }
}

fn request(
    words: Option<&str>,
    embeddings: Option<Embeddings>,
    meaning: Option<VectorQuery>,
    limit: usize,
) -> SearchRequest {
    SearchRequest {
        words: words.map(str::to_owned),
        meaning,
        embeddings,
        limit,
    }
}

#[test]
fn toy_neighbors_ties_and_stable_passage_ids_on_one_pin() {
    let docs = vec![
        doc("a", "apple orchard\n\nriver tram"),
        doc("b", "tram fare and tram timetable"),
        doc("c", "coin hoard gold"),
    ];
    let snapshot = build_snapshot(docs.clone());
    let pin = snapshot.reference().clone();
    let passages = snapshot.passages();
    assert_eq!(
        passages
            .iter()
            .map(|p| (p.document_id.as_str(), p.passage_id.as_str()))
            .collect::<Vec<_>>(),
        [
            ("a", "a#paragraph-1"),
            ("a", "a#paragraph-2"),
            ("b", "b#paragraph-1"),
            ("c", "c#paragraph-1"),
        ]
    );
    assert_eq!(passages, snapshot.passages(), "derived passages are stable");

    let corpus = embeddings(
        &snapshot,
        "encoder-a",
        3,
        vec![
            vec![1.0, 0.0, 0.0],
            vec![0.0, 1.0, 0.0],
            vec![0.6, 0.8, 0.0],
            vec![0.0, 0.0, 1.0],
        ],
    );
    let meaning = query(&snapshot, "encoder-a", vec![1.0, 0.0, 0.0]);

    let result = snapshot
        .search(&request(
            Some("tram"),
            Some(corpus.clone()),
            Some(meaning.clone()),
            3,
        ))
        .unwrap();
    assert_eq!(result.pin, pin);
    assert_eq!(result.word.state, RetrievalState::Hits);
    assert_eq!(result.word.total_inspected, 4);
    assert_eq!(result.word.total_hits, 2);
    assert_eq!(
        result
            .word
            .hits
            .iter()
            .map(|h| (
                h.document_id.as_str(),
                h.passage_id.as_str(),
                h.score,
                h.rank,
                h.tie_group,
                h.tie_size
            ))
            .collect::<Vec<_>>(),
        [
            ("b", "b#paragraph-1", 2, 1, 1, 1),
            ("a", "a#paragraph-2", 1, 2, 2, 1),
        ]
    );

    // Known toy neighbors: query [1, 0, 0] ranks a#1, b#1, then a#2/c#1 tied.
    assert_eq!(result.meaning.state, RetrievalState::Hits);
    assert_eq!(result.meaning.total_inspected, 4);
    assert_eq!(result.meaning.total_hits, 4);
    assert_eq!(
        result
            .meaning
            .hits
            .iter()
            .map(|h| (
                h.document_id.as_str(),
                h.passage_id.as_str(),
                h.rank,
                h.tie_group,
                h.tie_size
            ))
            .collect::<Vec<_>>(),
        [
            ("a", "a#paragraph-1", 1, 1, 1),
            ("b", "b#paragraph-1", 2, 2, 1),
            ("a", "a#paragraph-2", 3, 3, 2),
        ]
    );
    assert_eq!(result.meaning.hits[0].score, 1.0);
    assert!((result.meaning.hits[1].score - 0.6).abs() < 1e-6);
    assert_eq!(result.meaning.hits[2].score, 0.0);

    // A limit bounds the page but never the inspected or matched totals.
    let limited = snapshot
        .search(&request(Some("tram"), Some(corpus), Some(meaning), 2))
        .unwrap();
    assert_eq!(limited.word.hits.len(), 2);
    assert_eq!(limited.word.total_hits, 2);
    assert_eq!(limited.word.total_inspected, 4);
    assert_eq!(limited.meaning.hits.len(), 2);
    assert_eq!(limited.meaning.total_hits, 4);
    assert_eq!(limited.meaning.total_inspected, 4);

    // Reordering inputs gives the same pin, derived index and ranking.
    let mut reversed = docs;
    reversed.reverse();
    let reordered = build_snapshot(reversed);
    assert_eq!(reordered.reference(), &pin);
    assert_eq!(
        reordered
            .search(&request(
                Some("tram"),
                Some(embeddings(
                    &reordered,
                    "encoder-a",
                    3,
                    vec![
                        vec![1.0, 0.0, 0.0],
                        vec![0.0, 1.0, 0.0],
                        vec![0.6, 0.8, 0.0],
                        vec![0.0, 0.0, 1.0],
                    ],
                )),
                Some(query(&reordered, "encoder-a", vec![1.0, 0.0, 0.0])),
                3,
            ))
            .unwrap(),
        result
    );
}

#[test]
fn unicode_offsets_and_case_insensitive_tokens() {
    let text = "Zürich 🚋 tram\n\nÅngström café";
    let snapshot = build_snapshot(vec![doc("u", text)]);
    let passages = snapshot.passages();
    assert_eq!(passages.len(), 2);
    assert_eq!((passages[0].start, passages[0].end), (0, 13));
    assert_eq!((passages[1].start, passages[1].end), (15, 28));

    let upper = snapshot
        .search(&request(Some("ZÜRICH"), None, None, 10))
        .unwrap();
    assert_eq!(upper.word.state, RetrievalState::Hits);
    assert_eq!(upper.word.hits.len(), 1);
    assert_eq!(upper.word.hits[0].document_id, "u");
    assert_eq!(upper.word.hits[0].passage_id, "u#paragraph-1");
    assert_eq!((upper.word.hits[0].start, upper.word.hits[0].end), (0, 13));

    let accented = snapshot
        .search(&request(Some("CAFÉ ÅNGSTRÖM"), None, None, 10))
        .unwrap();
    assert_eq!(accented.word.hits.len(), 1);
    assert_eq!(accented.word.hits[0].passage_id, "u#paragraph-2");
    assert_eq!(
        (accented.word.hits[0].start, accented.word.hits[0].end),
        (15, 28)
    );

    // An emoji-only query has no word tokens: skipped, not a zero hit.
    let emoji = snapshot
        .search(&request(Some("🚋"), None, None, 10))
        .unwrap();
    assert_eq!(emoji.word.state, RetrievalState::Skipped);
    assert_eq!(emoji.word.total_inspected, 0);
}

#[test]
fn ranking_ties_share_rank_and_expose_tie_size() {
    let snapshot = build_snapshot(vec![
        doc("a", "alpha"),
        doc("b", "alpha"),
        doc("c", "alpha alpha"),
    ]);
    let result = snapshot
        .search(&request(Some("alpha"), None, None, 10))
        .unwrap();
    assert_eq!(
        result
            .word
            .hits
            .iter()
            .map(|h| (
                h.passage_id.as_str(),
                h.score,
                h.rank,
                h.tie_group,
                h.tie_size
            ))
            .collect::<Vec<_>>(),
        [
            ("c#paragraph-1", 2, 1, 1, 1),
            ("a#paragraph-1", 1, 2, 2, 2),
            ("b#paragraph-1", 1, 2, 2, 2),
        ]
    );
    let limited = snapshot
        .search(&request(Some("alpha"), None, None, 2))
        .unwrap();
    assert_eq!(limited.word.hits.len(), 2);
    assert_eq!(limited.word.hits[1].passage_id, "a#paragraph-1");
    assert_eq!(limited.word.hits[1].tie_size, 2);
    assert_eq!(limited.word.total_hits, 3);

    let corpus = embeddings(
        &snapshot,
        "encoder-a",
        2,
        vec![vec![1.0, 0.0], vec![1.0, 0.0], vec![0.0, 1.0]],
    );
    let meaning = query(&snapshot, "encoder-a", vec![1.0, 0.0]);
    let result = snapshot
        .search(&request(
            None,
            Some(corpus.clone()),
            Some(meaning.clone()),
            10,
        ))
        .unwrap();
    assert_eq!(result.meaning.state, RetrievalState::Hits);
    assert_eq!(
        result
            .meaning
            .hits
            .iter()
            .map(|h| (
                h.passage_id.as_str(),
                h.score,
                h.rank,
                h.tie_group,
                h.tie_size
            ))
            .collect::<Vec<_>>(),
        [
            ("a#paragraph-1", 1.0, 1, 1, 2),
            ("b#paragraph-1", 1.0, 1, 1, 2),
            ("c#paragraph-1", 0.0, 3, 2, 1),
        ]
    );
    let limited = snapshot
        .search(&request(None, Some(corpus), Some(meaning), 1))
        .unwrap();
    assert_eq!(limited.meaning.hits.len(), 1);
    assert_eq!(limited.meaning.hits[0].tie_size, 2);
    assert_eq!(limited.meaning.total_hits, 3);
}

#[test]
fn absent_skipped_and_zero_hits_are_distinct() {
    let snapshot = build_snapshot(vec![doc("a", "alpha beta")]);
    let corpus = embeddings(&snapshot, "encoder-a", 3, vec![vec![1.0, 0.0, 0.0]]);

    let empty = snapshot.search(&request(None, None, None, 5)).unwrap();
    assert_eq!(empty.word.state, RetrievalState::Skipped);
    assert_eq!(empty.word.total_inspected, 0);
    assert_eq!(empty.meaning.state, RetrievalState::Absent);
    assert_eq!(empty.meaning.total_inspected, 0);

    let blank = snapshot
        .search(&request(Some("   "), None, None, 5))
        .unwrap();
    assert_eq!(blank.word.state, RetrievalState::Skipped);

    // Embeddings present but no query vector: skipped, not absent or zero.
    let no_query = snapshot
        .search(&request(None, Some(corpus.clone()), None, 5))
        .unwrap();
    assert_eq!(no_query.meaning.state, RetrievalState::Skipped);
    assert_eq!(no_query.meaning.total_inspected, 0);

    // A word query that runs over the pin and matches nothing is zero hits.
    let word_zero = snapshot
        .search(&request(Some("missing"), Some(corpus.clone()), None, 5))
        .unwrap();
    assert_eq!(word_zero.word.state, RetrievalState::ZeroHits);
    assert_eq!(word_zero.word.total_inspected, 1);
    assert_eq!(word_zero.word.total_hits, 0);
    assert!(word_zero.word.hits.is_empty());

    // A meaning query whose threshold excludes every inspected vector is zero hits.
    let mut strict = query(&snapshot, "encoder-a", vec![1.0, 0.0, 0.0]);
    strict.min_score = Some(1.5);
    let meaning_zero = snapshot
        .search(&request(Some("alpha"), Some(corpus), Some(strict), 5))
        .unwrap();
    assert_eq!(meaning_zero.word.state, RetrievalState::Hits);
    assert_eq!(meaning_zero.meaning.state, RetrievalState::ZeroHits);
    assert_eq!(meaning_zero.meaning.total_inspected, 1);
    assert_eq!(meaning_zero.meaning.total_hits, 0);
    assert!(meaning_zero.meaning.hits.is_empty());
}

#[test]
fn refuses_incomplete_vectors_and_non_finite_values() {
    let snapshot = build_snapshot(vec![doc("a", "alpha")]);
    let passage = snapshot.passages().pop().unwrap();
    let good_stamp = stamp(&snapshot, "encoder-a", Normalization::L2, 3);
    let good_query = query(&snapshot, "encoder-a", vec![1.0, 0.0, 0.0]);

    // Short vector for the declared dimension.
    let short = Embeddings {
        stamp: good_stamp.clone(),
        vectors: vec![PassageEmbedding {
            document_id: passage.document_id.clone(),
            passage_id: passage.passage_id.clone(),
            vector: vec![1.0, 0.0],
        }],
    };
    assert!(matches!(
        snapshot.search(&request(None, Some(short), Some(good_query.clone()), 5)),
        Err(Refusal::Invalid(message)) if message.contains("expected 3")
    ));

    // Missing embedding coverage for a passage.
    let missing = Embeddings {
        stamp: good_stamp.clone(),
        vectors: vec![],
    };
    assert!(matches!(
        snapshot.search(&request(None, Some(missing), Some(good_query.clone()), 5)),
        Err(Refusal::Invalid(message)) if message.contains("missing embedding")
    ));

    // NaN and infinity on the corpus side.
    for bad in [f32::NAN, f32::INFINITY] {
        let corpus = Embeddings {
            stamp: good_stamp.clone(),
            vectors: vec![PassageEmbedding {
                document_id: passage.document_id.clone(),
                passage_id: passage.passage_id.clone(),
                vector: vec![bad, 0.0, 0.0],
            }],
        };
        assert!(matches!(
            snapshot.search(&request(None, Some(corpus), Some(good_query.clone()), 5)),
            Err(Refusal::Invalid(message)) if message.contains("non-finite")
        ));
    }

    // NaN on the query side and in the score threshold.
    let good = Embeddings {
        stamp: good_stamp,
        vectors: vec![PassageEmbedding {
            document_id: passage.document_id,
            passage_id: passage.passage_id,
            vector: vec![1.0, 0.0, 0.0],
        }],
    };
    let bad_query = query(&snapshot, "encoder-a", vec![f32::NAN, 0.0, 0.0]);
    assert!(matches!(
        snapshot.search(&request(None, Some(good.clone()), Some(bad_query), 5)),
        Err(Refusal::Invalid(message)) if message.contains("non-finite")
    ));
    let mut bad_threshold = query(&snapshot, "encoder-a", vec![1.0, 0.0, 0.0]);
    bad_threshold.min_score = Some(f64::NAN);
    assert!(matches!(
        snapshot.search(&request(None, Some(good.clone()), Some(bad_threshold), 5)),
        Err(Refusal::Invalid(message)) if message.contains("minimum score")
    ));

    // Zero vectors cannot be ranked by cosine.
    let zero = Embeddings {
        stamp: stamp(&snapshot, "encoder-a", Normalization::L2, 3),
        vectors: vec![PassageEmbedding {
            document_id: good.vectors[0].document_id.clone(),
            passage_id: good.vectors[0].passage_id.clone(),
            vector: vec![0.0, 0.0, 0.0],
        }],
    };
    assert!(matches!(
        snapshot.search(&request(None, Some(zero), Some(good_query), 5)),
        Err(Refusal::Invalid(message)) if message.contains("zero norm")
    ));
}

#[test]
fn refuses_wrong_same_width_encoder_and_missing_stamp_fields() {
    let snapshot = build_snapshot(vec![doc("a", "alpha")]);
    let corpus = embeddings(&snapshot, "encoder-a", 3, vec![vec![1.0, 0.0, 0.0]]);
    let pin = snapshot.reference().clone();

    // Same width, normalization and pin, but another encoder identity.
    let other = VectorQuery {
        stamp: EmbeddingStamp {
            encoder: "encoder-b".into(),
            normalization: Normalization::L2,
            dimension: 3,
            pin: pin.clone(),
        },
        vector: vec![1.0, 0.0, 0.0],
        min_score: None,
    };
    assert!(matches!(
        snapshot.search(&request(None, Some(corpus.clone()), Some(other), 5)),
        Err(Refusal::Invalid(message)) if message.contains("encoder")
    ));

    // Different normalization.
    let raw = VectorQuery {
        stamp: EmbeddingStamp {
            encoder: "encoder-a".into(),
            normalization: Normalization::None,
            dimension: 3,
            pin: pin.clone(),
        },
        vector: vec![1.0, 0.0, 0.0],
        min_score: None,
    };
    assert!(matches!(
        snapshot.search(&request(None, Some(corpus.clone()), Some(raw), 5)),
        Err(Refusal::Invalid(message)) if message.contains("normalization")
    ));

    // Different declared dimension, even with internally consistent vectors.
    let wider = VectorQuery {
        stamp: EmbeddingStamp {
            encoder: "encoder-a".into(),
            normalization: Normalization::L2,
            dimension: 4,
            pin: pin.clone(),
        },
        vector: vec![1.0, 0.0, 0.0, 0.0],
        min_score: None,
    };
    assert!(matches!(
        snapshot.search(&request(None, Some(corpus.clone()), Some(wider), 5)),
        Err(Refusal::Invalid(message)) if message.contains("dimension")
    ));

    // Empty encoder identity and zero dimension are refused on either side.
    let mut blank_encoder = corpus.clone();
    blank_encoder.stamp.encoder = "  ".into();
    assert!(matches!(
        snapshot.search(&request(
            None,
            Some(blank_encoder),
            Some(query(&snapshot, "encoder-a", vec![1.0, 0.0, 0.0])),
            5
        )),
        Err(Refusal::Invalid(message)) if message.contains("encoder")
    ));
    let zero_dimension = VectorQuery {
        stamp: EmbeddingStamp {
            encoder: "encoder-a".into(),
            normalization: Normalization::L2,
            dimension: 0,
            pin,
        },
        vector: vec![],
        min_score: None,
    };
    assert!(matches!(
        snapshot.search(&request(None, Some(corpus), Some(zero_dimension), 5)),
        Err(Refusal::Invalid(message)) if message.contains("dimension")
    ));

    // All four stamp fields are required at the JSON boundary.
    let valid = serde_json::to_value(stamp(&snapshot, "encoder-a", Normalization::L2, 3)).unwrap();
    for field in ["encoder", "normalization", "dimension", "pin"] {
        let mut missing = valid.clone();
        missing.as_object_mut().unwrap().remove(field);
        assert!(
            serde_json::from_value::<EmbeddingStamp>(missing).is_err(),
            "missing {field} must be refused"
        );
    }
}

#[test]
fn refuses_pins_on_either_side_and_zero_limit() {
    let snapshot = build_snapshot(vec![doc("a", "alpha")]);
    let pin = snapshot.reference().clone();
    let other = CorpusRef {
        revision: "0".repeat(64),
        ..pin.clone()
    };

    let corpus = embeddings(&snapshot, "encoder-a", 3, vec![vec![1.0, 0.0, 0.0]]);
    let mut wrong_corpus = corpus.clone();
    wrong_corpus.stamp.pin = other.clone();
    assert!(matches!(
        snapshot.search(&request(
            None,
            Some(wrong_corpus),
            Some(query(&snapshot, "encoder-a", vec![1.0, 0.0, 0.0])),
            5
        )),
        Err(Refusal::Snapshot)
    ));

    let mut wrong_query = query(&snapshot, "encoder-a", vec![1.0, 0.0, 0.0]);
    wrong_query.stamp.pin = other;
    assert!(matches!(
        snapshot.search(&request(None, Some(corpus.clone()), Some(wrong_query), 5)),
        Err(Refusal::Snapshot)
    ));

    assert!(matches!(
        snapshot.search(&request(
            Some("alpha"),
            Some(corpus),
            Some(query(&snapshot, "encoder-a", vec![1.0, 0.0, 0.0])),
            0
        )),
        Err(Refusal::Invalid(message)) if message.contains("limit")
    ));
}
