// SPDX-License-Identifier: AGPL-3.0-or-later
//! Exercise scoped installs through the real CLI and extractor. The only
//! substitute is an HTTP embedding endpoint; chat points at a closed port.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::{Command, Output};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use arrow_array::{RecordBatch, StringArray};
use arrow_schema::{DataType, Field, Schema};
use parquet::arrow::ArrowWriter;

struct EmbedServer {
    url: String,
    stop: Arc<AtomicBool>,
    task: Option<std::thread::JoinHandle<()>>,
}

impl EmbedServer {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let task = std::thread::spawn(move || {
            while !stopping.load(Ordering::Relaxed) {
                let (mut stream, _) = match listener.accept() {
                    Ok(connection) => connection,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(std::time::Duration::from_millis(5));
                        continue;
                    }
                    Err(e) => panic!("accept: {e}"),
                };
                // On macOS an accepted socket inherits the listener's
                // non-blocking flag, so a read before the request arrives is
                // WouldBlock (os error 35), seen under the gate's load
                // (2026-11-07). Block, with the timeout below.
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
                let header = String::from_utf8_lossy(&request[..header_end]);
                assert!(header.starts_with("POST /v1/embeddings"), "{header}");
                let length: usize = header
                    .lines()
                    .find_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        name.eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse().unwrap())
                    })
                    .unwrap();
                while request.len() < header_end + length {
                    let mut bytes = [0; 4096];
                    let n = stream.read(&mut bytes).unwrap();
                    assert!(n > 0);
                    request.extend_from_slice(&bytes[..n]);
                }
                let input: serde_json::Value =
                    serde_json::from_slice(&request[header_end..header_end + length]).unwrap();
                let count = input["input"].as_array().map_or(1, Vec::len);
                let data: Vec<_> = (0..count)
                    .map(|i| serde_json::json!({"index": i, "embedding": vec![0.5; 1024]}))
                    .collect();
                let body = serde_json::json!({"data": data, "usage": {"prompt_tokens": 1, "total_tokens": 1}}).to_string();
                write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            }
        });
        Self {
            url,
            stop,
            task: Some(task),
        }
    }
}

impl Drop for EmbedServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.task.take().unwrap().join().unwrap();
    }
}

fn run(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ceek-enrich"))
        .args(args)
        .env("SOVEREIGN_DATA_DIR", root)
        .env("SOVEREIGN_DAEMON_URL", "http://127.0.0.1:9")
        .env_remove("SVRNMESH_DATA_DIR")
        .env_remove("SVRNMESH_DAEMON_URL")
        .output()
        .unwrap()
}

fn fixture(root: &Path, id: &str) -> std::path::PathBuf {
    let parquet = root.join("source.parquet");
    let schema = Arc::new(Schema::new(vec![
        Field::new("body", DataType::Utf8, false),
        Field::new("label", DataType::Utf8, false),
    ]));
    let batch = RecordBatch::try_new(
        schema.clone(),
        vec![
            Arc::new(StringArray::from(vec![
                "Omitted paragraph.",
                "Selected first paragraph.",
                "Selected second paragraph.",
            ])),
            Arc::new(StringArray::from(vec!["Drop Me", "Keep Me", "Keep Me"])),
        ],
    )
    .unwrap();
    let mut writer =
        ArrowWriter::try_new(std::fs::File::create(&parquet).unwrap(), schema, None).unwrap();
    writer.write(&batch).unwrap();
    writer.close().unwrap();
    let recipe = root.join(format!("{id}.toml"));
    std::fs::write(
        &recipe,
        format!(
            r#"
[corpus]
id = "{id}"
name = "Scope fixture"
license = "CC0-1.0"
[acquire]
type = "local_file"
path = {source}
[extract]
type = "parquet"
content_column = "body"
label_column = "label"
[chunk]
type = "passthrough"
[index]
vector = false
fts = true
embedding_dimensions = 1024
"#,
            source = serde_json::to_string(&parquet).unwrap()
        ),
    )
    .unwrap();
    recipe
}

