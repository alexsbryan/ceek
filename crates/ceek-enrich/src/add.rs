// SPDX-License-Identifier: AGPL-3.0-or-later
//! `ceek-enrich add <folder>`: a recipe for a folder of your own files,
//! written for you (decided 2026-12-20 under the maintainer's approval).
//!
//! Why: to read their own documents a person had to hand-write a recipe,
//! choosing an acquirer, an extractor and a chunker from a menu, before a
//! first answer. For the commonest case, a folder on disk, `add` looks at
//! the folder, says what it found and what it will not read, writes the
//! recipe into the data root's recipes directory (where `install
//! <recipe.toml>` copies one) and prints every choice in it and the next
//! command.
//!
//! Nothing is chosen unsaid (AGENTS.md rule 4): each key written is printed
//! with what it means; no license is invented and no typed records are
//! declared, and the output says what follows from each. The folder is
//! walked by the engine's own [`files::survey`], the walk `[extract] type =
//! "files"` reads by, so what `add` lists is what `install` reads.
//!
//! It refuses, writing nothing, when the folder is not there, is a file,
//! holds nothing it can read, or when a recipe of that id exists.
//!
//! Given a web address in place of a folder (since 2026-12-22, "take a
//! youtube video ... any video, any audio"), `add` has yt-dlp fetch the
//! sound of the video or recording there, or of each in a playlist, into a
//! folder of its own under the data root (`fetched/<id>`), with yt-dlp's
//! account of each page in its hidden `.about` folder, and writes the recipe
//! for that folder. The `media` reader hears it at install (`media.rs`).

use std::io::Write as _;
use std::path::{Path, PathBuf};

use corpus_engine::extractors::files::{self, Kind};
use sovereign_enrichment_catalog::paths;

const USAGE: &str = "usage: ceek-enrich add <folder | web address> [--id <id>]";

/// Where typed records are described, for a reader of the release, who has
/// no `docs/` folder beside the program.
const ENRICH_DOC: &str = "https://github.com/alexsbryan/ceek/blob/main/docs/ENRICH.md";

/// The chunker written into the recipe: paragraphs of at most 2000
/// characters, 200 carried over, as the shipped document-reader recipes cut
/// (`crates/corpus-engine-recipes/wessex-hoard-doc/recipe.toml`).
const MAX_CHARS: usize = 2000;
const OVERLAP_CHARS: usize = 200;

/// A file `add` will read.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Readable {
    name: String,
    kind: Kind,
    bytes: u64,
}

/// What `add` found in a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Scan {
    /// The folder, absolute and with its links resolved, as the recipe
    /// names it.
    folder: PathBuf,
    readable: Vec<Readable>,
    /// Each file or folder not read, named relative to the folder, with
    /// the reason, in name order.
    unread: Vec<(String, String)>,
}

/// A recipe written.
#[derive(Debug)]
struct Added {
    scan: Scan,
    id: String,
    /// Whether the id came from the folder's name (no `--id`).
    id_from_name: bool,
    recipe_path: PathBuf,
}

/// `ceek-enrich add <folder | web address> [--id <id>]`.
pub fn run(args: &[String]) -> i32 {
    // The usage line and the commands printed are spelt as this program
    // was started (`ceek add` in the release), as the help is.
    let (usage, program) = (crate::program::spell(USAGE), crate::program::name());
    let mut folder: Option<&str> = None;
    let mut id: Option<&str> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--id" => {
                let Some(v) = args.get(i + 1) else {
                    eprintln!("error: --id needs a value\n{usage}");
                    return 2;
                };
                id = Some(v);
                i += 2;
            }
            "-h" | "--help" => {
                println!("{usage}");
                return 0;
            }
            other if folder.is_none() && !other.starts_with("--") => {
                folder = Some(other);
                i += 1;
            }
            other => {
                eprintln!("error: unexpected argument `{other}`\n{usage}");
                return 2;
            }
        }
    }
    let Some(folder) = folder else {
        eprintln!("{usage}");
        return 2;
    };
    let shipped = corpus_engine::recipe_source::default_source().recipe_ids();
    let fetched_into;
    let folder = if is_web_address(folder) {
        match fetch(folder, id, &paths::recipes_dir(), &program) {
            Ok(at) => {
                fetched_into = at;
                fetched_into.as_path()
            }
            Err(refusal) => {
                eprintln!("error: {refusal}");
                return 1;
            }
        }
    } else {
        Path::new(folder)
    };
    match add(folder, id, &paths::recipes_dir(), &shipped, &program) {
        Ok(added) => {
            print!("{}", render(&added, &program));
            0
        }
        Err(refusal) => {
            eprintln!("error: {refusal}");
            1
        }
    }
}

