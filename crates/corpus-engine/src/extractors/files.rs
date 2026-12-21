// SPDX-License-Identifier: AGPL-3.0-or-later
//! `[extract] type = "files"`: a folder of a person's own files, each read by
//! the reader for its kind (decided 2026-12-20 under the maintainer's
//! approval).
//!
//! Why it exists: a recipe has one `[extract]`, and each reader that takes a
//! folder keeps one kind of it. `plaintext` keeps `.txt`, `markdown` the `.md`
//! files at the top level, `custom`/`pdf` the `.pdf`, and each passes over
//! every other file without a word. On a folder of two `letter.txt` and two
//! `report.pdf` in different subfolders, an install printed "2 documents, 0
//! failed, 0 skipped" and stored both letters as one document named `letter`
//! (their ids were the file stem). So a folder of mixed notes could not be
//! read whole, and what was not read was never said.
//!
//! What this does, with no reader of its own:
//!
//! - [`survey`] walks the folder and every folder inside it, each folder's
//!   entries in name order, so two runs read the same files in the same order.
//!   Each file is of a [`Kind`] by its extension, or is listed with the
//!   reason it is not read. A folder whose name starts with a dot (`.git`,
//!   `.obsidian`) is not opened and a symbolic link is not followed; each is
//!   listed too.
//! - Each file of a kind goes to the existing reader for it, given the file's
//!   own path: `markdown` (one part per heading), `plaintext` (the file
//!   whole), and the `pdf` reader the host registered (one document, its
//!   pages located). Each of the three reads a path that is a file whatever
//!   its extension, so none is changed.
//! - Every document is named by its file's path relative to the folder
//!   (`sub/letter.txt`), and carries no url, so that path is its id in the
//!   index (the install names a document by its url, else its source id).
//!   Two files of one name in different folders are two documents, and a
//!   file's parts come one after another, which `update` needs to match them
//!   to the parts it stored (`update/from_source.rs`).
//! - Every file not read, and every file a reader made no document of (an
//!   empty file, a PDF with no text in it), is counted in the ingest's skip
//!   tally by reason, so the install says what it did not read.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use super::custom_file::CustomFileExtractor;
use super::plaintext::PlaintextExtractor;
use super::{ExtractedDoc, Extractor, SkipTally};
use crate::engine::CustomExtractorFn;
use crate::error::{Error, Result};

/// The custom-extractor kind a host registers its PDF reader under.
pub const PDF_KIND: &str = "pdf";

/// A kind of file `files` reads, known by the file's extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    /// `.md`, `.markdown`: one part per heading.
    Markdown,
    /// `.txt`, `.text`: the file whole.
    Text,
    /// `.pdf`: one document, its pages located.
    Pdf,
}

impl Kind {
    /// Every kind, in the order a report lists them.
    pub const ALL: [Kind; 3] = [Kind::Markdown, Kind::Text, Kind::Pdf];

    /// The extensions of this kind, lower case, without the dot.
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Kind::Markdown => &["md", "markdown"],
            Kind::Text => &["txt", "text"],
            Kind::Pdf => &["pdf"],
        }
    }

    /// The kind's name in plain words.
    pub fn label(self) -> &'static str {
        match self {
            Kind::Markdown => "markdown",
            Kind::Text => "text",
            Kind::Pdf => "PDF",
        }
    }

    /// The kind of a file with this extension (any case), if `files` reads it.
    pub fn of_extension(extension: &str) -> Option<Kind> {
        let lower = extension.to_ascii_lowercase();
        Kind::ALL
            .into_iter()
            .find(|k| k.extensions().contains(&lower.as_str()))
    }
}

/// A file `files` reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// The file on disk.
    pub path: PathBuf,
    /// Its path relative to the folder, `/` between its parts: its
    /// document's name.
    pub name: String,
    pub kind: Kind,
}

/// Why a file or folder is not read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unread {
    /// A file whose extension is of no kind `files` reads (lower case,
    /// without the dot).
    OtherKind(String),
    /// A file with no extension, so of no kind.
    NoExtension,
    /// A folder whose name starts with a dot: not opened.
    HiddenFolder,
    /// A symbolic link: not followed, so nothing outside the folder is read
    /// and a link back into it cannot loop.
    Link,
    /// A folder that could not be opened, or an entry that could not be
    /// looked at, with the system's reason.
    Unopened(String),
}

