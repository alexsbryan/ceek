// SPDX-License-Identifier: AGPL-3.0-or-later
//! One oversized embedding input never fails a corpus (cec-rc1-reach;
//! zoracite orders/rc1-root-causes, row rc1-reach).
//!
//! zoracite's m1 bank failed its 57-book install at the 33rd document: the
//! model service refused an embedding of 8,197 tokens over its 8,192
//! (milton1667), and nietzsche1886's install the same at 8,722. The embedder
//! here refuses as that service did, any input over its context, so an
//! install that sends one fails exactly as m1's did.
//!
//! - **The books' shape** (a short paragraph, paragraphs over the chunk
//!   limit, short ones after) installs once the host declares its limit:
//!   the paragraph chunker's chunk that reaches back across a paragraph it
//!   split is itself split under it. Red with the split removed: the
//!   33rd-document failure.
//! - **The same shape with no limit declared** installs too (cec-rc1-chunker):
//!   the paragraph chunker no longer makes a chunk that reaches back across
//!   a paragraph it split. Red with that fix removed.
//! - **A chunk longer than the model takes** (a passthrough chunk of a whole
//!   long text) installs once the host declares the limit: it is split into
//!   pieces under it, each the exact slice of the stored text its span names.
//!   Red with the split removed.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use corpus_engine::{CorpusEngine, CorpusSpec, EmbedFn, Error, Recipe};
use corpus_index::chunkers::title_headed;
use corpus_index::index::{read_chunks_layer, read_documents_layer};

/// The embed model's context, in this test's units: one token per byte, the
/// most a byte-level tokenizer makes.
const CONTEXT: usize = 4096;

/// Embeds as the model service does, refusing an input over its context with
/// the service's message; counts the refusals.
fn strict_embed(refused: Arc<AtomicUsize>) -> EmbedFn {
    Arc::new(move |text: &str| {
        let tokens = text.len();
        let refused = Arc::clone(&refused);
        let mut v = vec![0f32; 8];
        for b in text.as_bytes() {
            v[(*b as usize) % 8] += 1.0;
        }
        Box::pin(async move {
            if tokens > CONTEXT {
                refused.fetch_add(1, Ordering::SeqCst);
                return Err(Error::Embed(format!(
                    "request ({tokens} tokens) exceeds the available context size ({CONTEXT} tokens)"
                )));
            }
            Ok(v)
        })
    })
}

fn recipe(id: &str, chunk: &str, name: &str, text: &str) -> Recipe {
    let toml = format!(
        "[corpus]\nid = \"{id}\"\nname = \"{id}\"\ndescription = \"cec-rc1-reach\"\n\n\
         [acquire]\ntype = \"inline\"\n\n[extract]\ntype = \"plaintext\"\n\n\
         [chunk]\ntype = \"{chunk}\"\n\n[index]\nfts = false\nvector = true\nembedding_dimensions = 8\n\n\
         [[document]]\nname = \"{name}\"\ntext = '''{text}'''\n"
    );
    Recipe::from_toml(&toml).expect("the recipe loads")
}

/// A text shaped as milton1667 is: verse paragraphs, some far over the
/// chunk limit, between short ones. Every line is numbered, so no two
/// chunks are the same text.
fn book() -> String {
    let mut line = 0;
    let mut paragraph = |lines: usize| {
        (0..lines)
            .map(|_| {
                line += 1;
                format!("Line {line}, of that forbidden tree whose mortal taste brought death. ")
            })
            .collect::<String>()
    };
    let shape = [4, 90, 90, 90, 4, 4, 90, 4];
    let paragraphs: Vec<String> = shape.iter().map(|n| paragraph(*n)).collect();
    paragraphs.join("\n\n")
}

fn char_slice(text: &str, start: u32, end: u32) -> String {
    text.chars()
        .skip(start as usize)
        .take(end.saturating_sub(start) as usize)
        .collect()
}

/// Every chunk the install wrote is under the context and is the title-headed
/// slice of the stored text its span names.
fn assert_exact_and_under(root: &Path) -> usize {
    let docs = read_documents_layer(root).unwrap();
    let chunks = read_chunks_layer(root).unwrap();
    assert!(!chunks.is_empty());
    for chunk in &chunks {
        let text = chunk.text.as_deref().unwrap_or("");
        assert!(text.len() <= CONTEXT, "a chunk of {} bytes", text.len());
        let doc = docs
            .iter()
            .find(|d| d.doc_id == chunk.doc_id && d.ordinal == chunk.ordinal)
            .expect("the chunk's document");
        let slice = char_slice(&doc.text, chunk.start_char, chunk.end_char);
        assert_eq!(
            text,
            title_headed(doc.title.as_deref(), &slice),
            "chunk {} [{}..{}] is its document's slice",
            chunk.chunk_id,
            chunk.start_char,
            chunk.end_char
        );
    }
    chunks.len()
}

