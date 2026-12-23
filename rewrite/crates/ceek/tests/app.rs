//! Application entry points: one release binary carrying the typed host over
//! CLI, MCP stdio, recorded chat calls, loopback HTTP and the live pages.
//! Offline only: synthetic JSONL records, no model, no outward connection.
#[path = "../src/http.rs"]
#[allow(dead_code)]
mod http;

use ceek::api::{Capability, Host, HostError, PROTOCOL_VERSION, Reply, Request};
use ceek::sessions::{ChatToolCall, Session};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_ceek")
}

fn ui_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../ui")
}

fn write_json(path: &Path, value: &Value) {
    fs::write(path, serde_json::to_vec(value).unwrap()).unwrap();
}

fn write_recipe(path: &Path) {
    write_json(
        path,
        &json!({
            "corpus": "app-demo",
            "scope": "Synthetic application corpus",
            "custody": "Personal",
            "split_headings": false,
            "ontology": {
                "fields": {
                    "record.cost": "One",
                    "record.note": "One"
                }
            },
            "rules": [
                {
                    "field": "record.cost",
                    "pattern": "cost (?<value>£[0-9]+)",
                    "subject": "record"
                },
                {
                    "field": "record.note",
                    "pattern": "(?s)note (?<value>.+?) £[0-9]+",
                    "subject": "record"
                }
            ]
        }),
    );
}

fn record(id: &str, content: &str, author: &str, bucket: &str, date: &str) -> Value {
    json!({
        "id": id,
        "content": content,
        "url": format!("https://example.test/{id}"),
        "author": author,
        "bucket": bucket,
        "date": date
    })
}

fn write_records(path: &Path, records: &[Value]) {
    let body = records
        .iter()
        .map(|record| serde_json::to_string(record).unwrap())
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    fs::write(path, body).unwrap();
}

fn cli(cwd: &Path, args: &[&str]) -> std::process::Output {
    Command::new(bin())
        .current_dir(cwd)
        .env_clear()
        .args(args)
        .output()
        .unwrap()
}

