// SPDX-License-Identifier: AGPL-3.0-or-later
//! Publishing a corpus's open layers (docs/OPEN_LAYERS.md §9).
//!
//! Publishes the corpus's open layers — `documents`, `chunks` and
//! `embeddings`: it refuses a document whose custody the grant does not
//! release, and a recipe with no license; writes the layers, the card
//! (`README.md`), `recipe.toml` and `cec-manifest.json`; and reports the
//! published footprint. The snapshot, the upload and the delete offer are
//! unit 12's second half.
//!
//! The card and manifest are the public contract of §3. A reader that does
//! not know the manifest's layout refuses it; the card names the recipe, the
//! license, the embed space, `title_headed`'s format and the two external
//! readers (DuckDB and `datasets`).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs::{self, File};
use std::path::{Path, PathBuf};

use kernel_types::{Custody, Sha256Hash};
use oicp_types::embed_quirks::EmbedQuirks;
use parquet::file::reader::{FileReader, SerializedFileReader};
use serde_json::json;

use crate::corpus::{recipe_sha256, Corpus};
use crate::error::{Error, Result};
use crate::index::{
    chunks_shards, documents_shards, embeddings_shards, for_each_document_row, ontology_names,
    ontology_shards, read_ontology_layer, CorpusIndex, OntologyKey, VectorElement,
};
use crate::recipe::Recipe;

/// What the publish is told.
#[derive(Debug, Clone)]
pub struct PublishOptions {
    /// The corpus's canonical directory (`<indexes>/<id>`).
    pub corpus_root: PathBuf,
    /// The recipe the corpus was built from.
    pub recipe_path: PathBuf,
    /// Where the published repo is written. It must not exist.
    pub dest: PathBuf,
    /// The most restrictive custody the publish releases: `public-web`
    /// (the default), `peer` or `personal`. `unknown` releases nothing.
    pub grant: Custody,
    /// The Hub repo id, for the card's `datasets` line and the eventual
    /// upload. `None` for a local test repo.
    pub hf_repo: Option<String>,
    /// The enrichment directory to carry in the optional snapshot.
    pub enrichment_dir: Option<PathBuf>,
    /// Write the optional tar.zst snapshot beside the open layers.
    pub snapshot: bool,
}

impl PublishOptions {
    /// The conservative publish: public-web custody only.
    pub fn new(
        corpus_root: impl Into<PathBuf>,
        recipe_path: impl Into<PathBuf>,
        dest: impl Into<PathBuf>,
    ) -> Self {
        Self {
            corpus_root: corpus_root.into(),
            recipe_path: recipe_path.into(),
            dest: dest.into(),
            grant: Custody::PublicWeb,
            hf_repo: None,
            enrichment_dir: None,
            snapshot: false,
        }
    }
}

/// Two readers' disagreements beside the atlas (`ceek-enrich disagreements`),
/// published as `ontology/disagreements/<this>`.
pub const DISAGREEMENTS_FILE: &str = "disagreements.jsonl";

/// Where a package keeps the tables its relations are pinned to.
pub const TABLES_DIRNAME: &str = "tables";

/// The vocabulary the atlas was resolved under (`atlas/ontology.json`, its
/// declared types), published as `ontology/vocabulary/<this>` and restored to
/// `atlas/ontology.json` by a layer install: without it the records install
/// and no typed query can name a type. The name is the one an archive keeps
/// its vocabulary under (ceek-enrich `ARCHIVED_VOCABULARY`).
pub const VOCABULARY_FILE: &str = "atlas-ontology.json";

/// Where a package keeps [`VOCABULARY_FILE`]: beside the families, not one.
pub const VOCABULARY_DIR: &str = "ontology/vocabulary";

/// The tables the current atlas's relations are pinned to: table name ->
/// (the path it was read from, its sha256). Two pins naming one table with
/// different bytes are two tables under one name, and are refused.
fn pinned_tables(
    corpus_root: &Path,
) -> Result<std::collections::BTreeMap<String, (String, String)>> {
    let mut out = std::collections::BTreeMap::new();
    let atoms = corpus_root.join("atlas").join("atoms.json");
    if !atoms.is_file() {
        return Ok(out);
    }
    let v: serde_json::Value = serde_json::from_slice(&fs::read(&atoms)?)
        .map_err(|e| Error::InvalidInput(format!("{}: {e}", atoms.display())))?;
    for a in v["atoms"].as_array().into_iter().flatten() {
        if a["atom_type"] != "Relation" {
            continue;
        }
        let pin =
            &a["data"]["attributes"][crate::enrichment::atlas::resolution_rules::PIN_ATTRIBUTE];
        let (Some(table), Some(path), Some(sha)) = (
            pin["table"].as_str(),
            pin["path"].as_str(),
            pin["table_sha256"].as_str(),
        ) else {
            continue;
        };
        if table.contains("..") || table.starts_with('/') {
            return Err(Error::InvalidInput(format!(
                "publish refused: a relation is pinned to table {table:?}, which is not a name inside the package"
            )));
        }
        match out.get(table) {
            Some((_, held)) if held != sha => {
                return Err(Error::InvalidInput(format!(
                    "publish refused: relations are pinned to table {table} as both {held} and {sha}"
                )));
            }
            Some(_) => {}
            None => {
                out.insert(table.to_string(), (path.to_string(), sha.to_string()));
            }
        }
    }
    Ok(out)
}

/// One file the manifest lists.
#[derive(Debug, Clone)]
pub struct PublishedFile {
    pub layer: String,
    /// The family name when `layer` is `ontology`.
    pub ontology: Option<String>,
    pub path: String,
    pub sha256: String,
    pub bytes: u64,
    pub rows: u64,
}

