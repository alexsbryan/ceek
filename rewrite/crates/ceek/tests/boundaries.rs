//! Read Cargo's graph, including build, dev and optional path edges.
//! A renamed dependency still has to resolve inside this workspace.
use std::{path::Path, process::Command};

// A whole-workspace build unifies serde features with the host. Inspect only
// the four cores and their runtime dependencies, excluding host proc macros.
#[test]
fn cores_keep_std_out() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut tree = Command::new(env!("CARGO"));
    tree.current_dir(crates).args([
        "tree",
        "--locked",
        "--offline",
        "-e",
        "normal,no-proc-macro",
        "--prefix",
        "none",
        "--format",
        "{p}|{f}",
    ]);
    for name in [
        "corpus-protocol",
        "ceek-records",
        "ceek-evidence",
        "ceek-research",
    ] {
        let source = std::fs::read_to_string(crates.join(name).join("src/lib.rs")).unwrap();
        assert!(
            source.lines().any(|s| s.trim() == "#![no_std]"),
            "{name} lost no_std"
        );
        tree.args(["-p", name]);
    }
    let out = tree.output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    for line in String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .filter(|l| !l.is_empty())
    {
        let (_, features) = line.rsplit_once('|').unwrap();
        assert!(
            !features
                .trim_end_matches(" (*)")
                .split(',')
                .any(|f| f == "std"),
            "core dependency enabled std: {line}"
        );
    }
}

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
