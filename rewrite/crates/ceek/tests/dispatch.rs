//! Typed host command boundary: version and capabilities, allowed roots and
//! exact selectors, CLI equality, and archive inspection after full refresh.
use ceek::api::{
    Capability, CitationInput, Envelope, ExactSelector, Host, HostError, Operation,
    PROTOCOL_VERSION, Reply, Request,
};
use ceek::history::{Journal, State};
use corpus_protocol::{Citation, CorpusRef, Query};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(name)
}

fn run_cli(cwd: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_ceek"))
        .current_dir(cwd)
        .env_clear()
        .args(args)
        .output()
        .unwrap()
}

fn cli_ok(cwd: &Path, args: &[&str]) -> Value {
    let out = run_cli(cwd, args);
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

fn cli_fail(cwd: &Path, args: &[&str]) -> String {
    let out = run_cli(cwd, args);
    assert!(
        !out.status.success(),
        "{args:?} unexpectedly succeeded: {}",
        String::from_utf8_lossy(&out.stdout)
    );
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn build_request(root: &Path, recipe: &Path, source: &Path, refresh: bool) -> Request {
    Request::Build {
        root: root.to_path_buf(),
        recipe: recipe.to_path_buf(),
        source: source.to_path_buf(),
        metadata: None,
        refresh,
        reader_model: None,
        local_reader_port: None,
    }
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        assert!(entry.file_type().unwrap().is_file());
        fs::copy(entry.path(), to.join(entry.file_name())).unwrap();
    }
}

#[test]
fn cli_and_direct_calls_match() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path();
    let root = cwd.join("a");
    let recipe = fixture("falkirk").join("recipe.json");
    let source = fixture("falkirk").join("source");
    let host = Host::new(Capability::Writer)
        .allowing(cwd)
        .allowing(fixture("falkirk"));

    // Build through the host and through the CLI.
    let reply = host
        .dispatch(
            PROTOCOL_VERSION,
            build_request(&root, &recipe, &source, false),
        )
        .unwrap();
    assert!(matches!(reply, Reply::CorpusRef(_)));
    let direct = serde_json::to_value(&reply).unwrap();
    let cli = cli_ok(
        cwd,
        &[
            "--root",
            root.to_str().unwrap(),
            "build",
            recipe.to_str().unwrap(),
            source.to_str().unwrap(),
        ],
    );
    assert_eq!(direct, cli);

    // Capabilities are the same value through both entry points.
    let caps = host
        .dispatch(PROTOCOL_VERSION, Request::Capabilities)
        .unwrap();
    assert_eq!(
        serde_json::to_value(&caps).unwrap(),
        cli_ok(cwd, &["capabilities"])
    );

    // Ask through the host and through the CLI.
    let reply = host
        .dispatch(
            PROTOCOL_VERSION,
            Request::Ask {
                root: root.clone(),
                field: "tram.cost".into(),
                subject: None,
                value: None,
            },
        )
        .unwrap();
    let Reply::Receipt(receipt) = &reply else {
        panic!("expected receipt");
    };
    assert_eq!(
        serde_json::to_value(&reply).unwrap(),
        cli_ok(cwd, &["--root", root.to_str().unwrap(), "ask", "tram.cost"])
    );
    let pin = receipt.answer.rows[0].cite.clone();

    // Reopen the exact citation through the host and through a CLI file.
    let reply = host
        .dispatch(
            PROTOCOL_VERSION,
            Request::Read {
                root: root.clone(),
                citation: CitationInput::Exact(ExactSelector::from_citation(&pin)),
            },
        )
        .unwrap();
    let citation_file = cwd.join("citation.json");
    fs::write(&citation_file, serde_json::to_vec(&pin).unwrap()).unwrap();
    assert_eq!(
        serde_json::to_value(&reply).unwrap(),
        cli_ok(
            cwd,
            &[
                "--root",
                root.to_str().unwrap(),
                "read",
                citation_file.to_str().unwrap(),
            ]
        )
    );
}

