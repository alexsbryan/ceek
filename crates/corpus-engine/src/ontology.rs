// SPDX-License-Identifier: AGPL-3.0-or-later
//! The ontology layer family's corpus-side half (docs/ONTOLOGY_LAYERS.md):
//! export the atlas pass's records into `ontology/<name>/`, and restore the
//! records store (`atlas/atoms.json`, `atlas/edges.json`) from it.
//!
//! The family is keyed to the evidence: every record carries the `input_hash`
//! of the chunk the pass saw, and the family's `OntologyKey` carries the
//! chunks layer's content fingerprint. The install reuses the family when the
//! fingerprint and ontology version match; a changed chunk or a changed
//! pass/model/ontology version is named, never silently substituted.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use arrow_array::{Array, StringArray};
use futures::TryStreamExt;
use kernel_types::{ContentHash, Custody};
use lancedb::query::ExecutableQuery;

use corpus_index::index::{
    content_fingerprint as chunks_fingerprint, read_chunks_layer, read_documents_layer,
    read_ontology_layer, ChunkRow, CorpusIndex, DocumentRow, OntologyKey, OntologyLayer,
    OntologyLayerWriter, OntologyRow,
};
use understanding_vocab::atoms::{AtomEnvelope, AtomsFile};
use understanding_vocab::edges::{Edge, EdgesFile};

use crate::error::{Error, Result};

mod placement;

pub use placement::{canonical, fragments, Placement, PlacementIndex, Unplaced};

/// The atoms-file schema versions this reader knows; a family naming another
/// refuses rather than handing a reader an unknown payload shape (U-6).
const KNOWN_ONTOLOGY_VERSIONS: &[&str] = &["2.0", "2.1", "2.2", "2.3", "2.4", "2.5"];

/// The evidence a record cites: the chunk and its document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvidenceChunk {
    pub chunk_id: u64,
    pub doc_id: String,
    pub ordinal: u32,
    pub start_char: Option<u32>,
    pub end_char: Option<u32>,
    pub content_hash: Option<String>,
    pub custody: Option<String>,
}

/// Where the export reads the evidence and its fingerprint.
pub trait ChunkEvidence {
    fn chunk(&self, id: u64) -> Option<EvidenceChunk>;
    fn fingerprint(&self) -> Result<String>;
}

/// The evidence from a corpus's open layers (the normal path).
pub struct LayerEvidence {
    chunks: HashMap<u64, ChunkRow>,
    docs: HashMap<(String, u32), DocumentRow>,
    fingerprint: String,
}

impl LayerEvidence {
    pub fn new(index_dir: &Path) -> Result<Self> {
        let chunks = read_chunks_layer(index_dir)?;
        let docs = read_documents_layer(index_dir)?;
        let fingerprint = chunks_fingerprint(index_dir)?;
        Ok(Self {
            chunks: chunks.into_iter().map(|c| (c.chunk_id, c)).collect(),
            docs: docs
                .into_iter()
                .map(|d| ((d.doc_id.clone(), d.ordinal), d))
                .collect(),
            fingerprint,
        })
    }
}

impl ChunkEvidence for LayerEvidence {
    fn chunk(&self, id: u64) -> Option<EvidenceChunk> {
        let chunk = self.chunks.get(&id)?;
        let custody = self
            .docs
            .get(&(chunk.doc_id.clone(), chunk.ordinal))
            .and_then(|d| d.custody.clone());
        Some(EvidenceChunk {
            chunk_id: chunk.chunk_id,
            doc_id: chunk.doc_id.clone(),
            ordinal: chunk.ordinal,
            start_char: Some(chunk.start_char),
            end_char: Some(chunk.end_char),
            content_hash: chunk.content_hash.clone(),
            custody,
        })
    }

    fn fingerprint(&self) -> Result<String> {
        Ok(self.fingerprint.clone())
    }
}

/// The evidence from a built index (a corpus whose layers predate the open
/// layers, e.g. the SEP atlas on this machine).
pub struct IndexEvidence {
    chunks: HashMap<u64, EvidenceChunk>,
    fingerprint: String,
}

