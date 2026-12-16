// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/corpus-engine/src/acquirers/http_api/mod.rs@4b029d3d0
//! Generic HTTP API acquirer.
//!
//! Replaces the never-implemented `api_paginated` stub with a real
//! recipe-author-friendly surface: parameterised URL templates,
//! pagination strategies (offset / cursor / next-URL / page-number),
//! JSONPath document-URL follow, rate limiting, custom headers /
//! User-Agent. Combined with `[recipe.parameters]` and
//! [`Recipe::resolve_parameters`](crate::recipe::Recipe::resolve_parameters),
//! a domain expert can author a working recipe for SEC EDGAR /
//! CourtListener / OpenAlex / PubMed / etc. without touching Rust.
//!
//! ## On-disk layout
//!
//! ```text
//! <download_dir>/<corpus_id>/
//! ├── docs/
//! │   ├── <sha256-of-url-1>.html      ← when [acquire.follow] is set
//! │   ├── <sha256-of-url-2>.html
//! │   └── ...
//! └── _progress.json                   ← resume bookkeeping
//! ```
//!
//! When `[acquire.follow]` is absent, the per-page response itself
//! is persisted under `docs/<sha-of-page-url>.json` so the
//! extractor (typically `jsonl` or `json`) can stream it.
//!
//! ## Resume
//!
//! `_progress.json` records the URLs of completed pages and
//! documents. A re-run with the same parameters short-circuits
//! anything already on disk, so a crashed ingest can be resumed
//! without re-hitting the upstream API for work that's already done.
//!
//! ## Concurrency
//!
//! Pagination is sequential per (template × for_each binding) so we
//! observe the cursor / offset state in order. Document follow is
//! bounded-concurrent within a single page response — see
//! [`FollowConfig::max_concurrency`](crate::recipe::FollowConfig).

// Operator Additions, 2026-11-07, third batch: a daily request budget and
// `[[acquire.link]]` (docs/OPEN_LAYERS.md §10.1).
mod budget;
pub mod follow;
mod link;
mod nested;
pub mod pagination;
pub mod rate_limit;
// Recipe hardening (2026-11-07): retry, Retry-After, the Link-header check.
mod retry;
pub mod template;
// Campaign re-home (lift-source): upstream reaches the substitution half
// through the sovereign-contracts leaf (`sovereign_contracts::recipe::
// url_template`), which is not a campaign crate; the module landed beside
// its wrapper at `template` — see url_template.rs's own note.
mod url_template;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use futures::stream::{self, StreamExt};
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::progress::{IngestProgress, ProgressCallback};
use crate::recipe::{
    FollowConfig, HttpMethod, LinkConfig, NestedConfig, PaginationStrategy, RequestTemplate,
    ResolvedParameters,
};

use self::follow::{document_path, extract_document_urls, fetch_document};
use self::pagination::{body_cursor_next, next_page, NextPage, PaginationState};
use self::rate_limit::TokenBucket;
use self::template::{for_each_bindings, render_template};

/// HTTP API acquirer instance. Configured per ingest via the
/// recipe's `[acquire]` block.
pub struct HttpApiAcquirer {
    base_url: String,
    requests: Vec<RequestTemplate>,
    pagination: Option<PaginationStrategy>,
    follow: Option<FollowConfig>,
    rate_limiter: TokenBucket,
    client: reqwest::Client,
    parameters: ResolvedParameters,
    /// Headers whose value contains a `{name}` placeholder. The name
    /// is validated at construction time (so a typo fails fast) but
    /// the value template is interpolated per-request via
    /// [`render_request_headers`](Self::render_request_headers) so
    /// the final string can vary by `for_each` binding. Static
    /// headers (no placeholder) are baked into the client's
    /// `default_headers` instead.
    templated_headers: Vec<(reqwest::header::HeaderName, String)>,
    /// `[[acquire.link]]`, in order (operator Addition, 2026-11-07).
    links: Vec<LinkConfig>,
    /// `[[acquire.nested]]`, in order (operator Addition, 2026-11-07).
    nested: Vec<NestedConfig>,
    /// `daily_request_budget` (operator Addition, 2026-11-07), and the
    /// budget it opens on `acquire` beside the journal.
    budget_limit: Option<u32>,
    budget: std::sync::Mutex<Option<std::sync::Arc<budget::Budget>>>,
    /// `timeout_secs` (operator Addition, 2026-11-07), set per request;
    /// the client's own is upstream's 60 s.
    timeout: Option<Duration>,
}

