//! Kept queries and the atomic journal of previous findings across revisions.
use ceek::history::{Journal, State, compare_archived, keep_query, update, update_with};
use ceek_corpus::{Recipe, Snapshot, Store};
use corpus_protocol::{Document, Query, Read};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc, Barrier,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

fn inputs() -> (Recipe, Vec<Document>) {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/falkirk");
    let recipe = Recipe::load(&fixture.join("recipe.json")).unwrap();
    let docs = recipe.sources(&fixture.join("source")).unwrap();
    (recipe, docs)
}

#[test]
fn journal_tracks_word_metadata_refresh_restore_and_duplicate_updates() {
    let (recipe, docs) = inputs();
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("store"));
    let path = dir.path().join("journal.json");
    let q = Query::field("tram.cost");
    let a = store.build(&recipe, docs.clone()).unwrap();
    let receipt_a = ceek::keep(&a, &q).unwrap();
    let pin = receipt_a.answer.rows[0].cite.clone();
    let old_passage = a.reopen(&pin).unwrap();

    let journal = keep_query(&path, &a, "cost", &q).unwrap();
    assert_eq!(journal.kept.len(), 1);
    assert_eq!(journal.kept[0].name, "cost");
    assert_eq!(journal.kept[0].receipt, receipt_a);
    assert!(journal.findings.is_empty());
    // Repeating the same explicit kept query at the same pin is idempotent,
    // while reusing the name for another query is refused.
    assert_eq!(keep_query(&path, &a, "cost", &q).unwrap(), journal);
    assert!(keep_query(&path, &a, "cost", &Query::field("tram.contract")).is_err());
    assert!(keep_query(&path, &a, " ", &q).is_err());

    // A full refresh of unchanged inputs returns the same immutable revision
    // and updating the journal neither rewrites nor duplicates findings.
    let same = store.refresh(&recipe, docs.clone()).unwrap();
    assert_eq!(same.reference(), a.reference());
    let unchanged = update(&store, &path).unwrap();
    assert!(!unchanged.changed);
    assert_eq!(unchanged.at, *a.reference());
    assert!(unchanged.journal.findings.is_empty());

    // A word edit in the cited document changes both source and answer.
    let mut word_docs = docs.clone();
    let doc = word_docs.iter_mut().find(|d| d.id == pin.document).unwrap();
    doc.text = doc.text.replace("£223,400", "£224,400");
    let b = store.refresh(&recipe, word_docs.clone()).unwrap();
    assert_ne!(b.reference(), a.reference());
    let changed = update(&store, &path).unwrap();
    assert!(changed.changed);
    assert_eq!(changed.at, *b.reference());
    let kept_b = changed
        .journal
        .kept
        .iter()
        .find(|k| k.name == "cost")
        .unwrap();
    assert_eq!(kept_b.receipt.answer.at, *b.reference());
    assert_eq!(kept_b.receipt.answer.rows[0].fact.value, "£224,400");
    let prior_a = changed
        .journal
        .findings
        .iter()
        .find(|f| f.name == "cost" && f.receipt == receipt_a)
        .expect("the prior finding is archived");
    assert_eq!(prior_a.state, State::NeedsReview);
    assert!(prior_a.source_changed);
    assert!(prior_a.answer_changed);
    assert!(
        changed
            .journal
            .findings
            .iter()
            .all(|f| f.receipt != kept_b.receipt)
    );
    // The exact old read survives, and comparing the archived receipt to the
    // newly pinned revision records source and answer changes separately.
    assert_eq!(
        store.open(&pin.at).unwrap().reopen(&pin).unwrap(),
        old_passage
    );
    let compared = compare_archived(&store, &receipt_a).unwrap();
    assert!(compared.flagged);
    assert!(compared.source_changed);
    assert!(compared.answer_changed);
    assert_eq!(compared.state, State::NeedsReview);
    assert_eq!(compared.now.rows[0].fact.value, "£224,400");

    // A metadata-only edit changes the source record but not the answer.
    let mut meta_docs = word_docs.clone();
    let doc = meta_docs.iter_mut().find(|d| d.id == pin.document).unwrap();
    doc.metadata.insert("edition".into(), "B".into());
    let c = store.build(&recipe, meta_docs).unwrap();
    assert_ne!(c.reference(), b.reference());
    let meta = update(&store, &path).unwrap();
    assert!(meta.changed);
    let prior_b = meta
        .journal
        .findings
        .iter()
        .find(|f| f.receipt == kept_b.receipt)
        .expect("the word-edited finding is archived");
    assert_eq!(prior_b.state, State::NeedsReview);
    assert!(prior_b.source_changed);
    assert!(!prior_b.answer_changed);
    let kept_c = meta.journal.kept.iter().find(|k| k.name == "cost").unwrap();
    assert_eq!(kept_c.receipt.answer.at, *c.reference());
    assert_eq!(kept_c.receipt.answer.rows[0].fact.value, "£224,400");
    assert_eq!(
        store
            .open(&kept_b.receipt.answer.at)
            .unwrap()
            .reopen(&kept_b.receipt.answer.rows[0].cite)
            .unwrap()
            .quote,
        old_passage.quote.replace("£223,400", "£224,400")
    );

    // Restoring the original inputs returns to the original immutable
    // revision, clears the flag, and does not duplicate the earlier finding.
    let restored = store.refresh(&recipe, docs.clone()).unwrap();
    assert_eq!(restored.reference(), a.reference());
    let back = update(&store, &path).unwrap();
    assert!(back.changed);
    let kept_a = back.journal.kept.iter().find(|k| k.name == "cost").unwrap();
    assert_eq!(kept_a.receipt, receipt_a);
    assert!(back.journal.findings.iter().all(|f| f.receipt != receipt_a));
    assert_eq!(
        back.journal
            .findings
            .iter()
            .filter(|f| f.receipt == receipt_a)
            .count(),
        0
    );
    assert_eq!(back.journal.findings.len(), 2);
    let cleared = compare_archived(&store, &receipt_a).unwrap();
    assert!(!cleared.flagged);
    assert!(!cleared.source_changed);
    assert!(!cleared.answer_changed);
    assert_eq!(cleared.state, State::Current);
    assert_eq!(cleared.now.rows[0].fact.value, "£223,400");
    assert_eq!(
        store.open(&pin.at).unwrap().reopen(&pin).unwrap(),
        old_passage
    );

    // A revision that moves another document leaves the cited record and
    // answer intact: the prior finding is archived, not needing review.
    let mut unrelated = docs.clone();
    let other = unrelated.iter_mut().find(|d| d.id != pin.document).unwrap();
    other.metadata.insert("note".into(), "unrelated".into());
    let d = store.build(&recipe, unrelated).unwrap();
    assert_ne!(d.reference(), a.reference());
    let archived = update(&store, &path).unwrap();
    assert!(archived.changed);
    let prior_a = archived
        .journal
        .findings
        .iter()
        .find(|f| f.receipt == receipt_a)
        .expect("the unaffected finding is archived");
    assert_eq!(prior_a.state, State::Archived);
    assert!(!prior_a.source_changed);
    assert!(!prior_a.answer_changed);
    assert_eq!(
        compare_archived(&store, &receipt_a).unwrap().state,
        State::Archived
    );

    // Restoring again removes the re-kept receipt from the archive rather
    // than adding a duplicate, and a repeated update is a byte-for-byte no-op.
    let final_snapshot = store.refresh(&recipe, docs.clone()).unwrap();
    assert_eq!(final_snapshot.reference(), a.reference());
    let final_update = update(&store, &path).unwrap();
    assert!(final_update.changed);
    assert_eq!(
        final_update
            .journal
            .findings
            .iter()
            .filter(|f| f.receipt == receipt_a)
            .count(),
        0
    );
    assert_eq!(final_update.journal.findings.len(), 3);
    let bytes = fs::read(&path).unwrap();
    let duplicate = update(&store, &path).unwrap();
    assert!(!duplicate.changed);
    assert_eq!(duplicate.journal, final_update.journal);
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert_eq!(Journal::load(&path).unwrap(), final_update.journal);
}

