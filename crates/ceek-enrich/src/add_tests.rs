// SPDX-License-Identifier: AGPL-3.0-or-later
//! `add` over temporary folders: what it reports, the recipe it writes, and
//! each refusal, which writes nothing.

use std::path::Path;

use super::*;

const PROGRAM: &str = "ceek-enrich";

fn write(root: &Path, name: &str, body: &[u8]) {
    let path = root.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, body).unwrap();
}

/// A folder of three kinds, two files of one name in different folders, and
/// one of each thing `add` does not read.
fn mixed(root: &Path) {
    write(
        root,
        "notes.md",
        b"# Notes\n\nThe meeting moved to Tuesday.\n",
    );
    write(root, "letter.txt", b"The roof was mended in March.\n");
    write(root, "sub/letter.txt", b"The well is dry.\n");
    write(root, "sub/minutes.markdown", b"# Minutes\n\nAgreed.\n");
    write(root, "report.pdf", b"%PDF-1.4 stand-in bytes");
    write(root, "photo.jpg", b"\xff\xd8\xff\xe0");
    write(root, "Makefile", b"\x00all:\n");
    write(root, "empty.txt", b"  \n");
    write(root, "blank.pdf", b"");
    write(root, "latin1.txt", b"caf\xe9");
    write(root, ".git/HEAD", b"ref: refs/heads/main\n");
}

/// Every recipe file under `recipes`, so a refusal can be shown to have
/// written none.
fn recipes_written(recipes: &Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    let Ok(dirs) = std::fs::read_dir(recipes) else {
        return out;
    };
    for dir in dirs.flatten() {
        out.push(dir.path());
    }
    out.sort();
    out
}

