// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/sovereign-pipeline/src/enrich_cmd/init.rs@4b029d3d0
//! `ceek-enrich init <corpus> --from-corpus <corpus>`: write a corpus's
//! chapter manifest and `config.json` from its installed index.
//!
//! Upstream's from-corpus path only (port-diffs.toml): the source-file,
//! template, ToC and `--include-articles` paths are cut, and the index is
//! opened under `paths::indexes_dir()` where upstream read
//! `SetupConfig::data.dir`, so init reads the tree every other verb here
//! writes.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use corpus_engine::enrichment::pipeline::pipelines::configurable_atlas::PIPELINE_ID as CUSTOM_ATLAS;
use corpus_engine::enrichment::pipeline::{
    ChapterManifestWrite, CustomAtlasSpec, PipelineRegistry,
};
use corpus_engine::{CorpusEngine, EmbedFn};
use sovereign_enrichment_build::corpus_io::build_manifest_from_corpus_rows;
use sovereign_enrichment_build::inference_client::{probe_daemon, resolve_default_models};
use sovereign_enrichment_catalog::config::{CONFIG_SCHEMA_VERSION, EnrichConfig, PhaseOverride};
use sovereign_enrichment_catalog::paths;

pub const USAGE: &str = "ceek-enrich init <corpus-id> --from-corpus <id> [--pipeline <id>] \
[--chat-model <id>] [--embed-model <id>] [--embed-base-url <url>] [--limit-articles <n>] [--max-chapter-words <n>] \
[--min-section-body-words <n>] [--max-output-tokens <n>] [--thinking-tokens <phase>=<n>]... \
[--dry-run] [--force]";

/// Where a corpus's recipe lives: where `install` registered it.
pub(crate) fn recipe_path(corpus_id: &str) -> PathBuf {
    corpus_engine::recipe_install::recipe_path_in(&paths::recipes_dir(), corpus_id)
}

/// A corpus's custom atlas ontology from its recipe, if it declares one. A
/// recipe that exists and does not load is an `Err`, never a fall-back.
pub(crate) fn ontology_spec_at(path: &Path) -> Result<Option<CustomAtlasSpec>, String> {
    if !path.exists() {
        tracing::debug!(path = %path.display(), "init: no recipe, so no custom ontology");
        return Ok(None);
    }
    let spec = corpus_engine::Recipe::from_file(path)
        .map_err(|e| format!("recipe {} does not load: {e}", path.display()))?
        .custom_atlas_spec();
    tracing::debug!(path = %path.display(), active = spec.is_some(), "init: recipe ontology read");
    Ok(spec)
}

/// What an update did to an enriched corpus's read windows.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Windows {
    /// The corpus was never `init`ed: nothing reads it, nothing to write.
    NotEnriched,
    /// The window manifest was written again from the updated index.
    Rewritten { before: usize, after: usize },
    /// The corpus is read by the general extractor's sections, which `init`
    /// cuts with flags an update does not know; it says so, writing nothing.
    NotWindowed,
}

/// After an update path (`refresh`, `update`, `reindex`) has changed an
/// enriched corpus's documents, its window manifest is written again from the
/// updated index, as `init` writes it, and `config.json` is left as it is (the
/// reader, the model and the phase budgets stay). Without this, `extract`
/// walked only the windows `init` cut for the documents it saw: on the court
/// floor's promise 2 chains (2026-11-25), reindex-1 added the 2002 term's 189
/// documents and extract read none of them.
pub(crate) async fn rewrite_window_manifest(corpus_id: &str) -> Result<Windows, String> {
    if !paths::config_path(corpus_id).exists() {
        return Ok(Windows::NotEnriched);
    }
    let Some(policies) = ontology_spec_at(&recipe_path(corpus_id))?
        .map(|spec| spec.policies())
        .filter(|p| p.reads_documents())
    else {
        return Ok(Windows::NotWindowed);
    };
    let noop_embed: EmbedFn = Arc::new(|_| Box::pin(async { Ok(Vec::<f32>::new()) }));
    let engine = CorpusEngine::new(paths::recipes_dir(), paths::indexes_dir(), noop_embed);
    let index = engine
        .open_index_for_corpus(corpus_id)
        .await
        .map_err(|e| format!("opening {corpus_id}'s index: {e}"))?;
    let rows = index
        .all_chunks_full()
        .await
        .map_err(|e| format!("streaming {corpus_id}'s chunk rows: {e}"))?;
    let path = paths::chapters_manifest_path(corpus_id);
    let before = corpus_engine_atlas_reader::chapter_manifest::ChapterManifest::load(&path)
        .ok()
        .flatten()
        .map_or(0, |m| m.len());
    let manifest = sovereign_enrichment_build::window_manifest::build_window_manifest_for(
        corpus_id, &index, rows, &policies,
    )
    .await;
    if manifest.is_empty() {
        return Err(format!(
            "{corpus_id}'s updated index gives no windows; the manifest is as it was"
        ));
    }
    manifest
        .save(&path)
        .map_err(|e| format!("saving {}: {e}", path.display()))?;
    Ok(Windows::Rewritten {
        before,
        after: manifest.len(),
    })
}

