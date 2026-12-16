// SPDX-License-Identifier: AGPL-3.0-or-later
//! `ceek-enrich lean-gate [--record]` — the lean gate's fixture run
//! (docs/OPEN_LAYERS.md §7).
//!
//! `--record` builds the fixture against the model service, records every
//! prepared document text's vector as the `embeddings` layer, and records
//! the fixture's questions as `queries.parquet`. The default run builds the
//! fixture with the REPLAY embedder (a hash lookup, no model), measures the
//! local footprint, the published footprint and served recall, and compares
//! them with `quality/lean.toml`.
//!
//! Exit: 0 passed, 1 failed, 3 could-not-judge. The four verdicts are §7's;
//! the `lean` row in `cargo xtask gate` renders them.
//!
//! The published footprint is measured by writing the §3 layers (documents,
//! chunks, embeddings at the 2-byte default) from the built fixture into a
//! temporary directory and summing them. This fixture writer is a stand-in
//! for the real publish (units 8-12); when that lands, the cap moves to the
//! real writer and only goes down.

use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use arrow_array::{
    Array, ArrayRef, FixedSizeListArray, Float32Array, Int64Array, RecordBatch, StringArray,
};
use arrow_schema::{DataType, Field, Schema};
use half::f16;
use parquet::arrow::ArrowWriter;
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use parquet::basic::Compression;
use parquet::file::properties::WriterProperties;
use serde::Deserialize;

use corpus_engine::{CorpusEngine, CorpusSpec};
use corpus_index::index::CorpusIndex;
use corpus_index::recall::{self, Question};
use corpus_index::types::EmbedFn;
use kernel_types::ContentHash;
use sovereign_contracts::embed_quirks::EmbedQuirks;

const MODEL: &str = "qwen-embedding-0.6b";
const K: usize = 10;
const ID: &str = "lean-fixture";

const FIXTURE_RECIPE: &str = "quality/lean/fixture/recipe.toml";
const FIXTURE_QUESTIONS: &str = "quality/lean/fixture/questions.json";
const FIXTURE_EMBEDDINGS: &str = "quality/lean/fixture/embeddings/part-00000.parquet";
const FIXTURE_QUERIES: &str = "quality/lean/fixture/queries.parquet";
const LEAN_TOML: &str = "quality/lean.toml";
const KEYWORD_BASELINE: &str = "quality/lean/fixture/keyword.json";

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[derive(Debug)]
enum Verdict {
    Passed,
    Failed(String),
    CouldNotJudge(String),
}

impl Verdict {
    fn code(&self) -> i32 {
        match self {
            Self::Passed => 0,
            Self::Failed(_) => 1,
            Self::CouldNotJudge(_) => 3,
        }
    }
}

#[derive(Deserialize)]
struct LeanFile {
    fixture: LeanFixture,
    cap: LeanCaps,
    floor: LeanFloor,
}

#[derive(Deserialize)]
struct LeanFixture {
    k: usize,
}

#[derive(Deserialize)]
struct LeanCaps {
    local: f64,
    published: f64,
}

#[derive(Deserialize)]
struct LeanFloor {
    recall_at_k: f64,
}

#[derive(Deserialize)]
struct FixtureQuestion {
    id: String,
    text: String,
}

/// The fixture's recorded embedding layer: prepared-text hash → vector.
fn read_embeddings(path: &Path) -> Result<HashMap<String, Vec<f32>>, String> {
    let file = File::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
    let reader = ParquetRecordBatchReaderBuilder::try_new(file)
        .map_err(|e| format!("read {}: {e}", path.display()))?
        .build()
        .map_err(|e| format!("read {}: {e}", path.display()))?;
    let mut out = HashMap::new();
    for batch in reader {
        let batch = batch.map_err(|e| format!("read {}: {e}", path.display()))?;
        let hashes = batch
            .column_by_name("embed_hash")
            .and_then(|c| c.as_any().downcast_ref::<StringArray>())
            .ok_or_else(|| format!("{} has no embed_hash column", path.display()))?;
        let list = batch
            .column_by_name("embedding")
            .and_then(|c| c.as_any().downcast_ref::<FixedSizeListArray>())
            .ok_or_else(|| format!("{} has no fixed-size embedding column", path.display()))?;
        let values: &Float32Array = arrow_array::cast::as_primitive_array(list.values().as_ref());
        let width = list.value_length() as usize;
        for row in 0..batch.num_rows() {
            out.insert(
                hashes.value(row).to_string(),
                values.values()[row * width..(row + 1) * width].to_vec(),
            );
        }
    }
    Ok(out)
}

