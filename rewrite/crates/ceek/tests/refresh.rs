//! Full refresh re-reads every eligible document while keeping the writer
//! lock, promotion path and immutable revisions of an incremental build.
use ceek_corpus::{Recipe, Step, Store};
use ceek_records::{Finding, Reader};
use corpus_protocol::{Citation, Custody, Document, Query, Read, Refusal};
use std::{
    cell::Cell,
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::{Duration, Instant},
};

struct Probe {
    calls: Cell<usize>,
}
impl Reader for Probe {
    fn read(&self, _doc: &Document) -> Result<Vec<Finding>, Refusal> {
        self.calls.set(self.calls.get() + 1);
        Ok(vec![])
    }
}

fn model_inputs() -> (Recipe, Vec<Document>) {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/falkirk");
    let recipe = Recipe::load(&fixture.join("model.json")).unwrap();
    let docs = recipe.sources(&fixture.join("source")).unwrap();
    (recipe, docs)
}
fn pattern_inputs() -> (Recipe, Vec<Document>) {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/falkirk");
    let recipe = Recipe::load(&fixture.join("recipe.json")).unwrap();
    let docs = recipe.sources(&fixture.join("source")).unwrap();
    (recipe, docs)
}
fn tree(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(dir: &Path, base: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            if entry.file_type().unwrap().is_dir() {
                walk(&path, base, out);
            } else {
                out.insert(
                    path.strip_prefix(base).unwrap().to_path_buf(),
                    fs::read(&path).unwrap(),
                );
            }
        }
    }
    let mut out = BTreeMap::new();
    if root.exists() {
        walk(root, root, &mut out);
    }
    out
}

#[test]
fn incremental_builds_reuse_checkpoints_and_refresh_rereads_every_document() {
    let (mut recipe, docs) = model_inputs();
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path());
    let probe = Probe {
        calls: Cell::new(0),
    };
    let build =
        |docs: &[Document]| store.build_with_reader(&recipe, docs.to_vec(), &probe, "one".into());
    let first = build(&docs).unwrap();
    assert_eq!(probe.calls.get(), 5);
    assert_eq!(build(&docs).unwrap().reference(), first.reference());
    assert_eq!(probe.calls.get(), 5);

    let mut text_changed = docs.clone();
    text_changed[0].text.push('!');
    build(&text_changed).unwrap();
    assert_eq!(probe.calls.get(), 6);

    let mut meta_changed = docs.clone();
    meta_changed[1]
        .metadata
        .insert("edition".into(), "B".into());
    build(&meta_changed).unwrap();
    assert_eq!(probe.calls.get(), 7);

    // Restoring the original inputs hits the original checkpoints.
    build(&docs).unwrap();
    assert_eq!(probe.calls.get(), 7);

    // A full refresh ignores existing checkpoints even for identical inputs.
    let refreshed = store
        .refresh_with_reader(&recipe, docs.clone(), &probe, "one".into())
        .unwrap();
    assert_eq!(probe.calls.get(), 12);
    assert_eq!(refreshed.reference(), first.reference());

    let changed = store
        .refresh_with_reader(&recipe, text_changed.clone(), &probe, "one".into())
        .unwrap();
    assert_eq!(probe.calls.get(), 17);
    assert_ne!(changed.reference(), first.reference());

    // The reader stamp is pinned in the recipe, so a changed reader makes a
    // new graph revision while the old revision remains readable.
    let restamped = store
        .refresh_with_reader(&recipe, text_changed.clone(), &probe, "two".into())
        .unwrap();
    assert_eq!(probe.calls.get(), 22);
    assert_ne!(restamped.reference(), changed.reference());
    assert_eq!(
        store
            .revision(&changed.reference().revision)
            .unwrap()
            .reference(),
        changed.reference()
    );
    assert!(
        store
            .refresh_with_reader(&recipe, docs.clone(), &probe, "".into())
            .is_err()
    );

    // Deferred documents stay outside the reader even on a full refresh.
    recipe.deferred.insert(docs[0].id.clone());
    let before = probe.calls.get();
    store
        .refresh_with_reader(&recipe, docs.clone(), &probe, "one".into())
        .unwrap();
    assert_eq!(probe.calls.get(), before + 4);

    // A damaged checkpoint stops an incremental build, while refresh bypasses
    // it, replaces it with a fresh reading and leaves it reusable.
    let damaged = tempfile::tempdir().unwrap();
    let store = Store::new(damaged.path());
    let probe = Probe {
        calls: Cell::new(0),
    };
    let (recipe, docs) = model_inputs();
    store
        .build_with_reader(&recipe, docs.clone(), &probe, "one".into())
        .unwrap();
    assert_eq!(probe.calls.get(), 5);
    let cache = damaged.path().join("checkpoints");
    let files: Vec<_> = fs::read_dir(&cache)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    assert_eq!(files.len(), 5);
    for file in files {
        let mut value: serde_json::Value =
            serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        value[0] = serde_json::json!("0");
        fs::write(file, serde_json::to_vec(&value).unwrap()).unwrap();
    }
    let err = store
        .build_with_reader(&recipe, docs.clone(), &probe, "one".into())
        .err()
        .unwrap();
    assert!(
        format!("{err:#}").contains("invalid reader checkpoint"),
        "{err:#}"
    );
    assert_eq!(probe.calls.get(), 5);
    let fresh = store
        .refresh_with_reader(&recipe, docs.clone(), &probe, "one".into())
        .unwrap();
    assert_eq!(probe.calls.get(), 10);
    assert_eq!(*fresh.reference(), store.head().unwrap());
    store
        .build_with_reader(&recipe, docs.clone(), &probe, "one".into())
        .unwrap();
    assert_eq!(probe.calls.get(), 10);
}

