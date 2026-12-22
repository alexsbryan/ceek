// SPDX-License-Identifier: AGPL-3.0-or-later
//! `[extract] type = "files"` over temporary folders: what is read and under
//! what name, what is counted as not read, and that `update` matches a
//! folder's documents to the ones an install stored.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use corpus_index::ingest_port::LocalCorpusPort;

use super::*;
use crate::engine::CorpusEngine;
use crate::types::EmbedFn;

/// A stand-in for the host's PDF reader: the file's bytes as text, so a test
/// folder's "PDF" is whatever was written to it.
fn pdf_reader() -> CustomExtractorFn {
    Arc::new(|p: &Path| {
        let bytes = std::fs::read(p).map_err(|e| Error::Extraction(e.to_string()))?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    })
}

fn write(root: &Path, name: &str, body: &str) {
    let path = root.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, body).unwrap();
}

/// A folder of every case: three kinds, two files of one name in different
/// folders, and one of each thing that is not read.
fn mixed(root: &Path) {
    write(
        root,
        "notes.md",
        "# Notes\n\nThe meeting moved to Tuesday.\n\n## Budget\n\nThe budget is 400 pounds.\n",
    );
    write(root, "letter.txt", "The roof was mended in March.\n");
    write(root, "sub/letter.txt", "The well is dry.\n");
    write(
        root,
        "sub/deep/NOTES.MARKDOWN",
        "# Deep\n\nTwo folders down.\n",
    );
    write(root, "report.pdf", "Revenue rose.\x0cCosts fell.\x0c");
    write(root, "sub/report.pdf", "A second report.\x0c");
    write(root, "old.text", "An older note.\n");
    write(root, "photo.jpg", "not text");
    write(root, "Makefile", "all:\n");
    write(root, "empty.txt", "  \n");
    write(root, "scan.pdf", "\x0c\x0c");
    write(root, ".git/config.txt", "hidden");
}

fn tally(skips: &SkipTally) -> BTreeMap<String, u64> {
    skips.counts().into_iter().collect()
}

#[test]
fn the_survey_lists_every_file_read_or_not_with_its_reason() {
    let dir = tempfile::tempdir().unwrap();
    mixed(dir.path());
    #[cfg(unix)]
    std::os::unix::fs::symlink(dir.path().join("letter.txt"), dir.path().join("link.txt")).unwrap();
    let survey = survey(dir.path()).unwrap();
    let read: Vec<(&str, Kind)> = survey
        .read
        .iter()
        .map(|f| (f.name.as_str(), f.kind))
        .collect();
    assert_eq!(
        read,
        vec![
            ("Makefile", Kind::Source),
            ("empty.txt", Kind::Text),
            ("letter.txt", Kind::Text),
            ("notes.md", Kind::Markdown),
            ("old.text", Kind::Text),
            ("report.pdf", Kind::Pdf),
            ("scan.pdf", Kind::Pdf),
            ("sub/deep/NOTES.MARKDOWN", Kind::Markdown),
            ("sub/letter.txt", Kind::Text),
            ("sub/report.pdf", Kind::Pdf),
        ],
        "every file of a kind, each folder's entries in name order"
    );
    let unread: BTreeMap<&str, String> = survey
        .unread
        .iter()
        .map(|(name, why)| (name.as_str(), why.reason()))
        .collect();
    assert_eq!(
        unread.get(".git").map(String::as_str),
        Some("a hidden folder (its name starts with a dot), not opened")
    );
    assert_eq!(
        unread.get("photo.jpg").map(String::as_str),
        Some("no reader for .jpg files")
    );
    #[cfg(unix)]
    assert_eq!(
        unread.get("link.txt").map(String::as_str),
        Some("a symbolic link, not followed")
    );
    assert_eq!(unread.len(), if cfg!(unix) { 3 } else { 2 });
}

