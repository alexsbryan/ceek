//! Loopback-only HTTP adapter over the typed host boundary. Most checks run
//! in-process against a real host and synthetic fixtures; one private test
//! binds an ephemeral loopback port to exercise the wire itself.
#[path = "../src/http.rs"]
mod http;

use ceek::api::{Capability, ExactSelector, Host, Operation, PROTOCOL_VERSION, Reply, Request};
use corpus_protocol::{Citation, Query};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{Read, Write},
    net::{Shutdown, SocketAddr, TcpStream},
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(name)
}

fn writer_host(cwd: &Path) -> Host {
    Host::new(Capability::Writer)
        .allowing(cwd)
        .allowing(fixture("falkirk"))
}

fn build_falkirk(host: &Host, cwd: &Path) -> PathBuf {
    let root = cwd.join("a");
    let reply = host
        .dispatch(
            PROTOCOL_VERSION,
            Request::Build {
                root: root.clone(),
                recipe: fixture("falkirk").join("recipe.json"),
                source: fixture("falkirk").join("source"),
                metadata: None,
                refresh: false,
                reader_model: None,
                local_reader_port: None,
            },
        )
        .unwrap();
    assert!(matches!(reply, Reply::CorpusRef(_)));
    root
}

fn cli_json(cwd: &Path, args: &[&str]) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_ceek"))
        .current_dir(cwd)
        .env_clear()
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

fn base_headers() -> BTreeMap<String, String> {
    BTreeMap::from([("host".to_string(), "127.0.0.1".to_string())])
}

fn get(path: &str) -> http::HttpRequest {
    http::HttpRequest {
        method: "GET".into(),
        path: path.into(),
        query: String::new(),
        headers: base_headers(),
        body: Vec::new(),
    }
}

fn get_query(path: &str, query: &str) -> http::HttpRequest {
    let mut request = get(path);
    request.query = query.into();
    request
}