fn write_parquet(path: &Path, batch: &RecordBatch) -> Result<u64, String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    }
    let file = File::create(path).map_err(|e| format!("create {}: {e}", path.display()))?;
    let props = WriterProperties::builder()
        .set_compression(Compression::ZSTD(Default::default()))
        .build();
    let mut writer = ArrowWriter::try_new(file, batch.schema(), Some(props))
        .map_err(|e| format!("write {}: {e}", path.display()))?;
    writer
        .write(batch)
        .map_err(|e| format!("write {}: {e}", path.display()))?;
    writer
        .close()
        .map_err(|e| format!("write {}: {e}", path.display()))?;
    std::fs::metadata(path)
        .map(|m| m.len())
        .map_err(|e| format!("stat {}: {e}", path.display()))
}

fn vector_list(vectors: &[Vec<f32>], dims: usize) -> Result<FixedSizeListArray, String> {
    let flat: Vec<f32> = vectors.iter().flatten().copied().collect();
    let values = Float32Array::from(flat);
    Ok(FixedSizeListArray::new(
        Arc::new(Field::new("item", DataType::Float32, true)),
        dims as i32,
        Arc::new(values),
        None,
    ))
}

fn half_list(vectors: &[Vec<f32>], dims: usize) -> Result<FixedSizeListArray, String> {
    let flat: Vec<f16> = vectors
        .iter()
        .flatten()
        .map(|v| f16::from_f32(*v))
        .collect();
    let values = arrow_array::Float16Array::from(flat);
    Ok(FixedSizeListArray::new(
        Arc::new(Field::new("item", DataType::Float16, true)),
        dims as i32,
        Arc::new(values),
        None,
    ))
}

fn read_questions(path: &Path) -> Result<Vec<FixtureQuestion>, String> {
    let text =
        std::fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("parse {}: {e}", path.display()))
}

/// Build the fixture with `embed` and return the kept data root and corpus
/// directory.
struct Built {
    _data: tempfile::TempDir,
    root: PathBuf,
}

async fn build(embed: EmbedFn, repo: &Path) -> Result<Built, String> {
    let data = tempfile::tempdir().map_err(|e| format!("temp dir: {e}"))?;
    let recipes = data.path().join("recipes");
    let indexes = data.path().join("indexes");
    let registered = corpus_engine::recipe_install::register(&repo.join(FIXTURE_RECIPE), &recipes)?;
    let recipe = corpus_engine::Recipe::from_file(&registered.registered_at)
        .map_err(|e| format!("recipe {}: {e}", registered.registered_at.display()))?;
    // The fixture's build is deliberately fragmented (a 128-chunk flush):
    // compaction's job is merging appends, and a single 2,000-chunk flush
    // would leave nothing for it to do.
    let engine = CorpusEngine::new(recipes, indexes.clone(), embed)
        .with_embedding_model(MODEL)
        .with_index_flush_size(128);
    engine
        .ingest(&CorpusSpec::Inline(Box::new(recipe)), None)
        .await
        .map_err(|e| format!("fixture build: {e}"))?;
    Ok(Built {
        _data: data,
        root: indexes.join(ID),
    })
}

