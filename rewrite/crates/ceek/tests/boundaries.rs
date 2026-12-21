//! Read Cargo's graph, including build, dev and optional path edges.
//! A renamed dependency still has to resolve inside this workspace.
use std::{path::Path, process::Command};
#[test]
fn workspace_edges() {
    let out = Command::new(env!("CARGO"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args([
            "metadata",
            "--locked",
            "--offline",
            "--format-version",
            "1",
            "--no-deps",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let data: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let root = Path::new(data["workspace_root"].as_str().unwrap()).join("crates");
    for pkg in data["packages"].as_array().unwrap() {
        let name = pkg["name"].as_str().unwrap();
        let allowed: &[&str] = match name {
            "corpus-protocol" => &[],
            "ceek-records" | "ceek-evidence" | "ceek-research" => &["corpus-protocol"],
            "ceek-corpus" => &["corpus-protocol", "ceek-records"],
            "ceek" => &[
                "corpus-protocol",
                "ceek-corpus",
                "ceek-research",
                "ceek-evidence",
                "ceek-records",
            ],
            _ => panic!("unassigned workspace package {name}"),
        };
        for dep in pkg["dependencies"].as_array().unwrap() {
            let to = dep["name"].as_str().unwrap();
            if let Some(path) = dep["path"].as_str() {
                assert!(allowed.contains(&to), "{name} cannot depend on {to}");
                assert_eq!(
                    Path::new(path),
                    root.join(to),
                    "{name} links outside the independent workspace"
                );
            } else if !matches!(name, "ceek" | "ceek-corpus") {
                assert!(
                    matches!(to, "serde" | "thiserror"),
                    "{name} cannot depend on {to}"
                );
            }
        }
    }
}
