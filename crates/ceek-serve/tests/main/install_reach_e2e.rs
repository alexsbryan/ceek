// SPDX-License-Identifier: AGPL-3.0-or-later
//! zoracite's row rc1-reach, on the host (cec-rc1-reach): the engine behind
//! the real `POST /oicp/v1/corpus/install`, composed as `ceek-serve` composes
//! it (`ingest_plugins::plug`), over files written here.
//!
//! - **A PDF, an EPUB and a DOCX install with their text.** Red against
//!   today's host, which registered no extractor and failed every such
//!   install (`No custom extractor registered for kind 'pdf'`, 40 failed
//!   installs in zoracite's Tier B log).
//! - **Ten installs of one recipe ingest once** (zoracite's E5). The host
//!   holds an install by its recipe's bytes; zoracite's 282 reingests came
//!   from the client sending two recipes under one corpus id on every run.
//! - **A quotation in a PDF's extracted text aligns exactly, and one changed
//!   word does not**: the PDF is read through the engine's text store, so a
//!   span is the extracted text's own range.

use std::path::Path;
use std::sync::Arc;

use ceek_serve::state::AppState;
use corpus_engine::CorpusEngine;
use corpus_index::index::read_documents_layer;
use corpus_index::ingest_port::daemon::IngestPort;
use corpus_index::ingest_port::ingest_progress::IngestProgress;
use corpus_index::types::EmbedFn;
use kernel_types::NodeId;
use oicp_types::evidence::{AlignResponse, DifferenceKind};

use crate::oicp_install_recipe_e2e::{install, settled};

/// The sentence each fixture file carries.
const SENTENCE: &str = "The gauges were shared, and the disputes were settled in the commissions.";

/// The engine as `ceek-serve` composes it, over `dir`, with a byte-histogram
/// embedder.
fn engine_at(dir: &Path) -> Arc<CorpusEngine> {
    let embed: EmbedFn = Arc::new(|text: &str| {
        let mut v = vec![0f32; 8];
        for b in text.as_bytes() {
            v[(*b as usize) % 8] += 1.0;
        }
        Box::pin(async move { Ok(v) })
    });
    let engine = CorpusEngine::new(dir.join("recipes"), dir.join("indexes"), embed)
        .with_embedding_model("test-mock");
    ceek_serve::ingest_plugins::plug(&engine, 8192, None);
    Arc::new(engine)
}

fn state(engine: Arc<CorpusEngine>) -> AppState {
    AppState::new_with_platform_and_engine(
        NodeId::from_u128(1),
        Some(engine as Arc<dyn IngestPort>),
    )
}

/// A one-page PDF whose text layer is `lines`, in the standard Helvetica.
fn pdf(lines: &[&str]) -> Vec<u8> {
    let mut content = String::from("BT /F1 12 Tf 72 720 Td 16 TL\n");
    for line in lines {
        let escaped = line
            .replace('\\', "\\\\")
            .replace('(', "\\(")
            .replace(')', "\\)");
        content.push_str(&format!("({escaped}) Tj T*\n"));
    }
    content.push_str("ET\n");
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R \
         /Resources << /Font << /F1 5 0 R >> >> >>"
            .to_string(),
        format!(
            "<< /Length {} >>\nstream\n{content}endstream",
            content.len()
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
            .to_string(),
    ];
    let mut out = String::from("%PDF-1.4\n");
    let mut offsets = Vec::new();
    for (i, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.push_str(&format!("{} 0 obj\n{body}\nendobj\n", i + 1));
    }
    let xref = out.len();
    out.push_str(&format!(
        "xref\n0 {}\n0000000000 65535 f \n",
        objects.len() + 1
    ));
    for at in offsets {
        out.push_str(&format!("{at:010} 00000 n \n"));
    }
    out.push_str(&format!(
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
        objects.len() + 1
    ));
    out.into_bytes()
}