/// The fault this extractor answers: `plaintext` and `custom` name a
/// document by its file's stem, so two `letter.txt` were one document.
#[test]
fn each_file_is_a_document_named_by_its_path_in_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    mixed(dir.path());
    let skips = SkipTally::default();
    let docs: Vec<ExtractedDoc> = FilesExtractor {
        pdf: Some(pdf_reader()),
        media: None,
    }
    .extract_counted(dir.path(), &skips)
    .unwrap()
    .collect::<Result<Vec<_>>>()
    .unwrap();

    let got: Vec<(&str, &str)> = docs
        .iter()
        .map(|d| (d.source_id.as_str(), d.content.trim()))
        .collect();
    assert_eq!(
        got,
        vec![
            ("Makefile", "all:"),
            ("letter.txt", "The roof was mended in March."),
            ("notes.md", "The meeting moved to Tuesday."),
            ("notes.md", "The budget is 400 pounds."),
            ("old.text", "An older note."),
            ("report.pdf", "Revenue rose.\n\nCosts fell."),
            ("sub/deep/NOTES.MARKDOWN", "Two folders down."),
            ("sub/letter.txt", "The well is dry."),
            ("sub/report.pdf", "A second report."),
        ]
    );
    assert!(
        docs.iter()
            .all(|d| d.url.is_none() && d.source_file.is_none()),
        "no url, so the path in the folder is the document's id; no shard name"
    );
    // The readers' own work is kept: markdown's heading, the PDF's pages.
    let budget = docs.iter().find(|d| d.content.contains("400")).unwrap();
    assert_eq!(budget.title.as_deref(), Some("Budget"));
    let report = docs.iter().find(|d| d.source_id == "report.pdf").unwrap();
    assert_eq!(report.metadata.as_ref().unwrap()["pages"], 2);

    assert_eq!(
        tally(&skips),
        BTreeMap::from([
            (".jpg file(s), a kind `files` does not read".to_string(), 1),
            (
                "PDF file(s) with no text in them (a scan has none; this build does not OCR)"
                    .to_string(),
                1
            ),
            ("empty file(s)".to_string(), 1),
            (
                "hidden folder(s) (name starts with a dot), not opened".to_string(),
                1
            ),
        ]),
        "everything not read is counted by reason"
    );
}

#[test]
fn a_host_with_no_pdf_reader_reads_the_rest_and_counts_the_pdfs() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "a.txt", "Alpha.\n");
    write(dir.path(), "b.pdf", "Beta.\x0c");
    let skips = SkipTally::default();
    let docs: Vec<ExtractedDoc> = FilesExtractor {
        pdf: None,
        media: None,
    }
    .extract_counted(dir.path(), &skips)
    .unwrap()
    .collect::<Result<Vec<_>>>()
    .unwrap();
    assert_eq!(docs.len(), 1);
    assert_eq!(docs[0].source_id, "a.txt");
    assert_eq!(
        tally(&skips),
        BTreeMap::from([(
            "PDF file(s): this host registered no `pdf` reader".to_string(),
            1
        )])
    );
}

/// A file that is not UTF-8 is a failed document named by its path in the
/// folder, and the files after it are still read.
#[test]
fn a_file_that_does_not_read_fails_by_name_and_the_rest_are_read() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.txt"), [0xff, 0xfe, 0x00, 0x41]).unwrap();
    write(dir.path(), "b.txt", "Beta.\n");
    let docs: Vec<Result<ExtractedDoc>> = FilesExtractor {
        pdf: None,
        media: None,
    }
    .extract(dir.path())
    .unwrap()
    .collect();
    assert_eq!(docs.len(), 2);
    let failed = docs[0].as_ref().unwrap_err().to_string();
    assert!(failed.contains("a.txt"), "the file is named: {failed}");
    assert_eq!(docs[1].as_ref().unwrap().source_id, "b.txt");
}

/// One file is read by its kind and named by its file name; one of no kind
/// is an error that names it. The engine's reindex of one document hands
/// every extractor one temporary file with no extension
/// (`engine/reindex.rs`), so that path refuses a `files` recipe by name.
#[test]
fn a_source_that_is_one_file_is_read_by_its_kind_or_refused_by_name() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "one.md", "# One\n\nA single file.\n");
    write(dir.path(), "raw", "no extension");
    let files = FilesExtractor {
        pdf: None,
        media: None,
    };
    let docs: Vec<ExtractedDoc> = files
        .extract(&dir.path().join("one.md"))
        .unwrap()
        .collect::<Result<Vec<_>>>()
        .unwrap();
    assert_eq!(docs.len(), 1);
    assert_eq!(docs[0].source_id, "one.md");
    let refused = match files.extract(&dir.path().join("raw")) {
        Ok(_) => panic!("a file of no kind must be refused"),
        Err(e) => e.to_string(),
    };
    assert!(
        refused.contains("raw") && refused.contains("no extension") && refused.contains(".md"),
        "names the file, the reason and the kinds read: {refused}"
    );
}