/// The optional snapshot the publish wrote.
#[derive(Debug, Clone)]
pub struct PublishedSnapshot {
    pub file: String,
    pub sha256: String,
    pub bytes: u64,
}

/// What a successful publish wrote.
#[derive(Debug, Clone)]
pub struct PublishReport {
    /// How many cells and files had the source's root written as
    /// `source_root_name`; 0 when the record names no local path.
    pub source_root_cells: u64,
    /// The name the source's root was published as (`layer_paths`), when it
    /// was written anywhere.
    pub source_root_name: Option<String>,
    pub corpus_id: String,
    pub dest: PathBuf,
    pub files: Vec<PublishedFile>,
    pub text_bytes: u64,
    /// The corpus layers' bytes (documents, chunks, embeddings); the
    /// ontology families are reported separately in `ontology_bytes`.
    pub published_bytes: u64,
    /// The ontology families' bytes, outside the corpus footprint
    /// (docs/ONTOLOGY_LAYERS.md §7).
    pub ontology_bytes: u64,
    /// Published corpus bytes ÷ text bytes; `None` when the corpus recorded
    /// no text bytes and the layer holds none.
    pub published_footprint: Option<f64>,
    pub custody_grant: Custody,
    pub license: String,
    pub manifest_sha256: String,
    pub snapshot: Option<PublishedSnapshot>,
}

/// The `[prebuilt]` block a recipe pastes after a publish: the open layers'
/// manifest, the optional snapshot, and the chunk-text form.
pub fn prebuilt_block(report: &PublishReport, hf_repo: &str, revision: &str) -> String {
    let mut out = format!(
        "[prebuilt]\nhf_repo = \"{hf_repo}\"\nrevision = \"{revision}\"\n\
         manifest_sha256 = \"{}\"\nchunk_text = \"inline\"\n",
        report.manifest_sha256
    );
    if let Some(snapshot) = &report.snapshot {
        out.push_str(&format!(
            "hf_filename = \"{}\"\nsha256 = \"{}\"\n",
            snapshot.file, snapshot.sha256
        ));
    }
    out
}

/// Delete the local `chunks` and `embeddings` layers after a verified
/// publish. The documents layer always stays; the index stays; the local
/// copies are the ones the open layers replace.
pub fn delete_local_layers(corpus_root: &Path) -> Result<()> {
    for layer in ["chunks", "embeddings"] {
        let path = corpus_root.join(layer);
        if path.exists() {
            std::fs::remove_dir_all(&path)?;
            tracing::info!(path = %path.display(), "publish: local layer deleted");
        }
    }
    Ok(())
}