#[test]
fn a_mixed_folder_gets_a_recipe_that_validates_and_every_choice_is_said() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("My Notes 2026");
    mixed(&folder);
    let recipes = dir.path().join("recipes");
    let added = add(&folder, None, &recipes, &[], PROGRAM).expect("a mixed folder is added");

    // The recipe: where `install <recipe.toml>` copies one, under an id
    // made from the folder's name.
    assert_eq!(added.id, "my-notes-2026");
    assert_eq!(
        added.recipe_path,
        recipes.join("my-notes-2026").join("recipe.toml")
    );
    let folder = std::fs::canonicalize(&folder).unwrap();
    let recipe = corpus_engine::Recipe::from_file(&added.recipe_path).expect("it loads");
    assert_eq!(recipe.corpus.id, "my-notes-2026");
    assert_eq!(recipe.corpus.name, "My Notes 2026");
    assert_eq!(
        recipe.corpus.custody,
        Some(corpus_engine::Custody::Personal)
    );
    assert_eq!(recipe.corpus.license, "", "no license is invented");
    assert!(!recipe.corpus.mesh_sharing);
    assert!(recipe.enrichment.is_none(), "no ontology is invented");
    assert!(matches!(
        &recipe.acquire,
        corpus_engine::recipe::AcquirerConfig::LocalFile { path, .. } if Path::new(path) == folder
    ));
    assert!(matches!(
        recipe.extract,
        corpus_engine::recipe::ExtractorConfig::Files {}
    ));
    assert!(matches!(
        recipe.chunk,
        corpus_engine::recipe::ChunkerConfig::Paragraph {
            max_chars: 2000,
            overlap_chars: 200
        }
    ));
    // `ceek-enrich validate <recipe>` passes it (exit 0).
    assert_eq!(
        crate::validate(&[added.recipe_path.display().to_string()]),
        0,
        "the written recipe passes validate"
    );

    // What it found: every file read, by kind, and every one not, by reason.
    let names: Vec<&str> = added
        .scan
        .readable
        .iter()
        .map(|r| r.name.as_str())
        .collect();
    assert_eq!(
        names,
        vec![
            "letter.txt",
            "notes.md",
            "report.pdf",
            "sub/letter.txt",
            "sub/minutes.markdown"
        ]
    );
    let unread: Vec<(&str, &str)> = added
        .scan
        .unread
        .iter()
        .map(|(n, w)| (n.as_str(), w.as_str()))
        .collect();
    assert_eq!(
        unread,
        vec![
            (
                ".git",
                "a hidden folder (its name starts with a dot), not opened"
            ),
            ("Makefile", "no extension, so its kind is unknown"),
            ("blank.pdf", "empty"),
            ("empty.txt", "empty"),
            ("latin1.txt", "not UTF-8 text"),
            ("photo.jpg", "no reader for .jpg files"),
        ]
    );

    let said = render(&added, PROGRAM);
    for expected in [
        "Will read: 5 files, ",
        "markdown (.md, .markdown)   2 files",
        "text (.txt, .text)          2 files",
        "PDF (.pdf)                  1 file ",
        "Will not read: 6",
        "photo.jpg   no reader for .jpg files",
        "latin1.txt  not UTF-8 text",
        "A PDF's pages are read at install, not now",
        "It is an ordinary file: open it and change anything.",
        "my-notes-2026, from the folder's name (`--id <id>` picks another)",
        "[acquire] type = \"local_file\", path = \"",
        "[extract] type = \"files\"",
        "[chunk] type = \"paragraph\", max_chars = 2000, overlap_chars = 200",
        "[index] fts = true, vector = true",
        "[corpus] custody = \"personal\"",
        "[corpus] mesh_sharing = false",
        "none written, because none is known. `ceek-enrich validate` will note it",
        "Next:\n  ceek-enrich install my-notes-2026\n",
        "ceek-enrich tool documents '{\"corpus\":\"my-notes-2026\",\"text_any\":[\"<a word you expect>\"]}'",
        "\n  ceek-enrich ask my-notes-2026 \"<question>\"\n",
        "each quote is checked against its file",
        "docs/ENRICH.md",
    ] {
        assert!(said.contains(expected), "missing `{expected}` in:\n{said}");
    }
    assert!(
        said.contains(&format!(
            "Wrote the recipe: {}",
            added.recipe_path.display()
        )),
        "{said}"
    );
    // The release names itself in every command it prints.
    let as_ceek = render(&added, "ceek");
    for expected in [
        "\n  ceek install my-notes-2026\n",
        "`ceek validate` will note it",
        "\n  ceek tool documents '{",
        "\n  ceek ask my-notes-2026 ",
        "`ceek guide` says",
    ] {
        assert!(
            as_ceek.contains(expected),
            "missing `{expected}` in:\n{as_ceek}"
        );
    }
}

/// The fault `files` answers, seen from `add`: `letter.txt` in two folders
/// is two files to read, each under its own path.
#[test]
fn two_files_of_one_name_in_different_folders_are_both_read() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("letters");
    write(&folder, "letter.txt", b"The first.\n");
    write(&folder, "1999/letter.txt", b"The second.\n");
    write(&folder, "2001/letter.txt", b"The third.\n");
    let added = add(&folder, None, &dir.path().join("recipes"), &[], PROGRAM).unwrap();
    let names: Vec<&str> = added
        .scan
        .readable
        .iter()
        .map(|r| r.name.as_str())
        .collect();
    assert_eq!(
        names,
        vec!["1999/letter.txt", "2001/letter.txt", "letter.txt"]
    );
    let said = render(&added, PROGRAM);
    assert!(said.contains("Will read: 3 files, "), "{said}");
    assert!(
        said.contains("Will not read: nothing. Every file there is read."),
        "{said}"
    );
}

#[test]
fn an_empty_folder_is_refused_and_nothing_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("empty");
    std::fs::create_dir_all(&folder).unwrap();
    let recipes = dir.path().join("recipes");
    let refused = add(&folder, None, &recipes, &[], PROGRAM).unwrap_err();
    assert!(
        refused.contains("nothing in ")
            && refused.contains("can be read, so no recipe was written")
            && refused.contains("The folder is empty."),
        "{refused}"
    );
    assert!(recipes_written(&recipes).is_empty());
}