/// Look at `folder`, and write its recipe under `recipes_dir` unless there
/// is a reason not to, which is the error: a whole message, in plain words.
fn add(
    folder: &Path,
    id: Option<&str>,
    recipes_dir: &Path,
    shipped: &[&str],
    program: &str,
) -> Result<Added, String> {
    let scan = scan(folder)?;
    let shown = scan.folder.display();
    // `validate` passes a recipe whose folder holds nothing its extractor
    // reads (it opens no file), so this refusal is `add`'s to make.
    if scan.readable.is_empty() {
        let mut why = format!(
            "nothing in {shown} can be read, so no recipe was written. `add` reads {}.",
            files::kinds_read()
        );
        if scan.unread.is_empty() {
            why.push_str("\nThe folder is empty.");
        } else {
            why.push_str("\nWhat is there, and why each is not read:");
            why.push_str(&unread_lines(&scan.unread));
        }
        return Err(why);
    }
    let (id, id_from_name) = match id {
        Some(id) => (checked_id(id)?, false),
        None => (id_from_name(&scan.folder, program)?, true),
    };
    let recipe_path = corpus_engine::recipe_install::recipe_path_in(recipes_dir, &id);
    let another = format!("{program} add {} --id <another-id>", quoted(folder));
    if recipe_path.exists() {
        // What the recipe already there reads, when it says.
        let reads = std::fs::read_to_string(&recipe_path)
            .ok()
            .and_then(|t| toml::from_str::<toml::Value>(&t).ok())
            .and_then(|v| v.get("acquire")?.get("path")?.as_str().map(str::to_string));
        let what = match reads.as_deref() {
            Some(p) if Path::new(p) == scan.folder => "It reads this same folder.".to_string(),
            Some(p) => format!("It reads {p}, not this folder."),
            None => "It names no folder of its own.".to_string(),
        };
        return Err(format!(
            "a recipe with the id `{id}` is already at {}; it was left as it is and nothing \
             was written. {what}\n\
             To add this folder as a record of its own, pick another id:\n  {another}\n\
             To bring the record `{id}` up to its folder as it is now (new and changed files \
             are read, the old kept as history):\n  {program} update {}\n\
             (`{program} install {id}` if it was never installed.)",
            recipe_path.display(),
            quoted(&recipe_path),
        ));
    }
    if shipped.contains(&id.as_str()) {
        return Err(format!(
            "`{id}` is the id of a recipe {program} ships, and a recipe of yours under it \
             would be installed in its place. Nothing was written. Pick another id:\n  {another}"
        ));
    }

    let text = recipe_toml(&scan, &id)?;
    // The recipe must load before it is written: a file that `install`
    // would refuse is not left for the reader to find.
    corpus_engine::Recipe::from_toml(&text).map_err(|e| {
        format!("the recipe `add` would write does not load ({e}); nothing was written")
    })?;
    let dir = corpus_engine::recipe_install::recipe_dir_in(recipes_dir, &id);
    std::fs::create_dir_all(&dir).map_err(|e| format!("creating {}: {e}", dir.display()))?;
    // `create_new`: a recipe that appeared since the check is not overwritten.
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&recipe_path)
        .and_then(|mut f| f.write_all(text.as_bytes()))
        .map_err(|e| format!("writing {}: {e}", recipe_path.display()))?;
    Ok(Added {
        scan,
        id,
        id_from_name,
        recipe_path,
    })
}