/// A two-chapter EPUB, the second chapter carrying `sentence`.
fn epub(path: &Path, sentence: &str) {
    use rbook::epub::EpubChapter;
    let book = rbook::Epub::builder()
        .title("Fixture")
        .language("en")
        .chapter([
            EpubChapter::new("One").xhtml_body("<h1>One</h1><p>An opening chapter.</p>"),
            EpubChapter::new("Two").xhtml_body(format!("<h1>Two</h1><p>{sentence}</p>")),
        ])
        .build();
    book.write()
        .write(std::fs::File::create(path).unwrap())
        .unwrap();
}

/// A minimal DOCX, one paragraph of `body` (upstream extract_stage's shape).
fn docx(path: &Path, body: &str) {
    use std::io::Write;
    use zip::write::FileOptions;
    let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    let opts: FileOptions<()> =
        FileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    zip.start_file("[Content_Types].xml", opts).unwrap();
    zip.write_all(
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="xml" ContentType="application/xml"/>
<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>"#,
    )
    .unwrap();
    zip.start_file("_rels/.rels", opts).unwrap();
    zip.write_all(
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#,
    )
    .unwrap();
    zip.start_file("word/document.xml", opts).unwrap();
    zip.write_all(
        format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
<w:body><w:p><w:r><w:t>{body}</w:t></w:r></w:p></w:body>
</w:document>"#
        )
        .as_bytes(),
    )
    .unwrap();
    zip.finish().unwrap();
}

/// The file form of a recipe: `folder` read with the `kind` extractor.
fn file_recipe(id: &str, folder: &Path, kind: &str) -> String {
    format!(
        "[corpus]\nid = \"{id}\"\nname = \"{id}\"\ndescription = \"cec-rc1-reach\"\n\n\
         [acquire]\ntype = \"local_file\"\npath = '{}'\n\n\
         [extract]\ntype = \"custom\"\nkind = \"{kind}\"\nextension = \"{kind}\"\n\n\
         [chunk]\ntype = \"paragraph\"\n",
        folder.display()
    )
}

/// Install `recipe` under `id` through the route and wait for it.
async fn installed(state: &AppState, id: &str, recipe: &str) -> serde_json::Value {
    let (status, body) = install(
        state.clone(),
        serde_json::json!({"corpus_id": id, "recipe_toml": recipe}),
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK, "{body}");
    settled(state, id).await;
    body
}

async fn progress(state: &AppState, id: &str) -> Option<IngestProgress> {
    state
        .inner
        .ingest
        .corpus_progress
        .read()
        .await
        .get(id)
        .cloned()
}

/// The text each document of `id` was stored with.
fn stored_texts(dir: &Path, id: &str) -> Vec<String> {
    read_documents_layer(&dir.join("indexes").join(id))
        .map(|rows| rows.into_iter().map(|r| r.text).collect())
        .unwrap_or_default()
}

#[tokio::test]
async fn a_pdf_an_epub_and_a_docx_install_through_the_route_with_their_text() {
    let tmp = tempfile::tempdir().unwrap();
    let engine = engine_at(tmp.path());
    let state = state(Arc::clone(&engine));
    let mut red = Vec::new();
    for kind in ["pdf", "epub", "docx"] {
        let folder = tmp.path().join(format!("library-{kind}"));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join(format!("source.{kind}"));
        match kind {
            "pdf" => std::fs::write(&file, pdf(&["A first line of the page.", SENTENCE])).unwrap(),
            "epub" => epub(&file, SENTENCE),
            _ => docx(&file, SENTENCE),
        }
        let id = format!("reach-{kind}");
        installed(&state, &id, &file_recipe(&id, &folder, kind)).await;
        let progress = progress(&state, &id).await;
        let texts = stored_texts(tmp.path(), &id);
        let holds = texts.iter().any(|t| t.contains(SENTENCE));
        println!(
            "{kind}: progress {progress:?}; {} document(s); holds the sentence: {holds}",
            texts.len()
        );
        if !matches!(progress, Some(IngestProgress::Complete { .. })) || !holds {
            red.push(kind);
        }
    }
    assert!(red.is_empty(), "not installed with its text: {red:?}");
}

