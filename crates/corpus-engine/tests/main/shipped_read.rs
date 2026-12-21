// SPDX-License-Identifier: AGPL-3.0-or-later
//! The record that ships already read (`wessex-hoard-read`): its open layers
//! are in the program (`recipe_source::ShippedRead`), so an install rebuilds
//! it with no download and no model, under the same checks as a download.

use std::sync::Arc;

use corpus_engine::install::{install_from_layers, BundledLayerSource, InstallOptions};
use corpus_engine::recipe_source::{default_source, ShippedRead};
use corpus_engine::Recipe;
use kernel_types::Sha256Hash;
use oicp_types::embed_quirks::EmbedQuirks;

const ID: &str = "wessex-hoard-read";

fn shipped() -> (&'static ShippedRead, Recipe, serde_json::Value) {
    let read = default_source().shipped_read(ID).expect("the read ships");
    let recipe = Recipe::from_toml(default_source().recipe_toml(ID).expect("catalogued"))
        .expect("the recipe parses");
    let manifest = serde_json::from_slice(layer(read, "cec-manifest.json")).expect("manifest");
    (read, recipe, manifest)
}

fn layer(read: &'static ShippedRead, path: &str) -> &'static [u8] {
    read.layers
        .iter()
        .find(|(p, _)| *p == path)
        .unwrap_or_else(|| panic!("{path} is not shipped"))
        .1
}

/// The install the program runs for it, over `layers`.
async fn install(
    layers: Vec<(&'static str, &'static [u8])>,
    index_dir: &std::path::Path,
) -> corpus_engine::Result<corpus_engine::install::InstallReport> {
    let (read, recipe, manifest) = shipped();
    install_from_layers(InstallOptions {
        recipe,
        index_dir: index_dir.to_path_buf(),
        source: Arc::new(BundledLayerSource::of(layers)),
        local_model: read.embedder.to_string(),
        local_dimensions: manifest["embed_space"]["dimensions"].as_u64().unwrap() as usize,
        local_quirks: EmbedQuirks::for_model_stem(read.embedder).map(|(_, q)| q),
    })
    .await
}

/// What the program says of the read is what its layers and recipe say: the
/// recipe pins this manifest, the manifest is this record's and names the
/// embedding model the table names, every file it lists is shipped, and the
/// recipe carries the repository's own licence and may be redistributed.
#[test]
fn the_shipped_read_is_the_one_its_recipe_pins() {
    let (read, recipe, manifest) = shipped();
    let prebuilt = recipe.prebuilt.as_ref().expect("[prebuilt]");
    assert_eq!(
        prebuilt.manifest_sha256,
        Sha256Hash::of(layer(read, "cec-manifest.json")).to_hex(),
        "the recipe's manifest_sha256 is not the shipped manifest's"
    );
    assert_eq!(manifest["corpus_id"].as_str(), Some(ID));
    assert_eq!(
        manifest["embed_space"]["model"].as_str(),
        Some(read.embedder)
    );
    for file in manifest["files"].as_array().expect("files") {
        let path = file["path"].as_str().expect("path");
        assert_eq!(
            Some(Sha256Hash::of(layer(read, path)).to_hex().as_str()),
            file["sha256"].as_str(),
            "{path}"
        );
    }
    assert_eq!(
        read.layers.len(),
        manifest["files"].as_array().unwrap().len() + 1,
        "a shipped file the manifest does not list"
    );
    assert_eq!(recipe.corpus.license, env!("CARGO_PKG_LICENSE"));
    assert!(recipe.corpus.mesh_sharing);
    let typed: serde_json::Value = serde_json::from_str(read.typed_query).expect("typed query");
    assert!(typed["target_type"].is_string(), "{typed}");
    assert!(
        default_source().shipped_read("wessex-hoard-doc").is_none(),
        "the unread sample ships no layers: the user's reader reads it"
    );
}

#[tokio::test]
async fn the_shipped_read_installs_from_the_program() {
    let dir = tempfile::tempdir().unwrap();
    let (read, ..) = shipped();
    let report = install(read.layers.to_vec(), dir.path())
        .await
        .expect("installs");
    assert_eq!((report.chunks, report.vectors), (20, 20));
    assert_eq!(report.ontologies, 1);
    let atlas = report.dest.join("atlas");
    assert!(atlas.join("atoms.json").is_file(), "the graph is restored");
    assert!(
        atlas.join("atoms_ann.lance").is_dir(),
        "the seed table travels in the layers, so none is embedded here"
    );
}

/// Shipped bytes that are not the pinned ones are refused, and the file is
/// named: the manifest against the recipe's hash, a layer against the
/// manifest's. Nothing is left installed.
#[tokio::test]
async fn shipped_bytes_that_do_not_match_are_refused_by_name() {
    let (read, ..) = shipped();

    let mut manifest = layer(read, "cec-manifest.json").to_vec();
    let at = manifest.len() - 2;
    manifest.insert(at, b' ');
    let manifest: &'static [u8] = manifest.leak();
    let mut layers = read.layers.to_vec();
    layers.retain(|(p, _)| *p != "cec-manifest.json");
    layers.push(("cec-manifest.json", manifest));
    let dir = tempfile::tempdir().unwrap();
    let error = install(layers, dir.path()).await.expect_err("refused");
    let message = error.to_string();
    assert!(
        message.contains("cec-manifest.json hashes to") && message.contains("the recipe pins"),
        "{message}"
    );
    assert!(!dir.path().join(ID).exists());

    let name = "documents/part-00000.parquet";
    let mut documents = layer(read, name).to_vec();
    let last = documents.len() - 1;
    documents[last] ^= 1;
    let documents: &'static [u8] = documents.leak();
    let layers = read
        .layers
        .iter()
        .map(|(p, b)| {
            if *p == name {
                (*p, documents)
            } else {
                (*p, *b)
            }
        })
        .collect();
    let dir = tempfile::tempdir().unwrap();
    let error = install(layers, dir.path()).await.expect_err("refused");
    let message = error.to_string();
    assert!(
        message.contains("documents/part-00000.parquet hashes to")
            && message.contains("the manifest says"),
        "{message}"
    );
    assert!(!dir.path().join(ID).exists());

    let mut layers = read.layers.to_vec();
    layers.retain(|(p, _)| *p != name);
    let dir = tempfile::tempdir().unwrap();
    let error = install(layers, dir.path()).await.expect_err("refused");
    let message = error.to_string();
    assert!(
        message.contains("ships no layer file \"documents/part-00000.parquet\""),
        "{message}"
    );
}

/// The layers that ship name no document by a path of the machine that read
/// them (`layer_paths`): `cargo xtask private` reads tracked files for one
/// home folder's name and cannot read a compressed column, so this reads
/// every string cell.
#[test]
fn the_shipped_layers_name_no_path_of_the_machine_that_read_them() {
    use corpus_engine::layer_paths::{rewrite_tree, Rewrite, MANIFEST_KEY, SOURCE_ROOT};
    let (read, _, manifest) = shipped();
    assert_eq!(manifest[MANIFEST_KEY]["root"], SOURCE_ROOT);
    let dir = tempfile::tempdir().unwrap();
    for (path, bytes) in read.layers {
        let file = dir.path().join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, bytes).unwrap();
    }
    let documents = corpus_index::index::read_documents_layer(dir.path()).unwrap();
    assert!(!documents.is_empty());
    for row in &documents {
        assert!(
            row.doc_id.starts_with(&format!("file://{SOURCE_ROOT}/")),
            "{} is not named from the source's root",
            row.doc_id
        );
    }
    for needle in ["file:///", "/Users/", "/home/", "/private/", "/tmp/"] {
        let found = rewrite_tree(
            dir.path(),
            &Rewrite {
                from: &[needle.to_string()],
                to: "",
                bounded: false,
                refuse: None,
            },
        )
        .unwrap();
        assert_eq!(found, 0, "a shipped layer holds {needle:?}");
    }
}