#[test]
fn refresh_keeps_history_and_revision_lookup_is_read_only() {
    let (recipe, docs) = pattern_inputs();
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path());
    let a = store.build(&recipe, docs.clone()).unwrap();
    let cost = Query::field("tram.cost");
    let receipt = ceek::keep(&a, &cost).unwrap();
    let pin = receipt.answer.rows[0].cite.clone();
    let old_passage = a.reopen(&pin).unwrap();
    assert_eq!(old_passage.custody, Custody::Personal);
    assert!(old_passage.quote.contains("£223,400"));

    let mut meta_docs = docs.clone();
    let doc = meta_docs.iter_mut().find(|d| d.id == pin.document).unwrap();
    doc.metadata.insert("edition".into(), "B".into());
    let m = store.refresh(&recipe, meta_docs).unwrap();
    assert_ne!(m.reference(), a.reference());
    assert_eq!(m.query(&cost).unwrap().rows[0].fact.value, "£223,400");
    assert!(m.reopen(&pin).is_err());
    let change = ceek::compare(&store, &receipt).unwrap();
    assert!(change.flagged);
    assert!(!change.answer_changed);
    assert_eq!(
        store.open(&pin.at).unwrap().reopen(&pin).unwrap(),
        old_passage
    );
    assert_eq!(a.reopen(&pin).unwrap(), old_passage);

    let mut text_docs = docs.clone();
    let doc = text_docs.iter_mut().find(|d| d.id == pin.document).unwrap();
    doc.text = doc.text.replace("£223,400", "£224,400");
    let t = store.refresh(&recipe, text_docs).unwrap();
    assert_eq!(t.query(&cost).unwrap().rows[0].fact.value, "£224,400");
    assert!(t.reopen(&pin).is_err());
    let change = ceek::compare(&store, &receipt).unwrap();
    assert!(change.flagged);
    assert!(change.answer_changed);
    assert_eq!(
        store.open(&pin.at).unwrap().reopen(&pin).unwrap(),
        old_passage
    );

    // Restoring the original inputs returns to the original immutable revision.
    let restored = store.refresh(&recipe, docs.clone()).unwrap();
    assert_eq!(restored.reference(), a.reference());
    assert!(!ceek::compare(&store, &receipt).unwrap().flagged);
    assert_eq!(restored.reopen(&pin).unwrap(), old_passage);

    // Custody is validated before any publication and old bytes keep theirs.
    let before = store.head().unwrap();
    let mut wrong_custody = docs.clone();
    wrong_custody[0].custody = Custody::Public;
    let err = store.refresh(&recipe, wrong_custody).err().unwrap();
    assert!(format!("{err:#}").contains("custody mismatch"), "{err:#}");
    assert_eq!(store.head().unwrap(), before);
    assert_eq!(
        store.open(&pin.at).unwrap().reopen(&pin).unwrap(),
        old_passage
    );

    let mut expected = vec![
        a.reference().clone(),
        m.reference().clone(),
        t.reference().clone(),
    ];
    expected.sort();
    assert_eq!(store.revisions().unwrap(), expected);

    let before_tree = tree(dir.path());
    let looked = store.revision(&m.reference().revision).unwrap();
    assert_eq!(looked.reference(), m.reference());
    assert_eq!(
        looked
            .documents()
            .iter()
            .find(|d| d.id == pin.document)
            .unwrap()
            .metadata["edition"],
        "B"
    );
    assert_eq!(store.revisions().unwrap(), expected);
    assert_eq!(tree(dir.path()), before_tree);
    assert!(store.revision(&"0".repeat(64)).is_err());
    assert!(store.revision("short").is_err());

    let absent_path = dir.path().join("absent");
    let absent = Store::new(&absent_path);
    assert!(absent.revisions().unwrap().is_empty());
    assert!(absent.revision(&a.reference().revision).is_err());
    assert!(!absent_path.exists());
}