/// A service file saved as `x.service.old`, a `LICENSE`: a name `files` does
/// not know is no reason to pass over text. What is not text, is hidden or
/// is a key stays out, each saying why.
#[test]
fn a_file_whose_name_says_nothing_is_read_when_it_is_plain_text() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "LICENSE", "You may copy this.\n");
    write(dir.path(), "x.service.old", "[Service]\nProtectHome=true\n");
    // Longer than what is looked at, which ends inside its last letter.
    write(dir.path(), "long", &format!("a{}", "\u{e9}".repeat(6_000)));
    write(dir.path(), ".env", "PASSWORD=1\n");
    write(
        dir.path(),
        "id",
        "-----BEGIN OPENSSH PRIVATE KEY-----\nb3Bl\n",
    );
    write(dir.path(), "plan.rtf", "{\\rtf1 words}");
    write(dir.path(), "zeros", "a\0b");
    std::fs::write(dir.path().join("a.bin"), [0x7f, 0x45, 0xff, 0x01]).unwrap();
    let survey = survey(dir.path()).unwrap();
    let read: Vec<(&str, Kind)> = survey
        .read
        .iter()
        .map(|f| (f.name.as_str(), f.kind))
        .collect();
    let source = |n| (n, Kind::Source);
    assert_eq!(
        read,
        [source("LICENSE"), source("long"), source("x.service.old")]
    );
    let unread: Vec<(&str, String)> = survey
        .unread
        .iter()
        .map(|(n, why)| (n.as_str(), why.reason()))
        .collect();
    let why = |n, w: &str| (n, w.to_string());
    assert_eq!(
        unread,
        [
            why(".env", "a hidden file (its name starts with a dot)"),
            why("a.bin", "no reader for .bin files"),
            why("id", "a private key, left out"),
            why("plan.rtf", "no reader for .rtf files"),
            why("zeros", "no extension, so its kind is unknown"),
        ]
    );
}

// ─── the kinds added 2026-12-21 ───────────────────────────────────────────

/// One folder holding each kind the walk learned on 2026-12-21, and the
/// things about them that are counted.
#[test]
fn office_files_tables_pages_mail_and_code_are_each_read_and_named() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    super::super::office::tests::file(
        root,
        "plan.docx",
        &[(
            "word/document.xml",
            "<document><body><p><r><t>Dig the well.</t></r></p></body></document>",
        )],
    );
    write(root, "costs.csv", "part;price\nhinge;4,20\n");
    std::fs::write(root.join("old.csv"), b"name,town\nZo\xeb,Lyon\n").unwrap();
    write(root, "page.htm", "<title>Rates</title><p>Up in May.</p>");
    write(root, "src/main.go", "package main\n");
    write(root, "node_modules/x/index.js", "nothing of mine");
    write(
        root,
        "out/CACHEDIR.TAG",
        "Signature: 8a477f597d28d172789f06886806bc55",
    );
    write(root, "out/log.txt", "built");
    let message = |id: &str, body: &str| {
        format!(
            "Message-ID: <{id}@x>\nFrom: Ines <i@x>\nTo: Jo <j@x>\nSubject: Well\n\
             Date: Mon, 6 May 2024 09:00:00 +0000\n\n{body}\n"
        )
    };
    write(root, "note.eml", &message("a", "Start on Monday."));
    write(
        root,
        "all.mbox",
        &format!(
            "From i@x Mon May  6 09:00:00 2024\n{}\nFrom i@x Mon May  6 09:00:00 2024\n{}\n\
             From i@x Mon May  6 09:00:00 2024\n{}\n",
            message("b", "One."),
            message("c", "Two."),
            message("b", "One.")
        ),
    );
    write(
        root,
        "with.eml",
        "Message-ID: <d@x>\nFrom: i@x\nMIME-Version: 1.0\nContent-Type: multipart/mixed; boundary=\"B\"\n\n\
         --B\nContent-Type: text/plain\n\nSee the plan.\n--B\nContent-Type: application/pdf; name=\"plan.pdf\"\n\
         Content-Disposition: attachment; filename=\"plan.pdf\"\n\nbytes\n--B--\n",
    );
    let skips = SkipTally::default();
    let docs: Vec<ExtractedDoc> = FilesExtractor {
        pdf: None,
        media: None,
    }
    .extract_counted(root, &skips)
    .unwrap()
    .collect::<Result<Vec<_>>>()
    .unwrap();
    let names: Vec<&str> = docs.iter().map(|d| d.source_id.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "all.mbox#b-x",
            "all.mbox#c-x",
            "all.mbox#b-x~2",
            "costs.csv",
            "note.eml",
            "old.csv",
            "page.htm",
            "plan.docx",
            "src/main.go",
            "with.eml",
        ]
    );
    let of = |name: &str| docs.iter().find(|d| d.source_id == name).unwrap();
    assert_eq!(
        of("costs.csv").content,
        "part | price\npart: hinge | price: 4,20"
    );
    assert_eq!(of("old.csv").content, "name | town\nname: Zoë | town: Lyon");
    assert_eq!(
        of("old.csv").metadata.as_ref().unwrap()["read_as_encoding"],
        "windows-1252"
    );
    assert_eq!(of("page.htm").title.as_deref(), Some("Rates"));
    assert_eq!(of("plan.docx").content, "Dig the well.");
    assert!(of("note.eml").content.contains("Start on Monday."));
    assert_eq!(
        tally(&skips),
        BTreeMap::from([
            (
                "attachment(s) in mail: listed with the message, not read".to_string(),
                1
            ),
            (
                "folder(s) a program fills (packages, build output, a cache), not opened"
                    .to_string(),
                2
            ),
        ])
    );
}

