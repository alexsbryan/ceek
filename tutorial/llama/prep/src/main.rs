// SPDX-License-Identifier: AGPL-3.0-or-later
//! The prep for the tutorial's manual-against-the-code record (tutorial/llama/code.sh).
//!
//!   llama-manual-prep --repo <checkout> --commit <sha> --out <manual.jsonl>
//!
//! writes one document per tracked file of a git checkout at `commit`: every Markdown file a
//! `doc`, every source file a `code` document. Each names its own file (`file_paths`), and a code
//! document names what it spells, in five lists: its lower-case identifiers (`names`: `n_ctx`),
//! its upper-case ones (`constants`: `LLAMA_ARG_CTX_SIZE`), the long options it quotes
//! (`options`: `"--ctx-size"`), the paths it quotes (`routes`: `"/v1/embeddings"`) and, in a
//! build file, the programs it defines (`programs`: `set(TARGET llama-server)`). They are kept
//! apart because the engine matches an identity value with its case and punctuation folded away:
//! `--threads`, `-threads` and `threads`, or `TOP_K` and `top_k`, would each be one name for
//! several records, and a reference to it would be refused as ambiguous. An identifier mixing
//! cases (`Temperature`) is in no list. The lists are name resolution: they say which words the
//! code spells, never what a document states about one. The statements are the recipe's rules
//! (llama-cpp-findings.recipe.toml), read by the engine. A word only a documentation file spells
//! is no record, so a documentation claim naming it holds nothing, and that absence is the
//! engine's to report.
//!
//! Nothing is fetched and nothing is read from outside the checkout. The checkout's HEAD must be
//! `commit`, and its tracked files clean, or the prep refuses. The checkout is read, never built
//! or run.
//!
//! Moved here on 2026-12-20 from the evidence study that found the film's five contradictions
//! (docs/EVIDENCE_LEDGER.md row 33), its code unchanged, so the documents are that study's.

use std::collections::BTreeSet;
use std::io::Write;
use std::path::Path;
use std::process::{Command, ExitCode};

use regex::Regex;
use serde_json::json;

/// Directories whose files are another project's (vendored) or generated bundles.
const SKIP: &[&str] = &["vendor/", "tools/server/public", "tools/server/webui/", "examples/llama.android/", "examples/llama.swiftui/"];

/// Source files, by extension.
const CODE: &[&str] = &[
    "c", "cc", "cpp", "h", "hpp", "cu", "cuh", "m", "mm", "py", "sh", "cmake", "metal", "comp", "cl", "swift", "js", "ts",
];

fn git(repo: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .output()
        .map_err(|e| format!("git {args:?}: {e}"))?;
    if !out.status.success() {
        return Err(format!("git {args:?}: {}", String::from_utf8_lossy(&out.stderr)));
    }
    String::from_utf8(out.stdout).map_err(|e| format!("git {args:?}: {e}"))
}

fn kind(path: &str) -> Option<&'static str> {
    if SKIP.iter().any(|s| path.starts_with(s)) {
        return None;
    }
    let file = path.rsplit('/').next().unwrap_or(path);
    if file.ends_with(".md") {
        return Some("doc");
    }
    if file == "CMakeLists.txt" {
        return Some("code");
    }
    let ext = file.rsplit_once('.').map(|(_, e)| e)?;
    CODE.contains(&ext).then_some("code")
}

fn run(args: &[String]) -> Result<(), String> {
    let get = |flag: &str| -> Result<&str, String> {
        let i = args.iter().position(|a| a == flag).ok_or(format!("{flag} is required"))?;
        args.get(i + 1).map(String::as_str).ok_or(format!("{flag} has no value"))
    };
    let repo = Path::new(get("--repo")?);
    let commit = get("--commit")?;
    let out = get("--out")?;
    let head = git(repo, &["rev-parse", "HEAD"])?;
    if head.trim() != commit {
        return Err(format!("{} is at {}, not {commit}", repo.display(), head.trim()));
    }
    if !git(repo, &["status", "--porcelain", "--untracked-files=no"])?.trim().is_empty() {
        return Err(format!("{} has changed tracked files", repo.display()));
    }
    let ident = Regex::new(r"[A-Za-z_][A-Za-z0-9_]{2,}").unwrap();
    // A quoted option or path, as C, Python and shell quote them.
    let option = Regex::new(r#"["'](--[A-Za-z0-9][A-Za-z0-9_-]*)["'=]"#).unwrap();
    // A program a build file defines: set(TARGET llama-server), add_executable(llama-bench ...).
    let program = Regex::new(r"(?:set\(\s*TARGET|add_executable\()\s*(llama-[a-z0-9-]+)").unwrap();
    let route = Regex::new(r#"["'](/[A-Za-z0-9_][A-Za-z0-9_./{}:-]*)["']"#).unwrap();
    let files = git(repo, &["ls-files", "-z"])?;
    let mut w = std::io::BufWriter::new(std::fs::File::create(out).map_err(|e| format!("{out}: {e}"))?);
    let (mut docs, mut code, mut skipped) = (0usize, 0usize, 0usize);
    for path in files.split('\0').filter(|p| !p.is_empty()) {
        let Some(k) = kind(path) else { continue };
        let bytes = std::fs::read(repo.join(path)).map_err(|e| format!("{path}: {e}"))?;
        let Ok(text) = String::from_utf8(bytes) else {
            skipped += 1;
            continue;
        };
        if text.trim().is_empty() {
            skipped += 1;
            continue;
        }
        let mut doc = json!({
            "id": format!("llama.cpp:{path}"),
            "title": path,
            "text": text,
            "kind": k,
            "path": path,
            "ext": path.rsplit('/').next().and_then(|f| f.rsplit_once('.')).map(|(_, e)| e).unwrap_or(""),
            "file_paths": [path],
            "revision": commit,
        });
        if k == "code" {
            let idents: BTreeSet<&str> = ident.find_iter(&text).map(|m| m.as_str()).collect();
            let lower = |w: &&str| !w.bytes().any(|b| b.is_ascii_uppercase());
            let upper = |w: &&str| !w.bytes().any(|b| b.is_ascii_lowercase());
            let names: Vec<&str> = idents.iter().copied().filter(lower).collect();
            let constants: Vec<&str> = idents.iter().copied().filter(upper).collect();
            let quoted = |re: &Regex| -> BTreeSet<String> {
                re.captures_iter(&text).map(|c| c[1].to_string()).collect()
            };
            doc["names"] = json!(names);
            doc["constants"] = json!(constants);
            doc["options"] = json!(quoted(&option));
            doc["routes"] = json!(quoted(&route));
            doc["programs"] = json!(quoted(&program));
            code += 1;
        } else {
            docs += 1;
        }
        serde_json::to_writer(&mut w, &doc).map_err(|e| e.to_string())?;
        w.write_all(b"\n").map_err(|e| e.to_string())?;
    }
    w.flush().map_err(|e| e.to_string())?;
    eprintln!("{out}: {docs} doc, {code} code document(s); {skipped} empty or not UTF-8, skipped");
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
