// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/corpus-engine/src/engine/ingest_factories.rs@4b029d3d0
//! `acquire_source` / `recipe_extractor` / `make_extractor` / `make_chunker`
//! — extracted out of `engine::ingest`.
//!
//! The three factory methods that translate a recipe's `[acquire]` /
//! `[extract]` / `[chunk]` blocks into the trait objects the ingest
//! pipeline drives. The dispatch arms are upstream's; a cut family or a
//! bad recipe returns a named error rather than panicking.
//!
//! Landed (lift-source): the acquirer families and every extractor family
//! except the three cut arms below — each refusal names the row that owns
//! its family (no silent substitution). `make_chunker` keeps the engine
//! slice's three pass-pack refusals: the semantic/threaded/portal chunkers
//! are pass packs, not core (LIVE_INVENTORY "Chunkers").
//!
//! Campaign cut, named:
//! - `ExtractorConfig::Code` — lifted 2026-11-07 behind the `code` feature
//!   (operator, OPEN_LAYERS §10.1); without it the arm refuses, naming the
//!   feature, where upstream's non-treesitter build panicked.
//! - `ExtractorConfig::TabularAtoms` — the family's output is the
//!   `enrichment::atlas::atoms` vocabulary (lift-reader); there is no
//!   extractor left if the atoms are cut.
//! - `ExtractorConfig::DescribedAsset` — the described-asset vertical:
//!   `asset_store` is on the LIVE_INVENTORY drop list and the
//!   dispatcher's sidecars reach `enrichment::atlas` (lift-reader).

use std::path::{Path, PathBuf};

use super::CorpusEngine;
use crate::acquirers::bulk_download::BulkDownloader;
use crate::acquirers::http_api::HttpApiAcquirer;
use crate::acquirers::huggingface::HuggingFaceDatasetAcquirer;
use crate::acquirers::local_file::LocalFileAcquirer;
use crate::chunkers::{self, Chunker};
use crate::error::{Error, Result};
use crate::extractors::{self, Extractor};
use crate::progress::ProgressCallback;
use crate::recipe::{AcquirerConfig, ChunkerConfig, ExtractorConfig, Recipe};

/// The recipe's own `type` tag for a source block, read through the one
/// decider — serde's `tag = "type"` — so a refusal names what the recipe
/// declared without a second spelling of the variant names.
fn source_type_name<T: serde::Serialize>(config: &T) -> String {
    serde_json::to_value(config)
        .ok()
        .and_then(|v| v.get("type").and_then(|t| t.as_str()).map(String::from))
        .unwrap_or_else(|| "unknown".to_string())
}

