// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local documents in published layers are named from their source's root,
//! not by the publisher's path (docs/OPEN_LAYERS.md section 9).
//!
//! The markdown reader names a document `file://` and its absolute path, and
//! that name is in the documents, chunks and ontology layers and in every
//! pin. Published as it is, it gives away the publisher's folder names and
//! points an installed record's citations at files that are not there
//! (wessex-hoard-read, 2026-12-20: every citation read
//! `file:///private/tmp/.../wessex-hoard.md`). So `publish` writes the
//! recipe's `[acquire]` root as [`SOURCE_ROOT`] in every layer file it
//! copies, the manifest says so under [`MANIFEST_KEY`] and lists the files,
//! and an install writes back the root the source has on its own machine,
//! when the source is there.
//!
//! The name stands only for the root: `publish` picks one no document holds
//! ([`RootName`]), so a text that says `{source}` is published as it is and
//! an install changes nothing in it.
//!
//! The record a publisher built is not touched, so its tokens stand. An
//! installed record's `atoms.json` names the installer's paths, so its tokens
//! carry its own digest, as the tokens of a record built there would.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow_array::cast::AsArray;
use arrow_array::{ArrayRef, LargeStringArray, RecordBatch, StringArray, StringViewArray};
use arrow_schema::{DataType, Schema};
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use parquet::arrow::{ArrowWriter, ProjectionMask};
use parquet::basic::Compression;
use parquet::file::properties::WriterProperties;

use crate::error::{Error, Result};
use crate::index::documents_shards;
use crate::recipe::{AcquirerConfig, Recipe};

/// What published layers write where the publisher's `[acquire]` root was,
/// unless a document already holds it ([`RootName`]).
pub const SOURCE_ROOT: &str = "{source}";

/// The manifest's entry for it: `{"root": "{source}", "files": [...]}`, the
/// name the root was written as and the files it was written in. A manifest
/// without the entry is one published before the root was written this way,
/// or one whose record names no local path.
pub const MANIFEST_KEY: &str = "document_paths";

/// Picks the name the root is published as: [`SOURCE_ROOT`], or
/// `{source-2}`, `{source-3}`, ... when a document of the record already
/// holds the earlier ones, so the name in a published file always stands for
/// the root and an install can write the root back exactly.
#[derive(Debug, Default)]
pub struct RootName {
    held: [bool; RootName::NAMES],
}

impl RootName {
    const NAMES: usize = 16;

    fn name(n: usize) -> String {
        if n == 0 {
            SOURCE_ROOT.to_string()
        } else {
            format!("{{source-{}}}", n + 1)
        }
    }

    /// Note which names `text` (a document's id, title, url or text) holds.
    pub fn see(&mut self, text: &str) {
        if !text.contains("{source") {
            return;
        }
        for (n, held) in self.held.iter_mut().enumerate() {
            *held = *held || text.contains(&Self::name(n));
        }
    }

    /// [`Self::see`] over what a document row says in words.
    pub fn see_document(&mut self, row: &crate::index::DocumentRow) {
        self.see(&row.doc_id);
        self.see(&row.text);
        for field in [&row.title, &row.url, &row.metadata].into_iter().flatten() {
            self.see(field);
        }
    }

    /// The first name no document holds.
    pub fn choose(&self) -> Result<String> {
        match self.held.iter().position(|held| !held) {
            Some(n) => Ok(Self::name(n)),
            None => Err(Error::InvalidInput(format!(
                "publish refused: the documents hold every name the source's root could be \
                 published as, `{SOURCE_ROOT}` to `{}`",
                Self::name(Self::NAMES - 1)
            ))),
        }
    }
}

/// How an installed record names its local documents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocumentPaths {
    /// The layers name no document by a local path.
    NotLocal,
    /// Published from the source's root, and the source is on this machine:
    /// the documents are named where they are, under `root`.
    Here { root: String },
    /// Published from the source's root, and the source is not on this
    /// machine: the documents keep their relative names, `{source}/...`,
    /// under the name the manifest gives the root.
    Relative { name: String },
    /// Published in the earlier form: the publisher's absolute paths, kept
    /// as published. `first` is the first such document.
    Absolute { first: String },
}