impl IndexEvidence {
    pub async fn new(index: &CorpusIndex) -> Result<Self> {
        let batches: Vec<arrow_array::RecordBatch> = index
            .table()
            .query()
            .execute()
            .await
            .map_err(|e| Error::Database(format!("ontology evidence: {e}")))?
            .try_collect()
            .await
            .map_err(|e| Error::Database(format!("ontology evidence: {e}")))?;
        let mut chunks = HashMap::new();
        for batch in &batches {
            let ids = batch
                .column_by_name("id")
                .and_then(|c| c.as_any().downcast_ref::<arrow_array::Int64Array>())
                .ok_or_else(|| Error::Database("ontology evidence: id".into()))?;
            let docs = batch
                .column_by_name("source_doc_id")
                .and_then(|c| c.as_any().downcast_ref::<StringArray>())
                .ok_or_else(|| Error::Database("ontology evidence: source_doc_id".into()))?;
            let hashes = batch
                .column_by_name("content_hash")
                .and_then(|c| c.as_any().downcast_ref::<StringArray>())
                .ok_or_else(|| Error::Database("ontology evidence: content_hash".into()))?;
            let metadata = batch
                .column_by_name("metadata")
                .and_then(|c| c.as_any().downcast_ref::<StringArray>())
                .ok_or_else(|| Error::Database("ontology evidence: metadata".into()))?;
            for i in 0..batch.num_rows() {
                let id = ids.value(i) as u64;
                let custody = (!metadata.is_null(i))
                    .then(|| serde_json::from_str::<serde_json::Value>(metadata.value(i)).ok())
                    .flatten()
                    .and_then(|v| {
                        v.get("custody")
                            .and_then(|c| c.as_str())
                            .map(str::to_string)
                    })
                    .and_then(|s| Custody::parse_wire(s.as_str()))
                    .map(|c| c.as_str().to_string());
                chunks.insert(
                    id,
                    EvidenceChunk {
                        chunk_id: id,
                        doc_id: if docs.is_null(i) {
                            String::new()
                        } else {
                            docs.value(i).to_string()
                        },
                        ordinal: 0,
                        start_char: None,
                        end_char: None,
                        content_hash: (!hashes.is_null(i)).then(|| hashes.value(i).to_string()),
                        custody,
                    },
                );
            }
        }
        let mut lines: Vec<String> = chunks
            .values()
            .map(|c| {
                format!(
                    "{}:{}",
                    c.chunk_id,
                    c.content_hash.as_deref().unwrap_or_default()
                )
            })
            .collect();
        lines.sort();
        Ok(Self {
            chunks,
            fingerprint: ContentHash::of_str(&lines.join("\n")).to_hex(),
        })
    }
}

impl ChunkEvidence for IndexEvidence {
    fn chunk(&self, id: u64) -> Option<EvidenceChunk> {
        self.chunks.get(&id).cloned()
    }

    fn fingerprint(&self) -> Result<String> {
        Ok(self.fingerprint.clone())
    }
}

/// The `atoms.json` schema version in `atlas_dir`.
pub fn atlas_schema_version(atlas_dir: &Path) -> Result<String> {
    let atoms = understanding_vocab::read::read_atlas_atoms(atlas_dir)
        .map_err(|e| Error::Io(std::io::Error::other(format!("read atoms.json: {e}"))))?;
    Ok(atoms.schema_version)
}

/// Export `atlas_dir`'s atoms and edges into `ontology/<name>/`. The key's
/// `input_fingerprint` is filled from the evidence; the rest is the caller's
/// pass declaration.
pub fn export_atlas(
    index_dir: &Path,
    atlas_dir: &Path,
    name: &str,
    mut key: OntologyKey,
    evidence: &dyn ChunkEvidence,
) -> Result<usize> {
    let atoms = understanding_vocab::read::read_atlas_atoms(atlas_dir)
        .map_err(|e| Error::Io(std::io::Error::other(format!("read atoms.json: {e}"))))?;
    let edges = understanding_vocab::read::read_atlas_edges(atlas_dir)
        .map_err(|e| Error::Io(std::io::Error::other(format!("read edges.json: {e}"))))?;
    key.input_fingerprint = evidence.fingerprint()?;
    let mut rows = Vec::with_capacity(atoms.len() + edges.edges.len());
    for atom in atoms.atoms() {
        rows.push(atom_row(atom, &key, evidence, None, None)?);
    }
    for edge in &edges.edges {
        rows.push(edge_row(edge, &key, evidence, None, None)?);
    }
    let count = rows.len();
    // An export writes the family whole: what was there is cleared only when
    // nothing of it is lost (`make_room_for_export`).
    corpus_index::index::history::make_room_for_export(index_dir, name)?;
    let mut writer = OntologyLayerWriter::open(index_dir, name, key)?;
    writer.append(rows);
    writer.flush()?;
    Ok(count)
}