/// Record the fixture's embeddings and questions against the model service.
async fn record_fixture(repo: &Path) -> Result<Verdict, String> {
    let base = sovereign_contracts::setup_config::client_daemon_base()
        .map_err(|e| format!("no model service: {e}"))?;
    let client = sovereign_enrichment_build::inference_client::DaemonInferenceClient::new(
        &base, "unused", MODEL,
    )
    .map_err(|e| format!("model client at {base}: {e}"))?;
    let (raw, _chat) = client.into_closures();
    let quirks = EmbedQuirks::qwen3_embedding();
    let recorded: Arc<Mutex<BTreeMap<String, Vec<f32>>>> = Arc::new(Mutex::new(BTreeMap::new()));

    let embed: EmbedFn = {
        let raw = Arc::clone(&raw);
        let recorded = Arc::clone(&recorded);
        let quirks = quirks.clone();
        Arc::new(move |text: &str| {
            let prepared = quirks.prepare_document(text);
            let hash = ContentHash::of_str(&prepared).to_hex();
            let raw = Arc::clone(&raw);
            let recorded = Arc::clone(&recorded);
            Box::pin(async move {
                let vector = raw(&prepared).await?;
                recorded.lock().unwrap().insert(hash, vector.clone());
                Ok(vector)
            })
        })
    };

    let built = build(embed, repo).await?;
    let vectors = recorded.lock().unwrap().clone();
    println!(
        "lean-gate --record: {} document vectors from {}",
        vectors.len(),
        built.root.display()
    );

    let dims = vectors.values().next().map(Vec::len).unwrap_or(1024);
    let mut hashes = Vec::with_capacity(vectors.len());
    let mut rows = Vec::with_capacity(vectors.len());
    for (hash, vector) in &vectors {
        hashes.push(hash.clone());
        rows.push(vector.clone());
    }
    let embeddings = RecordBatch::try_new(
        Arc::new(Schema::new(vec![
            Field::new("embed_hash", DataType::Utf8, false),
            Field::new(
                "embedding",
                DataType::FixedSizeList(
                    Arc::new(Field::new("item", DataType::Float32, true)),
                    dims as i32,
                ),
                false,
            ),
        ])),
        vec![
            Arc::new(StringArray::from(hashes)) as ArrayRef,
            Arc::new(vector_list(&rows, dims)?) as ArrayRef,
        ],
    )
    .map_err(|e| format!("embeddings batch: {e}"))?;
    let bytes = write_parquet(&repo.join(FIXTURE_EMBEDDINGS), &embeddings)?;
    println!("lean-gate --record: embeddings layer {bytes} bytes");

    let questions = read_questions(&repo.join(FIXTURE_QUESTIONS))?;
    let mut ids = Vec::with_capacity(questions.len());
    let mut texts = Vec::with_capacity(questions.len());
    let mut qhashes = Vec::with_capacity(questions.len());
    let mut qvectors = Vec::with_capacity(questions.len());
    for q in &questions {
        let prepared = quirks.prepare_query(&q.text);
        let vector = raw(&prepared)
            .await
            .map_err(|e| format!("embed query {}: {e}", q.id))?;
        ids.push(q.id.clone());
        texts.push(q.text.clone());
        qhashes.push(ContentHash::of_str(&prepared).to_hex());
        qvectors.push(vector);
    }
    let queries = RecordBatch::try_new(
        Arc::new(Schema::new(vec![
            Field::new("id", DataType::Utf8, false),
            Field::new("text", DataType::Utf8, false),
            Field::new("embed_hash", DataType::Utf8, false),
            Field::new(
                "vector",
                DataType::FixedSizeList(
                    Arc::new(Field::new("item", DataType::Float32, true)),
                    dims as i32,
                ),
                false,
            ),
        ])),
        vec![
            Arc::new(StringArray::from(ids)) as ArrayRef,
            Arc::new(StringArray::from(texts)) as ArrayRef,
            Arc::new(StringArray::from(qhashes)) as ArrayRef,
            Arc::new(vector_list(&qvectors, dims)?) as ArrayRef,
        ],
    )
    .map_err(|e| format!("queries batch: {e}"))?;
    let bytes = write_parquet(&repo.join(FIXTURE_QUERIES), &queries)?;
    println!(
        "lean-gate --record: {} queries, {bytes} bytes",
        qvectors.len()
    );
    Ok(Verdict::Passed)
}