#[test]
fn journal_verifies_old_answers_before_use() {
    let (recipe, docs) = inputs();
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("store"));
    let path = dir.path().join("journal.json");
    let q = Query::field("tram.cost");
    let a = store.build(&recipe, docs.clone()).unwrap();
    let receipt = ceek::keep(&a, &q).unwrap();
    keep_query(&path, &a, "cost", &q).unwrap();

    // A forged receipt is refused by direct comparison.
    let mut forged = receipt.clone();
    forged.answer.rows[0].fact.value = "£999,999".into();
    let err = compare_archived(&store, &forged).unwrap_err();
    assert!(
        format!("{err:#}").contains("receipt does not match its snapshot"),
        "{err:#}"
    );

    // A forged kept receipt in the journal is refused before any publication.
    let original = fs::read(&path).unwrap();
    let mut value: serde_json::Value = serde_json::from_slice(&original).unwrap();
    value["kept"][0]["receipt"]["answer"]["rows"][0]["fact"]["value"] =
        serde_json::json!("£999,999");
    fs::write(&path, serde_json::to_vec(&value).unwrap()).unwrap();
    let tampered = fs::read(&path).unwrap();
    let err = update(&store, &path).unwrap_err();
    assert!(
        format!("{err:#}").contains("receipt does not match its snapshot"),
        "{err:#}"
    );
    assert_eq!(fs::read(&path).unwrap(), tampered);

    // A valid journal archives the prior finding; tampering with the archived
    // finding alone is also refused before publication.
    fs::write(&path, &original).unwrap();
    let mut word_docs = docs.clone();
    let cited = &receipt.answer.rows[0].cite.document;
    let doc = word_docs.iter_mut().find(|d| &d.id == cited).unwrap();
    doc.text = doc.text.replace("£223,400", "£224,400");
    store.refresh(&recipe, word_docs).unwrap();
    let updated = update(&store, &path).unwrap();
    assert_eq!(updated.journal.findings.len(), 1);
    let valid = fs::read(&path).unwrap();
    let mut value: serde_json::Value = serde_json::from_slice(&valid).unwrap();
    value["findings"][0]["receipt"]["answer"]["rows"][0]["fact"]["value"] =
        serde_json::json!("£999,999");
    fs::write(&path, serde_json::to_vec(&value).unwrap()).unwrap();
    let tampered = fs::read(&path).unwrap();
    let err = update(&store, &path).unwrap_err();
    assert!(
        format!("{err:#}").contains("receipt does not match its snapshot"),
        "{err:#}"
    );
    assert_eq!(fs::read(&path).unwrap(), tampered);

    // Unknown fields and malformed journals are refused on load.
    fs::write(
        &path,
        b"{\"version\":1,\"kept\":[],\"findings\":[],\"extra\":true}",
    )
    .unwrap();
    let err = Journal::load(&path).unwrap_err();
    assert!(format!("{err:#}").contains("unknown field"), "{err:#}");
    fs::write(&path, b"not json").unwrap();
    assert!(Journal::load(&path).is_err());
}

