// SPDX-License-Identifier: AGPL-3.0-or-later
//! The sample that ships already read, as a newcomer with no model meets it:
//! `guide` offers two commands, the install takes the record from inside the
//! program and says what it cannot do without a model, and the typed question
//! returns the two gold coins with their quotes and tokens that open.
//!
//! No test here starts a model server or names a reachable one.

use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;

const ID: &str = "wessex-hoard-read";

/// The binary on a fresh data root and config folder, with the model service
/// pointed at a port nothing listens on.
fn run(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ceek-enrich"))
        .args(args)
        .env("SOVEREIGN_DATA_DIR", root.join("data"))
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env("SOVEREIGN_DAEMON_URL", "http://127.0.0.1:9")
        .env_remove("SVRNMESH_DATA_DIR")
        .env_remove("SVRNMESH_DAEMON_URL")
        .env_remove("CEEK_MODELS")
        .output()
        .unwrap()
}

fn text(out: &Output) -> String {
    format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn models_file(root: &Path, body: &str) {
    // Where the program reads it (`full_install::default_models_path`).
    let dir = root.join("config").join("ceek");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("models.toml"), body).unwrap();
}

/// The words of a command line the guide prints: split at spaces, a
/// single-quoted stretch kept whole, as a shell reads it.
fn shell_words(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quoted = false;
    for c in line.chars() {
        match c {
            '\'' => quoted = !quoted,
            ' ' if !quoted => {
                if !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
            }
            c => word.push(c),
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

#[test]
fn with_no_models_file_the_guides_two_commands_give_the_gold_coins() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();

    // The guide, run first: the offer comes before its steps.
    let guide = run(root, &["guide", "--json"]);
    assert!(guide.status.success(), "{}", text(&guide));
    let guide: Value = serde_json::from_slice(&guide.stdout).expect("guide --json");
    let commands: Vec<Vec<String>> = guide["first_look"]["commands"]
        .as_array()
        .expect("with no models file the guide offers the read sample first")
        .iter()
        .map(|c| shell_words(c.as_str().unwrap()))
        .collect();
    assert_eq!(commands.len(), 2, "{commands:?}");
    assert_eq!(commands[0], ["ceek-enrich", "install", ID]);
    assert_eq!(commands[1][..4], ["ceek-enrich", "ask", ID, "--query"]);

    // Its first command, as printed: the install, with no model anywhere.
    let args: Vec<&str> = commands[0][1..].iter().map(String::as_str).collect();
    let install = run(root, &args);
    let said = text(&install);
    assert!(install.status.success(), "install failed:\n{said}");
    assert!(
        said.contains("installed wessex-hoard-read from layers (20 chunks, 20 vectors"),
        "{said}"
    );
    // Who read it, since it was not the user's model.
    assert!(
        said.contains("read by qwen/qwen4-35b-a3b on 2026-12-20, not by a model of yours"),
        "{said}"
    );
    // What it cannot do without a model, each named with what to write.
    assert!(said.contains("no embed model is named"), "{said}");
    assert!(
        said.contains("not possible yet: search by meaning")
            && said.contains("[embed]")
            && said.contains("model = \"Qwen3-Embedding-0.6B\""),
        "{said}"
    );
    assert!(
        said.contains("not possible yet: a question in plain words") && said.contains("[query]"),
        "{said}"
    );
    assert!(said.contains("models.toml"), "{said}");
    // The layers carry the reader's verdict on each document, so the limit
    // an install of them named before is not named.
    assert!(
        said.contains(
            "its layers carry the reader's account of each document (20 document(s), a reader \
             judged 20)"
        ),
        "{said}"
    );
    assert!(!said.contains("not possible from"), "{said}");

    assert!(
        said.contains("its documents are named where they are on this machine, under"),
        "{said}"
    );

    // Its second command, as printed: the typed question.
    let mut args: Vec<&str> = commands[1][1..].iter().map(String::as_str).collect();
    args.push("--json");
    let ask = run(root, &args);
    assert!(ask.status.success(), "ask failed:\n{}", text(&ask));
    let answer: Value = serde_json::from_slice(&ask.stdout).expect("ask --json");
    assert_eq!(answer["answer"], "stated", "{answer}");
    // Each row's document is the newcomer's own copy of the source, which
    // the install wrote beside the recipe: not a path of the machine that
    // read the record, and not a relative name.
    let shown = String::from_utf8_lossy(&ask.stdout);
    assert!(
        shown.contains("/data/recipes/wessex-hoard-read/wessex-hoard.md#ordinal="),
        "{shown}"
    );
    assert!(
        !shown.contains("{source}") && !shown.contains("ceek-sample"),
        "{shown}"
    );
    // Nothing above the answer says the record has no reader: it printed
    // "no reader (--no-reader): ... no read claims" over a reader's claims,
    // then, before the layers carried the reader's account, "from layers:
    // ... no document counts as judged by a reader".
    let above = String::from_utf8_lossy(&ask.stderr);
    assert!(!above.contains("no read claims"), "{above}");
    assert!(!above.contains("from layers:"), "{above}");
    // What was searched, as the store the reader built says it: it counted
    // 0 documents from the layers before.
    assert_eq!(answer["coverage"]["documents_naming"], 20, "{answer}");
    assert_eq!(answer["coverage"]["documents_judged"], 20, "{answer}");
    let rows = answer["rows"].as_array().expect("rows");
    let mut names: Vec<&str> = rows.iter().map(|r| r["name"].as_str().unwrap()).collect();
    names.sort_unstable();
    assert_eq!(
        names,
        [
            "Coenwulf gold mancus (Wessex Down 5)",
            "Offa gold imitation dinar (Wessex Down 4)"
        ]
    );
    for row in rows {
        let cite = &row["cites"][0];
        assert!(cite["quote"].as_str().is_some_and(|q| q.contains("gold")));
        assert!(
            cite["token"]
                .as_str()
                .is_some_and(|t| t.starts_with("cite:wessex-hoard-read:atlas:")),
            "{cite}"
        );
    }

    // A token opens: `check` holds a sentence by the words its token cites,
    // and names a token the record never issued.
    let token = rows[0]["cites"][0]["token"].as_str().unwrap();
    let check = |token: &str| {
        let call = serde_json::json!({
            "corpus": ID,
            "question": "Which coins are made of gold?",
            "answer": format!("This coin is gold [{token}]."),
        })
        .to_string();
        text(&run(root, &["tool", "check", &call]))
    };
    let held = check(token);
    assert!(
        held.contains("Every sentence is held") && held.contains("cites: \"A gold"),
        "{held}"
    );
    let never = check(&format!("{}-never", token));
    assert!(never.contains("FAULT"), "{never}");

    // A question about a record that no claim answers: the scholar Efe has
    // no attribution. The store the reader built says the record was
    // searched and does not state it, naming the reader and the 20
    // documents it read; from the layers this came back `not searched`
    // ("derived documents disagree with the stamped count") until they
    // carried the reader's account.
    let absent = r#"{"target_type":"attribution","relations":[{"relation":"attribution.scholar","other_type":"person","other_name":"Efe"}]}"#;
    let ask = run(root, &["ask", ID, "--query", absent, "--json"]);
    assert!(ask.status.success(), "ask failed:\n{}", text(&ask));
    let answer: Value = serde_json::from_slice(&ask.stdout).expect("ask --json");
    assert_eq!(answer["answer"], "searched, not found", "{answer}");
    let why = answer["answer_why"].as_str().unwrap_or_default();
    assert!(
        why.contains(
            "the document reader (qwen/qwen4-35b-a3b) read every one of the corpus's 20 document(s)"
        ),
        "{why}"
    );

    // Installed, the guide offers the question alone.
    let guide = run(root, &["guide", "--json"]);
    let guide: Value = serde_json::from_slice(&guide.stdout).expect("guide --json");
    assert_eq!(
        guide["first_look"]["commands"].as_array().map(Vec::len),
        Some(1)
    );
}

/// With an embed model named, the layer install's embed-space check runs as
/// for any layer install: the model the layers were embedded with passes
/// (its server is never called: the seed table travels in the layers), and
/// another name is refused before anything is installed, naming both spaces
/// (the same model under another spelling is another name: the stamp is the
/// name) or, for a model with no declared space, naming it.
#[test]
fn a_named_embed_model_is_still_checked_against_the_layers() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let embed = |model: &str| {
        models_file(
            root,
            &format!("[embed]\nmodel = \"{model}\"\nbase_url = \"http://127.0.0.1:9\"\n"),
        );
    };
    embed("qwen3-embedding-0.6b");
    let refused = run(root, &["install", ID]);
    let said = text(&refused);
    assert_eq!(refused.status.code(), Some(1), "{said}");
    assert!(
        said.contains(
            "the corpus's embed space is Qwen3-Embedding-0.6B/1024d, this machine's is \
             qwen3-embedding-0.6b/1024d"
        ),
        "{said}"
    );
    assert!(!root.join("data/indexes").join(ID).exists());

    embed("some-other-embedder");
    let refused = run(root, &["install", ID]);
    let said = text(&refused);
    assert_eq!(refused.status.code(), Some(1), "{said}");
    assert!(
        said.contains("some-other-embedder has no declared space"),
        "{said}"
    );
    assert!(!root.join("data/indexes").join(ID).exists());

    embed("Qwen3-Embedding-0.6B");
    let installed = run(root, &["install", ID]);
    let said = text(&installed);
    assert!(installed.status.success(), "{said}");
    assert!(!said.contains("no embed model is named"), "{said}");
    assert!(
        !said.contains("not possible yet: search by meaning"),
        "{said}"
    );
    // [query] is still unset, and still named.
    assert!(
        said.contains("not possible yet: a question in plain words"),
        "{said}"
    );
}