/// A message quoted inside another is a document of its own, and what names
/// it in the one carrying it still does under its new name.
#[test]
fn a_quoted_message_is_named_under_its_file_and_its_carrier_still_names_it() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "re.eml",
        "Message-ID: <a@x>\nFrom: Ines <i@x>\nSubject: Re: Well\nDate: Tue, 7 May 2024 09:00:00 +0000\n\n\
         Agreed.\n\n-----Original Message-----\nFrom: Jo <j@x>\nSent: Monday, May 6, 2024 9:00 AM\n\
         To: Ines <i@x>\nSubject: Well\n\nCan we dig in June?\n",
    );
    let docs: Vec<ExtractedDoc> = FilesExtractor {
        pdf: None,
        media: None,
    }
    .extract(dir.path())
    .unwrap()
    .collect::<Result<Vec<_>>>()
    .unwrap();
    assert_eq!(docs.len(), 2, "{docs:#?}");
    assert_eq!(docs[0].source_id, "re.eml");
    assert!(docs[1].source_id.starts_with("re.eml#"));
    let about = |i: usize| docs[i].metadata.as_ref().unwrap();
    assert_eq!(about(1)["embedded_in"], "re.eml");
    assert_eq!(
        about(0)["segments"][0]["message"],
        docs[1].source_id.as_str()
    );
}

/// A sound or video file goes to the host's `media` reader, whose text is its
/// one document; with none registered, it is counted as not read, saying so;
/// and one in which nothing was heard is counted as such.
#[test]
fn a_sound_or_video_file_is_read_by_the_hosts_media_reader() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "talk.mp3", "sound");
    write(dir.path(), "sub/visit.WEBM", "pictures and sound");
    write(dir.path(), "quiet.wav", "");
    write(dir.path(), "notes.txt", "Bring the map.\n");
    let heard: CustomExtractorFn = Arc::new(|p: &Path| {
        let bytes = std::fs::read(p).map_err(|e| Error::Extraction(e.to_string()))?;
        Ok(if bytes.is_empty() {
            String::new()
        } else {
            format!("[0:00] Heard {} bytes.", bytes.len())
        })
    });
    let skips = SkipTally::default();
    let docs: Vec<ExtractedDoc> = FilesExtractor {
        pdf: None,
        media: Some(heard),
    }
    .extract_counted(dir.path(), &skips)
    .unwrap()
    .collect::<Result<Vec<_>>>()
    .unwrap();
    let read: Vec<(&str, &str)> = docs
        .iter()
        .map(|d| (d.source_id.as_str(), d.content.as_str()))
        .collect();
    assert_eq!(
        read,
        [
            ("notes.txt", "Bring the map."),
            ("sub/visit.WEBM", "[0:00] Heard 18 bytes."),
            ("talk.mp3", "[0:00] Heard 5 bytes."),
        ]
    );
    assert_eq!(
        tally(&skips),
        BTreeMap::from([(
            "sound and video file(s) in which no speech was heard".to_string(),
            1
        )])
    );

    let skips = SkipTally::default();
    let docs: Vec<ExtractedDoc> = FilesExtractor {
        pdf: None,
        media: None,
    }
    .extract_counted(dir.path(), &skips)
    .unwrap()
    .collect::<Result<Vec<_>>>()
    .unwrap();
    assert_eq!(docs.len(), 1);
    assert_eq!(
        tally(&skips),
        BTreeMap::from([(
            "sound and video file(s): this host registered no `media` reader".to_string(),
            3
        )])
    );
}