/// `validate` passes a recipe whose folder holds nothing its extractor
/// reads, so `add` refuses such a folder itself, naming each file and why.
#[test]
fn a_folder_of_nothing_readable_is_refused_naming_each_file_and_why() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("pictures");
    write(&folder, "photo.jpg", b"\xff\xd8\xff\xe0");
    write(&folder, "sheet.XLSX", b"PK");
    write(&folder, "README", b"\x00\x01");
    write(&folder, "blank.md", b"\n\n");
    let recipes = dir.path().join("recipes");
    let refused = add(&folder, None, &recipes, &[], PROGRAM).unwrap_err();
    for expected in [
        "can be read, so no recipe was written",
        "`add` reads .md, .markdown, .txt, .text, .pdf, .docx, ",
        "photo.jpg   no reader for .jpg files",
        "sheet.XLSX  not an Office file, or one that is damaged",
        "README      no extension, so its kind is unknown",
        "blank.md    empty",
    ] {
        assert!(
            refused.contains(expected),
            "missing `{expected}` in:\n{refused}"
        );
    }
    assert!(recipes_written(&recipes).is_empty());
}

#[test]
fn an_id_already_taken_is_refused_and_the_recipe_there_is_left_as_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let recipes = dir.path().join("recipes");
    let folder = dir.path().join("a").join("notes");
    write(&folder, "one.md", b"# One\n\nFirst.\n");
    let first = add(&folder, None, &recipes, &[], PROGRAM).unwrap();
    let before = std::fs::read(&first.recipe_path).unwrap();

    // The same folder again: refused, saying it reads this folder.
    let again = add(&folder, None, &recipes, &[], PROGRAM).unwrap_err();
    for expected in [
        "a recipe with the id `notes` is already at ",
        "nothing was written",
        "It reads this same folder.",
        "--id <another-id>",
        "ceek-enrich update ",
        "ceek-enrich install notes",
    ] {
        assert!(
            again.contains(expected),
            "missing `{expected}` in:\n{again}"
        );
    }

    // Another folder of the same name: refused, saying what the first reads.
    let other = dir.path().join("b").join("notes");
    write(&other, "two.txt", b"Second.\n");
    let refused = add(&other, None, &recipes, &[], PROGRAM).unwrap_err();
    assert!(
        refused.contains("a recipe with the id `notes` is already at ")
            && refused.contains(", not this folder."),
        "{refused}"
    );
    assert_eq!(
        std::fs::read(&first.recipe_path).unwrap(),
        before,
        "the recipe already there is not overwritten"
    );
    assert_eq!(recipes_written(&recipes), vec![recipes.join("notes")]);

    // The way out the refusal names: another id.
    let second = add(&other, Some("notes-b"), &recipes, &[], PROGRAM).unwrap();
    assert_eq!(second.id, "notes-b");
    assert!(render(&second, PROGRAM).contains("notes-b, as given"));

    // An id ceek ships a recipe under is refused too.
    let shipped = ["wessex-hoard"];
    let refused = add(&other, Some("wessex-hoard"), &recipes, &shipped, PROGRAM).unwrap_err();
    assert!(
        refused.contains("`wessex-hoard` is the id of a recipe ceek-enrich ships")
            && refused.contains("Nothing was written"),
        "{refused}"
    );
    assert!(!recipes.join("wessex-hoard").exists());
}

#[test]
fn a_folder_that_is_not_there_or_is_a_file_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let recipes = dir.path().join("recipes");
    let missing = add(&dir.path().join("nowhere"), None, &recipes, &[], PROGRAM).unwrap_err();
    assert!(
        missing.contains("does not exist; nothing was written"),
        "{missing}"
    );
    write(dir.path(), "one.md", b"# One\n");
    let file = add(&dir.path().join("one.md"), None, &recipes, &[], PROGRAM).unwrap_err();
    assert!(
        file.contains("is a file, and `add` takes a folder"),
        "{file}"
    );
    assert!(recipes_written(&recipes).is_empty());
}

