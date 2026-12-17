// SPDX-License-Identifier: AGPL-3.0-or-later
//! The delta a recipe's local source asks of the corpus installed from it:
//! which documents are new, changed or gone, each changed or new one read
//! as the install reads it, ready for [`super::delta::CorpusUpdater`].
//!
//! Why: the delta path had no entry point but tests (a watched folder, which
//! names its own changes). A source that is re-pulled whole, as cityhall
//! pulls Legistar each night, names none, and `refresh` re-embedded every
//! document of it. This compares the new source with the stored document
//! rows, so only what changed is re-read (the operator's act of 2026-11-24,
//! "old claims kept on every update path").
//!
//! The comparison is the stored row's own: a document is changed when the
//! sha256 of its text or of its record (the metadata the install stores,
//! with the recipe's custody) differs. The document's name and ordinal are
//! the install's (its url, else its source id). A document the install
//! stored in several parts (one Markdown file's heading-bounded sections,
//! ordinals 0, 1, ...) is compared part by part and, when any part changed or
//! the parts are more or fewer, replaced whole, each part under its ordinal
//! ([`super::delta::CorpusUpdater::apply_update_parts`]). Which of its read
//! windows changed is found by their words after the update
//! (`ceek-enrich`'s `full_install::carry_checkpoint`), so an edit to one
//! part costs a read of the windows holding it, not of the document.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use kernel_types::Sha256Hash;

use crate::engine::CorpusEngine;
use crate::error::{Error, Result};
use crate::index::history::record_sha256;
use crate::recipe_documents::DeclaredMetadata;
use corpus_index::ingest_port::{FetchedDoc, WatchedUpdate};

/// One part's text and record digests.
type Digests = (Sha256Hash, String);

/// The documents a source update names, and each new or changed one as read.
pub struct SourceUpdate {
    pub update: WatchedUpdate,
    /// Each new or changed document's parts, in ordinal order.
    pub docs: HashMap<String, Vec<FetchedDoc>>,
}

impl CorpusEngine {
    /// The update `source` (the recipe's `local_file`, as resolved by the
    /// caller) asks of installed corpus `corpus_id`.
    pub async fn source_update(&self, corpus_id: &str, source: &Path) -> Result<SourceUpdate> {
        let recipe = self.load_recipe(corpus_id).await?;
        let root = self.index_dir().join(corpus_id);
        let declared = DeclaredMetadata::of(&recipe, None);
        let extractor = self.recipe_extractor(&recipe)?;
        // The recipe's filters, as the install applies them (engine/ingest.rs):
        // a document the install drops is not new, and one that no longer
        // passes is gone, as a fresh install would leave it.
        let filter = crate::filters::build_filter_pipeline(
            &recipe.filters,
            recipe.filter_mode.mode,
            Some(self.recipes_dir()),
        )?;

        // The stored rows: name -> each part's (text, record) digests, by
        // ordinal.
        let mut stored: BTreeMap<String, BTreeMap<u32, Digests>> = BTreeMap::new();
        crate::index::for_each_document_row(&root, |row| {
            stored.entry(row.doc_id.clone()).or_default().insert(
                row.ordinal,
                (row.text_sha256, record_sha256(row.metadata.as_deref())),
            );
            Ok(())
        })?;

        // The source's documents as the install reads them: a name's parts
        // come one after another and are numbered from 0 (`SourceOrdinals`).
        let mut read: Vec<(String, Vec<(Digests, FetchedDoc)>)> = Vec::new();
        for doc in extractor.extract(source)? {
            let doc = doc?;
            if !filter.accept(&doc) {
                continue;
            }
            let name = doc.url.clone().unwrap_or_else(|| doc.source_id.clone());
            let ordinal = match read.last() {
                Some((last, parts)) if *last == name => parts.len() as u32,
                _ if read.iter().any(|(n, _)| *n == name) => {
                    return Err(Error::InvalidInput(format!(
                        "{name} is read in parts that do not come one after another; the install numbers \
                         such parts from 0 again, so the update cannot match them to the parts it stored (use refresh)"
                    )));
                }
                _ => {
                    read.push((name.clone(), Vec::new()));
                    0
                }
            };
            let content =
                crate::engine::canonical_content(&doc.content, recipe.corpus.strip_think_blocks);
            let text_read = declared.read(&content, &name, &doc.source)?;
            let input = declared.input(
                &text_read.text,
                &name,
                ordinal,
                &doc.source,
                doc.metadata.as_ref(),
                doc.title.as_deref(),
                doc.url.as_deref(),
            );
            let digests = (
                Sha256Hash::of_str(&text_read.text),
                record_sha256(input.metadata.as_deref()),
            );
            let fetched = FetchedDoc {
                content: doc.content.clone(),
                source: doc.source.clone(),
                title: doc.title.clone(),
                url: doc.url.clone(),
                metadata: doc.metadata.clone(),
            };
            if let Some((_, parts)) = read.last_mut() {
                parts.push((digests, fetched));
            }
        }

        let mut entries = HashMap::new();
        let mut docs = HashMap::new();
        let (mut new_documents, mut updated_documents) = (Vec::new(), Vec::new());
        for (name, parts) in read {
            // A one-part document keeps the manifest entry it always had.
            let entry = parts
                .iter()
                .map(|((t, r), _)| format!("{}:{r}", t.to_hex()))
                .collect::<Vec<_>>()
                .join(";");
            entries.insert(name.clone(), entry);
            match stored.get(&name) {
                None => new_documents.push(name.clone()),
                // The stored parts, numbered 0.. with no gap, each as read now.
                Some(held)
                    if held.len() == parts.len()
                        && held
                            .iter()
                            .zip(&parts)
                            .enumerate()
                            .all(|(i, ((o, d), (now, _)))| *o as usize == i && d == now) =>
                {
                    continue;
                }
                Some(_) => updated_documents.push(name.clone()),
            }
            docs.insert(name, parts.into_iter().map(|(_, f)| f).collect());
        }
        let deleted_documents: Vec<String> = stored
            .keys()
            .filter(|k| !entries.contains_key(*k))
            .cloned()
            .collect();
        new_documents.sort();
        updated_documents.sort();
        Ok(SourceUpdate {
            update: WatchedUpdate {
                corpus_id: corpus_id.to_string(),
                version: format!("source {}", source.display()),
                entries,
                new_documents,
                updated_documents,
                deleted_documents,
            },
            docs,
        })
    }