/// Each read window of `corpus_id`'s manifest and what it holds now: a
/// blake3 over its chunks' documents and words, in order. Not the chunk ids:
/// `refresh` builds every row again under new ids, and a window whose words
/// are unchanged needs no second read. `None` when no manifest is written.
pub(crate) async fn window_signatures(
    corpus_id: &str,
) -> Result<Option<BTreeMap<String, String>>, String> {
    let path = paths::chapters_manifest_path(corpus_id);
    let Some(manifest) = corpus_engine_atlas_reader::chapter_manifest::ChapterManifest::load(&path)
        .map_err(|e| format!("reading {}: {e}", path.display()))?
    else {
        return Ok(None);
    };
    let noop_embed: EmbedFn = Arc::new(|_| Box::pin(async { Ok(Vec::<f32>::new()) }));
    let engine = CorpusEngine::new(paths::recipes_dir(), paths::indexes_dir(), noop_embed);
    let index = engine
        .open_index_for_corpus(corpus_id)
        .await
        .map_err(|e| format!("opening {corpus_id}'s index: {e}"))?;
    let rows: BTreeMap<u64, _> = index
        .all_chunks_full()
        .await
        .map_err(|e| format!("streaming {corpus_id}'s chunk rows: {e}"))?
        .into_iter()
        .map(|r| (r.id, (r.source_doc_id, r.content)))
        .collect();
    let mut out = BTreeMap::new();
    for window in &manifest.chapters {
        let mut h = blake3::Hasher::new();
        for id in &window.chunk_ids {
            match rows.get(id) {
                Some((doc, content)) => {
                    h.update(doc.as_deref().unwrap_or("").as_bytes());
                    h.update(b"\0");
                    h.update(content.as_bytes());
                    h.update(b"\0");
                }
                // A chunk the manifest names and the index does not hold: the
                // window cannot be matched to any read.
                None => {
                    h.update(format!("missing chunk {id}\0").as_bytes());
                }
            }
        }
        out.insert(window.id.clone(), h.finalize().to_hex().to_string());
    }
    Ok(Some(out))
}

/// The line an update path prints for [`rewrite_window_manifest`].
pub(crate) fn windows_line(verb: &str, id: &str, w: &Windows) -> String {
    match w {
        Windows::NotEnriched => format!("  {verb} {id}: not enriched, no windows to write"),
        Windows::Rewritten { before, after } => format!(
            "  {verb} {id}: read windows written again from the updated documents: {before} before, {after} now (config.json unchanged)"
        ),
        Windows::NotWindowed => crate::program::spell(&format!(
            "  {verb} {id}: read by sections, not windows; run `ceek-enrich init {id} --from-corpus {id} --force` with the flags it was first run with before `extract`"
        )),
    }
}

fn describe_custom_ontology(spec: &CustomAtlasSpec) -> String {
    let policies = spec.policies();
    format!(
        "custom ontology: {} (version {}, {} types, {} claim types)",
        spec.name,
        spec.ontology_version,
        policies.shape.types.len(),
        policies.claim_types().count()
    )
}

#[derive(Debug)]
struct ParsedInit {
    corpus_id: String,
    from_corpus: String,
    pipeline_id: String,
    chat_model: Option<String>,
    embed_model: Option<String>,
    embed_base_url: Option<String>,
    min_section_body_words: usize,
    max_output_tokens: u32,
    limit_articles: Option<usize>,
    max_chapter_words: Option<usize>,
    /// `--thinking-tokens <phase>=<n>`: config.json's `phase_overrides`, a
    /// phase's thinking budget (operator Addition, 2026-11-14, for cityhall,
    /// which edited config.json after init to set the window read's).
    thinking_tokens: BTreeMap<String, u32>,
    dry_run: bool,
    force: bool,
}

