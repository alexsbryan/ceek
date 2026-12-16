// SPDX-License-Identifier: AGPL-3.0-or-later
//! One-time migration: an index built before the open layers to the layers.
//!
//! `docs/OPEN_LAYERS.md` §8 says the index carries every column the chunks and
//! embeddings layers need, so both can be re-exported from it. This module is
//! that export for a corpus built before the layers (SEP, Wikipedia): the old
//! `chunks.lance` rows become `documents/`, `chunks/` and `embeddings/` with
//! their old chunk ids and vectors, and the existing `rebuild` then builds the
//! index from them. No model call is made; the vectors are the paid artifact.
//!
//! The documents layer is the one field the old index does not hold as a
//! document: the old `documents` table/`texts/` store may be gone. The caller
//! supplies a JSONL of the canonical documents (the source recipe's rows), or
//! the export reconstructs each document from its chunks (the old chunker's
//! title header and overlap removed) and names the reconstruction.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

use arrow_array::{
    Array, FixedSizeListArray, Float16Array, Float32Array, Int64Array, RecordBatch, StringArray,
};
use futures::TryStreamExt;
use kernel_types::Sha256Hash;
use lancedb::query::ExecutableQuery;

use corpus_index::chunkers::title_unheaded;
use corpus_index::index::{
    chunks_layer_dir, chunks_shards, documents_layer_dir, documents_shards, embeddings_layer_dir,
    embeddings_shards, ChunkRow, ChunksLayerWriter, CorpusIndex, DocumentRow, DocumentsLayerWriter,
    EmbeddingRow, EmbeddingsLayerWriter, VectorElement,
};

use crate::engine::{embed_hash_for, embed_space_json};
use crate::error::{Error, Result};
use crate::recipe::{ChunkerConfig, Recipe};

/// What `ceek-enrich export-layers` was asked to do.
#[derive(Debug, Clone)]
pub struct ExportLayersOptions {
    /// The old corpus's index directory (the `chunks.lance` root).
    pub corpus_root: PathBuf,
    /// The canonical documents, one JSON object per line. `None` reconstructs
    /// each document from its chunks.
    pub documents: Option<PathBuf>,
    /// The embeddings layer's element: f32 preserves the old vectors exactly;
    /// f16 halves the bytes and is a recall choice.
    pub element: VectorElement,
    /// The custody every document gets unless its JSONL/metadata names one.
    pub custody: Option<String>,
    /// The documents layer's extractor tag; the recipe's `[extract]` type by
    /// default.
    pub extractor: Option<String>,
    /// The corpus's recipe, for the extractor tag and the chunker's overlap.
    pub recipe: Option<PathBuf>,
    /// Replace existing layer directories (a resumed export) instead of
    /// refusing.
    pub force: bool,
}

/// What the export wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportLayersReport {
    pub documents: u64,
    pub chunks: u64,
    pub embeddings: u64,
    /// Chunks whose body was found in their document (the span is exact).
    pub placed: u64,
    /// Chunks whose body was not found (the span is 0..0 and named).
    pub unplaced: u64,
    pub text_bytes: u64,
}

#[derive(Debug, Clone)]
struct OldChunk {
    id: u64,
    content: String,
    title: Option<String>,
    url: Option<String>,
    source_doc_id: Option<String>,
    metadata: Option<String>,
    content_hash: Option<String>,
    embedding: Vec<f32>,
}

#[derive(Debug, Clone)]
struct Doc {
    doc_id: String,
    ordinal: u32,
    title: Option<String>,
    url: Option<String>,
    text: String,
    metadata: Option<String>,
    custody: Option<String>,
    extractor: String,
    source_sha256: Option<Sha256Hash>,
    locators: Option<String>,
}

