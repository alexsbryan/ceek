// SPDX-License-Identifier: AGPL-3.0-or-later
//! `ceek-enrich validate`: the offline recipe check, its exit code, and the
//! reader note the ontology layer's default path depends on.

use std::path::PathBuf;
use std::process::Command;

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../sovereign-enrichment-build/tests/fixtures/layer/issues/recipe.toml")
}

fn run(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_ceek-enrich"))
        .args(args)
        .env(
            "SOVEREIGN_DATA_DIR",
            std::env::temp_dir().join("cec-validate-test"),
        )
        .output()
        .unwrap()
}

#[test]
fn a_valid_recipe_exits_zero_and_names_the_reader() {
    let path = fixture();
    let out = run(&["validate", path.to_str().unwrap()]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "validate exited {:?}\nstdout:\n{stdout}\nstderr:\n{stderr}",
        out.status.code()
    );
    assert!(stdout.contains("reader:"), "{stdout}");
    assert!(stdout.contains("0 error(s)"), "{stdout}");
}

#[test]
fn a_declared_document_reader_that_cannot_read_the_declaration_exits_one() {
    let recipe = std::fs::read_to_string(fixture()).unwrap();
    let broken = recipe
        .replace(
            "[enrichment.ontology]\nversion = 1",
            "[enrichment.ontology]\nversion = 1\nreader = \"document\"",
        )
        .replace("subject = \"case\"", "subject = \"missing\"");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("broken.toml");
    std::fs::write(&path, broken).unwrap();
    let out = run(&["validate", path.to_str().unwrap()]);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "stderr:\n{stderr}");
    assert!(stderr.contains("reader = \"document\""), "{stderr}");
}
