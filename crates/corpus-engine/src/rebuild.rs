// SPDX-License-Identifier: AGPL-3.0-or-later
//! Rebuild an index from a corpus's open layers (docs/OPEN_LAYERS.md §2,
//! §4).
//!
//! The layers are the source of truth: `documents` holds each document's
//! text, `chunks` holds the chunks and their ids, and `embeddings` holds one
//! vector per distinct embedded text. The index is the cache; deleting it and
//! rebuilding it from the layers reproduces its rows and its search.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::error::{Error, Result};
use corpus_index::chunkers::title_headed;
use corpus_index::index::{
    read_chunks_layer, read_documents_layer, read_embeddings_layer, ChunkRow, CorpusIndex,
    DocumentRecord, DocumentRow, EmbeddingRow, InsertChunk, VectorElement,
};

/// The index's identity when the source is a fresh layer download with no
/// index of its own (the install path).
#[derive(Debug, Clone)]
pub struct RebuildMeta {
    pub corpus_id: String,
    pub corpus_name: String,
    pub embedding_model: String,
    pub embedding_dimensions: usize,
    pub mesh_sharing: bool,
    pub query_sharing: Option<bool>,
    pub license: String,
    pub element: VectorElement,
    pub build_vector: bool,
    pub build_fts: bool,
}

/// What the rebuild is told.
#[derive(Debug, Clone)]
pub struct RebuildOptions {
    /// The corpus directory holding the layers (and, usually, the old index).
    pub source_root: PathBuf,
    /// A new index directory. It must not exist.
    pub dest: PathBuf,
    /// The identity to build with; `None` reads it from the source index.
    pub meta: Option<RebuildMeta>,
}

/// What a successful rebuild wrote.
#[derive(Debug, Clone)]
pub struct RebuildReport {
    pub corpus_id: String,
    pub dest: PathBuf,
    pub chunks: u64,
    pub vectors: u64,
    pub text_bytes: u64,
}