fn wait_for_kill(ready: &Path) -> ! {
    fs::write(ready, "").unwrap();
    loop {
        thread::park()
    }
}

#[test]
fn crash_before_journal_publication_keeps_previous_findings() {
    if let (Ok(root), Ok(journal), Ok(ready)) = (
        std::env::var("CEEK_TEST_HISTORY_ROOT"),
        std::env::var("CEEK_TEST_HISTORY_JOURNAL"),
        std::env::var("CEEK_TEST_HISTORY_READY"),
    ) {
        let store = Store::new(root);
        update_with(&store, Path::new(&journal), || {
            wait_for_kill(Path::new(&ready))
        })
        .unwrap();
        panic!("no pause before journal publication");
    }
    let (recipe, docs) = inputs();
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("store"));
    let path = dir.path().join("journal.json");
    let q = Query::field("tram.cost");
    let a = store.build(&recipe, docs.clone()).unwrap();
    let receipt_a = ceek::keep(&a, &q).unwrap();
    keep_query(&path, &a, "cost", &q).unwrap();
    let mut word_docs = docs.clone();
    let doc = word_docs
        .iter_mut()
        .find(|d| d.id == receipt_a.answer.rows[0].cite.document)
        .unwrap();
    doc.text = doc.text.replace("£223,400", "£224,400");
    store.refresh(&recipe, word_docs).unwrap();
    let before = fs::read(&path).unwrap();
    let ready = dir.path().join("ready");
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "crash_before_journal_publication_keeps_previous_findings",
            "--nocapture",
        ])
        .env("CEEK_TEST_HISTORY_ROOT", dir.path().join("store"))
        .env("CEEK_TEST_HISTORY_JOURNAL", &path)
        .env("CEEK_TEST_HISTORY_READY", &ready)
        .spawn()
        .unwrap();
    let start = Instant::now();
    while !ready.exists() {
        assert!(
            child.try_wait().unwrap().is_none(),
            "child exited before journal publication"
        );
        if start.elapsed() > Duration::from_secs(20) {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("timeout waiting for journal publication pause")
        }
        thread::sleep(Duration::from_millis(10))
    }
    // While the child is paused before publication the previous journal is
    // intact, still lists only the kept A receipt, and refuses another writer.
    assert_eq!(fs::read(&path).unwrap(), before);
    let paused = Journal::load(&path).unwrap();
    assert_eq!(paused.kept[0].receipt, receipt_a);
    assert!(paused.findings.is_empty());
    let err = update(&store, &path).unwrap_err();
    assert!(
        format!("{err:#}").contains("journal already in use"),
        "{err:#}"
    );
    assert_eq!(fs::read(&path).unwrap(), before);

    child.kill().unwrap();
    assert!(!child.wait().unwrap().success());
    // The previous findings survive the crash and the next update publishes
    // the archived finding and the new kept receipt.
    assert_eq!(fs::read(&path).unwrap(), before);
    let after = update(&store, &path).unwrap();
    assert!(after.changed);
    assert_eq!(after.journal.findings.len(), 1);
    assert_eq!(after.journal.findings[0].receipt, receipt_a);
    assert_eq!(after.journal.findings[0].state, State::NeedsReview);
    assert_eq!(
        after.journal.kept[0].receipt.answer.rows[0].fact.value,
        "£224,400"
    );
    assert_eq!(Journal::load(&path).unwrap(), after.journal);
}