#[test]
fn capabilities_negotiate_version_and_operations() {
    let reader = Host::new(Capability::ReadOnly);
    let caps = match reader
        .dispatch(PROTOCOL_VERSION, Request::Capabilities)
        .unwrap()
    {
        Reply::Capabilities(caps) => caps,
        _ => panic!("expected capabilities"),
    };
    assert_eq!(caps.version, PROTOCOL_VERSION);
    assert!(caps.read_only);
    assert_eq!(caps.capability, Capability::ReadOnly);
    assert!(caps.operations.contains(&Operation::Ask));
    assert!(caps.operations.contains(&Operation::Read));
    assert!(caps.operations.contains(&Operation::InspectArchive));
    assert!(!caps.operations.contains(&Operation::Install));
    assert!(!caps.operations.contains(&Operation::Build));
    assert!(!caps.operations.contains(&Operation::Refresh));

    let writer = Host::new(Capability::Writer);
    let caps = match writer
        .dispatch(PROTOCOL_VERSION, Request::Capabilities)
        .unwrap()
    {
        Reply::Capabilities(caps) => caps,
        _ => panic!("expected capabilities"),
    };
    assert!(!caps.read_only);
    assert!(caps.operations.contains(&Operation::Install));
    assert!(caps.operations.contains(&Operation::Build));
    assert!(caps.operations.contains(&Operation::Refresh));
    assert!(caps.operations.contains(&Operation::InspectArchive));

    // A wrong version is refused before capabilities or paths are considered.
    let wrong = PROTOCOL_VERSION + 1;
    let err = writer.dispatch(wrong, Request::Capabilities).unwrap_err();
    assert!(
        matches!(
            err,
            HostError::UnsupportedVersion {
                requested,
                supported
            } if requested == wrong && supported == PROTOCOL_VERSION
        ),
        "{err:?}"
    );
    let err = reader
        .call(&Envelope {
            version: wrong,
            request: Request::Capabilities,
        })
        .unwrap_err();
    assert!(
        matches!(err, HostError::UnsupportedVersion { .. }),
        "{err:?}"
    );
}

#[test]
fn install_is_denied_to_a_reader_before_io() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path();
    let root = cwd.join("store");
    let recipe = fixture("falkirk").join("recipe.json");
    let source = fixture("falkirk").join("source");
    let writer = Host::new(Capability::Writer)
        .allowing(cwd)
        .allowing(fixture("falkirk"));
    let Reply::CorpusRef(at) = writer
        .dispatch(
            PROTOCOL_VERSION,
            build_request(&root, &recipe, &source, false),
        )
        .unwrap()
    else {
        panic!("expected corpus reference");
    };
    let package = cwd.join("package");
    let Reply::CorpusRef(packed) = writer
        .dispatch(
            PROTOCOL_VERSION,
            Request::Pack {
                root: root.clone(),
                directory: package.clone(),
            },
        )
        .unwrap()
    else {
        panic!("expected corpus reference");
    };
    assert_eq!(packed, at);
    let reference = cwd.join("reference.json");
    fs::write(&reference, serde_json::to_vec(&at).unwrap()).unwrap();

    let reader = Host::new(Capability::ReadOnly).allowing(cwd);
    // A read-only host may verify the package.
    let verified = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::VerifyPackage {
                package: package.clone(),
                reference: reference.clone(),
            },
        )
        .unwrap();
    assert_eq!(verified, Reply::CorpusRef(at.clone()));

    let clean = cwd.join("clean");
    let err = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::Install {
                root: clean.clone(),
                directory: package.clone(),
                reference: reference.clone(),
            },
        )
        .unwrap_err();
    assert!(
        matches!(
            err,
            HostError::CapabilityDenied {
                capability: Capability::ReadOnly,
                operation: Operation::Install
            }
        ),
        "{err:?}"
    );
    assert!(!clean.exists(), "denied install must not create the root");

    let err = cli_fail(
        cwd,
        &[
            "--read-only",
            "--root",
            clean.to_str().unwrap(),
            "install",
            package.to_str().unwrap(),
            reference.to_str().unwrap(),
        ],
    );
    assert!(
        err.contains("read-only") || err.contains("install"),
        "{err}"
    );
    assert!(
        !clean.exists(),
        "denied CLI install must not create the root"
    );
}

