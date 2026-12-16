// SPDX-License-Identifier: AGPL-3.0-or-later
//! The `lean-recall` baseline (docs/OPEN_LAYERS.md §6): rebuild sep's index
//! from its existing vectors, with no model call, five times — IVF training
//! is random — and measure served recall@10 against exact f32-cosine search
//! over the same rows.
//!
//! The questions are the bench lane's 21, recorded in
//! `quality/recall/sep-questions.json` with the embed space's query prompt
//! (unit `embed-query-prompt`). The floor is the lowest of the builds.
//!
//! Ignored: it reads this machine's sep corpus and writes nothing unless
//! `SEP_BASELINE_OUT` names a path. Run it as:
//!
//!   SEP_INDEX=~/.svrnmesh/indexes/sep \
//!   SEP_BASELINE_OUT=quality/recall/sep-baseline.json \
//!   cargo test -p corpus-index --test sep_recall_baseline -- --ignored --nocapture
//!
//! `SEP_BUILDS` overrides the count (default 5).

use arrow_array::cast::as_primitive_array;
use arrow_array::Array;
use arrow_array::{FixedSizeListArray, Float32Array, RecordBatch, StringArray};
use corpus_index::index::{CorpusIndex, InsertChunk};
use corpus_index::recall::{self, Question};
use futures::TryStreamExt;
use lance::Dataset;
use std::path::{Path, PathBuf};

const K: usize = 10;
const DIM: usize = 1024;
const MODEL: &str = "qwen-embedding-0.6b";

fn questions_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../quality/recall/sep-questions.json")
}

fn source_root() -> PathBuf {
    if let Ok(p) = std::env::var("SEP_INDEX") {
        return PathBuf::from(p);
    }
    PathBuf::from(std::env::var("HOME").unwrap_or_default())
        .join(".svrnmesh")
        .join("indexes")
        .join("sep")
}

fn builds() -> usize {
    std::env::var("SEP_BUILDS")
        .ok()
        .and_then(|n| n.parse().ok())
        .filter(|n| *n > 0)
        .unwrap_or(5)
}

fn string(batch: &RecordBatch, name: &str, row: usize) -> Option<String> {
    let col = batch
        .column_by_name(name)?
        .as_any()
        .downcast_ref::<StringArray>()?;
    (!col.is_null(row)).then(|| col.value(row).to_string())
}

/// Insert the source's live rows, with their stored vectors, into `index`.
async fn copy_rows(source: &Path, index: &CorpusIndex) {
    let table = source.join("chunks.lance");
    let ds = Dataset::open(table.to_str().unwrap()).await.unwrap();
    let mut scanner = ds.scan();
    scanner
        .project(&[
            "content",
            "title",
            "url",
            "metadata",
            "content_hash",
            "source_doc_id",
            "embedding",
        ])
        .unwrap();
    let mut stream = scanner.try_into_stream().await.unwrap();
    let mut rows: Vec<(InsertChunk, Vec<f32>)> = Vec::new();
    let mut copied = 0usize;
    while let Some(batch) = stream.try_next().await.unwrap() {
        let list = batch
            .column_by_name("embedding")
            .and_then(|c| c.as_any().downcast_ref::<FixedSizeListArray>())
            .expect("embedding");
        let values: &Float32Array = as_primitive_array(list.values().as_ref());
        for row in 0..batch.num_rows() {
            let embedding = values.values()[row * DIM..(row + 1) * DIM].to_vec();
            rows.push((
                InsertChunk {
                    content: string(&batch, "content", row).unwrap_or_default(),
                    title: string(&batch, "title", row),
                    url: string(&batch, "url", row),
                    metadata: string(&batch, "metadata", row),
                    content_hash: string(&batch, "content_hash", row),
                    source_doc_id: string(&batch, "source_doc_id", row),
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
                embedding,
            ));
            copied += 1;
            if rows.len() >= 2_000 {
                index.insert_batch(&rows).await.unwrap();
                rows.clear();
            }
        }
    }
    if !rows.is_empty() {
        index.insert_batch(&rows).await.unwrap();
    }
    assert_eq!(
        copied as usize,
        ds.count_rows(None).await.unwrap(),
        "every live row copied"
    );
}

#[tokio::test]
#[ignore = "host measurement: rebuilds this machine's sep index five times"]
async fn five_builds_of_seps_index_and_their_floor() {
    let source = source_root();
    let source_version = Dataset::open(source.join("chunks.lance").to_str().unwrap())
        .await
        .unwrap()
        .version()
        .version;
    let questions: Vec<Question> = recall::read_questions(&questions_path()).unwrap();
    println!(
        "source {} at version {source_version}, {} questions, {} builds",
        source.display(),
        questions.len(),
        builds()
    );

    let mut reports = Vec::new();
    for attempt in 1..=builds() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("sep");
        // The committed baseline was measured at the 4-byte element; keep
        // this rebuild in the same format so the floor is comparable.
        let index = CorpusIndex::create_with_sharing_and_element(
            &root,
            "sep",
            "sep",
            MODEL,
            DIM,
            false,
            None,
            "CC0",
            corpus_index::index::VectorElement::F32,
        )
        .await
        .unwrap();
        copy_rows(&source, &index).await;
        let build_at = std::time::Instant::now();
        index.build_indexes(true, false, None).await.unwrap();
        println!(
            "build {attempt}: {} rows indexed in {:?}",
            index.chunk_count().await.unwrap(),
            build_at.elapsed()
        );
        let report = recall::measure(&index, &questions, K).await.unwrap();
        println!("build {attempt}: recall@{K} {:.4}", report.recall);
        reports.push(report);
    }

    let values: Vec<f64> = reports.iter().map(|r| r.recall).collect();
    let floor = values.iter().cloned().fold(f64::INFINITY, f64::min);
    let max = values.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    let mean = values.iter().sum::<f64>() / values.len() as f64;
    let baseline = serde_json::json!({
        "corpus": "sep",
        "corpus_version": source_version,
        "k": K,
        "questions": "quality/recall/sep-questions.json",
        "method": "Five fresh rebuilds of sep from its existing vectors, no model call \
                   (the vector index only; keyword indexes are not part of the recall \
                   figure). Served recall@k is CorpusIndex::search_vector — ann_params' \
                   nprobes 50 and refine 30, no keyword leg, no coverage selection — \
                   scored against exact f32-cosine top-k over the same rows. The floor \
                   is the lowest build, because IVF training is random.",
        "builds": reports,
        "floor": floor,
        "spread": {"min": floor, "max": max, "mean": mean},
    });
    let text = serde_json::to_string_pretty(&baseline).unwrap();
    if let Ok(out) = std::env::var("SEP_BASELINE_OUT") {
        std::fs::write(&out, &text).unwrap();
        println!("baseline written to {out}");
    }
    println!("{text}");
    assert!(!reports.is_empty());
}