pub async fn cmd_init(args: &[String]) -> i32 {
    let mut parsed = match parse_args(args) {
        Ok(p) => p,
        Err(msg) => {
            eprintln!("error: {msg}\nusage: {USAGE}");
            return 2;
        }
    };

    // A recipe-declared [enrichment.ontology] takes precedence over any
    // --pipeline pin, so config.json and the logs say what actually runs.
    let ontology = match ontology_spec_at(&recipe_path(&parsed.corpus_id)) {
        Ok(ontology) => ontology,
        Err(e) => {
            eprintln!("error: {e}");
            return 2;
        }
    };
    if ontology.is_some() {
        parsed.pipeline_id = CUSTOM_ATLAS.to_string();
    }
    if parsed.pipeline_id == CUSTOM_ATLAS {
        if ontology.is_none() {
            eprintln!(
                "error: --pipeline {CUSTOM_ATLAS} needs a recipe whose [enrichment.ontology] is \
                 active for corpus `{}` (looked in {})",
                parsed.corpus_id,
                recipe_path(&parsed.corpus_id).display()
            );
            return 2;
        }
    } else {
        let registry = PipelineRegistry::builtin();
        if registry.get(&parsed.pipeline_id).is_none() {
            let mut known = registry.pipeline_ids();
            known.sort();
            eprintln!(
                "error: unknown pipeline: {:?}. Known ids: {known:?}",
                parsed.pipeline_id
            );
            return 2;
        }
    }
    tracing::debug!(pipeline = %parsed.pipeline_id, custom = ontology.is_some(), "init: pipeline chosen");

    // Manifest synthesis never embeds: a no-op EmbedFn lets the engine open.
    let noop_embed: EmbedFn = Arc::new(|_| Box::pin(async { Ok(Vec::<f32>::new()) }));
    let engine = CorpusEngine::new(paths::recipes_dir(), paths::indexes_dir(), noop_embed);
    let index = match engine.open_index_for_corpus(&parsed.from_corpus).await {
        Ok(i) => i,
        Err(e) => {
            eprintln!(
                "error: could not open index for source corpus `{}`: {e}\n\
                 hint: install it first via `ceek-enrich install <recipe.toml>`.",
                parsed.from_corpus
            );
            return 1;
        }
    };

    let config_path = paths::config_path(&parsed.corpus_id);
    if config_path.exists() && !parsed.force {
        eprintln!(
            "error: config already exists at {} — re-run with --force to overwrite",
            config_path.display()
        );
        return 1;
    }

    let rows = match index.all_chunks_full().await {
        Ok(r) => r,
        Err(e) => {
            eprintln!("error: streaming chunk rows: {e}");
            return 1;
        }
    };
    eprintln!(
        "streamed {} chunk rows from `{}`",
        rows.len(),
        parsed.from_corpus
    );

    // A declaration the document reader reads is read in windows, every
    // document in clock order cut by size; the general extractor reads the
    // corpus's sections.
    let window_policies = ontology
        .as_ref()
        .map(|spec| spec.policies())
        .filter(|p| p.reads_documents());
    let manifest = if let Some(policies) = window_policies {
        if parsed.limit_articles.is_some() || parsed.max_chapter_words.is_some() {
            eprintln!(
                "note: windows cover every document; --limit-articles and --max-chapter-words do not apply"
            );
        }
        sovereign_enrichment_build::window_manifest::build_window_manifest_for(
            &parsed.corpus_id,
            &index,
            rows,
            &policies,
        )
        .await
    } else {
        match build_manifest_from_corpus_rows(
            &parsed.corpus_id,
            rows,
            parsed.limit_articles,
            None,
            1,
            parsed.max_chapter_words,
        ) {
            Ok(m) => m,
            Err(e) => {
                eprintln!("error: building chapter manifest: {e}");
                return 1;
            }
        }
    };

    if parsed.dry_run {
        println!(
            "dry-run: would write {} chapter(s) to {}",
            manifest.len(),
            paths::chapters_manifest_path(&parsed.corpus_id).display()
        );
        return 0;
    }
    if manifest.is_empty() {
        eprintln!(
            "error: built an empty chapter manifest from `{}` — the corpus has no chunks \
             with section metadata",
            parsed.from_corpus
        );
        return 1;
    }

    // Unpinned model ids resolve from the model service, as upstream; a
    // replayed run never asks it, so the names only label the store's answers.
    let base_url = match sovereign_contracts::setup_config::client_daemon_base() {
        Ok(base) => base,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    let daemon_up = probe_daemon(&base_url).await;
    let (auto_chat, auto_embed) = if daemon_up {
        resolve_default_models(&base_url).await
    } else {
        (None, None)
    };
    tracing::debug!(%base_url, daemon_up, ?auto_chat, ?auto_embed, "init: model ids resolved");
    let chat = parsed
        .chat_model
        .clone()
        .or(auto_chat)
        .unwrap_or_else(|| "chat".to_string());
    let embed = parsed
        .embed_model
        .clone()
        .or(auto_embed)
        .unwrap_or_else(|| "qwen3-embedding-0.6b".to_string());

    let manifest_path = paths::chapters_manifest_path(&parsed.corpus_id);
    if let Err(e) = manifest.save(&manifest_path) {
        eprintln!(
            "error: saving chapter manifest {}: {e}",
            manifest_path.display()
        );
        return 1;
    }
    println!(
        "  wrote {} ({} chapters)",
        manifest_path.display(),
        manifest.len()
    );
    if let Err(e) = paths::scaffold_dirs(&parsed.corpus_id) {
        eprintln!("error: creating enrichment directories: {e}");
        return 1;
    }

    let cfg = EnrichConfig {
        schema_version: CONFIG_SCHEMA_VERSION,
        corpus_id: parsed.corpus_id.clone(),
        pipeline_id: parsed.pipeline_id.clone(),
        // No source file in corpus mode: the sentinel keeps config.json
        // truthful; extract reads chapters from the manifest's chunk ids.
        source_path: PathBuf::from(format!("corpus:{}", parsed.from_corpus)),
        chapter_regex: String::new(),
        chat_model: chat.clone(),
        chat_models: None,
        embed_model: embed.clone(),
        base_url,
        embed_base_url: parsed.embed_base_url.clone(),
        min_section_body_words: parsed.min_section_body_words,
        toc_markers: None,
        max_output_tokens: parsed.max_output_tokens,
        phase1b_max_output_tokens: None,
        phase_overrides: (!parsed.thinking_tokens.is_empty()).then(|| {
            parsed
                .thinking_tokens
                .iter()
                .map(|(phase, n)| {
                    let o = PhaseOverride {
                        thinking_tokens: Some(*n),
                        ..PhaseOverride::default()
                    };
                    (phase.clone(), o)
                })
                .collect()
        }),
        ontology,
        created_at: chrono::Utc::now().to_rfc3339(),
    };
    if let Err(e) = cfg.save() {
        eprintln!("error: saving config.json: {e}");
        return 1;
    }
    println!("  wrote {}", cfg.path().display());
    println!("  pipeline    = {}", parsed.pipeline_id);
    if let Some(spec) = cfg.ontology.as_ref() {
        println!("  {}", describe_custom_ontology(spec));
    }
    println!("  chat_model  = {chat}");
    println!("  embed_model = {embed}");
    println!("  embed_base  = {}", cfg.embed_base());
    println!("  from_corpus = {}", parsed.from_corpus);
    for (phase, n) in &parsed.thinking_tokens {
        println!("  thinking    = {phase}: {n} tokens");
    }
    0
}

fn parse_args(args: &[String]) -> Result<ParsedInit, String> {
    let mut corpus_id: Option<String> = None;
    let mut from_corpus: Option<String> = None;
    let mut pipeline_id = "literary".to_string();
    let mut chat_model: Option<String> = None;
    let mut embed_model: Option<String> = None;
    let mut embed_base_url: Option<String> = None;
    let mut min_section_body_words: usize = 40;
    // Mirrors config::default_max_output_tokens (upstream's reason: long
    // sections overrun 4096 tokens of thinking plus answer).
    let mut max_output_tokens: u32 = 16384;
    let mut limit_articles: Option<usize> = None;
    let mut max_chapter_words: Option<usize> = None;
    let mut thinking_tokens: BTreeMap<String, u32> = BTreeMap::new();
    let mut dry_run = false;
    let mut force = false;

    fn value<'a>(args: &'a [String], i: usize, flag: &str) -> Result<&'a String, String> {
        args.get(i + 1)
            .ok_or_else(|| format!("{flag} requires a value"))
    }
    fn positive(raw: &str, flag: &str) -> Result<usize, String> {
        raw.parse::<usize>()
            .ok()
            .filter(|n| *n > 0)
            .ok_or_else(|| format!("{flag} must be a positive integer"))
    }

    let mut i = 0;
    while i < args.len() {
        let flag = args[i].as_str();
        match flag {
            "--from-corpus" => from_corpus = Some(value(args, i, flag)?.clone()),
            "--pipeline" => pipeline_id = value(args, i, flag)?.clone(),
            "--chat-model" => chat_model = Some(value(args, i, flag)?.clone()),
            "--embed-model" => embed_model = Some(value(args, i, flag)?.clone()),
            "--embed-base-url" => embed_base_url = Some(value(args, i, flag)?.clone()),
            "--limit-articles" => limit_articles = Some(positive(value(args, i, flag)?, flag)?),
            "--max-chapter-words" => {
                max_chapter_words = Some(positive(value(args, i, flag)?, flag)?)
            }
            "--min-section-body-words" => {
                min_section_body_words = value(args, i, flag)?
                    .parse::<usize>()
                    .map_err(|e| format!("{flag} must be a non-negative integer: {e}"))?
            }
            "--max-output-tokens" => {
                max_output_tokens = u32::try_from(positive(value(args, i, flag)?, flag)?)
                    .map_err(|e| format!("{flag}: {e}"))?
            }
            "--thinking-tokens" => {
                let (phase, n) = thinking(value(args, i, flag)?)?;
                if thinking_tokens.insert(phase.clone(), n).is_some() {
                    return Err(format!("{flag}: phase `{phase}` given twice"));
                }
            }
            "--dry-run" => dry_run = true,
            "--force" => force = true,
            "--source" | "--from-template" | "--template-path" | "--toc" | "--include-articles" => {
                return Err(format!(
                    "{flag} is not ported: ceek-enrich init reads an installed corpus (--from-corpus)"
                ));
            }
            other if other.starts_with("--") => return Err(format!("unknown flag: {other}")),
            other => {
                if corpus_id.is_some() {
                    return Err(format!("unexpected positional argument: {other}"));
                }
                corpus_id = Some(other.to_string());
            }
        }
        i += match flag {
            "--dry-run" | "--force" => 1,
            f if f.starts_with("--") => 2,
            _ => 1,
        };
    }

    Ok(ParsedInit {
        corpus_id: corpus_id.ok_or("missing <corpus-id>")?,
        from_corpus: from_corpus.ok_or("missing --from-corpus <id>")?,
        pipeline_id,
        chat_model,
        embed_model,
        embed_base_url,
        min_section_body_words,
        max_output_tokens,
        limit_articles,
        max_chapter_words,
        thinking_tokens,
        dry_run,
        force,
    })
}

