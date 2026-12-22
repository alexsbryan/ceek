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
//! What this does:
//!
//! - [`survey`] walks the folder and every folder inside it, each folder's
//!   entries in name order, so two runs read the same files in the same order.
//!   Each file is of a [`Kind`] by its extension; one whose name says nothing
//!   (`Makefile`, `LICENSE`, `backup.service.old`) is read as plain text when
//!   that is what it holds; any other is listed with the reason it is not
//!   read. A folder whose name starts with a dot (`.git`,
//!   `.obsidian`) or that a program fills (`node_modules`, a build's output)
//!   is not opened and a symbolic link is not followed; each is listed too.
//! - Each file of a kind goes to the reader for it: `markdown` (one part per
//!   heading), `plaintext` (the file whole; source code too), the `pdf` reader
//!   the host registered (one document, its pages located), `email` (a
//!   document a message), and since 2026-12-21 Word, PowerPoint and Excel
//!   files (`office`), CSV files (`tables`) and saved web pages (`web_page`).
//!   Each reads a path that is a file whatever its extension. Since
//!   2026-12-22 a sound or video file goes to the `media` reader the host
//!   registered, which hears its speech (the engine calls no model itself);
//!   without one, each is counted as not read, saying so.
//! - Every document is named by its file's path relative to the folder
//!   (`sub/letter.txt`), and carries no url, so that path is its id in the
//!   index (the install names a document by its url, else its source id).
//!   Two files of one name in different folders are two documents, and a
//!   file's parts come one after another, which `update` needs to match them
//!   to the parts it stored (`update/from_source.rs`).
//! - Every file not read, and every file a reader made no document of (an
//!   empty file, a PDF with no text in it), is counted in the ingest's skip
//!   tally by reason, so the install says what it did not read.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};

use super::custom_file::CustomFileExtractor;
use super::email_rfc5322::{EmailExtractor, EmailExtractorConfig};
use super::plaintext::PlaintextExtractor;
use super::{office, tables, web_page};
use super::{DocSource, ExtractedDoc, Extractor, SkipTally};
use crate::engine::CustomExtractorFn;
use crate::error::{Error, Result};

/// The custom-extractor kind a host registers its PDF reader under.
pub const PDF_KIND: &str = "pdf";

/// The custom-extractor kind a host registers its reader of sound and video
/// files under: it gives the file's speech as text.
pub const MEDIA_KIND: &str = "media";

/// A kind of file `files` reads, known by the file's extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    /// `.md`, `.markdown`: one part per heading.
    Markdown,
    /// `.txt`, `.text`: the file whole.
    Text,
    /// `.pdf`: one document, its pages located.
    Pdf,
    /// `.docx`: one document (`office/word.rs`).
    Word,
    /// `.pptx`: one document, its slides located as pages
    /// (`office/slides.rs`).
    Slides,
    /// `.xlsx`, `.xlsm`: a part a sheet (`office/sheet.rs`).
    Sheet,
    /// `.csv`, `.tsv`: one document, a line a row.
    Table,
    /// `.html`, `.htm`, `.xhtml`: one document (`web_page.rs`).
    WebPage,
    /// `.eml`, `.mbox`: a document a message, as the `email` extractor reads
    /// it.
    Mail,
    /// Source code, configuration and other plain text: the file whole. By
    /// its extension, or by what it holds when its name says nothing.
    Source,
    /// Sound and video (`.mp3`, `.mp4`, `.webm`, ...): one document, the
    /// speech the host's `media` reader heard in it.
    Media,
}

impl Kind {
    /// Every kind, in the order a report lists them.
    pub const ALL: [Kind; 11] = [
        Kind::Markdown,
        Kind::Text,
        Kind::Pdf,
        Kind::Word,
        Kind::Slides,
        Kind::Sheet,
        Kind::Table,
        Kind::WebPage,
        Kind::Mail,
        Kind::Source,
        Kind::Media,
    ];

