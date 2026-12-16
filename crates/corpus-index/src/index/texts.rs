// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai shared/crates/corpus-index/src/index/texts.rs@4b029d3d0
//! The text store: each document's canonical text, named by the sha256 of its
//! bytes, with one record per document (ADDRESSED_TEXT §3).
//!
//! A text is the string one extracted document's chunks are cut from. It
//! lives at `<index>/texts/<sha256>` ([`Corpus::texts_in`]), written once by
//! temp-and-rename, and its record is a row of the per-corpus `documents`
//! Lance table beside `chunks`. Chunks carry the name in `text_sha256`.
//!
//! [`TextWriter::store_document`] is the one writer, and every ingest path
//! (the main loop, the watched-folder delta, reindex) routes through it. The
//! reads — [`CorpusIndex::text`], [`CorpusIndex::documents_for`],
//! [`CorpusIndex::documents`] — answer a named [`TextAbsence`] rather than
//! an empty result when the corpus cannot answer.
//!
//! The record table is a SET: a row repeated by a resumed ingest names the
//! same document, and every read collapses identical rows.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow::datatypes::{DataType, Field, Schema};
use arrow_array::{Array, BooleanArray, Int64Array, RecordBatch, StringArray};
use arrow_schema::SchemaRef;
use futures::TryStreamExt;
use kernel_types::Sha256Hash;
use lancedb::query::{ExecutableQuery, QueryBase, Select};

use super::documents::{self, custody_of_metadata, DocumentRow, DocumentsLayerWriter};
use super::{read_meta, write_meta, CorpusIndex};
use crate::corpus::Corpus;
use crate::error::{Error, Result};

/// The per-corpus record table, one row per stored text per document.
pub const DOCUMENTS_TABLE: &str = "documents";

/// The keys a front door that read a file itself states on a staged JSONL
/// line (svrn's local-corpus staging). The JSONL extractor reads them as
/// [`DocSource::Hashed`].
pub const STAGED_SOURCE_SHA256: &str = "source_sha256";
pub const STAGED_EXTRACTOR: &str = "extractor";

/// Where an extracted document's bytes came from — what its record's
/// `source_sha256` says. Required on every `ExtractedDoc`, so each extractor
/// decides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocSource {
    /// The extractor read this one file; the writer hashes it, once per path.
    File(PathBuf),
    /// A front door read the bytes itself and states their hash and its own
    /// extractor (svrn's local-corpus staging of PDF, EPUB, DOCX).
    Hashed {
        sha256: Sha256Hash,
        extractor: String,
    },
    /// One record among many in a file (JSONL, CSV, Parquet, dumps): no source
    /// hash, said by name.
    Record,
}

/// One document's record: §3's fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentRecord {
    /// The text's name: sha256 of its UTF-8 bytes.
    pub text_sha256: Sha256Hash,
    /// The recipe's `[extract]` tag `@` the corpus-engine version, or the
    /// extractor a `Hashed` front door stated.
    pub extractor: String,
    /// Today's `source_doc_id`: an attribute, never the name.
    pub source_id: String,
    /// sha256 of the bytes the extractor read; `None` for a record.
    pub source_sha256: Option<Sha256Hash>,
    /// The text's position among its source's texts.
    pub ordinal: u32,
    /// The document's metadata JSON, verbatim.
    pub metadata: Option<String>,
    /// `false` when the recipe declared `store_texts = false`.
    pub text_stored: bool,
}

impl DocumentRecord {
    /// What makes two rows the same document. Metadata is not part of it.
    fn key(&self) -> (Sha256Hash, &str, u32, Option<Sha256Hash>, &str) {
        (
            self.text_sha256,
            self.source_id.as_str(),
            self.ordinal,
            self.source_sha256,
            self.extractor.as_str(),
        )
    }
}

/// Why a corpus cannot answer with a text. Wave 2's routes map each variant to
/// the published reason (`oicp_types::evidence::reasons`); this crate holds
/// no second spelling of those strings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAbsence {
    /// No document of this corpus has that text.
    NotHeld,
    /// The corpus has no text store: written before schema v4, or merged from
    /// a shard that had none.
    TextsNotStored,
    /// The document is held, but its recipe declared `store_texts = false`.
    TextNotStored,
}

/// A read that either answers or names why it cannot.
pub type TextLookup<T> = std::result::Result<T, TextAbsence>;

/// A stored text and every document whose text it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredText {
    pub text: String,
    /// Sorted by `(source_id, ordinal)`. Identical texts from different
    /// sources share one file and have one record each.
    pub documents: Vec<DocumentRecord>,
    /// Where each place of the text starts, as the writer's front door stated
    /// it (JSON, opaque here; `oicp_types::locator::PlacedLocators` for the
    /// engine). `None` when it stated none.
    pub locators: Option<String>,
}