/// Export the old index at `corpus_root` to the three open layers.
pub async fn export_layers(options: ExportLayersOptions) -> Result<ExportLayersReport> {
    let root = &options.corpus_root;
    let index = CorpusIndex::open(root).await?;
    let model = index.embedding_model().to_string();
    let dimensions = index.embedding_dim();

    let chunks = read_old_chunks(&index).await?;
    if chunks.is_empty() {
        return Err(Error::InvalidInput(
            "export-layers: the corpus has no chunks".into(),
        ));
    }

    let recipe = match options.recipe.as_deref() {
        Some(path) => Some(Recipe::from_file(path)?),
        None => None,
    };
    let overlap = recipe.as_ref().map(chunk_overlap).unwrap_or(0);
    let extractor = options
        .extractor
        .clone()
        .or_else(|| recipe.as_ref().map(extract_type))
        .unwrap_or_else(|| "migrated".to_string());

    let mut docs = match options.documents.as_deref() {
        Some(path) => read_documents_jsonl(path)?,
        None => reconstruct_documents(&chunks, overlap, &options, &extractor),
    };
    // `--custody` is the class of every document whose JSONL row or metadata
    // names none, on both paths. The JSONL path once ignored it, and every
    // document of `export-layers --documents <jsonl> --custody peer` was
    // `unknown`, so `publish --grant peer` refused all 54,714 (llama.cpp,
    // 2026-11-28).
    for doc in &mut docs {
        if doc.custody.is_none() {
            doc.custody =
                custody_from_metadata(doc.metadata.as_deref()).or_else(|| options.custody.clone());
        }
    }
    let mut by_doc: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, doc) in docs.iter().enumerate() {
        by_doc.entry(doc.doc_id.clone()).or_default().push(i);
    }
    let missing: BTreeSet<String> = chunks
        .iter()
        .map(doc_key)
        .filter(|doc_id| !by_doc.contains_key(doc_id))
        .collect();
    for doc_id in missing {
        let group: Vec<&OldChunk> = chunks.iter().filter(|c| doc_key(c) == doc_id).collect();
        let doc = reconstruct_one(&doc_id, &group, overlap, &options, &extractor);
        by_doc.entry(doc_id).or_default().push(docs.len());
        docs.push(doc);
    }

    if !options.force
        && (!documents_shards(root)?.is_empty()
            || !chunks_shards(root)?.is_empty()
            || !embeddings_shards(root)?.is_empty())
    {
        return Err(Error::InvalidInput(format!(
            "export-layers: {} already holds an open layer; pass --force to replace it",
            root.display()
        )));
    }
    if options.force {
        for dir in [
            documents_layer_dir(root),
            chunks_layer_dir(root),
            embeddings_layer_dir(root),
        ] {
            if dir.is_dir() {
                std::fs::remove_dir_all(&dir)?;
            }
        }
    }

    let mut text_bytes = 0u64;
    let mut doc_writer = DocumentsLayerWriter::open(root)?;
    for doc in &docs {
        text_bytes += doc.text.len() as u64;
        doc_writer.append([DocumentRow {
            doc_id: doc.doc_id.clone(),
            text_sha256: Sha256Hash::of_str(&doc.text),
            title: doc.title.clone(),
            url: doc.url.clone(),
            text: doc.text.clone(),
            extractor: doc.extractor.clone(),
            source_sha256: doc.source_sha256,
            custody: doc.custody.clone(),
            metadata: doc.metadata.clone(),
            locators: doc.locators.clone(),
            ordinal: doc.ordinal,
        }]);
    }
    let documents_written = doc_writer.flush()? as u64;

    let mut chunk_writer = ChunksLayerWriter::open(root)?;
    let mut embedding_writer = EmbeddingsLayerWriter::open(
        root,
        options.element,
        dimensions,
        embed_space_json(&model, dimensions, options.element),
    )?;
    let mut vectors: BTreeMap<String, Vec<f32>> = BTreeMap::new();
    let mut placed = 0u64;
    let mut unplaced = 0u64;
    for chunk in &chunks {
        let doc_id = doc_key(chunk);
        let body = title_unheaded(chunk.title.as_deref(), &chunk.content);
        let candidates: Vec<&Doc> = by_doc
            .get(&doc_id)
            .map(|indexes| indexes.iter().map(|i| &docs[*i]).collect())
            .unwrap_or_default();
        let doc = if candidates.len() == 1 {
            candidates.first().copied()
        } else {
            candidates
                .iter()
                .copied()
                .find(|doc| !body.is_empty() && doc.text.contains(body))
        };
        let (ordinal, start_char, end_char) = match doc {
            Some(doc) => match doc.text.find(body) {
                Some(pos) if !body.is_empty() => {
                    placed += 1;
                    let start = doc.text[..pos].chars().count() as u32;
                    (doc.ordinal, start, start + body.chars().count() as u32)
                }
                _ => {
                    unplaced += 1;
                    (doc.ordinal, 0, 0)
                }
            },
            None => {
                unplaced += 1;
                (0, 0, 0)
            }
        };
        let embed_hash = embed_hash_for(&model, &chunk.content);
        vectors
            .entry(embed_hash.clone())
            .or_insert_with(|| chunk.embedding.clone());
        chunk_writer.append([ChunkRow {
            chunk_id: chunk.id,
            doc_id,
            ordinal,
            start_char,
            end_char,
            text: Some(chunk.content.clone()),
            content_hash: chunk.content_hash.clone(),
            embed_hash: Some(embed_hash),
        }]);
    }
    let chunks_written = chunk_writer.flush()? as u64;
    for (embed_hash, vector) in vectors {
        embedding_writer.append([EmbeddingRow { embed_hash, vector }]);
    }
    let embeddings_written = embedding_writer.flush()? as u64;
    index.set_text_bytes(text_bytes)?;

    if unplaced > 0 {
        tracing::warn!(
            unplaced,
            "export-layers: chunk bodies not found in their documents; spans recorded 0..0"
        );
    }
    Ok(ExportLayersReport {
        documents: documents_written,
        chunks: chunks_written,
        embeddings: embeddings_written,
        placed,
        unplaced,
        text_bytes,
    })
}