fn cli_json(cwd: &Path, args: &[&str]) -> Value {
    let out = cli(cwd, args);
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

fn writer(cwd: &Path) -> Host {
    Host::new(Capability::Writer).allowing(cwd)
}

fn reader(cwd: &Path) -> Host {
    Host::new(Capability::ReadOnly).allowing(cwd)
}

fn build(host: &Host, root: &Path, recipe: &Path, source: &Path) -> corpus_protocol::CorpusRef {
    match host
        .dispatch(
            PROTOCOL_VERSION,
            Request::Build {
                root: root.into(),
                recipe: recipe.into(),
                source: source.into(),
                metadata: None,
                refresh: false,
                reader_model: None,
                local_reader_port: None,
            },
        )
        .unwrap()
    {
        Reply::CorpusRef(at) => at,
        other => panic!("expected corpus ref, got {other:?}"),
    }
}

fn percent_encode(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn base_headers() -> BTreeMap<String, String> {
    BTreeMap::from([("host".to_string(), "127.0.0.1".to_string())])
}

fn http_get(path: &str, query: &str) -> http::HttpRequest {
    http::HttpRequest {
        method: "GET".into(),
        path: path.into(),
        query: query.into(),
        headers: base_headers(),
        body: Vec::new(),
    }
}

fn http_post(path: &str, body: &Value) -> http::HttpRequest {
    let mut headers = base_headers();
    headers.insert("content-type".into(), "application/json".into());
    http::HttpRequest {
        method: "POST".into(),
        path: path.into(),
        query: String::new(),
        headers,
        body: serde_json::to_vec(body).unwrap(),
    }
}

fn in_process(host: &Host, request: &http::HttpRequest) -> (u16, Value) {
    let response = http::handle(
        host,
        request,
        &http::ServerOptions::default(),
        &http::Cancellation::new(),
    );
    (
        response.status,
        serde_json::from_slice(&response.body).unwrap(),
    )
}

fn mcp_roundtrip(cwd: &Path, root: &Path, input: &str) -> Vec<Value> {
    let mut child = Command::new(bin())
        .current_dir(cwd)
        .env_clear()
        .args(["--read-only", "--root", root.to_str().unwrap(), "mcp"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "mcp child failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn chat_child(cwd: &Path, root: &Path, calls: &[ChatToolCall]) -> Vec<Value> {
    let file = cwd.join("chat-calls.json");
    write_json(&file, &serde_json::to_value(calls).unwrap());
    let out = cli(
        cwd,
        &[
            "--root",
            root.to_str().unwrap(),
            "chat",
            file.to_str().unwrap(),
        ],
    );
    assert!(
        out.status.success(),
        "chat child failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

fn node(cwd: &Path, script: &str, envs: &[(&str, &str)]) -> String {
    let mut command = Command::new("node");
    command
        .current_dir(cwd)
        .args(["--input-type=module", "-e", script])
        .env("UI_DIR", ui_dir().to_str().unwrap());
    for (key, value) in envs {
        command.env(key, value);
    }
    let out = command.output().unwrap_or_else(|error| {
        panic!("node is required for the live page check: {error}");
    });
    assert!(
        out.status.success(),
        "node script failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

fn raw_http(
    port: u16,
    method: &str,
    path: &str,
    body: Option<&[u8]>,
) -> std::io::Result<(u16, BTreeMap<String, String>, Vec<u8>)> {
    let mut stream = TcpStream::connect(("127.0.0.1", port))?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    let mut head =
        format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n");
    if let Some(body) = body {
        head.push_str(&format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\n",
            body.len()
        ));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    if let Some(body) = body {
        stream.write_all(body)?;
    }
    let mut response = Vec::new();
    stream.read_to_end(&mut response)?;
    let split = response
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .expect("response header terminator");
    let head = std::str::from_utf8(&response[..split]).unwrap();
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .unwrap()
        .split(' ')
        .nth(1)
        .unwrap()
        .parse::<u16>()
        .unwrap();
    let mut headers = BTreeMap::new();
    for line in lines {
        let (name, value) = line.split_once(':').unwrap();
        headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
    }
    Ok((status, headers, response[split + 4..].to_vec()))
}

struct ServerGuard(Child);
impl Drop for ServerGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap().port()
}

fn start_serve(cwd: &Path, root: &Path, port: u16) -> ServerGuard {
    let child = Command::new(bin())
        .current_dir(cwd)
        .env_clear()
        .args([
            "--root",
            root.to_str().unwrap(),
            "serve",
            "--write",
            "--bind",
            &format!("127.0.0.1:{port}"),
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let guard = ServerGuard(child);
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return guard;
        }
        assert!(
            Instant::now() < deadline,
            "serve child did not listen on {port}"
        );
        thread::sleep(Duration::from_millis(40));
    }
}

#[test]
fn cli_mcp_chat_http_round_trips_and_operation_matrix() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path();
    let recipe = cwd.join("recipe.json");
    write_recipe(&recipe);
    let records = cwd.join("records.jsonl");
    write_records(
        &records,
        &[
            record(
                "doc-a",
                "𝔘nïcode 😀 note café <b>bold</b> £10",
                "Ada",
                "bucket-a",
                "2026-01-01",
            ),
            record(
                "doc-b",
                "Second record note plain £20",
                "Grace",
                "bucket-b",
                "2026-01-02",
            ),
        ],
    );
    let root = cwd.join("store");
    let pin = cli_json(
        cwd,
        &["--root", "store", "build", "recipe.json", "records.jsonl"],
    );

    // Child CLI: describe, map, exact document read, explore, claims, consult.
    let describe = cli_json(cwd, &["--root", "store", "describe"]);
    assert_eq!(describe["corpus"], "app-demo");
    assert_eq!(describe["scope"], "Synthetic application corpus");
    assert_eq!(describe["current"], pin);
    assert_eq!(describe["revisions"].as_array().unwrap().len(), 1);
    assert_eq!(describe["missing_media"], "absent");

    let map = cli_json(
        cwd,
        &[
            "--root",
            "store",
            "map",
            "--group-by",
            "bucket",
            "--time-by",
            "date",
        ],
    );
    assert_eq!(map["at"], pin);
    assert_eq!(map["documents"].as_array().unwrap().len(), 2);
    let doc_a = map["documents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|doc| doc["document"] == "doc-a")
        .unwrap()
        .clone();
    let hash = doc_a["record_hash"].as_str().unwrap().to_string();
    let pin_file = cwd.join("pin.json");
    write_json(&pin_file, &pin);

    let document = cli_json(
        cwd,
        &[
            "--root",
            "store",
            "open-document",
            "--at",
            "pin.json",
            "doc-a",
            &hash,
        ],
    );
    assert_eq!(document["document"], "doc-a");
    assert_eq!(document["record_hash"], hash);
    assert_eq!(document["origin"], "https://example.test/doc-a");
    assert!(document["text"].as_str().unwrap().contains("𝔘nïcode 😀"));
    assert!(
        document["quote"]
            .as_str()
            .unwrap()
            .contains("café <b>bold</b>")
    );
    assert!(document["start"].is_u64() && document["end"].is_u64());
    assert_eq!(document["metadata"]["author"], "Ada");

    let wrong = cli(
        cwd,
        &[
            "--root",
            "store",
            "open-document",
            "--at",
            "pin.json",
            "doc-a",
            &"f".repeat(64),
        ],
    );
    assert!(!wrong.status.success());
    assert!(
        String::from_utf8_lossy(&wrong.stderr).contains("mismatch"),
        "{}",
        String::from_utf8_lossy(&wrong.stderr)
    );

    let explore = cli_json(
        cwd,
        &[
            "--root",
            "store",
            "explore",
            "--contains",
            "note",
            "--by",
            "bucket",
            "--limit",
            "10",
        ],
    );
    assert_eq!(explore["matched"], 2);
    assert_eq!(explore["at"], pin);
    let claims = cli_json(cwd, &["--root", "store", "claims"]);
    assert_eq!(claims["at"], pin);
    assert!(!claims["claims"].as_array().unwrap().is_empty());

    let consult_file = cwd.join("consult.json");
    write_json(
        &consult_file,
        &json!({"text": "note café <b>bold</b> £10", "stretch": null, "limit": 10}),
    );
    let consult = cli_json(cwd, &["--root", "store", "consult", "consult.json"]);
    assert_eq!(consult["at"], pin);
    assert!(consult["coverage"]["examined"].is_array());
    assert!(!consult["considerations"].as_array().unwrap().is_empty());

    let survey = cli_json(
        cwd,
        &[
            "--root",
            "store",
            "survey",
            root.to_str().unwrap(),
            "--field",
            "record.cost",
        ],
    );
    assert_eq!(survey["pins"].as_array().unwrap().len(), 1);
    assert!(survey["survey"].is_object());

    // Child MCP stdio round trip over the same operations.
    let root_str = root.to_str().unwrap();
    let mcp_input = [
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18"}}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
        json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "describe", "arguments": {"root": root_str}}}),
        json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "map", "arguments": {"root": root_str, "group_by": "bucket", "time_by": "date"}}}),
        json!({"jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": {"name": "open-document", "arguments": {"root": root_str, "at": pin, "document": "doc-a", "record_hash": hash}}}),
        json!({"jsonrpc": "2.0", "id": 6, "method": "tools/call", "params": {"name": "consult", "arguments": {"root": root_str, "input": consult_file.to_str().unwrap()}}}),
    ]
    .iter()
    .map(Value::to_string)
    .collect::<Vec<_>>()
    .join("\n")
        + "\n";
    let replies = mcp_roundtrip(cwd, &root, &mcp_input);
    assert_eq!(replies.len(), 6, "{replies:#?}");
    assert_eq!(replies[0]["result"]["protocolVersion"], "2025-06-18");
    let tool_names: Vec<&str> = replies[1]["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    assert!(tool_names.contains(&"describe"));
    assert!(tool_names.contains(&"open-document"));
    assert_eq!(replies[2]["result"]["structuredContent"], describe);
    assert_eq!(replies[3]["result"]["structuredContent"], map);
    assert_eq!(replies[4]["result"]["structuredContent"], document);
    assert_eq!(replies[5]["result"]["structuredContent"], consult);

    // Child chat adapter round trip using the same recorded calls.
    let calls = vec![
        ChatToolCall::new("call-describe", "describe", json!({"root": root_str})),
        ChatToolCall::new(
            "call-map",
            "map",
            json!({"root": root_str, "group_by": "bucket", "time_by": "date"}),
        ),
        ChatToolCall::new(
            "call-open",
            "open-document",
            json!({"root": root_str, "at": pin, "document": "doc-a", "record_hash": hash}),
        ),
    ];
    let chat_results = chat_child(cwd, &root, &calls);
    assert_eq!(chat_results.len(), 3);
    assert_eq!(chat_results[0]["structured"], describe);
    assert_eq!(chat_results[1]["structured"], map);
    assert_eq!(chat_results[2]["structured"], document);
    for result in &chat_results {
        assert_eq!(result["is_error"], false);
        let content: Value = serde_json::from_str(result["content"].as_str().unwrap()).unwrap();
        assert_eq!(content, result["structured"]);
    }

    // HTTP adapter equals the CLI on the same operations.
    let host = writer(cwd);
    let (status, body) = in_process(
        &host,
        &http_get(
            "/v1/corpus/describe",
            &format!("root={}", percent_encode(root_str)),
        ),
    );
    assert_eq!(status, 200, "{body}");
    assert_eq!(body, describe);
    let (status, body) = in_process(
        &host,
        &http_post(
            "/v1/corpus/map",
            &json!({"root": root, "group_by": "bucket", "time_by": "date"}),
        ),
    );
    assert_eq!(status, 200, "{body}");
    assert_eq!(body, map);
    let (status, body) = in_process(
        &host,
        &http_post(
            "/v1/corpus/open-document",
            &json!({"root": root, "at": pin, "document": "doc-a", "record_hash": hash}),
        ),
    );
    assert_eq!(status, 200, "{body}");
    assert_eq!(body, document);
    let (status, body) = in_process(
        &host,
        &http_post(
            "/v1/corpus/consult",
            &json!({"root": root, "input": consult_file}),
        ),
    );
    assert_eq!(status, 200, "{body}");
    assert_eq!(body, consult);

    // Typed HTTP refusal detail is preserved (audit finding 6).
    let (status, body) = in_process(
        &host,
        &http_post("/v1/corpus/ask", &json!({"root": root, "field": "no.such"})),
    );
    assert_eq!(status, 422, "{body}");
    assert_eq!(body["error"]["kind"], "operation");
    assert_eq!(body["error"]["detail"]["kind"], "unknown_field");

    // Operation matrix: every host operation is served by each adapter.
    let ops: BTreeSet<String> = Capability::Writer
        .operations()
        .into_iter()
        .map(|op| {
            serde_json::to_value(op)
                .unwrap()
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    let tools: BTreeSet<String> = Session::new(Host::new(Capability::Writer))
        .tools()
        .into_iter()
        .map(|tool| tool.name)
        .collect();
    assert_eq!(tools, ops, "MCP/chat tool matrix drifted");
    let routes: BTreeSet<String> = http::API_ROUTES
        .iter()
        .map(|(_, path)| match *path {
            "/v1/recipe/test" => "recipe-test".to_string(),
            other => other.rsplit('/').next().unwrap().to_string(),
        })
        .collect();
    assert_eq!(routes, ops, "HTTP route matrix drifted");
    let help = String::from_utf8(cli(cwd, &["--help"]).stdout).unwrap();
    let mut cli_ops: BTreeSet<String> = help
        .lines()
        .skip_while(|line| !line.starts_with("Commands:"))
        .skip(1)
        .take_while(|line| line.starts_with("  "))
        .filter_map(|line| line.split_whitespace().next())
        .map(|name| match name {
            "keep" => "keep-query".to_string(),
            "archive" => "inspect-archive".to_string(),
            other => other.to_string(),
        })
        .filter(|name| !matches!(name.as_str(), "help" | "serve" | "mcp" | "chat"))
        .collect();
    cli_ops.insert("refresh".into());
    assert_eq!(cli_ops, ops, "CLI command matrix drifted");
}

#[test]
fn live_pages_describe_stale_view_exact_receipt_and_loss_of_service() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path();
    let recipe = cwd.join("recipe.json");
    write_recipe(&recipe);
    let records = cwd.join("records.jsonl");
    write_records(
        &records,
        &[
            record(
                "doc-a",
                "𝔘nïcode 😀 note café <b>bold</b> £10",
                "Ada",
                "bucket-a",
                "2026-01-01",
            ),
            record(
                "doc-b",
                "Second record note plain £20",
                "Grace",
                "bucket-b",
                "2026-01-02",
            ),
        ],
    );
    let root = cwd.join("store");
    let pin1 = cli_json(
        cwd,
        &["--root", "store", "build", "recipe.json", "records.jsonl"],
    );
    let pin1_rev = pin1["revision"].as_str().unwrap().to_string();

    let port = free_port();
    let mut server = start_serve(cwd, &root, port);
    let base = format!("http://127.0.0.1:{port}");
    let root_str = root.to_str().unwrap();

    // Live assets are served from the release binary at the three views.
    for path in ["/", "/map", "/explore", "/claims"] {
        let (status, headers, body) = raw_http(port, "GET", path, None).unwrap();
        assert_eq!(status, 200, "{path}");
        assert_eq!(
            headers.get("content-type").map(String::as_str),
            Some("text/html; charset=utf-8")
        );
        let text = String::from_utf8(body).unwrap();
        assert!(text.contains("port.js"), "{path}: missing port.js");
    }
    for (path, expected) in [
        ("/app.js", "export function createViewer"),
        ("/port.js", "httpReadPort"),
        ("/style.css", ":focus-visible"),
    ] {
        let (status, _, body) = raw_http(port, "GET", path, None).unwrap();
        assert_eq!(status, 200, "{path}");
        assert!(
            String::from_utf8(body).unwrap().contains(expected),
            "{path} missing {expected}"
        );
    }

    // The live port drives the viewer against the changing root.
    let page_script = r#"
import assert from 'node:assert/strict';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
const ui = process.env.UI_DIR;
const app = await import(pathToFileURL(path.join(ui, 'app.js')).href);
const port = await import(pathToFileURL(path.join(ui, 'port.js')).href);
const read = port.httpReadPort({ root: process.env.CEEK_ROOT, base: process.env.CEEK_BASE });
const describe = await read.describe();
assert.equal(describe.missing_media, 'absent');
assert.equal(describe.current.revision, process.env.CEEK_PIN1);
assert.equal(describe.revisions.length, 1);
const marks = (tree) => {
  const out = [];
  const walk = (node) => {
    if (!node || typeof node !== 'object') return;
    if (node.tag === 'mark') out.push((node.children || []).join(''));
    for (const child of node.children || []) walk(child);
  };
  walk(tree);
  return out.join('');
};
const viewer = app.createViewer({ read, location: { pathname: '/map', search: '' } });
await viewer.load();
assert.equal(viewer.state.projection.at.revision, process.env.CEEK_PIN1);
const doc = viewer.state.projection.documents.find((item) => item.document === 'doc-a');
assert.ok(doc);
await viewer.openDocument(doc);
assert.equal(viewer.state.selection.error, null);
assert.equal(viewer.state.selection.receipt.record_hash, doc.record_hash);
assert.ok(viewer.state.selection.receipt.text.includes('£10'));
assert.equal(marks(viewer.tree()), viewer.state.selection.receipt.quote);
const claimsViewer = app.createViewer({ read, location: { pathname: '/claims', search: '' } });
await claimsViewer.load();
const claim = claimsViewer.state.projection.claims.find((item) => item.citation.document === 'doc-a');
assert.ok(claim);
await claimsViewer.selectClaim(claim);
assert.equal(claimsViewer.state.selection.error, null);
assert.ok(claimsViewer.state.selection.receipt.text.includes('£10'));
assert.equal(marks(claimsViewer.tree()), claim.quote);
console.log('pages ok');
"#;
    let out = node(
        cwd,
        page_script,
        &[
            ("CEEK_ROOT", root_str),
            ("CEEK_BASE", &base),
            ("CEEK_PIN1", &pin1_rev),
        ],
    );
    assert!(out.contains("pages ok"), "{out}");

    // Change a record and build a new revision.
    let records2 = cwd.join("records2.jsonl");
    write_records(
        &records2,
        &[
            record(
                "doc-a",
                "𝔘nïcode 😀 note café <b>bold</b> £15",
                "Ada",
                "bucket-a",
                "2026-01-01",
            ),
            record(
                "doc-b",
                "Second record note plain £20",
                "Grace",
                "bucket-b",
                "2026-01-02",
            ),
        ],
    );
    let pin2 = cli_json(
        cwd,
        &["--root", "store", "build", "recipe.json", "records2.jsonl"],
    );
    let pin2_rev = pin2["revision"].as_str().unwrap().to_string();
    assert_ne!(pin1, pin2);

    let changed_script = r#"
import assert from 'node:assert/strict';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
const ui = process.env.UI_DIR;
const app = await import(pathToFileURL(path.join(ui, 'app.js')).href);
const port = await import(pathToFileURL(path.join(ui, 'port.js')).href);
const read = port.httpReadPort({ root: process.env.CEEK_ROOT, base: process.env.CEEK_BASE });
const describe = await read.describe();
assert.equal(describe.current.revision, process.env.CEEK_PIN2);
assert.equal(describe.revisions.length, 2);
const viewer = app.createViewer({ read, location: { pathname: '/map', search: '' } });
await viewer.load();
assert.equal(viewer.state.projection.at.revision, process.env.CEEK_PIN2);
await viewer.viewAt(process.env.CEEK_PIN1);
assert.equal(viewer.state.projection.at.revision, process.env.CEEK_PIN1);
assert.match(viewer.state.stale, /Stale view: pinned at .*; current is /);
const oldDoc = viewer.state.projection.documents.find((item) => item.document === 'doc-a');
await viewer.openDocument(oldDoc);
assert.equal(viewer.state.selection.error, null);
assert.ok(viewer.state.selection.receipt.text.includes('£10'));
assert.ok(!viewer.state.selection.receipt.text.includes('£15'));
const currentMap = await read.map({});
const newDoc = currentMap.documents.find((item) => item.document === 'doc-a');
assert.notEqual(newDoc.record_hash, oldDoc.record_hash);
const newReceipt = await read.openDocument(newDoc);
assert.ok(newReceipt.text.includes('£15'));
await assert.rejects(
  () => read.openDocument({ ...newDoc, record_hash: 'f'.repeat(64) }),
  /mismatch/,
);
console.log('changed ok');
"#;
    let out = node(
        cwd,
        changed_script,
        &[
            ("CEEK_ROOT", root_str),
            ("CEEK_BASE", &base),
            ("CEEK_PIN1", &pin1_rev),
            ("CEEK_PIN2", &pin2_rev),
        ],
    );
    assert!(out.contains("changed ok"), "{out}");

    // A stalled connection does not block another client (no loss of service).
    let stalled = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let (status, _, _) = raw_http(port, "GET", "/v1/capabilities", None).unwrap();
    assert_eq!(status, 200);
    drop(stalled);

    // Stop the service: the port reports loss of service rather than stale data.
    server.0.kill().unwrap();
    let _ = server.0.wait();
    let deadline = Instant::now() + Duration::from_secs(5);
    while raw_http(port, "GET", "/v1/capabilities", None).is_ok() {
        assert!(Instant::now() < deadline, "serve child did not stop");
        thread::sleep(Duration::from_millis(40));
    }
    let loss_script = r#"
import assert from 'node:assert/strict';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
const ui = process.env.UI_DIR;
const port = await import(pathToFileURL(path.join(ui, 'port.js')).href);
const read = port.httpReadPort({ root: process.env.CEEK_ROOT, base: process.env.CEEK_BASE });
await assert.rejects(() => read.describe(), /unavailable/);
console.log('loss ok');
"#;
    let out = node(
        cwd,
        loss_script,
        &[("CEEK_ROOT", root_str), ("CEEK_BASE", &base)],
    );
    assert!(out.contains("loss ok"), "{out}");
}

#[test]
fn mcp_late_cancellation_is_inert_and_does_not_block_a_reused_id() {
    let mut session = Session::new(Host::new(Capability::ReadOnly));
    let first = session
        .handle_mcp(json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": "capabilities", "arguments": {}}
        }))
        .unwrap();
    assert_eq!(first["result"]["isError"], false);
    assert!(
        session
            .handle_mcp(json!({
                "jsonrpc": "2.0", "method": "notifications/cancelled",
                "params": {"requestId": 1}
            }))
            .is_none()
    );
    let again = session
        .handle_mcp(json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": "capabilities", "arguments": {}}
        }))
        .unwrap();
    assert_eq!(again["result"]["isError"], false);
}