/// What the writer is told about one document.
pub struct DocumentInput<'a> {
    /// The canonical text: `normalize_content(doc.content)`.
    pub text: &'a str,
    pub source_id: &'a str,
    pub ordinal: u32,
    pub source: &'a DocSource,
    /// The record's metadata as JSON text, stored exactly as given: the
    /// recipe's declared text verbatim, or the extractor's value serialized.
    /// corpus-engine decides which (`recipe_documents::DeclaredMetadata`).
    pub metadata: Option<std::borrow::Cow<'a, str>>,
    /// The extractor's title, when it read one. The layer's published field;
    /// a delta that fetches no title leaves it absent.
    pub title: Option<&'a str>,
    /// The extractor's url, when it read one.
    pub url: Option<&'a str>,
}

/// How many source names one record read and delete names in its filter.
pub const REPLACE_BATCH: usize = 256;

/// The one writer of texts and their records for one index directory.
///
/// Texts are written at once; records are buffered and written by
/// [`flush`](Self::flush), which the main ingest calls at each chunk flush, or
/// by [`replace_source`](Self::replace_source) on the delta and reindex paths.
pub struct TextWriter {
    texts_dir: PathBuf,
    layer: DocumentsLayerWriter,
    extractor: String,
    store_texts: bool,
    active: bool,
    pending: Vec<DocumentRecord>,
    last_file: Option<(PathBuf, Sha256Hash)>,
    texts_written: u64,
}

impl TextWriter {
    /// A writer for `index`. The store is begun only on an EMPTY index: an
    /// index that already holds chunks without one predates the store, and
    /// starting it there would make a corpus that holds some of its texts.
    /// Such a writer stores nothing, and the corpus answers `texts not stored`.
    pub async fn open(
        index: &CorpusIndex,
        extractor: impl Into<String>,
        store_texts: bool,
    ) -> Result<Self> {
        let dir = index.path();
        let mut active = index.text_store();
        if !active {
            let chunks = index.chunk_count().await?;
            if chunks == 0 {
                index.set_text_store(true)?;
                active = true;
                tracing::debug!(index = %dir.display(), "text store: begun on an empty index");
            } else {
                tracing::info!(
                    index = %dir.display(),
                    chunks,
                    "text store: this index predates it, so no texts are stored until it is \
                     reingested"
                );
            }
        }
        if active && !store_texts {
            tracing::info!(
                index = %dir.display(),
                "text store: recipe declares store_texts = false; records kept, texts not stored"
            );
        }
        Ok(Self {
            texts_dir: Corpus::texts_in(&dir),
            layer: DocumentsLayerWriter::open(&dir)?,
            extractor: extractor.into(),
            store_texts,
            active,
            pending: Vec::new(),
            last_file: None,
            texts_written: 0,
        })
    }

    /// Whether this writer stores anything at all.
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Store one document's text and buffer its record. Returns the name the
    /// document's chunks are stamped with, or `None` when the index has no
    /// text store. With `store_texts = false` the name is still returned and
    /// the record kept, so the document answers `text not stored`.
    pub fn store_document(&mut self, doc: DocumentInput<'_>) -> Result<Option<Sha256Hash>> {
        self.store_document_located(doc, None)
    }

    /// [`store_document`](Self::store_document), with the places the text's
    /// spans are located by (JSON, kept beside the text as `<sha256>.locators`
    /// and read back by [`CorpusIndex::text`]). Keyed by the text's name, so
    /// two documents of identical words share one: the first written stands,
    /// and a second that differs is logged, never swapped in.
    pub fn store_document_located(
        &mut self,
        doc: DocumentInput<'_>,
        locators: Option<&str>,
    ) -> Result<Option<Sha256Hash>> {
        if !self.active {
            return Ok(None);
        }
        let text_sha256 = Sha256Hash::of_str(doc.text);
        let (source_sha256, extractor) = match doc.source {
            DocSource::File(path) => (Some(self.hash_file(path)?), self.extractor.clone()),
            DocSource::Hashed { sha256, extractor } => (Some(*sha256), extractor.clone()),
            DocSource::Record => (None, self.extractor.clone()),
        };
        let metadata = doc.metadata.map(std::borrow::Cow::into_owned);
        if self.store_texts {
            self.layer.append([DocumentRow {
                doc_id: doc.source_id.to_string(),
                text_sha256,
                title: doc.title.map(str::to_string),
                url: doc.url.map(str::to_string),
                text: doc.text.to_string(),
                extractor: extractor.clone(),
                source_sha256,
                custody: custody_of_metadata(metadata.as_deref()),
                metadata: metadata.clone(),
                locators: locators.map(str::to_string),
                ordinal: doc.ordinal,
            }]);
            self.texts_written += 1;
        }
        self.pending.push(DocumentRecord {
            text_sha256,
            extractor,
            source_id: doc.source_id.to_string(),
            source_sha256,
            ordinal: doc.ordinal,
            metadata: metadata.clone(),
            text_stored: self.store_texts,
        });
        Ok(Some(text_sha256))
    }