impl CorpusEngine {
    pub(crate) async fn acquire_source(
        &self,
        recipe: &Recipe,
        download_dir: &Path,
        progress: &Option<ProgressCallback>,
    ) -> Result<PathBuf> {
        match &recipe.acquire {
            AcquirerConfig::BulkDownload {
                url,
                urls,
                resume,
                sha256,
                ..
            } => {
                // Interpolate `{name}` placeholders in URL(s) against
                // resolved recipe parameters so `urls = [".../USCODE-{year}-title15.zip"]`
                // can pick up a `[parameters.year]` install-time value.
                // Empty placeholder set is a clean no-op for legacy
                // recipes that never declare parameters.
                let render = |tpl: &str| render_against_parameters(tpl, recipe);
                let url_rendered = url.as_deref().map(render).transpose()?;
                let urls_rendered = urls
                    .as_ref()
                    .map(|v| v.iter().map(|u| render(u)).collect::<Result<Vec<_>>>())
                    .transpose()?;
                let downloader = match (url_rendered.as_deref(), urls_rendered.as_ref()) {
                    (Some(u), None) => BulkDownloader::new(u, *resume),
                    (None, Some(us)) if !us.is_empty() => {
                        BulkDownloader::with_urls(us.clone(), *resume)
                    }
                    (Some(_), Some(_)) => {
                        return Err(Error::Recipe(
                            "bulk_download: set exactly one of `url` or `urls`, not both".into(),
                        ))
                    }
                    _ => {
                        return Err(Error::Recipe(
                            "bulk_download: requires `url` or non-empty `urls`".into(),
                        ))
                    }
                };
                if sha256.is_some() && urls.is_some() {
                    return Err(Error::Recipe(
                        "bulk_download: sha256 pins the one file `url` downloads, not `urls`"
                            .into(),
                    ));
                }
                let got = downloader
                    .download(download_dir, &recipe.corpus.id, progress)
                    .await?;
                // Fourth batch, 2026-11-07: a pinned download is checked
                // before anything reads it.
                if let Some(pin) = sha256 {
                    crate::pinned::verify(&got, pin, "[acquire] bulk_download")?;
                }
                Ok(got)
            }
            AcquirerConfig::LocalFile { path, sha256, .. } => {
                // `{name}` placeholders resolve against install-time
                // parameters — the same contract bulk_download URLs get —
                // so a recipe can declare `[parameters.path]` and acquire
                // `path = "{path}"` (e.g. `email-archive`). No-op for the
                // legacy literal-path recipes.
                let rendered = render_against_parameters(path, recipe)?;
                let acq = LocalFileAcquirer::new(&rendered);
                let got = acq.acquire()?;
                if let Some(pin) = sha256 {
                    crate::pinned::verify(&got, pin, "[acquire] local_file")?;
                }
                Ok(got)
            }
            AcquirerConfig::HuggingFaceDataset {
                repo,
                subset,
                file_indices,
            } => {
                let mut acq = HuggingFaceDatasetAcquirer::new(repo, subset.as_deref());
                if let Some(indices) = file_indices {
                    acq.file_indices = Some(indices.clone());
                }
                acq.download(download_dir, &recipe.corpus.id, progress)
                    .await
            }
            AcquirerConfig::Inline => crate::acquirers::inline::materialize(recipe, download_dir),
            AcquirerConfig::WebCrawl { .. } => Err(Error::Recipe(
                "Web crawl acquirer not yet implemented".into(),
            )),
            AcquirerConfig::HttpApi {
                base_url,
                requests,
                pagination,
                follow,
                rate_limit_per_second,
                user_agent,
                headers,
                link,
                nested,
                daily_request_budget,
                timeout_secs,
            } => {
                // The acquirer reads parameters off the recipe's
                // runtime-only `resolved_parameters` field, populated
                // by the CLI / desktop install path before ingest.
                // For installs through paths that don't (yet) thread
                // parameters, the field defaults to empty — recipes
                // that genuinely require parameters will fail in
                // `for_each_bindings` with a clear message.
                let acq = HttpApiAcquirer::new(
                    base_url.clone(),
                    requests.clone(),
                    pagination.clone(),
                    follow.clone(),
                    *rate_limit_per_second,
                    user_agent.clone(),
                    headers.clone(),
                    recipe.resolved_parameters.clone(),
                )?
                .with_links(link.clone())
                .with_nested(nested.clone())
                .with_daily_request_budget(*daily_request_budget)
                .with_timeout_secs(*timeout_secs);
                acq.acquire(download_dir, &recipe.corpus.id, progress).await
            }
            AcquirerConfig::Custom { kind, params } => {
                let _ = progress; // Custom acquirers do not emit progress; see CustomAcquirerFn docs.
                let acquirer = self.custom_acquirer(kind).ok_or_else(|| {
                    Error::Recipe(format!(
                        "No custom acquirer registered for kind '{kind}'. \
                         Call CorpusEngine::register_acquirer before ingest."
                    ))
                })?;
                // `{name}` placeholders resolve against install-time
                // parameters, same as `bulk_download` URLs and the
                // `local_file` path. SCHEMA.md documents the contract on
                // the WHOLE `[acquire]` block ("Concrete values are
                // supplied by the user at `corpus install` time and
                // interpolate into the `[acquire]` block via `{name}`
                // placeholders"), and `custom.params` is part of that
                // block — until this arm rendered them, a custom acquirer
                // received the literal `{ticker}` while every sibling
                // variant received the user's value.
                let rendered = render_json_against_parameters(params, recipe)?;
                (acquirer)(rendered, download_dir.to_path_buf()).await
            }
        }
    }

    /// The extractor a recipe's documents are read with: its `[extract]`,
    /// run over each inline document alone when the recipe carries them
    /// ([`crate::acquirers::inline::InlineExtractor`]).
    pub(crate) fn recipe_extractor(&self, recipe: &Recipe) -> Result<Box<dyn Extractor>> {
        let inner = self.make_extractor(&recipe.extract, &recipe.corpus.id)?;
        Ok(match recipe.acquire {
            AcquirerConfig::Inline => Box::new(crate::acquirers::inline::InlineExtractor::new(
                inner, recipe,
            )),
            _ => inner,
        })
    }

