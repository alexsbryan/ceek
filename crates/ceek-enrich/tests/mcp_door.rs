// SPDX-License-Identifier: AGPL-3.0-or-later
//! The MCP door (`ceek-enrich mcp --stdio`, docs/UI_LAYER_SPEC.md) over the
//! corpus `demo/citations.sh` builds: a source file and an issue about it, and
//! a recipe rule that finds the file's timeout as a pinned claim, so no model
//! is called (RESOLVE runs with no reader; the model service is a closed
//! port). A host's whole turn through the door: it lists the tools, finds the
//! record, reads its grammar, asks, writes an answer from the rows' tokens and
//! checks it. The door answers what the CLI answers, and declines what it
//! cannot.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;

use corpus_engine::{CorpusEngine, CorpusSpec, EmbedFn};
use serde_json::{Value, json};

const CORPUS: &str = "door-demo";
/// A query excluding a name the question never mentions, as JSON text.
const STRAY: &str = r#"{"target_type": "timeout_setting", "filters": [
    {"attribute": "name", "op": "contains", "value": "zzz", "negate": true}]}"#;

/// [`STRAY`] with the question's "not" cited for its exclusion.
fn asked_by_not() -> Value {
    let mut q: Value = serde_json::from_str(STRAY).unwrap();
    q["filters"][0]["asked_by"] = json!("not");
    q
}
const EMBED_MODEL: &str = "qwen3-embedding-0.6b";

/// demo/citations.sh's source at revision a1 and its recipe, minus the second
/// revision (a refresh needs the embedding service).
fn write_recipe(root: &Path) -> std::path::PathBuf {
    let issue = json!({"id":"example/server#1","title":"Slow uploads fail after five seconds",
        "content":"Uploads over a slow link fail after five seconds: the connection timeout is hardcoded in src/server.c.",
        "kind":"issue","author":"Rae Reporter <rae@example.invalid>",
        "people":["Rae Reporter <rae@example.invalid>"],"file_paths":["src/server.c"]});
    let code = json!({"id":"example/server:src/server.c","title":"src/server.c",
        "content":"// réglage — délai\nint serve(void) {\n    int timeout = 5;\n    return listen_with(timeout);\n}",
        "kind":"code","author":"Ada Maintainer <ada@example.invalid>",
        "people":["Ada Maintainer <ada@example.invalid>"],"file_paths":["src/server.c"],"revision":"a1"});
    let source = root.join("source.jsonl");
    std::fs::write(&source, format!("{issue}\n{code}\n")).unwrap();
    let recipe = root.join("recipe.toml");
    std::fs::write(
        &recipe,
        format!(
            r#"[corpus]
id = "{CORPUS}"
name = "door demo"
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

async fn ingest(root: &Path) {
    let recipes = root.join("recipes");
    let registered =
        corpus_engine::recipe_install::register(&write_recipe(root), &recipes).unwrap();
    let recipe = corpus_engine::Recipe::from_file(&registered.registered_at).unwrap();
    let embed: EmbedFn = Arc::new(|_| Box::pin(async { Ok(vec![0.5f32; 1024]) }));
    CorpusEngine::new(recipes, root.join("indexes"), embed)
        .with_embedding_model(EMBED_MODEL)
        .ingest(&CorpusSpec::Inline(Box::new(recipe)), None)
        .await
        .unwrap();
}

fn command(root: &Path) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_ceek-enrich"));
    c.env("SOVEREIGN_DATA_DIR", root)
        .env_remove("SVRNMESH_DATA_DIR")
        .env("SOVEREIGN_DAEMON_URL", "http://127.0.0.1:9")
        .env_remove("SVRNMESH_DAEMON_URL");
    c
}

fn ceek_enrich(root: &Path, args: &[&str]) {
    let out = command(root).args(args).output().unwrap();
    assert!(
        out.status.success(),
        "ceek-enrich {args:?} exited {:?}\n{}",
        out.status.code(),
        String::from_utf8_lossy(&out.stderr)
    );
}

/// One stdio session: `initialize`, then each call as `tools/call`. Returns
/// the replies by id.
fn session(root: &Path, extra: &[&str], calls: &[(&str, Value)]) -> Vec<Value> {
    let mut lines = vec![
        json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}),
    ];
    for (i, (name, args)) in calls.iter().enumerate() {
        lines.push(json!({"jsonrpc":"2.0","id":i + 2,"method":"tools/call",
            "params":{"name":name,"arguments":args}}));
    }
    let mut child = command(root)
        .arg("mcp")
        .arg("--stdio")
        .args(extra)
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
        "mcp exited {:?}: {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stderr)
    );
    let replies: Vec<Value> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(replies.len(), calls.len() + 2, "{replies:#?}");
    replies
}