    /// Write the buffered records. Called before the chunks that name them are
    /// inserted, so a chunk never names a text whose record was lost.
    pub async fn flush(&mut self, index: &CorpusIndex) -> Result<usize> {
        // The layer first: a record may name a text, never the other way.
        let layer_rows = self.layer.flush()?;
        if self.pending.is_empty() {
            return Ok(layer_rows);
        }
        let rows = std::mem::take(&mut self.pending);
        let table = documents_table(index, true)
            .await?
            .ok_or_else(|| Error::Database("documents table not created".into()))?;
        table
            .add(vec![rows_to_batch(&rows)?])
            .execute()
            .await
            .map_err(|e| Error::Database(format!("documents insert: {e}")))?;
        tracing::debug!(
            index = %index.path().display(),
            rows = rows.len(),
            layer_rows,
            texts_written = self.texts_written,
            "text store: records flushed"
        );
        Ok(rows.len())
    }

    /// Replace every record of `source_id` with the buffered ones — the delta
    /// and reindex paths, where a source is re-read whole. A text no remaining
    /// record names is removed from the store (the closure half: an edited file
    /// does not leave its old text behind).
    pub async fn replace_source(&mut self, index: &CorpusIndex, source_id: &str) -> Result<()> {
        self.replace_sources(index, &[source_id.to_string()]).await
    }

    /// [`replace_source`](Self::replace_source) for many sources at once: one
    /// read and one delete of their records per [`REPLACE_BATCH`] names, one
    /// pass over the layer, one flush. The delta and reindex paths batch
    /// through this; one source at a time committed a table version per
    /// document, and each commit's cleanup read every earlier version's
    /// manifest (2026-11-28: a 3,000-document update ran past 6 h).
    pub async fn replace_sources(
        &mut self,
        index: &CorpusIndex,
        source_ids: &[String],
    ) -> Result<()> {
        if !self.active || source_ids.is_empty() {
            return Ok(());
        }
        let mut old = Vec::new();
        if let Some(table) = documents_table(index, false).await? {
            for group in source_ids.chunks(REPLACE_BATCH) {
                let list = group
                    .iter()
                    .map(|id| format!("'{}'", id.replace('\'', "''")))
                    .collect::<Vec<_>>()
                    .join(", ");
                let filter = format!("source_id IN ({list})");
                old.extend(read_rows(&table, Some(&filter)).await?);
                table
                    .delete(&filter)
                    .await
                    .map_err(|e| Error::Database(format!("documents delete: {e}")))?;
            }
        }
        let ids: HashSet<String> = source_ids.iter().cloned().collect();
        let kept: HashSet<Sha256Hash> = self
            .pending
            .iter()
            .filter(|r| ids.contains(&r.source_id))
            .map(|r| r.text_sha256)
            .collect();
        // The layer's rows for these sources go before the new ones land; a
        // delta states no title/url/custody, so keep the old ones where the
        // new row has none (never defaulted, never silently dropped).
        let removed = self.layer.remove_documents_of(&ids)?;
        self.layer.backfill_from(&removed);
        self.flush(index).await?;
        let superseded: BTreeSet<Sha256Hash> = old
            .iter()
            .map(|r| r.text_sha256)
            .filter(|n| !kept.contains(n))
            .collect();
        if superseded.is_empty() {
            return Ok(());
        }
        let Some(table) = documents_table(index, false).await? else {
            return Ok(());
        };
        for name in superseded {
            let still = read_rows(&table, Some(&format!("text_sha256 = '{}'", name.to_hex())))
                .await?
                .len();
            if still > 0 {
                tracing::debug!(%name, still, "text store: superseded text still named");
                continue;
            }
            // A text a kept revision names stays: a citation to the old
            // revision must still open (promise 2; the delta path keeps the
            // departing rows before it replaces them).
            let kept = super::documents::revision_rows(index.path(), &HashSet::from([name]))?;
            if !kept.is_empty() {
                tracing::debug!(%name, "text store: superseded text kept for a revision");
                continue;
            }
            let path = self.texts_dir.join(name.to_hex());
            if let Err(e) = std::fs::remove_file(locators_path(&path)) {
                if e.kind() != std::io::ErrorKind::NotFound {
                    return Err(e.into());
                }
            }
            match std::fs::remove_file(&path) {
                Ok(()) => tracing::debug!(%name, "text store: superseded text removed"),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    tracing::debug!(%name, "text store: superseded text was never stored")
                }
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    }

    fn hash_file(&mut self, path: &Path) -> Result<Sha256Hash> {
        if let Some((p, h)) = &self.last_file {
            if p == path {
                return Ok(*h);
            }
        }
        let h = Sha256Hash::of_reader(std::fs::File::open(path)?)?;
        self.last_file = Some((path.to_path_buf(), h));
        Ok(h)
    }
}

impl CorpusIndex {
    /// Whether this index carries a text store covering every document.
    pub fn text_store(&self) -> bool {
        read_meta(&self.path())
            .map(|m| m.text_store)
            .unwrap_or(false)
    }