#[test]
fn an_id_is_made_from_the_folder_s_name_or_asked_for() {
    assert_eq!(
        id_from_name(Path::new("/x/Board Minutes (2024-25)"), PROGRAM).unwrap(),
        "board-minutes-2024-25"
    );
    assert_eq!(
        id_from_name(Path::new("/x/notes"), PROGRAM).unwrap(),
        "notes"
    );
    let none = id_from_name(Path::new("/x/日記"), PROGRAM).unwrap_err();
    assert!(
        none.contains("no id can be made from the folder's name")
            && none.contains("--id <id>")
            && none.contains("nothing was written"),
        "{none}"
    );
    assert_eq!(checked_id("my-notes-2").unwrap(), "my-notes-2");
    for bad in ["My Notes", "a:b", "-a", "a-", "", "a/b", "a_b"] {
        assert!(checked_id(bad).is_err(), "`{bad}` must be refused");
    }
    // A folder whose name gives no id is refused before anything is written.
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("日記");
    write(&folder, "a.txt", b"Alpha.\n");
    let recipes = dir.path().join("recipes");
    assert!(add(&folder, None, &recipes, &[], PROGRAM).is_err());
    assert!(recipes_written(&recipes).is_empty());
    assert!(add(&folder, Some("diary"), &recipes, &[], PROGRAM).is_ok());
}

/// A file the person may not open is listed with the system's reason, and
/// the rest are read.
#[cfg(unix)]
#[test]
fn a_file_that_cannot_be_opened_is_listed_with_the_reason() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("notes");
    write(&folder, "open.txt", b"Readable.\n");
    write(&folder, "locked.txt", b"Not readable.\n");
    let locked = folder.join("locked.txt");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read(&locked).is_ok() {
        // Root opens any file: the case cannot be made here.
        return;
    }
    let added = add(&folder, None, &dir.path().join("recipes"), &[], PROGRAM).unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(added.scan.readable.len(), 1);
    assert_eq!(added.scan.unread.len(), 1);
    assert_eq!(added.scan.unread[0].0, "locked.txt");
    assert!(
        added.scan.unread[0].1.starts_with("could not be opened: "),
        "{:?}",
        added.scan.unread
    );
}

#[test]
fn a_web_address_is_fetched_and_its_record_named_from_its_title() {
    assert!(is_web_address("https://example.org/watch?v=1"));
    assert!(is_web_address("HTTP://example.org/a.mp3"));
    assert!(!is_web_address("notes"));
    let one = [serde_json::json!({ "title": "Digging a Well: Part 1 (2024)" })];
    assert_eq!(
        fetched_id(&one, None).as_deref(),
        Some("digging-a-well-part-1-2024")
    );
    assert_eq!(fetched_id(&one, Some("well")).as_deref(), Some("well"));
    let many = [
        serde_json::json!({ "title": "One", "playlist_title": "Village talks" }),
        serde_json::json!({ "title": "Two", "playlist_title": "Village talks" }),
    ];
    assert_eq!(fetched_id(&many, None).as_deref(), Some("village-talks"));
    let long = [serde_json::json!({ "title": "word ".repeat(30) })];
    let id = fetched_id(&long, None).unwrap();
    assert!(id.len() <= LONGEST_FETCHED_ID && !id.ends_with('-'), "{id}");
    assert_eq!(
        fetched_id(&[serde_json::json!({ "title": "!!" })], None),
        None
    );
}

#[test]
fn sound_and_video_are_read_and_said_to_be_heard_at_install() {
    let dir = tempfile::tempdir().unwrap();
    let recipes = tempfile::tempdir().unwrap();
    write(dir.path(), "talk.mp3", b"sound");
    write(dir.path(), "visit.mp4", b"pictures");
    let added = add(dir.path(), Some("talks"), recipes.path(), &[], PROGRAM).unwrap();
    let shown = render(&added, PROGRAM);
    assert!(shown.contains("sound and video (.mp3, .mp4)"), "{shown}");
    assert!(
        shown.contains("heard at install by the speech-to-text model under [transcribe]"),
        "{shown}"
    );
}