#[test]
fn unapproved_paths_and_missing_selectors_refuse_before_io() {
    let temp = tempfile::tempdir().unwrap();
    let approved = temp.path().join("approved");
    fs::create_dir(&approved).unwrap();
    let outside = temp.path().join("outside");
    let host = Host::new(Capability::Writer).allowing(&approved);
    let root = approved.join("root");

    // The root is approved but the recipe is not. Refuse before reading the
    // recipe or creating the root.
    let err = host
        .dispatch(
            PROTOCOL_VERSION,
            Request::Build {
                root: root.clone(),
                recipe: outside.join("recipe.json"),
                source: outside.join("source"),
                metadata: None,
                refresh: false,
                reader_model: None,
                local_reader_port: None,
            },
        )
        .unwrap_err();
    assert!(matches!(err, HostError::PathDenied { .. }), "{err:?}");
    assert!(!root.exists());
    assert!(!outside.exists());

    // Missing or partial exact selectors refuse before opening the root.
    let reader = Host::new(Capability::ReadOnly).allowing(&approved);
    let missing = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::Read {
                root: root.clone(),
                citation: CitationInput::Exact(ExactSelector::default()),
            },
        )
        .unwrap_err();
    assert!(
        matches!(missing, HostError::MissingSelector("at")),
        "{missing:?}"
    );
    assert!(!root.exists());

    let partial = ExactSelector {
        at: Some(CorpusRef {
            version: corpus_protocol::VERSION,
            corpus: "synthetic".into(),
            revision: "0".repeat(64),
        }),
        ..ExactSelector::default()
    };
    let missing = reader
        .dispatch(
            PROTOCOL_VERSION,
            Request::Read {
                root: root.clone(),
                citation: CitationInput::Exact(partial),
            },
        )
        .unwrap_err();
    assert!(
        matches!(missing, HostError::MissingSelector("document")),
        "{missing:?}"
    );
    assert!(!root.exists());
}