/// Walk `folder` as `[extract] type = "files"` does, and open each file it
/// would read: one that is empty, is not text, or cannot be opened is
/// listed as not read, with the reason, where the install would count it.
fn scan(folder: &Path) -> Result<Scan, String> {
    let shown = folder.display();
    let meta = std::fs::metadata(folder).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            format!("{shown} does not exist; nothing was written")
        } else {
            format!("{shown} could not be opened ({e}); nothing was written")
        }
    })?;
    if !meta.is_dir() {
        return Err(format!(
            "{shown} is a file, and `add` takes a folder; nothing was written. Give the folder \
             that holds it."
        ));
    }
    let folder = std::fs::canonicalize(folder)
        .map_err(|e| format!("{shown} could not be resolved ({e}); nothing was written"))?;
    let shown = folder.display();
    let Some(as_text) = folder.to_str() else {
        return Err(format!(
            "the path {shown} is not UTF-8 text, and a recipe names its source as text; \
             nothing was written"
        ));
    };
    if as_text.contains(['{', '}']) {
        return Err(format!(
            "the path {shown} holds `{{` or `}}`, which a recipe's source path reads as a \
             parameter to fill in; nothing was written. Rename the folder, or write the recipe \
             by hand with a `[parameters]` entry."
        ));
    }
    let survey = files::survey(&folder).map_err(|e| format!("{e}; nothing was written"))?;
    let mut readable = Vec::new();
    let mut unread: Vec<(String, String)> = survey
        .unread
        .iter()
        .map(|(name, why)| (name.clone(), why.reason()))
        .collect();
    for found in survey.read {
        match opened(&found.path, found.kind) {
            Ok(bytes) => readable.push(Readable {
                name: found.name,
                kind: found.kind,
                bytes,
            }),
            Err(why) => unread.push((found.name, why)),
        }
    }
    unread.sort();
    Ok(Scan {
        folder,
        readable,
        unread,
    })
}

/// The file's size if it can be read, else why not. A text file is read
/// whole, as the install reads it; any other is only opened, and read at
/// install.
fn opened(path: &Path, kind: Kind) -> Result<u64, String> {
    let unopened = |e: std::io::Error| format!("could not be opened: {e}");
    match kind {
        Kind::Markdown | Kind::Text | Kind::Source => {
            let bytes = std::fs::read(path).map_err(unopened)?;
            match std::str::from_utf8(&bytes) {
                Err(_) => Err("not UTF-8 text".to_string()),
                Ok(text) if text.trim().is_empty() => Err("empty".to_string()),
                Ok(_) => Ok(bytes.len() as u64),
            }
        }
        Kind::Pdf
        | Kind::Word
        | Kind::Slides
        | Kind::Sheet
        | Kind::Table
        | Kind::WebPage
        | Kind::Mail
        | Kind::Media => {
            let len = std::fs::File::open(path)
                .and_then(|f| f.metadata())
                .map_err(unopened)?
                .len();
            if len == 0 {
                return Err("empty".to_string());
            }
            if let Some(why) = files::will_not_open(path, kind) {
                return Err(why);
            }
            Ok(len)
        }
    }
}

/// An id made from the folder's name: its letters and digits in lower
/// case, every run of anything else one hyphen.
fn id_from_name(folder: &Path, program: &str) -> Result<String, String> {
    let name = folder
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let id = id_of(&name);
    if id.is_empty() {
        return Err(format!(
            "no id can be made from the folder's name `{name}` (an id is made of a-z, 0-9 and \
             hyphens); nothing was written. Give one:\n  {program} add {} --id <id>",
            quoted(folder)
        ));
    }
    Ok(id)
}

/// A name's letters and digits in lower case, every run of anything else
/// one hyphen.
fn id_of(name: &str) -> String {
    name.to_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

/// An id given with `--id`, refused unless it is a name every place an id
/// is used can hold: a directory under the data root, a part of a citation
/// token (`[cite:<id>:...]`).
fn checked_id(id: &str) -> Result<String, String> {
    let ok = id
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && id.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
        && !id.ends_with('-');
    if !ok {
        return Err(format!(
            "`{id}` is not an id `add` writes: an id is a-z, 0-9 and hyphens, and starts and \
             ends with a letter or a digit; nothing was written"
        ));
    }
    Ok(id.to_string())
}

/// The recipe, as TOML. No comments: `install` writes a registered recipe
/// back from its values, so a comment would not survive the first install.
fn recipe_toml(scan: &Scan, id: &str) -> Result<String, String> {
    let folder = scan
        .folder
        .to_str()
        .ok_or_else(|| "the folder's path is not UTF-8 text".to_string())?;
    let name = scan
        .folder
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| id.to_string());
    let s = |text: &str| toml::Value::String(text.to_string()).to_string();
    Ok(format!(
        "[corpus]\n\
         id = {id}\n\
         name = {name}\n\
         description = {description}\n\
         custody = \"personal\"\n\
         mesh_sharing = false\n\
         \n\
         [acquire]\n\
         type = \"local_file\"\n\
         path = {path}\n\
         \n\
         [extract]\n\
         type = \"files\"\n\
         \n\
         [chunk]\n\
         type = \"paragraph\"\n\
         max_chars = {MAX_CHARS}\n\
         overlap_chars = {OVERLAP_CHARS}\n\
         \n\
         [index]\n\
         fts = true\n\
         vector = true\n",
        id = s(id),
        name = s(&name),
        description = s(&format!("The files in {folder} and the folders inside it.")),
        path = s(folder),
    ))
}