    /// Apply `delta` (from [`source_update`](Self::source_update)) in place:
    /// each new or changed document stored again, all its parts under their
    /// ordinals, the gone ones removed, through the delta path. `progress`
    /// hears each batch.
    pub async fn apply_source_update(
        self: std::sync::Arc<Self>,
        delta: SourceUpdate,
        progress: corpus_index::ingest_port::WatchedUpdateProgressFn,
    ) -> Result<()> {
        use super::delta::{
            CorpusUpdater, ManifestDiff, PartsFuture, UpdatePhase, UpdateProgress, VersionManifest,
        };
        use corpus_index::ingest_port::WatchedUpdateStage;
        let SourceUpdate { update, docs } = delta;
        let manifest = VersionManifest {
            corpus_id: update.corpus_id.clone(),
            version: update.version.clone(),
            entries: update.entries.clone(),
        };
        let diff = ManifestDiff {
            new_documents: update.new_documents.clone(),
            updated_documents: update.updated_documents.clone(),
            deleted_documents: update.deleted_documents.clone(),
        };
        let (tx, mut rx) = tokio::sync::mpsc::channel::<UpdateProgress>(32);
        let pump = tokio::spawn(async move {
            while let Some(p) = rx.recv().await {
                let stage = match p.phase {
                    UpdatePhase::Deletions => WatchedUpdateStage::Deletions,
                    UpdatePhase::Updates => WatchedUpdateStage::Updates,
                    UpdatePhase::Additions => WatchedUpdateStage::Additions,
                };
                progress(stage, p.current, p.total);
            }
        });
        let docs = std::sync::Arc::new(docs);
        let fetch = move |name: &str| -> PartsFuture {
            let parts = docs.get(name).cloned();
            let name = name.to_string();
            Box::pin(async move {
                parts.ok_or_else(|| {
                    Error::InvalidInput(format!("{name} was not read from the source"))
                })
            })
        };
        let updater = CorpusUpdater::new(self).with_progress_tx(tx);
        let result = updater
            .apply_update_parts(&update.corpus_id, &diff, &manifest, fetch)
            .await;
        drop(updater);
        let _ = pump.await;
        result
    }

    /// The raw line of each document `names` in a JSON-lines `source`, as the
    /// recipe's extractor names documents (its url, else its source id), for
    /// [`CorpusEngine::reindex_by_source_doc_id`], which reads one record's
    /// raw content. A name no line carries is absent from the map; a record
    /// named only by its file and line (no `id`) cannot be found this way.
    pub async fn source_records(
        &self,
        corpus_id: &str,
        source: &Path,
        names: &[String],
    ) -> Result<HashMap<String, String>> {
        use std::io::BufRead;
        let recipe = self.load_recipe(corpus_id).await?;
        if !matches!(recipe.extract, crate::recipe::ExtractorConfig::Jsonl { .. }) {
            return Err(Error::InvalidInput(format!(
                "{corpus_id} is not read from JSON lines; reindex takes a record of a `jsonl` source"
            )));
        }
        let extractor = self.recipe_extractor(&recipe)?;
        let wanted: std::collections::HashSet<&str> = names.iter().map(String::as_str).collect();
        let one = tempfile::NamedTempFile::new()?;
        let mut found = HashMap::new();
        for line in std::io::BufReader::new(std::fs::File::open(source)?).lines() {
            let line = line?;
            if line.trim().is_empty() {
                continue;
            }
            std::fs::write(one.path(), &line)?;
            for doc in extractor.extract(one.path())? {
                let doc = doc?;
                let name = doc.url.clone().unwrap_or(doc.source_id.clone());
                if wanted.contains(name.as_str()) {
                    found.insert(name, line.clone());
                }
            }
            if found.len() == wanted.len() {
                break;
            }
        }
        Ok(found)
    }
}

impl CorpusEngine {
    /// Rebuild corpus `corpus_id`'s `[records]` rows and tables from what it
    /// now holds, as the install builds them after its documents
    /// (`engine::ingest`). An update in place changes documents, and the
    /// records were read from the old ones' metadata: without this, a changed
    /// file kept its old values in `ceek-enrich records`. Returns the report
    /// lines. A recipe with no `[records]` has nothing to rebuild.
    pub async fn rebuild_records(&self, corpus_id: &str) -> Result<Vec<String>> {
        let recipe = self.load_recipe(corpus_id).await?;
        let Some(records) = &recipe.records else {
            return Ok(Vec::new());
        };
        let root = self.index_dir().join(corpus_id);
        let mut lines = Vec::new();
        let report = crate::records::build(&root, records)?;
        if !records.columns.is_empty() {
            lines.extend(report.lines());
        }
        let tables = crate::records::build_tables(
            &root,
            records,
            &self.index_dir().join("_downloads"),
            &recipe.corpus.id,
        )
        .await?;
        for (name, report) in tables {
            for line in report.lines() {
                lines.push(line.replacen("records:", &format!("records table `{name}`:"), 1));
            }
        }
        Ok(lines)
    }
}

#[cfg(test)]
#[path = "from_source_tests.rs"]
mod tests;