/// Publish `options.corpus_root`'s documents, chunks and embeddings layers to
/// `options.dest`.
///
/// Refusals happen before anything is written: a document the grant does not
/// release (null/unknown included), a recipe with no license, a missing
/// layer, a recipe that differs from the one the corpus was built from, and a
/// destination that already exists.
pub async fn publish_corpus(options: PublishOptions) -> Result<PublishReport> {
    if options.grant == Custody::Unknown {
        return Err(Error::InvalidInput(
            "publish refused: a grant of `unknown` releases nothing".into(),
        ));
    }
    let index = CorpusIndex::open(&options.corpus_root).await?;
    let recipe_text = std::fs::read_to_string(&options.recipe_path)?;
    let recipe = Recipe::from_file(&options.recipe_path)?;
    let license = recipe.corpus.license.trim().to_string();
    if license.is_empty() {
        return Err(Error::InvalidInput(format!(
            "publish refused: recipe {} names no license",
            options.recipe_path.display()
        )));
    }
    // `mesh_sharing` governs byte-level redistribution and `scope = "local"`
    // pins a corpus to this machine (`CorpusMeta`): a publish redistributes
    // the bytes, so either refuses it (recipe hardening, 2026-11-07).
    if !recipe.corpus.mesh_sharing || recipe.corpus.scope.as_deref() == Some("local") {
        return Err(Error::InvalidInput(format!(
            "publish refused: recipe {} sets {}, which forbids redistributing its corpus",
            options.recipe_path.display(),
            if recipe.corpus.mesh_sharing {
                "scope = \"local\""
            } else {
                "mesh_sharing = false"
            }
        )));
    }
    // A `local_file` source's folder, which the layers must not carry
    // (`layer_paths`): empty for any other source.
    let roots = crate::layer_paths::acquire_roots(&recipe, options.recipe_path.parent());
    let recipe_sha = recipe_sha256(&recipe_text);
    if let Some(stamp) = Corpus::recipe_sha256_in(&options.corpus_root) {
        if stamp != recipe_sha {
            return Err(Error::InvalidInput(format!(
                "publish refused: {} hashes to {recipe_sha}, but the corpus was built from {stamp}",
                options.recipe_path.display()
            )));
        }
    }

    let layers: Vec<(&'static str, Vec<PathBuf>)> = vec![
        ("documents", documents_shards(&options.corpus_root)?),
        ("chunks", chunks_shards(&options.corpus_root)?),
        ("embeddings", embeddings_shards(&options.corpus_root)?),
    ];
    for (layer, shards) in &layers {
        if shards.is_empty() {
            return Err(Error::InvalidInput(format!(
                "publish refused: {} has no {layer} layer; the full open-layer publish needs documents, chunks and embeddings",
                options.corpus_root.display()
            )));
        }
    }

    // The custody and text-bytes pass reads one row group at a time; the
    // corpus's text is never all in memory.
    let mut text_bytes = 0u64;
    let mut denied: BTreeMap<&'static str, (usize, String)> = BTreeMap::new();
    // The kept revisions are published too, so the grant covers them: a
    // departed document's rows may hold a class the current ones do not.
    let mut root_name = crate::layer_paths::RootName::default();
    for_each_document_row(crate::index::revisions_dir(&options.corpus_root), |row| {
        crate::layer_paths::check_document(&row.doc_id, &row.text, &roots)?;
        root_name.see_document(&row);
        let custody = row
            .custody
            .as_deref()
            .and_then(Custody::parse_wire)
            .unwrap_or(Custody::Unknown);
        if !custody.released_by(options.grant) {
            denied
                .entry(custody.as_str())
                .or_insert_with(|| (0, format!("{} (a kept revision)", row.doc_id)))
                .0 += 1;
        }
        Ok(())
    })?;
    for_each_document_row(&options.corpus_root, |row| {
        crate::layer_paths::check_document(&row.doc_id, &row.text, &roots)?;
        root_name.see_document(&row);
        text_bytes += row.text.len() as u64;
        let custody = row
            .custody
            .as_deref()
            .and_then(Custody::parse_wire)
            .unwrap_or(Custody::Unknown);
        if !custody.released_by(options.grant) {
            denied
                .entry(custody.as_str())
                .or_insert_with(|| (0, row.doc_id.clone()))
                .0 += 1;
        }
        Ok(())
    })?;
    if !denied.is_empty() {
        let classes: Vec<String> = denied
            .iter()
            .map(|(class, (count, first))| format!("{count} {class} (first: {first})"))
            .collect();
        return Err(Error::InvalidInput(format!(
            "publish refused: the grant floor is {}, but the documents layer holds {}",
            options.grant.as_str(),
            classes.join(", ")
        )));
    }
    if let Some(recorded) = index.text_bytes()? {
        if recorded != text_bytes {
            return Err(Error::InvalidInput(format!(
                "publish refused: _corpus_meta.text_bytes is {recorded}, but the documents layer holds {text_bytes}"
            )));
        }
    }

    if options.dest.exists() {
        return Err(Error::InvalidInput(format!(
            "publish refused: {} already exists; choose a new path",
            options.dest.display()
        )));
    }
    let parent = options.dest.parent().ok_or_else(|| {
        Error::InvalidInput(format!(
            "publish refused: {} has no parent directory",
            options.dest.display()
        ))
    })?;
    fs::create_dir_all(parent)?;
    let name = options
        .dest
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| {
            Error::InvalidInput(format!(
                "publish refused: {} does not name a directory",
                options.dest.display()
            ))
        })?;
    let staging = parent.join(format!(".{name}.publish-{}", std::process::id()));
    if staging.exists() {
        fs::remove_dir_all(&staging)?;
    }
    for (layer, _) in &layers {
        fs::create_dir_all(staging.join(layer))?;
    }
    let result = write_repo(
        &options,
        &index,
        &recipe,
        &recipe_text,
        &recipe_sha,
        &license,
        &layers,
        text_bytes,
        &staging,
        &roots,
        &root_name.choose()?,
    )
    .await;
    match result {
        Ok(report) => {
            fs::rename(&staging, &options.dest)?;
            Ok(PublishReport {
                dest: options.dest.clone(),
                ..report
            })
        }
        Err(e) => {
            let _ = fs::remove_dir_all(&staging);
            Err(e)
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn write_repo(
    options: &PublishOptions,
    index: &CorpusIndex,
    recipe: &Recipe,
    recipe_text: &str,
    recipe_sha: &str,
    license: &str,
    layers: &[(&'static str, Vec<PathBuf>)],
    text_bytes: u64,
    staging: &Path,
    roots: &[String],
    root_name: &str,
) -> Result<PublishReport> {
    // Each copied layer file has the source's root written as `root_name`
    // before it is hashed, and is listed if it changed. The tables are not
    // rewritten: the relations pin them by their bytes.
    let mut relocated_files: Vec<String> = Vec::new();
    let mut relocate = |dst: &Path| -> Result<u64> {
        if roots.is_empty() {
            return Ok(0);
        }
        let cells = crate::layer_paths::rewrite_file(
            dst,
            &crate::layer_paths::Rewrite {
                from: roots,
                to: root_name,
                bounded: true,
                refuse: Some(root_name),
            },
        )?;
        if cells > 0 {
            let rel = dst.strip_prefix(staging).unwrap_or(dst);
            relocated_files.push(rel.to_string_lossy().replace('\\', "/"));
        }
        Ok(cells)
    };
    let mut relocated = 0u64;
    let mut files = Vec::new();
    let mut published_bytes = 0u64;
    let mut ontology_bytes = 0u64;
    for (layer, shards) in layers {
        for shard in shards {
            let file_name = shard.file_name().and_then(|n| n.to_str()).ok_or_else(|| {
                Error::InvalidInput(format!(
                    "publish refused: {} has no UTF-8 name",
                    shard.display()
                ))
            })?;
            let rel = format!("{layer}/{file_name}");
            let dst = staging.join(&rel);
            fs::copy(shard, &dst)?;
            relocated += relocate(&dst)?;
            let bytes = fs::metadata(&dst)?.len();
            let sha256 = Sha256Hash::of_reader(File::open(&dst)?)?.to_hex();
            let rows = row_count(shard)?;
            published_bytes += bytes;
            files.push(PublishedFile {
                layer: layer.to_string(),
                ontology: None,
                path: rel,
                sha256,
                bytes,
                rows,
            });
        }
    }
    // The history the corpus keeps (`revisions/`: the departed documents'
    // rows and texts, the archived families, the snapshot order), byte for
    // byte, so a checker given the package reopens a citation to an earlier
    // revision as the publisher can (the operator's act of 2026-11-24,
    // EVIDENCE_BARS.md section 9, "archives inside a published package").
    let revisions = crate::index::revisions_dir(&options.corpus_root);
    for path in files_under(&revisions)? {
        let rel_in = path
            .strip_prefix(&options.corpus_root)
            .map_err(|e| Error::InvalidInput(format!("publish: {}: {e}", path.display())))?;
        let rel = rel_in
            .to_str()
            .ok_or_else(|| {
                Error::InvalidInput(format!(
                    "publish refused: {} has no UTF-8 name",
                    path.display()
                ))
            })?
            .replace('\\', "/");
        let dst = staging.join(&rel);
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(&path, &dst)?;
        relocated += relocate(&dst)?;
        let bytes = fs::metadata(&dst)?.len();
        let sha256 = Sha256Hash::of_reader(File::open(&dst)?)?.to_hex();
        let rows = if rel.ends_with(".parquet") {
            row_count(&path)?
        } else {
            0
        };
        published_bytes += bytes;
        files.push(PublishedFile {
            layer: crate::index::REVISIONS_DIRNAME.into(),
            ontology: None,
            path: rel,
            sha256,
            bytes,
            rows,
        });
    }
    let mut ontologies = Vec::new();
    for name in ontology_names(&options.corpus_root)? {
        let Some(layer) = read_ontology_layer(&options.corpus_root, &name)? else {
            continue;
        };
        let mut family_files = Vec::new();
        for shard in ontology_shards(&options.corpus_root, &name)? {
            let file_name = shard.file_name().and_then(|n| n.to_str()).ok_or_else(|| {
                Error::InvalidInput(format!(
                    "publish refused: {} has no UTF-8 name",
                    shard.display()
                ))
            })?;
            let rel = format!("ontology/{name}/{file_name}");
            let dst = staging.join(&rel);
            if let Some(parent) = dst.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::copy(&shard, &dst)?;
            relocated += relocate(&dst)?;
            let bytes = fs::metadata(&dst)?.len();
            let sha256 = Sha256Hash::of_reader(File::open(&dst)?)?.to_hex();
            let rows = row_count(&shard)?;
            ontology_bytes += bytes;
            files.push(PublishedFile {
                layer: "ontology".into(),
                ontology: Some(name.clone()),
                path: rel.clone(),
                sha256: sha256.clone(),
                bytes,
                rows,
            });
            family_files.push(json!({
                "path": rel,
                "layer": "ontology",
                "sha256": sha256,
                "bytes": bytes,
                "rows": rows,
            }));
        }
        ontologies.push(json!({
            "name": name,
            "layout": 1,
            "key": layer.key,
            "files": family_files,
        }));
    }
    // Two readers' disagreements, when `ceek-enrich disagreements` wrote them
    // beside the atlas (spec/ONTOLOGY.md 4.5, the operator's Addition of
    // 2026-11-26): published under `ontology/disagreements/`, beside the
    // families, not as one, so the records store is restored from the atlas
    // alone. Their head names the atoms they compared; written against other
    // atoms they no longer describe this graph, and are refused, not shipped.
    let disagreements = options.corpus_root.join("atlas").join(DISAGREEMENTS_FILE);
    if disagreements.is_file() {
        let text = fs::read_to_string(&disagreements)?;
        let compared = text
            .lines()
            .next()
            .and_then(|l| serde_json::from_str::<serde_json::Value>(l).ok())
            .and_then(|h| h["b"]["atoms_sha256"].as_str().map(str::to_string));
        let atoms = options.corpus_root.join("atlas").join("atoms.json");
        let now = if atoms.is_file() {
            Some(Sha256Hash::of_reader(File::open(&atoms)?)?.to_hex())
        } else {
            None
        };
        if compared.is_none() || compared != now {
            return Err(Error::InvalidInput(format!(
                "publish refused: {} compared atoms {} and the atlas now holds {}; run `ceek-enrich \
                 disagreements` again or remove it",
                disagreements.display(),
                compared.as_deref().unwrap_or("(no head)"),
                now.as_deref().unwrap_or("none")
            )));
        }
        let rel = format!("ontology/disagreements/{DISAGREEMENTS_FILE}");
        let dst = staging.join(&rel);
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(&disagreements, &dst)?;
        relocated += relocate(&dst)?;
        let bytes = fs::metadata(&dst)?.len();
        let sha256 = Sha256Hash::of_reader(File::open(&dst)?)?.to_hex();
        published_bytes += bytes;
        files.push(PublishedFile {
            layer: "disagreements".into(),
            ontology: None,
            path: rel,
            sha256,
            bytes,
            rows: text.lines().count().saturating_sub(1) as u64,
        });
    }
    // The vocabulary the atlas was resolved under, so an installed package
    // answers typed queries as the corpus it came from does (2026-12-17: a
    // layer install restored 160 records and refused every typed query with
    // "No declared ontology in this atlas"). Byte for byte, beside the
    // families, so the rebuild restores no family from it.
    let vocabulary = options.corpus_root.join("atlas").join("ontology.json");
    if vocabulary.is_file() {
        let rel = format!("{VOCABULARY_DIR}/{VOCABULARY_FILE}");
        let dst = staging.join(&rel);
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(&vocabulary, &dst)?;
        relocated += relocate(&dst)?;
        let bytes = fs::metadata(&dst)?.len();
        let sha256 = Sha256Hash::of_reader(File::open(&dst)?)?.to_hex();
        published_bytes += bytes;
        files.push(PublishedFile {
            layer: "vocabulary".into(),
            ontology: None,
            path: rel,
            sha256,
            bytes,
            rows: 0,
        });
    }
    // The atlas's seed table, when it is fresh: the publisher's vectors of
    // the atoms, so an install searches the graph by meaning without
    // embedding it again (`seeds_layer`).
    let seeds_dir = staging.join(crate::seeds_layer::SEEDS_DIR);
    if let Some(rows) =
        crate::seeds_layer::write_seeds(&options.corpus_root.join("atlas"), &seeds_dir).await?
    {
        for (name, rows) in [
            (crate::seeds_layer::SEEDS_FILE, rows),
            (
                crate::enrichment::atlas::seed_population::POPULATION_FILE,
                0,
            ),
        ] {
            let dst = seeds_dir.join(name);
            let bytes = fs::metadata(&dst)?.len();
            let sha256 = Sha256Hash::of_reader(File::open(&dst)?)?.to_hex();
            published_bytes += bytes;
            files.push(PublishedFile {
                layer: "seeds".into(),
                ontology: None,
                path: format!("{}/{name}", crate::seeds_layer::SEEDS_DIR),
                sha256,
                bytes,
                rows,
            });
        }
    }
    // The reader's verdict on each document, with none of its words
    // (`read_account`), from the build's Phase 1 cache when it is there: an
    // installed record then says which documents a reader judged, and
    // answers `searched, not found` where the record it came from does. A
    // record built with no reader, or one whose cache is gone, publishes
    // none, and an install of it says so. Neither does a read with no graph
    // made of it yet: the account is of the read the records came from.
    let has_graph = options
        .corpus_root
        .join("atlas")
        .join("atoms.json")
        .is_file();
    let account = match &options.enrichment_dir {
        Some(dir) if has_graph => crate::read_account::ReadAccount::of_cache(&dir.join("cache"))?,
        _ => None,
    };
    if let Some(account) = account {
        let rel = format!(
            "{}/{}",
            crate::read_account::ACCOUNT_DIR,
            crate::read_account::ACCOUNT_FILE
        );
        let dst = staging.join(&rel);
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&dst, account.to_json()?)?;
        relocated += relocate(&dst)?;
        let bytes = fs::metadata(&dst)?.len();
        let sha256 = Sha256Hash::of_reader(File::open(&dst)?)?.to_hex();
        published_bytes += bytes;
        files.push(PublishedFile {
            layer: crate::read_account::LAYER.into(),
            ontology: None,
            path: rel,
            sha256,
            bytes,
            rows: account.documents() as u64,
        });
    }
    // The tables the current relations are pinned to, so a checker given the
    // package reopens a cited table relation's row as it reopens a claim's
    // span (VERIFY_SPEC.md, "table relations"; the operator's act of
    // 2026-11-28). Written as `tables/<table>`, byte for byte. A table whose
    // file no longer hashes to its pins' digest is not the table the graph was
    // read from, and is refused, never shipped in its place.
    for (table, (path, sha)) in pinned_tables(&options.corpus_root)? {
        let got = Sha256Hash::of_reader(File::open(&path).map_err(|e| {
            Error::InvalidInput(format!(
                "publish refused: the relations are pinned to table {table} at {path}, which cannot be read: {e}"
            ))
        })?)?
        .to_hex();
        if got != sha {
            return Err(Error::InvalidInput(format!(
                "publish refused: the relations are pinned to table {table} as {sha}, and {path} now \
                 hashes to {got}; resolve again against the table as it is"
            )));
        }
        let rel = format!("{TABLES_DIRNAME}/{table}");
        let dst = staging.join(&rel);
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(&path, &dst)?;
        let bytes = fs::metadata(&dst)?.len();
        published_bytes += bytes;
        files.push(PublishedFile {
            layer: TABLES_DIRNAME.into(),
            ontology: None,
            path: rel,
            sha256: got,
            bytes,
            rows: crate::records::rows_of(&dst)
                .map(|r| r.len() as u64)
                .unwrap_or(0),
        });
    }
    let published_footprint = (text_bytes > 0).then(|| published_bytes as f64 / text_bytes as f64);
    let model = index.embedding_model().to_string();
    let dimensions = index.embedding_dim();
    let element = element_name(index.embedding_element());
    let quirks = EmbedQuirks::for_model_stem(&model).map(|(_, mut q)| {
        q.output_dimensions = dimensions;
        q
    });
    let embed_space = embed_space_json(&model, dimensions, element, quirks.as_ref());

    let snapshot = if options.snapshot {
        let file = format!("{}.tar.zst", index.corpus_id());
        let archive = staging.join(&file);
        let outcome = crate::snapshot::publish_snapshot(crate::snapshot::PublishOptions {
            index_dir: options.corpus_root.clone(),
            enrichment_dir: options.enrichment_dir.clone(),
            output_path: archive,
            snapshot_id: format!(
                "{}-layers-{}",
                index.corpus_id(),
                chrono::Utc::now().format("%Y%m%d")
            ),
            chunk_count: index.chunk_count().await?,
            residual_gap_pct: None,
            notes: None,
            source_recipe_sha256: Some(recipe_sha.to_string()),
            producer_version: format!("corpus-engine/{}", env!("CARGO_PKG_VERSION")),
            zstd_level: 19,
            sibling_index_dirs: Vec::new(),
            embed_quirks: quirks.clone(),
        })
        .await?;
        Some(PublishedSnapshot {
            file,
            sha256: outcome.archive_sha256,
            bytes: outcome.archive_size_bytes,
        })
    } else {
        None
    };

    fs::write(staging.join("recipe.toml"), recipe_text)?;
    let card = render_card(
        options,
        index,
        recipe,
        recipe_sha,
        license,
        &files,
        text_bytes,
        ontology_bytes,
        published_footprint,
        &model,
        dimensions,
        element,
        quirks.as_ref(),
        snapshot.as_ref(),
        &ontologies,
    );
    fs::write(staging.join("README.md"), card)?;
    // The records store the corpus serves now, by the digest a citation
    // token names (`cite:<corpus>:atlas:<atoms_sha256>:<claim>`, issued by
    // the record bundle). The family restores a records store with the same
    // records but not the same bytes, so a checker given only the package
    // tells an issued token from one never issued by this (`ceek-enrich
    // verify`; the operator's act of 2026-11-24, the answer checker).
    let atoms = options.corpus_root.join("atlas").join("atoms.json");
    let atlas = if atoms.is_file() {
        json!({ "atoms_sha256": Sha256Hash::of_reader(File::open(&atoms)?)?.to_hex() })
    } else {
        serde_json::Value::Null
    };
    let mut manifest = json!({
        "layout": 1,
        "corpus_id": index.corpus_id(),
        "recipe_sha256": recipe_sha,
        "text_bytes": text_bytes,
        "chunk_text": "inline",
        "embed_space": embed_space,
        "ontologies": ontologies,
        "atlas": atlas,
        "files": files.iter().map(|f| json!({
            "path": f.path,
            "layer": f.layer,
            "ontology": f.ontology,
            "sha256": f.sha256,
            "bytes": f.bytes,
            "rows": f.rows,
        })).collect::<Vec<_>>(),
    });
    // Said only when something was written that way, so a package with no
    // local document path has the manifest it always had.
    if relocated > 0 {
        manifest[crate::layer_paths::MANIFEST_KEY] =
            json!({ "root": root_name, "files": relocated_files });
    }
    let manifest_bytes = serde_json::to_vec_pretty(&manifest)
        .map_err(|e| Error::Serialization(format!("manifest: {e}")))?;
    fs::write(staging.join("cec-manifest.json"), &manifest_bytes)?;
    let manifest_sha256 = Sha256Hash::of(&manifest_bytes).to_hex();

    Ok(PublishReport {
        corpus_id: index.corpus_id().to_string(),
        dest: options.dest.clone(),
        files,
        text_bytes,
        published_bytes,
        ontology_bytes,
        published_footprint,
        custody_grant: options.grant,
        license: license.to_string(),
        manifest_sha256,
        snapshot,
        source_root_cells: relocated,
        source_root_name: (relocated > 0).then(|| root_name.to_string()),
    })
}

/// Every file under `dir`, in path order; none when `dir` does not exist.
/// Names starting with `.` (a partial copy) are skipped.
fn files_under(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    if !dir.is_dir() {
        return Ok(out);
    }
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for entry in fs::read_dir(&d)? {
            let entry = entry?;
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            if entry.file_type()?.is_dir() {
                stack.push(entry.path());
            } else {
                out.push(entry.path());
            }
        }
    }
    out.sort();
    Ok(out)
}

fn row_count(path: &Path) -> Result<u64> {
    let reader = SerializedFileReader::new(File::open(path)?)
        .map_err(|e| Error::Serialization(format!("documents layer {}: {e}", path.display())))?;
    Ok(reader.metadata().file_metadata().num_rows() as u64)
}

fn element_name(element: VectorElement) -> &'static str {
    match element {
        VectorElement::F16 => "f16",
        VectorElement::F32 => "f32",
    }
}

fn embed_space_json(
    model: &str,
    dimensions: usize,
    element: &str,
    quirks: Option<&EmbedQuirks>,
) -> serde_json::Value {
    json!({
        "model": model,
        "dimensions": dimensions,
        "element": element,
        "model_revision": serde_json::Value::Null,
        "quirks": quirks,
    })
}

/// The recipe's license as a Hub card id, or `other` with the recipe's own
/// spelling. The mapping is deliberately small: a license this build does not
/// know is not guessed, it is named.
/// `license` as the Hub's `license_name` pattern `^[a-z0-9-.]+$` admits it.
fn license_slug(license: &str) -> String {
    let mut out = String::new();
    for c in license.trim().to_lowercase().chars() {
        if c.is_ascii_alphanumeric() || c == '.' {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_matches('-').to_string();
    if out.is_empty() {
        "unnamed".into()
    } else {
        out
    }
}

fn hub_license(license: &str) -> (&'static str, Option<String>) {
    let id = match license.trim().to_ascii_lowercase().as_str() {
        "mit" => Some("mit"),
        "apache-2.0" | "apache 2.0" => Some("apache-2.0"),
        "cc-by-sa-4.0" | "cc by-sa 4.0" | "cc-by-sa 4.0" => Some("cc-by-sa-4.0"),
        "cc-by-4.0" | "cc by 4.0" => Some("cc-by-4.0"),
        "cc0-1.0" | "cc0" => Some("cc0-1.0"),
        // The Hub's allowed list has no `public-domain` id; `pddl` is its
        // public-domain dedication, and the upload rejects the old spelling.
        "public domain" | "public-domain" => Some("pddl"),
        _ => None,
    };
    match id {
        Some(id) => (id, None),
        // The Hub takes `license_name` only as a slug (lowercase letters,
        // digits, `-` and `.`): sep-all's "Copyright Stanford University
        // (educational/research use)" was refused at upload (2026-12-19). The
        // licence as the recipe words it stays in the card's text.
        None => ("other", Some(license_slug(license))),
    }
}

#[allow(clippy::too_many_arguments)]
fn render_card(
    options: &PublishOptions,
    index: &CorpusIndex,
    recipe: &Recipe,
    recipe_sha: &str,
    license: &str,
    files: &[PublishedFile],
    text_bytes: u64,
    ontology_bytes: u64,
    published_footprint: Option<f64>,
    model: &str,
    dimensions: usize,
    element: &str,
    quirks: Option<&EmbedQuirks>,
    snapshot: Option<&PublishedSnapshot>,
    ontologies: &[serde_json::Value],
) -> String {
    let (hub, license_name) = hub_license(license);
    let repo = options.hf_repo.as_deref().unwrap_or("<this repo>");
    let layer_rows = |layer: &str| {
        files
            .iter()
            .filter(|f| f.layer == layer)
            .map(|f| f.rows)
            .sum::<u64>()
    };
    let layer_bytes = |layer: &str| {
        files
            .iter()
            .filter(|f| f.layer == layer)
            .map(|f| f.bytes)
            .sum::<u64>()
    };
    let documents = layer_rows("documents");
    let chunks = layer_rows("chunks");
    let vectors = layer_rows("embeddings");
    let rows: u64 = files.iter().map(|f| f.rows).sum();
    let footprint = published_footprint
        .map(|f| format!("{f:.3}x"))
        .unwrap_or_else(|| "could not judge (no text bytes)".into());
    let mut out = String::new();
    let _ = writeln!(out, "---");
    let _ = writeln!(out, "license: {hub}");
    if let Some(name) = &license_name {
        let _ = writeln!(
            out,
            "license_name: {}",
            serde_json::to_string(name).unwrap_or_else(|_| "\"\"".into())
        );
    }
    let _ = writeln!(out, "configs:");
    let _ = writeln!(out, "- config_name: documents");
    let _ = writeln!(out, "  data_files: documents/*.parquet");
    let _ = writeln!(out, "  default: true");
    let _ = writeln!(out, "- config_name: chunks");
    let _ = writeln!(out, "  data_files: chunks/*.parquet");
    let _ = writeln!(out, "- config_name: embeddings");
    let _ = writeln!(out, "  data_files: embeddings/*.parquet");
    for ontology in ontologies {
        let name = ontology
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("ontology");
        let _ = writeln!(out, "- config_name: ontology-{name}");
        let _ = writeln!(out, "  data_files: ontology/{name}/*.parquet");
    }
    let _ = writeln!(out, "---");
    let _ = writeln!(out);
    let _ = writeln!(out, "# {}", recipe.corpus.name);
    let _ = writeln!(out);
    if !recipe.corpus.description.trim().is_empty() {
        let _ = writeln!(out, "{}", recipe.corpus.description.trim());
        let _ = writeln!(out);
    }
    let _ = writeln!(out, "## What this is");
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "A corpus published by corpus-engine as open Parquet: {} documents, \
         {chunks} chunks and {vectors} vectors in {} file(s), {rows} rows. The \
         search index is built from these layers and is not part of the \
         repository.",
        recipe.corpus.name,
        files.len()
    );
    let _ = writeln!(out);
    let _ = writeln!(out, "## Layers");
    let _ = writeln!(out);
    let _ = writeln!(out, "| layer | rows | bytes |");
    let _ = writeln!(out, "|---|---:|---:|");
    let _ = writeln!(
        out,
        "| documents | {documents} | {} |",
        layer_bytes("documents")
    );
    let _ = writeln!(out, "| chunks | {chunks} | {} |", layer_bytes("chunks"));
    let _ = writeln!(
        out,
        "| embeddings | {vectors} | {} |",
        layer_bytes("embeddings")
    );
    let ontology_rows: u64 = files
        .iter()
        .filter(|f| f.layer == "ontology")
        .map(|f| f.rows)
        .sum();
    if ontology_rows > 0 {
        let _ = writeln!(
            out,
            "| ontology | {ontology_rows} | {} |",
            layer_bytes("ontology")
        );
    }
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "Text bytes: {text_bytes}. Published corpus footprint: {footprint} (corpus \
         bytes ÷ text bytes)."
    );
    if ontology_bytes > 0 {
        let ontology_footprint = (text_bytes > 0)
            .then(|| ontology_bytes as f64 / text_bytes as f64)
            .map(|f| format!("{f:.3}x"))
            .unwrap_or_else(|| "could not judge (no text bytes)".into());
        let _ = writeln!(
            out,
            "Ontology layer: {ontology_bytes} bytes ({ontology_footprint} of the \
             text); reported separately, outside the corpus footprint."
        );
    }
    let _ = writeln!(out);
    let _ = writeln!(out, "## Sources and licence");
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "- Recipe: `{}` (`{}`), sha256 `{recipe_sha}`.",
        recipe.corpus.id, recipe.corpus.name
    );
    let _ = writeln!(out, "- Licence: {license} (card id `{hub}`).");
    let _ = writeln!(
        out,
        "- Source: `{}`.",
        serde_json::to_string(&recipe.acquire).unwrap_or_else(|_| "\"unknown\"".into())
    );
    let _ = writeln!(out, "- Custody grant: `{}`.", options.grant.as_str());
    let _ = writeln!(out);
    let _ = writeln!(out, "## Embed space");
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "- Model: `{model}`, {dimensions} dimensions, stored as `{element}`."
    );
    match quirks {
        Some(q) => {
            let pooling = serde_json::to_value(q.pooling)
                .ok()
                .and_then(|v| v.as_str().map(str::to_string))
                .unwrap_or_else(|| "unknown".into());
            let normalize = serde_json::to_value(q.normalize)
                .ok()
                .and_then(|v| v.as_str().map(str::to_string))
                .unwrap_or_else(|| "unknown".into());
            let _ = writeln!(out, "- Pooling: `{pooling}`; normalization: `{normalize}`.");
            let _ = writeln!(out, "- Similarity: cosine.");
            let _ = writeln!(out, "- Query prompt:");
            let _ = writeln!(out, "```text");
            let _ = writeln!(out, "{}", q.query_instruction);
            let _ = writeln!(out, "```");
            let _ = writeln!(
                out,
                "- Document prompt: {}",
                if q.document_instruction.is_empty() {
                    "none".into()
                } else {
                    format!("`{}`", q.document_instruction)
                }
            );
            let _ = writeln!(
                out,
                "- EOS: {}",
                q.eos_token
                    .as_deref()
                    .map_or("none".into(), |e| format!("`{e}`"))
            );
        }
        None => {
            let _ = writeln!(
                out,
                "The publisher did not declare this model's embed space: pooling, \
                 normalization, prompts and EOS are unknown. A reader must not \
                 assume them."
            );
        }
    }
    let _ = writeln!(out);
    let _ = writeln!(out, "## Chunk text");
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "A chunk's stored text is `title_headed(title, document_text[start_char..end_char])`:"
    );
    let _ = writeln!(out);
    let _ = writeln!(out, "```text");
    let _ = writeln!(
        out,
        "if title is present and the slice does not start with it:"
    );
    let _ = writeln!(out, "    title + \"\\n\\n\" + slice");
    let _ = writeln!(out, "else:");
    let _ = writeln!(out, "    slice");
    let _ = writeln!(out, "```");
    let _ = writeln!(out);
    let _ = writeln!(out, "## Chunks");
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "One row per chunk: `chunk_id`, `doc_id`, `ordinal`, `start_char`, \
         `end_char`, `text`, `content_hash`, `embed_hash`. Join `documents` by \
         `(doc_id, ordinal)`; the span is in Unicode code points."
    );
    let _ = writeln!(out);
    let _ = writeln!(out, "## Embeddings");
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "One row per distinct embedded text: `embed_hash` is BLAKE3 of the \
         exact text the embedder saw, and `embedding` is the fixed-size vector \
         in the embed space above."
    );
    let _ = writeln!(out);
    for ontology in ontologies {
        let name = ontology
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("ontology");
        let _ = writeln!(out, "## Ontology — {name}");
        let _ = writeln!(out);
        let _ = writeln!(
            out,
            "The pass's records, derived from the evidence and keyed to it:"
        );
        let _ = writeln!(out, "```json");
        let _ = writeln!(
            out,
            "{}",
            serde_json::to_string_pretty(
                &ontology
                    .get("key")
                    .cloned()
                    .unwrap_or(serde_json::Value::Null)
            )
            .unwrap_or_default()
        );
        let _ = writeln!(out, "```");
        let _ = writeln!(
            out,
            "Each row cites `doc_id`/`ordinal`/`chunk_id`/`quote` and carries its \
             `input_hash`; the records store is rebuilt from this family."
        );
        let _ = writeln!(out);
    }
    let _ = writeln!(out, "## Read it");
    let _ = writeln!(out);
    let _ = writeln!(out, "From the repository root, DuckDB:");
    let _ = writeln!(out);
    let _ = writeln!(out, "```sql");
    let _ = writeln!(
        out,
        "SELECT doc_id, title, url, text FROM read_parquet('documents/*.parquet') LIMIT 5;"
    );
    let _ = writeln!(
        out,
        "SELECT chunk_id, doc_id, ordinal, start_char, end_char, text FROM read_parquet('chunks/*.parquet') LIMIT 5;"
    );
    let _ = writeln!(
        out,
        "SELECT embed_hash, embedding::FLOAT[{dimensions}] FROM read_parquet('embeddings/*.parquet') LIMIT 5;"
    );
    for ontology in ontologies {
        let name = ontology
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("ontology");
        let _ = writeln!(
            out,
            "SELECT record_id, record_type, kind, chunk_id, quote FROM read_parquet('ontology/{name}/*.parquet') LIMIT 5;"
        );
    }
    let _ = writeln!(out, "```");
    let _ = writeln!(out);
    let _ = writeln!(out, "`datasets`:");
    let _ = writeln!(out);
    let _ = writeln!(out, "```python");
    let _ = writeln!(out, "from datasets import load_dataset");
    let _ = writeln!(
        out,
        "documents = load_dataset(\"{repo}\", \"documents\", split=\"train\")"
    );
    let _ = writeln!(
        out,
        "chunks    = load_dataset(\"{repo}\", \"chunks\", split=\"train\")"
    );
    let _ = writeln!(
        out,
        "vectors   = load_dataset(\"{repo}\", \"embeddings\", split=\"train\")"
    );
    for ontology in ontologies {
        let name = ontology
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("ontology");
        let _ = writeln!(
            out,
            "records_{name} = load_dataset(\"{repo}\", \"ontology-{name}\", split=\"train\")"
        );
    }
    let _ = writeln!(out, "```");
    let _ = writeln!(out);
    if let Some(snapshot) = snapshot {
        let _ = writeln!(out, "## Optional snapshot");
        let _ = writeln!(out);
        let _ = writeln!(
            out,
            "`{}` ({} bytes, sha256 `{}`) is the tar.zst index shortcut; the \
             open layers above are the primary and are rebuilt without it.",
            snapshot.file, snapshot.bytes, snapshot.sha256
        );
        let _ = writeln!(out);
    }
    let _ = writeln!(out, "## Install with CEC");
    let _ = writeln!(out);
    let _ = writeln!(out, "```sh");
    let _ = writeln!(out, "ceek-enrich install recipe.toml --embed-model {model}");
    let _ = writeln!(out, "```");
    let _ = writeln!(out);
    out
}

#[cfg(test)]
mod tests {
    use super::hub_license;

    #[test]
    fn a_public_domain_recipe_maps_to_the_hub_license_id() {
        assert_eq!(hub_license("Public Domain"), ("pddl", None));
        assert_eq!(hub_license("public-domain"), ("pddl", None));
        assert_eq!(
            hub_license("Copyright Stanford University (educational/research use)"),
            (
                "other",
                Some("copyright-stanford-university-educational-research-use".into())
            )
        );
        assert_eq!(
            hub_license("LicenseRef-private-research").1.as_deref(),
            Some("licenseref-private-research")
        );
    }
}