/// What `add` did, in plain words: what it found, where the recipe is,
/// every choice in it, and the next command.
fn render(added: &Added, program: &str) -> String {
    let Added {
        scan,
        id,
        id_from_name,
        recipe_path,
    } = added;
    let mut out = String::new();
    out.push_str(&format!(
        "Looked in {} and the folders inside it.\n",
        scan.folder.display()
    ));
    out.push('\n');
    let total: u64 = scan.readable.iter().map(|r| r.bytes).sum();
    out.push_str(&format!(
        "Will read: {}, {}",
        count(scan.readable.len(), "file"),
        size(total)
    ));
    out.push('\n');
    for kind in Kind::ALL {
        let of_kind: Vec<&Readable> = scan.readable.iter().filter(|r| r.kind == kind).collect();
        if of_kind.is_empty() {
            continue;
        }
        let extensions = shown_extensions(kind, &of_kind);
        out.push_str(&format!(
            "  {:<26}  {:<12}{}",
            format!("{} ({})", kind.label(), extensions.join(", ")),
            count(of_kind.len(), "file"),
            size(of_kind.iter().map(|r| r.bytes).sum())
        ));
        out.push('\n');
    }
    if scan.unread.is_empty() {
        out.push_str("\nWill not read: nothing. Every file there is read.");
        out.push('\n');
    } else {
        out.push_str(&format!("\nWill not read: {}", scan.unread.len()));
        out.push_str(&unread_lines(&scan.unread));
        out.push('\n');
    }
    if scan.readable.iter().any(|r| r.kind == Kind::Mail) {
        out.push_str(
            "A message lists its attachments; what is in them is not read. Save the ones that \
             matter into the folder.",
        );
        out.push('\n');
    }
    if scan.readable.iter().any(|r| r.kind == Kind::Pdf) {
        out.push_str(
            "A PDF's pages are read at install, not now: one with no text in it (a scan) is \
             counted in install's report.",
        );
        out.push('\n');
    }

    if scan.readable.iter().any(|r| r.kind == Kind::Media) {
        out.push_str(
            "A sound or video file is heard at install by the speech-to-text model under \
             [transcribe] in the models file, ten minutes at a time; with none set, each is \
             listed as not read.",
        );
        out.push('\n');
    }

    out.push_str(&format!("\nWrote the recipe: {}", recipe_path.display()));
    out.push('\n');
    out.push_str("It is an ordinary file: open it and change anything. Every choice in it:");
    out.push('\n');
    let folder = scan.folder.display();
    let choices: [(&str, String, String); 9] = [
        (
            "id",
            if *id_from_name {
                format!("{id}, from the folder's name (`--id <id>` picks another)")
            } else {
                format!("{id}, as given")
            },
            format!("[corpus] id = \"{id}\""),
        ),
        (
            "source",
            "the folder where it is; nothing is copied".to_string(),
            format!("[acquire] type = \"local_file\", path = \"{folder}\""),
        ),
        (
            "reader",
            "each file by its kind: markdown a part per heading, a spreadsheet a part per \
             sheet, a mailbox a document per message, any other whole"
                .to_string(),
            "[extract] type = \"files\"".to_string(),
        ),
        (
            "pieces",
            format!(
                "paragraphs of at most {MAX_CHARS} characters, {OVERLAP_CHARS} carried over \
                 from one piece to the next"
            ),
            format!(
                "[chunk] type = \"paragraph\", max_chars = {MAX_CHARS}, overlap_chars = \
                 {OVERLAP_CHARS}"
            ),
        ),
        (
            "index",
            "by word and by meaning".to_string(),
            "[index] fts = true, vector = true".to_string(),
        ),
        (
            "custody",
            "personal: your own files".to_string(),
            "[corpus] custody = \"personal\"".to_string(),
        ),
        (
            "sharing",
            "off: the record is not offered to peers".to_string(),
            "[corpus] mesh_sharing = false".to_string(),
        ),
        (
            "license",
            format!(
                "none written, because none is known. `{program} validate` will note it; it \
                 matters only if you publish the record."
            ),
            String::new(),
        ),
        (
            "types",
            "none declared, so `ask` answers from the passages it finds, not from a graph \
             (see below)"
                .to_string(),
            String::new(),
        ),
    ];
    for (what, meaning, keys) in choices {
        out.push_str(&format!("  {what:<9}{meaning}"));
        out.push('\n');
        if !keys.is_empty() {
            out.push_str(&format!("  {:<9}{keys}", ""));
            out.push('\n');
        }
    }

    out.push_str(&format!("\nNext:\n  {program} install {id}\n"));
    out.push('\n');
    out.push_str(&format!(
        "Install needs an embedding model (the models file, or --embed-model); `{program} \
         guide` says where that stands."
    ));
    out.push('\n');
    out.push_str(&format!(
        "After it, you can search the record and read what matched, each passage quoted \
         from its file, with no model:\n  {program} tool documents \
         '{{\"corpus\":\"{id}\",\"text_any\":[\"<a word you expect>\"]}}'"
    ));
    out.push('\n');
    out.push_str(&format!(
        "To ask it a question, name a model under [query] in the models file, then:\n  \
         {program} ask {id} \"<question>\"\n\
         The model reads the passages found and quotes them; each quote is checked against \
         its file. For answers from a graph (every item, counted), declare typed records: \
         {ENRICH_DOC}"
    ));
    out.push('\n');
    out
}