impl Unread {
    /// The reason in plain words, for a line that names the file.
    pub fn reason(&self) -> String {
        match self {
            Unread::OtherKind(ext) => format!("no reader for .{ext} files"),
            Unread::NoExtension => "no extension, so its kind is unknown".to_string(),
            Unread::HiddenFolder => {
                "a hidden folder (its name starts with a dot), not opened".to_string()
            }
            Unread::Link => "a symbolic link, not followed".to_string(),
            Unread::Unopened(e) => format!("could not be opened: {e}"),
        }
    }

    /// The reason as the skip tally words it: read after a count.
    fn tally(&self) -> String {
        match self {
            Unread::OtherKind(ext) => format!(".{ext} file(s), a kind `files` does not read"),
            Unread::NoExtension => "file(s) with no extension, so of no kind".to_string(),
            Unread::HiddenFolder => "hidden folder(s) (name starts with a dot), not opened".into(),
            Unread::Link => "symbolic link(s), not followed".to_string(),
            Unread::Unopened(_) => "folder(s) or entries that could not be opened".to_string(),
        }
    }
}

/// What [`survey`] found: the files `files` reads, in the order it reads
/// them, and everything it does not, each named relative to the folder.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Survey {
    pub read: Vec<Found>,
    pub unread: Vec<(String, Unread)>,
}

/// Walk `root` as the `files` extractor does. `root` may be one file, which
/// is then named by its file name. Only the root itself failing to open is
/// an error; anything inside that cannot be opened is listed in `unread`.
pub fn survey(root: &Path) -> Result<Survey> {
    let mut out = Survey::default();
    if root.is_file() {
        let name = root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        place(root.to_path_buf(), name, &mut out);
        return Ok(out);
    }
    let entries = sorted_entries(root)
        .map_err(|e| Error::Extraction(format!("files: opening {}: {e}", root.display())))?;
    walk(entries, "", &mut out);
    Ok(out)
}

/// A folder's entries in name order, so a walk is the same on every run.
fn sorted_entries(dir: &Path) -> std::io::Result<Vec<std::io::Result<std::fs::DirEntry>>> {
    let mut entries: Vec<_> = std::fs::read_dir(dir)?.collect();
    entries.sort_by_key(|e| e.as_ref().ok().map(std::fs::DirEntry::file_name));
    Ok(entries)
}

fn walk(entries: Vec<std::io::Result<std::fs::DirEntry>>, prefix: &str, out: &mut Survey) {
    for entry in entries {
        let entry = match entry {
            Ok(e) => e,
            Err(e) => {
                let at = if prefix.is_empty() { "." } else { prefix };
                out.unread
                    .push((at.to_string(), Unread::Unopened(e.to_string())));
                continue;
            }
        };
        let file_name = entry.file_name().to_string_lossy().into_owned();
        let name = format!("{prefix}{file_name}");
        // The entry's own type, which does not follow a link.
        let file_type = match entry.file_type() {
            Ok(t) => t,
            Err(e) => {
                out.unread.push((name, Unread::Unopened(e.to_string())));
                continue;
            }
        };
        if file_type.is_symlink() {
            out.unread.push((name, Unread::Link));
        } else if file_type.is_dir() {
            if file_name.starts_with('.') {
                out.unread.push((name, Unread::HiddenFolder));
                continue;
            }
            match sorted_entries(&entry.path()) {
                Ok(inner) => walk(inner, &format!("{name}/"), out),
                Err(e) => out.unread.push((name, Unread::Unopened(e.to_string()))),
            }
        } else if file_type.is_file() {
            place(entry.path(), name, out);
        } else {
            // A pipe, a socket, a device: reading one can wait for ever.
            out.unread
                .push((name, Unread::Unopened("not a regular file".to_string())));
        }
    }
}

/// List one file as read, by its extension's kind, or as unread.
fn place(path: PathBuf, name: String, out: &mut Survey) {
    match path.extension().and_then(|e| e.to_str()) {
        Some(ext) => match Kind::of_extension(ext) {
            Some(kind) => out.read.push(Found { path, name, kind }),
            None => out
                .unread
                .push((name, Unread::OtherKind(ext.to_ascii_lowercase()))),
        },
        None => out.unread.push((name, Unread::NoExtension)),
    }
}

/// The `files` extractor: each file to the reader for its kind.
pub struct FilesExtractor {
    /// The host's `pdf` reader, when it registered one. Without it a `.pdf`
    /// file is counted as not read, saying so.
    pub pdf: Option<CustomExtractorFn>,
}

