// SPDX-License-Identifier: AGPL-3.0-or-later
//! Published layers name a local document from its source's root, never by
//! the publisher's path (`layer_paths`, docs/OPEN_LAYERS.md section 10): a
//! record read by the markdown reader is published, and the folder is read
//! back for the publisher's folder name; it is installed where the source
//! is, where it is not, and from a package in the earlier form.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use corpus_engine::install::{install_from_layers, InstallOptions, LocalLayerSource};
use corpus_engine::layer_paths::{rewrite_tree, DocumentPaths, Rewrite, MANIFEST_KEY, SOURCE_ROOT};
use corpus_engine::publish::{publish_corpus, PublishOptions};
use corpus_engine::{CorpusEngine, CorpusSpec, Recipe};
use corpus_index::index::read_documents_layer;
use corpus_index::types::EmbedFn;
use kernel_types::{Custody, Sha256Hash};

pub(super) const ID: &str = "paths-fixture";

fn recipe_text(source: &Path) -> String {
    format!(
        "[corpus]\nid = \"{ID}\"\nname = \"Paths\"\ndescription = \"d\"\nlicense = \"MIT\"\n\
         mesh_sharing = true\ncustody = \"public-web\"\nschema_version = 1\n\n[acquire]\n\
         type = \"local_file\"\npath = \"{}\"\n\n[extract]\ntype = \"markdown\"\n\n[chunk]\n\
         type = \"paragraph\"\nmax_chars = 400\noverlap_chars = 0\n\n[index]\nfts = true\n\
         vector = true\n",
        source.display()
    )
}

pub(super) fn notes(dir: &Path) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(
        dir.join("a.md"),
        "# Alpha\n\nAlpha keeps its exact words.\n",
    )
    .unwrap();
    std::fs::write(dir.join("b.md"), "# Beta\n\nBeta keeps its exact words.\n").unwrap();
    dir.to_path_buf()
}

/// A record read from `<dir>/home-ana/notes`, published to `<dir>/published`.
async fn published(dir: &Path) -> (PathBuf, PathBuf, corpus_engine::publish::PublishReport) {
    let (source, recipe_path) = built(dir).await;
    let (dest, report) = publish_from(dir, recipe_path, None, "published").await;
    (source, dest, report)
}

/// A record read from `<dir>/home-ana/notes` into `<dir>/indexes`: its
/// source folder and its recipe.
pub(super) async fn built(dir: &Path) -> (PathBuf, PathBuf) {
    // The folder may already hold more than the two notes.
    let source = notes(&dir.join("home-ana").join("notes"));
    let recipe_path = dir.join("recipes").join(ID).join("recipe.toml");
    std::fs::create_dir_all(recipe_path.parent().unwrap()).unwrap();
    std::fs::write(&recipe_path, recipe_text(&source)).unwrap();
    let engine = engine_at(dir);
    engine
        .ingest(
            &CorpusSpec::Inline(Box::new(Recipe::from_file(&recipe_path).unwrap())),
            None,
        )
        .await
        .expect("ingest");
    (source, recipe_path)
}

pub(super) async fn publish_from(
    dir: &Path,
    recipe_path: PathBuf,
    enrichment_dir: Option<PathBuf>,
    into: &str,
) -> (PathBuf, corpus_engine::publish::PublishReport) {
    let dest = dir.join(into);
    let report = publish_corpus(PublishOptions {
        corpus_root: dir.join("indexes").join(ID),
        recipe_path,
        dest: dest.clone(),
        grant: Custody::PublicWeb,
        hf_repo: None,
        enrichment_dir,
        snapshot: false,
    })
    .await
    .expect("publish");
    (dest, report)
}

fn engine_at(dir: &Path) -> Arc<CorpusEngine> {
    let embed: EmbedFn = Arc::new(|text: &str| {
        let mut v = vec![0f32; 8];
        for b in text.as_bytes() {
            v[(*b as usize) % 8] += 1.0;
        }
        Box::pin(async move { Ok(v) })
    });
    Arc::new(
        CorpusEngine::new(dir.join("recipes"), dir.join("indexes"), embed)
            .with_embedding_model("test-mock"),
    )
}

pub(super) async fn install(
    package: &Path,
    source: &Path,
    index_dir: PathBuf,
) -> corpus_engine::install::InstallReport {
    let recipe = format!(
        "{}\n[prebuilt]\nhf_repo = \"\"\nchunk_text = \"inline\"\n",
        recipe_text(source)
    );
    install_from_layers(InstallOptions {
        recipe: Recipe::from_toml(&recipe).unwrap(),
        index_dir,
        source: Arc::new(LocalLayerSource::new(package)),
        local_model: "test-mock".into(),
        local_dimensions: 8,
        local_quirks: None,
    })
    .await
    .expect("install")
}