async fn read_old_chunks(index: &CorpusIndex) -> Result<Vec<OldChunk>> {
    let batches: Vec<RecordBatch> = index
        .table()
        .query()
        .execute()
        .await
        .map_err(|e| Error::Database(format!("export-layers: {e}")))?
        .try_collect()
        .await
        .map_err(|e| Error::Database(format!("export-layers: {e}")))?;
    let mut out = Vec::new();
    for batch in &batches {
        let ids = column::<Int64Array>(batch, "id")?;
        let content = column::<StringArray>(batch, "content")?;
        let title = opt_column::<StringArray>(batch, "title");
        let url = opt_column::<StringArray>(batch, "url");
        let source_doc_id = opt_column::<StringArray>(batch, "source_doc_id");
        let metadata = opt_column::<StringArray>(batch, "metadata");
        let content_hash = opt_column::<StringArray>(batch, "content_hash");
        let embeddings = column::<FixedSizeListArray>(batch, "embedding")?;
        for row in 0..batch.num_rows() {
            if content.is_null(row) {
                return Err(Error::Database(
                    "export-layers: a chunk has no content".into(),
                ));
            }
            out.push(OldChunk {
                id: ids.value(row) as u64,
                content: content.value(row).to_string(),
                title: opt_value(title, row),
                url: opt_value(url, row),
                source_doc_id: opt_value(source_doc_id, row),
                metadata: opt_value(metadata, row),
                content_hash: opt_value(content_hash, row),
                embedding: vector_at(embeddings, row)?,
            });
        }
    }
    Ok(out)
}

fn column<'a, T: 'static>(batch: &'a RecordBatch, name: &str) -> Result<&'a T> {
    batch
        .column_by_name(name)
        .and_then(|column| column.as_any().downcast_ref::<T>())
        .ok_or_else(|| Error::Database(format!("export-layers: the index has no `{name}` column")))
}

fn opt_column<'a, T: 'static>(batch: &'a RecordBatch, name: &str) -> Option<&'a T> {
    batch
        .column_by_name(name)
        .and_then(|column| column.as_any().downcast_ref::<T>())
}

fn opt_value(array: Option<&StringArray>, row: usize) -> Option<String> {
    array.and_then(|array| (!array.is_null(row)).then(|| array.value(row).to_string()))
}

fn vector_at(list: &FixedSizeListArray, row: usize) -> Result<Vec<f32>> {
    let values = list.value(row);
    if let Some(vector) = values.as_any().downcast_ref::<Float32Array>() {
        return Ok((0..vector.len()).map(|i| vector.value(i)).collect());
    }
    if let Some(vector) = values.as_any().downcast_ref::<Float16Array>() {
        return Ok((0..vector.len())
            .map(|i| vector.value(i).to_f32())
            .collect());
    }
    Err(Error::Embed(
        "export-layers: an embedding is neither f32 nor f16".into(),
    ))
}

fn doc_key(chunk: &OldChunk) -> String {
    chunk
        .source_doc_id
        .clone()
        .or_else(|| chunk.url.clone())
        .unwrap_or_else(|| format!("doc:{}", chunk.id))
}

fn chunk_overlap(recipe: &Recipe) -> usize {
    match &recipe.chunk {
        ChunkerConfig::Paragraph { overlap_chars, .. }
        | ChunkerConfig::Fixed { overlap_chars, .. } => *overlap_chars,
        _ => 0,
    }
}

fn extract_type(recipe: &Recipe) -> String {
    serde_json::to_value(&recipe.extract)
        .ok()
        .and_then(|value| {
            value
                .get("type")
                .and_then(|kind| kind.as_str())
                .map(str::to_string)
        })
        .unwrap_or_else(|| "migrated".to_string())
}

fn read_documents_jsonl(path: &Path) -> Result<Vec<Doc>> {
    let file = File::open(path)?;
    let mut out = Vec::new();
    for (number, line) in BufReader::new(file).lines().enumerate() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let value: serde_json::Value = serde_json::from_str(&line)
            .map_err(|e| Error::Recipe(format!("{}:{}: {e}", path.display(), number + 1)))?;
        let doc_id = value
            .get("doc_id")
            .or_else(|| value.get("source_doc_id"))
            .or_else(|| value.get("id"))
            .and_then(|id| id.as_str())
            .ok_or_else(|| {
                Error::Recipe(format!("{}:{}: no doc_id", path.display(), number + 1))
            })?;
        let text = value
            .get("text")
            .and_then(|text| text.as_str())
            .ok_or_else(|| Error::Recipe(format!("{}:{}: no text", path.display(), number + 1)))?;
        let source_sha256 = match value.get("source_sha256").and_then(|hash| hash.as_str()) {
            Some(hash) => Some(Sha256Hash::from_hex(hash).ok_or_else(|| {
                Error::Recipe(format!(
                    "{}:{}: source_sha256 is not 64 hex",
                    path.display(),
                    number + 1
                ))
            })?),
            None => None,
        };
        out.push(Doc {
            doc_id: doc_id.to_string(),
            ordinal: value
                .get("ordinal")
                .and_then(|ordinal| ordinal.as_u64())
                .unwrap_or(0) as u32,
            title: value
                .get("title")
                .and_then(|title| title.as_str())
                .map(str::to_string),
            url: value
                .get("url")
                .and_then(|url| url.as_str())
                .map(str::to_string),
            text: text.to_string(),
            metadata: json_string(value.get("metadata")),
            custody: value
                .get("custody")
                .and_then(|custody| custody.as_str())
                .map(str::to_string),
            extractor: value
                .get("extractor")
                .and_then(|extractor| extractor.as_str())
                .unwrap_or("migrated")
                .to_string(),
            source_sha256,
            locators: json_string(value.get("locators")),
        });
    }
    Ok(out)
}

fn json_string(value: Option<&serde_json::Value>) -> Option<String> {
    value.map(|value| {
        value
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| value.to_string())
    })
}