/// Rebuild `dest` from `source_root`'s documents, chunks and embeddings
/// layers. The chunk ids come from the chunks layer; the vectors from the
/// embeddings layer; the document fields from the documents layer. A chunk
/// with no document, no vector, or no content hash is refused, never
/// defaulted.
pub async fn rebuild_from_layers(options: RebuildOptions) -> Result<RebuildReport> {
    if options.dest.exists() && options.dest != options.source_root {
        return Err(Error::InvalidInput(format!(
            "rebuild refused: {} already exists; choose a new path",
            options.dest.display()
        )));
    }
    let (
        corpus_id,
        corpus_name,
        embedding_model,
        embedding_dimensions,
        mesh_sharing,
        query_sharing,
        license,
        element,
        build_vector,
        build_fts,
    ) = match &options.meta {
        Some(meta) => (
            meta.corpus_id.clone(),
            meta.corpus_name.clone(),
            meta.embedding_model.clone(),
            meta.embedding_dimensions,
            meta.mesh_sharing,
            meta.query_sharing,
            meta.license.clone(),
            meta.element,
            meta.build_vector,
            meta.build_fts,
        ),
        None => {
            let source = CorpusIndex::open(&options.source_root).await?;
            let info = source.info().await?;
            (
                info.corpus_id,
                info.corpus_name,
                info.embedding_model,
                info.embedding_dimensions,
                info.mesh_sharing,
                Some(info.query_sharing),
                source.license()?,
                source.embedding_element(),
                info.vector_index_built,
                info.indexes_built,
            )
        }
    };
    let documents = read_documents_layer(&options.source_root)?;
    let chunks = read_chunks_layer(&options.source_root)?;
    let embeddings = read_embeddings_layer(&options.source_root)?;
    if chunks.is_empty() {
        return Err(Error::InvalidInput(format!(
            "rebuild refused: {} has no chunks layer",
            options.source_root.display()
        )));
    }
    let docs: HashMap<(String, u32), &DocumentRow> = documents
        .iter()
        .map(|d| ((d.doc_id.clone(), d.ordinal), d))
        .collect();
    let vectors: HashMap<&str, &EmbeddingRow> = embeddings
        .iter()
        .map(|e| (e.embed_hash.as_str(), e))
        .collect();

    let mut pairs: Vec<(InsertChunk, Vec<f32>)> = Vec::with_capacity(chunks.len());
    let mut ids: Vec<u64> = Vec::with_capacity(chunks.len());
    let text_bytes: u64 = documents.iter().map(|d| d.text.len() as u64).sum();
    for chunk in &chunks {
        let doc = docs
            .get(&(chunk.doc_id.clone(), chunk.ordinal))
            .ok_or_else(|| {
                Error::InvalidInput(format!(
                    "rebuild refused: chunk {} names no document {}#{}",
                    chunk.chunk_id, chunk.doc_id, chunk.ordinal
                ))
            })?;
        let text = match &chunk.text {
            Some(text) => text.clone(),
            None => {
                let slice = char_slice(&doc.text, chunk.start_char, chunk.end_char);
                title_headed(doc.title.as_deref(), &slice)
            }
        };
        let embed_hash = chunk.embed_hash.as_deref().ok_or_else(|| {
            Error::InvalidInput(format!(
                "rebuild refused: chunk {} has no embed_hash",
                chunk.chunk_id
            ))
        })?;
        let vector = vectors.get(embed_hash).ok_or_else(|| {
            Error::InvalidInput(format!(
                "rebuild refused: chunk {} names embed_hash {embed_hash}, which the embeddings layer lacks",
                chunk.chunk_id
            ))
        })?;
        let content_hash = chunk.content_hash.clone().ok_or_else(|| {
            Error::InvalidInput(format!(
                "rebuild refused: chunk {} has no content_hash",
                chunk.chunk_id
            ))
        })?;
        pairs.push((
            InsertChunk {
                content: text,
                title: doc.title.clone(),
                url: doc.url.clone(),
                metadata: doc.metadata.clone(),
                content_hash: Some(content_hash),
                source_doc_id: Some(chunk.doc_id.clone()),
                source_file: None,
                code: Default::default(),
                unit_id: None,
                text_sha256: Some(doc.text_sha256),
                span: None,
                embed_hash: Some(embed_hash.to_string()),
                doc_ordinal: Some(chunk.ordinal),
                start_char: Some(chunk.start_char),
                end_char: Some(chunk.end_char),
            },
            vector.vector.clone(),
        ));
        ids.push(chunk.chunk_id);
    }

    copy_layers(&options.source_root, &options.dest)?;
    let index = CorpusIndex::create_with_sharing_and_element(
        &options.dest,
        &corpus_id,
        &corpus_name,
        &embedding_model,
        embedding_dimensions,
        mesh_sharing,
        query_sharing,
        &license,
        element,
    )
    .await?;
    index.insert_batch_with_ids(&pairs, &ids).await?;
    let records: Vec<DocumentRecord> = documents
        .iter()
        .map(|doc| DocumentRecord {
            text_sha256: doc.text_sha256,
            extractor: doc.extractor.clone(),
            source_id: doc.doc_id.clone(),
            source_sha256: doc.source_sha256,
            ordinal: doc.ordinal,
            metadata: doc.metadata.clone(),
            text_stored: true,
        })
        .collect();
    index.write_document_records(&records).await?;
    index.set_text_bytes(text_bytes)?;
    if let Ok(stamp) = std::fs::read(corpus_index::corpus::Corpus::recipe_stamp_in(
        &options.source_root,
    )) {
        std::fs::write(
            corpus_index::corpus::Corpus::recipe_stamp_in(&options.dest),
            stamp,
        )?;
    }
    index.build_indexes(build_vector, build_fts, None).await?;
    index.mark_ingestion_complete()?;
    // The records store is built from the ontology families, not re-run.
    for name in crate::index::ontology_names(&options.dest)? {
        let evidence = crate::ontology::LayerEvidence::new(&options.dest)?;
        let layer = crate::index::read_ontology_layer(&options.dest, &name)?.ok_or_else(|| {
            Error::InvalidInput(format!(
                "rebuild: {} has no ontology/{name} family",
                options.dest.display()
            ))
        })?;
        crate::ontology::check_key(&layer, &evidence, None)?;
        crate::ontology::restore_atlas(&options.dest, &name, &options.dest.join("atlas"))?;
    }
    // The vocabulary the atlas was resolved under, when the package carries
    // it (`publish::VOCABULARY_FILE`): typed queries name its types.
    let vocabulary = options
        .source_root
        .join(crate::publish::VOCABULARY_DIR)
        .join(crate::publish::VOCABULARY_FILE);
    if vocabulary.is_file() {
        let atlas = options.dest.join("atlas");
        std::fs::create_dir_all(&atlas)?;
        std::fs::copy(&vocabulary, atlas.join("ontology.json"))?;
    }
    // The reader's account of each document, when the package carries it
    // (`read_account`): read first, so one this build cannot read is refused
    // here and not at the first question.
    let account_dir = options.source_root.join(crate::read_account::ACCOUNT_DIR);
    if crate::read_account::ReadAccount::restored(&account_dir)?.is_some() {
        let atlas = options.dest.join("atlas");
        std::fs::create_dir_all(&atlas)?;
        std::fs::copy(
            account_dir.join(crate::read_account::ACCOUNT_FILE),
            atlas.join(crate::read_account::ACCOUNT_FILE),
        )?;
    }
    // The seed table, when the package carries it (`seeds_layer`), after
    // the atoms and the vocabulary it is fresh against.
    let atlas = options.dest.join("atlas");
    if atlas.join("atoms.json").is_file() {
        crate::seeds_layer::restore_seeds(
            &options.source_root.join(crate::seeds_layer::SEEDS_DIR),
            &atlas,
        )
        .await?;
    }
    Ok(RebuildReport {
        corpus_id,
        dest: options.dest,
        chunks: chunks.len() as u64,
        vectors: embeddings.len() as u64,
        text_bytes,
    })
}

fn char_slice(text: &str, start: u32, end: u32) -> String {
    text.chars()
        .skip(start as usize)
        .take(end.saturating_sub(start) as usize)
        .collect()
}

