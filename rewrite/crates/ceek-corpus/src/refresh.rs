//! Full refresh re-reads every eligible document while sharing the writer
//! lock, reader binding, promotion and immutable revision history of a build.
use crate::{Recipe, Snapshot, Step, Store};
use anyhow::{Context, Result, ensure};
use ceek_records::Reader;
use corpus_protocol::{CorpusRef, Document, Read, VERSION};
use std::fs;

impl Store {
    /// Re-read every eligible document even when a valid checkpoint exists.
    /// A pattern recipe uses its declared rules; a model recipe requires
    /// [`Store::refresh_with_reader`]. Publication and retained history match
    /// an incremental build.
    pub fn refresh(&self, recipe: &Recipe, docs: Vec<Document>) -> Result<Snapshot> {
        self.refresh_with(recipe, docs, |_| Ok(()))
    }

    /// Full refresh with the same progress steps as [`Store::build_with`].
    pub fn refresh_with(
        &self,
        recipe: &Recipe,
        docs: Vec<Document>,
        progress: impl FnMut(Step) -> Result<()>,
    ) -> Result<Snapshot> {
        ensure!(
            recipe.descriptions.is_empty() && recipe.model_reader.is_none(),
            "model recipe requires an explicit local reader"
        );
        self.ingest(recipe, docs, &recipe.compile()?, false, progress)
    }

    /// Full refresh with an explicit local reader and its bound stamp. Every
    /// non-deferred document is read again even when a checkpoint exists.
    pub fn refresh_with_reader(
        &self,
        recipe: &Recipe,
        docs: Vec<Document>,
        reader: &impl Reader,
        stamp: String,
    ) -> Result<Snapshot> {
        let mut bound = recipe.clone();
        bound.model_reader = Some(stamp);
        self.ingest(&bound, docs, reader, false, |_| Ok(()))
    }

    /// Read-only lookup of one retained revision by its 64-digit hex
    /// identifier. It never creates the root, takes the writer lock or
    /// writes; the index is derived in memory so an interrupted revision can
    /// still be verified and read.
    pub fn revision(&self, revision: &str) -> Result<Snapshot> {
        ensure!(
            revision.len() == 64 && revision.bytes().all(|b| b.is_ascii_hexdigit()),
            "invalid corpus reference"
        );
        let recipe = Recipe::load(&self.root_path().join(revision).join("recipe.json"))?;
        let at = CorpusRef {
            version: VERSION,
            corpus: recipe.corpus,
            revision: revision.to_string(),
        };
        crate::layers::load(&self.version(&at)?, &at, None)
    }

    /// List every retained revision that verifies, in revision order, without
    /// creating the root, taking the writer lock or writing.
    pub fn revisions(&self) -> Result<Vec<CorpusRef>> {
        let root = self.root_path();
        let entries = match fs::read_dir(root) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error).with_context(|| format!("store {}", root.display())),
        };
        let mut revisions = Vec::new();
        for entry in entries {
            let entry = entry?;
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| anyhow::anyhow!("non-UTF8 revision name"))?;
            if name.len() == 64
                && name.bytes().all(|b| b.is_ascii_hexdigit())
                && entry.file_type()?.is_dir()
            {
                revisions.push(self.revision(&name)?.reference().clone());
            }
        }
        revisions.sort();
        Ok(revisions)
    }
}
