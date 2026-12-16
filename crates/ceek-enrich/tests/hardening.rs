// SPDX-License-Identifier: AGPL-3.0-or-later
//! The recipe hardening of 2026-11-07 through the real CLI
//! (quality/evidence-studies/RECIPES.md): `validate` refuses what `install`
//! refuses; a pull that stores nothing exits 1; skipped records are reported;
//! `install --param` and `--param-env` reach the wire, and a value read from
//! the environment appears in no output, file or error. The only stand-ins
//! are two local HTTP servers: an embedding endpoint and an API.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// One canned reply: status, extra headers, body.
type Reply = (u16, Vec<(String, String)>, String);

/// A local HTTP server. `/v1/embeddings` answers as an embedder; any other
/// request is recorded (its head) and answered by `api`.
struct Server {
    url: String,
    seen: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
    task: Option<std::thread::JoinHandle<()>>,
}

impl Server {
    fn start(api: impl Fn(&str, usize) -> Reply + Send + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let stop = Arc::new(AtomicBool::new(false));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (stopping, log) = (stop.clone(), seen.clone());
        let task = std::thread::spawn(move || {
            while !stopping.load(Ordering::Relaxed) {
                let (mut stream, _) = match listener.accept() {
                    Ok(c) => c,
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
                let head_end = loop {
                    let mut bytes = [0; 4096];
                    let n = stream.read(&mut bytes).unwrap_or(0);
                    if n == 0 {
                        break None;
                    }
                    request.extend_from_slice(&bytes[..n]);
                    if let Some(end) = request.windows(4).position(|s| s == b"\r\n\r\n") {
                        break Some(end + 4);
                    }
                };
                let Some(head_end) = head_end else { continue };
                let head = String::from_utf8_lossy(&request[..head_end]).to_string();
                let length: usize = head
                    .lines()
                    .find_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        name.eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse().unwrap())
                    })
                    .unwrap_or(0);
                while request.len() < head_end + length {
                    let mut bytes = [0; 4096];
                    let n = stream.read(&mut bytes).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    request.extend_from_slice(&bytes[..n]);
                }
                let (status, headers, body) = if head.starts_with("POST /v1/embeddings") {
                    let input: serde_json::Value =
                        serde_json::from_slice(&request[head_end..]).unwrap_or_default();
                    let count = input["input"].as_array().map_or(1, Vec::len);
                    let data: Vec<_> = (0..count)
                        .map(|i| serde_json::json!({"index": i, "embedding": vec![0.5; 1024]}))
                        .collect();
                    (
                        200,
                        Vec::new(),
                        serde_json::json!({"data": data, "usage": {"prompt_tokens": 1, "total_tokens": 1}})
                            .to_string(),
                    )
                } else {
                    let n = {
                        let mut log = log.lock().unwrap();
                        log.push(head.clone());
                        log.len()
                    };
                    api(&head, n)
                };
                let mut extra = String::new();
                for (k, v) in headers {
                    extra.push_str(&format!("{k}: {v}\r\n"));
                }
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{extra}Connection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        Self {
            url,
            seen,
            stop,
            task: Some(task),
        }
    }

    fn seen(&self) -> Vec<String> {
        self.seen.lock().unwrap().clone()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.task.take() {
            let _ = t.join();
        }
    }
}

fn run(root: &Path, args: &[&str], env: &[(&str, &str)]) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_ceek-enrich"));
    cmd.args(args)
        .env("SOVEREIGN_DATA_DIR", root)
        .env("SOVEREIGN_DAEMON_URL", "http://127.0.0.1:9")
        .env_remove("SVRNMESH_DATA_DIR")
        .env_remove("SVRNMESH_DAEMON_URL")
        .env("RUST_LOG", "debug");
    for (k, v) in env {
        cmd.env(k, v);
    }
    cmd.output().unwrap()
}

