// SPDX-License-Identifier: AGPL-3.0-or-later
//! Field-only source documents for a query's coverage cache. The full
//! resolver still owns text, anchors and claim stamping; this path exists
//! only when sourced types read metadata without `same_as` or `mentions`.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use corpus_engine::enrichment::atlas::{
    DocumentIdentity, DocumentMetadata, MetadataOnlyDocument, SectionDocuments,
};
use corpus_engine::enrichment::ontology::{OntologyPolicies, SourceDecl};
use corpus_engine::enrichment::pipeline::ChapterManifest;
use corpus_engine::{CorpusEngine, EmbedFn};
use serde_json::{Map, Value};

use super::config::EnrichConfig;
use super::{corpus_io, paths};

/// No text rule may see a field-only document. Table sources are unaffected.
pub(crate) fn eligible(policies: &OntologyPolicies) -> bool {
    let mut sourced = false;
    for ty in &policies.shape.types {
        if let Some(SourceDecl::Metadata(src)) = &ty.source {
            sourced = true;
            if !src.same_as.is_empty() || src.mentions.is_some() {
                return false;
            }
        }
    }
    sourced
}

/// A missing or empty chapter manifest uses the long-standing full loader's
/// empty-document behavior. A malformed manifest remains a named error.
pub(crate) fn has_manifest(cfg: &EnrichConfig) -> Result<bool, String> {
    let path = paths::chapters_manifest_path(&cfg.corpus_id);
    has_manifest_at(&path)
}

fn has_manifest_at(path: &Path) -> Result<bool, String> {
    Ok(ChapterManifest::load(path)
        .map_err(|e| format!("reading chapter manifest {}: {e}", path.display()))?
        .is_some_and(|manifest| !manifest.chapters.is_empty()))
}

struct FieldWinner {
    position: usize,
    field_order: usize,
    value: Value,
}

struct Document {
    first_position: usize,
    first_chunk: u64,
    source_doc_id: Option<String>,
    ordinal: Option<u32>,
    fields: HashMap<String, FieldWinner>,
}

/// Manifest positions are the order that `from_chunk_rows_identified` uses
/// when choosing a document's first chunk and each field's first value.
struct Sections {
    names: Vec<String>,
    slots: HashMap<u64, Vec<(usize, usize)>>,
    seen: HashSet<u64>,
    malformed_metadata: usize,
    documents: Vec<HashMap<String, Document>>,
}

impl Sections {
    fn new(manifest: &ChapterManifest) -> Self {
        let mut slots: HashMap<u64, Vec<(usize, usize)>> = HashMap::new();
        for (section, chapter) in manifest.chapters.iter().enumerate() {
            for (position, id) in chapter.chunk_ids.iter().copied().enumerate() {
                slots.entry(id).or_default().push((section, position));
            }
        }
        Self {
            names: manifest.chapters.iter().map(|c| c.id.clone()).collect(),
            slots,
            seen: HashSet::new(),
            malformed_metadata: 0,
            documents: std::iter::repeat_with(HashMap::new)
                .take(manifest.chapters.len())
                .collect(),
        }
    }

    fn wants(&self, id: u64) -> bool {
        self.slots.contains_key(&id)
    }

    fn accept(
        &mut self,
        id: u64,
        source: Option<&str>,
        raw: Option<&str>,
        identity: &DocumentIdentity,
    ) {
        let Some(places) = self.slots.get(&id) else {
            return;
        };
        self.seen.insert(id);
        let (key, ordinal) = match source {
            Some(source) => identity.key(source, id),
            None => (format!("chunk:{id}"), None),
        };
        // The full path treats non-object and unreadable metadata as no
        // fields, then fills from the stored document record where present.
        let fields = match raw.map(serde_json::from_str::<Value>) {
            Some(Ok(Value::Object(fields))) => fields,
            Some(_) => {
                self.malformed_metadata += 1;
                Map::new()
            }
            None => Map::new(),
        };
        for &(section, position) in places {
            let entry = self.documents[section]
                .entry(key.clone())
                .or_insert_with(|| Document {
                    first_position: position,
                    first_chunk: id,
                    source_doc_id: source.map(str::to_string),
                    ordinal,
                    fields: HashMap::new(),
                });
            if position < entry.first_position {
                entry.first_position = position;
                entry.first_chunk = id;
            }
            for (field_order, (name, value)) in fields.iter().enumerate() {
                let winner = entry
                    .fields
                    .entry(name.clone())
                    .or_insert_with(|| FieldWinner {
                        position,
                        field_order,
                        value: value.clone(),
                    });
                if (position, field_order) < (winner.position, winner.field_order) {
                    *winner = FieldWinner {
                        position,
                        field_order,
                        value: value.clone(),
                    };
                }
            }
        }
    }