    pub(crate) fn make_extractor(
        &self,
        config: &ExtractorConfig,
        // Campaign cut, named (module note): the id names the asset store
        // and atlas sidecar dirs upstream's DescribedAsset/Email arms
        // build under; both are the cut described-asset vertical.
        _corpus_id: &str,
    ) -> Result<Box<dyn Extractor>> {
        Ok(match config {
            ExtractorConfig::MediawikiXml {
                namespace_filter,
                skip_redirects,
                decompress,
            } => Box::new(extractors::xml::MediawikiExtractor {
                namespace_filter: namespace_filter.clone(),
                skip_redirects: *skip_redirects,
                decompress: decompress.clone(),
            }),
            ExtractorConfig::StackExchangeXml {
                min_score,
                mode,
                max_answers_per_question,
                min_answer_length,
                exclude_closed,
                tag_filter,
            } => Box::new(extractors::xml::StackExchangeExtractor {
                min_score: *min_score,
                mode: *mode,
                max_answers_per_question: *max_answers_per_question,
                min_answer_length: *min_answer_length,
                exclude_closed: *exclude_closed,
                tag_filter: tag_filter.clone(),
            }),
            ExtractorConfig::Jsonl {
                content_field,
                content_template,
                content_tokens,
                token_labels,
                title_field,
                filter,
                decompress,
                joins,
            } => {
                if content_tokens.is_some()
                    && (content_field.is_some() || content_template.is_some())
                {
                    return Err(Error::Recipe(
                        "`[extract] type = \"jsonl\"`: content_tokens is the text, so set it \
                         without content_field or content_template"
                            .into(),
                    ));
                }
                if token_labels.is_some() && content_tokens.is_none() {
                    return Err(Error::Recipe(
                        "`[extract] type = \"jsonl\"`: token_labels labels the tokens \
                         content_tokens names; set content_tokens"
                            .into(),
                    ));
                }
                let (content_field, content_template) = extractors::template::text_source(
                    "jsonl",
                    "content_field",
                    content_field.as_deref(),
                    content_template.as_deref(),
                    false,
                )?;
                Box::new(extractors::json::JsonlExtractor {
                    content_field,
                    content_template,
                    content_tokens: content_tokens.clone(),
                    token_labels: token_labels.clone(),
                    joins: joins.clone(),
                    title_field: title_field.clone(),
                    filter: filter.clone(),
                    decompress: decompress.clone(),
                })
            }
            ExtractorConfig::Json {
                document_path,
                documents,
                ..
            } if !documents.is_empty() => {
                if !document_path.is_empty() {
                    return Err(Error::Recipe(
                        "`[extract] type = \"json\"` sets document_path and [[extract.documents]]: set one, not both".into(),
                    ));
                }
                let mut kinds = Vec::with_capacity(documents.len());
                for d in documents {
                    let (content_field, content_template) = extractors::template::text_source(
                        "json",
                        "content_field",
                        d.content_field.as_deref(),
                        d.content_template.as_deref(),
                        true,
                    )?;
                    kinds.push(extractors::json_kinds::KindMapping {
                        kind: d.kind.clone(),
                        document_path: d.document_path.clone(),
                        each: d.each.clone(),
                        content_field,
                        content_template,
                        title_field: d.title_field.clone(),
                        url_field: d.url_field.clone(),
                        id_field: d.id_field.clone(),
                        fields: d.fields.clone(),
                    });
                }
                Box::new(extractors::json_kinds::JsonKindsExtractor { kinds })
            }
            ExtractorConfig::Json {
                document_path,
                content_field,
                content_template,
                title_field,
                url_field,
                id_field,
                ..
            } => {
                if document_path.is_empty() {
                    return Err(Error::Recipe(
                        "`[extract] type = \"json\"` needs document_path or [[extract.documents]]"
                            .into(),
                    ));
                }
                let (content_field, content_template) = extractors::template::text_source(
                    "json",
                    "content_field",
                    content_field.as_deref(),
                    content_template.as_deref(),
                    true,
                )?;
                Box::new(extractors::json_api::JsonApiExtractor {
                    document_path: document_path.clone(),
                    content_field: content_field.unwrap_or_default(),
                    content_template,
                    title_field: title_field.clone(),
                    url_field: url_field.clone(),
                    id_field: id_field.clone(),
                })
            }
            ExtractorConfig::TabularAtoms { .. } => {
                // Campaign cut, named (module note): the family's output
                // is the enrichment::atlas atoms vocabulary — lift-reader.
                return Err(Error::Recipe(format!(
                    "`[extract] type = {}` lands with lift-reader (the \
                     enrichment::atlas atoms are its output; \
                     docs/LIVE_INVENTORY.md)",
                    source_type_name(config)
                )));
            }
            ExtractorConfig::Html {
                content_selector,
                title_selector,
            } => Box::new(extractors::html::HtmlExtractor {
                content_selector: content_selector.clone(),
                title_selector: title_selector.clone(),
                label: String::new(),
            }),
            ExtractorConfig::HtmlSections {
                sections,
                fallback,
                title_selector: _title_selector,
            } => {
                // Recipe-level regex validation happens up front in
                // `sovereign recipe validate` (Phase 4a); reaching
                // this arm with a bad regex means the recipe was
                // installed without validation. Panic with the
                // section name so the operator sees the actual
                // pattern that's broken.
                Box::new(
                    extractors::html_sections::HtmlSectionsExtractor::new(
                        sections,
                        fallback.clone(),
                    )
                    .map_err(|e| {
                        Error::Recipe(format!("html_sections recipe failed to construct: {e}"))
                    })?,
                )
            }
            ExtractorConfig::Csv {
                content_column,
                content_template,
                title_column,
                delimiter,
            } => {
                let (content_column, content_template) = extractors::template::text_source(
                    "csv",
                    "content_column",
                    content_column.as_deref(),
                    content_template.as_deref(),
                    true,
                )?;
                Box::new(extractors::csv::CsvExtractor {
                    content_column: content_column.unwrap_or_default(),
                    content_template,
                    title_column: title_column.clone(),
                    delimiter: delimiter.map(|c| c as u8),
                })
            }
            ExtractorConfig::GutenbergCatalog {} => {
                Box::new(extractors::gutenberg_catalog::GutenbergCatalogExtractor)
            }
            ExtractorConfig::WikipediaCatalog {} => {
                Box::new(extractors::wikipedia_catalog::WikipediaCatalogExtractor)
            }
            ExtractorConfig::WikipediaApiArticle {} => {
                Box::new(extractors::wikipedia_api_article::WikipediaApiArticleExtractor::default())
            }
            ExtractorConfig::Parquet {
                content_column,
                content_template,
                explode,
                parent_content_column,
                label_column,
                url_column,
                content_transform,
            } => {
                if parent_content_column.is_some() && explode.is_none() {
                    return Err(Error::Recipe(
                        "`[extract] type = \"parquet\"`: parent_content_column is the text of \
                         an exploded row's own document; set explode"
                            .into(),
                    ));
                }
                let (content_column, content_template) = extractors::template::text_source(
                    "parquet",
                    "content_column",
                    content_column.as_deref(),
                    content_template.as_deref(),
                    true,
                )?;
                if content_template.is_some() && content_transform.is_some() {
                    return Err(Error::Recipe(
                        "`[extract] type = \"parquet\"`: content_transform applies to \
                         content_column, and content_template is set"
                            .into(),
                    ));
                }
                Box::new(extractors::parquet::ParquetExtractor {
                    content_column: content_column.unwrap_or_default(),
                    content_template,
                    explode: explode.clone(),
                    parent_content_column: parent_content_column.clone(),
                    label_column: label_column.clone(),
                    url_column: url_column.clone(),
                    content_transform: content_transform.clone(),
                })
            }
            ExtractorConfig::Plaintext {
                title_pattern,
                strip_boilerplate,
            } => Box::new(extractors::plaintext::PlaintextExtractor {
                title_pattern: title_pattern.clone(),
                strip_boilerplate: strip_boilerplate.clone(),
            }),
            ExtractorConfig::WikipediaStructured {
                title_column,
                url_column,
                controversy_patterns,
                factual_patterns,
                ..
            } => Box::new(
                extractors::wikipedia_structured::WikipediaStructuredExtractor {
                    title_column: title_column.clone(),
                    url_column: url_column.clone(),
                    controversy_patterns: controversy_patterns.clone(),
                    factual_patterns: factual_patterns.clone(),
                },
            ),
            ExtractorConfig::WikipediaJsonl {
                controversy_patterns,
                factual_patterns,
                article_range,
                shard_indices,
            } => Box::new(extractors::wikipedia_jsonl::WikipediaJsonlExtractor {
                controversy_patterns: controversy_patterns.clone(),
                factual_patterns: factual_patterns.clone(),
                article_range: *article_range,
                shard_indices: shard_indices.clone(),
            }),
            // Lifted 2026-11-07 behind the `code` feature (upstream's
            // `treesitter` arm), C and C++ added; operator, OPEN_LAYERS §10.1.
            #[cfg(feature = "code")]
            ExtractorConfig::Code {
                context_lines,
                max_lines_per_chunk,
            } => Box::new(extractors::code::CodeExtractor {
                context_lines: *context_lines,
                max_lines_per_chunk: *max_lines_per_chunk,
            }),
            #[cfg(not(feature = "code"))]
            ExtractorConfig::Code { .. } => {
                // Upstream panicked here without its feature; this refuses
                // at recipe-dispatch time, naming the feature.
                return Err(Error::Recipe(format!(
                    "`[extract] type = {}` needs corpus-engine built with the \
                     `code` feature (ceek-enrich enables it)",
                    source_type_name(config)
                )));
            }
            ExtractorConfig::Markdown {} => {
                Box::new(extractors::markdown::MarkdownExtractor::new())
            }
            // Recipe-format Addition (2026-12-20): each file of a folder to
            // the reader for its kind. The host's `pdf` reader is looked up
            // here and may be absent: a `.pdf` file is then counted as not
            // read, saying so, and the folder's other files are still read.
            ExtractorConfig::Files {} => Box::new(extractors::files::FilesExtractor {
                pdf: self.custom_extractor(extractors::files::PDF_KIND),
                media: self.custom_extractor(extractors::files::MEDIA_KIND),
            }),
            ExtractorConfig::AlignmentWorkspace {} => {
                Box::new(extractors::alignment_workspace::AlignmentWorkspaceExtractor)
            }
            ExtractorConfig::AnthropicExport {} => {
                Box::new(extractors::anthropic_export::AnthropicExportExtractor)
            }
            ExtractorConfig::ChatgptExport {} => {
                Box::new(extractors::chatgpt_export::ChatgptExportExtractor)
            }
            ExtractorConfig::XmlSections {
                element,
                title_attr,
            } => Box::new(extractors::xml_sections::XmlSectionsExtractor {
                element: element.clone(),
                title_attr: title_attr.clone(),
            }),
            ExtractorConfig::Custom {
                kind,
                extension,
                params: _params,
            } => {
                let registered = self.custom_extractor(kind).ok_or_else(|| {
                    Error::Recipe(format!(
                        "No custom extractor registered for kind '{kind}'. \
                         Call CorpusEngine::register_extractor before ingest \
                         (sovereign-tools registers \"pdf\" at daemon startup; \
                         bare-CLI flows need to register it explicitly)."
                    ))
                })?;
                Box::new(extractors::custom_file::CustomFileExtractor {
                    extension: extension.clone(),
                    kind: kind.clone(),
                    extractor: registered,
                })
            }
            ExtractorConfig::DescribedAsset { .. } => {
                // Campaign cut, named (module note): the described-asset
                // vertical — asset_store is on the LIVE_INVENTORY drop
                // list and the dispatcher's sidecars reach
                // enrichment::atlas (lift-reader).
                return Err(Error::Recipe(format!(
                    "`[extract] type = {}` is the described-asset vertical, \
                     not lifted: the asset store is dropped \
                     (docs/LIVE_INVENTORY.md) and its sidecars reach the \
                     enrichment::atlas atoms (lift-reader)",
                    source_type_name(config)
                )));
            }
            ExtractorConfig::Email {
                max_body_bytes,
                max_attachment_bytes: _max_attachment_bytes,
            } => {
                // Campaign cut, named (module note): upstream also builds
                // an `EmailAssetDispatch` (store + sub-extractor registry
                // + the two atlas sidecars) beside the config — the
                // described-asset vertical, not lifted. The extractor
                // constructs config-only; every attachment takes the
                // undispached descriptor (see email_rfc5322.rs).
                Box::new(extractors::email_rfc5322::EmailExtractor::new(
                    extractors::email_rfc5322::EmailExtractorConfig {
                        max_body_bytes: *max_body_bytes,
                        max_attachment_bytes: *_max_attachment_bytes,
                    },
                ))
            }
        })
    }