#[test]
fn archive_after_refresh_recomputes_inspection_states() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path();
    let source = cwd.join("source");
    copy_dir(&fixture("falkirk").join("source"), &source);
    let recipe = fixture("falkirk").join("recipe.json");
    let root = cwd.join("a");
    let host = Host::new(Capability::Writer)
        .allowing(cwd)
        .allowing(fixture("falkirk"));
    let Reply::CorpusRef(a) = host
        .dispatch(
            PROTOCOL_VERSION,
            build_request(&root, &recipe, &source, false),
        )
        .unwrap()
    else {
        panic!("expected corpus reference");
    };

    // Keep the same query through the host and the CLI; the journals match.
    let journal_path = cwd.join("journal.json");
    let query = Query::field("tram.cost");
    let reply = host
        .dispatch(
            PROTOCOL_VERSION,
            Request::KeepQuery {
                root: root.clone(),
                journal: journal_path.clone(),
                name: "cost".into(),
                query: query.clone(),
            },
        )
        .unwrap();
    let Reply::Journal(journal) = &reply else {
        panic!("expected journal");
    };
    let kept_receipt = journal.kept[0].receipt.clone();
    let old_pin: Citation = kept_receipt.answer.rows[0].cite.clone();
    assert_eq!(kept_receipt.answer.rows[0].fact.value, "£223,400");
    let cli_journal = cwd.join("cli-journal.json");
    let cli_keep = cli_ok(
        cwd,
        &[
            "--root",
            root.to_str().unwrap(),
            "keep",
            cli_journal.to_str().unwrap(),
            "cost",
            "tram.cost",
        ],
    );
    assert_eq!(serde_json::to_value(&reply).unwrap(), cli_keep);

    // Change one word and damage the checkpoints. Incremental build refuses;
    // a full refresh bypasses the checkpoints and moves CURRENT.
    let edited = source.join("act-and-construction.md");
    let text = fs::read_to_string(&edited).unwrap();
    let text = text.replace("£223,400", "£224,400");
    assert!(text.contains("£224,400"));
    fs::write(&edited, text).unwrap();
    let checkpoints: Vec<_> = fs::read_dir(root.join("checkpoints"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    assert!(!checkpoints.is_empty());
    for file in checkpoints {
        let mut value: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        value[0] = json!("0");
        fs::write(&file, serde_json::to_vec(&value).unwrap()).unwrap();
    }
    let err = host
        .dispatch(
            PROTOCOL_VERSION,
            build_request(&root, &recipe, &source, false),
        )
        .unwrap_err();
    assert!(matches!(err, HostError::Operation(_)), "{err:?}");
    assert!(
        format!("{err:#}").contains("invalid reader checkpoint"),
        "{err:#}"
    );

    let cli_refreshed = cli_ok(
        cwd,
        &[
            "--root",
            root.to_str().unwrap(),
            "build",
            recipe.to_str().unwrap(),
            source.to_str().unwrap(),
            "--refresh",
        ],
    );
    let b: CorpusRef = serde_json::from_value(cli_refreshed.clone()).unwrap();
    assert_ne!(b, a);
    let direct_refresh = host
        .dispatch(
            PROTOCOL_VERSION,
            build_request(&root, &recipe, &source, true),
        )
        .unwrap();
    assert_eq!(direct_refresh, Reply::CorpusRef(b.clone()));
    assert_eq!(
        serde_json::to_value(&direct_refresh).unwrap(),
        cli_refreshed
    );

    // The old citation still opens at its own revision; current answers move.
    let old = host
        .dispatch(
            PROTOCOL_VERSION,
            Request::Read {
                root: root.clone(),
                citation: CitationInput::Exact(ExactSelector::from_citation(&old_pin)),
            },
        )
        .unwrap();
    let Reply::Passage(old_passage) = old else {
        panic!("expected passage");
    };
    assert!(old_passage.quote.contains("£223,400"));
    let Reply::Receipt(now) = host
        .dispatch(
            PROTOCOL_VERSION,
            Request::Ask {
                root: root.clone(),
                field: "tram.cost".into(),
                subject: None,
                value: None,
            },
        )
        .unwrap()
    else {
        panic!("expected receipt");
    };
    assert_eq!(now.answer.rows[0].fact.value, "£224,400");

    // Updating the journal archives the prior finding and moves the kept
    // receipt. CLI and direct call return the same update.
    let reply = host
        .dispatch(
            PROTOCOL_VERSION,
            Request::UpdateJournal {
                root: root.clone(),
                journal: journal_path.clone(),
            },
        )
        .unwrap();
    let Reply::Update(update) = &reply else {
        panic!("expected update");
    };
    assert!(update.changed);
    assert_eq!(update.at, b);
    assert_eq!(
        update.journal.kept[0].receipt.answer.rows[0].fact.value,
        "£224,400"
    );
    assert_eq!(update.journal.findings.len(), 1);
    assert_eq!(update.journal.findings[0].receipt, kept_receipt);
    assert_eq!(update.journal.findings[0].state, State::NeedsReview);
    assert!(update.journal.findings[0].source_changed);
    assert!(update.journal.findings[0].answer_changed);
    let cli_update = cli_ok(
        cwd,
        &[
            "--root",
            root.to_str().unwrap(),
            "update-journal",
            cli_journal.to_str().unwrap(),
        ],
    );
    assert_eq!(serde_json::to_value(&reply).unwrap(), cli_update);

    // Inspection verifies the journal and reports the recomputed state even
    // when the stored finding was edited to look archived and unchanged.
    let inspected = host
        .dispatch(
            PROTOCOL_VERSION,
            Request::InspectArchive {
                root: root.clone(),
                journal: journal_path.clone(),
            },
        )
        .unwrap();
    let Reply::Archive(archive) = &inspected else {
        panic!("expected archive");
    };
    assert_eq!(archive.at, b);
    assert_eq!(archive.journal.findings[0].state, State::NeedsReview);

    let mut tampered: Value = serde_json::from_slice(&fs::read(&journal_path).unwrap()).unwrap();
    tampered["findings"][0]["state"] = json!("archived");
    tampered["findings"][0]["source_changed"] = json!(false);
    tampered["findings"][0]["answer_changed"] = json!(false);
    fs::write(&journal_path, serde_json::to_vec(&tampered).unwrap()).unwrap();
    let tampered_bytes = fs::read(&journal_path).unwrap();
    let recomputed = host
        .dispatch(
            PROTOCOL_VERSION,
            Request::InspectArchive {
                root: root.clone(),
                journal: journal_path.clone(),
            },
        )
        .unwrap();
    let Reply::Archive(archive) = &recomputed else {
        panic!("expected archive");
    };
    assert_eq!(archive.journal.findings[0].state, State::NeedsReview);
    assert!(archive.journal.findings[0].source_changed);
    assert!(archive.journal.findings[0].answer_changed);
    assert_eq!(fs::read(&journal_path).unwrap(), tampered_bytes);
    assert_eq!(
        serde_json::to_value(&recomputed).unwrap(),
        cli_ok(
            cwd,
            &[
                "--root",
                root.to_str().unwrap(),
                "archive",
                journal_path.to_str().unwrap(),
            ]
        )
    );

    // A forged archived answer is refused and the journal stays untouched.
    tampered["findings"][0]["receipt"]["answer"]["rows"][0]["fact"]["value"] = json!("£999,999");
    fs::write(&journal_path, serde_json::to_vec(&tampered).unwrap()).unwrap();
    let forged_bytes = fs::read(&journal_path).unwrap();
    let err = host
        .dispatch(
            PROTOCOL_VERSION,
            Request::InspectArchive {
                root: root.clone(),
                journal: journal_path.clone(),
            },
        )
        .unwrap_err();
    assert!(matches!(err, HostError::Operation(_)), "{err:?}");
    assert!(
        format!("{err:#}").contains("receipt does not match its snapshot"),
        "{err:#}"
    );
    assert_eq!(fs::read(&journal_path).unwrap(), forged_bytes);

    // The journal type remains serializable in the reply.
    let _: Journal = journal.clone();
}