    /// Record whether this index carries a text store. Set by the first
    /// writer on an empty index and by merges, which keep it only when every
    /// input had one.
    pub fn set_text_store(&self, on: bool) -> Result<()> {
        let dir = self.path();
        let mut meta = read_meta(&dir)?;
        meta.text_store = on;
        write_meta(&dir, &meta)
    }

    /// Read one stored text by its name, with every document whose text it is.
    /// The bytes are rehashed on read: a file that does not match its name is
    /// an error, never evidence.
    pub async fn text(&self, name: &Sha256Hash) -> Result<TextLookup<StoredText>> {
        self.texts(&[*name])
            .await?
            .remove(name)
            .ok_or_else(|| Error::Database(format!("bulk text read omitted requested name {name}")))
    }

    /// Read a set of canonical texts with the same records, hash checks and
    /// per-name absences as [`Self::text`]. Queries and layer reads are batched:
    /// the llama.cpp graph's 72k documents previously scanned/decompressed the
    /// record table once per document during init and again during resolve.
    pub async fn texts(
        &self,
        names: &[Sha256Hash],
    ) -> Result<HashMap<Sha256Hash, TextLookup<StoredText>>> {
        let names: BTreeSet<_> = names.iter().copied().collect();
        if names.is_empty() {
            return Ok(HashMap::new());
        }
        let wanted: Vec<_> = names.iter().copied().collect();
        let mut by_name = match self.documents_for(&wanted).await? {
            Ok(records) => records,
            Err(absence) => return Ok(names.into_iter().map(|n| (n, Err(absence))).collect()),
        };
        let stored: Vec<_> = names
            .iter()
            .filter(|n| {
                by_name
                    .get(n)
                    .is_some_and(|ds| ds.iter().any(|d| d.text_stored))
            })
            .copied()
            .collect();
        let mut layer = if stored.is_empty() {
            HashMap::new()
        } else {
            documents::read_texts(self.path(), &stored)?
        };
        // A prior revision's text is in the revisions' own layer.
        let unread: Vec<Sha256Hash> = stored
            .iter()
            .filter(|n| !layer.contains_key(n))
            .copied()
            .collect();
        if !unread.is_empty() {
            layer.extend(documents::read_texts(
                documents::revisions_dir(self.path()),
                &unread,
            )?);
        }
        let mut out = HashMap::new();
        for name in names {
            let mut documents = by_name.remove(&name).unwrap_or_default();
            if documents.is_empty() {
                out.insert(name, Err(TextAbsence::NotHeld));
                continue;
            }
            if !documents.iter().any(|d| d.text_stored) {
                out.insert(name, Err(TextAbsence::TextNotStored));
                continue;
            }
            // The layer first; legacy text files remain readable beside a
            // missing or partial layer, exactly as the single-name read did.
            let (text, locators) = match layer.remove(&name) {
                Some(found) => (found.text, found.locators),
                None => {
                    let path = Corpus::texts_in(self.path()).join(name.to_hex());
                    let bytes = std::fs::read(&path).map_err(|e| {
                        tracing::error!(path = %path.display(), error = %e, "text store: recorded text unreadable");
                        Error::Database(format!(
                            "text {name} is recorded as stored but neither the documents layer nor {} holds it: {e}",
                            path.display()
                        ))
                    })?;
                    let text = String::from_utf8(bytes)
                        .map_err(|e| Error::Database(format!("text {name} is not UTF-8: {e}")))?;
                    let locators = match std::fs::read_to_string(locators_path(&path)) {
                        Ok(json) => Some(json),
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                        Err(e) => return Err(e.into()),
                    };
                    (text, locators)
                }
            };
            if Sha256Hash::of_str(&text) != name {
                tracing::error!(corpus = %self.corpus_id(), %name, "text read: the text does not match its name");
                return Err(Error::Database(format!(
                    "text {name} does not hash to its name"
                )));
            }
            documents.sort_by(|a, b| (&a.source_id, a.ordinal).cmp(&(&b.source_id, b.ordinal)));
            out.insert(
                name,
                Ok(StoredText {
                    text,
                    documents,
                    locators,
                }),
            );
        }
        Ok(out)
    }