fn read_queries(path: &Path) -> Result<Vec<Question>, String> {
    let file = File::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
    let reader = ParquetRecordBatchReaderBuilder::try_new(file)
        .map_err(|e| format!("read {}: {e}", path.display()))?
        .build()
        .map_err(|e| format!("read {}: {e}", path.display()))?;
    let mut out = Vec::new();
    for batch in reader {
        let batch = batch.map_err(|e| format!("read {}: {e}", path.display()))?;
        let ids = batch
            .column_by_name("id")
            .and_then(|c| c.as_any().downcast_ref::<StringArray>())
            .ok_or_else(|| format!("{} has no id column", path.display()))?;
        let texts = batch
            .column_by_name("text")
            .and_then(|c| c.as_any().downcast_ref::<StringArray>())
            .ok_or_else(|| format!("{} has no text column", path.display()))?;
        let vectors = batch
            .column_by_name("vector")
            .and_then(|c| c.as_any().downcast_ref::<FixedSizeListArray>())
            .ok_or_else(|| format!("{} has no vector column", path.display()))?;
        let values: &Float32Array =
            arrow_array::cast::as_primitive_array(vectors.values().as_ref());
        let width = vectors.value_length() as usize;
        for row in 0..batch.num_rows() {
            out.push(Question {
                id: ids.value(row).to_string(),
                text: texts.value(row).to_string(),
                embedding: values.values()[row * width..(row + 1) * width].to_vec(),
            });
        }
    }
    Ok(out)
}

