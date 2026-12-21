// SPDX-License-Identifier: AGPL-3.0-or-later
//! Installing a corpus from its open layers (docs/OPEN_LAYERS.md §9).
//!
//! The install fetches `cec-manifest.json` first, checks its sha256 and its
//! embed space against this machine's embedder, then downloads the layers.
//! The index is rebuilt from them with no model call for any chunk
//! ([`crate::rebuild::rebuild_from_layers`]). A mismatched space refuses
//! before any layer byte is fetched.

use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use kernel_types::Sha256Hash;
use oicp_types::embed_quirks::EmbedQuirks;

use crate::corpus::Corpus;
use crate::error::{Error, Result};
use crate::index::{read_ontology_layer, OntologyKey};
use crate::rebuild::{rebuild_from_layers, RebuildMeta, RebuildOptions};
use crate::recipe::{ChunkText, Recipe};

/// Where a published corpus's files come from. The Hub implementation is
/// [`HfLayerSource`]; a record that ships already read comes from
/// [`BundledLayerSource`]; tests use a local directory.
#[async_trait]
pub trait LayerSource: Send + Sync {
    async fn get(&self, path: &str) -> Result<Vec<u8>>;
}

/// The Hub's `datasets` resolve URLs, at a revision, with `HF_TOKEN`.
pub struct HfLayerSource {
    client: reqwest::Client,
    repo: String,
    revision: String,
    token: Option<String>,
}

impl HfLayerSource {
    pub fn new(
        repo: impl Into<String>,
        revision: impl Into<String>,
        token: Option<String>,
    ) -> Self {
        Self {
            client: reqwest::Client::new(),
            repo: repo.into(),
            revision: revision.into(),
            token,
        }
    }
}

#[async_trait]
impl LayerSource for HfLayerSource {
    async fn get(&self, path: &str) -> Result<Vec<u8>> {
        let url = format!(
            "https://huggingface.co/datasets/{}/resolve/{}/{}",
            self.repo, self.revision, path
        );
        let mut request = self.client.get(&url);
        if let Some(token) = &self.token {
            request = request.header(reqwest::header::AUTHORIZATION, format!("Bearer {token}"));
        }
        let response = request.send().await?;
        if !response.status().is_success() {
            return Err(Error::InvalidInput(format!(
                "install: fetching {url}: HTTP {}",
                response.status()
            )));
        }
        Ok(response.bytes().await?.to_vec())
    }
}

/// A local published repo, for a demo or a mirror. The paths are the
/// manifest's relative layer paths; the install's checks are the same as the
/// Hub source's.
pub struct LocalLayerSource {
    root: PathBuf,
}

impl LocalLayerSource {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }
}

#[async_trait]
impl LayerSource for LocalLayerSource {
    async fn get(&self, path: &str) -> Result<Vec<u8>> {
        Ok(std::fs::read(self.root.join(path))?)
    }
}

/// Published layers that ship inside the program, for a record that ships
/// already read ([`crate::recipe_source::ShippedRead`]): no download and no
/// folder. The install's checks are the same as the Hub source's, so bytes
/// that are not the ones the recipe's manifest hash pins are refused.
pub struct BundledLayerSource {
    files: Vec<(&'static str, &'static [u8])>,
}

impl BundledLayerSource {
    /// A source over `(path, bytes)`, as a shipped read lists its layers.
    pub fn of(files: Vec<(&'static str, &'static [u8])>) -> Self {
        Self { files }
    }
}

#[async_trait]
impl LayerSource for BundledLayerSource {
    async fn get(&self, path: &str) -> Result<Vec<u8>> {
        self.files
            .iter()
            .find(|(p, _)| *p == path)
            .map(|(_, bytes)| bytes.to_vec())
            .ok_or_else(|| {
                Error::InvalidInput(format!(
                    "install refused: the program ships no layer file {path:?} for this record"
                ))
            })
    }
}

/// What the install is told.
pub struct InstallOptions {
    pub recipe: Recipe,
    pub index_dir: PathBuf,
    pub source: Arc<dyn LayerSource>,
    /// This machine's embedder: the model stem, its dimensions, and the
    /// declared quirks when the family is known.
    pub local_model: String,
    pub local_dimensions: usize,
    pub local_quirks: Option<EmbedQuirks>,
}

/// What a successful install wrote.
#[derive(Debug, Clone)]
pub struct InstallReport {
    pub corpus_id: String,
    pub dest: PathBuf,
    pub chunks: u64,
    pub vectors: u64,
    pub text_bytes: u64,
    pub files: usize,
    pub ontologies: usize,
    /// How the record's local documents are named here (`layer_paths`).
    pub document_paths: crate::layer_paths::DocumentPaths,
    /// The reader's account of each document the layers carried
    /// (`read_account`), as (documents, documents a reader judged); `None`
    /// when they carried none.
    pub read_account: Option<(usize, usize)>,
}