impl FilesExtractor {
    /// One file's documents from the reader for its kind, each named `name`.
    /// A file its reader makes no document of is counted in `skips`.
    fn read(&self, found: &Found, skips: &SkipTally) -> Vec<Result<ExtractedDoc>> {
        let reader: Box<dyn Extractor> = match found.kind {
            #[cfg(feature = "markdown")]
            Kind::Markdown => Box::new(super::markdown::MarkdownExtractor::new()),
            #[cfg(not(feature = "markdown"))]
            Kind::Markdown => {
                skips
                    .add("markdown file(s): corpus-engine is built without its `markdown` feature");
                return Vec::new();
            }
            Kind::Text => Box::new(PlaintextExtractor::new(None, None)),
            Kind::Pdf => match &self.pdf {
                Some(extractor) => Box::new(CustomFileExtractor {
                    extension: PDF_KIND.to_string(),
                    kind: PDF_KIND.to_string(),
                    extractor: extractor.clone(),
                }),
                None => {
                    skips.add("PDF file(s): this host registered no `pdf` reader");
                    return Vec::new();
                }
            },
        };
        let docs = match reader.extract(&found.path) {
            Ok(docs) => docs,
            Err(e) => return vec![Err(e.of_source(&found.name))],
        };
        let docs: Vec<Result<ExtractedDoc>> = docs
            .map(|doc| match doc {
                Ok(mut doc) => {
                    // The file's path in the folder is the document's name.
                    // No url: the install names a document by its url first,
                    // and markdown's is the file's absolute path.
                    doc.source_id = found.name.clone();
                    doc.url = None;
                    // `source_file` marks a shard of a multi-file dump for
                    // the resume manifest, by file name alone: two files of
                    // one name would be one shard.
                    doc.source_file = None;
                    Ok(doc)
                }
                Err(e) => Err(e.of_source(&found.name)),
            })
            .collect();
        if docs.is_empty() {
            // Each reader returns nothing for a file with no text: an empty
            // or blank file, or a PDF whose pages hold only pictures.
            skips.add(match found.kind {
                Kind::Pdf => {
                    "PDF file(s) with no text in them (a scan has none; this build does not OCR)"
                }
                Kind::Markdown | Kind::Text => "empty file(s)",
            });
        }
        docs
    }
}

impl Extractor for FilesExtractor {
    fn extract(
        &self,
        source_path: &Path,
    ) -> Result<Box<dyn Iterator<Item = Result<ExtractedDoc>> + Send>> {
        self.extract_counted(source_path, &SkipTally::default())
    }

    fn extract_counted(
        &self,
        source_path: &Path,
        skips: &SkipTally,
    ) -> Result<Box<dyn Iterator<Item = Result<ExtractedDoc>> + Send>> {
        let survey = survey(source_path)?;
        for (_, why) in &survey.unread {
            skips.add(why.tally());
        }
        // One file, and of no kind: an error that names it, where a folder's
        // such file is a counted skip. The reindex of one document reaches
        // every extractor with one temporary file (`engine/reindex.rs`).
        if source_path.is_file() && survey.read.is_empty() {
            let why = survey
                .unread
                .first()
                .map_or_else(String::new, |(_, why)| why.reason());
            return Err(Error::Extraction(format!(
                "files: {} is not read: {why}. `files` reads a folder, each file by its \
                 extension ({})",
                source_path.display(),
                kinds_read()
            )));
        }
        Ok(Box::new(FilesIterator {
            files: survey.read.into(),
            ready: VecDeque::new(),
            extractor: FilesExtractor {
                pdf: self.pdf.clone(),
            },
            skips: skips.clone(),
        }))
    }
}

/// The extensions `files` reads, for a message: `.md, .markdown, .txt, ...`.
pub fn kinds_read() -> String {
    Kind::ALL
        .iter()
        .flat_map(|k| k.extensions())
        .map(|e| format!(".{e}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// A file at a time: a folder of many files is never held whole.
struct FilesIterator {
    files: VecDeque<Found>,
    ready: VecDeque<Result<ExtractedDoc>>,
    extractor: FilesExtractor,
    skips: SkipTally,
}

impl Iterator for FilesIterator {
    type Item = Result<ExtractedDoc>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if let Some(doc) = self.ready.pop_front() {
                return Some(doc);
            }
            let found = self.files.pop_front()?;
            self.ready = self.extractor.read(&found, &self.skips).into();
        }
    }
}

#[cfg(test)]
#[path = "files_tests.rs"]
mod tests;