#[test]
fn scoped_install_uses_exact_parquet_labels_and_records_the_resume_scope() {
    let root = tempfile::tempdir().unwrap();
    let server = EmbedServer::start();
    let recipe = fixture(root.path(), "scoped");
    let args = [
        "install",
        recipe.to_str().unwrap(),
        "--embed-model",
        "qwen3-embedding-0.6b",
        "--embed-base-url",
        &server.url,
        "--only-label",
        "Keep Me",
    ];
    let out = run(root.path(), &args);
    assert!(
        out.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let corpus = root.path().join("indexes/scoped");
    let docs = corpus_index::index::read_documents_layer(&corpus).unwrap();
    assert_eq!(docs.len(), 2, "select both paragraphs of the label");
    assert!(corpus.join("document-scope.json").is_file());

    // Feed a placed fixture record through the existing atlas store, then
    // run the actual grounding walk and exact chunk resolver from the CLI.
    let chunks = corpus_index::index::read_chunks_layer(&corpus).unwrap();
    let chunk = &chunks[0];
    let atlas = corpus.join("atlas");
    std::fs::create_dir_all(&atlas).unwrap();
    let atom: understanding_vocab::atoms::AtomEnvelope = serde_json::from_value(serde_json::json!({
        "atom_type": "Entity", "data": {
            "id": "entity-0001", "canonical_name": "Keep Me", "entity_type": "concept",
            "description": "A selected concept with detailed supporting evidence in the installed paragraph.",
            "salience": 0.9, "enrichment_depth": "extracted",
            "first_appearance": {"chunk_id": "s1", "index_chunk": chunk.chunk_id, "passage_preview": chunk.text}
        }
    })).unwrap();
    let atoms = understanding_vocab::atoms::AtomsFile::new(vec![atom.clone()]);
    std::fs::write(
        atlas.join("atoms.json"),
        serde_json::to_vec(&atoms).unwrap(),
    )
    .unwrap();
    corpus_engine::enrichment::atlas::store::write_store_blocking(&atlas, "scoped", &[atom], &[])
        .unwrap();
    let config_root = root.path().join("enrichment/scoped");
    std::fs::create_dir_all(&config_root).unwrap();
    std::fs::write(config_root.join("config.json"), serde_json::json!({
        "schema_version": sovereign_enrichment_catalog::config::CONFIG_SCHEMA_VERSION,
        "corpus_id": "scoped", "pipeline_id": "literary_atlas", "source_path": "corpus:scoped",
        "chapter_regex": "", "chat_model": "unused", "embed_model": "qwen3-embedding-0.6b",
        "base_url": "http://127.0.0.1:9", "embed_base_url": server.url, "created_at": "2026-11-03"
    }).to_string()).unwrap();
    let grounded = run(
        root.path(),
        &[
            "ontology", "ground", "scoped", "Keep Me", "--kind", "lookup", "--json",
        ],
    );
    assert!(
        grounded.status.success(),
        "{}",
        String::from_utf8_lossy(&grounded.stderr)
    );
    let ground: serde_json::Value = serde_json::from_slice(&grounded.stdout).unwrap();
    assert_eq!(ground["kind"], "lookup");
    assert_eq!(ground["kind_source"], "caller-supplied");
    assert_eq!(ground["ledger"]["seeds"], 1);
    assert_eq!(
        ground["map"][0]["evidence"][0]["index_chunk"],
        chunk.chunk_id
    );
    assert_eq!(ground["chunks"][0]["chunk_id"], chunk.chunk_id);
    assert_eq!(
        ground["resolve"]["added"].as_u64().unwrap() as usize,
        ground["chunks"].as_array().unwrap().len()
    );

    // An explicit id and label form a union; a changed scope cannot resume
    // this subset under the same corpus identity.
    let changed = run(
        root.path(),
        &[
            "install",
            recipe.to_str().unwrap(),
            "--embed-model",
            "qwen3-embedding-0.6b",
            "--embed-base-url",
            &server.url,
            "--only",
            "drop-me",
        ],
    );
    assert_eq!(changed.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&changed.stderr).contains("scope differs"));

    let missing_recipe = fixture(root.path(), "missing");
    let missing = run(
        root.path(),
        &[
            "install",
            missing_recipe.to_str().unwrap(),
            "--embed-model",
            "qwen3-embedding-0.6b",
            "--embed-base-url",
            &server.url,
            "--only-label",
            "Missing",
        ],
    );
    assert_eq!(missing.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&missing.stderr).contains("matched no documents"),
        "{}",
        String::from_utf8_lossy(&missing.stderr)
    );
    assert!(
        !root.path().join("indexes/missing").exists(),
        "empty selection is not installed"
    );
}