fn post(path: &str, body: &Value) -> http::HttpRequest {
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

fn with_header(mut request: http::HttpRequest, name: &str, value: &str) -> http::HttpRequest {
    request.headers.insert(name.into(), value.into());
    request
}

fn in_process(
    host: &Host,
    request: &http::HttpRequest,
    options: &http::ServerOptions,
) -> (u16, Value) {
    let cancel = http::Cancellation::new();
    let response = http::handle(host, request, options, &cancel);
    (
        response.status,
        serde_json::from_slice(&response.body).unwrap(),
    )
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

fn raw_exchange(addr: SocketAddr, request: &[u8]) -> (u16, BTreeMap<String, String>, Vec<u8>) {
    let mut stream = TcpStream::connect(addr).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    stream.write_all(request).unwrap();
    stream.shutdown(Shutdown::Write).ok();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).unwrap();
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
    (status, headers, response[split + 4..].to_vec())
}

fn error_kind(body: &Value) -> &str {
    body["error"]["kind"].as_str().unwrap()
}

#[test]
fn loopback_only_serves_capabilities_and_stops_on_cancel() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path();
    let host = writer_host(cwd);

    // Binding anything but loopback is refused before a socket exists.
    let non_loopback: SocketAddr = "0.0.0.0:0".parse().unwrap();
    let err =
        http::LoopbackServer::bind(non_loopback, host.clone(), http::ServerOptions::default())
            .unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput, "{err}");

    let server = http::LoopbackServer::bind(
        "127.0.0.1:0".parse().unwrap(),
        host.clone(),
        http::ServerOptions::default(),
    )
    .unwrap();
    let addr = server.local_addr().unwrap();
    assert!(addr.ip().is_loopback());
    let cancel = http::Cancellation::new();
    let thread = server.spawn(&cancel);

    let raw = format!(
        "GET /v1/capabilities HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\n\r\n",
        addr.port()
    );
    let (status, headers, body) = raw_exchange(addr, raw.as_bytes());
    assert_eq!(status, 200, "{}", String::from_utf8_lossy(&body));
    assert_eq!(
        headers.get("content-type").map(String::as_str),
        Some("application/json")
    );
    let caps: Value = serde_json::from_slice(&body).unwrap();
    let direct = serde_json::to_value(
        host.dispatch(PROTOCOL_VERSION, Request::Capabilities)
            .unwrap(),
    )
    .unwrap();
    assert_eq!(caps, direct);
    assert_eq!(caps, cli_json(cwd, &["capabilities"]));
    assert_eq!(caps["version"], PROTOCOL_VERSION);
    assert_eq!(caps["read_only"], false);

    cancel.cancel();
    thread.join().unwrap().unwrap();

    // The CLI serve entry point refuses a non-loopback bind rather than listening.
    let out = Command::new(env!("CARGO_BIN_EXE_ceek"))
        .current_dir(cwd)
        .env_clear()
        .args(["serve", "--bind", "0.0.0.0:0"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("loopback"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn read_only_install_is_refused_before_io() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path();
    let writer = writer_host(cwd);
    let root = build_falkirk(&writer, cwd);
    let package = cwd.join("package");
    let Reply::CorpusRef(at) = writer
        .dispatch(
            PROTOCOL_VERSION,
            Request::Pack {
                root: root.clone(),
                directory: package.clone(),
            },
        )
        .unwrap()
    else {
        panic!("expected corpus reference");
    };
    let reference = cwd.join("reference.json");
    std::fs::write(&reference, serde_json::to_vec(&at).unwrap()).unwrap();

    let reader = Host::new(Capability::ReadOnly)
        .allowing(cwd)
        .allowing(fixture("falkirk"));
    let options = http::ServerOptions::default();

    let caps = in_process(&reader, &get("/v1/capabilities"), &options);
    assert_eq!(caps.0, 200);
    assert_eq!(caps.1["read_only"], true);
    assert_eq!(caps.1["capability"], "read-only");
    let operations: Vec<&str> = caps.1["operations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_str().unwrap())
        .collect();
    assert!(!operations.contains(&"install"));
    assert!(operations.contains(&"progress"));

    let clean = cwd.join("clean");
    let (status, body) = in_process(
        &reader,
        &post(
            "/v1/corpus/install",
            &json!({
                "root": clean,
                "directory": package,
                "reference": reference,
            }),
        ),
        &options,
    );
    assert_eq!(status, 403, "{body}");
    assert_eq!(error_kind(&body), "capability_denied");
    assert_eq!(body["error"]["capability"], "read-only");
    assert_eq!(body["error"]["operation"], "install");
    assert!(
        !clean.exists(),
        "a refused install must not create the root"
    );

    // The same operation through a writer host succeeds and creates the root.
    let (status, body) = in_process(
        &writer,
        &post(
            "/v1/corpus/install",
            &json!({
                "root": clean,
                "directory": package,
                "reference": reference,
            }),
        ),
        &options,
    );
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["corpus"], "falkirk");
    assert!(clean.join("CURRENT").is_file());
}

#[test]
fn bad_path_wrong_origin_and_asset_allowlist() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path();
    let host = writer_host(cwd);
    let options = http::ServerOptions {
        assets: http::Assets::new().allowing("/map", "text/html; charset=utf-8", "<h1>map</h1>"),
        ..http::ServerOptions::default()
    };

    // A non-loopback Origin or Host is refused even for a valid route.
    let (status, body) = in_process(
        &host,
        &with_header(get("/v1/capabilities"), "origin", "https://evil.test"),
        &options,
    );
    assert_eq!(status, 403, "{body}");
    assert_eq!(error_kind(&body), "origin_denied");

    let (status, body) = in_process(
        &host,
        &with_header(get("/v1/capabilities"), "host", "evil.test"),
        &options,
    );
    assert_eq!(status, 403, "{body}");
    assert_eq!(error_kind(&body), "host_denied");

    let (status, _) = in_process(
        &host,
        &with_header(get("/v1/capabilities"), "origin", "http://127.0.0.1:4321"),
        &options,
    );
    assert_eq!(status, 200);

    // Unknown paths and traversal attempts never fall back to files.
    let (status, body) = in_process(&host, &get("/etc/passwd"), &options);
    assert_eq!(status, 404, "{body}");
    assert_eq!(error_kind(&body), "not_found");

    let (status, body) = in_process(&host, &get("/v1/../Cargo.toml"), &options);
    assert_eq!(status, 400, "{body}");
    assert_eq!(error_kind(&body), "bad_path");

    let (status, body) = in_process(&host, &get("/Cargo.toml"), &options);
    assert_eq!(status, 404, "{body}");
    assert_eq!(error_kind(&body), "not_found");

    // Only the explicitly allowlisted asset is served, with its content type.
    let cancel = http::Cancellation::new();
    let response = http::handle(&host, &get("/map"), &options, &cancel);
    assert_eq!(response.status, 200);
    assert_eq!(response.content_type, "text/html; charset=utf-8");
    assert_eq!(response.body, b"<h1>map</h1>");
    let response = http::handle(&host, &get("/map/secret"), &options, &cancel);
    assert_eq!(response.status, 404);

    // Wrong method and wrong protocol version preserve typed host errors.
    let (status, body) = in_process(&host, &post("/v1/capabilities", &json!({})), &options);
    assert_eq!(status, 405, "{body}");
    assert_eq!(error_kind(&body), "method_not_allowed");

    let (status, body) = in_process(
        &host,
        &with_header(
            get("/v1/capabilities"),
            "x-ceek-version",
            &(PROTOCOL_VERSION + 1).to_string(),
        ),
        &options,
    );
    assert_eq!(status, 400, "{body}");
    assert_eq!(error_kind(&body), "unsupported_version");
}

#[test]
fn malformed_and_oversized_input_are_refused() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path();
    let host = writer_host(cwd);
    let options = http::ServerOptions::default();

    // Malformed JSON, unknown fields, missing media type and bad query strings.
    let mut malformed = post("/v1/recipe/test", &json!({}));
    malformed.body = b"{".to_vec();
    let (status, body) = in_process(&host, &malformed, &options);
    assert_eq!(status, 400, "{body}");
    assert_eq!(error_kind(&body), "malformed_json");

    let (status, body) = in_process(
        &host,
        &post(
            "/v1/recipe/test",
            &json!({
                "recipe": fixture("falkirk").join("recipe.json"),
                "source": fixture("falkirk").join("source"),
                "extra": true,
            }),
        ),
        &options,
    );
    assert_eq!(status, 400, "{body}");
    assert_eq!(error_kind(&body), "malformed_json");

    let mut no_type = post(
        "/v1/recipe/test",
        &json!({
            "recipe": fixture("falkirk").join("recipe.json"),
            "source": fixture("falkirk").join("source"),
        }),
    );
    no_type.headers.remove("content-type");
    let (status, body) = in_process(&host, &no_type, &options);
    assert_eq!(status, 415, "{body}");
    assert_eq!(error_kind(&body), "unsupported_media_type");

    let (status, body) = in_process(&host, &get("/v1/corpus/progress"), &options);
    assert_eq!(status, 400, "{body}");
    assert_eq!(error_kind(&body), "missing_query");

    let (status, body) = in_process(
        &host,
        &get_query("/v1/corpus/progress", "root=a&root=b"),
        &options,
    );
    assert_eq!(status, 400, "{body}");
    assert_eq!(error_kind(&body), "bad_query");

    // Wire-level malformed input, oversized headers and an oversized declared body.
    let small = http::ServerOptions {
        limits: http::Limits {
            max_body: 32,
            max_header: 256,
            read_timeout: Duration::from_secs(5),
        },
        ..http::ServerOptions::default()
    };
    let server =
        http::LoopbackServer::bind("127.0.0.1:0".parse().unwrap(), host.clone(), small).unwrap();
    let addr = server.local_addr().unwrap();
    let cancel = http::Cancellation::new();
    let thread = server.spawn(&cancel);

    let (status, _, body) = raw_exchange(addr, b"GARBAGE\r\n\r\n");
    assert_eq!(status, 400, "{}", String::from_utf8_lossy(&body));
    let body: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(error_kind(&body), "bad_request");

    let oversized_headers = format!(
        "GET /v1/capabilities HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nX-Fill: {}\r\n\r\n",
        addr.port(),
        "a".repeat(512)
    );
    let (status, _, body) = raw_exchange(addr, oversized_headers.as_bytes());
    assert_eq!(status, 431, "{}", String::from_utf8_lossy(&body));
    let body: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(error_kind(&body), "headers_too_large");

    let oversized_body = format!(
        "POST /v1/recipe/test HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Type: application/json\r\nContent-Length: 100\r\n\r\n",
        addr.port()
    );
    let (status, _, body) = raw_exchange(addr, oversized_body.as_bytes());
    assert_eq!(status, 413, "{}", String::from_utf8_lossy(&body));
    let body: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(error_kind(&body), "body_too_large");

    cancel.cancel();
    thread.join().unwrap().unwrap();
}