pub(super) fn doc_ids(root: &Path) -> Vec<String> {
    let mut ids: Vec<String> = read_documents_layer(root)
        .unwrap()
        .into_iter()
        .map(|r| r.doc_id)
        .collect();
    ids.sort();
    ids
}

/// Every occurrence of `needle` in a string cell or a text file under
/// `dir`, counted on a copy.
fn occurrences(dir: &Path, needle: &str, scratch: &Path) -> u64 {
    fn copy(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).unwrap();
        for entry in std::fs::read_dir(from).unwrap() {
            let path = entry.unwrap().path();
            let dst = to.join(path.file_name().unwrap());
            if path.is_dir() {
                copy(&path, &dst);
            } else {
                std::fs::copy(&path, &dst).unwrap();
            }
        }
    }
    let _ = std::fs::remove_dir_all(scratch);
    copy(dir, scratch);
    rewrite_tree(
        scratch,
        &Rewrite {
            from: &[needle.to_string()],
            to: "",
            bounded: false,
            refuse: None,
        },
    )
    .unwrap()
}

#[tokio::test]
async fn a_published_folder_does_not_name_the_publishers_folder() {
    let dir = tempfile::tempdir().unwrap();
    let (source, dest, report) = published(dir.path()).await;
    assert!(report.source_root_cells > 0, "the documents were renamed");
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dest.join("cec-manifest.json")).unwrap()).unwrap();
    assert_eq!(manifest[MANIFEST_KEY]["root"], SOURCE_ROOT);
    assert_eq!(
        manifest[MANIFEST_KEY]["files"],
        serde_json::json!(["documents/part-00000.parquet", "chunks/part-00000.parquet"])
    );
    assert_eq!(
        doc_ids(&dest),
        [
            format!("file://{SOURCE_ROOT}/a.md"),
            format!("file://{SOURCE_ROOT}/b.md")
        ]
    );
    // No layer file holds the folder the source was read in, in either
    // spelling (the temp folder is reached through a link on macOS): not in a
    // string cell, and not in its raw bytes.
    let spellings = [
        source.to_str().unwrap().to_string(),
        source.canonicalize().unwrap().to_str().unwrap().to_string(),
        dir.path().join("home-ana").to_str().unwrap().to_string(),
    ];
    for file in &report.files {
        let bytes = std::fs::read(dest.join(&file.path)).unwrap();
        assert_eq!(
            Sha256Hash::of(&bytes).to_hex(),
            file.sha256,
            "{}",
            file.path
        );
        for s in &spellings {
            assert!(
                !bytes.windows(s.len()).any(|w| w == s.as_bytes()),
                "{} holds {s}",
                file.path
            );
        }
    }
    for layer in ["documents", "chunks", "embeddings"] {
        for s in &spellings {
            assert_eq!(
                occurrences(&dest.join(layer), s, &dir.path().join("scan")),
                0,
                "{layer} holds {s}"
            );
        }
    }
    // The record the publisher built still names its documents as it did.
    let built = doc_ids(&dir.path().join("indexes").join(ID));
    assert!(built.iter().all(|d| d.starts_with("file:///")), "{built:?}");
}

#[tokio::test]
async fn an_install_names_the_documents_where_they_are_or_says_they_are_relative() {
    let dir = tempfile::tempdir().unwrap();
    let (_, dest, _) = published(dir.path()).await;

    // The source is on this machine, in another folder: named there.
    let other = notes(&dir.path().join("home-bo").join("papers"));
    let here = install(&dest, &other, dir.path().join("here")).await;
    let root = other.to_str().unwrap().to_string();
    assert_eq!(
        here.document_paths,
        DocumentPaths::Here { root: root.clone() }
    );
    assert_eq!(
        doc_ids(&here.dest),
        [format!("file://{root}/a.md"), format!("file://{root}/b.md")]
    );

    // No source here, or one that lacks a document: the relative names stay.
    let gone = dir.path().join("nowhere");
    let away = install(&dest, &gone, dir.path().join("away")).await;
    let relative = DocumentPaths::Relative {
        name: SOURCE_ROOT.into(),
    };
    assert_eq!(away.document_paths, relative);
    assert_eq!(doc_ids(&away.dest)[0], format!("file://{SOURCE_ROOT}/a.md"));
    let partial = dir.path().join("home-cy");
    std::fs::create_dir_all(&partial).unwrap();
    std::fs::write(partial.join("a.md"), "# Alpha\n").unwrap();
    let half = install(&dest, &partial, dir.path().join("half")).await;
    assert_eq!(half.document_paths, relative);
}