/// The folder a `local_file` recipe's documents are under, in each spelling a
/// document id may carry (as the recipe writes it, and with its links
/// resolved), longest first. Empty for any other source, or when a relative
/// path has no recipe folder to be read against.
pub fn acquire_roots(recipe: &Recipe, recipe_dir: Option<&Path>) -> Vec<String> {
    let AcquirerConfig::LocalFile { path, .. } = &recipe.acquire else {
        return Vec::new();
    };
    let mut source = PathBuf::from(path);
    if source.is_relative() {
        match recipe_dir {
            Some(dir) => source = dir.join(source),
            None => return Vec::new(),
        }
    }
    let root = if source.is_dir() {
        source
    } else {
        match source.parent() {
            Some(dir) => dir.to_path_buf(),
            None => return Vec::new(),
        }
    };
    let mut out: Vec<String> = Vec::new();
    for spelling in [Some(root.clone()), root.canonicalize().ok()]
        .into_iter()
        .flatten()
    {
        let Some(s) = spelling.to_str() else { continue };
        let s = s.trim_end_matches('/').to_string();
        // A root of `/` or of nothing would match every path there is.
        if s.len() > 1 && !out.contains(&s) {
            out.push(s);
        }
    }
    out.sort_by_key(|s| std::cmp::Reverse(s.len()));
    out
}

/// The root the recipe's source has on this machine, when the source is
/// there: an absolute `local_file` path that exists.
pub fn local_root(recipe: &Recipe) -> Option<PathBuf> {
    let AcquirerConfig::LocalFile { path, .. } = &recipe.acquire else {
        return None;
    };
    let source = PathBuf::from(path);
    if !source.is_absolute() {
        return None;
    }
    if source.is_dir() {
        Some(source)
    } else if source.is_file() {
        source.parent().map(Path::to_path_buf)
    } else {
        None
    }
}

/// One replacement over a layer file.
pub struct Rewrite<'a> {
    /// What to replace, longest first.
    pub from: &'a [String],
    pub to: &'a str,
    /// Count an occurrence only where a path ends or goes on (`/`, `#`, a
    /// quote, a backslash, the end): a root of `/data` is not found in
    /// `/database`.
    pub bounded: bool,
    /// A text a file that is rewritten may not already hold: the
    /// replacement's own output, which an install could not tell from it.
    pub refuse: Option<&'a str>,
}

impl Rewrite<'_> {
    /// `s` with every occurrence replaced; `None` when there is none.
    pub fn apply(&self, s: &str) -> Option<String> {
        let mut out: Option<String> = None;
        for from in self.from {
            let current = out.as_deref().unwrap_or(s);
            if !current.contains(from.as_str()) {
                continue;
            }
            let mut next = String::with_capacity(current.len());
            let mut rest = current;
            let mut changed = false;
            while let Some(at) = rest.find(from.as_str()) {
                let after = &rest[at + from.len()..];
                let ends = !self.bounded
                    || after.is_empty()
                    || after.starts_with(['/', '#', '"', '\'', '\\']);
                next.push_str(&rest[..at]);
                if ends {
                    next.push_str(self.to);
                    changed = true;
                } else {
                    next.push_str(from);
                }
                rest = after;
            }
            next.push_str(rest);
            if changed {
                out = Some(next);
            }
        }
        out
    }

    /// Whether `s` holds what is replaced.
    pub fn finds(&self, s: &str) -> bool {
        self.apply(s).is_some()
    }

    fn refusal(&self, path: &Path) -> Error {
        Error::InvalidInput(format!(
            "publish refused: {} already holds `{}`, the name the source's root is published \
             as, so an install could not tell the two apart",
            path.display(),
            self.refuse.unwrap_or_default()
        ))
    }
}

fn parquet_err(path: &Path, e: impl std::fmt::Display) -> Error {
    Error::Database(format!("{}: {e}", path.display()))
}

/// The string cells of `column`, when it is a string column.
fn cells(column: &ArrayRef) -> Option<Vec<Option<&str>>> {
    match column.data_type() {
        DataType::Utf8 => Some(column.as_string::<i32>().iter().collect()),
        DataType::LargeUtf8 => Some(column.as_string::<i64>().iter().collect()),
        DataType::Utf8View => Some(column.as_string_view().iter().collect()),
        _ => None,
    }
}

