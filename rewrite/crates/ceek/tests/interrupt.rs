//! Stop a child while it owns the actual writer lock. An error return would
//! run the destructors, masking exactly the recovery bugs we want to exercise.
use ceek_corpus::{Recipe, Step, Store};
use ceek_research::Plan;
use corpus_protocol::{Query, Read};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::{Duration, Instant},
};

fn first() -> Plan {
    serde_json::from_str(include_str!("../../../fixtures/falkirk/first.json")).unwrap()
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
    if point == "run" {
        ceek::start_with(&snapshot, &root.join("run"), first(), |r| {
            assert_eq!(r.rounds.len(), 1);
            wait_for_kill(root)
        })
        .unwrap();
    } else {
        let mut docs = snapshot.documents().to_vec();
        docs[0].text = docs[0].text.replace("£223,400", "£224,400");
        store
            .build_with(snapshot.recipe(), docs, |step| {
                if format!("{step:?}") == point {
                    wait_for_kill(root)
                }
                Ok(())
            })
            .unwrap();
    }
    panic!("no pause at {point}")
}

fn kill_at(root: &Path, point: &str, while_paused: impl FnOnce()) {
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "crash_recovery", "--nocapture"])
        .env("CEEK_TEST_CRASH_ROOT", root)
        .env("CEEK_TEST_CRASH_POINT", point)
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
fn crash_recovery() {
    if let Ok(dir) = std::env::var("CEEK_TEST_CRASH_ROOT") {
        child(
            Path::new(&dir),
            &std::env::var("CEEK_TEST_CRASH_POINT").unwrap(),
        );
        return;
    }
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/falkirk");
    let recipe = Recipe::load(&fixture.join("recipe.json")).unwrap();
    let docs = recipe.sources(&fixture.join("source")).unwrap();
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
        });
        check();
        let b = store.build(&recipe, edited.clone()).unwrap();
        assert_eq!(b.query(&cost).unwrap().rows[0].fact.value, "£224,400");
    }
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path());
    let a = store.build(&recipe, docs).unwrap();
    let run = dir.path().join("run");
    let control = ceek::start(&a, &dir.path().join("control"), first(), false).unwrap();
    kill_at(dir.path(), "run", || {
        assert!(ceek::resume(&store, &run, None).is_err());
        store.build(&recipe, edited).unwrap();
    });
    assert_ne!(store.head().unwrap(), *a.reference());
    let resumed = ceek::resume(&store, &run, None).unwrap();
    assert_eq!(control, resumed);
    assert_eq!(resumed.spent(), (5, 5));
    assert_eq!(ceek::resume(&store, &run, None).unwrap(), resumed);
    let cp = run.join("checkpoint.json");
    let mut damaged: serde_json::Value = serde_json::from_slice(&fs::read(&cp).unwrap()).unwrap();
    damaged["run"]["charter"]["plan"]["fetches"] = 999.into();
    fs::write(cp, serde_json::to_vec(&damaged).unwrap()).unwrap();
    assert!(
        ceek::resume(&store, &run, None)
            .unwrap_err()
            .to_string()
            .contains("damaged")
    );
}