/// Fetch, verify and install `options.recipe`'s published layers.
pub async fn install_from_layers(options: InstallOptions) -> Result<InstallReport> {
    let prebuilt = options.recipe.prebuilt.as_ref().ok_or_else(|| {
        Error::InvalidInput(format!(
            "install refused: {} has no [prebuilt] block",
            options.recipe.corpus.id
        ))
    })?;
    let corpus_id = options.recipe.corpus.id.clone();
    let dest = options.index_dir.join(&corpus_id);
    if dest.exists() {
        return Err(Error::AlreadyInstalled(format!(
            "corpus '{corpus_id}' is already at {}",
            dest.display()
        )));
    }

    // The manifest first: its sha256 is the recipe's integrity pin, and its
    // embed space is checked before any layer byte moves.
    let manifest_bytes = options.source.get("cec-manifest.json").await?;
    if !prebuilt.manifest_sha256.is_empty() {
        let got = Sha256Hash::of(&manifest_bytes).to_hex();
        if got != prebuilt.manifest_sha256 {
            return Err(Error::InvalidInput(format!(
                "install refused: cec-manifest.json hashes to {got}, the recipe pins {}",
                prebuilt.manifest_sha256
            )));
        }
    }
    let manifest: serde_json::Value = serde_json::from_slice(&manifest_bytes)
        .map_err(|e| Error::Serialization(format!("install: cec-manifest.json: {e}")))?;
    if manifest.get("layout").and_then(|v| v.as_u64()) != Some(1) {
        return Err(Error::InvalidInput(format!(
            "install refused: the manifest's layout is not 1"
        )));
    }
    if manifest.get("corpus_id").and_then(|v| v.as_str()) != Some(corpus_id.as_str()) {
        return Err(Error::InvalidInput(format!(
            "install refused: the manifest is for {:?}, not {corpus_id}",
            manifest.get("corpus_id").and_then(|v| v.as_str())
        )));
    }
    let manifest_chunk_text = manifest
        .get("chunk_text")
        .and_then(|v| v.as_str())
        .unwrap_or("inline");
    let recipe_chunk_text = match prebuilt.chunk_text {
        ChunkText::Inline => "inline",
        ChunkText::Spans => "spans",
    };
    if manifest_chunk_text != recipe_chunk_text {
        return Err(Error::InvalidInput(format!(
            "install refused: the manifest carries chunk_text = {manifest_chunk_text}, the recipe says {recipe_chunk_text}"
        )));
    }
    let element = check_embed_space(
        &manifest,
        &options.local_model,
        options.local_dimensions,
        options.local_quirks.as_ref(),
    )?;

    let files = manifest
        .get("files")
        .and_then(|v| v.as_array())
        .ok_or_else(|| {
            Error::InvalidInput("install refused: the manifest lists no files".into())
        })?;
    let text_bytes_manifest = manifest
        .get("text_bytes")
        .and_then(|v| v.as_u64())
        .ok_or_else(|| {
            Error::InvalidInput("install refused: the manifest has no text_bytes".into())
        })?;

    let staging = options
        .index_dir
        .join(format!(".{corpus_id}.install-{}", std::process::id()));
    if staging.exists() {
        std::fs::remove_dir_all(&staging)?;
    }
    std::fs::create_dir_all(&staging)?;
    let mut downloaded = 0usize;
    for file in files {
        let path = file.get("path").and_then(|v| v.as_str()).ok_or_else(|| {
            Error::InvalidInput("install refused: a manifest file has no path".into())
        })?;
        let rel = safe_path(path)?;
        let bytes = options.source.get(path).await?;
        let expected_sha = file.get("sha256").and_then(|v| v.as_str()).unwrap_or("");
        let expected_bytes = file.get("bytes").and_then(|v| v.as_u64()).unwrap_or(0);
        if bytes.len() as u64 != expected_bytes {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(Error::InvalidInput(format!(
                "install refused: {path} is {} bytes, the manifest says {expected_bytes}",
                bytes.len()
            )));
        }
        let got = Sha256Hash::of(&bytes).to_hex();
        if !expected_sha.is_empty() && got != expected_sha {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(Error::InvalidInput(format!(
                "install refused: {path} hashes to {got}, the manifest says {expected_sha}"
            )));
        }
        let target = staging.join(rel);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&target, &bytes)?;
        downloaded += 1;
    }

    if let Some(ontologies) = manifest.get("ontologies").and_then(|v| v.as_array()) {
        for entry in ontologies {
            let name = entry.get("name").and_then(|v| v.as_str()).ok_or_else(|| {
                Error::InvalidInput("install refused: an ontology has no name".into())
            })?;
            let key: OntologyKey =
                serde_json::from_value(entry.get("key").cloned().ok_or_else(|| {
                    Error::InvalidInput(format!("install refused: ontology/{name} has no key"))
                })?)
                .map_err(|e| Error::Serialization(format!("install: ontology/{name} key: {e}")))?;
            let layer = read_ontology_layer(&staging, name)?.ok_or_else(|| {
                Error::InvalidInput(format!(
                    "install refused: the manifest names ontology/{name}, but the repo has no family"
                ))
            })?;
            if layer.key != key {
                return Err(Error::InvalidInput(format!(
                    "install refused: the manifest's ontology/{name} key differs from the family's footer"
                )));
            }
        }
    }
    // Every byte is verified against the manifest by now. The documents'
    // names are settled before the index is built from them, so the index,
    // the records store and the layers it keeps all name them one way.
    let document_paths = match crate::layer_paths::settle(&manifest, &staging, &options.recipe) {
        Ok(paths) => paths,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(e);
        }
    };
    let meta = RebuildMeta {
        corpus_id: corpus_id.clone(),
        corpus_name: options.recipe.corpus.name.clone(),
        embedding_model: options.local_model.clone(),
        embedding_dimensions: options.local_dimensions,
        mesh_sharing: options.recipe.corpus.mesh_sharing,
        query_sharing: options.recipe.corpus.query_sharing,
        license: options.recipe.corpus.license.clone(),
        element,
        build_vector: options.recipe.index.vector,
        build_fts: options.recipe.index.fts,
    };
    let report = rebuild_from_layers(RebuildOptions {
        source_root: staging.clone(),
        dest: dest.clone(),
        meta: Some(meta),
    })
    .await;
    let report = match report {
        Ok(report) => report,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&staging);
            let _ = std::fs::remove_dir_all(&dest);
            return Err(e);
        }
    };
    let _ = std::fs::remove_dir_all(&staging);
    if report.text_bytes != text_bytes_manifest {
        return Err(Error::InvalidInput(format!(
            "install refused: the rebuilt corpus has {} text bytes, the manifest says {text_bytes_manifest}",
            report.text_bytes
        )));
    }
    if let Some(recipe_sha) = manifest.get("recipe_sha256").and_then(|v| v.as_str()) {
        Corpus::named(&options.index_dir, &corpus_id)
            .ok_or_else(|| Error::InvalidInput(format!("install: {corpus_id} is not a corpus id")))?
            .stamp_recipe_sha256(recipe_sha)?;
    }
    let ontologies = crate::index::ontology_names(&report.dest)?.len();
    let read_account = crate::read_account::ReadAccount::restored(&report.dest.join("atlas"))?
        .map(|a| (a.documents(), a.judged()));
    Ok(InstallReport {
        corpus_id,
        dest,
        chunks: report.chunks,
        vectors: report.vectors,
        text_bytes: report.text_bytes,
        files: downloaded,
        ontologies,
        document_paths,
        read_account,
    })
}