/// Write the §3 layers from the built fixture and return their total bytes.
async fn published_bytes(
    root: &Path,
    replay: &HashMap<String, Vec<f32>>,
    dest: &Path,
) -> Result<u64, String> {
    let index = CorpusIndex::open(root)
        .await
        .map_err(|e| format!("open {}: {e}", root.display()))?;
    let dims = index.embedding_dim();

    // documents — one row per document record, with its stored text.
    let (_, records) = index
        .documents()
        .await
        .map_err(|e| format!("documents: {e}"))?
        .map_err(|absence| format!("documents: {absence:?}"))?;
    let mut doc_ids = Vec::new();
    let mut doc_texts = Vec::new();
    let mut doc_shas = Vec::new();
    let mut doc_extractors = Vec::new();
    let mut doc_sources = Vec::new();
    let mut doc_meta = Vec::new();
    for record in &records {
        let stored = index
            .text(&record.text_sha256)
            .await
            .map_err(|e| format!("text {}: {e}", record.text_sha256.to_hex()))?
            .map_err(|absence| format!("text {}: {absence:?}", record.text_sha256.to_hex()))?;
        doc_ids.push(record.source_id.clone());
        doc_texts.push(stored.text);
        doc_shas.push(record.text_sha256.to_hex());
        doc_extractors.push(record.extractor.clone());
        doc_sources.push(record.source_sha256.map(|s| s.to_hex()).unwrap_or_default());
        doc_meta.push(record.metadata.clone().unwrap_or_default());
    }
    let documents = RecordBatch::try_new(
        Arc::new(Schema::new(vec![
            Field::new("doc_id", DataType::Utf8, false),
            Field::new("text_sha256", DataType::Utf8, false),
            Field::new("title", DataType::Utf8, true),
            Field::new("url", DataType::Utf8, true),
            Field::new("text", DataType::Utf8, false),
            Field::new("extractor", DataType::Utf8, false),
            Field::new("source_sha256", DataType::Utf8, true),
            Field::new("custody", DataType::Utf8, false),
            Field::new("metadata", DataType::Utf8, true),
        ])),
        vec![
            Arc::new(StringArray::from(doc_ids)) as ArrayRef,
            Arc::new(StringArray::from(doc_shas)) as ArrayRef,
            Arc::new(StringArray::from(vec![None::<&str>; doc_texts.len()])) as ArrayRef,
            Arc::new(StringArray::from(vec![None::<&str>; doc_texts.len()])) as ArrayRef,
            Arc::new(StringArray::from(doc_texts)) as ArrayRef,
            Arc::new(StringArray::from(doc_extractors)) as ArrayRef,
            Arc::new(StringArray::from(
                doc_sources
                    .into_iter()
                    .map(|s| (!s.is_empty()).then_some(s))
                    .collect::<Vec<_>>(),
            )) as ArrayRef,
            Arc::new(StringArray::from(vec!["public-web"; records.len()])) as ArrayRef,
            Arc::new(StringArray::from(
                doc_meta
                    .into_iter()
                    .map(|s| (!s.is_empty()).then_some(s))
                    .collect::<Vec<_>>(),
            )) as ArrayRef,
        ],
    )
    .map_err(|e| format!("documents batch: {e}"))?;
    let mut total = write_parquet(&dest.join("documents/part-00000.parquet"), &documents)?;

    // chunks — the real layer's rows: id, document, ordinal, place, text,
    // content hash, embed hash.
    let chunks =
        corpus_index::index::read_chunks_layer(root).map_err(|e| format!("chunks layer: {e}"))?;
    let ids: Vec<i64> = chunks.iter().map(|c| c.chunk_id as i64).collect();
    let docs: Vec<String> = chunks.iter().map(|c| c.doc_id.clone()).collect();
    let ordinals: Vec<i64> = chunks.iter().map(|c| c.ordinal as i64).collect();
    let starts: Vec<i64> = chunks.iter().map(|c| c.start_char as i64).collect();
    let ends: Vec<i64> = chunks.iter().map(|c| c.end_char as i64).collect();
    let texts: Vec<String> = chunks
        .iter()
        .map(|c| c.text.clone().unwrap_or_default())
        .collect();
    let content_hashes: Vec<String> = chunks
        .iter()
        .map(|c| c.content_hash.clone().unwrap_or_default())
        .collect();
    let embed_hashes: Vec<String> = chunks
        .iter()
        .map(|c| c.embed_hash.clone().unwrap_or_default())
        .collect();
    let chunks = RecordBatch::try_new(
        Arc::new(Schema::new(vec![
            Field::new("chunk_id", DataType::Int64, false),
            Field::new("doc_id", DataType::Utf8, false),
            Field::new("ordinal", DataType::Int64, false),
            Field::new("start_char", DataType::Int64, false),
            Field::new("end_char", DataType::Int64, false),
            Field::new("text", DataType::Utf8, true),
            Field::new("content_hash", DataType::Utf8, false),
            Field::new("embed_hash", DataType::Utf8, false),
        ])),
        vec![
            Arc::new(Int64Array::from(ids)) as ArrayRef,
            Arc::new(StringArray::from(docs)) as ArrayRef,
            Arc::new(Int64Array::from(ordinals)) as ArrayRef,
            Arc::new(Int64Array::from(starts)) as ArrayRef,
            Arc::new(Int64Array::from(ends)) as ArrayRef,
            Arc::new(StringArray::from(texts)) as ArrayRef,
            Arc::new(StringArray::from(content_hashes)) as ArrayRef,
            Arc::new(StringArray::from(embed_hashes.clone())) as ArrayRef,
        ],
    )
    .map_err(|e| format!("chunks batch: {e}"))?;
    total += write_parquet(&dest.join("chunks/part-00000.parquet"), &chunks)?;

    // embeddings — one row per distinct embed hash, 2-byte as §3 defaults.
    let mut distinct: BTreeMap<&str, &Vec<f32>> = BTreeMap::new();
    for hash in &embed_hashes {
        let vector = replay
            .get(hash)
            .ok_or_else(|| format!("embed_hash {hash} missing from the replay"))?;
        distinct.insert(hash.as_str(), vector);
    }
    let mut hashes = Vec::with_capacity(distinct.len());
    let mut vectors = Vec::with_capacity(distinct.len());
    for (hash, vector) in distinct {
        hashes.push(hash.to_string());
        vectors.push(vector.clone());
    }
    let embeddings = RecordBatch::try_new(
        Arc::new(Schema::new(vec![
            Field::new("embed_hash", DataType::Utf8, false),
            Field::new(
                "embedding",
                DataType::FixedSizeList(
                    Arc::new(Field::new("item", DataType::Float16, true)),
                    dims as i32,
                ),
                false,
            ),
        ])),
        vec![
            Arc::new(StringArray::from(hashes)) as ArrayRef,
            Arc::new(half_list(&vectors, dims)?) as ArrayRef,
        ],
    )
    .map_err(|e| format!("embeddings batch: {e}"))?;
    total += write_parquet(&dest.join("embeddings/part-00000.parquet"), &embeddings)?;
    Ok(total)
}