#[test]
fn cross_record_cross_graph_and_malformed_tokens_are_refused() {
    let (recipe, docs) = pattern_inputs();
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path());
    let mut duplicated = docs.clone();
    let mut copy = docs[0].clone();
    copy.id = "act-copy.md".into();
    copy.origin = "copy/act-copy.md".into();
    duplicated.push(copy);
    let a = store.build(&recipe, duplicated.clone()).unwrap();
    let cost = Query::field("tram.cost");
    let answer = a.query(&cost).unwrap();
    assert_eq!(answer.rows.len(), 2);
    let first = answer
        .rows
        .iter()
        .find(|r| r.cite.document == docs[0].id)
        .unwrap()
        .cite
        .clone();
    let second = answer
        .rows
        .iter()
        .find(|r| r.cite.document == "act-copy.md")
        .unwrap()
        .cite
        .clone();
    assert_eq!(first.quote_hash, second.quote_hash);
    assert_eq!((first.start, first.end), (second.start, second.end));
    assert_ne!(first.record_hash, second.record_hash);
    assert_eq!(
        a.reopen(&first).unwrap().quote,
        a.reopen(&second).unwrap().quote
    );
    let mut cross = first.clone();
    cross.document = second.document.clone();
    let err = a.reopen(&cross).unwrap_err();
    assert!(err.to_string().contains("no such finding"), "{err}");
    let mut cross = second.clone();
    cross.document = first.document.clone();
    assert!(a.reopen(&cross).is_err());

    // A changed graph gives a new revision: the old token is refused there
    // while its own pinned revision still reopens it.
    let mut changed = recipe.clone();
    changed
        .ontology
        .aliases
        .insert("Port Falkirk".into(), "Tramway".into());
    let g = store.refresh(&changed, duplicated).unwrap();
    assert_ne!(g.reference(), a.reference());
    assert_eq!(a.query(&cost).unwrap().rows[0].fact.subject, "Port Falkirk");
    assert_eq!(g.query(&cost).unwrap().rows[0].fact.subject, "Tramway");
    assert!(g.reopen(&first).is_err());
    assert_eq!(
        store.open(&first.at).unwrap().reopen(&first).unwrap(),
        a.reopen(&first).unwrap()
    );

    let value = serde_json::to_value(&first).unwrap();
    let mut bad = value.clone();
    bad["start"] = serde_json::json!("x");
    let err = serde_json::from_value::<Citation>(bad).unwrap_err();
    assert!(err.to_string().contains("invalid type"), "{err}");
    let mut bad = value.clone();
    bad["extra"] = serde_json::json!(true);
    let err = serde_json::from_value::<Citation>(bad).unwrap_err();
    assert!(err.to_string().contains("unknown field"), "{err}");
    let mut widened = first.clone();
    widened.end += 1;
    let err = a.reopen(&widened).unwrap_err();
    assert!(err.to_string().contains("no such finding"), "{err}");
    let mut wrong_quote = first.clone();
    wrong_quote.quote_hash = "0".repeat(64);
    assert!(a.reopen(&wrong_quote).is_err());
    let mut wrong_record = first.clone();
    wrong_record.record_hash = "0".repeat(64);
    assert!(a.reopen(&wrong_record).is_err());
    let mut bad_ref = first.clone();
    bad_ref.at.revision = "not-hex".into();
    let err = store.open(&bad_ref.at).err().unwrap();
    assert!(
        format!("{err:#}").contains("invalid corpus reference"),
        "{err:#}"
    );
}

