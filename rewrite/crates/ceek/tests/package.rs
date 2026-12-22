//! Package verification is read-only. It checks the pin, every layer digest
//! and that each document's reading presence matches the recipe and deferred
//! set, even when the manifest digests were recomputed around a bad graph.
use ceek_corpus::{Recipe, Store};
use ceek_records::Finding;
use corpus_protocol::{CorpusRef, Document, Query, Read, Refusal, Status};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};
use tempfile::tempdir;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(name)
}

fn falkirk() -> (Recipe, Vec<Document>) {
    let path = fixture("falkirk");
    let recipe = Recipe::load(&path.join("recipe.json")).unwrap();
    let docs = recipe.sources(&path.join("source")).unwrap();
    (recipe, docs)
}

fn digest(value: &impl Serialize) -> String {
    format!("{:x}", Sha256::digest(serde_json::to_vec(value).unwrap()))
}

fn tree(root: &Path) -> BTreeMap<PathBuf, (Vec<u8>, SystemTime)> {
    let mut files = BTreeMap::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(&dir).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            let relative = path.strip_prefix(root).unwrap().to_path_buf();
            let modified = fs::metadata(&path).unwrap().modified().unwrap();
            if entry.file_type().unwrap().is_dir() {
                files.insert(relative, (Vec::new(), modified));
                pending.push(path);
            } else {
                files.insert(relative, (fs::read(&path).unwrap(), modified));
            }
        }
    }
    files
}

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        fs::copy(entry.path(), to.join(entry.file_name())).unwrap();
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct TestReading {
    recipe: String,
    record: String,
    findings: Vec<Finding>,
}

#[derive(Serialize, Deserialize)]
struct TestManifest {
    version: u32,
    corpus: String,
    documents: String,
    recipe: String,
    reading: String,
    index: String,
    embed_space: Option<String>,
}

fn read_graph(package: &Path) -> Vec<Option<TestReading>> {
    serde_json::from_slice(&fs::read(package.join("reading.json")).unwrap()).unwrap()
}

fn index_digest(graph: &[Option<TestReading>]) -> String {
    let mut index: BTreeMap<String, Vec<(usize, usize)>> = BTreeMap::new();
    for (d, reading) in graph.iter().enumerate() {
        if let Some(reading) = reading {
            for (i, finding) in reading.findings.iter().enumerate() {
                index
                    .entry(finding.fact.field.clone())
                    .or_default()
                    .push((d, i));
            }
        }
    }
    digest(&index)
}