/// What a field-atlas export did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AtlasExportReport {
    /// Records written (atoms and edges).
    pub records: usize,
    /// Records whose evidence placed in one chunk.
    pub placed: usize,
    /// Records whose evidence stayed unplaced, by reason.
    pub unplaced: std::collections::BTreeMap<Unplaced, usize>,
    /// Atlases left out, by directory name and schema version.
    pub excluded: Vec<(String, String)>,
}

impl AtlasExportReport {
    fn count(&mut self, placement: Placement) {
        match placement {
            Placement::Placed(_) => self.placed += 1,
            Placement::Unplaced(why) => *self.unplaced.entry(why).or_default() += 1,
        }
    }

    /// The unplaced total.
    pub fn unplaced_total(&self) -> usize {
        self.unplaced.values().sum()
    }

    /// One line naming every unplaced reason.
    pub fn unplaced_summary(&self) -> String {
        if self.unplaced.is_empty() {
            return "none unplaced".to_string();
        }
        self.unplaced
            .iter()
            .map(|(why, n)| format!("{} ×{n}", why.label()))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// Export several per-article atlases into one family over `index_dir`'s
/// chunks. The SEP field atlas is 1,770 sibling `atlas/` directories beside
/// the main corpus; each cites the main corpus's chunks. One family is what
/// the main corpus installs, records store and bench read.
///
/// Each atlas is anchored to its article by the sibling directory's slug
/// (`<corpus-id>-<slug>`), and its evidence is placed by
/// [`placement`](self::placement) rule v1. An atlas whose schema version is
/// not 2.0 is left out and named, never silently read with the wrong shape.
pub fn export_atlases(
    index_dir: &Path,
    atlas_dirs: &[PathBuf],
    name: &str,
    mut key: OntologyKey,
    evidence: &dyn ChunkEvidence,
) -> Result<AtlasExportReport> {
    key.input_fingerprint = evidence.fingerprint()?;
    let corpus_id = index_dir
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_string();
    let placement = PlacementIndex::new(index_dir)?;
    corpus_index::index::history::make_room_for_export(index_dir, name)?;
    let mut writer = OntologyLayerWriter::open(index_dir, name, key.clone())?;
    let mut report = AtlasExportReport::default();
    for atlas_dir in atlas_dirs {
        let atoms = understanding_vocab::read::read_atlas_atoms(atlas_dir)
            .map_err(|e| Error::Io(std::io::Error::other(format!("read atoms.json: {e}"))))?;
        if atoms.schema_version != "2.0" {
            report.excluded.push((
                atlas_name(atlas_dir).unwrap_or_default(),
                atoms.schema_version.clone(),
            ));
            continue;
        }
        let edges = understanding_vocab::read::read_atlas_edges(atlas_dir)
            .map_err(|e| Error::Io(std::io::Error::other(format!("read edges.json: {e}"))))?;
        let doc_id = placement.article_of(&corpus_id, atlas_dir);
        let mut rows = Vec::with_capacity(atoms.len() + edges.edges.len());
        for atom in atoms.atoms() {
            let placed = place_first(
                atom.evidence().first().copied(),
                doc_id,
                &placement,
                evidence,
            );
            report.count(placed);
            rows.push(atom_row(atom, &key, evidence, placed.chunk(), doc_id)?);
        }
        for edge in &edges.edges {
            let placed = place_first(edge.evidence.first(), doc_id, &placement, evidence);
            report.count(placed);
            rows.push(edge_row(edge, &key, evidence, placed.chunk(), doc_id)?);
        }
        report.records += rows.len();
        writer.append(rows);
    }
    writer.flush()?;
    Ok(report)
}

/// Place one record's first evidence ref: a ref that already names an
/// installed chunk is left alone; otherwise the quote places by rule v1.
fn place_first(
    first: Option<&understanding_vocab::atoms::ChunkRef>,
    doc_id: Option<&str>,
    placement: &PlacementIndex,
    evidence: &dyn ChunkEvidence,
) -> Placement {
    let Some(first) = first else {
        return Placement::Unplaced(Unplaced::NoEvidence);
    };
    if let Some(id) = first.index_chunk {
        if evidence.chunk(id).is_some() {
            return Placement::Placed(id);
        }
    }
    let Some(doc_id) = doc_id else {
        return Placement::Unplaced(Unplaced::NoArticle);
    };
    let Some(quote) = first.passage_preview.as_deref() else {
        return Placement::Unplaced(Unplaced::NoQuote);
    };
    placement.place(doc_id, quote)
}

/// The atlas directory's own name (`sep-abduction` for `…/sep-abduction/atlas`).
fn atlas_name(atlas_dir: &Path) -> Option<String> {
    atlas_dir
        .parent()?
        .file_name()?
        .to_str()
        .map(str::to_string)
}

fn evidence_of(
    refs: &[&understanding_vocab::atoms::ChunkRef],
    evidence: &dyn ChunkEvidence,
    fallback_id: &str,
    placed: Option<u64>,
) -> (Option<EvidenceChunk>, String, Option<String>) {
    let first = refs.first();
    let chunk = placed.and_then(|id| evidence.chunk(id)).or_else(|| {
        first
            .and_then(|r| r.index_chunk)
            .and_then(|id| evidence.chunk(id))
    });
    let input_hash = chunk
        .as_ref()
        .and_then(|c| c.content_hash.clone())
        .or_else(|| {
            first.map(|r| {
                ContentHash::of_str(&format!(
                    "{}:{}",
                    r.cited_id(),
                    r.passage_preview.as_deref().unwrap_or_default()
                ))
                .to_hex()
            })
        })
        .unwrap_or_else(|| ContentHash::of_str(fallback_id).to_hex());
    let quote = first.and_then(|r| r.passage_preview.clone());
    (chunk, input_hash, quote)
}

/// The record's document: its placed chunk's, else the article its atlas is
/// anchored to. An unplaced record of a field atlas still belongs to its
/// article; without this fallback 56% of `sep-atlas`'s atoms lost it
/// (2026-10-31). `chunk_id` stays null for such a record, and `ordinal` is 0
/// with no part behind it, so a reader joins on `ordinal` only when
/// `chunk_id` is set.
fn record_doc_id(chunk: Option<&EvidenceChunk>, article: Option<&str>) -> String {
    chunk
        .map(|c| c.doc_id.clone())
        .or_else(|| article.map(str::to_string))
        .unwrap_or_default()
}

fn atom_row(
    atom: &AtomEnvelope,
    key: &OntologyKey,
    evidence: &dyn ChunkEvidence,
    placed: Option<u64>,
    article: Option<&str>,
) -> Result<OntologyRow> {
    let refs = atom.evidence();
    let (chunk, input_hash, quote) = evidence_of(&refs, evidence, atom.id().as_str(), placed);
    let custody = chunk.as_ref().and_then(|c| c.custody.clone());
    let doc_id = record_doc_id(chunk.as_ref(), article);
    Ok(OntologyRow {
        record_id: atom.id().as_str().to_string(),
        record_type: "atom".into(),
        kind: atom.atom_type().label().to_string(),
        ontology_version: key.ontology_version.clone(),
        doc_id,
        ordinal: chunk.as_ref().map_or(0, |c| c.ordinal),
        chunk_id: chunk.as_ref().map(|c| c.chunk_id),
        start_char: chunk.as_ref().and_then(|c| c.start_char),
        end_char: chunk.as_ref().and_then(|c| c.end_char),
        quote,
        payload: serde_json::to_string(atom)
            .map_err(|e| Error::Serialization(format!("atom payload: {e}")))?,
        derived: true,
        provenance: Some(
            serde_json::json!({
                "pass": key.pass,
                "pass_version": key.pass_version,
                "model": key.model,
                "config_sha256": key.config_sha256,
            })
            .to_string(),
        ),
        custody,
        input_hash,
        pass: key.pass.clone(),
        pass_version: key.pass_version.clone(),
        model: key.model.clone(),
        config_sha256: key.config_sha256.clone(),
    })
}

fn edge_row(
    edge: &Edge,
    key: &OntologyKey,
    evidence: &dyn ChunkEvidence,
    placed: Option<u64>,
    article: Option<&str>,
) -> Result<OntologyRow> {
    let edge_refs: Vec<&understanding_vocab::atoms::ChunkRef> = edge.evidence.iter().collect();
    let (chunk, input_hash, quote) = evidence_of(&edge_refs, evidence, edge.id.as_str(), placed);
    let custody = chunk.as_ref().and_then(|c| c.custody.clone());
    let doc_id = record_doc_id(chunk.as_ref(), article);
    Ok(OntologyRow {
        record_id: edge.id.as_str().to_string(),
        record_type: "edge".into(),
        kind: edge.edge_type.label().to_string(),
        ontology_version: key.ontology_version.clone(),
        doc_id,
        ordinal: chunk.as_ref().map_or(0, |c| c.ordinal),
        chunk_id: chunk.as_ref().map(|c| c.chunk_id),
        start_char: chunk.as_ref().and_then(|c| c.start_char),
        end_char: chunk.as_ref().and_then(|c| c.end_char),
        quote,
        payload: serde_json::to_string(edge)
            .map_err(|e| Error::Serialization(format!("edge payload: {e}")))?,
        derived: true,
        provenance: Some(
            serde_json::to_string(&edge.provenance)
                .map_err(|e| Error::Serialization(format!("edge provenance: {e}")))?,
        ),
        custody,
        input_hash,
        pass: key.pass.clone(),
        pass_version: key.pass_version.clone(),
        model: key.model.clone(),
        config_sha256: key.config_sha256.clone(),
    })
}

/// Restore the records store (`atlas/atoms.json` and `atlas/edges.json`) from
/// the family. The family's key and ontology version are checked first.
pub fn restore_atlas(index_dir: &Path, name: &str, atlas_dir: &Path) -> Result<usize> {
    let layer = read_ontology_layer(index_dir, name)?.ok_or_else(|| {
        Error::InvalidInput(format!(
            "ontology restore: {} has no ontology/{name} family",
            index_dir.display()
        ))
    })?;
    if !KNOWN_ONTOLOGY_VERSIONS.contains(&layer.key.ontology_version.as_str()) {
        return Err(Error::InvalidInput(format!(
            "ontology restore: ontology version {} is not known (this reader knows {KNOWN_ONTOLOGY_VERSIONS:?})",
            layer.key.ontology_version
        )));
    }
    let mut atoms = Vec::new();
    let mut edges = Vec::new();
    for row in &layer.rows {
        match row.record_type.as_str() {
            "atom" => atoms.push(
                serde_json::from_str::<AtomEnvelope>(&row.payload)
                    .map_err(|e| Error::Serialization(format!("atom {}: {e}", row.record_id)))?,
            ),
            "edge" => edges.push(
                serde_json::from_str::<Edge>(&row.payload)
                    .map_err(|e| Error::Serialization(format!("edge {}: {e}", row.record_id)))?,
            ),
            other => {
                return Err(Error::InvalidInput(format!(
                    "ontology restore: record {} has unknown record_type {other:?}",
                    row.record_id
                )))
            }
        }
    }
    let atoms_file = AtomsFile::from_atoms(layer.key.ontology_version.clone(), atoms);
    let edges_file = EdgesFile::new(edges);
    std::fs::create_dir_all(atlas_dir)?;
    std::fs::write(
        atlas_dir.join("atoms.json"),
        serde_json::to_vec_pretty(&atoms_file)
            .map_err(|e| Error::Serialization(format!("atoms.json: {e}")))?,
    )?;
    std::fs::write(
        atlas_dir.join("edges.json"),
        serde_json::to_vec_pretty(&edges_file)
            .map_err(|e| Error::Serialization(format!("edges.json: {e}")))?,
    )?;
    Ok(layer.rows.len())
}

/// Check a family's key against the installed evidence and an optional
/// requested pass. A mismatch names the field and the rebuild; it never
/// silently uses a stale family.
pub fn check_key(
    layer: &OntologyLayer,
    evidence: &dyn ChunkEvidence,
    requested: Option<&OntologyKey>,
) -> Result<()> {
    if !KNOWN_ONTOLOGY_VERSIONS.contains(&layer.key.ontology_version.as_str()) {
        return Err(Error::InvalidInput(format!(
            "ontology: version {} is not known (this reader knows {KNOWN_ONTOLOGY_VERSIONS:?})",
            layer.key.ontology_version
        )));
    }
    let fingerprint = evidence.fingerprint()?;
    if layer.key.input_fingerprint != fingerprint {
        return Err(Error::InvalidInput(format!(
            "ontology: the family was built over chunks fingerprint {}, the installed evidence is {fingerprint}; rebuild the ontology",
            layer.key.input_fingerprint
        )));
    }
    if let Some(requested) = requested {
        for (field, held, wanted) in [
            ("pass", &layer.key.pass, &requested.pass),
            (
                "pass_version",
                &layer.key.pass_version,
                &requested.pass_version,
            ),
            ("model", &layer.key.model, &requested.model),
            (
                "config_sha256",
                &layer.key.config_sha256,
                &requested.config_sha256,
            ),
            (
                "ontology_version",
                &layer.key.ontology_version,
                &requested.ontology_version,
            ),
        ] {
            if held != wanted {
                return Err(Error::InvalidInput(format!(
                    "ontology: the family's {field} is {held}, the requested pass has {wanted}; rebuild the ontology"
                )));
            }
        }
    }
    Ok(())
}