    pub(crate) fn make_chunker(&self, config: &ChunkerConfig) -> Result<Box<dyn Chunker>> {
        Ok(match config {
            ChunkerConfig::Paragraph {
                max_chars,
                overlap_chars,
            } => Box::new(chunkers::paragraph::ParagraphChunker {
                max_chars: *max_chars,
                overlap_chars: *overlap_chars,
            }),
            ChunkerConfig::Sentence { max_chars } => {
                Box::new(chunkers::sentence::SentenceChunker {
                    max_chars: *max_chars,
                })
            }
            ChunkerConfig::Fixed {
                max_chars,
                overlap_chars,
            } => Box::new(chunkers::fixed::FixedChunker {
                max_chars: *max_chars,
                overlap_chars: *overlap_chars,
            }),
            ChunkerConfig::Semantic { .. } => {
                // Campaign cut, named: the semantic/threaded/portal chunkers
                // are pass packs, not core (LIVE_INVENTORY "Chunkers"); the
                // arm lands beside its chunker.
                return Err(Error::Recipe(
                    "`[chunk] type = semantic` is a pass pack, not in this \
                     build (docs/LIVE_INVENTORY.md Chunkers)"
                        .into(),
                ));
            }
            ChunkerConfig::Passthrough => Box::new(chunkers::passthrough::PassthroughChunker),
            ChunkerConfig::PortalEventBullet { .. } | ChunkerConfig::ThreadedTurns => {
                // Campaign cut, named: pass packs (see above).
                return Err(Error::Recipe(format!(
                    "`[chunk] type = {}` is a pass pack, not in this build \
                     (docs/LIVE_INVENTORY.md Chunkers)",
                    source_type_name(config)
                )));
            }
        })
    }
}

