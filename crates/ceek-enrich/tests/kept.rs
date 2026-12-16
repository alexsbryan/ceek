// SPDX-License-Identifier: AGPL-3.0-or-later
//! A kept question, end to end (docs/UI_LAYER_SPEC.md §2 move 3, §7.3): the
//! record `demo/citations.sh` builds (a source file whose timeout a recipe
//! rule reads as a pinned claim, so no model is called), a question kept
//! through the door, one fact changed in the source, `update` alone (it reads
//! the graph again the way it was last resolved), and the kept answer is seen
//! to change to the new claim, before and now, until it is marked seen. Then a
//! record that does not say how its graph was resolved: `update` with no
//! reader leaves the graph behind and says so, until `resolve`.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use serde_json::{Value, json};

const CORPUS: &str = "kept-demo";
const EMBED_MODEL: &str = "qwen3-embedding-0.6b";

fn write_source(root: &Path, line: &str, revision: &str) -> std::path::PathBuf {
    let issue = json!({"id":"example/server#1","title":"Slow uploads fail after five seconds",
        "content":"Uploads over a slow link fail after five seconds: the connection timeout is hardcoded in src/server.c.",
        "kind":"issue","author":"Rae Reporter <rae@example.invalid>",
        "people":["Rae Reporter <rae@example.invalid>"],"file_paths":["src/server.c"]});
    let code = json!({"id":"example/server:src/server.c","title":"src/server.c",
        "content":format!("int serve(void) {{\n    {line}\n    return listen_with(timeout);\n}}"),
        "kind":"code","author":"Ada Maintainer <ada@example.invalid>",
        "people":["Ada Maintainer <ada@example.invalid>"],"file_paths":["src/server.c"],"revision":revision});
    let source = root.join("source.jsonl");
    std::fs::write(&source, format!("{issue}\n{code}\n")).unwrap();
    source
}

fn write_recipe(root: &Path, source: &Path) -> std::path::PathBuf {
    let recipe = root.join("recipe.toml");
    std::fs::write(
        &recipe,
        format!(
            r#"[corpus]
id = "{CORPUS}"
name = "kept demo"
description = "A source file, an issue that names it, and a rule finding over the file."
license = ""
mesh_sharing = false
query_sharing = false
strip_think_blocks = false

[acquire]
type = "local_file"
path = "{source}"

[extract]
type = "jsonl"
content_field = "content"
title_field = "title"

[chunk]
type = "paragraph"
max_chars = 4096
overlap_chars = 0

[index]
fts = true
vector = false
embedding_model = "{EMBED_MODEL}"
embedding_dimensions = 1024
store_texts = true

[enrichment]
enabled = true
type = "atlas"

[enrichment.ontology]
version = 1
guidance = "A source file at one revision and an issue about it."

[enrichment.ontology.change]
document = {{ id = "id", author = "author" }}

[[enrichment.ontology.types]]
name = "person"
kind = "entity"
attributes = [{{ name = "handle", type = "text" }}, {{ name = "name", type = "text" }}]
identity = ["handle"]
source = {{ metadata = ["people"], attributes = {{ handle = "address", name = "display_name" }} }}

[[enrichment.ontology.types]]
name = "file"
kind = "entity"
attributes = [{{ name = "path", type = "text" }}]
identity = ["path"]
source = {{ metadata = ["file_paths"], attributes = {{ path = "value" }} }}

[[enrichment.ontology.types]]
name = "timeout_setting"
kind = "claim"
force = "assertive"
subject = "file"
attributes = [{{ name = "seconds", type = "text" }}]
rules = [{{ id = "timeout-literal", pattern = 'int serve\(void\) \{{\s+int timeout = (?P<seconds>[^;]+);', documents = {{ kind = ["code"] }} }}]
"#,
            source = source.display()
        ),
    )
    .unwrap();
    recipe
}

/// The embed double: every input the same vector, one request a
/// connection, as `tests/ergonomics.rs` serves it. The install and the
/// update embed; nothing this test checks is decided by a vector.
struct EmbedDouble {
    url: String,
    stop: Arc<AtomicBool>,
    task: Option<std::thread::JoinHandle<()>>,
}