#[test]
fn exact_reads_progress_and_cli_equality() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path();
    let host = writer_host(cwd);
    let root = build_falkirk(&host, cwd);

    let Reply::Receipt(receipt) = host
        .dispatch(
            PROTOCOL_VERSION,
            Request::Ask {
                root: root.clone(),
                field: "tram.cost".into(),
                subject: None,
                value: None,
            },
        )
        .unwrap()
    else {
        panic!("expected receipt");
    };
    let pin: Citation = receipt.answer.rows[0].cite.clone();
    let citation_file = cwd.join("citation.json");
    std::fs::write(&citation_file, serde_json::to_vec(&pin).unwrap()).unwrap();

    let server = http::LoopbackServer::bind(
        "127.0.0.1:0".parse().unwrap(),
        host.clone(),
        http::ServerOptions::default(),
    )
    .unwrap();
    let addr = server.local_addr().unwrap();
    let cancel = http::Cancellation::new();
    let thread = server.spawn(&cancel);
    let host_header = format!("127.0.0.1:{}", addr.port());

    // Exact read over HTTP equals the CLI and direct dispatch.
    let read_body = serde_json::to_vec(&json!({
        "root": root,
        "citation": ExactSelector::from_citation(&pin),
    }))
    .unwrap();
    let raw = format!(
        "POST /v1/corpus/read HTTP/1.1\r\nHost: {host_header}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        read_body.len()
    );
    let mut wire = raw.into_bytes();
    wire.extend_from_slice(&read_body);
    let (status, _, body) = raw_exchange(addr, &wire);
    assert_eq!(status, 200, "{}", String::from_utf8_lossy(&body));
    let passage: Value = serde_json::from_slice(&body).unwrap();
    assert!(passage["quote"].as_str().unwrap().contains("£223,400"));
    let direct = serde_json::to_value(
        host.dispatch(
            PROTOCOL_VERSION,
            Request::Read {
                root: root.clone(),
                citation: ceek::api::CitationInput::Exact(ExactSelector::from_citation(&pin)),
            },
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(passage, direct);
    assert_eq!(
        passage,
        cli_json(
            cwd,
            &[
                "--root",
                root.to_str().unwrap(),
                "read",
                citation_file.to_str().unwrap(),
            ]
        )
    );

    // A partial selector refuses before any digest-only fallback.
    let (status, body) = in_process(
        &host,
        &post(
            "/v1/corpus/read",
            &json!({
                "root": root,
                "citation": { "at": pin.at },
            }),
        ),
        &http::ServerOptions::default(),
    );
    assert_eq!(status, 400, "{body}");
    assert_eq!(error_kind(&body), "missing_selector");
    assert_eq!(body["error"]["selector"], "document");

    // Progress over HTTP (with an encoded query path) equals the CLI.
    let progress_raw = format!(
        "GET /v1/corpus/progress?root={} HTTP/1.1\r\nHost: {host_header}\r\nConnection: close\r\n\r\n",
        percent_encode(root.to_str().unwrap())
    );
    let (status, _, body) = raw_exchange(addr, progress_raw.as_bytes());
    assert_eq!(status, 200, "{}", String::from_utf8_lossy(&body));
    let progress: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(progress["state"], "complete");
    assert_eq!(progress["processed"], 5);
    assert_eq!(progress["total"], 5);
    assert_eq!(
        progress,
        cli_json(cwd, &["--root", root.to_str().unwrap(), "progress",])
    );

    // Recipe test over HTTP equals the CLI and writes nothing.
    let recipe = fixture("falkirk").join("recipe.json");
    let source = fixture("falkirk").join("source");
    let recipe_test = serde_json::to_vec(&json!({
        "recipe": recipe,
        "source": source,
    }))
    .unwrap();
    let raw = format!(
        "POST /v1/recipe/test HTTP/1.1\r\nHost: {host_header}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        recipe_test.len()
    );
    let mut wire = raw.into_bytes();
    wire.extend_from_slice(&recipe_test);
    let (status, _, body) = raw_exchange(addr, &wire);
    assert_eq!(status, 200, "{}", String::from_utf8_lossy(&body));
    let tested: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(
        tested,
        cli_json(
            cwd,
            &[
                "recipe-test",
                recipe.to_str().unwrap(),
                source.to_str().unwrap(),
            ]
        )
    );

    cancel.cancel();
    thread.join().unwrap().unwrap();
}

#[test]
fn cancellation_refuses_work_and_read_only_routes_are_explicit() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path();
    let host = writer_host(cwd);
    let options = http::ServerOptions::default();
    let cancel = http::Cancellation::new();
    cancel.cancel();
    let response = http::handle(&host, &get("/v1/capabilities"), &options, &cancel);
    assert_eq!(response.status, 503);
    let body: Value = serde_json::from_slice(&response.body).unwrap();
    assert_eq!(error_kind(&body), "cancelled");

    // Capability manifest names every operation the reader may use, and no writer operation.
    let reader = Host::new(Capability::ReadOnly);
    let caps = in_process(&reader, &get("/v1/capabilities"), &options).1;
    let operations: Vec<Operation> = serde_json::from_value(caps["operations"].clone()).unwrap();
    assert!(operations.contains(&Operation::Progress));
    assert!(operations.contains(&Operation::RecipeTest));
    assert!(!operations.contains(&Operation::Install));
    assert!(!operations.contains(&Operation::Build));
}