impl HttpApiAcquirer {
    /// `[[acquire.link]]`: related resources copied onto each record.
    pub fn with_links(mut self, links: Vec<LinkConfig>) -> Self {
        self.links = links;
        self
    }

    /// `[[acquire.nested]]`: nested connections paged to their end.
    pub fn with_nested(mut self, nested: Vec<NestedConfig>) -> Self {
        self.nested = nested;
        self
    }

    /// `daily_request_budget`: the most requests in any 24 hours.
    pub fn with_daily_request_budget(mut self, limit: Option<u32>) -> Self {
        self.budget_limit = limit;
        self
    }

    /// `timeout_secs`: how long one request may take.
    pub fn with_timeout_secs(mut self, secs: Option<u64>) -> Self {
        self.timeout = secs.map(Duration::from_secs);
        self
    }

    /// Take one request from the budget, if the recipe set one.
    fn spend(&self) -> Result<()> {
        let budget = self.budget.lock().ok().and_then(|b| b.clone());
        match budget {
            Some(b) => b.take(chrono::Utc::now().timestamp()),
            None => Ok(()),
        }
    }

    /// Construct from a fully-typed `[acquire]` block plus the
    /// resolved parameter values.
    pub fn new(
        base_url: String,
        requests: Vec<RequestTemplate>,
        pagination: Option<PaginationStrategy>,
        follow: Option<FollowConfig>,
        rate_limit_per_second: Option<f32>,
        user_agent: Option<String>,
        headers: Option<BTreeMap<String, String>>,
        parameters: ResolvedParameters,
    ) -> Result<Self> {
        if requests.is_empty() {
            return Err(Error::Recipe(
                "http_api acquirer requires at least one [[acquire.requests]] entry".into(),
            ));
        }

        // Build the HTTP client with the recipe-supplied UA and
        // any default headers that don't depend on parameters.
        // Templated headers are interpolated per-request later.
        let ua = user_agent.unwrap_or_else(|| {
            "CorpusEngine/0.1 (+https://sovereign.dev/corpus-engine)".to_string()
        });
        let mut client_builder = reqwest::Client::builder()
            .user_agent(ua)
            .timeout(Duration::from_secs(60));

        // Headers split into:
        //   - static (no `{...}` placeholder) → client default_headers
        //   - templated → kept on Self, interpolated per-request
        //     against the active for_each binding so values that
        //     reference parameters (e.g. `{api_token}`) actually
        //     reach the wire. The header *name* is validated now so
        //     a typo fails at construction, not at first request.
        let mut templated_headers: Vec<(reqwest::header::HeaderName, String)> = Vec::new();
        if let Some(headers) = &headers {
            let mut default_headers = reqwest::header::HeaderMap::new();
            for (k, v) in headers {
                let name = reqwest::header::HeaderName::from_bytes(k.as_bytes())
                    .map_err(|e| Error::Recipe(format!("invalid header `{k}`: {e}")))?;
                if v.contains('{') {
                    templated_headers.push((name, v.clone()));
                    continue;
                }
                let value = reqwest::header::HeaderValue::from_str(v)
                    .map_err(|e| Error::Recipe(format!("invalid header value for `{k}`: {e}")))?;
                default_headers.insert(name, value);
            }
            if !default_headers.is_empty() {
                client_builder = client_builder.default_headers(default_headers);
            }
        }

        let client = client_builder.build()?;

        let rate_limiter = match rate_limit_per_second {
            Some(rate) if rate > 0.0 => TokenBucket::new(rate),
            _ => TokenBucket::unlimited(),
        };

        Ok(Self {
            base_url,
            requests,
            pagination,
            follow,
            rate_limiter,
            client,
            parameters,
            templated_headers,
            links: Vec::new(),
            nested: Vec::new(),
            budget_limit: None,
            budget: std::sync::Mutex::new(None),
            timeout: None,
        })
    }

    /// Render every templated header against the current `binding`
    /// and assemble a [`reqwest::header::HeaderMap`] that
    /// `fetch_one_page` and `fetch_document` apply to each outbound
    /// request. Static headers are already on the client.
    fn render_request_headers(
        &self,
        binding: &BTreeMap<String, String>,
    ) -> Result<reqwest::header::HeaderMap> {
        let mut map = reqwest::header::HeaderMap::new();
        for (name, template) in &self.templated_headers {
            let rendered = render_template(template, &self.base_url, binding)?;
            let value = reqwest::header::HeaderValue::from_str(&rendered).map_err(|e| {
                Error::Recipe(format!(
                    "header `{}` rendered to an invalid value: {e}",
                    name.as_str()
                ))
            })?;
            map.insert(name.clone(), value);
        }
        Ok(map)
    }

