//! Host and CLI operations over synthetic prepared records: build, select,
//! verify-package, verify-run, resume and reuse in child processes.
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

fn bin(cwd: &Path, root: Option<&str>, args: &[&str]) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_ceek"));
    cmd.current_dir(cwd).env_clear();
    if let Some(root) = root {
        cmd.args(["--root", root]);
    }
    cmd.args(args).output().unwrap()
}

fn ok(cwd: &Path, root: Option<&str>, args: &[&str]) -> Value {
    let out = bin(cwd, root, args);
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

fn fail(cwd: &Path, root: Option<&str>, args: &[&str]) -> String {
    let out = bin(cwd, root, args);
    assert!(
        !out.status.success(),
        "{args:?} unexpectedly succeeded: {}",
        String::from_utf8_lossy(&out.stdout)
    );
    String::from_utf8_lossy(&out.stderr).into_owned()
}

const RECORDS: &str = concat!(
    r#"{"id":"doc-b","content":"Synthetic note beta cost £20","url":"https://example.test/b","kind":"letter","author":"Ada"}"#,
    "\n",
    r#"{"id":"doc-a","content":"Synthetic note alpha cost £10","url":"https://example.test/a","kind":"letter","author":"Ada","edition":"A"}"#,
    "\n",
    r#"{"id":"doc-c","content":"Synthetic note gamma cost £30","url":"https://example.test/c","kind":"memo","author":"Grace","edition":"B"}"#,
    "\n"
);

fn write_recipe(dir: &Path) -> PathBuf {
    let path = dir.join("recipe.json");
    fs::write(
        &path,
        serde_json::to_vec(&json!({
            "corpus": "synthetic-breadth",
            "scope": "Synthetic prepared records",
            "custody": "Personal",
            "split_headings": false,
            "ontology": { "fields": { "record.cost": "One" } },
            "rules": [
                {
                    "field": "record.cost",
                    "pattern": "cost (?<value>£[0-9]+)",
                    "subject": "record"
                }
            ]
        }))
        .unwrap(),
    )
    .unwrap();
    path
}

fn write_plan(path: &Path) {
    fs::write(
        path,
        serde_json::to_vec(&json!({
            "question": "What do the synthetic records cost?",
            "targets": [{ "field": "record.cost" }],
            "searches": 12,
            "fetches": 12,
            "rounds": 2
        }))
        .unwrap(),
    )
    .unwrap();
}

fn tamper_checkpoint(dir: &Path) {
    let path = dir.join("checkpoint.json");
    let mut cp: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let mut run: ceek_research::Run = serde_json::from_value(cp["run"].clone()).unwrap();
    run.rounds[0].fetches[0].quote = "not the recorded passage".into();
    let checksum = format!("{:x}", Sha256::digest(serde_json::to_vec(&run).unwrap()));
    cp["run"] = serde_json::to_value(&run).unwrap();
    cp["checksum"] = json!(checksum);
    fs::write(&path, serde_json::to_vec(&cp).unwrap()).unwrap();
}

#[test]
fn jsonl_build_select_package_verify_and_metadata_refusal() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path();
    let recipe = write_recipe(cwd);
    let records = cwd.join("records.jsonl");
    fs::write(&records, RECORDS).unwrap();
    let recipe_s = recipe.to_str().unwrap();
    let records_s = records.to_str().unwrap();
    let built = ok(cwd, Some("store"), &["build", recipe_s, records_s]);
    assert_eq!(built["corpus"], "synthetic-breadth");

    let selected = ok(
        cwd,
        Some("store"),
        &[
            "select",
            "--field",
            "author=Ada",
            "--contains",
            "note",
            "--limit",
            "1",
        ],
    );
    assert_eq!(selected["at"], built);
    assert_eq!(selected["total"], 2);
    assert_eq!(selected["ids"], json!(["doc-a"]));

    // A key present on only one document is still known against the full pinned set.
    let zero = ok(
        cwd,
        Some("store"),
        &[
            "select",
            "--field",
            "author=Ada",
            "--field",
            "edition=B",
            "--limit",
            "5",
        ],
    );
    assert_eq!(zero["total"], 0);
    assert_eq!(zero["ids"], json!([]));

    let all = ok(
        cwd,
        Some("store"),
        &["select", "--field", "kind=letter", "--limit", "10"],
    );
    assert_eq!(all["total"], 2);
    assert_eq!(all["ids"], json!(["doc-a", "doc-b"]));

    assert!(
        fail(
            cwd,
            Some("store"),
            &["select", "--field", "nope=x", "--limit", "1"]
        )
        .contains("unknown field")
    );
    assert!(
        fail(
            cwd,
            Some("store"),
            &["select", "--contains", "", "--limit", "1"]
        )
        .contains("empty")
    );
    assert!(fail(cwd, Some("store"), &["select", "--limit", "0"]).contains("limit"));

    // --metadata would overwrite JSONL record fields; refuse before writing.
    let metadata = cwd.join("metadata.json");
    fs::write(&metadata, br#"{"doc-a":{"kind":"other"}}"#).unwrap();
    let current = fs::read(cwd.join("store/CURRENT")).unwrap();
    let err = fail(
        cwd,
        Some("store"),
        &[
            "build",
            recipe_s,
            records_s,
            "--metadata",
            metadata.to_str().unwrap(),
        ],
    );
    assert!(err.contains("jsonl") || err.contains("metadata"), "{err}");
    assert_eq!(fs::read(cwd.join("store/CURRENT")).unwrap(), current);

    // Pack and verify-package without a root; a missing CLI root is never created.
    let packed = ok(cwd, Some("store"), &["pack", "package"]);
    assert_eq!(packed, built);
    let reference = cwd.join("reference.json");
    fs::write(&reference, serde_json::to_vec(&built).unwrap()).unwrap();
    let package_s = cwd.join("package");
    let verified = ok(
        cwd,
        None,
        &[
            "verify-package",
            package_s.to_str().unwrap(),
            reference.to_str().unwrap(),
        ],
    );
    assert_eq!(verified, built);
    let missing_root = cwd.join("never-created");
    let verified = ok(
        cwd,
        Some(missing_root.to_str().unwrap()),
        &[
            "verify-package",
            package_s.to_str().unwrap(),
            reference.to_str().unwrap(),
        ],
    );
    assert_eq!(verified, built);
    assert!(
        !missing_root.exists(),
        "verify-package must not create the CLI root"
    );

    let bad_ref = cwd.join("bad-reference.json");
    let mut bad = built.clone();
    bad["revision"] = json!("0".repeat(64));
    fs::write(&bad_ref, serde_json::to_vec(&bad).unwrap()).unwrap();
    let err = fail(
        cwd,
        Some(missing_root.to_str().unwrap()),
        &[
            "verify-package",
            package_s.to_str().unwrap(),
            bad_ref.to_str().unwrap(),
        ],
    );
    assert!(err.contains("wrong snapshot"), "{err}");
    assert!(!missing_root.exists());

    // Moving CURRENT changes select's pin while the package still verifies.
    fs::write(&records, RECORDS.replace("£30", "£31")).unwrap();
    let moved = ok(cwd, Some("store"), &["build", recipe_s, records_s]);
    assert_ne!(moved, built);
    let selected = ok(cwd, Some("store"), &["select", "--limit", "10"]);
    assert_eq!(selected["at"], moved);
    assert_eq!(selected["total"], 3);
    assert_eq!(
        ok(
            cwd,
            None,
            &[
                "verify-package",
                package_s.to_str().unwrap(),
                reference.to_str().unwrap(),
            ]
        ),
        built
    );
}

#[test]
fn verify_run_uses_report_pin_and_rejects_tampering() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path();
    let recipe = write_recipe(cwd);
    let records = cwd.join("records.jsonl");
    fs::write(&records, RECORDS).unwrap();
    let recipe_s = recipe.to_str().unwrap();
    let records_s = records.to_str().unwrap();
    let built = ok(cwd, Some("store"), &["build", recipe_s, records_s]);
    let plan = cwd.join("plan.json");
    write_plan(&plan);
    let plan_s = plan.to_str().unwrap();
    let report = ok(cwd, Some("store"), &["research", plan_s, "run"]);
    assert_eq!(report["finished"], true);
    let report_path = cwd.join("run/report.json");
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(&report_path).unwrap()).unwrap(),
        report
    );

    let verified = ok(
        cwd,
        Some("store"),
        &["verify-run", report_path.to_str().unwrap(), plan_s],
    );
    assert_eq!(verified, report);

    // Moving CURRENT does not change the report's pinned revision.
    fs::write(&records, RECORDS.replace("£30", "£31")).unwrap();
    let moved = ok(cwd, Some("store"), &["build", recipe_s, records_s]);
    assert_ne!(moved, built);
    assert_eq!(
        ok(
            cwd,
            Some("store"),
            &["verify-run", report_path.to_str().unwrap(), plan_s]
        ),
        report
    );

    // A tampered report fails even though its JSON is well formed.
    let mut tampered = report.clone();
    tampered["rounds"][0]["fetches"][0]["quote"] = json!("not the recorded passage");
    let tampered_path = cwd.join("tampered.json");
    fs::write(&tampered_path, serde_json::to_vec(&tampered).unwrap()).unwrap();
    let err = fail(
        cwd,
        Some("store"),
        &["verify-run", tampered_path.to_str().unwrap(), plan_s],
    );
    assert!(
        err.contains("round 1") || err.contains("replay") || err.contains("does not match"),
        "{err}"
    );

    // A forged pass also fails.
    let mut forged = report.clone();
    forged["claims"][0]["verdict"] = json!("Passed");
    let forged_path = cwd.join("forged.json");
    fs::write(&forged_path, serde_json::to_vec(&forged).unwrap()).unwrap();
    assert!(
        !fail(
            cwd,
            Some("store"),
            &["verify-run", forged_path.to_str().unwrap(), plan_s]
        )
        .is_empty()
    );

    // A separately supplied plan must match.
    let mut changed_plan = serde_json::from_slice::<Value>(&fs::read(&plan).unwrap()).unwrap();
    changed_plan["searches"] = json!(11);
    let changed_path = cwd.join("changed-plan.json");
    fs::write(&changed_path, serde_json::to_vec(&changed_plan).unwrap()).unwrap();
    let err = fail(
        cwd,
        Some("store"),
        &[
            "verify-run",
            report_path.to_str().unwrap(),
            changed_path.to_str().unwrap(),
        ],
    );
    assert!(err.contains("plan mismatch"), "{err}");
}