#[test]
fn research_and_projection_routes_preserve_results_and_refusals() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path();
    let host = writer_host(cwd);
    let root = build_falkirk(&host, cwd);
    let options = http::ServerOptions::default();

    let expect_direct = |request: Request, body: Value| {
        let direct =
            serde_json::to_value(host.dispatch(PROTOCOL_VERSION, request).unwrap()).unwrap();
        assert_eq!(body, direct);
    };

    // Projection routes match direct dispatch for the same pinned snapshot.
    let (status, body) = in_process(
        &host,
        &post("/v1/corpus/map", &json!({"root": root})),
        &options,
    );
    assert_eq!(status, 200, "{body}");
    expect_direct(
        Request::Map {
            root: root.clone(),
            at: None,
            since: None,
            group_by: None,
            time_by: None,
        },
        body,
    );

    let (status, body) = in_process(
        &host,
        &post("/v1/corpus/explore", &json!({"root": root, "limit": 10})),
        &options,
    );
    assert_eq!(status, 200, "{body}");
    expect_direct(
        Request::Explore {
            root: root.clone(),
            at: None,
            since: None,
            fields: BTreeMap::new(),
            contains: None,
            by: None,
            limit: 10,
        },
        body,
    );

    let (status, body) = in_process(
        &host,
        &post("/v1/corpus/claims", &json!({"root": root})),
        &options,
    );
    assert_eq!(status, 200, "{body}");
    expect_direct(
        Request::Claims {
            root: root.clone(),
            at: None,
            since: None,
        },
        body,
    );

    // Survey preserves per-corpus results for the named query.
    let (status, body) = in_process(
        &host,
        &post(
            "/v1/corpus/survey",
            &json!({
                "roots": [root],
                "pins": [],
                "query": {"field": "tram.cost", "subject": null, "value": null},
            }),
        ),
        &options,
    );
    assert_eq!(status, 200, "{body}");
    expect_direct(
        Request::Survey {
            roots: vec![root.clone()],
            pins: Vec::new(),
            query: Query::field("tram.cost"),
        },
        body,
    );

    // Consult reads an explicit input file and names its coverage.
    let consult = cwd.join("consult.json");
    std::fs::write(
        &consult,
        serde_json::to_vec(&json!({
            "text": "final construction cost £223,400",
            "stretch": null,
            "limit": 10,
        }))
        .unwrap(),
    )
    .unwrap();
    let (status, body) = in_process(
        &host,
        &post(
            "/v1/corpus/consult",
            &json!({"root": root, "input": consult}),
        ),
        &options,
    );
    assert_eq!(status, 200, "{body}");
    expect_direct(
        Request::Consult {
            root: root.clone(),
            at: None,
            input: consult,
        },
        body.clone(),
    );
    assert!(body["coverage"]["examined"].is_array());

    // Writer operations stay denied for a read-only host through the new routes.
    let reader = Host::new(Capability::ReadOnly).allowing(cwd);
    let (status, body) = in_process(
        &reader,
        &post(
            "/v1/corpus/investigate",
            &json!({
                "roots": [root],
                "run": cwd.join("run"),
                "input": cwd.join("start.json"),
            }),
        ),
        &options,
    );
    assert_eq!(status, 403, "{body}");
    assert_eq!(error_kind(&body), "capability_denied");
    assert_eq!(body["error"]["operation"], "investigate");
    assert!(!cwd.join("run").exists());
}