    fn finish(self, stored: &DocumentMetadata) -> SectionDocuments {
        if self.malformed_metadata != 0 {
            tracing::warn!(
                chunks = self.malformed_metadata,
                "installed chunk metadata was not a JSON object; document fields are absent"
            );
        }
        let missing = self.slots.len().saturating_sub(self.seen.len());
        if missing != 0 {
            let mut examples: Vec<_> = self
                .slots
                .keys()
                .filter(|id| !self.seen.contains(id))
                .copied()
                .collect();
            examples.sort_unstable();
            examples.truncate(8);
            tracing::warn!(
                missing,
                ?examples,
                "chapter manifest names absent installed chunk IDs"
            );
        }
        let sections = self
            .names
            .into_iter()
            .zip(self.documents)
            .map(|(section, docs)| {
                let mut docs: Vec<_> = docs.into_iter().collect();
                docs.sort_by(|(a_key, a), (b_key, b)| {
                    a.first_position
                        .cmp(&b.first_position)
                        .then_with(|| a_key.cmp(b_key))
                });
                let docs = docs
                    .into_iter()
                    .map(|(key, d)| {
                        let mut fields = Map::new();
                        let mut ranked: Vec<_> = d.fields.into_iter().collect();
                        ranked.sort_by(|(a_name, a), (b_name, b)| {
                            (a.position, a.field_order)
                                .cmp(&(b.position, b.field_order))
                                .then_with(|| a_name.cmp(b_name))
                        });
                        for (name, winner) in ranked {
                            fields.insert(name, winner.value);
                        }
                        if let Some(record) = stored.get(&key) {
                            for (name, value) in record {
                                fields.entry(name.clone()).or_insert_with(|| value.clone());
                            }
                        }
                        MetadataOnlyDocument {
                            key,
                            source_doc_id: d.source_doc_id,
                            fields,
                            first_chunk: d.first_chunk,
                            ordinal: d.ordinal,
                        }
                    })
                    .collect();
                (section, docs)
            })
            .collect();
        SectionDocuments::from_metadata_only_sections(sections)
    }
}

/// Read only installed source fields. The first scan identifies the same
/// document subset the full `fetch_documents` path uses; a second scan
/// applies `DocumentIdentity` without retaining 1.8 million chunk bodies.
pub(crate) fn load(cfg: &EnrichConfig) -> Result<SectionDocuments, String> {
    let source = corpus_io::corpus_source_id(cfg)
        .ok_or_else(|| "metadata-only scope needs an installed corpus source".to_string())?;
    let manifest_path = paths::chapters_manifest_path(&cfg.corpus_id);
    let manifest = ChapterManifest::load(&manifest_path)
        .map_err(|e| format!("reading chapter manifest {}: {e}", manifest_path.display()))?
        .ok_or_else(|| format!("no chapter manifest at {}", manifest_path.display()))?;
    if manifest.chapters.is_empty() {
        return Err(format!(
            "chapter manifest {} lists no section",
            manifest_path.display()
        ));
    }
    let noop_embed: EmbedFn = Arc::new(|_| Box::pin(async { Ok(Vec::<f32>::new()) }));
    let engine = CorpusEngine::new(paths::recipes_dir(), paths::indexes_dir(), noop_embed);
    std::thread::scope(|scope| {
        scope
            .spawn(move || -> Result<SectionDocuments, String> {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|e| format!("metadata-only scope runtime: {e}"))?;
                rt.block_on(async {
                    let index = engine
                        .open_index_for_corpus(&source)
                        .await
                        .map_err(|e| format!("opening source corpus `{source}`: {e}"))?;
                    let mut sections = Sections::new(&manifest);
                    let mut wanted_sources = HashSet::new();
                    index
                        .for_each_chunk_source_row(false, |id, source, _| {
                            if sections.wants(id) {
                                if let Some(source) = source {
                                    wanted_sources.insert(source.to_string());
                                }
                            }
                        })
                        .await
                        .map_err(|e| format!("reading source chunk identities: {e}"))?;
                    let records = match index
                        .documents()
                        .await
                        .map_err(|e| format!("reading source documents: {e}"))?
                    {
                        Ok((_, records)) => records
                            .into_iter()
                            .filter(|r| wanted_sources.contains(&r.source_id))
                            .collect::<Vec<_>>(),
                        Err(absence) => {
                            tracing::warn!(
                                ?absence,
                                "metadata-only scope: no stored document records"
                            );
                            Vec::new()
                        }
                    };
                    let stored = corpus_io::metadata_from_records(&source, &records);
                    let several = corpus_io::sources_with_several(&records);
                    let ordinals = corpus_index::index::chunk_ordinals_for(index.path(), &several)
                        .map_err(|e| format!("reading source chunk ordinals: {e}"))?;
                    let identity = DocumentIdentity { several, ordinals };
                    index
                        .for_each_chunk_source_row(true, |id, source, metadata| {
                            sections.accept(id, source, metadata, &identity);
                        })
                        .await
                        .map_err(|e| format!("reading source chunk fields: {e}"))?;
                    Ok(sections.finish(&stored))
                })
            })
            .join()
            .map_err(|_| "metadata-only scope worker panicked".to_string())?
    })
}

#[cfg(test)]
#[path = "searched_scope_tests.rs"]
mod tests;
