// SPDX-License-Identifier: AGPL-3.0-or-later
//! What `ingest` would refuse before it reads a document, asked without
//! reading one (recipe hardening, 2026-11-07, RECIPES.md gap 2). `ceek-enrich
//! validate` had passed eight recipes `install` refused: the cut `code` and
//! `tabular_atoms` extractors, an unregistered `pdf`, a nested content
//! column, a parameter. Each check here is the step the ingest runs, not a
//! second spelling of it: the extractor, chunker and filter factories, the
//! acquirer's constructor, and for a local source the zip, columns and
//! headers its extractor opens with.

use std::path::Path;

use super::CorpusEngine;
use crate::acquirers::http_api::template::for_each_bindings;
use crate::acquirers::http_api::HttpApiAcquirer;
use crate::filters::build_filter_pipeline;
use crate::recipe::{AcquirerConfig, ExtractorConfig, Recipe};

impl CorpusEngine {
    /// Each refusal `ingest` of `recipe` would make before its first
    /// document, as the ingest words it. Empty when none. The recipe's
    /// parameters are read as resolved on it.
    pub fn refusals(&self, recipe: &Recipe) -> Vec<String> {
        let mut out = Vec::new();
        if let Err(e) = self.recipe_extractor(recipe) {
            out.push(e.to_string());
        }
        if let Err(e) = self.make_chunker(&recipe.chunk) {
            out.push(e.to_string());
        }
        if let Err(e) = build_filter_pipeline(
            &recipe.filters,
            recipe.filter_mode.mode,
            Some(self.recipes_dir.as_path()),
        ) {
            out.push(e.to_string());
        }
        match &recipe.acquire {
            AcquirerConfig::WebCrawl { .. } => {
                out.push("Web crawl acquirer not yet implemented".into());
            }
            AcquirerConfig::Custom { kind, .. } if self.custom_acquirer(kind).is_none() => {
                out.push(format!(
                    "No custom acquirer registered for kind '{kind}'; this host registers none"
                ));
            }
            AcquirerConfig::HttpApi {
                base_url,
                requests,
                pagination,
                follow,
                rate_limit_per_second,
                user_agent,
                headers,
                ..
            } => {
                if let Err(e) = HttpApiAcquirer::new(
                    base_url.clone(),
                    requests.clone(),
                    pagination.clone(),
                    follow.clone(),
                    *rate_limit_per_second,
                    user_agent.clone(),
                    headers.clone(),
                    recipe.resolved_parameters.clone(),
                ) {
                    out.push(recipe.resolved_parameters.redact(&e.to_string()));
                }
                for template in requests {
                    if let Err(e) =
                        for_each_bindings(&template.for_each, &recipe.resolved_parameters)
                    {
                        out.push(e.to_string());
                    }
                }
            }
            AcquirerConfig::LocalFile {
                path,
                member,
                sha256,
                ..
            } => {
                match super::ingest_factories::render_against_parameters(path, recipe) {
                    Ok(rendered) => {
                        let path = crate::acquirers::local_file::LocalFileAcquirer::new(&rendered)
                            .acquire();
                        // A pinned file that is not the one pinned (fourth batch).
                        if let (Ok(p), Some(pin)) = (&path, sha256) {
                            if let Err(e) = crate::pinned::verify(p, pin, "[acquire] local_file") {
                                out.push(e.to_string());
                            }
                        }
                        match path {
                            Ok(path) => local_source(
                                &path,
                                member.as_deref(),
                                crate::extractors::zip_member::members_of(&recipe.acquire),
                                &recipe.extract,
                                &mut out,
                            ),
                            Err(e) => out.push(e.to_string()),
                        }
                    }
                    Err(e) => out.push(e.to_string()),
                }
            }
            _ => {}
        }
        if let Some(records) = &recipe.records {
            if let Err(e) = crate::records::check(records) {
                out.push(e.to_string());
            }
            // Each table's local file: there, the one pinned, and holding
            // the columns named (fourth batch).
            out.extend(crate::records::check_tables(records));
        }
        if let AcquirerConfig::BulkDownload {
            sha256: Some(pin),
            urls,
            ..
        } = &recipe.acquire
        {
            if let Err(e) = crate::pinned::check_form(pin, "[acquire] bulk_download") {
                out.push(e.to_string());
            }
            if urls.is_some() {
                out.push(
                    "bulk_download: sha256 pins the one file `url` downloads, not `urls`".into(),
                );
            }
        }
        if let Err(e) = crate::extractors::zip_member::check_selection(&recipe.acquire) {
            out.push(e.to_string());
        }
        out
    }
}