#[tokio::test]
async fn ten_installs_of_one_recipe_ingest_once() {
    let tmp = tempfile::tempdir().unwrap();
    let engine = engine_at(tmp.path());
    let state = state(engine);
    let recipe = format!(
        "[corpus]\nid = \"once\"\nname = \"once\"\ndescription = \"cec-rc1-reach\"\n\n\
         [acquire]\ntype = \"inline\"\n\n[extract]\ntype = \"plaintext\"\n\n\
         [chunk]\ntype = \"paragraph\"\n\n\
         [[document]]\nname = \"okafor2019\"\ntext = '''{SENTENCE}'''\n"
    );
    let meta = tmp
        .path()
        .join("indexes")
        .join("once")
        .join("_corpus_meta.json");
    let mut spawned = 0;
    let mut first_meta = None;
    for run in 0..10 {
        let body = installed(&state, "once", &recipe).await;
        if body["spawned"] == true {
            spawned += 1;
        }
        let modified = std::fs::metadata(&meta).and_then(|m| m.modified()).ok();
        match run {
            0 => first_meta = modified,
            _ => assert_eq!(modified, first_meta, "run {run} rewrote the corpus"),
        }
    }
    println!("10 installs of one recipe: {spawned} ingest(s)");
    assert!(first_meta.is_some(), "the first install wrote the corpus");
    assert_eq!(spawned, 1, "an identical library must not reingest");
}

/// An align of `quote` against `id`.
async fn align(state: &AppState, id: &str, quote: &str) -> AlignResponse {
    use axum::body::Body;
    use axum::extract::ConnectInfo;
    use axum::http::Request;
    use tower::ServiceExt;
    let mut req = Request::post("/oicp/v1/align")
        .header("host", "127.0.0.1:9741")
        .header("content-type", "application/json")
        .body(Body::from(
            serde_json::json!({"quote": quote, "corpora": [id]}).to_string(),
        ))
        .unwrap();
    req.extensions_mut().insert(ConnectInfo(
        "127.0.0.1:55004".parse::<std::net::SocketAddr>().unwrap(),
    ));
    let resp = ceek_serve::server::client_router(state.clone())
        .oneshot(req)
        .await
        .unwrap();
    let bytes = axum::body::to_bytes(resp.into_body(), 1 << 20)
        .await
        .unwrap();
    serde_json::from_slice(&bytes)
        .unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&bytes)))
}

#[tokio::test]
async fn a_quotation_in_a_pdfs_text_aligns_exactly_and_one_changed_word_does_not() {
    let tmp = tempfile::tempdir().unwrap();
    let engine = engine_at(tmp.path());
    let state = state(engine);
    let folder = tmp.path().join("library");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(
        folder.join("survey.pdf"),
        pdf(&[
            "The survey of eleven agreements finds the opposite.",
            SENTENCE,
        ]),
    )
    .unwrap();
    installed(
        &state,
        "reach-align",
        &file_recipe("reach-align", &folder, "pdf"),
    )
    .await;
    let text = stored_texts(tmp.path(), "reach-align").join("\n");
    assert!(
        text.contains(SENTENCE),
        "the extracted text holds the sentence: {text:?}"
    );

    let exact = align(&state, "reach-align", SENTENCE).await;
    let top = exact.alignments.first().expect("the quotation aligns");
    println!(
        "as quoted: {} alignment(s); top differences {:?}; span.exact {:?}",
        exact.alignments.len(),
        top.differences,
        top.span.exact
    );
    assert!(top.differences.is_empty(), "exact: {:?}", top.differences);
    assert_eq!(
        top.span.exact, SENTENCE,
        "the span is the extracted text's own words"
    );

    let changed = SENTENCE.replacen("settled", "decided", 1);
    let near = align(&state, "reach-align", &changed).await;
    println!(
        "one word changed: {} alignment(s); differences {:?}",
        near.alignments.len(),
        near.alignments
            .iter()
            .map(|a| &a.differences)
            .collect::<Vec<_>>()
    );
    assert!(
        near.alignments.iter().all(|a| !a.differences.is_empty()),
        "no alignment of the changed quotation is exact"
    );
    let top = near
        .alignments
        .first()
        .expect("the changed quotation still aligns");
    let [d] = top.differences.as_slice() else {
        panic!("one changed word is one difference: {:?}", top.differences);
    };
    assert_eq!(d.kind, DifferenceKind::Substituted);
}