    /// The extensions of this kind, lower case, without the dot.
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Kind::Markdown => &["md", "markdown"],
            Kind::Text => &["txt", "text"],
            Kind::Pdf => &["pdf"],
            Kind::Word => &["docx"],
            Kind::Slides => &["pptx"],
            Kind::Sheet => &["xlsx", "xlsm"],
            Kind::Table => &["csv", "tsv"],
            Kind::WebPage => &["html", "htm", "xhtml"],
            Kind::Mail => &["eml", "mbox"],
            Kind::Source => &[
                // Written to be read.
                "rst", "adoc", "org", "tex", "bib", "log", "srt", "vtt",
                // Settings and data a person may have written.
                "yaml", "yml", "toml", "ini", "cfg", "conf", "json", "jsonl", "xml",
                // Programs.
                "bash", "bat", "c", "cc", "clj", "cpp", "cs", "css", "dart", "erl", "ex", "exs",
                "fish", "go", "h", "hpp", "hs", "java", "jl", "js", "jsx", "kt", "lua", "m", "ml",
                "nix", "php", "pl", "proto", "ps1", "py", "r", "rb", "rs", "scala", "sh", "sql",
                "swift", "tf", "ts", "tsx", "vue", "zig", "zsh",
            ],
            // `.ts` is TypeScript above, so an MPEG transport stream is not
            // known by its extension.
            Kind::Media => &[
                // Sound.
                "mp3", "m4a", "aac", "wav", "flac", "ogg", "oga", "opus", "wma", "aif", "aiff",
                "amr", "caf", // Video.
                "mp4", "m4v", "mkv", "webm", "mov", "avi", "wmv", "flv", "mpg", "mpeg", "3gp",
                "ogv",
            ],
        }
    }

    /// The kind's name in plain words.
    pub fn label(self) -> &'static str {
        match self {
            Kind::Markdown => "markdown",
            Kind::Text => "text",
            Kind::Pdf => "PDF",
            Kind::Word => "Word",
            Kind::Slides => "PowerPoint",
            Kind::Sheet => "Excel",
            Kind::Table => "table",
            Kind::WebPage => "web page",
            Kind::Mail => "mail",
            Kind::Source => "code and settings",
            Kind::Media => "sound and video",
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
    /// A file with no extension that is not plain text, so of no kind.
    NoExtension,
    /// A file whose name starts with a dot: a program's settings, often with
    /// a password in them.
    HiddenFile,
    /// A private key: text, and nothing to put in an index or before a model.
    PrivateKey,
    /// A folder whose name starts with a dot: not opened.
    HiddenFolder,
    /// A folder a program fills (installed packages, build output, caches), not
    /// a person: not opened.
    MadeByAProgram,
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
            Unread::HiddenFile => "a hidden file (its name starts with a dot)".to_string(),
            Unread::PrivateKey => "a private key, left out".to_string(),
            Unread::HiddenFolder => {
                "a hidden folder (its name starts with a dot), not opened".to_string()
            }
            Unread::MadeByAProgram => {
                "a folder a program fills (packages, build output, a cache), not opened".to_string()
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
            Unread::HiddenFile => "hidden file(s) (name starts with a dot)".to_string(),
            Unread::PrivateKey => "private key(s), left out".to_string(),
            Unread::HiddenFolder => "hidden folder(s) (name starts with a dot), not opened".into(),
            Unread::MadeByAProgram => {
                "folder(s) a program fills (packages, build output, a cache), not opened".into()
            }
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
        // By its extension alone: the engine's reindex of one document hands
        // over a temporary file whose name says nothing about it.
        match kind_by_name(root) {
            Some(kind) => out.read.push(Found {
                path: root.to_path_buf(),
                name,
                kind,
            }),
            None => out.unread.push((name, of_no_kind(root))),
        }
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
            if made_by_a_program(&entry.path(), &file_name) {
                out.unread.push((name, Unread::MadeByAProgram));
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

/// Whether a program fills this folder: one of two names nothing else uses, or
/// a folder that says so itself, by the marks cargo and other build tools
/// (`CACHEDIR.TAG`, bford.info/cachedir) and Python (`pyvenv.cfg`) leave.
fn made_by_a_program(path: &Path, name: &str) -> bool {
    matches!(name, "node_modules" | "__pycache__")
        || path.join("CACHEDIR.TAG").is_file()
        || path.join("pyvenv.cfg").is_file()
}

/// List one file as read, by its extension's kind or by being plain text, or
/// as unread.
fn place(path: PathBuf, name: String, out: &mut Survey) {
    let hidden = path
        .file_name()
        .is_some_and(|n| n.to_string_lossy().starts_with('.'));
    let kind = match kind_by_name(&path) {
        Some(kind) => Ok(kind),
        None if hidden => Err(Unread::HiddenFile),
        None => by_content(&path),
    };
    match kind {
        Ok(kind) => out.read.push(Found { path, name, kind }),
        Err(why) => out.unread.push((name, why)),
    }
}

fn kind_by_name(path: &Path) -> Option<Kind> {
    path.extension()
        .and_then(|e| e.to_str())
        .and_then(Kind::of_extension)
}

fn of_no_kind(path: &Path) -> Unread {
    match path.extension() {
        Some(ext) => Unread::OtherKind(ext.to_string_lossy().to_ascii_lowercase()),
        None => Unread::NoExtension,
    }
}

/// Never read as plain text, whatever the bytes: pictures; formats whose
/// bytes are text and whose words are not in reading order in them; and what
/// a program writes for itself.
const NOT_FOR_READING: [&str; 16] = [
    "jpg", "jpeg", "png", "gif", "webp", "heic", "tif", "tiff", "bmp", "svg", "rtf", "ps", "eps",
    "ipynb", "map", "lock",
];
/// Bytes looked at to say what a file holds.
const HEAD: u64 = 8 * 1024;
/// A file of no known kind longer than this is a program's data, not
/// something a person wrote.
const LONGEST_UNNAMED: u64 = 4 * 1024 * 1024;

/// The kind of a file whose name says nothing: [`Kind::Source`] when its head
/// is plain text.
fn by_content(path: &Path) -> std::result::Result<Kind, Unread> {
    use std::io::Read;
    let no_kind = of_no_kind(path);
    if matches!(&no_kind, Unread::OtherKind(e) if NOT_FOR_READING.contains(&e.as_str())) {
        return Err(no_kind);
    }
    let unopened = |e: std::io::Error| Unread::Unopened(e.to_string());
    let file = std::fs::File::open(path).map_err(unopened)?;
    let long = file.metadata().map_err(unopened)?.len();
    let mut head = Vec::new();
    file.take(HEAD).read_to_end(&mut head).map_err(unopened)?;
    let text = match std::str::from_utf8(&head) {
        Ok(t) => t,
        // The head may end inside a character.
        Err(e) if e.error_len().is_none() => {
            std::str::from_utf8(&head[..e.valid_up_to()]).unwrap_or_default()
        }
        Err(_) => return Err(no_kind),
    };
    let printed = |c: char| !c.is_control() || matches!(c, '\n' | '\r' | '\t' | '\x0c');
    if text.trim().is_empty() || long > LONGEST_UNNAMED || !text.chars().all(printed) {
        return Err(no_kind);
    }
    if text.contains("PRIVATE KEY-----") {
        return Err(Unread::PrivateKey);
    }
    Ok(Kind::Source)
}

/// The `files` extractor: each file to the reader for its kind.
pub struct FilesExtractor {
    /// The host's `pdf` reader, when it registered one. Without it a `.pdf`
    /// file is counted as not read, saying so.
    pub pdf: Option<CustomExtractorFn>,
    /// The host's `media` reader, likewise for a sound or video file.
    pub media: Option<CustomExtractorFn>,
}

/// One file's documents, as its reader hands them on.
type Docs = Box<dyn Iterator<Item = Result<ExtractedDoc>> + Send>;

impl FilesExtractor {
    /// One file's documents from the reader for its kind, not yet named.
    /// `None` when this build or host has no reader for it, counted.
    fn read(&self, found: &Found, skips: &SkipTally) -> Result<Option<Docs>> {
        let path = found.path.as_path();
        let whole = |text: String| one(path, None, text, None);
        Ok(Some(match found.kind {
            #[cfg(feature = "markdown")]
            Kind::Markdown => super::markdown::MarkdownExtractor::new().extract(path)?,
            #[cfg(not(feature = "markdown"))]
            Kind::Markdown => {
                skips
                    .add("markdown file(s): corpus-engine is built without its `markdown` feature");
                return Ok(None);
            }
            Kind::Text | Kind::Source => PlaintextExtractor::new(None, None).extract(path)?,
            Kind::Pdf => match &self.pdf {
                Some(extractor) => CustomFileExtractor {
                    extension: PDF_KIND.to_string(),
                    kind: PDF_KIND.to_string(),
                    extractor: extractor.clone(),
                }
                .extract(path)?,
                None => {
                    skips.add("PDF file(s): this host registered no `pdf` reader");
                    return Ok(None);
                }
            },
            Kind::Word => whole(office::word::text(path)?),
            Kind::Slides => {
                let slides = office::slides::slides(path)?;
                if slides.iter().all(String::is_empty) {
                    return Ok(Some(Box::new(std::iter::empty())));
                }
                // A form feed between them, as between a PDF's pages: a
                // quote from a slide then says which.
                let (text, metadata) = super::custom_file::paged(slides.join("\x0c"));
                one(path, None, text, metadata)
            }
            Kind::Sheet => {
                let sheets = office::sheet::sheets(path)?;
                let docs: Vec<_> = sheets
                    .into_iter()
                    .map(|(name, text)| {
                        let title = format!("{}: {name}", stem(path));
                        let about = serde_json::json!({ "sheet": name });
                        doc(path, title, format!("Sheet: {name}\n{text}"), Some(about))
                    })
                    .map(Ok)
                    .collect();
                Box::new(docs.into_iter())
            }
            Kind::Table => {
                let (text, encoding) = web_page::decoded(&bytes(path)?);
                one(path, None, table(path, &text)?, read_as(encoding))
            }
            Kind::WebPage => {
                let (html, encoding) = web_page::decoded(&bytes(path)?);
                let (title, text) = web_page::read(&html);
                one(path, title, text, read_as(encoding))
            }
            Kind::Mail => EmailExtractor::new(EmailExtractorConfig::default()).extract(path)?,
            Kind::Media => match &self.media {
                Some(extractor) => {
                    let text = extractor(path)?;
                    if text.trim().is_empty() {
                        return Ok(Some(Box::new(std::iter::empty())));
                    }
                    whole(text)
                }
                None => {
                    skips.add("sound and video file(s): this host registered no `media` reader");
                    return Ok(None);
                }
            },
        }))
    }
}

fn bytes(path: &Path) -> Result<Vec<u8>> {
    std::fs::read(path).map_err(|e| Error::Extraction(e.to_string()))
}

fn stem(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The encoding a file was read as, when it was not Unicode: said, since a
/// wrong one gives wrong letters.
fn read_as(encoding: Option<&str>) -> Option<serde_json::Value> {
    encoding.map(|e| serde_json::json!({ "read_as_encoding": e }))
}

fn doc(
    path: &Path,
    title: String,
    content: String,
    metadata: Option<serde_json::Value>,
) -> ExtractedDoc {
    ExtractedDoc {
        title: Some(title),
        content,
        url: None,
        source_id: String::new(),
        metadata,
        source_file: None,
        embed_text: None,
        source: DocSource::File(path.to_path_buf()),
    }
}

/// A file read as one document, or as none when it has no text.
fn one(
    path: &Path,
    title: Option<String>,
    text: String,
    metadata: Option<serde_json::Value>,
) -> Docs {
    let some = (!text.trim().is_empty())
        .then(|| doc(path, title.unwrap_or_else(|| stem(path)), text, metadata));
    Box::new(some.into_iter().map(Ok))
}

/// A CSV or TSV file's rows as text. A `.csv` is cut at whichever of `,`,
/// `;` and tab its first line holds most of: Excel writes `;` where the
/// comma is the decimal mark.
fn table(path: &Path, text: &str) -> Result<String> {
    let first = text.lines().next().unwrap_or_default();
    let tsv = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("tsv"));
    let count = |d: u8| first.bytes().filter(|b| *b == d).count();
    let delimiter = if tsv {
        b'\t'
    } else {
        [b'\t', b';', b',']
            .into_iter()
            .max_by_key(|d| count(*d))
            .unwrap_or(b',')
    };
    let rows = ::csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .delimiter(delimiter)
        .from_reader(text.as_bytes())
        .records()
        .map(|r| {
            r.map(|r| r.iter().map(office::one_line).collect())
                .map_err(|e| Error::Extraction(e.to_string()))
        })
        .collect::<Result<Vec<Vec<String>>>>()?;
    Ok(tables::lines(&rows, tables::header_of(&rows)))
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
            reading: None,
            extractor: FilesExtractor {
                pdf: self.pdf.clone(),
                media: self.media.clone(),
            },
            skips: skips.clone(),
        }))
    }
}