impl EmbedDouble {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let task = std::thread::spawn(move || {
            while !stopping.load(Ordering::Relaxed) {
                let mut stream = match listener.accept() {
                    Ok((s, _)) => s,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(std::time::Duration::from_millis(5));
                        continue;
                    }
                    Err(e) => panic!("accept: {e}"),
                };
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(std::time::Duration::from_secs(5)))
                    .unwrap();
                let mut request = Vec::new();
                let header_end = loop {
                    let mut bytes = [0; 4096];
                    let n = stream.read(&mut bytes).unwrap();
                    assert!(n > 0);
                    request.extend_from_slice(&bytes[..n]);
                    if let Some(end) = request.windows(4).position(|s| s == b"\r\n\r\n") {
                        break end + 4;
                    }
                };
                let header = String::from_utf8_lossy(&request[..header_end]).into_owned();
                let length: usize = header
                    .lines()
                    .find_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        name.eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse().unwrap())
                    })
                    .unwrap_or(0);
                while request.len() < header_end + length {
                    let mut bytes = [0; 4096];
                    let n = stream.read(&mut bytes).unwrap();
                    assert!(n > 0);
                    request.extend_from_slice(&bytes[..n]);
                }
                let input: Value =
                    serde_json::from_slice(&request[header_end..header_end + length])
                        .unwrap_or(Value::Null);
                let count = input["input"].as_array().map_or(1, Vec::len);
                let data: Vec<_> = (0..count)
                    .map(|i| json!({"index": i, "embedding": vec![0.5; 1024]}))
                    .collect();
                let body = json!({"data": data, "usage": {"prompt_tokens": 1, "total_tokens": 1}})
                    .to_string();
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        Self {
            url,
            stop,
            task: Some(task),
        }
    }
}

impl Drop for EmbedDouble {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.task.take() {
            let _ = t.join();
        }
    }
}

fn command(root: &Path) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_ceek-enrich"));
    // The model service is a closed port: nothing here may call a model.
    c.env("SOVEREIGN_DATA_DIR", root)
        .env_remove("SVRNMESH_DATA_DIR")
        .env("SOVEREIGN_DAEMON_URL", "http://127.0.0.1:9")
        .env_remove("SVRNMESH_DAEMON_URL")
        // No models file but the flags: none on this computer is read.
        .env_remove("CEEK_MODELS")
        .env("XDG_CONFIG_HOME", root.join("config"));
    c
}

fn ceek_enrich(root: &Path, args: &[&str]) -> String {
    let out: Output = command(root).args(args).output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(
        out.status.success(),
        "ceek-enrich {args:?} exited {:?}\n{stdout}\n{}",
        out.status.code(),
        String::from_utf8_lossy(&out.stderr)
    );
    stdout
}