    /// Run the acquirer end-to-end. Returns the directory under
    /// `download_dir` that the extractor should walk.
    pub async fn acquire(
        &self,
        download_dir: &Path,
        corpus_id: &str,
        progress: &Option<ProgressCallback>,
    ) -> Result<PathBuf> {
        let out_dir = download_dir.join(corpus_id);
        let docs_dir = out_dir.join("docs");
        std::fs::create_dir_all(&docs_dir)?;
        let journal_path = out_dir.join("_progress.json");
        let mut journal = ProgressJournal::load(&journal_path);
        if let (Some(limit), Ok(mut slot)) = (self.budget_limit, self.budget.lock()) {
            *slot = Some(std::sync::Arc::new(budget::Budget::load(limit, &out_dir)));
        }

        let mut walked = BTreeMap::new();
        for template in &self.requests {
            let bindings = for_each_bindings(&template.for_each, &self.parameters)?;
            for binding in bindings {
                self.run_one_template(
                    template,
                    &binding,
                    &docs_dir,
                    &journal_path,
                    &mut journal,
                    progress,
                    &mut walked,
                )
                .await?;
                journal.save(&journal_path)?;
            }
        }
        if self.follow.is_none() {
            self.drop_unwalked_pages(&docs_dir, &walked, &mut journal)?;
            journal.save(&journal_path)?;
        }
        Ok(docs_dir)
    }

    /// After a complete walk, the pages it neither fetched nor read back are
    /// an earlier recipe's (a changed URL or query): their files leave the
    /// folder the extractor reads, and their names the journal, so the
    /// corpus is this recipe's pull and no other (fourth batch, 2026-11-07).
    /// Only when nothing is followed: then each page file is a document.
    fn drop_unwalked_pages(
        &self,
        docs_dir: &Path,
        walked: &BTreeMap<String, PathBuf>,
        journal: &mut ProgressJournal,
    ) -> Result<()> {
        let keep: std::collections::HashSet<&PathBuf> = walked.values().collect();
        let mut dropped = 0usize;
        for entry in std::fs::read_dir(docs_dir)?.flatten() {
            let path = entry.path();
            if path.is_file() && !keep.contains(&path) {
                std::fs::remove_file(&path)?;
                dropped += 1;
            }
        }
        let before = journal.completed_pages.len();
        journal
            .completed_pages
            .retain(|shown| walked.contains_key(shown));
        if dropped > 0 || before != journal.completed_pages.len() {
            tracing::info!(
                files = dropped,
                journaled = before - journal.completed_pages.len(),
                "http_api: pages an earlier recipe's walk left, not this one's, removed"
            );
        }
        Ok(())
    }

    /// `text` with every secret parameter value replaced by its `{name}`:
    /// what a URL or error is logged, journaled and returned as.
    fn redact(&self, text: &str) -> String {
        self.parameters.redact(text)
    }

    /// Where a page's body is kept, so a later run can walk past it without
    /// fetching it again: the document file itself when nothing is followed,
    /// else `pages/` beside `docs/`.
    fn page_path(&self, docs_dir: &Path, url: &str) -> PathBuf {
        match &self.follow {
            None => document_path(docs_dir, url, crate::recipe::DocFormat::Json),
            Some(_) => {
                let pages = docs_dir.with_file_name("pages");
                document_path(&pages, url, crate::recipe::DocFormat::Json)
            }
        }
    }