fn rewrite_parquet(path: &Path, rewrite: &Rewrite<'_>) -> Result<u64> {
    let open = || {
        ParquetRecordBatchReaderBuilder::try_new(File::open(path)?)
            .map_err(|e| parquet_err(path, e))
    };
    // First pass: is there anything to write? A file with nothing to replace
    // is left as it is, byte for byte.
    let mut hits = 0u64;
    let mut holds_name = false;
    for batch in open()?.build().map_err(|e| parquet_err(path, e))? {
        let batch = batch.map_err(|e| parquet_err(path, e))?;
        for column in batch.columns() {
            for cell in cells(column).into_iter().flatten().flatten() {
                holds_name = holds_name || rewrite.refuse.is_some_and(|name| cell.contains(name));
                hits += u64::from(rewrite.finds(cell));
            }
        }
    }
    if hits == 0 {
        return Ok(0);
    }
    if holds_name {
        return Err(rewrite.refusal(path));
    }
    // Second pass: the same rows, columns and footer, the string cells
    // rewritten.
    let builder = open()?;
    let meta = builder.metadata().clone();
    let schema = Arc::new(Schema::new(builder.schema().fields().clone()));
    let footer: Vec<_> = meta
        .file_metadata()
        .key_value_metadata()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|kv| kv.key != "ARROW:schema")
        .collect();
    let first = meta.row_groups().first();
    let compression = first
        .and_then(|g| g.columns().first())
        .map_or(Compression::UNCOMPRESSED, |c| c.compression());
    let rows = first.map_or(1, |g| g.num_rows().max(1) as usize);
    let props = WriterProperties::builder()
        .set_compression(compression)
        .set_max_row_group_size(rows)
        .set_key_value_metadata(Some(footer))
        .build();
    let staged = path.with_extension("rewriting");
    let mut writer = ArrowWriter::try_new(File::create(&staged)?, schema.clone(), Some(props))
        .map_err(|e| parquet_err(path, e))?;
    for batch in builder.build().map_err(|e| parquet_err(path, e))? {
        let batch = batch.map_err(|e| parquet_err(path, e))?;
        let mut columns: Vec<ArrayRef> = Vec::with_capacity(batch.num_columns());
        for column in batch.columns() {
            let Some(cells) = cells(column) else {
                columns.push(column.clone());
                continue;
            };
            let rewritten = cells
                .into_iter()
                .map(|cell| cell.map(|s| rewrite.apply(s).unwrap_or_else(|| s.to_string())));
            columns.push(match column.data_type() {
                DataType::Utf8 => Arc::new(rewritten.collect::<StringArray>()),
                DataType::LargeUtf8 => Arc::new(rewritten.collect::<LargeStringArray>()),
                _ => Arc::new(rewritten.collect::<StringViewArray>()),
            });
        }
        let batch =
            RecordBatch::try_new(schema.clone(), columns).map_err(|e| parquet_err(path, e))?;
        writer.write(&batch).map_err(|e| parquet_err(path, e))?;
    }
    writer.close().map_err(|e| parquet_err(path, e))?;
    std::fs::rename(&staged, path)?;
    Ok(hits)
}

/// Rewrite one layer file in place: every string cell of a parquet file, the
/// text of any other file that is text. Returns how many cells (or, in a
/// text file, whether its text) changed; a file with nothing to replace is
/// not written.
pub fn rewrite_file(path: &Path, rewrite: &Rewrite<'_>) -> Result<u64> {
    if path.extension().is_some_and(|x| x == "parquet") {
        return rewrite_parquet(path, rewrite);
    }
    let Ok(text) = String::from_utf8(std::fs::read(path)?) else {
        return Ok(0);
    };
    match rewrite.apply(&text) {
        Some(_) if rewrite.refuse.is_some_and(|name| text.contains(name)) => {
            Err(rewrite.refusal(path))
        }
        Some(next) => {
            std::fs::write(path, next)?;
            Ok(1)
        }
        None => Ok(0),
    }
}