/// The opening checks an extractor makes of a local source: a zip it would
/// read through, or the member `[acquire] member` names; the parquet columns,
/// explode column and template fields, and CSV headers it names; the first
/// records of a jsonl file whose content field is never a string.
fn local_source(
    path: &Path,
    member: Option<&str>,
    members: Option<&[String]>,
    extract: &ExtractorConfig,
    out: &mut Vec<String>,
) {
    use crate::extractors::template::ContentTemplate;
    // A join's file: beside the source, or a member of its zip (third batch).
    if let ExtractorConfig::Jsonl { joins, .. } = extract {
        for join in joins {
            if let Err(e) = crate::extractors::zip_member::check_sidecar(path, &join.file) {
                out.push(e.to_string());
            }
        }
    }
    if let Some(members) = members.filter(|_| member.is_none()) {
        let first = members.first().map(String::as_str);
        match crate::extractors::zip_member::reads_through(extract, first) {
            Err(e) => out.push(e.to_string()),
            Ok(true) => {
                if let Err(e) = crate::extractors::zip_member::check_members(path, members) {
                    out.push(e.to_string());
                }
            }
            Ok(false) => {}
        }
        // The members are read once install unpacks them.
        return;
    }
    match crate::extractors::zip_member::reads_through(extract, member) {
        Err(e) => {
            out.push(e.to_string());
            return;
        }
        Ok(true) => match crate::extractors::zip_member::check(path, member) {
            Err(e) => {
                out.push(e.to_string());
                return;
            }
            // The member is read once install unpacks it; its columns and
            // records are not read through the zip here.
            Ok(true) => return,
            Ok(false) => {}
        },
        Ok(false) => {}
    }
    // A template that does not parse is the extractor factory's refusal,
    // already made; here it only names the fields to look for.
    let template = |t: &Option<String>| t.as_deref().and_then(|t| ContentTemplate::parse(t).ok());
    let result = match extract {
        ExtractorConfig::Parquet {
            content_column,
            content_template,
            explode,
            parent_content_column,
            label_column,
            url_column,
            ..
        } if content_column.is_some() != content_template.is_some() => {
            crate::extractors::parquet::check_columns(
                path,
                content_column.as_deref().unwrap_or_default(),
                template(content_template).as_ref(),
                explode.as_deref(),
                parent_content_column.as_deref(),
                label_column.as_deref(),
                url_column.as_deref(),
            )
        }
        ExtractorConfig::Csv {
            content_column,
            content_template,
            delimiter,
            ..
        } if path.is_file() => match (content_column, template(content_template)) {
            (Some(column), None) => {
                crate::extractors::csv::check_columns(path, column, delimiter.map(|d| d as u8))
            }
            (None, Some(t)) => {
                crate::extractors::csv::check_template_columns(path, &t, delimiter.map(|d| d as u8))
            }
            _ => Ok(()),
        },
        ExtractorConfig::Jsonl {
            content_field: Some(field),
            content_template: None,
            ..
        } if field != "abstract_inverted_index" => {
            crate::extractors::json::check_first_records(path, field)
        }
        _ => Ok(()),
    };
    if let Err(e) = result {
        out.push(e.to_string());
    }
}