/// Check the manifest's embed space against this machine's; returns the
/// element the index must store.
fn check_embed_space(
    manifest: &serde_json::Value,
    local_model: &str,
    local_dimensions: usize,
    local_quirks: Option<&EmbedQuirks>,
) -> Result<crate::index::VectorElement> {
    let space = manifest.get("embed_space").ok_or_else(|| {
        Error::InvalidInput("install refused: the manifest has no embed_space".into())
    })?;
    let model = space.get("model").and_then(|v| v.as_str()).ok_or_else(|| {
        Error::InvalidInput("install refused: the embed_space has no model".into())
    })?;
    let dimensions = space
        .get("dimensions")
        .and_then(|v| v.as_u64())
        .ok_or_else(|| {
            Error::InvalidInput("install refused: the embed_space has no dimensions".into())
        })?;
    let element = match space.get("element").and_then(|v| v.as_str()) {
        Some("f16") => crate::index::VectorElement::F16,
        Some("f32") => crate::index::VectorElement::F32,
        other => {
            return Err(Error::InvalidInput(format!(
                "install refused: the embed_space's element is {other:?}, expected f16 or f32"
            )))
        }
    };
    if dimensions != local_dimensions as u64 {
        return Err(Error::InvalidInput(format!(
            "install refused: the corpus's embed space is {model}/{dimensions}d, this machine's is {local_model}/{local_dimensions}d"
        )));
    }
    if model != local_model {
        return Err(Error::InvalidInput(format!(
            "install refused: the corpus's embed space is {model}/{dimensions}d, this machine's is {local_model}/{local_dimensions}d"
        )));
    }
    let manifest_quirks: Option<EmbedQuirks> = match space.get("quirks") {
        Some(serde_json::Value::Null) | None => None,
        Some(value) => Some(
            serde_json::from_value(value.clone())
                .map_err(|e| Error::Serialization(format!("install: embed_space quirks: {e}")))?,
        ),
    };
    match (&manifest_quirks, local_quirks) {
        (Some(published), Some(local)) if published != local => {
            return Err(Error::InvalidInput(format!(
                "install refused: the corpus's embed quirks differ from this machine's for {model}: published {published:?}, local {local:?}"
            )))
        }
        (Some(published), None) => {
            return Err(Error::InvalidInput(format!(
                "install refused: the corpus declares embed quirks for {model}, but this machine's model has no declared space: {published:?}"
            )))
        }
        _ => {}
    }
    Ok(element)
}

fn safe_path(path: &str) -> Result<PathBuf> {
    let rel = Path::new(path);
    if rel.is_absolute()
        || rel.components().any(|c| {
            matches!(
                c,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err(Error::InvalidInput(format!(
            "install refused: the manifest path {path:?} is not a relative layer path"
        )));
    }
    Ok(rel.to_path_buf())
}