fn read_lean(path: &Path) -> Result<LeanFile, String> {
    let text =
        std::fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    toml::from_str(&text).map_err(|e| format!("parse {}: {e}", path.display()))
}

async fn judge(repo: &Path) -> Result<Verdict, String> {
    let embeddings = read_embeddings(&repo.join(FIXTURE_EMBEDDINGS))?;
    let replay = Arc::new(embeddings);
    let quirks = EmbedQuirks::qwen3_embedding();
    let plant = std::env::var("LEAN_PLANT").unwrap_or_default();
    let embed: EmbedFn = {
        let replay = Arc::clone(&replay);
        let quirks = quirks.clone();
        let sign = plant == "sign_bits";
        Arc::new(move |text: &str| {
            let prepared = quirks.prepare_document(text);
            let hash = ContentHash::of_str(&prepared).to_hex();
            let vector = replay.get(&hash).cloned();
            Box::pin(async move {
                let mut vector = vector.ok_or_else(|| {
                    corpus_index::Error::Embed(format!(
                        "no recorded embedding for embed_hash {hash} (the replay refuses it)"
                    ))
                })?;
                if sign {
                    vector = vector
                        .into_iter()
                        .map(|x| if x >= 0.0 { 1.0 } else { -1.0 })
                        .collect();
                }
                Ok(vector)
            })
        })
    };
    let built = build(embed, repo).await?;

    if plant == "no_text_bytes" {
        let meta_path = built.root.join("_corpus_meta.json");
        let text = std::fs::read_to_string(&meta_path)
            .map_err(|e| format!("read {}: {e}", meta_path.display()))?;
        let mut meta: serde_json::Value =
            serde_json::from_str(&text).map_err(|e| format!("parse meta: {e}"))?;
        meta.as_object_mut()
            .ok_or_else(|| "meta is not an object".to_string())?
            .remove("text_bytes");
        std::fs::write(
            &meta_path,
            serde_json::to_string_pretty(&meta).map_err(|e| format!("meta: {e}"))?,
        )
        .map_err(|e| format!("write {}: {e}", meta_path.display()))?;
    }

    let footprint = corpus_index::footprint::Footprint::measure(&built.root)
        .await
        .map_err(|e| format!("footprint: {e}"))?;
    if std::env::var("LEAN_VERBOSE").is_ok() {
        for part in &footprint.parts {
            eprintln!("  {} {} B", part.name, part.bytes);
        }
    }
    let Some(text_bytes) = footprint.text_bytes.filter(|n| *n > 0) else {
        return Ok(Verdict::CouldNotJudge(
            "the build recorded no text_bytes; the ratios are could-not-judge".into(),
        ));
    };
    let local = footprint
        .footprint
        .ok_or_else(|| "the footprint has no ratio".to_string())?;

    let published_dir = tempfile::tempdir().map_err(|e| format!("temp dir: {e}"))?;
    let published_bytes = published_bytes(&built.root, &replay, published_dir.path()).await?;
    let published = published_bytes as f64 / text_bytes as f64;

    let index = CorpusIndex::open(&built.root)
        .await
        .map_err(|e| format!("open {}: {e}", built.root.display()))?;
    let questions = read_queries(&repo.join(FIXTURE_QUERIES))?;
    // The exact reference is the RECORDED f32 vectors, not the index's
    // stored ones: a plant or a quantization must be scored against the
    // truth (§6's exact 4-byte search).
    let chunks = corpus_index::index::read_chunks_layer(&built.root)
        .map_err(|e| format!("chunks layer: {e}"))?;
    let mut exact_ids = Vec::with_capacity(chunks.len());
    let mut exact_vectors = Vec::with_capacity(chunks.len());
    for chunk in &chunks {
        let hash = chunk
            .embed_hash
            .as_deref()
            .ok_or_else(|| format!("chunk {} has no embed_hash", chunk.chunk_id))?;
        let vector = replay
            .get(hash)
            .ok_or_else(|| format!("embed_hash {hash} missing from the replay"))?;
        exact_ids.push(chunk.chunk_id as i64);
        exact_vectors.push(vector.clone());
    }
    let exact = recall::ExactIndex::from_rows(exact_ids, exact_vectors);
    let recall = recall::measure_against(&index, &exact, &questions, K)
        .await
        .map_err(|e| format!("recall: {e}"))?;

    // The keyword leg must not move with a storage change (§6). The
    // baseline is recorded from the fixture; every run compares to it.
    let mut keyword_now = BTreeMap::new();
    for question in &questions {
        let ids = recall::keyword_top_k(&index, &question.text, K)
            .await
            .map_err(|e| format!("keyword {}: {e}", question.id))?;
        keyword_now.insert(question.id.clone(), ids);
    }
    if let Ok(path) = std::env::var("LEAN_RECORD_KEYWORD") {
        std::fs::write(
            &path,
            serde_json::to_string_pretty(&keyword_now).map_err(|e| format!("keyword: {e}"))?,
        )
        .map_err(|e| format!("write {path}: {e}"))?;
        println!("lean: keyword baseline written to {path}");
    } else if let Ok(text) = std::fs::read_to_string(repo.join(KEYWORD_BASELINE)) {
        let baseline: BTreeMap<String, Vec<u64>> =
            serde_json::from_str(&text).map_err(|e| format!("keyword baseline: {e}"))?;
        if baseline != keyword_now {
            let moved: Vec<&String> = baseline
                .iter()
                .filter(|(id, ids)| keyword_now.get(*id) != Some(*ids))
                .map(|(id, _)| id)
                .collect();
            return Ok(Verdict::Failed(format!(
                "keyword results moved for {moved:?}"
            )));
        }
    }

    let lean = read_lean(&repo.join(LEAN_TOML))?;
    let k = lean.fixture.k;
    println!(
        "lean: local {local:.3}x (cap {:.3}) published {published:.3}x (cap {:.3}) \
         recall@{k} {:.4} (floor {:.4}) [{} text bytes, {} questions]",
        lean.cap.local,
        lean.cap.published,
        recall.recall,
        lean.floor.recall_at_k,
        text_bytes,
        questions.len(),
    );
    let verdict = if local > lean.cap.local {
        Verdict::Failed(format!("local {local:.3}x over cap {:.3}x", lean.cap.local))
    } else if published > lean.cap.published {
        Verdict::Failed(format!(
            "published {published:.3}x over cap {:.3}x",
            lean.cap.published
        ))
    } else if recall.recall < lean.floor.recall_at_k {
        Verdict::Failed(format!(
            "recall {:.4} under floor {:.4}",
            recall.recall, lean.floor.recall_at_k
        ))
    } else if local < lean.cap.local * 0.99 {
        Verdict::Failed(format!(
            "local cap {:.3}x is stale: the measurement {local:.3}x is {:.1}% under it",
            lean.cap.local,
            (1.0 - local / lean.cap.local) * 100.0
        ))
    } else if published < lean.cap.published * 0.99 {
        Verdict::Failed(format!(
            "published cap {:.3}x is stale: the measurement {published:.3}x is {:.1}% under it",
            lean.cap.published,
            (1.0 - published / lean.cap.published) * 100.0
        ))
    } else {
        Verdict::Passed
    };
    Ok(verdict)
}

pub async fn run(args: &[String]) -> i32 {
    let repo = repo_root();
    let recording = match args {
        [] => false,
        [flag] if flag == "--record" => true,
        _ => {
            eprintln!("usage: ceek-enrich lean-gate [--record]");
            return 2;
        }
    };
    let verdict = if recording {
        record_fixture(&repo).await
    } else {
        judge(&repo).await
    };
    match verdict {
        Ok(verdict) => {
            match &verdict {
                Verdict::Passed => println!("lean: passed"),
                Verdict::Failed(why) => eprintln!("lean: failed: {why}"),
                Verdict::CouldNotJudge(why) => eprintln!("lean: could not judge: {why}"),
            }
            verdict.code()
        }
        Err(e) => {
            eprintln!("lean: could not judge: {e}");
            3
        }
    }
}
