//! The offline demo path through the CLI from empty roots with cleared
//! environments: prepared records, selection, group pages, package verify and
//! install, and verified local research output.
use serde_json::{Value, json};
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

fn ok_text(cwd: &Path, root: Option<&str>, args: &[&str]) -> String {
    let out = bin(cwd, root, args);
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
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

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(name)
}

fn write_recipe(path: &Path) {
    fs::write(
        path,
        serde_json::to_vec(&json!({
            "corpus": "synthetic-demo",
            "scope": "Synthetic prepared records for the offline demo",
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
}

fn write_records(path: &Path) {
    let mut body = String::new();
    for i in (0..93).rev() {
        let line = json!({
            "id": format!("doc-{i:02}"),
            "content": format!("synthetic candidate record {i} cost £{}", 100 + i),
            "url": format!("https://example.test/doc-{i:02}"),
            "author": "Ada",
            "kind": if i % 2 == 0 { "letter" } else { "memo" },
            "bucket": format!("bucket-{:02}", i % 12),
        });
        body.push_str(&serde_json::to_string(&line).unwrap());
        body.push('\n');
    }
    let other = json!({
        "id": "other",
        "content": "synthetic candidate record outside cost £999",
        "url": "https://example.test/other",
        "author": "Grace",
        "kind": "memo",
        "bucket": "bucket-00",
        "only": "x",
    });
    body.push_str(&serde_json::to_string(&other).unwrap());
    body.push('\n');
    fs::write(path, body).unwrap();
}

fn write_plan(path: &Path) {
    fs::write(
        path,
        serde_json::to_vec(&json!({
            "question": "What do the synthetic records cost?",
            "targets": [{ "field": "record.cost" }],
            "searches": 12,
            "fetches": 40,
            "rounds": 3
        }))
        .unwrap(),
    )
    .unwrap();
}

/// Selection and every group page over the full pinned document set.
fn views(cwd: &Path, root: &str) -> Vec<Value> {
    vec![
        ok(
            cwd,
            Some(root),
            &[
                "select",
                "--field",
                "author=Ada",
                "--contains",
                "candidate",
                "--limit",
                "10",
            ],
        ),
        ok(
            cwd,
            Some(root),
            &[
                "select",
                "--field",
                "author=Ada",
                "--field",
                "only=x",
                "--limit",
                "5",
            ],
        ),
        ok(
            cwd,
            Some(root),
            &["select", "--field", "only=x", "--limit", "5"],
        ),
        ok(
            cwd,
            Some(root),
            &[
                "groups",
                "--field",
                "author=Ada",
                "--contains",
                "candidate",
                "--by",
                "bucket",
                "--offset",
                "0",
                "--limit",
                "10",
            ],
        ),
        ok(
            cwd,
            Some(root),
            &[
                "groups",
                "--field",
                "author=Ada",
                "--contains",
                "candidate",
                "--by",
                "bucket",
                "--offset",
                "10",
                "--limit",
                "10",
            ],
        ),
        ok(
            cwd,
            Some(root),
            &[
                "groups",
                "--field",
                "author=Ada",
                "--by",
                "only",
                "--limit",
                "10",
            ],
        ),
    ]
}

#[test]
fn offline_demo_path_from_empty_roots() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path();
    let recipe = cwd.join("recipe.json");
    let records = cwd.join("records.jsonl");
    write_recipe(&recipe);
    write_records(&records);
    let recipe_s = recipe.to_str().unwrap();
    let records_s = records.to_str().unwrap();
    let built = ok(cwd, Some("store"), &["build", recipe_s, records_s]);
    assert_eq!(built["corpus"], "synthetic-demo");

    let original = views(cwd, "store");
    assert!(original.iter().all(|view| view["at"] == built));

    // Ten candidates are shown, but all 93 matches are counted first.
    let selected = &original[0];
    assert_eq!(selected["total"], 93);
    assert_eq!(selected["ids"].as_array().unwrap().len(), 10);
    let expected_ids: Vec<String> = (0..10).map(|i| format!("doc-{i:02}")).collect();
    assert_eq!(selected["ids"], json!(expected_ids));

    // A key carried only outside the match is still known: a true zero.
    assert_eq!(original[1]["total"], 0);
    assert_eq!(original[1]["ids"], json!([]));
    assert_eq!(original[2]["total"], 1);
    assert_eq!(original[2]["ids"], json!(["other"]));

    // Two group pages cover all 12 groups; totals never shrink to the page.
    let first = &original[3];
    assert_eq!(first["matched"], 93);
    assert_eq!(first["missing"], 0);
    assert_eq!(first["total_groups"], 12);
    let first_counts = first["counts"].as_array().unwrap();
    assert_eq!(first_counts.len(), 10);
    for (i, pair) in first_counts.iter().enumerate() {
        assert_eq!(pair[0], format!("bucket-{i:02}"));
        assert_eq!(pair[1], if i < 9 { 8 } else { 7 });
    }
    let second = &original[4];
    assert_eq!(second["matched"], 93);
    assert_eq!(second["missing"], 0);
    assert_eq!(second["total_groups"], 12);
    assert_eq!(
        second["counts"],
        json!([["bucket-10", 7], ["bucket-11", 7]])
    );
    let total: u64 = original[3..=4]
        .iter()
        .flat_map(|page| page["counts"].as_array().unwrap())
        .map(|pair| pair[1].as_u64().unwrap())
        .sum();
    assert_eq!(total, 93);

    // A full-pin group key no match carries reports missing, not unknown.
    let only = &original[5];
    assert_eq!(only["matched"], 93);
    assert_eq!(only["missing"], 93);
    assert_eq!(only["total_groups"], 0);
    assert_eq!(only["counts"], json!([]));

    assert!(
        fail(
            cwd,
            Some("store"),
            &["groups", "--by", "absent", "--limit", "1"]
        )
        .contains("unknown")
    );

    // Pack, verify read-only without creating a root, and install empty.
    let packed = ok(cwd, Some("store"), &["pack", "package"]);
    assert_eq!(packed, built);
    let reference = cwd.join("reference.json");
    fs::write(&reference, serde_json::to_vec(&packed).unwrap()).unwrap();
    let missing_root = cwd.join("never-created");
    assert_eq!(
        ok(
            cwd,
            Some(missing_root.to_str().unwrap()),
            &["verify-package", "package", reference.to_str().unwrap()]
        ),
        built
    );
    assert!(!missing_root.exists());
    assert_eq!(
        ok(
            cwd,
            None,
            &["verify-package", "package", reference.to_str().unwrap()]
        ),
        built
    );
    assert_eq!(
        ok(
            cwd,
            Some("clean"),
            &["install", "package", reference.to_str().unwrap()]
        ),
        built
    );
    assert_eq!(views(cwd, "clean"), original);
    assert_eq!(
        ok(
            cwd,
            Some("clean"),
            &["ask", "record.cost", "--value", "£100"]
        ),
        ok(
            cwd,
            Some("store"),
            &["ask", "record.cost", "--value", "£100"]
        )
    );

    // Research in the installed root, verify and render from the report pin.
    let plan = cwd.join("plan.json");
    write_plan(&plan);
    let plan_s = plan.to_str().unwrap();
    let report = ok(cwd, Some("clean"), &["research", plan_s, "run"]);
    assert_eq!(report["finished"], true);
    assert_eq!(report["charter"]["at"], built);
    let report_path = cwd.join("run/report.json");
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(&report_path).unwrap()).unwrap(),
        report
    );
    assert_eq!(
        ok(
            cwd,
            Some("clean"),
            &["verify-run", report_path.to_str().unwrap(), plan_s]
        ),
        report
    );
    let markdown = ok_text(
        cwd,
        Some("clean"),
        &["render-verified", report_path.to_str().unwrap(), plan_s],
    );
    assert_eq!(
        markdown,
        ok_text(
            cwd,
            Some("clean"),
            &["render-verified", report_path.to_str().unwrap(), plan_s]
        )
    );
    assert!(markdown.starts_with("# Research report\n"));
    assert!(markdown.contains("What do the synthetic records cost"));
    assert!(markdown.contains(&format!(
        "- Revision: {}",
        built["revision"].as_str().unwrap()
    )));
    assert!(markdown.contains("## Gaps"));
    assert!(markdown.contains("## Claims"));
    assert!(markdown.contains("## Citations"));

    // A paused checkpoint is not a verifiable final report.
    let paused = ok(
        cwd,
        Some("clean"),
        &["research", plan_s, "paused", "--step"],
    );
    assert_eq!(paused["finished"], false);
    let checkpoint: Value =
        serde_json::from_slice(&fs::read(cwd.join("paused/checkpoint.json")).unwrap()).unwrap();
    let paused_report = checkpoint["run"].clone();
    assert_eq!(paused_report["finished"], false);
    let paused_path = cwd.join("paused-report.json");
    fs::write(&paused_path, serde_json::to_vec(&paused_report).unwrap()).unwrap();
    let err = fail(
        cwd,
        Some("clean"),
        &["verify-run", paused_path.to_str().unwrap(), plan_s],
    );
    assert!(err.contains("not finished"), "{err}");
    let err = fail(
        cwd,
        Some("clean"),
        &["render-verified", paused_path.to_str().unwrap(), plan_s],
    );
    assert!(err.contains("not finished"), "{err}");

    // Tampered and forged reports are refused by both report commands.
    let mut tampered = report.clone();
    tampered["rounds"][0]["fetches"][0]["quote"] = json!("not the recorded passage");
    let tampered_path = cwd.join("tampered.json");
    fs::write(&tampered_path, serde_json::to_vec(&tampered).unwrap()).unwrap();
    for command in ["verify-run", "render-verified"] {
        let err = fail(
            cwd,
            Some("clean"),
            &[command, tampered_path.to_str().unwrap(), plan_s],
        );
        assert!(
            err.contains("round 1") || err.contains("replay") || err.contains("does not match"),
            "{command}: {err}"
        );
    }
    let mut forged = report.clone();
    forged["claims"][0]["verdict"] = json!("Passed");
    let forged_path = cwd.join("forged.json");
    fs::write(&forged_path, serde_json::to_vec(&forged).unwrap()).unwrap();
    for command in ["verify-run", "render-verified"] {
        let err = fail(
            cwd,
            Some("clean"),
            &[command, forged_path.to_str().unwrap(), plan_s],
        );
        assert!(
            err.contains("does not match") || err.contains("replay"),
            "{command}: {err}"
        );
    }
    let mut changed_plan = serde_json::from_slice::<Value>(&fs::read(&plan).unwrap()).unwrap();
    changed_plan["searches"] = json!(11);
    let changed_path = cwd.join("changed-plan.json");
    fs::write(&changed_path, serde_json::to_vec(&changed_plan).unwrap()).unwrap();
    for command in ["verify-run", "render-verified"] {
        let err = fail(
            cwd,
            Some("clean"),
            &[
                command,
                report_path.to_str().unwrap(),
                changed_path.to_str().unwrap(),
            ],
        );
        assert!(err.contains("plan mismatch"), "{command}: {err}");
    }

    // Moving CURRENT changes the selection pin, but the report stays pinned.
    let changed = fs::read_to_string(&records)
        .unwrap()
        .replace("cost £100", "cost £101");
    fs::write(&records, changed).unwrap();
    let moved = ok(cwd, Some("clean"), &["build", recipe_s, records_s]);
    assert_ne!(moved, built);
    assert_eq!(
        ok(cwd, Some("clean"), &["select", "--limit", "5"])["at"],
        moved
    );
    assert_eq!(
        ok(
            cwd,
            Some("clean"),
            &["verify-run", report_path.to_str().unwrap(), plan_s]
        ),
        report
    );
    assert_eq!(
        ok_text(
            cwd,
            Some("clean"),
            &["render-verified", report_path.to_str().unwrap(), plan_s]
        ),
        markdown
    );
}

#[test]
fn reopens_falkirk_witness_after_current_moves() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path();
    let falkirk = fixture("falkirk");
    let recipe = falkirk.join("recipe.json");
    let source = falkirk.join("source");
    let recipe_s = recipe.to_str().unwrap();
    let source_s = source.to_str().unwrap();
    let built = ok(cwd, Some("falkirk"), &["build", recipe_s, source_s]);
    let receipt = ok(cwd, Some("falkirk"), &["ask", "tram.cost"]);
    let row = &receipt["answer"]["rows"][0];
    assert_eq!(row["fact"]["value"], "£223,400");
    let row_path = cwd.join("row.json");
    let pin_path = cwd.join("pin.json");
    fs::write(&row_path, serde_json::to_vec(row).unwrap()).unwrap();
    fs::write(&pin_path, serde_json::to_vec(&row["cite"]).unwrap()).unwrap();

    let metadata = cwd.join("metadata.json");
    fs::write(&metadata, br#"{"act-and-construction.md":{"edition":"B"}}"#).unwrap();
    let moved = ok(
        cwd,
        Some("falkirk"),
        &[
            "build",
            recipe_s,
            source_s,
            "--metadata",
            metadata.to_str().unwrap(),
        ],
    );
    assert_ne!(moved, built);

    let reopened = ok(cwd, Some("falkirk"), &["read", "pin.json"]);
    assert!(reopened["quote"].as_str().unwrap().contains("£223,400"));
    let checked = ok(cwd, Some("falkirk"), &["check", "row.json"]);
    assert_eq!(checked["citation"], "Reopened");
    assert_eq!(checked["support"], "Supported");
}