/// Render `{name}` placeholders in a recipe-supplied template string
/// against the recipe's install-time resolved parameters (the same
/// contract for `bulk_download` URLs and `local_file` paths). A recipe
/// with no parameters passes its strings through untouched.
pub(super) fn render_against_parameters(template: &str, recipe: &Recipe) -> Result<String> {
    let bindings: std::collections::BTreeMap<String, String> = recipe
        .resolved_parameters
        .values
        .iter()
        .map(|(k, v)| (k.clone(), v.as_interpolation()))
        .collect();
    crate::acquirers::http_api::template::render_template(template, "", &bindings)
}

/// Render `{name}` placeholders inside every string in a custom
/// acquirer's `params` blob. Walks objects and arrays so a nested
/// config (`{"query": {"ticker": "{ticker}"}}`) is covered; non-string
/// scalars pass through untouched. Object KEYS are deliberately left
/// alone — a key is schema, not user data, and rendering it would let
/// an install-time value rename a config field.
fn render_json_against_parameters(
    params: &serde_json::Value,
    recipe: &Recipe,
) -> Result<serde_json::Value> {
    Ok(match params {
        serde_json::Value::String(s) => {
            serde_json::Value::String(render_against_parameters(s, recipe)?)
        }
        serde_json::Value::Array(items) => serde_json::Value::Array(
            items
                .iter()
                .map(|v| render_json_against_parameters(v, recipe))
                .collect::<Result<Vec<_>>>()?,
        ),
        serde_json::Value::Object(map) => serde_json::Value::Object(
            map.iter()
                .map(|(k, v)| Ok((k.clone(), render_json_against_parameters(v, recipe)?)))
                .collect::<Result<serde_json::Map<_, _>>>()?,
        ),
        other => other.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recipe_with_path_param() -> Recipe {
        let toml = r#"
[corpus]
id = "t"
name = "t"

[parameters.path]
type = "string"
required = true
description = "mailbox path"

[acquire]
type = "local_file"
path = "{path}"

[extract]
type = "email"

[chunk]
type = "paragraph"
"#;
        Recipe::from_toml(toml).expect("test recipe parses")
    }

    #[test]
    fn local_file_path_interpolates_resolved_parameters() {
        let recipe = recipe_with_path_param();
        let mut provided = std::collections::BTreeMap::new();
        provided.insert(
            "path".to_string(),
            toml::Value::String("/tmp/mailbox".to_string()),
        );
        let resolved = recipe
            .resolve_parameters(&provided)
            .expect("path parameter resolves");
        let recipe = recipe.with_resolved_parameters(resolved);
        let rendered = render_against_parameters("{path}", &recipe).expect("renders");
        assert_eq!(rendered, "/tmp/mailbox");
    }

    #[test]
    fn literal_paths_pass_through_untouched() {
        let recipe = recipe_with_path_param();
        // No resolved parameters installed — a literal path must survive.
        let rendered = render_against_parameters("~/.svrnmesh/corpora-staging/enron", &recipe)
            .expect("literal renders");
        assert_eq!(rendered, "~/.svrnmesh/corpora-staging/enron");
    }

    fn recipe_with_custom_acquirer() -> Recipe {
        let toml = r#"
[corpus]
id = "t"
name = "t"

[parameters.ticker]
type = "string"
required = true
description = "issuer ticker"

[acquire]
type = "custom"
kind = "sec_edgar"
params = { ticker = "{ticker}", nested = { echo = "{ticker}" }, forms = ["10-K", "{ticker}"], rate = 10 }

[extract]
type = "plaintext"

[chunk]
type = "paragraph"
"#;
        Recipe::from_toml(toml).expect("test recipe parses")
    }

    /// The G1 defect, named by its failing input: with `ticker = AAPL`
    /// supplied at install time, a `custom` acquirer used to receive the
    /// literal string `"{ticker}"` because the `Custom` arm passed
    /// `params.clone()` straight through while `bulk_download` /
    /// `local_file` / `http_api` all interpolated. SCHEMA.md documents
    /// the contract on the whole `[acquire]` block, so the code
    /// contradicted its own schema reference.
    #[test]
    fn custom_acquirer_params_interpolate_resolved_parameters() {
        let recipe = recipe_with_custom_acquirer();
        let mut provided = std::collections::BTreeMap::new();
        provided.insert(
            "ticker".to_string(),
            toml::Value::String("AAPL".to_string()),
        );
        let resolved = recipe
            .resolve_parameters(&provided)
            .expect("ticker parameter resolves");
        let recipe = recipe.with_resolved_parameters(resolved);
        let AcquirerConfig::Custom { params, .. } = &recipe.acquire else {
            panic!("expected a custom acquirer");
        };

        let rendered = render_json_against_parameters(params, &recipe).expect("renders");

        assert_eq!(rendered["ticker"], serde_json::json!("AAPL"));
        // Nested objects and arrays are walked, not just top-level strings.
        assert_eq!(rendered["nested"]["echo"], serde_json::json!("AAPL"));
        assert_eq!(rendered["forms"], serde_json::json!(["10-K", "AAPL"]));
        // Non-string scalars survive as their own type — rendering must
        // not stringify an integer knob on the way through.
        assert_eq!(rendered["rate"], serde_json::json!(10));
    }

    /// A custom acquirer in a recipe that declares no parameters must be
    /// byte-identical after rendering: the fix is a no-op for every
    /// custom acquirer shipped before it (e.g. `KnowledgeView`'s
    /// `sqlite`), whose params contain no `{name}` placeholders.
    #[test]
    fn custom_acquirer_params_without_placeholders_pass_through_untouched() {
        let toml = r#"
[corpus]
id = "t"
name = "t"

[acquire]
type = "custom"
kind = "sqlite"
params = { db_path = "~/.svrnmesh/sovereign.db", table = "notes", limit = 500 }

[extract]
type = "plaintext"

[chunk]
type = "paragraph"
"#;
        let recipe = Recipe::from_toml(toml).expect("test recipe parses");
        let AcquirerConfig::Custom { params, .. } = &recipe.acquire else {
            panic!("expected a custom acquirer");
        };
        let rendered = render_json_against_parameters(params, &recipe).expect("renders");
        assert_eq!(&rendered, params);
    }

    fn mock_embed_fn() -> crate::types::EmbedFn {
        std::sync::Arc::new(|_text: &str| Box::pin(async { Ok(vec![0.1_f32; 4]) }))
    }

    /// The G1 gate at the DISPATCH arm, not just the helper: register a
    /// real custom acquirer and assert it receives `AAPL`, not the
    /// literal `{ticker}`.
    ///
    /// Failing input, watched before the fix: with the arm as
    /// `(acquirer)(params.clone(), …)` this asserts
    /// `"{ticker}" == "AAPL"` and fails. That is the whole defect —
    /// a `custom` acquirer could never see an install-time value.
    #[tokio::test]
    async fn custom_acquirer_receives_interpolated_params_through_dispatch() {
        let dir = tempfile::tempdir().expect("tempdir");
        let engine = CorpusEngine::new(
            dir.path().join("recipes"),
            dir.path().join("indexes"),
            mock_embed_fn(),
        );

        let seen = std::sync::Arc::new(std::sync::Mutex::new(None::<serde_json::Value>));
        let seen_for_acquirer = std::sync::Arc::clone(&seen);
        // Same shape as the shipped `sqlite` registration
        // (knowledge_view/acquirers/sqlite.rs:121) — the explicit
        // `CustomAcquirerFn` binding is what drives the unsize coercion
        // on the boxed future.
        let acquirer: crate::engine::CustomAcquirerFn =
            std::sync::Arc::new(move |params: serde_json::Value, download_dir: PathBuf| {
                let seen = std::sync::Arc::clone(&seen_for_acquirer);
                Box::pin(async move {
                    *seen.lock().expect("lock") = Some(params);
                    Ok(download_dir)
                })
            });
        engine.register_acquirer("sec_edgar", acquirer);

        let recipe = recipe_with_custom_acquirer();
        let mut provided = std::collections::BTreeMap::new();
        provided.insert(
            "ticker".to_string(),
            toml::Value::String("AAPL".to_string()),
        );
        let resolved = recipe
            .resolve_parameters(&provided)
            .expect("ticker parameter resolves");
        let recipe = recipe.with_resolved_parameters(resolved);

        let download_dir = dir.path().join("dl");
        std::fs::create_dir_all(&download_dir).expect("mkdir");
        engine
            .acquire_source(&recipe, &download_dir, &None)
            .await
            .expect("custom acquirer dispatch succeeds");

        let got = seen.lock().expect("lock").clone().expect("acquirer ran");
        assert_eq!(
            got["ticker"],
            serde_json::json!("AAPL"),
            "custom acquirer must receive the resolved parameter, not the literal placeholder",
        );
    }

    fn engine() -> CorpusEngine {
        let embed: crate::EmbedFn = std::sync::Arc::new(|_| Box::pin(async { Ok(Vec::new()) }));
        CorpusEngine::new(
            PathBuf::from("/tmp/corpus-engine-recipes"),
            PathBuf::from("/tmp/corpus-engine-indexes"),
            embed,
        )
    }

    // The cut family here was `code` until 2026-11-07, when the code route
    // was lifted (lane B); `tabular_atoms` is still cut.
    #[test]
    fn a_cut_extractor_refuses_with_its_reason() {
        let config: ExtractorConfig =
            toml::from_str("type = \"tabular_atoms\"\nid_column = \"id\"").unwrap();
        let error = match engine().make_extractor(&config, "corpus") {
            Ok(_) => panic!("the tabular_atoms extractor is cut; it must refuse"),
            Err(error) => error,
        };
        let message = error.to_string();
        assert!(message.contains("lift-reader"), "{message}");
    }

    /// Without the `code` feature a code recipe is refused, naming it.
    #[cfg(not(feature = "code"))]
    #[test]
    fn the_code_extractor_without_its_feature_refuses_naming_it() {
        let error = match engine().make_extractor(
            &ExtractorConfig::Code {
                context_lines: 0,
                max_lines_per_chunk: 0,
            },
            "corpus",
        ) {
            Ok(_) => panic!("built without `code`, it must refuse"),
            Err(error) => error,
        };
        assert!(error.to_string().contains("`code` feature"), "{error}");
    }

    #[test]
    fn a_cut_chunker_refuses_with_its_reason() {
        let error = match engine().make_chunker(&ChunkerConfig::Semantic { max_chars: 100 }) {
            Ok(_) => panic!("the semantic chunker is a pass pack; it must refuse"),
            Err(error) => error,
        };
        let message = error.to_string();
        assert!(message.contains("pass pack"), "{message}");
    }
}