    async fn run_one_template(
        &self,
        template: &RequestTemplate,
        binding: &BTreeMap<String, String>,
        docs_dir: &Path,
        journal_path: &Path,
        journal: &mut ProgressJournal,
        progress: &Option<ProgressCallback>,
        walked: &mut BTreeMap<String, PathBuf>,
    ) -> Result<()> {
        let mut current_url = render_template(&template.url, &self.base_url, binding)?;
        let body_template = template.body.clone();
        let mut state = PaginationState::default();
        // Templated headers are stable across the page-loop within a
        // single binding: render once, reuse for every page + every
        // followed document.
        let request_headers = self.render_request_headers(binding)?;
        // The previous page's body, to refuse a page that repeats it: a
        // cursor the request never carries returns page 1 again.
        let mut previous: Option<serde_json::Value> = None;
        let mut page_no = 0u64;
        // `body_cursor` (2026-11-07): the cursor the body carries, as JSON;
        // the URL does not move, so a page is named by the URL and cursor.
        let mut cursor = "null".to_string();

        loop {
            page_no += 1;
            let body_str = self.render_body(body_template.as_deref(), binding, &cursor)?;
            let key = self.page_key(&current_url, &cursor, body_str.as_deref());
            let shown = self.redact(&key);
            walked.insert(shown.clone(), self.page_path(docs_dir, &key));
            // A page a prior run finished is read back from disk and the
            // walk goes on from it (recipe hardening, 2026-11-07): the old
            // rule stopped at the first finished page, so a stopped pull
            // started again at page 1 and a throttled key never got past
            // its daily page.
            if journal.completed_pages.contains(&shown) {
                let kept = std::fs::read(self.page_path(docs_dir, &key))
                    .ok()
                    .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok());
                if let Some(value) = kept {
                    tracing::debug!(url = %shown, "http_api: page read from disk, not fetched");
                    let next = self.step(&current_url, &value, &mut state, &mut cursor)?;
                    previous = Some(value);
                    match next {
                        NextPage::Url(u) => {
                            current_url = u;
                            continue;
                        }
                        NextPage::Done => break,
                    }
                }
                tracing::debug!(url = %shown, "http_api: a finished page is not on disk; fetching it again");
            }

            self.rate_limiter.wait().await;

            let fetched = self
                .fetch_one_page(
                    &current_url,
                    template.method,
                    body_str.as_deref(),
                    &request_headers,
                )
                .await?;
            let mut response_value = fetched.body;

            let pages_advance = !matches!(
                self.pagination,
                None | Some(PaginationStrategy::PageNumber { .. })
            );
            if pages_advance && previous.as_ref() == Some(&response_value) {
                return Err(Error::Recipe(format!(
                    "http_api: page {page_no} ({shown}) repeats page {} byte for byte, so the \
                     pagination does not reach the request (a cursor that belongs in a POST \
                     body needs `type = \"body_cursor\"`); stopping rather than calling the \
                     pull complete",
                    page_no - 1
                )));
            }
            // Decided on the page as served, before links add to it.
            let next = self.step(&current_url, &response_value, &mut state, &mut cursor)?;
            let raw =
                (!self.links.is_empty() || !self.nested.is_empty()).then(|| response_value.clone());
            for nested in &self.nested {
                self.page_nested(
                    nested,
                    &mut response_value,
                    &current_url,
                    binding,
                    &request_headers,
                )
                .await?;
            }
            for link in &self.links {
                self.apply_link(
                    link,
                    &mut response_value,
                    docs_dir,
                    binding,
                    &request_headers,
                )
                .await?;
            }

            // Persist (or follow + persist documents) for this page.
            match &self.follow {
                Some(follow_cfg) => {
                    self.fetch_followed_documents(
                        &response_value,
                        docs_dir,
                        follow_cfg,
                        journal,
                        progress,
                        &request_headers,
                    )
                    .await?;
                }
                None => {}
            }
            let path = self.page_path(docs_dir, &key);
            if !path.exists() {
                if let Some(dir) = path.parent() {
                    std::fs::create_dir_all(dir)?;
                }
                let bytes = serde_json::to_vec_pretty(&response_value)
                    .map_err(|e| Error::Serialization(e.to_string()))?;
                std::fs::write(&path, bytes)?;
            }
            // Journaled as each page lands, so a stop loses no page.
            journal.completed_pages.insert(shown.clone());
            journal.save(journal_path)?;

            // Decide whether to continue (`next`, read above).
            match next {
                NextPage::Url(u) => {
                    let next_body = self.render_body(body_template.as_deref(), binding, &cursor)?;
                    if self.page_key(&u, &cursor, next_body.as_deref()) == key {
                        return Err(Error::Recipe(format!(
                            "http_api: page {page_no} ({shown}) names itself as the next page; \
                             stopping rather than calling the pull complete"
                        )));
                    }
                    current_url = u;
                }
                // A page_number run stops at the `end` it declares: the
                // recipe's stated scope, not a pull cut short.
                NextPage::Done if fetched.link_next && pages_advance => {
                    return Err(Error::Recipe(format!(
                        "http_api: the response to page {page_no} ({shown}) names a next page in \
                         its Link header, which this pagination does not read (a link_header \
                         strategy is not a recipe key); the pull would stop short, so it is \
                         not complete"
                    )));
                }
                NextPage::Done => break,
            }
            previous = Some(raw.unwrap_or(response_value));
        }
        Ok(())
    }

    /// The request body for this page: the template rendered with the
    /// binding, and with `body_cursor` the cursor as `{param}`.
    fn render_body(
        &self,
        body_template: Option<&str>,
        binding: &BTreeMap<String, String>,
        cursor: &str,
    ) -> Result<Option<String>> {
        let Some(b) = body_template else {
            return Ok(None);
        };
        let mut with_cursor = binding.clone();
        if let Some(PaginationStrategy::BodyCursor { param, .. }) = &self.pagination {
            with_cursor.insert(param.clone(), cursor.to_string());
        }
        Ok(Some(render_template(b, &self.base_url, &with_cursor)?))
    }

    /// A page's name in the journal and on disk: its URL, with `body_cursor`
    /// the cursor its body carried, and with a body the BLAKE3 of that body
    /// as redacted (a secret named by its `{name}`, so the name neither holds
    /// it nor moves when it changes). Fourth batch, 2026-11-07: a page named
    /// by URL and cursor alone was read back from the journal after the
    /// recipe's query changed, so a changed query served the old pages.
    fn page_key(&self, url: &str, cursor: &str, body: Option<&str>) -> String {
        let mut key = match &self.pagination {
            Some(PaginationStrategy::BodyCursor { param, .. }) => format!("{url}#{param}={cursor}"),
            _ => url.to_string(),
        };
        if let Some(body) = body {
            let hash = crate::engine::blake3_hex(&self.redact(body));
            key.push_str("#body=");
            key.push_str(&hash[..16]);
        }
        key
    }

    /// The page after `value`: the strategy's next URL, or with
    /// `body_cursor` the same URL and the next cursor in `cursor`.
    fn step(
        &self,
        current_url: &str,
        value: &serde_json::Value,
        state: &mut PaginationState,
        cursor: &mut String,
    ) -> Result<NextPage> {
        match &self.pagination {
            None => Ok(NextPage::Done),
            Some(PaginationStrategy::BodyCursor { response_path, .. }) => {
                match body_cursor_next(value, response_path)? {
                    Some(next) => {
                        *cursor = next;
                        Ok(NextPage::Url(current_url.to_string()))
                    }
                    None => Ok(NextPage::Done),
                }
            }
            Some(strat) => next_page(strat, current_url, value, state),
        }
    }

    /// Page each record's nested connection to its end (operator Addition,
    /// 2026-11-07, third batch): `nested.body` POSTed to the request's URL,
    /// `{record}` the record's key and `{after}` its connection's cursor.
    async fn page_nested(
        &self,
        nested: &NestedConfig,
        page: &mut serde_json::Value,
        url: &str,
        binding: &BTreeMap<String, String>,
        headers: &reqwest::header::HeaderMap,
    ) -> Result<()> {
        let as_link = LinkConfig {
            records: nested.records.clone(),
            field: nested.key.clone(),
            url: String::new(),
            ids_separator: String::new(),
            results: String::new(),
            key: String::new(),
            keep: Vec::new(),
            prefix: String::new(),
        };
        let mut asked = 0usize;
        for pointer in link::record_pointers(page, &as_link)? {
            let Some(record) = page.pointer_mut(&pointer) else {
                continue;
            };
            let key = record
                .get(&nested.key)
                .cloned()
                .unwrap_or(serde_json::Value::Null)
                .to_string();
            let Some(connection) = record.get_mut(&nested.connection) else {
                continue;
            };
            while let Some(after) = nested::wants_more(connection) {
                let mut with = binding.clone();
                with.insert("record".into(), key.clone());
                with.insert("after".into(), after.clone());
                let body = render_template(&nested.body, &self.base_url, &with)?;
                self.rate_limiter.wait().await;
                let fetched = self
                    .fetch_one_page(url, HttpMethod::Post, Some(&body), headers)
                    .await?;
                let more = nested::answered_connection(&fetched.body, &nested.response)?;
                if nested::wants_more(&more).as_deref() == Some(after.as_str()) {
                    return Err(Error::Recipe(format!(
                        "http_api: nested `{}` of record {key}: the answer names the cursor it was \
                         asked with as its next; stopping rather than calling the record complete",
                        nested.connection
                    )));
                }
                nested::extend(connection, &more);
                asked += 1;
            }
        }
        if asked > 0 {
            tracing::info!(connection = %nested.connection, requests = asked, "http_api: nested");
        }
        Ok(())
    }

    /// Copy `link.keep` from each record's related resource onto it: the
    /// page's ids not yet kept asked for in one request, the answers kept
    /// under `linked/`, an id not answered refused (operator Addition,
    /// 2026-11-07, third batch).
    async fn apply_link(
        &self,
        link: &LinkConfig,
        page: &mut serde_json::Value,
        docs_dir: &Path,
        binding: &BTreeMap<String, String>,
        headers: &reqwest::header::HeaderMap,
    ) -> Result<()> {
        let linked_dir = docs_dir.with_file_name("linked");
        std::fs::create_dir_all(&linked_dir)?;
        let pointers = link::record_pointers(page, link)?;
        let ids: Vec<Option<String>> = pointers
            .iter()
            .map(|p| {
                page.pointer(p)
                    .and_then(|r| link::record_id(r, &link.field))
            })
            .collect();
        let need = link::uncached(&ids, &linked_dir, link);
        let mut tally = link::LinkTally {
            without_field: ids.iter().filter(|i| i.is_none()).count(),
            ..Default::default()
        };
        if !need.is_empty() {
            let mut with_ids = binding.clone();
            with_ids.insert("ids".into(), need.join(&link.ids_separator));
            let url = render_template(&link.url, &self.base_url, &with_ids)?;
            self.rate_limiter.wait().await;
            let fetched = self
                .fetch_one_page(&url, HttpMethod::Get, None, headers)
                .await?;
            let answered = link::answered(&fetched.body, link)?;
            let missing: Vec<&str> = need
                .iter()
                .filter(|id| !answered.contains_key(*id))
                .map(String::as_str)
                .collect();
            if !missing.is_empty() {
                return Err(Error::Recipe(format!(
                    "http_api: link `{}`: {} of {} id(s) asked for were not in the response at \
                     `{}` ({}); a record without its related fields is not a complete page, so \
                     the pull stops here",
                    link.field,
                    missing.len(),
                    need.len(),
                    link.results,
                    missing.join(", ")
                )));
            }
            for id in &need {
                let path = link::cache_path(&linked_dir, link, id);
                let bytes = serde_json::to_vec(&answered[id])
                    .map_err(|e| Error::Serialization(e.to_string()))?;
                let part = path.with_extension("json.part");
                std::fs::write(&part, bytes)?;
                std::fs::rename(&part, &path)?;
            }
            tally.fetched = need.len();
        }
        for (pointer, id) in pointers.iter().zip(&ids) {
            let Some(id) = id else { continue };
            let bytes = std::fs::read(link::cache_path(&linked_dir, link, id))?;
            let related: serde_json::Value =
                serde_json::from_slice(&bytes).map_err(|e| Error::Serialization(e.to_string()))?;
            if let Some(record) = page.pointer_mut(pointer) {
                link::copy_fields(record, &related, link);
            }
        }
        tally.cached = ids
            .iter()
            .flatten()
            .collect::<BTreeSet<_>>()
            .len()
            .saturating_sub(tally.fetched);
        tracing::info!(
            field = %link.field,
            records = ids.len(),
            fetched = tally.fetched,
            kept_before = tally.cached,
            without_field = tally.without_field,
            "http_api: link"
        );
        Ok(())
    }

    /// One page, asked again on a 429 or a 5xx or a failed connection, after
    /// the server's `Retry-After` or a doubling backoff, up to
    /// [`retry::MAX_ATTEMPTS`] (recipe hardening, 2026-11-07).
    async fn fetch_one_page(
        &self,
        url: &str,
        method: HttpMethod,
        body: Option<&str>,
        headers: &reqwest::header::HeaderMap,
    ) -> Result<FetchedPage> {
        let shown = self.redact(url);
        let mut attempt = 0u32;
        loop {
            attempt += 1;
            let (why, wait) = match self.fetch_once(url, method, body, headers).await? {
                Ok(page) => return Ok(page),
                Err(again) => again,
            };
            if attempt >= retry::MAX_ATTEMPTS {
                return Err(Error::Recipe(format!(
                    "http_api request failed after {attempt} attempts: {} {shown} -> {why}",
                    method_label(method)
                )));
            }
            let wait = wait.unwrap_or_else(|| retry::backoff(attempt));
            if wait > retry::MAX_WAIT {
                return Err(Error::Recipe(format!(
                    "http_api: {} {shown} -> {why}, and the server asks for a wait of {} s, \
                     longer than a pull waits ({} s); the pages that landed are journaled, so \
                     a later run resumes here",
                    method_label(method),
                    wait.as_secs(),
                    retry::MAX_WAIT.as_secs()
                )));
            }
            tracing::warn!(
                url = %shown,
                attempt,
                wait_secs = wait.as_secs_f32(),
                "http_api: {why}; asking again"
            );
            tokio::time::sleep(wait).await;
        }
    }

    /// One attempt: the page, or (the reason, the server's wait) when it is
    /// worth asking again; `Err` when it is final.
    async fn fetch_once(
        &self,
        url: &str,
        method: HttpMethod,
        body: Option<&str>,
        headers: &reqwest::header::HeaderMap,
    ) -> Result<std::result::Result<FetchedPage, (String, Option<Duration>)>> {
        let request = match method {
            HttpMethod::Get => self.client.get(url),
            HttpMethod::Post => {
                let mut req = self.client.post(url);
                if let Some(b) = body {
                    req = req
                        .body(b.to_string())
                        .header("Content-Type", "application/json");
                }
                req
            }
        };
        let request = if headers.is_empty() {
            request
        } else {
            request.headers(headers.clone())
        };
        let request = match self.timeout {
            Some(t) => request.timeout(t),
            None => request,
        };
        // Every request sent counts against the budget, a retry included.
        self.spend()?;
        let response = match request.send().await {
            Ok(r) => r,
            Err(e) => {
                let why = self.redact(&e.to_string());
                if e.is_timeout() || e.is_connect() || e.is_request() {
                    return Ok(Err((why, None)));
                }
                return Err(Error::Recipe(format!("http_api request failed: {why}")));
            }
        };
        let status = response.status();
        let wait = retry::retry_after(response.headers());
        let link_next = retry::link_has_next(response.headers());
        // Read the body up-front so non-2xx errors can include the
        // server's actual reason (e.g. CourtListener returns
        // `{"detail":"Invalid token."}` with 401). Without the body
        // a 401 is indistinguishable from "no auth header sent",
        // and the recipe author has to re-curl by hand to find out.
        let body = match response.bytes().await {
            Ok(b) => b,
            Err(e) => return Ok(Err((self.redact(&e.to_string()), None))),
        };
        if retry::retryable(status) {
            return Ok(Err((format!("HTTP {status}"), wait)));
        }
        if !status.is_success() {
            // Cap the excerpt at 400 bytes — the actionable content
            // (status detail / API error message) is always at the
            // start; long bodies are usually HTML error pages and
            // not useful here.
            let excerpt = String::from_utf8_lossy(&body[..body.len().min(400)])
                .trim()
                .to_string();
            let body_suffix = if excerpt.is_empty() {
                String::new()
            } else {
                format!(" — body: {excerpt}")
            };
            return Err(Error::Recipe(self.redact(&format!(
                "http_api request failed: {} {} -> HTTP {}{}",
                method_label(method),
                url,
                status,
                body_suffix,
            ))));
        }
        let value: serde_json::Value = serde_json::from_slice(&body).map_err(|e| {
            Error::Recipe(self.redact(&format!(
                "http_api response from `{url}` is not valid JSON: {e}"
            )))
        })?;
        Ok(Ok(FetchedPage {
            body: value,
            link_next,
        }))
    }

    async fn fetch_followed_documents(
        &self,
        page_body: &serde_json::Value,
        docs_dir: &Path,
        follow: &FollowConfig,
        journal: &mut ProgressJournal,
        progress: &Option<ProgressCallback>,
        headers: &reqwest::header::HeaderMap,
    ) -> Result<()> {
        let urls = extract_document_urls(page_body, &follow.document_url_path)?;
        if urls.is_empty() {
            return Ok(());
        }
        let max_concurrency = follow.max_concurrency.max(1);
        let client = self.client.clone();
        let rate_limiter = self.rate_limiter.clone();
        let docs_dir_buf = docs_dir.to_path_buf();
        let follow_clone = follow.clone();
        let headers_clone = headers.clone();

        // Bounded-concurrent fetch with per-doc rate limiting.
        let results: Vec<Result<String>> = stream::iter(urls)
            .map(|url| {
                let client = client.clone();
                let rate_limiter = rate_limiter.clone();
                let docs_dir = docs_dir_buf.clone();
                let follow = follow_clone.clone();
                let headers = headers_clone.clone();
                async move {
                    rate_limiter.wait().await;
                    fetch_document(&client, &url, &docs_dir, &follow, &headers).await?;
                    Ok::<_, Error>(url)
                }
            })
            .buffer_unordered(max_concurrency)
            .collect()
            .await;

        for r in results {
            let url = r?;
            journal.completed_documents.insert(url);
        }
        if let Some(cb) = progress {
            // We don't know the total ahead of time; surface the
            // count-so-far as a Downloading event with no percent.
            cb(IngestProgress::Downloading {
                percent: 0.0,
                bytes_downloaded: journal.completed_documents.len() as u64,
                bytes_total: None,
            });
        }
        Ok(())
    }
}