/// Replace the reading and recompute the manifest digests and pin, so only the
/// coverage rule can still catch the forged graph.
fn rewrite_with_recomputed_digests(
    package: &Path,
    at: &CorpusRef,
    graph: &[Option<TestReading>],
) -> CorpusRef {
    let manifest_path = package.join("manifest.json");
    let mut manifest: TestManifest =
        serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
    assert_eq!(
        digest(&manifest),
        at.revision,
        "test manifest layout matches the layer manifest"
    );
    manifest.reading = digest(&graph);
    manifest.index = index_digest(graph);
    fs::write(
        package.join("reading.json"),
        serde_json::to_vec(graph).unwrap(),
    )
    .unwrap();
    fs::write(&manifest_path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    let mut next = at.clone();
    next.revision = digest(&manifest);
    next
}

struct EmptyReader;
impl ceek_records::Reader for EmptyReader {
    fn read(&self, _doc: &Document) -> Result<Vec<Finding>, Refusal> {
        Ok(Vec::new())
    }
}

#[test]
fn intact_deferred_and_model_packages_verify_without_writing() {
    let temp = tempdir().unwrap();
    let store = Store::new(temp.path().join("store"));
    let (recipe, docs) = falkirk();
    let holding = temp.path().join("holding");
    fs::create_dir(&holding).unwrap();

    let intact = store.build(&recipe, docs.clone()).unwrap();
    let package = holding.join("intact");
    store.pack(intact.reference(), &package).unwrap();
    let before = tree(temp.path());
    Store::verify_package(&package, intact.reference()).unwrap();
    assert_eq!(tree(temp.path()), before, "verification must write nothing");

    let mut deferred_recipe = recipe.clone();
    deferred_recipe.deferred.insert(docs[0].id.clone());
    let deferred = store.build(&deferred_recipe, docs.clone()).unwrap();
    let deferred_package = holding.join("deferred");
    store.pack(deferred.reference(), &deferred_package).unwrap();
    let before = tree(temp.path());
    Store::verify_package(&deferred_package, deferred.reference()).unwrap();
    assert_eq!(tree(temp.path()), before, "verification must write nothing");
    let graph = read_graph(&deferred_package);
    let deferred_pos = deferred
        .documents()
        .iter()
        .position(|d| d.id == docs[0].id)
        .unwrap();
    assert!(graph[deferred_pos].is_none());
    assert_eq!(
        graph.iter().filter(|reading| reading.is_some()).count(),
        deferred.documents().len() - 1
    );

    // A model-stamped package verifies with no model or store root present.
    let path = fixture("falkirk");
    let model_recipe = Recipe::load(&path.join("model.json")).unwrap();
    let model_docs = model_recipe.sources(&path.join("source")).unwrap();
    let model_store = Store::new(temp.path().join("model-store"));
    let model = model_store
        .build_with_reader(&model_recipe, model_docs, &EmptyReader, "test/1".into())
        .unwrap();
    let model_package = holding.join("model");
    model_store.pack(model.reference(), &model_package).unwrap();
    let before = tree(temp.path());
    Store::verify_package(&model_package, model.reference()).unwrap();
    assert_eq!(tree(temp.path()), before, "verification must write nothing");
}

#[test]
fn mismatched_pins_and_damaged_layers_are_refused() {
    let temp = tempdir().unwrap();
    let store = Store::new(temp.path().join("store"));
    let (recipe, docs) = falkirk();
    let snapshot = store.build(&recipe, docs).unwrap();
    let at = snapshot.reference();
    let package = temp.path().join("package");
    store.pack(at, &package).unwrap();

    let mut wrong_version = at.clone();
    wrong_version.version = 2;
    let err = Store::verify_package(&package, &wrong_version).unwrap_err();
    assert!(format!("{err:#}").contains("layout"), "{err:#}");

    let mut wrong_corpus = at.clone();
    wrong_corpus.corpus = "other".into();
    let err = Store::verify_package(&package, &wrong_corpus).unwrap_err();
    assert!(format!("{err:#}").contains("wrong snapshot"), "{err:#}");

    let mut wrong_revision = at.clone();
    wrong_revision.revision = "0".repeat(64);
    let err = Store::verify_package(&package, &wrong_revision).unwrap_err();
    assert!(format!("{err:#}").contains("wrong snapshot"), "{err:#}");

    let damaged = temp.path().join("damaged");
    copy_tree(&package, &damaged);
    fs::write(damaged.join("documents.parquet"), b"not parquet").unwrap();
    let err = Store::verify_package(&damaged, at).unwrap_err();
    assert!(
        format!("{err:#}").contains("document digest mismatch"),
        "{err:#}"
    );

    let missing = temp.path().join("missing");
    copy_tree(&package, &missing);
    fs::remove_file(missing.join("recipe.json")).unwrap();
    assert!(Store::verify_package(&missing, at).is_err());
}

#[test]
fn inconsistent_coverage_is_refused_even_with_recomputed_digests() {
    let temp = tempdir().unwrap();
    let store = Store::new(temp.path().join("store"));
    let (mut recipe, docs) = falkirk();
    let deferred_id = docs[0].id.clone();
    recipe.deferred.insert(deferred_id.clone());
    let snapshot = store.build(&recipe, docs).unwrap();
    let at = snapshot.reference();

    // A deferred document must not carry a reading, even when the manifest
    // and pin are recomputed around the forged reading.
    let package = temp.path().join("forged-deferred");
    store.pack(at, &package).unwrap();
    let manifest: TestManifest =
        serde_json::from_slice(&fs::read(package.join("manifest.json")).unwrap()).unwrap();
    let mut graph = read_graph(&package);
    let deferred_pos = snapshot
        .documents()
        .iter()
        .position(|d| d.id == deferred_id)
        .unwrap();
    assert!(graph[deferred_pos].is_none());
    graph[deferred_pos] = Some(TestReading {
        recipe: manifest.recipe.clone(),
        record: digest(&snapshot.documents()[deferred_pos]),
        findings: Vec::new(),
    });
    let forged = rewrite_with_recomputed_digests(&package, at, &graph);
    let err = Store::verify_package(&package, &forged).unwrap_err();
    let text = format!("{err:#}");
    assert!(text.contains("reading presence"), "{text}");
    assert!(text.contains(&deferred_id), "{text}");

    // A non-deferred document under a reader must carry a reading, even when
    // the graph and index digests are recomputed around its absence.
    let package = temp.path().join("missing-reading");
    store.pack(at, &package).unwrap();
    let mut graph = read_graph(&package);
    let read_pos = graph
        .iter()
        .position(|reading| reading.is_some())
        .expect("a non-deferred reading");
    let missing_id = snapshot.documents()[read_pos].id.clone();
    graph[read_pos] = None;
    let forged = rewrite_with_recomputed_digests(&package, at, &graph);
    let err = Store::verify_package(&package, &forged).unwrap_err();
    let text = format!("{err:#}");
    assert!(text.contains("reading presence"), "{text}");
    assert!(text.contains(&missing_id), "{text}");
}

#[test]
fn failed_install_preserves_current() {
    let temp = tempdir().unwrap();
    let store = Store::new(temp.path().join("store"));
    let (mut recipe, docs) = falkirk();
    let deferred_id = docs[0].id.clone();
    recipe.deferred.insert(deferred_id.clone());
    let snapshot = store.build(&recipe, docs).unwrap();
    let at = snapshot.reference();
    let before = store.head().unwrap();
    let check = || {
        assert_eq!(store.head().unwrap(), before);
        let current = store.current().unwrap();
        assert_eq!(current.reference(), &before);
        let answer = current.query(&Query::field("tram.passengers")).unwrap();
        assert_eq!(answer.status, Status::Stated);
    };

    let package = temp.path().join("package");
    store.pack(at, &package).unwrap();

    let damaged = temp.path().join("damaged");
    copy_tree(&package, &damaged);
    fs::write(damaged.join("documents.parquet"), b"not parquet").unwrap();
    assert!(store.install(&damaged, at).is_err());
    check();

    let forged_package = temp.path().join("forged");
    store.pack(at, &forged_package).unwrap();
    let manifest: TestManifest =
        serde_json::from_slice(&fs::read(forged_package.join("manifest.json")).unwrap()).unwrap();
    let mut graph = read_graph(&forged_package);
    let deferred_pos = snapshot
        .documents()
        .iter()
        .position(|d| d.id == deferred_id)
        .unwrap();
    graph[deferred_pos] = Some(TestReading {
        recipe: manifest.recipe.clone(),
        record: digest(&snapshot.documents()[deferred_pos]),
        findings: Vec::new(),
    });
    let forged = rewrite_with_recomputed_digests(&forged_package, at, &graph);
    let err = store.install(&forged_package, &forged).err().unwrap();
    assert!(format!("{err:#}").contains("reading presence"), "{err:#}");
    check();

    let mut wrong = at.clone();
    wrong.revision = "0".repeat(64);
    assert!(store.install(&package, &wrong).is_err());
    check();
}