#[test]
fn cli_resume_and_reuse_reject_inconsistent_checkpoints_before_writing() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path();
    let recipe = write_recipe(cwd);
    let records = cwd.join("records.jsonl");
    fs::write(&records, RECORDS).unwrap();
    let recipe_s = recipe.to_str().unwrap();
    let records_s = records.to_str().unwrap();
    ok(cwd, Some("store"), &["build", recipe_s, records_s]);
    let plan = cwd.join("plan.json");
    write_plan(&plan);
    let plan_s = plan.to_str().unwrap();

    // Paused run: bare resume verifies against the saved charter before writing.
    let paused = ok(
        cwd,
        Some("store"),
        &["research", plan_s, "paused", "--step"],
    );
    assert_eq!(paused["finished"], false);
    tamper_checkpoint(&cwd.join("paused"));
    let before = fs::read(cwd.join("paused/checkpoint.json")).unwrap();
    let err = fail(cwd, Some("store"), &["resume", "paused"]);
    assert!(
        err.contains("round 1") || err.contains("replay") || err.contains("does not match"),
        "{err}"
    );
    assert_eq!(
        fs::read(cwd.join("paused/checkpoint.json")).unwrap(),
        before
    );
    assert!(!cwd.join("paused/report.json").exists());
    let err = fail(cwd, Some("store"), &["resume", "paused", "--plan", plan_s]);
    assert!(
        err.contains("round 1") || err.contains("replay") || err.contains("does not match"),
        "{err}"
    );
    assert!(!cwd.join("paused/report.json").exists());

    // Finished run: reuse verifies before creating the destination store.
    ok(cwd, Some("store"), &["research", plan_s, "finished"]);
    tamper_checkpoint(&cwd.join("finished"));
    let before = fs::read(cwd.join("finished/checkpoint.json")).unwrap();
    let err = fail(cwd, Some("store"), &["reuse", "finished", "saved"]);
    assert!(
        err.contains("round 1") || err.contains("replay") || err.contains("does not match"),
        "{err}"
    );
    assert_eq!(
        fs::read(cwd.join("finished/checkpoint.json")).unwrap(),
        before
    );
    assert!(!cwd.join("saved/CURRENT").exists());
}