fn wait_for_kill(path: &Path) -> ! {
    fs::write(path.join("ready"), "").unwrap();
    loop {
        thread::park()
    }
}
fn child(root: &Path, point: &str) {
    let store = Store::new(root);
    let snapshot = store.current().unwrap();
    let mut docs = snapshot.documents().to_vec();
    docs[0].text = docs[0].text.replace("£223,400", "£224,400");
    store
        .refresh_with(snapshot.recipe(), docs, |step| {
            if format!("{step:?}") == point {
                wait_for_kill(root)
            }
            Ok(())
        })
        .unwrap();
    panic!("no pause at {point}")
}
fn kill_at(root: &Path, point: &str, while_paused: impl FnOnce()) {
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "refresh_recovers_at_every_promotion_boundary",
            "--nocapture",
        ])
        .env("CEEK_TEST_REFRESH_ROOT", root)
        .env("CEEK_TEST_REFRESH_POINT", point)
        .spawn()
        .unwrap();
    let start = Instant::now();
    while !root.join("ready").exists() {
        assert!(
            child.try_wait().unwrap().is_none(),
            "child exited before {point}"
        );
        if start.elapsed() > Duration::from_secs(20) {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("timeout at {point}")
        }
        thread::sleep(Duration::from_millis(10))
    }
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(while_paused));
    child.kill().unwrap();
    assert!(!child.wait().unwrap().success());
    if let Err(e) = result {
        std::panic::resume_unwind(e)
    }
}

#[test]
fn refresh_recovers_at_every_promotion_boundary() {
    if let Ok(dir) = std::env::var("CEEK_TEST_REFRESH_ROOT") {
        child(
            Path::new(&dir),
            &std::env::var("CEEK_TEST_REFRESH_POINT").unwrap(),
        );
        return;
    }
    let (recipe, docs) = pattern_inputs();
    let mut edited = docs.clone();
    edited[0].text = edited[0].text.replace("£223,400", "£224,400");
    let cost = Query::field("tram.cost");
    for step in [
        Step::Document(1),
        Step::Sealed,
        Step::Installed,
        Step::Indexed,
        Step::Published,
    ] {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        let a = store.build(&recipe, docs.clone()).unwrap();
        let pin = a.query(&cost).unwrap().rows[0].cite.clone();
        let old_passage = a.reopen(&pin).unwrap();
        let expected = if step == Step::Published {
            "£224,400"
        } else {
            "£223,400"
        };
        let check = || {
            assert_eq!(
                store.current().unwrap().query(&cost).unwrap().rows[0]
                    .fact
                    .value,
                expected
            );
            assert_eq!(
                a.reopen(&pin).unwrap(),
                store.open(&pin.at).unwrap().reopen(&pin).unwrap()
            );
            let old = store.revision(&pin.at.revision).unwrap();
            assert_eq!(old.query(&cost).unwrap().rows[0].fact.value, "£223,400");
            assert_eq!(old.reopen(&pin).unwrap(), old_passage);
        };
        kill_at(dir.path(), &format!("{step:?}"), || {
            check();
            assert!(
                store
                    .build(&recipe, docs.clone())
                    .err()
                    .unwrap()
                    .to_string()
                    .contains("busy")
            );
            assert!(
                store
                    .refresh(&recipe, docs.clone())
                    .err()
                    .unwrap()
                    .to_string()
                    .contains("busy")
            );
            assert!(
                store
                    .revisions()
                    .unwrap()
                    .iter()
                    .any(|r| r == a.reference())
            );
        });
        check();
        let b = store.refresh(&recipe, edited.clone()).unwrap();
        assert_eq!(b.query(&cost).unwrap().rows[0].fact.value, "£224,400");
        assert_eq!(
            store.open(&pin.at).unwrap().reopen(&pin).unwrap(),
            old_passage
        );
        assert!(
            store
                .revisions()
                .unwrap()
                .iter()
                .any(|r| r == b.reference())
        );
    }
}