/// A fetched page: its JSON, and whether its `Link` header names a next page.
struct FetchedPage {
    body: serde_json::Value,
    link_next: bool,
}

fn method_label(m: HttpMethod) -> &'static str {
    match m {
        HttpMethod::Get => "GET",
        HttpMethod::Post => "POST",
    }
}

// ---------------------------------------------------------------------------
// Resume bookkeeping
// ---------------------------------------------------------------------------

/// Persistent journal of completed pages and documents. Written
/// atomically (`.part` + rename) after each page lands (recipe hardening,
/// 2026-11-07; it had been written after each template binding, so a stop
/// mid-sequence left none). A page is keyed by its URL with each secret
/// parameter shown as its `{name}`, so the journal never holds one.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct ProgressJournal {
    /// URLs of pages that were fully fetched and either persisted
    /// (no follow) or whose documents were all enqueued.
    pub completed_pages: BTreeSet<String>,
    /// URLs of documents successfully written to disk.
    pub completed_documents: BTreeSet<String>,
}

impl ProgressJournal {
    fn load(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(s) => serde_json::from_str(&s).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    fn save(&self, path: &Path) -> Result<()> {
        let bytes =
            serde_json::to_vec_pretty(self).map_err(|e| Error::Serialization(e.to_string()))?;
        let part = path.with_extension("json.part");
        std::fs::write(&part, bytes)?;
        std::fs::rename(&part, path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipe::{ParameterValue, ResolvedParameters};
    use std::collections::BTreeMap;

    fn params(items: Vec<(&str, ParameterValue)>) -> ResolvedParameters {
        let mut values = BTreeMap::new();
        for (k, v) in items {
            values.insert(k.into(), v);
        }
        ResolvedParameters { values }
    }

    #[test]
    fn rejects_empty_requests_list() {
        let result = HttpApiAcquirer::new(
            "https://example.com".into(),
            vec![],
            None,
            None,
            None,
            None,
            None,
            ResolvedParameters::default(),
        );
        match result {
            Err(e) => assert!(format!("{e}").contains("at least one")),
            Ok(_) => panic!("expected empty-requests rejection"),
        }
    }

    #[test]
    fn constructs_with_minimal_config() {
        let req = RequestTemplate {
            url: "{base_url}/items".into(),
            method: HttpMethod::Get,
            body: None,
            for_each: vec![],
        };
        let acq = HttpApiAcquirer::new(
            "https://example.com".into(),
            vec![req],
            None,
            None,
            Some(2.0),
            Some("Test".into()),
            None,
            params(vec![]),
        );
        assert!(acq.is_ok());
    }

    #[test]
    fn for_each_expands_two_axes_in_construction() {
        // Sanity check: cartesian product is computed by the helper
        // and surfaces in the acquirer's per-binding loop. We don't
        // run real HTTP here — wiremock-backed e2e tests live in
        // `ingest/crates/corpus-engine/tests/http_api_pagination_e2e.rs` (Phase 1e).
        let p = params(vec![
            (
                "entity",
                ParameterValue::List(vec!["NVDA".into(), "MSFT".into()]),
            ),
            (
                "form_type",
                ParameterValue::List(vec!["10-K".into(), "10-Q".into()]),
            ),
        ]);
        let bindings = for_each_bindings(&["entity".into(), "form_type".into()], &p).unwrap();
        assert_eq!(bindings.len(), 4);
    }
}