fn text(out: &Output) -> String {
    format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn write_recipe(root: &Path, name: &str, body: &str) -> PathBuf {
    let path = root.join(format!("{name}.toml"));
    std::fs::write(&path, body).unwrap();
    path
}

fn local(id: &str, source: &Path, extract: &str, extra: &str) -> String {
    format!(
        "[corpus]\nid = \"{id}\"\nname = \"{id}\"\nlicense = \"CC0-1.0\"\n\n[acquire]\n\
         type = \"local_file\"\npath = {}\n\n[extract]\n{extract}\n\n[chunk]\n\
         type = \"paragraph\"\n\n[index]\nvector = false\nembedding_dimensions = 1024\n\n{extra}\n",
        serde_json::to_string(source).unwrap()
    )
}

fn install(
    root: &Path,
    recipe: &Path,
    embed: &str,
    extra: &[&str],
    env: &[(&str, &str)],
) -> Output {
    let mut args = vec![
        "install",
        recipe.to_str().unwrap(),
        "--embed-model",
        "qwen3-embedding-0.6b",
        "--embed-base-url",
        embed,
        "--until",
        "documents",
    ];
    args.extend_from_slice(extra);
    run(root, &args, env)
}

// ─── validate refuses what install refuses ───────────────────────────────

fn nested_parquet(path: &Path) {
    use arrow_array::builder::{ListBuilder, StringBuilder, StructBuilder};
    use arrow_array::{ArrayRef, RecordBatch, StringArray};
    use arrow_schema::{DataType, Field, Fields};
    let fields = Fields::from(vec![Field::new("text", DataType::Utf8, true)]);
    let mut opinions = ListBuilder::new(StructBuilder::from_fields(fields, 1));
    {
        let s = opinions.values();
        s.field_builder::<StringBuilder>(0)
            .unwrap()
            .append_value("The opinion of the Court.");
        s.append(true);
    }
    opinions.append(true);
    let opinions: ArrayRef = Arc::new(opinions.finish());
    let syllabus: ArrayRef = Arc::new(StringArray::from(vec!["Syllabus."]));
    let batch =
        RecordBatch::try_from_iter(vec![("opinions", opinions), ("syllabus", syllabus)]).unwrap();
    let mut w = parquet::arrow::ArrowWriter::try_new(
        std::fs::File::create(path).unwrap(),
        batch.schema(),
        None,
    )
    .unwrap();
    w.write(&batch).unwrap();
    w.close().unwrap();
}

#[test]
fn validate_refuses_what_install_refuses() {
    let root = tempfile::tempdir().unwrap();
    let r = root.path();
    let jsonl = r.join("a.jsonl");
    std::fs::write(&jsonl, "{\"id\": \"a\", \"text\": \"x\"}\n").unwrap();
    let nested = r.join("cases.parquet");
    nested_parquet(&nested);
    let csv = r.join("scdb.csv");
    std::fs::write(&csv, "caseId,caseName\n1,A v. B\n").unwrap();
    let tokens = r.join("finer.jsonl");
    std::fs::write(
        &tokens,
        "{\"id\": 0, \"tokens\": [\"Revenue\", \"rose\"]}\n",
    )
    .unwrap();
    let zip_path = r.join("two.zip");
    {
        let mut z = zip::ZipWriter::new(std::fs::File::create(&zip_path).unwrap());
        for n in ["utterances.jsonl", "info.jsonl"] {
            z.start_file(n, zip::write::SimpleFileOptions::default())
                .unwrap();
            z.write_all(b"{\"id\": \"a\", \"text\": \"x\"}\n").unwrap();
        }
        z.finish().unwrap();
    }
    // `type = "code"` was refused here until 2026-11-07; the code route is
    // lifted and ceek-enrich builds it (corpus-engine's tests/main/code_route.rs).
    let cases: Vec<(&str, String, &str)> = vec![
        (
            "tabular",
            local(
                "tabular",
                &jsonl,
                "type = \"tabular_atoms\"\nid_column = \"id\"",
                "",
            ),
            "tabular_atoms",
        ),
        // This host registers `pdf` since the third batch (src/pdf.rs), so
        // an unregistered kind stands for the refusal.
        (
            "epub",
            local(
                "epub",
                r,
                "type = \"custom\"\nkind = \"epub\"\nextension = \"epub\"",
                "",
            ),
            "No custom extractor registered for kind 'epub'",
        ),
        (
            "nested",
            local(
                "nested",
                &nested,
                "type = \"parquet\"\ncontent_column = \"opinions\"",
                "",
            ),
            "not a string column",
        ),
        (
            "csv-column",
            local(
                "csv-column",
                &csv,
                "type = \"csv\"\ncontent_column = \"opinion\"",
                "",
            ),
            "Column 'opinion' not found",
        ),
        (
            "list-file",
            local(
                "list-file",
                &jsonl,
                "type = \"jsonl\"",
                "[[filter]]\ntype = \"field\"\nfield = \"cite\"\nlist_file = \"/nonexistent/cases.txt\"\n",
            ),
            "does not open",
        ),
        (
            "two-member-zip",
            local("two-member-zip", &zip_path, "type = \"jsonl\"", ""),
            "holds 2 files",
        ),
        // The recipe-format Additions of 2026-11-07, second batch.
        (
            "unknown-member",
            local("unknown-member", &zip_path, "type = \"jsonl\"", "")
                .replace("\n\n[extract]", "\nmember = \"valid.jsonl\"\n\n[extract]"),
            "member = \"valid.jsonl\" is not in",
        ),
        (
            "template-and-column",
            local(
                "template-and-column",
                &csv,
                "type = \"csv\"\ncontent_column = \"caseName\"\ncontent_template = \"{caseName}\"",
                "",
            ),
            "not both",
        ),
        (
            "jsonl-list",
            local(
                "jsonl-list",
                &tokens,
                "type = \"jsonl\"\ncontent_field = \"tokens\"",
                "",
            ),
            "`tokens`",
        ),
        // Fourth batch, 2026-11-07: a key no recipe type reads is refused,
        // naming the nearest valid key, where it had loaded and done nothing.
        (
            "unknown-key",
            local(
                "unknown-key",
                &jsonl,
                "type = \"jsonl\"\ncontent_feild = \"text\"",
                "",
            ),
            "`content_feild` in [extract] (the nearest valid key there is `content_field`)",
        ),
    ];
    let mut wrong = Vec::new();
    for (name, body, reason) in cases {
        let path = write_recipe(r, name, &body);
        let out = run(r, &["validate", path.to_str().unwrap()], &[]);
        let all = text(&out);
        if out.status.code() != Some(1) {
            wrong.push(format!("{name}: validate passed\n{all}"));
        } else if !all.contains(reason) {
            wrong.push(format!("{name}: does not name `{reason}`\n{all}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    // The nested recipe's string column validates.
    let ok = write_recipe(
        r,
        "syllabus",
        &local(
            "syllabus",
            &nested,
            "type = \"parquet\"\ncontent_column = \"syllabus\"",
            "",
        ),
    );
    let out = run(r, &["validate", ok.to_str().unwrap()], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    // A named member of the two-file zip validates.
    let member = write_recipe(
        r,
        "member",
        &local("member", &zip_path, "type = \"jsonl\"", "")
            .replace("\n\n[extract]", "\nmember = \"info.jsonl\"\n\n[extract]"),
    );
    let out = run(r, &["validate", member.to_str().unwrap()], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
}

fn token_recipe(base: &str) -> String {
    format!(
        "[corpus]\nid = \"api\"\nname = \"api\"\nlicense = \"CC0-1.0\"\n\n\
         [parameters.api_token]\ntype = \"string\"\nrequired = true\n\n\
         [acquire]\ntype = \"http_api\"\nbase_url = \"{base}\"\n\n\
         [acquire.headers]\nAuthorization = \"Token {{api_token}}\"\n\n\
         [[acquire.requests]]\nurl = \"{{base_url}}/items?key={{api_token}}\"\n\n\
         [extract]\ntype = \"json\"\ndocument_path = \"$.results[*]\"\n\
         content_field = \"text\"\nid_field = \"id\"\n\n[chunk]\ntype = \"paragraph\"\n\n\
         [index]\nvector = false\nembedding_dimensions = 1024\n"
    )
}

#[test]
fn validate_needs_the_parameters_install_needs() {
    let root = tempfile::tempdir().unwrap();
    let path = write_recipe(root.path(), "api", &token_recipe("http://127.0.0.1:9"));
    let p = path.to_str().unwrap();
    let missing = run(root.path(), &["validate", p], &[]);
    assert_eq!(missing.status.code(), Some(1), "{}", text(&missing));
    assert!(text(&missing).contains("api_token"), "{}", text(&missing));
    let given = run(
        root.path(),
        &["validate", p, "--param", "api_token=abc"],
        &[],
    );
    assert_eq!(given.status.code(), Some(0), "{}", text(&given));
    let from_env = run(
        root.path(),
        &["validate", p, "--param-env", "api_token=CEEK_TEST_TOKEN"],
        &[("CEEK_TEST_TOKEN", "never-printed-7731")],
    );
    assert_eq!(from_env.status.code(), Some(0), "{}", text(&from_env));
    assert!(!text(&from_env).contains("never-printed-7731"));
    let unset = run(
        root.path(),
        &[
            "validate",
            p,
            "--param-env",
            "api_token=CEEK_TEST_UNSET_VAR",
        ],
        &[],
    );
    assert_eq!(unset.status.code(), Some(1), "{}", text(&unset));
    assert!(
        text(&unset).contains("CEEK_TEST_UNSET_VAR"),
        "{}",
        text(&unset)
    );
}

// ─── a failed pull fails ─────────────────────────────────────────────────

#[test]
fn install_exits_one_when_no_document_is_stored() {
    let root = tempfile::tempdir().unwrap();
    let embed = Server::start(|_, _| (404, Vec::new(), String::new()));
    // Every record's text is empty: install reads them all and stores none.
    // (FiNER's `tokens`, a list, was this fixture until 2026-11-07's second
    // batch; `validate` and install's refusal now name a list field before
    // the read.)
    let source = root.path().join("empty.jsonl");
    std::fs::write(&source, "{\"id\": 0, \"body\": \"\"}\n").unwrap();
    let recipe = write_recipe(
        root.path(),
        "finer",
        &local(
            "finer",
            &source,
            "type = \"jsonl\"\ncontent_field = \"body\"",
            "",
        ),
    );
    let out = install(root.path(), &recipe, &embed.url, &[], &[]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    assert!(text(&out).contains("stored 0 documents"), "{}", text(&out));
}

/// Install refuses an unknown key as validate does, before it reads anything
/// (fourth batch, 2026-11-07).
#[test]
fn install_refuses_an_unknown_recipe_key() {
    let root = tempfile::tempdir().unwrap();
    let embed = Server::start(|_, _| (404, Vec::new(), String::new()));
    let source = root.path().join("a.jsonl");
    std::fs::write(&source, "{\"id\": \"a\", \"text\": \"x\"}\n").unwrap();
    let recipe = write_recipe(
        root.path(),
        "typo",
        &local("typo", &source, "type = \"jsonl\"", "").replace(
            "license = \"CC0-1.0\"\n",
            "license = \"CC0-1.0\"\ncustdy = \"public-web\"\n",
        ),
    );
    let out = install(root.path(), &recipe, &embed.url, &[], &[]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    assert!(
        text(&out).contains("`custdy` in [corpus] (the nearest valid key there is `custody`)"),
        "{}",
        text(&out)
    );
}

#[test]
fn install_reports_the_records_it_skipped_and_the_filter_drops() {
    let root = tempfile::tempdir().unwrap();
    let embed = Server::start(|_, _| (404, Vec::new(), String::new()));
    let source = root.path().join("mixed.jsonl");
    std::fs::write(
        &source,
        "{\"id\": \"a\", \"court\": \"scotus\", \"text\": \"Kept.\"}\n\
         {\"id\": \"b\", \"court\": \"ca9\", \"text\": \"Dropped by the filter.\"}\n\
         {\"id\": \"c\", \"text\": \"\"}\nnot json\n",
    )
    .unwrap();
    let recipe = write_recipe(
        root.path(),
        "mixed",
        &local(
            "mixed",
            &source,
            "type = \"jsonl\"",
            "[[filter]]\ntype = \"field\"\nfield = \"court\"\nequals = \"scotus\"\n",
        ),
    );
    let out = install(root.path(), &recipe, &embed.url, &[], &[]);
    let all = text(&out);
    assert_eq!(out.status.code(), Some(0), "{all}");
    assert!(all.contains("1 documents"), "{all}");
    assert!(all.contains("2 skipped"), "{all}");
    assert!(all.contains("the extractor skipped 2 record(s)"), "{all}");
    assert!(all.contains("dropped 1 of 2"), "{all}");
}

// ─── install parameters ──────────────────────────────────────────────────

const SECRET: &str = "s3cr3t-token-5524-courtlistener";

fn files_holding(root: &Path, needle: &str) -> Vec<PathBuf> {
    let mut hits = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else if std::fs::read(&p)
                .map(|b| b.windows(needle.len()).any(|w| w == needle.as_bytes()))
                .unwrap_or(false)
            {
                hits.push(p);
            }
        }
    }
    hits
}

#[test]
fn a_parameter_from_the_environment_reaches_the_wire_and_nowhere_else() {
    let root = tempfile::tempdir().unwrap();
    let api = Server::start(|_, _| {
        (
            200,
            Vec::new(),
            serde_json::json!({"results": [{"id": 1, "text": "An opinion."}]}).to_string(),
        )
    });
    let recipe = write_recipe(root.path(), "api", &token_recipe(&api.url));
    let out = install(
        root.path(),
        &recipe,
        &api.url,
        &["--param-env", "api_token=CEEK_TEST_SECRET"],
        &[("CEEK_TEST_SECRET", SECRET)],
    );
    let all = text(&out);
    assert_eq!(out.status.code(), Some(0), "{all}");
    let seen = api.seen();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert!(
        seen[0].contains(&format!("Token {SECRET}")) && seen[0].contains(&format!("key={SECRET}")),
        "the value reached the request: {}",
        seen[0]
    );
    assert!(!all.contains(SECRET), "the value is in the output:\n{all}");
    let hits = files_holding(root.path(), SECRET);
    assert!(hits.is_empty(), "the value is on disk: {hits:?}");
}

#[test]
fn a_failed_request_does_not_print_a_parameter_from_the_environment() {
    let root = tempfile::tempdir().unwrap();
    let api = Server::start(|head, _| (404, Vec::new(), format!("{{\"detail\": \"{head}\"}}")));
    let recipe = write_recipe(root.path(), "api", &token_recipe(&api.url));
    let out = install(
        root.path(),
        &recipe,
        &api.url,
        &["--param-env", "api_token=CEEK_TEST_SECRET"],
        &[("CEEK_TEST_SECRET", SECRET)],
    );
    let all = text(&out);
    assert_eq!(out.status.code(), Some(1), "{all}");
    assert!(all.contains("HTTP 404"), "{all}");
    assert!(!all.contains(SECRET), "the error printed the value:\n{all}");
    assert!(files_holding(root.path(), SECRET).is_empty());
}

#[test]
fn a_plain_parameter_resolves_and_an_unknown_one_is_refused() {
    let root = tempfile::tempdir().unwrap();
    let api = Server::start(|_, _| {
        (
            200,
            Vec::new(),
            serde_json::json!({"results": [{"id": 1, "text": "An opinion."}]}).to_string(),
        )
    });
    let recipe = write_recipe(root.path(), "api", &token_recipe(&api.url));
    let given = install(
        root.path(),
        &recipe,
        &api.url,
        &["--param", "api_token=plain"],
        &[],
    );
    assert_eq!(given.status.code(), Some(0), "{}", text(&given));
    assert!(api.seen()[0].contains("Token plain"));
    let unknown = install(
        root.path(),
        &recipe,
        &api.url,
        &["--param", "api_token=plain", "--param", "nope=1"],
        &[],
    );
    assert_eq!(unknown.status.code(), Some(1), "{}", text(&unknown));
    assert!(text(&unknown).contains("unknown parameter `nope`"));
    let _ = BTreeMap::<String, String>::new();
}

/// A one-file zip of a CSV validates and installs: the opening checks read
/// the member, not the zip's bytes (found by the scdb rerun, 2026-11-07).
#[test]
fn a_csv_inside_a_one_file_zip_validates_and_installs() {
    let root = tempfile::tempdir().unwrap();
    let embed = Server::start(|_, _| (404, Vec::new(), String::new()));
    let zip_path = root.path().join("scdb.csv.zip");
    {
        let mut z = zip::ZipWriter::new(std::fs::File::create(&zip_path).unwrap());
        z.start_file("scdb.csv", zip::write::SimpleFileOptions::default())
            .unwrap();
        z.write_all(b"caseId,caseName,majVotes\n1946-001,A v. B,8\n")
            .unwrap();
        z.finish().unwrap();
    }
    let recipe = write_recipe(
        root.path(),
        "scdb",
        &local(
            "scdb",
            &zip_path,
            "type = \"csv\"\ncontent_column = \"caseName\"",
            "",
        ),
    );
    let v = run(root.path(), &["validate", recipe.to_str().unwrap()], &[]);
    assert_eq!(v.status.code(), Some(0), "{}", text(&v));
    let out = install(root.path(), &recipe, &embed.url, &[], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    assert!(text(&out).contains("1 documents"), "{}", text(&out));
}

// ─── recipe-format batch 3 (2026-11-07): PDFs and typed records ─────────

/// A folder of PDFs installs through the `pdf` extractor this host
/// registers: one document per file, its pages located.
#[test]
fn a_pdf_folder_validates_and_installs_with_its_pages_located() {
    let root = tempfile::tempdir().unwrap();
    let embed = Server::start(|_, _| (404, Vec::new(), String::new()));
    let pdfs = root.path().join("pdfs");
    std::fs::create_dir_all(&pdfs).unwrap();
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/one-page.pdf"),
        pdfs.join("One_Page.pdf"),
    )
    .unwrap();
    let recipe = write_recipe(
        root.path(),
        "pdfs",
        &local(
            "pdfs",
            &pdfs,
            "type = \"custom\"\nkind = \"pdf\"\nextension = \"pdf\"",
            "",
        ),
    );
    let v = run(root.path(), &["validate", recipe.to_str().unwrap()], &[]);
    assert_eq!(v.status.code(), Some(0), "{}", text(&v));
    let out = install(root.path(), &recipe, &embed.url, &[], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    let partition = std::fs::read_dir(root.path().join("indexes"))
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .find(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("pdfs-partition-")
        })
        .expect("a documents partition");
    let mut rows = Vec::new();
    corpus_index::index::for_each_document_row(&partition, |r| {
        rows.push(r);
        Ok(())
    })
    .unwrap();
    assert_eq!(rows.len(), 1, "one document per file");
    let row = &rows[0];
    assert_eq!(row.doc_id, "one-page");
    assert!(!row.text.trim().is_empty(), "the page's text is read");
    let meta: serde_json::Value = serde_json::from_str(row.metadata.as_deref().unwrap()).unwrap();
    assert_eq!(meta["pages"], 1, "{meta}");
    let located: serde_json::Value =
        serde_json::from_str(row.locators.as_deref().unwrap()).unwrap();
    assert_eq!(
        located[0]["locator"],
        serde_json::json!({"kind": "page", "page": 1})
    );
}

/// `records` filters, groups and sums a corpus's typed records.
#[test]
fn records_filter_group_and_sum_an_installed_corpus() {
    let root = tempfile::tempdir().unwrap();
    let embed = Server::start(|_, _| (404, Vec::new(), String::new()));
    let csv = root.path().join("facts.csv");
    std::fs::write(
        &csv,
        "entity,tag,val,end\nCIK0000002488_AMD,DerivativeNotionalAmount,142000000,2012-12-29\n\
         CIK0000002488_AMD,DerivativeNotionalAmount,137000000,2013-06-29\n\
         CIK0000002488_AMD,DerivativeNotionalAmount,142000000,2012-12-29\n\
         CIK0000001961_GEMAXEL,DerivativeNotionalAmount,5,2012-12-29\n",
    )
    .unwrap();
    let records = "[records]\n\
        [[records.column]]\nname = \"cik\"\nfrom = \"entity\"\ntype = \"int\"\npattern = \"^CIK(\\\\d+)_\"\n\
        [[records.column]]\nname = \"tag\"\nfrom = \"tag\"\ntype = \"string\"\n\
        [[records.column]]\nname = \"value\"\nfrom = \"val\"\ntype = \"float\"\n\
        [[records.column]]\nname = \"end\"\nfrom = \"end\"\ntype = \"date\"\n";
    let recipe = write_recipe(
        root.path(),
        "facts",
        &local(
            "facts",
            &csv,
            "type = \"csv\"\ncontent_template = \"{entity} reported {tag} = {val} for {end}\"",
            records,
        ),
    );
    let out = install(root.path(), &recipe, &embed.url, &[], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    assert!(
        text(&out).contains("records: 4 typed rows"),
        "{}",
        text(&out)
    );
    let q = run(
        root.path(),
        &[
            "records",
            "facts",
            "--where",
            "cik=2488",
            "--where",
            "tag=DerivativeNotionalAmount",
            "--group-by",
            "end",
            "--sum",
            "value",
        ],
        &[],
    );
    assert_eq!(q.status.code(), Some(0), "{}", text(&q));
    assert_eq!(
        String::from_utf8_lossy(&q.stdout),
        "end\trows\tsum\n2012-12-29\t2\t284000000\n2013-06-29\t1\t137000000\n(2 rows)\n"
    );
    let bad = run(
        root.path(),
        &["records", "facts", "--group-by", "period"],
        &[],
    );
    assert_eq!(bad.status.code(), Some(1), "{}", text(&bad));
    assert!(text(&bad).contains("no column `period`"), "{}", text(&bad));
}

/// `records --table` asks a table read straight from its own file (fourth
/// batch, 2026-11-07): SCDB's votes, a row a justice's vote, beside the
/// cases' own records.
#[test]
fn records_ask_a_table_of_its_own() {
    let root = tempfile::tempdir().unwrap();
    let embed = Server::start(|_, _| (404, Vec::new(), String::new()));
    let cases = root.path().join("cases.csv");
    std::fs::write(&cases, "caseId,caseName,majVotes\n1,A v. B,5\n2,C v. D,9\n").unwrap();
    let votes = root.path().join("votes.csv");
    let mut v = String::from("caseId,justice,majority\n");
    for j in 0..9 {
        v.push_str(&format!("1,J{j},{}\n", if j < 5 { 2 } else { 1 }));
        v.push_str(&format!("2,J{j},2\n"));
    }
    std::fs::write(&votes, v).unwrap();
    let records = format!(
        "[records]\n\
         [[records.column]]\nname = \"majVotes\"\nfrom = \"majVotes\"\ntype = \"int\"\n\
         [[records.table]]\nname = \"votes\"\npath = {}\n\
         [[records.table.column]]\nname = \"caseId\"\nfrom = \"caseId\"\ntype = \"string\"\n\
         [[records.table.column]]\nname = \"majority\"\nfrom = \"majority\"\ntype = \"int\"\n",
        serde_json::to_string(&votes).unwrap()
    );
    let recipe = write_recipe(
        root.path(),
        "scdb",
        &local(
            "scdb",
            &cases,
            "type = \"csv\"\ncontent_column = \"caseName\"",
            &records,
        ),
    );
    let out = install(root.path(), &recipe, &embed.url, &[], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    assert!(
        text(&out).contains("records table `votes`: 18 typed rows"),
        "{}",
        text(&out)
    );
    let q = run(
        root.path(),
        &[
            "records",
            "scdb",
            "--table",
            "votes",
            "--where",
            "caseId=1",
            "--group-by",
            "majority",
        ],
        &[],
    );
    assert_eq!(q.status.code(), Some(0), "{}", text(&q));
    assert_eq!(
        String::from_utf8_lossy(&q.stdout),
        "majority\trows\n1\t4\n2\t5\n(2 rows)\n"
    );
    let bad = run(root.path(), &["records", "scdb", "--table", "ballots"], &[]);
    assert_eq!(bad.status.code(), Some(1), "{}", text(&bad));
    assert!(text(&bad).contains("records, votes"), "{}", text(&bad));
}
