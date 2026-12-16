// SPDX-License-Identifier: AGPL-3.0-or-later
//! The align read path's latency, before and after the documents layer
//! (docs/OPEN_LAYERS.md §8), on the lean fixture's Federalist and SEP texts.
//!
//! This machine's installed `federalist-starter` and `sep` corpora carry no
//! text store (`text_store = false`), so there is no `texts/` path to measure
//! on them. The fixture is the same two recipes' texts (all 85 Federalist
//! essays, 500 SEP articles); the harness builds each group as its own
//! corpus, measures `texts_holding` + `text` over the documents layer, writes
//! the layer's texts back as the old `texts/` store, removes the layer, and
//! measures the same path again. Same records, same texts, same predicate.
//!
//! Ignored: it builds two corpora. Run it as:
//!
//!   cargo test -p corpus-index --test align_latency -- --ignored --nocapture
//!
//! `ALIGN_ROUNDS` overrides the five measured rounds.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use corpus_index::corpus::Corpus;
use corpus_index::index::{
    documents_layer_dir, read_documents_layer, CorpusIndex, DocSource, DocumentInput, DocumentRow,
    TextWriter,
};
use kernel_types::Sha256Hash;

const DIM: usize = 8;

fn fixture_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../quality/lean/fixture/documents.jsonl")
}

fn rounds() -> usize {
    std::env::var("ALIGN_ROUNDS")
        .ok()
        .and_then(|n| n.parse().ok())
        .filter(|n| *n > 0)
        .unwrap_or(5)
}

fn pct(samples: &[Duration], p: f64) -> Duration {
    let mut sorted = samples.to_vec();
    sorted.sort();
    let i = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted[i]
}

/// The align read path's text half: every stored text the predicate keeps,
/// then the first ten of them read whole. The lexical search before it is
/// unchanged by the layer.
async fn measure(index: &CorpusIndex, rounds: usize) -> Result<(Duration, Duration), String> {
    let mut samples = Vec::with_capacity(rounds);
    for _ in 0..rounds {
        let started = Instant::now();
        let names = match index.texts_holding(|text| text.contains("the")).await {
            Ok(Ok(names)) => names,
            Ok(Err(absence)) => return Err(format!("texts not readable: {absence:?}")),
            Err(e) => return Err(format!("texts_holding: {e}")),
        };
        for name in names.iter().take(10) {
            match index.text(name).await {
                Ok(Ok(_)) => {}
                Ok(Err(absence)) => return Err(format!("text {name}: {absence:?}")),
                Err(e) => return Err(format!("text {name}: {e}")),
            }
        }
        samples.push(started.elapsed());
    }
    Ok((pct(&samples, 0.5), pct(&samples, 0.95)))
}

struct FixtureDoc {
    id: String,
    title: Option<String>,
    url: Option<String>,
    text: String,
}

/// The fixture's documents for one source, in file order.
fn fixture_docs(source: &str) -> Vec<FixtureDoc> {
    let raw = std::fs::read_to_string(fixture_path()).unwrap();
    let mut out = Vec::new();
    for line in raw.lines().filter(|l| !l.trim().is_empty()) {
        let v: serde_json::Value = serde_json::from_str(line).unwrap();
        if v.get("source").and_then(|s| s.as_str()) != Some(source) {
            continue;
        }
        out.push(FixtureDoc {
            id: v
                .get("id")
                .and_then(|s| s.as_str())
                .unwrap_or("")
                .to_string(),
            title: v.get("title").and_then(|s| s.as_str()).map(str::to_string),
            url: v.get("url").and_then(|s| s.as_str()).map(str::to_string),
            text: v
                .get("text")
                .and_then(|s| s.as_str())
                .unwrap_or("")
                .to_string(),
        });
    }
    out
}

async fn build(root: &Path, id: &str, docs: &[FixtureDoc]) -> CorpusIndex {
    let index = CorpusIndex::create(&root.join(id), id, id, "m", DIM, true, "MIT")
        .await
        .unwrap();
    let mut writer = TextWriter::open(&index, "fixture@1", true).await.unwrap();
    for (ordinal, doc) in docs.iter().enumerate() {
        writer
            .store_document(DocumentInput {
                text: &doc.text,
                source_id: &doc.id,
                ordinal: ordinal as u32,
                source: &DocSource::Record,
                metadata: None,
                title: doc.title.as_deref(),
                url: doc.url.as_deref(),
            })
            .unwrap();
    }
    writer.flush(&index).await.unwrap();
    index
}

/// Write the layer's rows back as the old one-file-per-text store, then move
/// the layer aside so the reads fall back to `texts/`.
fn write_old_texts(index: &CorpusIndex) {
    let layer = documents_layer_dir(index.path());
    let mut rows: BTreeMap<Sha256Hash, DocumentRow> = BTreeMap::new();
    for row in read_documents_layer(index.path()).unwrap() {
        rows.entry(row.text_sha256).or_insert(row);
    }
    let texts = Corpus::texts_in(index.path());
    std::fs::create_dir_all(&texts).unwrap();
    for (name, row) in rows {
        let path = texts.join(name.to_hex());
        std::fs::write(&path, row.text.as_bytes()).unwrap();
        if let Some(locators) = row.locators {
            std::fs::write(path.with_extension("locators"), locators).unwrap();
        }
    }
    std::fs::rename(&layer, layer.with_extension("layer")).unwrap();
}

#[tokio::test]
#[ignore = "host measurement: builds the fixture's Federalist and SEP corpora"]
async fn the_documents_layer_holds_the_align_read_path() {
    let tmp = tempfile::tempdir().unwrap();
    for (id, source) in [("federalist-starter", "federalist-starter"), ("sep", "sep")] {
        let docs = fixture_docs(source);
        if docs.is_empty() {
            eprintln!("{id}: no fixture documents; skipped");
            continue;
        }
        let index = build(tmp.path(), id, &docs).await;
        let (after_med, after_p95) = measure(&index, rounds()).await.unwrap();
        write_old_texts(&index);
        let (before_med, before_p95) = measure(&index, rounds()).await.unwrap();
        println!(
            "{id}: {} documents; layer median {:?} p95 {:?}; texts/ median {:?} p95 {:?}",
            docs.len(),
            after_med,
            after_p95,
            before_med,
            before_p95
        );
    }
}