/// The extensions `files` reads, for a message: `.md, .markdown, .txt, ...`.
/// The dozens of code and settings files are named as what they are.
pub fn kinds_read() -> String {
    let named: Vec<String> = Kind::ALL
        .iter()
        .filter(|k| **k != Kind::Source)
        .flat_map(|k| k.extensions())
        .map(|e| format!(".{e}"))
        .collect();
    format!(
        "{}, and source code, settings and other plain text",
        named.join(", ")
    )
}

/// A file at a time, and a mailbox a message at a time: neither a folder of
/// many files nor a mailbox of many gigabytes is held whole.
struct FilesIterator {
    files: VecDeque<Found>,
    reading: Option<Reading>,
    extractor: FilesExtractor,
    skips: SkipTally,
}

/// The file being read.
struct Reading {
    found: Found,
    docs: Docs,
    /// Whether it gave a document or an error yet.
    gave: bool,
    /// What the mail reader calls its first message.
    first: Option<String>,
    /// The names its messages have taken, and how many times.
    names: HashMap<String, usize>,
}

impl Reading {
    /// Name a document by its file's path in the folder.
    fn name(&mut self, doc: &mut ExtractedDoc, skips: &SkipTally) {
        // No url: the install names a document by its url first, and
        // markdown's is the file's absolute path.
        doc.url = None;
        // `source_file` marks a shard of a multi-file dump for the resume
        // manifest, by file name alone: two files of one name would be one
        // shard.
        doc.source_file = None;
        if self.found.kind != Kind::Mail {
            doc.source_id = self.found.name.clone();
            return;
        }
        // An `.eml` file is one message, named as any file is. A mailbox's
        // messages, and those a message quotes, are each `<file>#<its id>`:
        // under the file's name alone they would be the parts of one
        // document. What the reader wrote of one message inside another is
        // renamed with it.
        if self.first.is_none() {
            self.first = Some(doc.source_id.clone());
        }
        if let Some(about) = doc.metadata.as_mut() {
            for _ in about["attachments"].as_array().into_iter().flatten() {
                skips.add("attachment(s) in mail: listed with the message, not read");
            }
            if let Some(carrier) = about["embedded_in"].as_str() {
                about["embedded_in"] = self.message(carrier).into();
            }
            let segments = about.get_mut("segments").and_then(|s| s.as_array_mut());
            for segment in segments.into_iter().flatten() {
                if let Some(message) = segment["message"].as_str() {
                    segment["message"] = self.message(message).into();
                }
            }
        }
        let name = self.message(&doc.source_id);
        let times = self.names.entry(name.clone()).or_insert(0);
        *times += 1;
        doc.source_id = match *times {
            1 => name,
            // One message kept twice in a mailbox, as Gmail exports do.
            n => format!("{name}~{n}"),
        };
    }

