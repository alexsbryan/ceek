use crate::{
    Recipe, Snapshot,
    graph::GraphLayer,
    layers::{self, Reading, atomic, digest, read},
};
use anyhow::{Context, Result, bail, ensure};
use ceek_records::Reader;
use corpus_protocol::{CorpusRef, Document, VERSION};
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
};
use tempfile::TempDir;

/// An exclusive, nonblocking writer lock on a freshly opened file.
#[derive(Debug)]
pub struct WriterLock(File);

impl WriterLock {
    pub fn acquire(file: File) -> Result<Self, std::fs::TryLockError> {
        file.try_lock()?;
        Ok(Self(file))
    }
}

impl Drop for WriterLock {
    fn drop(&mut self) {
        // On Unix a concurrent fork can retain the open file description
        // until exec. Release now, with close as the fallback on error.
        let _ = self.0.unlock();
    }
}

pub struct Store {
    root: PathBuf,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Step {
    Document(usize),
    Sealed,
    Installed,
    Indexed,
    Published,
}

impl Store {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { root: path.into() }
    }
    pub(crate) fn lock(&self) -> Result<WriterLock> {
        fs::create_dir_all(&self.root)?;
        let file = File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.root.join("writer.lock"))?;
        WriterLock::acquire(file).context("corpus writer is busy")
    }
    pub(crate) fn root_path(&self) -> &Path {
        &self.root
    }
    pub(crate) fn version(&self, at: &CorpusRef) -> Result<PathBuf> {
        ensure!(
            at.version == VERSION
                && at.revision.len() == 64
                && at.revision.bytes().all(|b| b.is_ascii_hexdigit()),
            "invalid corpus reference"
        );
        Ok(self.root.join(&at.revision))
    }
    fn index(&self, at: &CorpusRef) -> PathBuf {
        self.root.join(format!("{}.index.json", at.revision))
    }
    pub fn open(&self, at: &CorpusRef) -> Result<Snapshot> {
        layers::load(&self.version(at)?, at, Some(&self.index(at)))
    }
    pub fn head(&self) -> Result<CorpusRef> {
        read(&self.root.join("CURRENT"))
    }
    pub fn current(&self) -> Result<Snapshot> {
        self.open(&self.head()?)
    }
    pub fn rebuild(&self, at: &CorpusRef) -> Result<()> {
        let _lock = self.lock()?;
        let s = layers::load(&self.version(at)?, at, None)?;
        atomic(&self.index(at), &s.index)
    }
    pub fn build(&self, recipe: &Recipe, docs: Vec<Document>) -> Result<Snapshot> {
        self.build_with(recipe, docs, |_| Ok(()))
    }

    /// A completed reading is reusable only with the same bound recipe and input.
    /// The checksum catches a torn or damaged checkpoint before it becomes history.
    pub fn build_with(
        &self,
        recipe: &Recipe,
        docs: Vec<Document>,
        progress: impl FnMut(Step) -> Result<()>,
    ) -> Result<Snapshot> {
        ensure!(
            recipe.descriptions.is_empty() && recipe.model_reader.is_none(),
            "model recipe requires an explicit local reader"
        );
        self.ingest(recipe, docs, &recipe.compile()?, true, progress)
    }
    pub fn build_with_reader(
        &self,
        recipe: &Recipe,
        docs: Vec<Document>,
        reader: &impl Reader,
        stamp: String,
    ) -> Result<Snapshot> {
        let mut bound = recipe.clone();
        bound.model_reader = Some(stamp);
        self.ingest(&bound, docs, reader, true, |_| Ok(()))
    }

    /// Copy complete readings of pinned originals without rerunning a reader.
    /// A source with graph readings also passes on the graph proposals of the
    /// copied documents. Opening the copy re-validates them against its own
    /// pin. If a kept ruling depends on a dropped document, the subset is
    /// refused.
    pub fn subset(
        &self,
        source: &Snapshot,
        corpus: String,
        docs: Vec<Document>,
    ) -> Result<Snapshot> {
        let mut recipe = source.recipe().clone();
        recipe.corpus = corpus;
        recipe.parent = Some(source.at.clone());
        recipe.deferred.clear();
        let layer = source.graph_layer.as_ref().map(|l| GraphLayer {
            version: l.version,
            reader: l.reader.clone(),
            ontology: l.ontology.clone(),
            kinds: l.kinds.clone(),
            documents: l
                .documents
                .iter()
                .filter(|e| docs.iter().any(|d| d.id == e.document))
                .cloned()
                .collect(),
        });
        self.ingest_with(&recipe, docs, source, true, layer, |_| Ok(()))
    }

    pub(crate) fn ingest(
        &self,
        recipe: &Recipe,
        docs: Vec<Document>,
        reader: &impl Reader,
        reuse_checkpoints: bool,
        progress: impl FnMut(Step) -> Result<()>,
    ) -> Result<Snapshot> {
        self.ingest_with(recipe, docs, reader, reuse_checkpoints, None, progress)
    }

    /// A write that seals no graph layer must not replace a head that has
    /// one. Otherwise CURRENT would move to a revision with an empty identity
    /// and no error (REVIEW-audit-reading B1). The caller holds the lock.
    fn refuse_graph_loss(&self, corpus: &str) -> Result<()> {
        let current = self.root.join("CURRENT");
        if !current.try_exists()? {
            return Ok(());
        }
        let head: CorpusRef = read(&current)?;
        if head.corpus == corpus && layers::holds_graph(&self.version(&head)?)? {
            bail!(
                "{} holds graph readings at {}; rebuild with a graph reader",
                self.root.display(),
                head.revision
            );
        }
        Ok(())
    }

    fn ingest_with(
        &self,
        recipe: &Recipe,
        mut docs: Vec<Document>,
        reader: &impl Reader,
        reuse_checkpoints: bool,
        layer: Option<GraphLayer>,
        mut progress: impl FnMut(Step) -> Result<()>,
    ) -> Result<Snapshot> {
        docs.sort_by(|a, b| a.id.cmp(&b.id));
        crate::validate(&docs, recipe)?;
        let _lock = self.lock()?;
        if layer.is_none() {
            self.refuse_graph_loss(&recipe.corpus)?;
        }
        let cache = self.root.join("checkpoints");
        fs::create_dir_all(&cache)?;
        let mut graph = Vec::new();
        let signature = digest(recipe);
        for (i, doc) in docs.iter().enumerate() {
            if (recipe.model_reader.is_none() && recipe.rules.is_empty())
                || recipe.deferred.contains(&doc.id)
            {
                graph.push(None);
                continue;
            }
            let record = digest(doc);
            let path = cache.join(digest(&(&signature, &record)));
            let reading = if reuse_checkpoints && path.try_exists()? {
                let (sum, r): (String, Reading) = read(&path)?;
                ensure!(
                    digest(&r) == sum && r.recipe == signature && r.record == record,
                    "invalid reader checkpoint {}",
                    doc.id
                );
                r
            } else {
                let r = Reading {
                    recipe: signature.clone(),
                    record,
                    findings: reader.read(doc)?,
                };
                atomic(&path, &(digest(&r), &r))?;
                r
            };
            graph.push(Some(reading));
            progress(Step::Document(i + 1))?;
        }
        let stage = tempfile::tempdir_in(&self.root)?;
        let at = layers::seal(stage.path(), recipe, &docs, &graph, layer.as_ref())?;
        self.promote(stage, &at, progress)
    }

    pub(crate) fn promote(
        &self,
        stage: TempDir,
        at: &CorpusRef,
        mut progress: impl FnMut(Step) -> Result<()>,
    ) -> Result<Snapshot> {
        let dest = self.version(at)?;
        let current = self.root.join("CURRENT");
        if current.try_exists()? {
            ensure!(
                read::<CorpusRef>(&current)?.corpus == at.corpus,
                "wrong corpus root"
            );
        }
        layers::load(stage.path(), at, None)?;
        progress(Step::Sealed)?;
        if !dest.try_exists()? {
            fs::rename(stage.path(), &dest)?;
            File::open(&self.root)?.sync_all()?;
        }
        // After interruption an existing version can be reused only after verification.
        let snapshot = layers::load(&dest, at, None)?;
        progress(Step::Installed)?;
        atomic(&self.index(at), &snapshot.index)?;
        progress(Step::Indexed)?;
        atomic(&current, at)?;
        progress(Step::Published)?;
        Ok(snapshot)
    }
    /// Pack a verified revision into a new directory. The copy is staged
    /// privately and validated before it is promoted to `out`, so a failed
    /// pack leaves no partial package.
    pub fn pack(&self, at: &CorpusRef, out: &Path) -> Result<()> {
        self.open(at)?;
        ensure!(
            !out.try_exists()?,
            "package destination {} already exists",
            out.display()
        );
        let parent = match out.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent,
            _ => Path::new("."),
        };
        let stage = tempfile::tempdir_in(parent)?;
        layers::copy(&self.version(at)?, stage.path())?;
        layers::load(stage.path(), at, None)?;
        fs::rename(stage.path(), out)?;
        File::open(parent)?.sync_all()?;
        Ok(())
    }
    pub fn install(&self, package: &Path, expected: &CorpusRef) -> Result<Snapshot> {
        let _lock = self.lock()?;
        let stage = tempfile::tempdir_in(&self.root)?;
        layers::copy(package, stage.path())?;
        self.promote(stage, expected, |_| Ok(()))
    }
    /// Verify a package read-only, with no store root, model or writer lock.
    /// The index is derived in memory from the reading layer.
    pub fn verify_package(package: &Path, expected: &CorpusRef) -> Result<()> {
        layers::load(package, expected, None).map(|_| ())
    }
}

#[cfg(all(test, unix))]
mod lock_tests {
    use super::*;

    #[test]
    fn inherited_descriptor_does_not_extend_the_write() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        let writer = store.lock().unwrap();
        // dup and fork share the same open file description. Keep it alive
        // exactly as a child would between fork and exec.
        let inherited = writer.0.try_clone().unwrap();
        assert!(
            store.lock().is_err(),
            "a real second writer must be refused"
        );
        drop(writer);
        let next = store.lock().expect("writer finished before the child exec");
        drop(inherited);
        assert!(
            store.lock().is_err(),
            "closing the old file must not unlock a new writer"
        );
        drop(next);
    }
}