    /// The records of every named text this corpus holds, for a page of hits.
    /// A name the corpus does not hold is absent from the map.
    pub async fn documents_for(
        &self,
        names: &[Sha256Hash],
    ) -> Result<TextLookup<HashMap<Sha256Hash, Vec<DocumentRecord>>>> {
        self.documents_for_with_history(names, false).await
    }

    /// One exact record, even if its text digest is also held by the current table.
    pub async fn exact_document_for(
        &self,
        name: &Sha256Hash,
        source_id: &str,
        ordinal: u32,
        record_sha256: &str,
    ) -> Result<TextLookup<Option<DocumentRecord>>> {
        Ok(self
            .documents_for_with_history(&[*name], true)
            .await?
            .map(|mut found| {
                found
                    .remove(name)
                    .unwrap_or_default()
                    .into_iter()
                    .find(|r| {
                        r.source_id == source_id
                            && r.ordinal == ordinal
                            && super::history::record_sha256(r.metadata.as_deref()) == record_sha256
                    })
            }))
    }

    async fn documents_for_with_history(
        &self,
        names: &[Sha256Hash],
        include_matching_history: bool,
    ) -> Result<TextLookup<HashMap<Sha256Hash, Vec<DocumentRecord>>>> {
        if !self.text_store() {
            return Ok(Err(TextAbsence::TextsNotStored));
        }
        let mut out: HashMap<Sha256Hash, Vec<DocumentRecord>> = HashMap::new();
        let wanted_set: BTreeSet<Sha256Hash> = names.iter().copied().collect();
        let wanted: Vec<Sha256Hash> = wanted_set.iter().copied().collect();
        if let Some(table) = documents_table(self, false).await? {
            // Each filtered page scans the Lance table. A bulk caller such as
            // enrichment init or resolve can name most of the table; scan it
            // once instead of repeating the scan for every 500 names.
            if wanted.len() >= 10_000 {
                for row in read_rows_selected(&table, None, Some(&wanted_set)).await? {
                    out.entry(row.text_sha256).or_default().push(row);
                }
            } else {
                for page in wanted.chunks(500) {
                    let list: Vec<String> =
                        page.iter().map(|n| format!("'{}'", n.to_hex())).collect();
                    let filter = format!("text_sha256 IN ({})", list.join(","));
                    for row in read_rows(&table, Some(&filter)).await? {
                        out.entry(row.text_sha256).or_default().push(row);
                    }
                }
            }
        }
        // A name the current table does not hold may be a prior revision a
        // refresh replaced ([`documents::revisions_dir`]): it is read by its
        // name, and no current read reaches it.
        let archived_names: HashSet<Sha256Hash> = wanted
            .iter()
            .filter(|n| include_matching_history || !out.contains_key(n))
            .copied()
            .collect();
        for row in documents::revision_rows(self.path(), &archived_names)? {
            out.entry(row.text_sha256)
                .or_default()
                .push(DocumentRecord {
                    text_sha256: row.text_sha256,
                    extractor: row.extractor,
                    source_id: row.doc_id,
                    source_sha256: row.source_sha256,
                    ordinal: row.ordinal,
                    metadata: row.metadata,
                    text_stored: true,
                });
        }
        Ok(Ok(out))
    }

    /// Every record this corpus holds, identical rows collapsed, with the
    /// record table's Lance version (`None` before the first record). The
    /// library digest is computed from these by corpus-engine through
    /// `oicp_types::evidence::texts_digest_preimage`, the one derivation, and
    /// can be memoised on the version. One full scan of the record table.
    pub async fn documents(&self) -> Result<TextLookup<(Option<u64>, Vec<DocumentRecord>)>> {
        if !self.text_store() {
            return Ok(Err(TextAbsence::TextsNotStored));
        }
        let Some(table) = documents_table(self, false).await? else {
            return Ok(Ok((None, Vec::new())));
        };
        let version = table
            .version()
            .await
            .map_err(|e| Error::Database(format!("documents version: {e}")))?;
        Ok(Ok((Some(version), read_rows(&table, None).await?)))
    }