/// The extensions beside a kind's name: all of them, or for the kind that
/// has dozens the ones found here.
fn shown_extensions(kind: Kind, found: &[&Readable]) -> Vec<String> {
    let known: Vec<String> = kind.extensions().iter().map(|e| format!(".{e}")).collect();
    if !matches!(kind, Kind::Source | Kind::Media) {
        return known;
    }
    // Read by its extension or by being plain text, or of a kind of many
    // extensions: what is there is said.
    let mut there: Vec<String> = Vec::new();
    for r in found {
        let ext = match Path::new(&r.name).extension() {
            Some(e) => format!(".{}", e.to_string_lossy().to_ascii_lowercase()),
            None => "no extension".to_string(),
        };
        if !there.contains(&ext) {
            there.push(ext);
        }
    }
    there.sort_by_key(|e| {
        (
            known.iter().position(|k| k == e).unwrap_or(known.len()),
            e.clone(),
        )
    });
    there
}

/// Each thing not read on its own line, its reason beside it.
fn unread_lines(unread: &[(String, String)]) -> String {
    let width = unread
        .iter()
        .map(|(name, _)| name.chars().count())
        .max()
        .unwrap_or(0)
        .min(48);
    let mut out = String::new();
    for (name, why) in unread {
        out.push_str(&format!("\n  {name:<width$}  {why}"));
    }
    out
}

/// `1 file`, `3 files`.
fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

/// A size a person reads: bytes up to 1024, then KB and MB to one place.
fn size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if b < KB {
        format!("{bytes} B")
    } else if b < KB * KB {
        format!("{:.1} KB", b / KB)
    } else if b < KB * KB * KB {
        format!("{:.1} MB", b / (KB * KB))
    } else {
        format!("{:.1} GB", b / (KB * KB * KB))
    }
}