/// The books' shape at its cause: no limit declared, so only the chunker
/// keeps every chunk under the model's context.
#[tokio::test]
async fn a_book_shaped_like_milton1667_installs_under_the_models_context() {
    let dir = tempfile::tempdir().unwrap();
    let refused = Arc::new(AtomicUsize::new(0));
    let engine = CorpusEngine::new(
        dir.path().join("recipes"),
        dir.path().join("indexes"),
        strict_embed(Arc::clone(&refused)),
    )
    .with_embedding_model("test-mock");
    let text = book();
    let installed = engine
        .ingest(
            &CorpusSpec::Inline(Box::new(recipe(
                "rc1-book",
                "paragraph",
                "milton1667",
                &text,
            ))),
            None,
        )
        .await;
    println!(
        "install: {:?}; refusals by the model: {}",
        installed.as_ref().map(|i| i.chunks_created),
        refused.load(Ordering::SeqCst)
    );
    installed.expect("the book installs");
    assert_eq!(
        refused.load(Ordering::SeqCst),
        0,
        "no input over the context"
    );
    let chunks = assert_exact_and_under(&dir.path().join("indexes").join("rc1-book"));
    println!("{chunks} chunks, each exact and under {CONTEXT} bytes");
}

/// m1's failure as the host now meets it: the limit declared as ceek-serve
/// declares it.
#[tokio::test]
async fn a_book_shaped_like_milton1667_installs_once_the_host_declares_its_limit() {
    let dir = tempfile::tempdir().unwrap();
    let refused = Arc::new(AtomicUsize::new(0));
    let engine = CorpusEngine::new(
        dir.path().join("recipes"),
        dir.path().join("indexes"),
        strict_embed(Arc::clone(&refused)),
    )
    .with_embedding_model("test-mock");
    engine.set_embed_input_limit(CONTEXT);
    let text = book();
    let installed = engine
        .ingest(
            &CorpusSpec::Inline(Box::new(recipe(
                "rc1-book",
                "paragraph",
                "milton1667",
                &text,
            ))),
            None,
        )
        .await;
    println!(
        "install: {:?}; refusals by the model: {}",
        installed.as_ref().map(|i| i.chunks_created),
        refused.load(Ordering::SeqCst)
    );
    installed.expect("the book installs");
    assert_eq!(
        refused.load(Ordering::SeqCst),
        0,
        "no input over the context"
    );
    let chunks = assert_exact_and_under(&dir.path().join("indexes").join("rc1-book"));
    println!("{chunks} chunks, each exact and under {CONTEXT} bytes");
}

#[tokio::test]
async fn a_chunk_longer_than_the_model_takes_is_split_and_installs() {
    let dir = tempfile::tempdir().unwrap();
    let refused = Arc::new(AtomicUsize::new(0));
    let engine = CorpusEngine::new(
        dir.path().join("recipes"),
        dir.path().join("indexes"),
        strict_embed(Arc::clone(&refused)),
    )
    .with_embedding_model("test-mock");
    engine.set_embed_input_limit(CONTEXT);
    let text = book();
    assert!(
        text.len() > 3 * CONTEXT,
        "one passthrough chunk is over the context"
    );
    let installed = engine
        .ingest(
            &CorpusSpec::Inline(Box::new(recipe(
                "rc1-long",
                "passthrough",
                "nietzsche1886",
                &text,
            ))),
            None,
        )
        .await;
    println!(
        "install: {:?}; refusals by the model: {}",
        installed.as_ref().map(|i| i.chunks_created),
        refused.load(Ordering::SeqCst)
    );
    installed.expect("the over-long input installs");
    assert_eq!(
        refused.load(Ordering::SeqCst),
        0,
        "no input over the context"
    );
    let chunks = assert_exact_and_under(&dir.path().join("indexes").join("rc1-long"));
    assert!(chunks > 1, "the one long chunk was split");
    println!("{chunks} pieces, each exact and under {CONTEXT} bytes");
}