    /// The stored-text name each chunk was cut from. A chunk without one (a
    /// pre-v4 row, a producer with no document) is absent from the map.
    pub async fn chunk_text_sha256s(&self, chunk_ids: &[u64]) -> Result<HashMap<u64, Sha256Hash>> {
        let mut out = HashMap::new();
        for page in chunk_ids.chunks(500) {
            let list: Vec<String> = page.iter().map(u64::to_string).collect();
            let batches: Vec<RecordBatch> = self
                .table()
                .query()
                .only_if(format!("id IN ({})", list.join(",")))
                .select(Select::Columns(vec!["id".into(), "text_sha256".into()]))
                .execute()
                .await
                .map_err(|e| Error::Database(format!("chunk text names query: {e}")))?
                .try_collect()
                .await
                .map_err(|e| Error::Database(format!("chunk text names collect: {e}")))?;
            for batch in &batches {
                let ids = int64_col(batch, "id")?;
                let names = str_col(batch, "text_sha256")?;
                for i in 0..batch.num_rows() {
                    if names.is_null(i) {
                        continue;
                    }
                    out.insert(ids.value(i) as u64, parse_name(names.value(i))?);
                }
            }
        }
        Ok(out)
    }

    /// Write the Lance record table from rows a rebuild already holds (the
    /// documents layer), without writing a `texts/` file. The layer is the
    /// text; the record table is the index-side set the reads join.
    pub async fn write_document_records(&self, records: &[DocumentRecord]) -> Result<()> {
        if records.is_empty() {
            return Ok(());
        }
        let table = documents_table(self, true)
            .await?
            .ok_or_else(|| Error::Database("documents table not created".into()))?;
        table
            .add(vec![rows_to_batch(records)?])
            .execute()
            .await
            .map_err(|e| Error::Database(format!("documents rebuild insert: {e}")))?;
        self.set_text_store(true)
    }