#[test]
fn ground_rejects_missing_arguments_and_unknown_kinds_without_panicking() {
    let root = tempfile::tempdir().unwrap();
    assert_eq!(
        run(root.path(), &["ontology", "ground"]).status.code(),
        Some(2)
    );
    assert_eq!(
        run(
            root.path(),
            &["ontology", "ground", "c", "q", "--kind", "bad"]
        )
        .status
        .code(),
        Some(2)
    );
}

/// What the release does on a new machine, followed as printed: run as
/// `ceek`, the guide names the models file to write; written there, the
/// guide and `install` both read it. In v0.1.0 the guide named one file and
/// the program read another, so nobody got past the first step.
#[test]
fn the_models_file_the_guide_names_is_the_one_read() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("data");
    let ceek = dir
        .path()
        .join(format!("ceek{}", std::env::consts::EXE_SUFFIX));
    if std::fs::hard_link(env!("CARGO_BIN_EXE_ceek-enrich"), &ceek).is_err() {
        std::fs::copy(env!("CARGO_BIN_EXE_ceek-enrich"), &ceek).unwrap();
    }
    let run = |args: &[&str]| {
        let out = Command::new(&ceek)
            .args(args)
            .env("SOVEREIGN_DATA_DIR", &root)
            .env("XDG_CONFIG_HOME", dir.path().join("config"))
            .env_remove("CEEK_MODELS")
            .env_remove("SVRNMESH_DATA_DIR")
            .output()
            .unwrap();
        (
            String::from_utf8(out.stdout).unwrap(),
            String::from_utf8(out.stderr).unwrap(),
        )
    };

    let (guide, _) = run(&[]);
    let named = guide
        .split_once("There is no models file yet. Write ")
        .and_then(|(_, rest)| rest.split_once(" with the models you use"))
        .unwrap_or_else(|| panic!("the guide names no models file:\n{guide}"))
        .0;
    std::fs::create_dir_all(Path::new(named).parent().unwrap()).unwrap();
    // Port 9 answers nothing: the file is what is tested, not a server.
    std::fs::write(
        named,
        "[embed]\nmodel = \"e\"\nbase_url = \"http://127.0.0.1:9\"\n",
    )
    .unwrap();

    let (guide, _) = run(&["guide"]);
    assert!(
        guide.contains(&format!("The models file is {named}:")),
        "{guide}"
    );
    // The reader is still missing, the embedder no longer is.
    let (_, err) = run(&["install", "wessex-hoard-doc"]);
    assert!(err.contains("no reader model"), "{err}");
    assert!(!err.contains("no embed"), "{err}");

    // Nothing it prints names a program the person does not have.
    let (help, _) = run(&["--help"]);
    let (_, unknown) = run(&["no-such-verb"]);
    for text in [&guide, &err, &help, &unknown] {
        assert!(!text.contains("ceek-enrich"), "{text}");
    }
}