#[test]
fn read_only_install_is_forbidden_and_exact_document_selector_refuses_fallbacks() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path();
    let recipe = cwd.join("recipe.json");
    write_recipe(&recipe);
    let records = cwd.join("records.jsonl");
    write_records(
        &records,
        &[
            record(
                "doc-a",
                "𝔘nïcode 😀 note café <b>bold</b> £10",
                "Ada",
                "bucket-a",
                "2026-01-01",
            ),
            record(
                "doc-b",
                "Second record note plain £20",
                "Grace",
                "bucket-b",
                "2026-01-02",
            ),
        ],
    );
    let root = cwd.join("store");
    let host = writer(cwd);
    let pin1 = build(&host, &root, &recipe, &records);

    // Pack with the child CLI, then refuse install for every read-only adapter.
    let package = cwd.join("package");
    cli_json(cwd, &["--root", "store", "pack", "package"]);
    let reference = cwd.join("reference.json");
    write_json(&reference, &serde_json::to_value(&pin1).unwrap());
    let clean = cwd.join("clean");
    let out = cli(
        cwd,
        &[
            "--read-only",
            "--root",
            "clean",
            "install",
            "package",
            "reference.json",
        ],
    );
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr)
            .contains("read-only capability cannot perform install"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!clean.exists());

    let read_host = reader(cwd);
    let (status, body) = in_process(
        &read_host,
        &http_post(
            "/v1/corpus/install",
            &json!({"root": clean, "directory": package, "reference": reference}),
        ),
    );
    assert_eq!(status, 403, "{body}");
    assert_eq!(body["error"]["kind"], "capability_denied");
    assert_eq!(body["error"]["capability"], "read-only");
    assert_eq!(body["error"]["operation"], "install");
    assert!(!clean.exists());

    let mut session = Session::new(read_host.clone());
    let mcp = session
        .handle_mcp(json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {
                "name": "install",
                "arguments": {
                    "root": clean, "directory": package, "reference": reference
                }
            }
        }))
        .unwrap();
    assert_eq!(mcp["result"]["isError"], true);
    assert_eq!(
        mcp["result"]["structuredContent"]["error"]["code"],
        "capability_denied"
    );
    let chat = session.chat_call(&ChatToolCall::new(
        "call-install",
        "install",
        json!({"root": clean, "directory": package, "reference": reference}),
    ));
    assert!(chat.is_error);
    assert_eq!(chat.structured, mcp["result"]["structuredContent"]);
    assert!(!clean.exists());

    // Exact document read requires all three selectors and refuses a mismatch.
    let map = match read_host
        .dispatch(
            PROTOCOL_VERSION,
            Request::Map {
                root: root.clone(),
                at: Some(pin1.clone()),
                since: None,
                group_by: None,
                time_by: None,
            },
        )
        .unwrap()
    {
        Reply::Map(map) => map,
        other => panic!("expected map, got {other:?}"),
    };
    let doc_a = map
        .documents
        .iter()
        .find(|doc| doc.document == "doc-a")
        .unwrap()
        .clone();
    let missing = [
        (
            Request::OpenDocument {
                root: root.clone(),
                at: None,
                document: Some("doc-a".into()),
                record_hash: Some(doc_a.record_hash.clone()),
            },
            "at",
        ),
        (
            Request::OpenDocument {
                root: root.clone(),
                at: Some(pin1.clone()),
                document: None,
                record_hash: Some(doc_a.record_hash.clone()),
            },
            "document",
        ),
        (
            Request::OpenDocument {
                root: root.clone(),
                at: Some(pin1.clone()),
                document: Some("doc-a".into()),
                record_hash: None,
            },
            "record_hash",
        ),
        (
            Request::OpenDocument {
                root: root.clone(),
                at: Some(pin1.clone()),
                document: Some("doc-a".into()),
                record_hash: Some(String::new()),
            },
            "record_hash",
        ),
    ];
    for (request, field) in missing {
        let refused = read_host.dispatch(PROTOCOL_VERSION, request).unwrap_err();
        assert!(
            matches!(refused, HostError::MissingSelector(name) if name == field),
            "{refused:?}"
        );
    }
    let mismatched = read_host
        .dispatch(
            PROTOCOL_VERSION,
            Request::OpenDocument {
                root: root.clone(),
                at: Some(pin1.clone()),
                document: Some("doc-a".into()),
                record_hash: Some("f".repeat(64)),
            },
        )
        .unwrap_err();
    assert!(mismatched.to_string().contains("mismatch"), "{mismatched}");
    let absent = read_host
        .dispatch(
            PROTOCOL_VERSION,
            Request::OpenDocument {
                root: root.clone(),
                at: Some(pin1.clone()),
                document: Some("no-such-doc".into()),
                record_hash: Some(doc_a.record_hash.clone()),
            },
        )
        .unwrap_err();
    assert!(absent.to_string().contains("not held"), "{absent}");
    // Through HTTP the missing selector is a typed 400 and the mismatch 422.
    let (status, body) = in_process(
        &read_host,
        &http_post(
            "/v1/corpus/open-document",
            &json!({"root": root, "at": pin1, "document": "doc-a"}),
        ),
    );
    assert_eq!(status, 400, "{body}");
    assert_eq!(body["error"]["kind"], "missing_selector");
    assert_eq!(body["error"]["selector"], "record_hash");
    let (status, body) = in_process(
        &read_host,
        &http_post(
            "/v1/corpus/open-document",
            &json!({
                "root": root, "at": pin1, "document": "doc-a",
                "record_hash": "f".repeat(64)
            }),
        ),
    );
    assert_eq!(status, 422, "{body}");
    assert_eq!(body["error"]["kind"], "operation");

    // A later revision keeps the old pin and hash exact, and never falls back.
    let records2 = cwd.join("records2.jsonl");
    write_records(
        &records2,
        &[
            record(
                "doc-a",
                "𝔘nïcode 😀 note café <b>bold</b> £15",
                "Ada",
                "bucket-a",
                "2026-01-01",
            ),
            record(
                "doc-b",
                "Second record note plain £20",
                "Grace",
                "bucket-b",
                "2026-01-02",
            ),
        ],
    );
    let pin2 = build(&host, &root, &recipe, &records2);
    assert_ne!(pin1, pin2);
    let old = match read_host
        .dispatch(
            PROTOCOL_VERSION,
            Request::OpenDocument {
                root: root.clone(),
                at: Some(pin1.clone()),
                document: Some("doc-a".into()),
                record_hash: Some(doc_a.record_hash.clone()),
            },
        )
        .unwrap()
    {
        Reply::Document(document) => document,
        other => panic!("expected document, got {other:?}"),
    };
    assert_eq!(old.at, pin1);
    assert!(old.text.contains("£10"));
    assert!(!old.text.contains("£15"));
    assert_eq!(old.record_hash, doc_a.record_hash);
    let describe = match read_host
        .dispatch(PROTOCOL_VERSION, Request::Describe { root: root.clone() })
        .unwrap()
    {
        Reply::Describe(describe) => describe,
        other => panic!("expected describe, got {other:?}"),
    };
    assert_eq!(describe.current.as_ref(), Some(&pin2));
    assert_eq!(describe.revisions.len(), 2);
    assert!(describe.revisions.contains(&pin1));
    assert!(describe.revisions.contains(&pin2));
}