/// Delete a corpus's index and rebuild it from its own layers, in place.
/// The layers are untouched; the old `chunks.lance`, `documents.lance` and
/// `_corpus_meta.json` are moved aside and restored if the rebuild fails.
pub async fn rebuild_in_place(corpus_root: &Path) -> Result<RebuildReport> {
    let index = CorpusIndex::open(corpus_root).await?;
    let info = index.info().await?;
    let license = index.license()?;
    let element = index.embedding_element();
    let meta = RebuildMeta {
        corpus_id: info.corpus_id.clone(),
        corpus_name: info.corpus_name.clone(),
        embedding_model: info.embedding_model.clone(),
        embedding_dimensions: info.embedding_dimensions,
        mesh_sharing: info.mesh_sharing,
        query_sharing: Some(info.query_sharing),
        license,
        element,
        build_vector: info.vector_index_built,
        build_fts: info.indexes_built,
    };
    drop(index);
    let name = corpus_root
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| Error::InvalidInput("rebuild: the corpus has no directory name".into()))?;
    let backup = corpus_root.with_file_name(format!(".{name}.index-backup-{}", std::process::id()));
    if backup.exists() {
        std::fs::remove_dir_all(&backup)?;
    }
    std::fs::create_dir_all(&backup)?;
    let index_names = ["chunks.lance", "documents.lance", "_corpus_meta.json"];
    for name in index_names {
        let from = corpus_root.join(name);
        if from.exists() {
            std::fs::rename(&from, backup.join(name))?;
        }
    }
    let result = rebuild_from_layers(RebuildOptions {
        source_root: corpus_root.to_path_buf(),
        dest: corpus_root.to_path_buf(),
        meta: Some(meta),
    })
    .await;
    match result {
        Ok(report) => {
            let _ = std::fs::remove_dir_all(&backup);
            match CorpusIndex::open(corpus_root).await {
                Ok(index) => {
                    if let Err(e) = index.write_footprint().await {
                        tracing::warn!(error = %e, "rebuild: the footprint did not measure or write");
                    }
                }
                Err(e) => tracing::warn!(error = %e, "rebuild: the rebuilt index does not reopen"),
            }
            Ok(report)
        }
        Err(e) => {
            for name in index_names {
                let path = corpus_root.join(name);
                if path.is_dir() {
                    let _ = std::fs::remove_dir_all(&path);
                } else if path.exists() {
                    let _ = std::fs::remove_file(&path);
                }
                let saved = backup.join(name);
                if saved.exists() {
                    let _ = std::fs::rename(saved, path);
                }
            }
            let _ = std::fs::remove_dir_all(&backup);
            Err(e)
        }
    }
}

/// Copy the open layer shards (not the local lookup caches) into `dest`.
fn copy_layers(src: &Path, dest: &Path) -> Result<()> {
    if src == dest {
        return Ok(());
    }
    for layer in ["documents", "chunks", "embeddings"] {
        let from = src.join(layer);
        let to = dest.join(layer);
        std::fs::create_dir_all(&to)?;
        if !from.is_dir() {
            continue;
        }
        for entry in std::fs::read_dir(&from)? {
            let entry = entry?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            if name.starts_with("part-") && name.ends_with(".parquet") {
                std::fs::copy(entry.path(), to.join(name))?;
            }
        }
    }
    for name in crate::index::ontology_names(src)? {
        let from = src.join("ontology").join(&name);
        let to = dest.join("ontology").join(&name);
        // A directory with no shard is no family: a package's
        // `ontology/disagreements/` holds records beside the families
        // (spec/ONTOLOGY.md 4.5), and an empty family made here would be
        // refused below as one the repo has not.
        let shards: Vec<_> = std::fs::read_dir(&from)?
            .collect::<std::io::Result<Vec<_>>>()?
            .into_iter()
            .filter(|e| {
                e.file_name()
                    .to_str()
                    .is_some_and(|f| f.starts_with("part-") && f.ends_with(".parquet"))
            })
            .collect();
        if shards.is_empty() {
            continue;
        }
        std::fs::create_dir_all(&to)?;
        for entry in shards {
            std::fs::copy(entry.path(), to.join(entry.file_name()))?;
        }
    }
    // The kept history, whole: departed rows and texts, archived families,
    // the snapshot order. A package published with it installs with it, so a
    // citation to an earlier revision still opens (the operator's act of
    // 2026-11-24, "archives inside a published package").
    copy_tree(
        &crate::index::revisions_dir(src),
        &crate::index::revisions_dir(dest),
    )?;
    Ok(())
}

/// Copy the tree at `from` to `to`, file by file; nothing when `from` does
/// not exist. Names starting with `.` (a partial copy) are skipped.
fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    if !from.is_dir() {
        return Ok(());
    }
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let name = entry.file_name();
        if name.to_string_lossy().starts_with('.') {
            continue;
        }
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &to.join(&name))?;
        } else {
            std::fs::copy(entry.path(), to.join(&name))?;
        }
    }
    Ok(())
}
