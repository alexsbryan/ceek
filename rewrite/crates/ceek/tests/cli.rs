use serde_json::{Value, json};
use std::{fs, path::PathBuf, process::Command};

#[test]
fn local_cli_journeys() {
    let dir = tempfile::tempdir().unwrap();
    let cwd = dir.path();
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let run = |root: &str, args: &[&str]| -> Value {
        let out = Command::new(env!("CARGO_BIN_EXE_ceek"))
            .current_dir(cwd)
            .env_clear()
            .args(["--root", root])
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    };
    let save = |file: &str, data: &Value| {
        fs::write(cwd.join(file), serde_json::to_vec(data).unwrap()).unwrap()
    };
    let path = |item: &str| fixtures.join(item).to_str().unwrap().to_owned();
    let recipe = path("falkirk/recipe.json");
    let source = path("falkirk/source");
    let build = ["build", &recipe, &source];
    let a = run("a", &build);
    let receipt = run("a", &["ask", "tram.cost"]);
    let row = &receipt["answer"]["rows"][0];
    save("row", row);
    save("receipt", &receipt);
    save("pin", &row["cite"]);
    assert_eq!(run("a", &["check", "row"])["support"], "Supported");
    assert_eq!(
        run("a", &["check", "row", "--citation-only"])["support"],
        "Unassessed"
    );
    assert_eq!(run("a", &["rebuild"]), a);
    let first = run(
        "a",
        &["research", &path("falkirk/first.json"), "first", "--step"],
    );
    assert_eq!(first["finished"], false);
    assert_eq!(first["rounds"].as_array().unwrap().len(), 1);
    save(
        "metadata",
        &json!({"act-and-construction.md":{"edition":"B"}}),
    );
    let b = run("a", &["build", &recipe, &source, "--metadata", "metadata"]);
    assert_ne!(a, b);
    let change = run("a", &["compare", "receipt"]);
    assert_eq!(change["flagged"], true);
    assert_eq!(change["answer_changed"], false);
    assert!(
        run("a", &["read", "pin"])["quote"]
            .as_str()
            .unwrap()
            .contains("£223,400")
    );
    let closed = run("a", &["resume", "first"]);
    assert_eq!(closed["charter"]["at"], a);
    let saved = run("a", &["reuse", "first", "saved"]);
    fs::rename(cwd.join("a"), cwd.join("unavailable")).unwrap();
    fs::rename(cwd.join("first"), cwd.join("unavailable-run")).unwrap();
    let second = run(
        "saved",
        &["research", &path("falkirk/second.json"), "second"],
    );
    assert_eq!(second["charter"]["at"], saved);
    assert_eq!(second["finished"], true);
    let facts: Vec<_> = second["claims"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["row"]["fact"]["value"].as_str().unwrap())
        .collect();
    assert_eq!(facts, ["£223,400", "£88,500", "Amelia Voss", "2,314,807"]);
    assert!(cwd.join("second/report.json").is_file());
    run(
        "w",
        &["build", &path("wessex/recipe.json"), &path("wessex/source")],
    );
    save("reference", &run("w", &["pack", "package"]));
    fs::rename(cwd.join("w"), cwd.join("unavailable-w")).unwrap();
    run("clean", &["install", "package", "reference"]);
    let gold = run("clean", &["ask", "coin.material", "--value", "gold"]);
    assert_eq!(gold["answer"]["rows"].as_array().unwrap().len(), 2);
    let absent = run("clean", &["ask", "attribution.scholar", "--value", "Efe"]);
    assert_eq!(absent["answer"]["status"], "SearchedNotFound");
    assert_eq!(
        absent["answer"]["coverage"]["examined"]
            .as_array()
            .unwrap()
            .len(),
        20
    );
}