// ─── install and update, through the engine ───────────────────────────────

const ID: &str = "folder";

fn engine_at(dir: &Path) -> Arc<CorpusEngine> {
    let embed: EmbedFn = Arc::new(|text: &str| {
        let mut v = vec![0f32; 16];
        for b in text.as_bytes() {
            v[(*b as usize) % 16] += 1.0;
        }
        Box::pin(async move { Ok(v) })
    });
    let engine = CorpusEngine::new(dir.join("recipes"), dir.join("indexes"), embed);
    engine.register_extractor(PDF_KIND, pdf_reader());
    Arc::new(engine.with_embedding_model("test-mock"))
}

/// Each stored document's parts: name -> the ordinals it holds.
fn stored(engine: &CorpusEngine) -> BTreeMap<String, Vec<u32>> {
    let mut out: BTreeMap<String, Vec<u32>> = BTreeMap::new();
    crate::index::for_each_document_row(engine.index_dir().join(ID), |row| {
        out.entry(row.doc_id.clone()).or_default().push(row.ordinal);
        Ok(())
    })
    .unwrap();
    for parts in out.values_mut() {
        parts.sort_unstable();
    }
    out
}

/// The caution this change had to settle: `update` matches a source's
/// documents to the stored ones by name (its url, else its source id) and
/// refuses a name whose parts do not come one after another. An installed
/// `files` folder is stored under each file's path, and an update of it
/// names exactly the files that are new, changed and gone.
#[tokio::test]
async fn an_installed_folder_is_stored_by_path_and_update_names_what_changed() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("my notes");
    mixed(&folder);
    let recipe = format!(
        "[corpus]\nid = \"{ID}\"\nname = \"Folder\"\ncustody = \"personal\"\n\
         mesh_sharing = false\n\n[acquire]\ntype = \"local_file\"\npath = \"{}\"\n\n\
         [extract]\ntype = \"files\"\n\n[chunk]\ntype = \"paragraph\"\nmax_chars = 2000\n\
         overlap_chars = 200\n\n[index]\nfts = true\nvector = true\n",
        folder.display()
    );
    let path = dir.path().join("recipes").join(format!("{ID}.toml"));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, recipe).unwrap();
    let engine = engine_at(dir.path());
    let port: &dyn LocalCorpusPort = engine.as_ref();
    port.ingest_recipe_path(&path, None).await.expect("install");

    assert_eq!(
        stored(&engine),
        BTreeMap::from([
            ("Makefile".to_string(), vec![0]),
            ("letter.txt".to_string(), vec![0]),
            ("notes.md".to_string(), vec![0, 1]),
            ("old.text".to_string(), vec![0]),
            ("report.pdf".to_string(), vec![0]),
            ("sub/deep/NOTES.MARKDOWN".to_string(), vec![0]),
            ("sub/letter.txt".to_string(), vec![0]),
            ("sub/report.pdf".to_string(), vec![0]),
        ]),
        "one document per file, under its path; a markdown file's parts under one name"
    );

    // Nothing changed: the update names nothing.
    let same = engine.source_update(ID, &folder).await.expect("update");
    assert_eq!(
        (
            same.update.new_documents.len(),
            same.update.updated_documents.len(),
            same.update.deleted_documents.len()
        ),
        (0, 0, 0)
    );

    // One file edited, one added beside a file of its name, one removed.
    write(&folder, "sub/letter.txt", "The well is full again.\n");
    write(&folder, "sub/deep/letter.txt", "A third letter.\n");
    std::fs::remove_file(folder.join("old.text")).unwrap();
    let delta = engine.source_update(ID, &folder).await.expect("update");
    assert_eq!(delta.update.new_documents, vec!["sub/deep/letter.txt"]);
    assert_eq!(delta.update.updated_documents, vec!["sub/letter.txt"]);
    assert_eq!(delta.update.deleted_documents, vec!["old.text"]);
}