fn reconstruct_documents(
    chunks: &[OldChunk],
    overlap: usize,
    options: &ExportLayersOptions,
    extractor: &str,
) -> Vec<Doc> {
    let mut groups: BTreeMap<String, Vec<&OldChunk>> = BTreeMap::new();
    for chunk in chunks {
        groups.entry(doc_key(chunk)).or_default().push(chunk);
    }
    groups
        .into_iter()
        .map(|(doc_id, group)| reconstruct_one(&doc_id, &group, overlap, options, extractor))
        .collect()
}

fn reconstruct_one(
    doc_id: &str,
    group: &[&OldChunk],
    overlap: usize,
    options: &ExportLayersOptions,
    extractor: &str,
) -> Doc {
    let mut sorted = group.to_vec();
    sorted.sort_by_key(|chunk| chunk.id);
    let first = sorted.first().copied();
    let metadata = first.and_then(|chunk| chunk.metadata.clone());
    let custody = custody_from_metadata(metadata.as_deref()).or_else(|| options.custody.clone());
    let mut text = String::new();
    for chunk in &sorted {
        let body = title_unheaded(chunk.title.as_deref(), &chunk.content);
        if body.is_empty() {
            continue;
        }
        if text.is_empty() {
            text.push_str(body);
        } else {
            let max = overlap.min(text.len()).min(body.len());
            let mut shared = max;
            while shared > 0
                && !(text.is_char_boundary(text.len() - shared)
                    && body.is_char_boundary(shared)
                    && text[text.len() - shared..] == body[..shared])
            {
                shared -= 1;
            }
            if shared > 0 {
                text.push_str(&body[shared..]);
            } else {
                text.push_str("\n\n");
                text.push_str(body);
            }
        }
    }
    if text.is_empty() {
        text = sorted
            .iter()
            .map(|chunk| title_unheaded(chunk.title.as_deref(), &chunk.content))
            .collect::<Vec<_>>()
            .join("\n\n");
    }
    Doc {
        doc_id: doc_id.to_string(),
        ordinal: 0,
        title: first.and_then(|chunk| chunk.title.clone()),
        url: first.and_then(|chunk| chunk.url.clone()),
        text,
        metadata,
        custody,
        extractor: extractor.to_string(),
        source_sha256: None,
        locators: None,
    }
}

fn custody_from_metadata(metadata: Option<&str>) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(metadata?).ok()?;
    value
        .get("custody")
        .and_then(|custody| custody.as_str())
        .map(str::to_string)
}