fn result(r: &Value) -> &Value {
    assert!(r.get("error").is_none(), "{r:#}");
    &r["result"]
}

#[tokio::test]
async fn a_host_turn_through_the_door() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    ingest(root).await;
    ceek_enrich(root, &["init", CORPUS, "--from-corpus", CORPUS]);
    std::fs::write(
        root.join("enrichment").join(CORPUS).join("answers.jsonl"),
        "",
    )
    .unwrap();
    ceek_enrich(
        root,
        &["resolve", CORPUS, "--no-reader", "--asker", "replay"],
    );
    ceek_enrich(root, &["ontology", "export", CORPUS]);

    let replies = session(
        root,
        &[],
        &[
            ("corpora", json!({})),
            ("corpora", json!({ "corpus": CORPUS })),
            ("grammar", json!({ "corpus": CORPUS })),
            (
                "ask",
                json!({ "corpus": CORPUS, "query": { "target_type": "timeout_setting" } }),
            ),
            (
                "ask",
                json!({ "corpus": CORPUS, "query": { "target_type": "planet" } }),
            ),
            (
                "ask",
                json!({ "corpus": "not-here", "query": { "target_type": "timeout_setting" } }),
            ),
            (
                "changed",
                json!({ "corpus": CORPUS, "from": "0".repeat(64) }),
            ),
            ("nope", json!({})),
            (
                "ask",
                json!({ "corpus": CORPUS, "question": "What is the timeout?" }),
            ),
            (
                "ask",
                json!({ "corpus": CORPUS, "question": "What is the timeout?", "query": STRAY }),
            ),
            (
                "ask",
                json!({ "corpus": CORPUS, "question": "Which timeouts are not named zzz?", "query": asked_by_not() }),
            ),
            ("ask", json!({ "corpus": CORPUS, "query": STRAY })),
        ],
    );

    // initialize carries the instructions a host appends to its system prompt.
    let init = result(&replies[0]);
    assert_eq!(init["serverInfo"]["name"], "ceek-enrich");
    assert!(init["instructions"].as_str().unwrap().contains("[cite:"));
    let names: Vec<&str> = result(&replies[1])["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "corpora",
            "grammar",
            "ask",
            "check",
            "changed",
            "research",
            "documents",
            "read"
        ]
    );
    let tools = result(&replies[1])["tools"].as_array().unwrap();
    assert_eq!(
        tools[2]["_meta"]["ui"]["resourceUri"],
        "ui://ceek-enrich/receipt"
    );
    assert_eq!(init["capabilities"]["resources"], json!({}));

    let listed = &result(&replies[2])["structuredContent"];
    assert_eq!(listed["total"], 1, "{listed:#}");
    assert_eq!(
        listed["corpora"][0],
        json!({ "corpus": CORPUS, "graph": true, "checkable": true, "name": "door demo", "pinned": true })
    );

    let state = result(&replies[3]);
    assert_eq!(state["isError"], false, "{state:#}");
    assert_eq!(state["structuredContent"]["graph"], true);
    assert_eq!(state["structuredContent"]["checkable"], true);
    // The fixture's recipe declares no custody: said, never defaulted.
    assert_eq!(state["structuredContent"]["custody"], Value::Null);
    assert!(
        state["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("not public")
    );

    let grammar = result(&replies[4]);
    assert_eq!(grammar["isError"], false, "{grammar:#}");
    assert!(grammar["structuredContent"]["schema"].is_object());

    // The ask is the CLI's query: the one timeout finding, cited by token.
    let ask = result(&replies[5]);
    assert_eq!(ask["isError"], false, "{ask:#}");
    let out = &ask["structuredContent"];
    assert_eq!(out["answer"], "stated", "{out:#}");
    let rows = out["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "{out:#}");
    let tokens: Vec<&str> = rows
        .iter()
        .flat_map(|r| r["cites"].as_array().unwrap())
        .filter_map(|c| c["token"].as_str())
        .collect();
    assert!(!tokens.is_empty(), "no cite carries a token: {out:#}");
    let prefix = format!("cite:{CORPUS}:atlas:");
    assert!(tokens.iter().all(|t| t.starts_with(&prefix)), "{tokens:?}");
    assert!(
        ask["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains(tokens[0])
    );

    // A type the grammar does not declare is refused in the engine's words,
    // as an answer the model reads, not a transport error.
    let refused = &result(&replies[6])["structuredContent"];
    assert_eq!(refused["refusal"], "query_invalid", "{refused:#}");
    // A corpus not held, a snapshot not held: refusals the model reads.
    assert_eq!(result(&replies[7])["isError"], true);
    assert_eq!(result(&replies[8])["isError"], true);
    assert_eq!(replies[9]["error"]["code"], -32601);
    // A question with no query, on a door started with no query model: named,
    // never answered another way.
    let unwritten = result(&replies[10]);
    assert_eq!(unwritten["isError"], true);
    assert!(
        unwritten["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("no query model"),
        "{unwritten:#}"
    );
    // A negation the question does not ask for is refused, named; one whose
    // `asked_by` is in the question runs; with no question it runs unchecked
    // and says so.
    let stray = &result(&replies[11])["structuredContent"];
    assert_eq!(stray["refusal"], "query_invalid", "{stray:#}");
    assert!(
        stray["message"]
            .as_str()
            .unwrap()
            .contains("excludes \"whose name does not contain 'zzz'\""),
        "{stray:#}"
    );
    let asked = &result(&replies[12])["structuredContent"];
    assert_eq!(asked["answer"], "stated", "{asked:#}");
    let unchecked = &result(&replies[13])["structuredContent"];
    assert_eq!(unchecked["answer"], "stated", "{unchecked:#}");
    assert!(
        unchecked["notes"].as_array().unwrap().iter().any(|n| n
            .as_str()
            .unwrap()
            .contains("no question came with this query")),
        "{unchecked:#}"
    );

    // The host writes prose from the rows and checks it: a sentence citing a
    // token the ask issued is held; an uncited one is named.
    let answer = format!(
        "The server's connection timeout is five seconds. [{}] It was raised in the next release.",
        tokens[0]
    );
    let checked = session(
        root,
        &["--corpus", CORPUS],
        &[(
            "check",
            json!({ "corpus": CORPUS, "question": "What is the upload timeout?", "answer": answer,
                    "query": { "target_type": "timeout_setting" } }),
        )],
    );
    let check = result(&checked[2]);
    assert_eq!(check["isError"], false, "{check:#}");
    let sentences = check["structuredContent"]["checked"]["sentences"]
        .as_array()
        .unwrap();
    assert_eq!(sentences.len(), 2, "{check:#}");
    assert_eq!(sentences[0]["faults"], json!([]), "{check:#}");
    assert_eq!(sentences[1]["faults"], json!(["uncited"]), "{check:#}");
    // The answer is not handed back: a held sentence is its faults alone,
    // a faulty one keeps its text; the record counts its sentences.
    assert!(sentences[0].get("text").is_none(), "{check:#}");
    assert_eq!(
        sentences[1]["text"], "It was raised in the next release.",
        "{check:#}"
    );
    assert_eq!(
        check["structuredContent"]["record"]["sentences"], 2,
        "{check:#}"
    );
    assert_eq!(
        check["structuredContent"]["record"]["format"],
        "cec-answer/1"
    );
    // The query's rows are not handed back a second time; they are counted.
    assert_eq!(
        check["structuredContent"]["record"]["rows_not_listed"]["count"], 1,
        "{check:#}"
    );

    // The receipt the ask and check name is one self-contained page.
    let mut child = command(root)
        .args(["mcp", "--stdio"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(
        child.stdin.take().unwrap(),
        "{}",
        json!({"jsonrpc":"2.0","id":1,"method":"resources/read","params":{"uri":"ui://ceek-enrich/receipt"}})
    )
    .unwrap();
    let read: Value = serde_json::from_slice(&child.wait_with_output().unwrap().stdout).unwrap();
    let page = &read["result"]["contents"][0];
    assert_eq!(page["mimeType"], "text/html;profile=mcp-app", "{read:#}");
    let html = page["text"].as_str().unwrap();
    assert!(html.starts_with("<!DOCTYPE html>") && html.contains("ui/initialize"));
    assert!(
        !html.contains("http://") && !html.contains("https://"),
        "the page loads nothing"
    );

    // A door limited by --corpus serves nothing else.
    let limited = session(
        root,
        &["--corpus", CORPUS],
        &[("grammar", json!({ "corpus": "other" }))],
    );
    assert_eq!(result(&limited[2])["isError"], true);

    receipts_outlive_the_door(root, tokens[0]);
}

/// A door over HTTP on a free loopback port, up once it accepts connections.
struct HttpDoor {
    child: std::process::Child,
    port: u16,
}

impl HttpDoor {
    fn start(root: &Path) -> Self {
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let child = command(root)
            .args(["mcp", "--listen", &format!("127.0.0.1:{port}")])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        for _ in 0..200 {
            if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
                return Self { child, port };
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        panic!("the door did not listen on {port}");
    }

    /// One HTTP/1.1 request; the status and the body.
    fn request(&self, method: &str, path: &str, body: Option<&Value>) -> (u16, String) {
        use std::io::Read;
        let body = body.map(Value::to_string).unwrap_or_default();
        let mut s = std::net::TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        write!(
            s,
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Type: application/json\r\n\
             Accept: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            self.port,
            body.len()
        )
        .unwrap();
        let mut raw = String::new();
        s.read_to_string(&mut raw).unwrap();
        let status = raw[9..12].parse().unwrap();
        let (head, rest) = raw.split_once("\r\n\r\n").unwrap();
        let rest = if head
            .to_ascii_lowercase()
            .contains("transfer-encoding: chunked")
        {
            unchunk(rest)
        } else {
            rest.to_string()
        };
        (status, rest)
    }
}

impl Drop for HttpDoor {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn unchunk(mut s: &str) -> String {
    let mut out = String::new();
    while let Some((len, rest)) = s.split_once("\r\n") {
        let n = usize::from_str_radix(len.trim(), 16).unwrap_or(0);
        if n == 0 {
            break;
        }
        out.push_str(&rest[..n]);
        s = &rest[n + 2..];
    }
    out
}

/// The receipt is the answer of record: its link opens after the door that
/// made it has stopped and another has started, and an `ask` result's text
/// carries the receipt itself for a chat app that shows no page.
fn receipts_outlive_the_door(root: &Path, token: &str) {
    let first = HttpDoor::start(root);
    let (status, body) = first.request(
        "POST",
        "/mcp",
        Some(
            &json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"ask",
            "arguments":{"corpus": CORPUS, "query": {"target_type": "timeout_setting"}}}}),
        ),
    );
    assert_eq!(status, 200, "{body}");
    let reply: Value = serde_json::from_str(&body).unwrap();
    let text = reply["result"]["content"][0]["text"].as_str().unwrap();
    // The text is the receipt, as a turn's reply reads: word, quote, token, link.
    assert!(text.contains("Show it to the person as it is"), "{text}");
    assert!(text.contains("**stated**"), "{text}");
    assert!(
        text.contains("> int serve(void) {") || text.contains("int timeout = 5;"),
        "{text}"
    );
    assert!(text.contains(&format!("`[{token}]`")), "{text}");
    assert!(text.contains("Searched:"), "{text}");
    let url = reply["result"]["structuredContent"]["receipt_url"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        text.contains(&format!("[Open the receipt]({url})")),
        "{text}"
    );
    let path = url
        .split_once(&format!("127.0.0.1:{}", first.port))
        .unwrap()
        .1
        .to_string();
    drop(first);

    let id = path.rsplit('/').next().unwrap();
    let kept: Value = serde_json::from_str(
        &std::fs::read_to_string(root.join("receipts").join(format!("{id}.json"))).unwrap(),
    )
    .unwrap();
    assert_eq!(kept["format"], "cec-receipt/1");
    assert_eq!(kept["corpus"], CORPUS);

    let second = HttpDoor::start(root);
    let (status, page) = second.request("GET", &path, None);
    assert_eq!(status, 200, "{page}");
    assert!(page.contains("window.CEEK_RESULT"), "{page}");
    assert!(
        page.contains(token),
        "the page carries the answer it was made for"
    );
    let (status, _) = second.request("GET", &format!("/receipt/{}", "0".repeat(32)), None);
    assert_eq!(status, 404);
}

/// A stand-in for the `dr` binary (CEEK_DR_BIN): it checks the data root the
/// door made for the run (the model named in its config, the corpus linked
/// into its indexes), writes a report citing three quotes in its body (one
/// inside the pinned timeout claim, one verbatim from the issue where no claim
/// is pinned, one the record does not hold) and one in its Sources section,
/// and prints the report path and the model-call line as `dr` does. No model
/// is called: the DR's own mock backend still drafts through a live model
/// service, so the door's plumbing is tested against this fixture instead.
fn fixture_dr(root: &Path) -> std::path::PathBuf {
    let path = root.join("fixture-dr.sh");
    std::fs::write(
        &path,
        r#"#!/bin/sh
set -e
[ "$1" = deep-research ] || { echo "verb $1" >&2; exit 2; }
runs=""; corpus=""; maxcalls=""
while [ $# -gt 0 ]; do
  case "$1" in
    --run-dir) runs="$2"; shift ;;
    --corpora) corpus="$2"; shift ;;
    --max-calls) maxcalls="$2"; shift ;;
  esac
  shift
done
[ "$maxcalls" = 50 ] || { echo "max-calls not handed on: $maxcalls" >&2; exit 3; }
grep -q 'primary = "/research/fixture-model.gguf"' "$SVRNMESH_DATA_DIR/config.toml" || { echo "config names no fixture-model" >&2; exit 3; }
[ -f "$SVRNMESH_DATA_DIR/indexes/$corpus/_corpus_meta.json" ] || { echo "corpus $corpus not linked" >&2; exit 3; }
[ "$SOVEREIGN_DR_MODEL_LOCUS" = on_this_machine ] || { echo "locus not declared" >&2; exit 3; }
[ "$SOVEREIGN_DR_EMBED_URL" = http://127.0.0.1:8 ] || { echo "embed service not handed on: $SOVEREIGN_DR_EMBED_URL" >&2; exit 3; }
mkdir -p "$runs/dr-1"
cat > "$runs/dr-1/report.md" <<'R'
# The upload timeout

## Findings

The source sets "int timeout = 5" in its serve function. The issue reports that "Uploads over a slow link fail after five seconds". Some say "the timeout is ten minutes long".

## Sources

[1] "a quote in the sources section"
R
echo "round 1 of 1" >&2
echo 'dr: model calls {"chat_calls":3,"chat_failed":0,"prompt_tokens":120,"completion_tokens":40,"embed_calls":0,"embed_failed":0}' >&2
echo "report: $runs/dr-1/report.md"
"#,
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// One stdio door kept open: each request is written and its reply read
/// before the next, so a task the door starts lives across the polls.
struct Live {
    child: std::process::Child,
    stdin: std::process::ChildStdin,
    stdout: std::io::BufReader<std::process::ChildStdout>,
    id: u64,
}

impl Live {
    fn start(root: &Path, extra: &[&str], dr: &Path) -> Self {
        let mut child = command(root)
            .env("CEEK_DR_BIN", dr)
            .arg("mcp")
            .arg("--stdio")
            .args(extra)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = std::io::BufReader::new(child.stdout.take().unwrap());
        let mut live = Live {
            child,
            stdin,
            stdout,
            id: 0,
        };
        live.send("initialize", json!({"protocolVersion":"2025-06-18"}));
        live
    }

    fn send(&mut self, method: &str, params: Value) -> Value {
        use std::io::BufRead;
        self.id += 1;
        writeln!(
            self.stdin,
            "{}",
            json!({"jsonrpc":"2.0","id":self.id,"method":method,"params":params})
        )
        .unwrap();
        let mut line = String::new();
        self.stdout.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }

    fn call(&mut self, name: &str, args: Value) -> Value {
        let r = self.send("tools/call", json!({"name":name,"arguments":args}));
        result(&r).clone()
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[tokio::test]
async fn research_is_a_task_whose_quotes_are_aligned_and_cited() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    ingest(root).await;
    ceek_enrich(root, &["init", CORPUS, "--from-corpus", CORPUS]);
    std::fs::write(
        root.join("enrichment").join(CORPUS).join("answers.jsonl"),
        "",
    )
    .unwrap();
    ceek_enrich(
        root,
        &["resolve", CORPUS, "--no-reader", "--asker", "replay"],
    );
    ceek_enrich(root, &["ontology", "export", CORPUS]);
    let dr = fixture_dr(root);

    // A door with no research model refuses, named.
    let mut bare = Live::start(root, &[], &dr);
    let refused = bare.call(
        "research",
        json!({ "corpus": CORPUS, "question": "Why do uploads fail?" }),
    );
    assert_eq!(refused["isError"], true);
    assert!(
        refused["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("no research model"),
        "{refused:#}"
    );
    drop(bare);

    let mut door = Live::start(
        root,
        &[
            "--research-model",
            "fixture-model",
            "--research-base-url",
            "http://127.0.0.1:9/v1",
            // The chat-only service's neighbour that serves the embeddings,
            // handed to the DR as SOVEREIGN_DR_EMBED_URL (the fixture checks).
            "--research-embed-base-url",
            "http://127.0.0.1:8",
        ],
        &dr,
    );
    let started = door.call(
        "research",
        // The run's call cap is handed to the DR as --max-calls (the
        // fixture checks).
        json!({ "corpus": CORPUS, "question": "Why do uploads fail?", "max_calls": 50 }),
    );
    assert_eq!(started["isError"], false, "{started:#}");
    assert_eq!(started["structuredContent"]["state"], "running");
    assert_eq!(started["structuredContent"]["grade"], "research");
    let task = started["structuredContent"]["task"]
        .as_str()
        .unwrap()
        .to_string();

    let mut done = Value::Null;
    for _ in 0..300 {
        let polled = door.call("research", json!({ "task": task }));
        assert_eq!(polled["isError"], false, "{polled:#}");
        if polled["structuredContent"]["state"] == "done" {
            done = polled;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let out = &done["structuredContent"];
    assert_eq!(out["grade"], "research", "{done:#}");
    assert_eq!(out["model_calls"]["chat_calls"], 3);
    let quotes = out["quotes"].as_array().unwrap();
    assert_eq!(
        quotes.len(),
        3,
        "the Sources quote is not the report's: {out:#}"
    );
    let by = |q: &str| {
        quotes
            .iter()
            .find(|v| v["quote"] == q)
            .unwrap_or_else(|| panic!("{q}: {out:#}"))
    };

    let pinned = by("int timeout = 5");
    assert_eq!(pinned["status"], "aligned", "{pinned:#}");
    let token = pinned["cite"].as_str().unwrap();
    assert!(
        token.starts_with(&format!("cite:{CORPUS}:atlas:")),
        "{token}"
    );
    assert_eq!(pinned["cite_covers"], "the whole quote");

    let unpinned = by("Uploads over a slow link fail after five seconds");
    assert_eq!(unpinned["status"], "aligned", "{unpinned:#}");
    assert_eq!(unpinned["cite"], Value::Null);

    let made_up = by("the timeout is ten minutes long");
    assert_eq!(made_up["status"], "unaligned", "{made_up:#}");
    assert_eq!(
        out["quote_counts"],
        json!({ "quoted": 3, "aligned": 2, "unaligned": 1, "cited": 1 })
    );

    let text = done["content"][0]["text"].as_str().unwrap();
    assert!(text.starts_with("Research grade"), "{text}");
    assert!(
        text.contains(token) && text.contains("UNALIGNED \"the timeout is ten minutes long\""),
        "{text}"
    );

    // The token a research result carries is one `check` reopens, as it does
    // the token an `ask` issues.
    let checked = door.call(
        "check",
        json!({ "corpus": CORPUS, "question": "What is the timeout?",
                "answer": format!("The timeout is five seconds. [{token}]") }),
    );
    assert_eq!(
        checked["structuredContent"]["checked"]["sentences"][0]["faults"],
        json!([]),
        "{checked:#}"
    );
    // A stdio door keeps the checked answer as a receipt too, named by its
    // file (no page to link), so the map can draw it (map.rs).
    let file = checked["structuredContent"]["receipt_file"]
        .as_str()
        .unwrap_or_else(|| panic!("no receipt_file: {checked:#}"));
    assert!(
        file.starts_with(&root.join("receipts").display().to_string()),
        "{file}"
    );
    let kept: Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    assert_eq!(kept["tool"], "check");
    assert_eq!(checked["structuredContent"]["receipt_url"], Value::Null);

    // A task this door never started is named.
    let unknown = door.call("research", json!({ "task": "feedfeed" }));
    assert_eq!(unknown["isError"], true);
}

/// `ceek-enrich tool`: a door tool from the shell, with no MCP client and no
/// model, answering as it answers a chat app; a `check` run this way keeps
/// its receipt, so the map draws it.
#[tokio::test]
async fn a_door_tool_runs_from_the_shell() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    ingest(root).await;
    let run = |args: &[&str]| command(root).args(args).output().unwrap();

    let listed = run(&["tool", "list"]);
    assert!(listed.status.success());
    let names = String::from_utf8_lossy(&listed.stdout).to_string();
    assert!(
        names.lines().any(|l| l == "documents") && names.lines().any(|l| l == "check"),
        "{names}"
    );

    let docs = run(&[
        "tool",
        "documents",
        &json!({"corpus": CORPUS, "limit": 1, "passages": true, "text_any": ["timeout"]})
            .to_string(),
        "--json",
    ]);
    assert!(
        docs.status.success(),
        "{}",
        String::from_utf8_lossy(&docs.stderr)
    );
    let out: Value = serde_json::from_slice(&docs.stdout).unwrap();
    let cite = out["rows"][0]["passages"][0]["cite"]
        .as_str()
        .unwrap_or_else(|| panic!("{out:#}"))
        .to_string();

    let checked = run(&["tool", "check", &json!({"corpus": CORPUS, "question": "What is the timeout?", "answer": format!("A timeout is set. {cite}")}).to_string(), "--json"]);
    assert!(
        checked.status.success(),
        "{}",
        String::from_utf8_lossy(&checked.stderr)
    );
    let out: Value = serde_json::from_slice(&checked.stdout).unwrap();
    let file = out["receipt_file"]
        .as_str()
        .unwrap_or_else(|| panic!("{out:#}"));
    assert!(
        std::path::Path::new(file).starts_with(root.join("receipts")),
        "{file}"
    );

    // Usage errors exit 2 and name what is wrong; an unknown tool too.
    assert_eq!(
        run(&["tool", "documents", "{not json"]).status.code(),
        Some(2)
    );
    assert_eq!(run(&["tool", "documents", "[1]"]).status.code(), Some(2));
    let unknown = run(&["tool", "no-such-tool"]);
    assert_eq!(unknown.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&unknown.stderr).contains("no tool `no-such-tool`"));
}