    /// Union another index directory's texts and records into this one —
    /// idempotent, because the names are content hashes and the records a
    /// set. Text files are hard-linked where the filesystem allows (they are
    /// immutable), else copied. Whether the result still covers every
    /// document is the caller's flag to set ([`set_text_store`](Self::set_text_store)).
    pub async fn union_texts_from(&self, src_dir: &Path) -> Result<usize> {
        let src = CorpusIndex::open(src_dir).await?;
        let incoming = match documents_table(&src, false).await? {
            Some(t) => read_rows(&t, None).await?,
            None => Vec::new(),
        };
        let mut rows_added = 0usize;
        if !incoming.is_empty() {
            let existing = match documents_table(self, false).await? {
                Some(t) => read_rows(&t, None).await?,
                None => Vec::new(),
            };
            let mut seen: HashSet<_> = existing.iter().map(|r| r.key()).collect();
            let fresh: Vec<DocumentRecord> = incoming
                .iter()
                .filter(|r| seen.insert(r.key()))
                .cloned()
                .collect();
            rows_added = fresh.len();
            if !fresh.is_empty() {
                let table = documents_table(self, true)
                    .await?
                    .ok_or_else(|| Error::Database("documents table not created".into()))?;
                table
                    .add(vec![rows_to_batch(&fresh)?])
                    .execute()
                    .await
                    .map_err(|e| Error::Database(format!("documents union insert: {e}")))?;

                // The layer follows the records: one row per fresh stored
                // document, its text from the source's layer (read one shard
                // at a time) or, for a corpus built before it, its `texts/`
                // file.
                let mut fresh_by_text: HashMap<Sha256Hash, Vec<DocumentRecord>> = HashMap::new();
                for record in &fresh {
                    if record.text_stored {
                        fresh_by_text
                            .entry(record.text_sha256)
                            .or_default()
                            .push(record.clone());
                    }
                }
                let mut writer = DocumentsLayerWriter::open(self.path())?;
                let mut seen_texts: HashSet<Sha256Hash> = HashSet::new();
                let mut layer_count = 0usize;
                documents::for_each_row(src_dir, |row| {
                    let Some(records) = fresh_by_text.get(&row.text_sha256) else {
                        return Ok(());
                    };
                    if !seen_texts.insert(row.text_sha256) {
                        return Ok(());
                    }
                    for record in records {
                        writer.append([DocumentRow {
                            doc_id: record.source_id.clone(),
                            text_sha256: record.text_sha256,
                            title: row.title.clone(),
                            url: row.url.clone(),
                            text: row.text.clone(),
                            extractor: record.extractor.clone(),
                            source_sha256: record.source_sha256,
                            custody: row.custody.clone(),
                            metadata: record.metadata.clone(),
                            locators: row.locators.clone(),
                            ordinal: record.ordinal,
                        }]);
                        layer_count += 1;
                    }
                    if writer.pending_rows() >= 2_000 {
                        writer.flush()?;
                    }
                    Ok(())
                })?;
                for (name, records) in &fresh_by_text {
                    if seen_texts.contains(name) {
                        continue;
                    }
                    let path = Corpus::texts_in(src_dir).join(name.to_hex());
                    let text = std::fs::read_to_string(&path).map_err(|e| {
                        Error::Database(format!(
                            "text store union: {} is recorded as stored but neither \
                             the documents layer nor {} holds it: {e}",
                            name,
                            path.display()
                        ))
                    })?;
                    let locators = std::fs::read_to_string(locators_path(&path)).ok();
                    for record in records {
                        writer.append([DocumentRow {
                            doc_id: record.source_id.clone(),
                            text_sha256: record.text_sha256,
                            title: None,
                            url: None,
                            text: text.clone(),
                            extractor: record.extractor.clone(),
                            source_sha256: record.source_sha256,
                            custody: None,
                            metadata: record.metadata.clone(),
                            locators: locators.clone(),
                            ordinal: record.ordinal,
                        }]);
                        layer_count += 1;
                    }
                    if writer.pending_rows() >= 2_000 {
                        writer.flush()?;
                    }
                }
                writer.flush()?;
                tracing::debug!(
                    from = %src_dir.display(),
                    into = %self.path().display(),
                    layer_rows = layer_count,
                    "text store: layer union"
                );
            }
        }
        tracing::info!(
            from = %src_dir.display(),
            into = %self.path().display(),
            rows_added,
            "text store: union"
        );
        Ok(rows_added)
    }
}

/// A text file's locators sidecar: `<sha256>.locators`.
fn locators_path(text: &Path) -> PathBuf {
    let mut name = text.as_os_str().to_owned();
    name.push(".locators");
    PathBuf::from(name)
}

fn documents_schema() -> SchemaRef {
    // The same zstd + miniblock string encoding the chunks table carries
    // (docs/OPEN_LAYERS.md §8).
    let string = |name: &str, nullable: bool| {
        Field::new(name, DataType::Utf8, nullable).with_metadata(super::string_encoding())
    };
    Arc::new(Schema::new(vec![
        string("text_sha256", false),
        string("extractor", false),
        string("source_id", false),
        string("source_sha256", true),
        Field::new("ordinal", DataType::Int64, false),
        string("metadata", true),
        Field::new("text_stored", DataType::Boolean, false),
    ]))
}

/// The record table, opened fresh so a write by another handle is seen.
/// `None` when it does not exist and `create` is false.
impl CorpusIndex {
    /// Compact the record table and prune its superseded versions, as
    /// [`CorpusIndex::optimize`] does for the chunks. Until 2026-11-28 nothing
    /// maintained this table: a delta of 3,000 documents left 10,800 versions,
    /// and the storage's own cleanup, run every 20 commits, read every one of
    /// their manifests and removed none (its default keeps 14 days). Returns
    /// the versions removed; an index with no record table removes none.
    pub async fn maintain_records(&self, retention: &super::Retention) -> Result<u64> {
        use lancedb::table::{CompactionOptions, OptimizeAction};
        let Some(table) = documents_table(self, false).await? else {
            return Ok(0);
        };
        table
            .optimize(OptimizeAction::Compact {
                options: CompactionOptions::default(),
                remap_options: None,
            })
            .await
            .map_err(|e| Error::Database(format!("compact documents: {e}")))?;
        let versions = table
            .list_versions()
            .await
            .map_err(|e| Error::Database(format!("list documents versions: {e}")))?;
        let mut timestamps: Vec<chrono::DateTime<chrono::Utc>> =
            versions.iter().map(|v| v.timestamp).collect();
        timestamps.sort_unstable_by(|a, b| b.cmp(a));
        let days = retention.cutoff_days(&timestamps, chrono::Utc::now());
        let removal = table
            .optimize(OptimizeAction::Prune {
                older_than: Some(lancedb::table::Duration::days(days)),
                delete_unverified: Some(false),
                error_if_tagged_old_versions: Some(false),
            })
            .await
            .map_err(|e| Error::Database(format!("prune documents: {e}")))?;
        Ok(removal.prune.map(|p| p.old_versions).unwrap_or(0))
    }
}

async fn documents_table(index: &CorpusIndex, create: bool) -> Result<Option<lancedb::Table>> {
    let db = index.connection();
    let names = db
        .table_names()
        .execute()
        .await
        .map_err(|e| Error::Database(format!("table names: {e}")))?;
    if names.iter().any(|n| n == DOCUMENTS_TABLE) {
        let t = db
            .open_table(DOCUMENTS_TABLE)
            .execute()
            .await
            .map_err(|e| Error::Database(format!("open documents: {e}")))?;
        return Ok(Some(t));
    }
    if !create {
        return Ok(None);
    }
    let write_options = lancedb::table::WriteOptions {
        lance_write_params: Some(lance::dataset::WriteParams {
            data_storage_version: Some(lance_file::version::LanceFileVersion::V2_2),
            ..Default::default()
        }),
        ..Default::default()
    };
    let t = db
        .create_empty_table(DOCUMENTS_TABLE, documents_schema())
        .write_options(write_options)
        .execute()
        .await
        .map_err(|e| Error::Database(format!("create documents: {e}")))?;
    Ok(Some(t))
}

fn rows_to_batch(rows: &[DocumentRecord]) -> Result<RecordBatch> {
    let hex = |h: &Sha256Hash| h.to_hex();
    RecordBatch::try_new(
        documents_schema(),
        vec![
            Arc::new(StringArray::from_iter_values(
                rows.iter().map(|r| hex(&r.text_sha256)),
            )),
            Arc::new(StringArray::from_iter_values(
                rows.iter().map(|r| r.extractor.as_str()),
            )),
            Arc::new(StringArray::from_iter_values(
                rows.iter().map(|r| r.source_id.as_str()),
            )),
            Arc::new(StringArray::from(
                rows.iter()
                    .map(|r| r.source_sha256.as_ref().map(hex))
                    .collect::<Vec<_>>(),
            )),
            Arc::new(Int64Array::from_iter_values(
                rows.iter().map(|r| r.ordinal as i64),
            )),
            Arc::new(StringArray::from(
                rows.iter()
                    .map(|r| r.metadata.as_deref())
                    .collect::<Vec<_>>(),
            )),
            Arc::new(BooleanArray::from(
                rows.iter().map(|r| r.text_stored).collect::<Vec<_>>(),
            )),
        ],
    )
    .map_err(|e| Error::Serialization(format!("documents batch: {e}")))
}

/// Every record matching `filter`, identical rows collapsed.
async fn read_rows(table: &lancedb::Table, filter: Option<&str>) -> Result<Vec<DocumentRecord>> {
    read_rows_selected(table, filter, None).await
}

/// A single table scan for a large named read. Stream batches so the scan
/// does not retain both the entire Arrow result and its decoded records.
async fn read_rows_selected(
    table: &lancedb::Table,
    filter: Option<&str>,
    wanted: Option<&BTreeSet<Sha256Hash>>,
) -> Result<Vec<DocumentRecord>> {
    let mut q = table.query();
    if let Some(f) = filter {
        q = q.only_if(f.to_string());
    }
    let mut batches = q
        .execute()
        .await
        .map_err(|e| Error::Database(format!("documents query: {e}")))?;
    let mut out: Vec<DocumentRecord> = Vec::new();
    let mut seen = HashSet::new();
    while let Some(batch) = batches
        .try_next()
        .await
        .map_err(|e| Error::Database(format!("documents collect: {e}")))?
    {
        let text = str_col(&batch, "text_sha256")?;
        let extractor = str_col(&batch, "extractor")?;
        let source_id = str_col(&batch, "source_id")?;
        let source = str_col(&batch, "source_sha256")?;
        let ordinal = int64_col(&batch, "ordinal")?;
        let metadata = str_col(&batch, "metadata")?;
        let stored = batch
            .column_by_name("text_stored")
            .and_then(|c| c.as_any().downcast_ref::<BooleanArray>())
            .ok_or_else(|| Error::Database("documents: text_stored column".into()))?;
        for i in 0..batch.num_rows() {
            let text_sha256 = parse_name(text.value(i))?;
            if wanted.is_some_and(|names| !names.contains(&text_sha256)) {
                continue;
            }
            let row = DocumentRecord {
                text_sha256,
                extractor: extractor.value(i).to_string(),
                source_id: source_id.value(i).to_string(),
                source_sha256: if source.is_null(i) {
                    None
                } else {
                    Some(parse_name(source.value(i))?)
                },
                ordinal: ordinal.value(i) as u32,
                metadata: (!metadata.is_null(i)).then(|| metadata.value(i).to_string()),
                text_stored: stored.value(i),
            };
            let key = (
                row.text_sha256,
                row.source_id.clone(),
                row.ordinal,
                row.source_sha256,
                row.extractor.clone(),
            );
            if seen.insert(key) {
                out.push(row);
            }
        }
    }
    Ok(out)
}

fn parse_name(s: &str) -> Result<Sha256Hash> {
    Sha256Hash::from_hex(s)
        .ok_or_else(|| Error::Database(format!("text store: {s:?} is not a sha256 name")))
}

fn str_col<'a>(batch: &'a RecordBatch, name: &str) -> Result<&'a StringArray> {
    batch
        .column_by_name(name)
        .and_then(|c| c.as_any().downcast_ref::<StringArray>())
        .ok_or_else(|| Error::Database(format!("column {name} missing or not text")))
}

fn int64_col<'a>(batch: &'a RecordBatch, name: &str) -> Result<&'a Int64Array> {
    batch
        .column_by_name(name)
        .and_then(|c| c.as_any().downcast_ref::<Int64Array>())
        .ok_or_else(|| Error::Database(format!("column {name} missing or not int64")))
}

#[cfg(test)]
#[path = "tests/texts_tests.rs"]
mod tests;