#[test]
fn pinned_concurrent_read_survives_journal_update() {
    let (recipe, docs) = inputs();
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("store"));
    let path = dir.path().join("journal.json");
    let q = Query::field("tram.cost");
    let a = store.build(&recipe, docs.clone()).unwrap();
    let receipt_a = ceek::keep(&a, &q).unwrap();
    keep_query(&path, &a, "cost", &q).unwrap();
    let pin = receipt_a.answer.rows[0].cite.clone();
    let old_passage = a.reopen(&pin).unwrap();

    let held: Snapshot = store.open(a.reference()).unwrap();
    let start = Arc::new(Barrier::new(2));
    let done = Arc::new(AtomicBool::new(false));
    let reader = {
        let start = start.clone();
        let done = done.clone();
        let q = q.clone();
        let pin = pin.clone();
        let old_passage = old_passage.clone();
        let expected = receipt_a.answer.clone();
        let at = a.reference().clone();
        thread::spawn(move || {
            start.wait();
            while !done.load(Ordering::SeqCst) {
                assert_eq!(held.query(&q).unwrap(), expected);
                assert_eq!(held.reopen(&pin).unwrap(), old_passage);
                thread::yield_now();
            }
            assert_eq!(held.reference(), &at);
            assert_eq!(held.query(&q).unwrap(), expected);
            assert_eq!(held.reopen(&pin).unwrap(), old_passage);
        })
    };
    start.wait();
    let mut word_docs = docs.clone();
    let doc = word_docs.iter_mut().find(|d| d.id == pin.document).unwrap();
    doc.text = doc.text.replace("£223,400", "£224,400");
    let b = store.refresh(&recipe, word_docs).unwrap();
    let updated = update(&store, &path).unwrap();
    assert_eq!(updated.at, *b.reference());
    assert_eq!(updated.journal.findings.len(), 1);
    assert_eq!(updated.journal.findings[0].state, State::NeedsReview);
    done.store(true, Ordering::SeqCst);
    reader.join().unwrap();

    // Both the held snapshot and a fresh open of the old pin keep old bytes.
    let reopened = store.open(a.reference()).unwrap();
    assert_eq!(reopened.query(&q).unwrap(), receipt_a.answer);
    assert_eq!(reopened.reopen(&pin).unwrap(), old_passage);
    assert_eq!(
        store.open(&pin.at).unwrap().reopen(&pin).unwrap(),
        old_passage
    );
}