#[tokio::test]
async fn a_package_in_the_earlier_form_installs_as_published_and_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let (source, dest, _) = published(dir.path()).await;
    // The earlier form: the publisher's absolute paths in every layer, and
    // a manifest that does not speak of document paths.
    let publisher = source.canonicalize().unwrap().to_str().unwrap().to_string();
    rewrite_tree(
        &dest,
        &Rewrite {
            from: &[SOURCE_ROOT.to_string()],
            to: &publisher,
            bounded: false,
            refuse: None,
        },
    )
    .unwrap();
    let path = dest.join("cec-manifest.json");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    manifest.as_object_mut().unwrap().remove(MANIFEST_KEY);
    for file in manifest["files"].as_array_mut().unwrap() {
        let bytes = std::fs::read(dest.join(file["path"].as_str().unwrap())).unwrap();
        file["sha256"] = Sha256Hash::of(&bytes).to_hex().into();
        file["bytes"] = bytes.len().into();
    }
    std::fs::write(&path, serde_json::to_vec_pretty(&manifest).unwrap()).unwrap();

    // Installed beside another copy of the source: not rewritten.
    let other = notes(&dir.path().join("home-bo").join("papers"));
    let old = install(&dest, &other, dir.path().join("old")).await;
    let first = format!("file://{publisher}/a.md");
    assert_eq!(
        old.document_paths,
        DocumentPaths::Absolute {
            first: first.clone()
        }
    );
    assert_eq!(doc_ids(&old.dest)[0], first);
}

#[tokio::test]
async fn a_document_outside_the_source_root_is_refused_by_name() {
    // A JSONL source under the root whose second record names itself by a
    // path of this machine that is not under it.
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("home-ana").join("notes");
    std::fs::create_dir_all(&source).unwrap();
    let outside = "file:///somewhere/else/b.md";
    let jsonl = source.join("documents.jsonl");
    std::fs::write(
        &jsonl,
        format!(
            "{}\n{}\n",
            serde_json::json!({"id": "a", "title": "A", "content": "Alpha keeps its words."}),
            serde_json::json!({"id": outside, "title": "B", "content": "Beta keeps its words."}),
        ),
    )
    .unwrap();
    let recipe = format!(
        "[corpus]\nid = \"{ID}\"\nname = \"Paths\"\ndescription = \"d\"\nlicense = \"MIT\"\n\
         mesh_sharing = true\ncustody = \"public-web\"\nschema_version = 1\n\n[acquire]\n\
         type = \"local_file\"\npath = \"{}\"\n\n[extract]\ntype = \"jsonl\"\n\
         content_field = \"content\"\ntitle_field = \"title\"\n\n[chunk]\ntype = \"paragraph\"\n\
         max_chars = 400\noverlap_chars = 0\n\n[index]\nfts = true\nvector = true\n",
        jsonl.display()
    );
    let recipe_path = dir.path().join("recipes").join(ID).join("recipe.toml");
    std::fs::create_dir_all(recipe_path.parent().unwrap()).unwrap();
    std::fs::write(&recipe_path, recipe).unwrap();
    engine_at(dir.path())
        .ingest(
            &CorpusSpec::Inline(Box::new(Recipe::from_file(&recipe_path).unwrap())),
            None,
        )
        .await
        .expect("ingest");
    let dest = dir.path().join("published");
    let refused = publish_corpus(PublishOptions {
        corpus_root: dir.path().join("indexes").join(ID),
        recipe_path,
        dest: dest.clone(),
        grant: Custody::PublicWeb,
        hf_repo: None,
        enrichment_dir: None,
        snapshot: false,
    })
    .await
    .expect_err("a path outside the root is not published")
    .to_string();
    assert!(
        refused.contains(&format!(
            "document {outside} is not under the recipe's [acquire] root"
        )),
        "{refused}"
    );
    assert!(!dest.exists(), "nothing was written");
}

#[tokio::test]
async fn a_text_that_says_the_roots_name_is_published_and_installed_as_it_is() {
    // One of the documents holds `{source}` in its own words: the root is
    // published under the next name, and an install writes back the root and
    // leaves those words alone.
    let dir = tempfile::tempdir().unwrap();
    let said = "# Gamma\n\nA template writes {source} where the name goes.\n";
    let source = dir.path().join("home-ana").join("notes");
    std::fs::create_dir_all(&source).unwrap();
    std::fs::write(source.join("c.md"), said).unwrap();
    let (_, dest, report) = published(dir.path()).await;
    assert_eq!(report.source_root_name.as_deref(), Some("{source-2}"));
    assert_eq!(doc_ids(&dest)[2], "file://{source-2}/c.md");

    let other = notes(&dir.path().join("home-bo").join("papers"));
    std::fs::write(other.join("c.md"), said).unwrap();
    let here = install(&dest, &other, dir.path().join("here")).await;
    let rows = read_documents_layer(&here.dest).unwrap();
    let gamma = rows.iter().find(|r| r.doc_id.ends_with("/c.md")).unwrap();
    assert_eq!(gamma.doc_id, format!("file://{}/c.md", other.display()));
    assert!(
        gamma.text.contains("writes {source} where"),
        "{}",
        gamma.text
    );
}