/// `<phase>=<n>`: a phase id and a positive budget. The phase is not checked
/// against a list: phase ids are the pipelines' own strings (`document_window`,
/// `resolve_cards`, `phase1`, ...), with no one registry to check against, and
/// `phase_overrides` in config.json takes any key. init prints what it set.
fn thinking(raw: &str) -> Result<(String, u32), String> {
    let usage = || {
        format!("--thinking-tokens takes <phase>=<tokens>, e.g. document_window=8000; got `{raw}`")
    };
    let (phase, n) = raw.split_once('=').ok_or_else(usage)?;
    let phase = phase.trim();
    if phase.is_empty()
        || !phase
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    {
        return Err(usage());
    }
    let n = n
        .trim()
        .parse::<u32>()
        .ok()
        .filter(|n| *n > 0)
        .ok_or_else(usage)?;
    Ok((phase.to_string(), n))
}

#[cfg(test)]
mod thinking_tests {
    use super::*;

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn thinking_tokens_set_each_phase_budget_once() {
        let p = parse_args(&args(&[
            "c",
            "--from-corpus",
            "c",
            "--thinking-tokens",
            "document_window=8000",
            "--thinking-tokens",
            "resolve_cards=1024",
        ]))
        .unwrap();
        assert_eq!(p.thinking_tokens.get("document_window"), Some(&8000));
        assert_eq!(p.thinking_tokens.get("resolve_cards"), Some(&1024));
        for bad in [
            "document_window",
            "=8000",
            "document_window=0",
            "document_window=x",
            "Doc Window=1",
        ] {
            assert!(
                parse_args(&args(&[
                    "c",
                    "--from-corpus",
                    "c",
                    "--thinking-tokens",
                    bad
                ]))
                .is_err(),
                "{bad}"
            );
        }
        assert!(
            parse_args(&args(&[
                "c",
                "--from-corpus",
                "c",
                "--thinking-tokens",
                "phase1=1",
                "--thinking-tokens",
                "phase1=2",
            ]))
            .is_err(),
            "a phase given twice is refused, not the last one kept"
        );
    }
}
