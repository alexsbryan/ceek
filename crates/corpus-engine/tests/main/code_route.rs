// SPDX-License-Identifier: AGPL-3.0-or-later
//! The code route (lifted 2026-11-07 from commonwealth-ai, ahead of E1, with
//! C and C++ grammars; docs/OPEN_LAYERS.md §10.1): `[extract] type = "code"`
//! installs, one document per symbol, each carrying its file, language,
//! symbol name and kind and its line span. It had been refused by name ("the
//! old code vertical, not lifted"). Built with the `code` feature; without
//! it the recipe is refused, naming the feature.

use std::path::Path;
use std::sync::Arc;

use corpus_engine::{BuildUntil, CorpusEngine, CorpusSpec, Recipe};
use corpus_index::types::EmbedFn;

fn engine(dir: &Path) -> CorpusEngine {
    let embed: EmbedFn = Arc::new(|_text: &str| Box::pin(async { Ok(vec![0.5f32; 8]) }));
    CorpusEngine::new(dir.join("recipes"), dir.join("indexes"), embed)
        .with_embedding_model("test-mock")
}

fn code_recipe(source: &Path) -> Recipe {
    let toml = format!(
        "[corpus]\nid = \"code\"\nname = \"Code\"\nlicense = \"MIT\"\n\n\
         [acquire]\ntype = \"local_file\"\npath = \"{}\"\n\n\
         [extract]\ntype = \"code\"\ncontext_lines = 0\nmax_lines_per_chunk = 150\n\n\
         [chunk]\ntype = \"passthrough\"\n\n[index]\nembedding_dimensions = 8\n",
        source.display()
    );
    Recipe::from_toml(&toml).unwrap()
}

fn source_tree(root: &Path) {
    std::fs::create_dir_all(root.join("ggml/src")).unwrap();
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(
        root.join("ggml/src/ggml.c"),
        "// Adds two ints.\nint ggml_add(int a, int b) {\n    return a + b;\n}\n\n\
         static void helper(void) {}\n",
    )
    .unwrap();
    std::fs::write(
        root.join("src/llama.cpp"),
        "struct llama_model {\n    int n;\n};\n\nint llama_model_n(const llama_model & m) {\n    return m.n;\n}\n",
    )
    .unwrap();
    // Not source: read by no grammar, so no document.
    std::fs::write(root.join("README.md"), "# llama.cpp\n").unwrap();
}

#[cfg(feature = "code")]
#[tokio::test]
async fn a_code_recipe_installs_one_document_per_symbol_with_its_file_language_and_lines() {
    use corpus_index::index::for_each_document_row;
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("repo");
    source_tree(&src);
    let engine = engine(dir.path());
    engine
        .ingest_until(
            &CorpusSpec::Inline(Box::new(code_recipe(&src))),
            None,
            Some(BuildUntil::Documents),
        )
        .await
        .expect("the code route installs");
    let partition = std::fs::read_dir(engine.index_dir())
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .find(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n == "code" || n.starts_with("code-partition-"))
        })
        .expect("a partition");
    let mut got = Vec::new();
    for_each_document_row(&partition, |row| {
        let m: serde_json::Value = serde_json::from_str(row.metadata.as_deref().unwrap()).unwrap();
        got.push((
            row.doc_id.clone(),
            row.ordinal,
            row.title.clone().unwrap_or_default(),
            m["file_path"].as_str().unwrap().to_string(),
            m["language"].as_str().unwrap().to_string(),
            m["symbol_kind"].as_str().unwrap().to_string(),
            m["line_start"].as_u64().unwrap(),
            m["line_end"].as_u64().unwrap(),
            m["is_public"].as_bool().unwrap(),
        ));
        Ok(())
    })
    .unwrap();
    got.sort();
    let s = |v: &str| v.to_string();
    assert_eq!(
        got,
        vec![
            (
                s("ggml/src/ggml.c"),
                0,
                s("ggml_add"),
                s("ggml/src/ggml.c"),
                s("c"),
                s("function"),
                1,
                3,
                true
            ),
            (
                s("ggml/src/ggml.c"),
                1,
                s("helper"),
                s("ggml/src/ggml.c"),
                s("c"),
                s("function"),
                5,
                5,
                false
            ),
            (
                s("src/llama.cpp"),
                0,
                s("llama_model"),
                s("src/llama.cpp"),
                s("cpp"),
                s("struct"),
                0,
                2,
                true
            ),
            (
                s("src/llama.cpp"),
                1,
                s("llama_model_n"),
                s("src/llama.cpp"),
                s("cpp"),
                s("function"),
                4,
                6,
                true
            ),
        ]
    );
}

/// A minified bundle is one long line, so every symbol in it was the whole
/// file: llama.cpp's `tools/server/public/bundle.js` (one line of 1.1 MB) made
/// 9,698 documents and 1.34 GB of text. A file with a line over 5,000
/// characters is not read, and a file that is not UTF-8 neither; both are
/// counted, where upstream dropped them silently.
#[cfg(feature = "code")]
#[tokio::test]
async fn a_minified_or_unreadable_source_file_is_counted_not_read() {
    use corpus_index::index::for_each_document_row;
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("repo");
    source_tree(&src);
    let bundle = format!(
        "function a(){{return 1}}{}function b(){{return 2}}\n",
        " ".repeat(6000)
    );
    std::fs::write(src.join("bundle.js"), bundle).unwrap();
    std::fs::write(
        src.join("latin1.c"),
        b"/* caf\xe9 */\nint f(void) { return 0; }\n",
    )
    .unwrap();
    let engine = engine(dir.path());
    let result = engine
        .ingest_until(
            &CorpusSpec::Inline(Box::new(code_recipe(&src))),
            None,
            Some(BuildUntil::Documents),
        )
        .await
        .expect("the code route installs");
    assert_eq!(result.docs_skipped, 2, "the bundle and the latin-1 file");
    let partition = std::fs::read_dir(engine.index_dir())
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .find(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("code"))
        })
        .unwrap();
    let mut files = std::collections::BTreeSet::new();
    for_each_document_row(&partition, |row| {
        files.insert(row.doc_id.clone());
        Ok(())
    })
    .unwrap();
    assert_eq!(
        files.into_iter().collect::<Vec<_>>(),
        vec!["ggml/src/ggml.c".to_string(), "src/llama.cpp".to_string()]
    );
}

#[cfg(not(feature = "code"))]
#[test]
fn without_the_code_feature_a_code_recipe_is_refused_naming_it() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("repo");
    source_tree(&src);
    let refusals = engine(dir.path()).refusals(&code_recipe(&src));
    assert!(
        refusals.iter().any(|r| r.contains("`code` feature")),
        "{refusals:?}"
    );
}
