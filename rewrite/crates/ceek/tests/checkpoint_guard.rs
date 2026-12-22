use ceek_corpus::{Recipe, Store};
use ceek_research::{Plan, Run};
use sha2::{Digest, Sha256};
use std::{fs, path::Path};

fn inconsistent(dir: &Path, mut run: Run) {
    run.rounds[0].fetches[0].quote = "not the recorded passage".into();
    let checksum = format!("{:x}", Sha256::digest(serde_json::to_vec(&run).unwrap()));
    let cp = serde_json::json!({"version":1,"run":run,"checksum":checksum});
    fs::write(
        dir.join("checkpoint.json"),
        serde_json::to_vec(&cp).unwrap(),
    )
    .unwrap();
}
fn check(paused: bool) {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::new(temp.path().join("original"));
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/falkirk");
    let recipe = Recipe::load(&path.join("recipe.json")).unwrap();
    let snapshot = store
        .build(&recipe, recipe.sources(&path.join("source")).unwrap())
        .unwrap();
    let dir = temp.path().join("run");
    let plan: Plan = serde_json::from_slice(&fs::read(path.join("first.json")).unwrap()).unwrap();
    let run = ceek::start(&snapshot, &dir, plan.clone(), paused).unwrap();
    inconsistent(&dir, run);
    let before = fs::read(dir.join("checkpoint.json")).unwrap();
    if paused {
        assert!(
            ceek::resume(&store, &dir, Some(&plan)).is_err(),
            "resume accepted inconsistent evidence"
        );
        assert!(!dir.join("report.json").exists());
    } else {
        let dest = temp.path().join("saved");
        assert!(
            ceek::reuse(&store, &dir, &Store::new(dest.clone())).is_err(),
            "reuse accepted inconsistent evidence"
        );
        assert!(!dest.join("CURRENT").exists());
    }
    assert_eq!(fs::read(dir.join("checkpoint.json")).unwrap(), before);
}
#[test]
fn paused_checkpoint_must_replay() {
    check(true)
}
#[test]
fn finished_checkpoint_must_replay() {
    check(false)
}