/// One stdio door session: `initialize`, then each call; the calls' results.
fn door(root: &Path, calls: &[(&str, Value)]) -> Vec<Value> {
    let mut lines = vec![
        json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
    ];
    for (i, (name, args)) in calls.iter().enumerate() {
        lines.push(json!({"jsonrpc":"2.0","id":i + 1,"method":"tools/call",
            "params":{"name":name,"arguments":args}}));
    }
    let mut child = command(root)
        .args(["mcp", "--stdio"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let mut stdin = child.stdin.take().unwrap();
        for l in &lines {
            writeln!(stdin, "{l}").unwrap();
        }
    }
    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let replies: Vec<Value> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(replies.len(), calls.len() + 1, "{replies:#?}");
    replies[1..]
        .iter()
        .map(|r| {
            assert!(r.get("error").is_none(), "{r:#}");
            assert_eq!(r["result"]["isError"], false, "{r:#}");
            r["result"].clone()
        })
        .collect()
}

fn text(r: &Value) -> &str {
    r["content"][0]["text"].as_str().unwrap()
}

/// RESOLVE with no reader (the rule reads the claim) and the family export.
fn read_graph(root: &Path) -> String {
    let out = ceek_enrich(
        root,
        &["resolve", CORPUS, "--no-reader", "--asker", "replay"],
    );
    ceek_enrich(root, &["ontology", "export", CORPUS]);
    out
}

#[test]
fn a_kept_answer_changes_with_the_record_and_says_so_until_seen() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    let source = write_source(root, "int timeout = 5;", "a1");
    let recipe = write_recipe(root, &source);
    let recipe = recipe.to_str().unwrap();
    let double = EmbedDouble::start();
    let embed = [
        "--embed-model",
        EMBED_MODEL,
        "--embed-base-url",
        double.url.as_str(),
    ];
    // The rule reads the claim, so no reader: the index only, then the graph
    // resolved with no reader, as demo/citations.sh builds it.
    ceek_enrich(
        root,
        &[&["install", recipe, "--index-only"][..], &embed].concat(),
    );
    ceek_enrich(root, &["init", CORPUS, "--from-corpus", CORPUS]);
    std::fs::write(
        root.join("enrichment").join(CORPUS).join("answers.jsonl"),
        "",
    )
    .unwrap();
    read_graph(root);

    // Keep the question through the door.
    let query = json!({ "target_type": "timeout_setting" });
    let kept = door(
        root,
        &[(
            "ask",
            json!({ "corpus": CORPUS, "query": query, "keep": true,
                    "question": "What is the server's connection timeout?" }),
        )],
    );
    let ask = &kept[0]["structuredContent"];
    assert_eq!(ask["answer"], "stated", "{ask:#}");
    let id = ask["kept"]["id"]
        .as_str()
        .expect("the question is kept")
        .to_string();
    assert!(
        text(&kept[0]).contains("Kept: this question runs again"),
        "{}",
        text(&kept[0])
    );
    let file: Value = serde_json::from_str(
        &std::fs::read_to_string(root.join("kept").join(CORPUS).join(format!("{id}.json")))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(file["format"], "cec-kept/1");
    // The query is stored, so a re-run needs no model.
    assert_eq!(file["query"]["target_type"], "timeout_setting");
    let before = file["kept"]["rows"][0]["cites"][0]["quote"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(before.contains("int timeout = 5;"), "{file:#}");
    assert!(
        file["kept"]["rows"][0]["cites"][0]["token"].is_string(),
        "{file:#}"
    );
    assert!(file["kept"]["source_snapshot"].is_string(), "{file:#}");

    // Nothing has changed: no saved answer is flagged.
    let quiet = door(
        root,
        &[
            ("corpora", json!({})),
            ("changed", json!({ "corpus": CORPUS })),
        ],
    );
    assert_eq!(
        quiet[0]["structuredContent"]["corpora"][0]["kept_changed"],
        0
    );
    assert_eq!(quiet[1]["structuredContent"]["kept_changed"], json!([]));

    // One fact changes in the source, and `update` alone (no `resolve`)
    // reads the graph again the way it was last resolved, then runs the kept
    // question, which answers from the new claim.
    write_source(root, "int timeout = 30;", "a2");
    let updated = ceek_enrich(root, &[&["update", recipe][..], &embed].concat());
    assert!(updated.contains("1 changed"), "{updated}");
    assert!(
        updated.contains("the graph is read again as it was last resolved"),
        "{updated}"
    );
    assert!(
        updated.contains("kept kept-demo: \"What is the server's connection timeout?\""),
        "{updated}"
    );
    assert!(
        !updated.contains("changed the documents but not the graph"),
        "{updated}"
    );
    let file: Value = serde_json::from_str(
        &std::fs::read_to_string(root.join("kept").join(CORPUS).join(format!("{id}.json")))
            .unwrap(),
    )
    .unwrap();
    let run = &file["runs"][0];
    assert_eq!(run["after"], "update");
    assert_eq!(run["graph"]["read_again"], true, "{run:#}");
    let now = &run["answer"]["rows"][0]["cites"][0];
    assert!(
        now["quote"].as_str().unwrap().contains("int timeout = 30;"),
        "{run:#}"
    );
    assert_eq!(now["pin_status"], "current", "{run:#}");

    // The door shows it: a count in `corpora`, before and now in `changed`.
    let shown = door(
        root,
        &[
            ("corpora", json!({})),
            ("corpora", json!({ "corpus": CORPUS })),
            ("changed", json!({ "corpus": CORPUS })),
            ("ask", json!({ "corpus": CORPUS, "query": query })),
        ],
    );
    assert_eq!(
        shown[0]["structuredContent"]["kept_changed"], 1,
        "{:#}",
        shown[0]
    );
    assert!(
        text(&shown[0]).contains("1 of your saved answers changed"),
        "{}",
        text(&shown[0])
    );
    assert_eq!(shown[1]["structuredContent"]["kept_changed"], 1);
    let changed = &shown[2]["structuredContent"]["kept_changed"];
    assert_eq!(changed.as_array().unwrap().len(), 1, "{changed:#}");
    let c = &changed[0];
    assert_eq!(c["id"], id.as_str());
    assert_eq!(c["after"], "update");
    // A claim row is named by its own words: the old claim left the answer
    // and the new one came in, each with its quote and revision.
    let d = &c["changes"];
    assert_eq!(d["answer"], json!({ "before": "stated", "now": "stated" }));
    let removed = &d["rows_removed"][0]["cites"][0];
    let added = &d["rows_added"][0]["cites"][0];
    assert!(
        removed["quote"]
            .as_str()
            .unwrap()
            .contains("int timeout = 5;"),
        "{c:#}"
    );
    assert_eq!(removed["revision"], "a1", "{c:#}");
    assert!(
        added["quote"]
            .as_str()
            .unwrap()
            .contains("int timeout = 30;"),
        "{c:#}"
    );
    assert_eq!(added["revision"], "a2", "{c:#}");
    assert_eq!(added["pin_status"], "current", "{c:#}");
    assert_eq!(
        shown[2]["structuredContent"]["graph_not_read_again"],
        Value::Null
    );
    let words = text(&shown[2]);
    assert!(
        words.contains("- before: stated; now: stated (run again after `update`)")
            && words.contains(
                "- added: \"int serve(void) { int timeout = 30;\" (in example/server:src/server.c, revision a2)"
            )
            && words.contains(
                "- no longer in the answer: \"int serve(void) { int timeout = 5;\" (in example/server:src/server.c, revision a1)"
            ),
        "{words}"
    );
    // An ask over the record says, in its text receipt, that a saved answer changed.
    assert!(
        text(&shown[3]).contains("1 of your saved answers on this record changed"),
        "{}",
        text(&shown[3])
    );

    // Seen only when marked; then nothing is flagged until the next change.
    let marked = door(
        root,
        &[
            ("changed", json!({ "corpus": CORPUS, "mark_seen": true })),
            ("corpora", json!({})),
        ],
    );
    assert_eq!(marked[0]["structuredContent"]["marked_seen"], 1);
    assert_eq!(
        marked[1]["structuredContent"]["corpora"][0]["kept_changed"],
        0
    );
    let listed = ceek_enrich(root, &["kept", "list", CORPUS]);
    assert!(
        listed.contains(&id) && !listed.contains("changed since"),
        "{listed}"
    );

    // A record that does not say how its graph was resolved, and no reader
    // given: the update still updates the index, says plainly that the graph
    // is behind and what brings it current, and the kept run records that.
    std::fs::remove_file(
        root.join("enrichment")
            .join(CORPUS)
            .join("install-state.json"),
    )
    .unwrap();
    write_source(root, "int timeout = 60;", "a3");
    let updated = ceek_enrich(root, &[&["update", recipe][..], &embed].concat());
    assert!(updated.contains("1 changed"), "{updated}");
    assert!(
        updated.contains("the graph was not read again")
            && updated.contains("no reader model: pass --reader-model")
            && updated.contains("`ceek-enrich install kept-demo`"),
        "{updated}"
    );
    let file: Value = serde_json::from_str(
        &std::fs::read_to_string(root.join("kept").join(CORPUS).join(format!("{id}.json")))
            .unwrap(),
    )
    .unwrap();
    let run = file["runs"].as_array().unwrap().last().unwrap();
    assert_eq!(run["graph"]["read_again"], false, "{run:#}");
    assert!(
        run["graph"]["note"]
            .as_str()
            .unwrap()
            .contains("no reader model"),
        "{run:#}"
    );
    // Before the graph is read again the answer still cites the old words,
    // and they are no longer the current source.
    let stale = &run["answer"]["rows"][0]["cites"][0];
    assert!(
        stale["quote"]
            .as_str()
            .unwrap()
            .contains("int timeout = 30;"),
        "{run:#}"
    );
    assert!(
        stale["pin_status"]
            .as_str()
            .unwrap()
            .starts_with("not the current source"),
        "{run:#}"
    );
    let behind = door(root, &[("changed", json!({ "corpus": CORPUS }))]);
    assert!(
        behind[0]["structuredContent"]["graph_not_read_again"].is_string(),
        "{:#}",
        behind[0]
    );
    // `resolve` reads it again, and the kept question with it.
    let resolved = read_graph(root);
    assert!(resolved.contains("CHANGED"), "{resolved}");
    let behind = door(root, &[("changed", json!({ "corpus": CORPUS }))]);
    assert_eq!(
        behind[0]["structuredContent"]["graph_not_read_again"],
        Value::Null
    );
}