/// [`rewrite_file`] over every file under `dir`.
pub fn rewrite_tree(dir: &Path, rewrite: &Rewrite<'_>) -> Result<u64> {
    let mut changed = 0;
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        changed += if path.is_dir() {
            rewrite_tree(&path, rewrite)?
        } else {
            rewrite_file(&path, rewrite)?
        };
    }
    Ok(changed)
}

/// Refuse a document `publish` could not name from the source's root: one
/// whose `file://` path is outside every spelling of it, or whose own text
/// holds the root, which the layers would then carry.
pub fn check_document(doc_id: &str, text: &str, roots: &[String]) -> Result<()> {
    if roots.is_empty() {
        return Ok(());
    }
    let bounded = Rewrite {
        from: roots,
        to: SOURCE_ROOT,
        bounded: true,
        refuse: None,
    };
    if let Some(path) = doc_id.strip_prefix("file://") {
        let under = roots.iter().any(|r| {
            path.strip_prefix(r.as_str())
                .is_some_and(|rest| rest.starts_with('/'))
        });
        if !under {
            return Err(Error::InvalidInput(format!(
                "publish refused: document {doc_id} is not under the recipe's [acquire] root {}; \
                 the layers would carry its path as it is on this machine",
                roots[0]
            )));
        }
    }
    if bounded.finds(text) {
        return Err(Error::InvalidInput(format!(
            "publish refused: the text of document {doc_id} holds the recipe's [acquire] root \
             {}, which the layers would carry",
            roots[0]
        )));
    }
    Ok(())
}

/// Every document id of the documents layer under `root`. Only that column
/// is read: an install of a large package does not read its text for this.
fn each_document_id(root: &Path, mut f: impl FnMut(&str)) -> Result<()> {
    for shard in documents_shards(root)? {
        let builder = ParquetRecordBatchReaderBuilder::try_new(File::open(&shard)?)
            .map_err(|e| parquet_err(&shard, e))?;
        let mask = ProjectionMask::columns(builder.parquet_schema(), ["doc_id"]);
        let reader = builder
            .with_projection(mask)
            .build()
            .map_err(|e| parquet_err(&shard, e))?;
        for batch in reader {
            let batch = batch.map_err(|e| parquet_err(&shard, e))?;
            for column in batch.columns() {
                for id in cells(column).into_iter().flatten().flatten() {
                    f(id);
                }
            }
        }
    }
    Ok(())
}