/// A path as a shell argument: bare when it is plain, else in single quotes.
fn quoted(path: &Path) -> String {
    let s = path.display().to_string();
    let plain = !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "/._-~+".contains(c));
    if plain {
        s
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

/// Whether `arg` is a web address rather than a folder.
fn is_web_address(arg: &str) -> bool {
    let lower = arg.to_ascii_lowercase();
    (lower.starts_with("https://") || lower.starts_with("http://")) && !Path::new(arg).exists()
}

/// The longest id made from a page's title, cut at a hyphen.
const LONGEST_FETCHED_ID: usize = 60;

/// Have yt-dlp fetch the sound at `url` into a folder of its own under the
/// data root, and give the folder. Nothing is left behind when it refuses.
fn fetch(
    url: &str,
    id: Option<&str>,
    recipes_dir: &Path,
    program: &str,
) -> Result<PathBuf, String> {
    let root = paths::data_root().join("fetched");
    std::fs::create_dir_all(&root).map_err(|e| format!("creating {}: {e}", root.display()))?;
    // Fetched into a hidden folder beside the others, so a folder named for
    // the record is only ever whole.
    let incoming = tempfile::Builder::new()
        .prefix(".incoming-")
        .tempdir_in(&root)
        .map_err(|e| format!("a folder in {} to fetch into: {e}", root.display()))?;
    println!("Fetching the sound at {url} with yt-dlp ...");
    let status = std::process::Command::new("yt-dlp")
        .args([
            "--no-playlist",
            "--no-progress",
            "-f",
            "bestaudio/best",
            "--write-info-json",
            "--no-write-playlist-metafiles",
            "-o",
            "%(title).150B [%(id)s].%(ext)s",
            "-o",
            "infojson:.about/%(title).150B [%(id)s]",
            "-P",
        ])
        .arg(incoming.path())
        .arg("--")
        .arg(url)
        .status();
    match status {
        Ok(s) if s.success() => {}
        Ok(s) => {
            return Err(format!(
                "yt-dlp could not fetch {url} ({s}); nothing was written. What it said is above."
            ));
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(format!(
                "yt-dlp is not installed, and `add` uses it to fetch the sound of a video or \
                 recording from a web address (https://github.com/yt-dlp/yt-dlp); nothing was \
                 written. Install it, or save the file into a folder and `{program} add` the \
                 folder."
            ));
        }
        Err(e) => {
            return Err(format!(
                "yt-dlp could not be started ({e}); nothing was written"
            ));
        }
    }
    let infos = accounts(&incoming.path().join(".about"));
    let name = fetched_id(&infos, id).ok_or_else(|| {
        format!(
            "yt-dlp fetched nothing with a title from {url}, so no id can be made from it; \
             nothing was written. Give one:\n  {program} add {url} --id <id>"
        )
    })?;
    let name = match id {
        Some(_) => checked_id(&name)?,
        None => name,
    };
    let target = root.join(&name);
    if target.exists() {
        return Err(format!(
            "{} is there already, fetched before; nothing was fetched into it. To read it \
             again: `{program} update {name}`. To add this address as a record of its own: \
             `{program} add {url} --id <another-id>`",
            target.display()
        ));
    }
    if corpus_engine::recipe_install::recipe_path_in(recipes_dir, &name).exists() {
        return Err(format!(
            "a recipe with the id `{name}` is there already; nothing was written. Pick another \
             id:\n  {program} add {url} --id <another-id>"
        ));
    }
    let kept = incoming.keep();
    std::fs::rename(&kept, &target)
        .map_err(|e| format!("moving {} to {}: {e}", kept.display(), target.display()))?;
    println!(
        "Fetched {} into {}.\n",
        count(infos.len(), "recording"),
        target.display()
    );
    Ok(target)
}

/// yt-dlp's account of each page fetched, by its file's name.
fn accounts(about: &Path) -> Vec<serde_json::Value> {
    let Ok(entries) = std::fs::read_dir(about) else {
        return Vec::new();
    };
    let mut names: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    names.sort();
    names
        .into_iter()
        .filter(|p| p.to_string_lossy().ends_with(".info.json"))
        .filter_map(|p| serde_json::from_slice(&std::fs::read(p).ok()?).ok())
        .collect()
}

/// The id of what was fetched: the one given, else from the playlist's
/// title, else from the first page's.
fn fetched_id(infos: &[serde_json::Value], id: Option<&str>) -> Option<String> {
    if let Some(id) = id {
        return Some(id.to_string());
    }
    let title = |k: &str| infos.iter().find_map(|v| v[k].as_str().map(str::to_string));
    let title = if infos.len() > 1 {
        title("playlist_title").or_else(|| title("title"))
    } else {
        title("title")
    }?;
    let mut id = id_of(&title);
    if id.len() > LONGEST_FETCHED_ID {
        let cut = id[..LONGEST_FETCHED_ID]
            .rfind('-')
            .unwrap_or(LONGEST_FETCHED_ID);
        id.truncate(cut);
    }
    (!id.is_empty()).then_some(id)
}

#[cfg(test)]
#[path = "add_tests.rs"]
mod tests;