    /// The name of the message the mail reader calls `id`.
    fn message(&self, id: &str) -> String {
        let file = &self.found.name;
        let mailbox = file.to_ascii_lowercase().ends_with(".mbox");
        if !mailbox && self.first.as_deref() == Some(id) {
            file.clone()
        } else {
            format!("{file}#{id}")
        }
    }

    /// Why a file gave no document: each reader gives none for a file with
    /// no text.
    fn nothing(&self) -> &'static str {
        match self.found.kind {
            Kind::Pdf => {
                "PDF file(s) with no text in them (a scan has none; this build does not OCR)"
            }
            Kind::Markdown | Kind::Text | Kind::Source => "empty file(s)",
            Kind::Word | Kind::Slides | Kind::Sheet => "Office file(s) with no text in them",
            Kind::Table | Kind::WebPage | Kind::Mail => "file(s) with no text in them",
            Kind::Media => "sound and video file(s) in which no speech was heard",
        }
    }
}

impl Iterator for FilesIterator {
    type Item = Result<ExtractedDoc>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if let Some(reading) = self.reading.as_mut() {
                match reading.docs.next() {
                    Some(Ok(mut doc)) => {
                        reading.gave = true;
                        reading.name(&mut doc, &self.skips);
                        return Some(Ok(doc));
                    }
                    Some(Err(e)) => {
                        reading.gave = true;
                        return Some(Err(e.of_source(&reading.found.name)));
                    }
                    None => {
                        if !reading.gave {
                            self.skips.add(reading.nothing());
                        }
                        self.reading = None;
                    }
                }
            }
            let found = self.files.pop_front()?;
            match self.extractor.read(&found, &self.skips) {
                Ok(Some(docs)) => {
                    self.reading = Some(Reading {
                        found,
                        docs,
                        gave: false,
                        first: None,
                        names: HashMap::new(),
                    });
                }
                Ok(None) => {}
                Err(e) => return Some(Err(e.of_source(&found.name))),
            }
        }
    }
}

/// Why a file `files` takes by its extension will not read, looked at
/// before an install: `None` when it opens as its kind. The file is opened,
/// not read through, so one that opens can still give no text.
pub fn will_not_open(path: &Path, kind: Kind) -> Option<String> {
    let main = match kind {
        Kind::Word => office::word::MAIN,
        Kind::Slides => office::slides::MAIN,
        Kind::Sheet => office::sheet::MAIN,
        Kind::Markdown
        | Kind::Text
        | Kind::Pdf
        | Kind::Table
        | Kind::WebPage
        | Kind::Mail
        | Kind::Source
        | Kind::Media => return None,
    };
    office::holds(path, main).err().map(|e| match e {
        Error::Extraction(why) => why,
        other => other.to_string(),
    })
}

#[cfg(test)]
#[path = "files_tests.rs"]
mod tests;