/// Settle how a fetched and verified package's documents are named on this
/// machine, before the index is built from it. A package published from its
/// source's root is written with this machine's root when the source is
/// here (`recipe`'s `local_file` path exists and every document is under
/// it), in the files the manifest lists and no other, and is otherwise left
/// with its relative names. A package in the earlier form is never
/// rewritten: its absolute paths are reported.
pub fn settle(
    manifest: &serde_json::Value,
    staging: &Path,
    recipe: &Recipe,
) -> Result<DocumentPaths> {
    let entry = manifest.get(MANIFEST_KEY);
    let name = entry.and_then(|d| d.get("root")).and_then(|r| r.as_str());
    let Some(name) = name else {
        let mut first = None;
        each_document_id(staging, |id| {
            if first.is_none() && id.starts_with("file:///") {
                first = Some(id.to_string());
            }
        })?;
        return Ok(
            first.map_or(DocumentPaths::NotLocal, |first| DocumentPaths::Absolute {
                first,
            }),
        );
    };
    let relative = DocumentPaths::Relative {
        name: name.to_string(),
    };
    let prefix = format!("file://{name}/");
    let mut documents: Vec<String> = Vec::new();
    each_document_id(staging, |id| {
        if let Some(rest) = id.strip_prefix(&prefix) {
            let file = rest.split('#').next().unwrap_or(rest);
            if !documents.iter().any(|d| d == file) {
                documents.push(file.to_string());
            }
        }
    })?;
    let here = local_root(recipe).filter(|root| documents.iter().all(|d| root.join(d).exists()));
    let Some(root) = here.as_deref().and_then(Path::to_str) else {
        return Ok(relative);
    };
    let root = root.trim_end_matches('/').to_string();
    // Only a file the manifest both lists and names here is written: the
    // name stands for the root in those and in no other.
    let listed: Vec<&str> = manifest["files"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| f["path"].as_str())
        .collect();
    let rewrite = Rewrite {
        from: &[name.to_string()],
        to: &root,
        bounded: false,
        refuse: None,
    };
    for file in entry
        .and_then(|d| d.get("files"))
        .and_then(|f| f.as_array())
        .into_iter()
        .flatten()
        .filter_map(|f| f.as_str())
    {
        if !listed.contains(&file) {
            return Err(Error::InvalidInput(format!(
                "install refused: the manifest's {MANIFEST_KEY} names {file}, which is not one \
                 of its files"
            )));
        }
        rewrite_file(&staging.join(file), &rewrite)?;
    }
    Ok(DocumentPaths::Here { root })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounded<'a>(from: &'a [String]) -> Rewrite<'a> {
        Rewrite {
            from,
            to: SOURCE_ROOT,
            bounded: true,
            refuse: Some(SOURCE_ROOT),
        }
    }

    #[test]
    fn a_root_is_replaced_where_a_path_goes_on_and_nowhere_else() {
        let roots = vec!["/private/tmp/x".to_string(), "/tmp/x".to_string()];
        let r = bounded(&roots);
        assert_eq!(
            r.apply("file:///private/tmp/x/a.md#ordinal=3").as_deref(),
            Some("file://{source}/a.md#ordinal=3")
        );
        assert_eq!(
            r.apply(r#"{"p":"/tmp/x","q":"/tmp/x/b"}"#).as_deref(),
            Some(r#"{"p":"{source}","q":"{source}/b"}"#)
        );
        assert_eq!(r.apply("/tmp/x").as_deref(), Some("{source}"));
        // Another folder that starts with the same letters is not the root.
        assert_eq!(r.apply("/tmp/xylophone/a.md"), None);
        assert_eq!(r.apply("nothing here"), None);
    }

    #[test]
    fn a_document_outside_the_root_or_naming_it_is_refused_by_name() {
        let roots = vec!["/home/ana/notes".to_string()];
        assert!(check_document("file:///home/ana/notes/a.md#ordinal=0", "words", &roots).is_ok());
        assert!(check_document("https://example.org/a", "words", &roots).is_ok());
        let outside = check_document("file:///home/ana/other/b.md", "words", &roots)
            .unwrap_err()
            .to_string();
        assert!(
            outside.contains("document file:///home/ana/other/b.md is not under"),
            "{outside}"
        );
        let named = check_document(
            "file:///home/ana/notes/a.md",
            "see /home/ana/notes/b.md",
            &roots,
        )
        .unwrap_err()
        .to_string();
        assert!(
            named.contains("the text of document file:///home/ana/notes/a.md"),
            "{named}"
        );
        // No local root: nothing is asked of the documents.
        assert!(check_document("file:///anywhere/b.md", "/anywhere", &[]).is_ok());
    }

    #[test]
    fn a_file_that_holds_both_the_root_and_its_published_name_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let roots = vec!["/home/ana/notes".to_string()];
        let file = dir.path().join("a.json");
        std::fs::write(&file, r#"{"doc":"file:///home/ana/notes/a.md"}"#).unwrap();
        assert_eq!(rewrite_file(&file, &bounded(&roots)).unwrap(), 1);
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            r#"{"doc":"file://{source}/a.md"}"#
        );
        // It holds the name now and no root: nothing to write, left alone.
        assert_eq!(rewrite_file(&file, &bounded(&roots)).unwrap(), 0);
        // The name and the root in one file: an install could not tell which
        // `{source}` was the root.
        std::fs::write(
            &file,
            r#"{"doc":"file:///home/ana/notes/a.md","t":"{source}"}"#,
        )
        .unwrap();
        let both = rewrite_file(&file, &bounded(&roots))
            .unwrap_err()
            .to_string();
        assert!(both.contains("already holds `{source}`"), "{both}");
    }

    #[test]
    fn the_root_is_published_under_a_name_no_document_holds() {
        let mut name = RootName::default();
        name.see("plain words");
        assert_eq!(name.choose().unwrap(), "{source}");
        name.see("a template: format!(\"{source}\")");
        assert_eq!(name.choose().unwrap(), "{source-2}");
        name.see("and {source-2}, and {source-4}");
        assert_eq!(name.choose().unwrap(), "{source-3}");
    }
}
