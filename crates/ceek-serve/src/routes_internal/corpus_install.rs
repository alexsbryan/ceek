// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai svrn/crates/sovereign-daemon/src/routes_internal/corpus_install.rs@4b029d3d0
//! Spawning one corpus install on this node: the shared helper every install
//! path comes through (the internal and OICP install routes, mesh
//! auto-ingest, auto-resume, the collaborate path on partition-receiver
//! peers), its typed outcome, and the post-install hooks it runs.
//!
//! Moved whole from `corpus_ingest.rs`, which is over its arch-gate pin, so
//! the install outcome can grow (ADDRESSED_TEXT §5.6) without growing that
//! file. Behaviour-preserving; the names are unchanged and re-exported
//! through the module facade.
//!
//! Campaign record (port-corpus-routes): the post-install enrichment —
//! the SEC fact sidecar, the structural atlas, triage and the Tier-2
//! launch, with `post_install`'s peer-atlas advice — and the Activity
//! ledger records are cut: the port composes no atlas port, no
//! `sovereign-tools` and no activity store (docs/LIFT_PLAN.md §0). A
//! completed install is recorded in its progress and its documents record
//! exactly as upstream does; what upstream detached after that is named at
//! its site.

use corpus_index::ingest_port::daemon::InstallRefusal;
use serde::{Deserialize, Serialize};

use crate::state::AppState;

use super::corpus_attempt::{clear_last_attempt, ingest_progress_callback, record_failure};

/// Where an install's recipe comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallSource {
    /// The registry resolves the recipe by the corpus id.
    Registry,
    /// The caller supplied the recipe TOML (OICP v0.5 `ingest:recipe`,
    /// ADDRESSED_TEXT §5.6): installed under the corpus id it must name,
    /// and stamped with the sha256 of these bytes.
    Recipe(String),
}

/// `true` only when a new task was spawned: the projection the mesh
/// auto-ingest and auto-resume callers want. Every HTTP caller maps the full
/// [`InstallOutcome`] through [`install_status`] instead.
pub async fn spawn_corpus_install(state: AppState, corpus_id: String) -> bool {
    matches!(
        spawn_corpus_install_outcome(state, corpus_id, std::collections::BTreeMap::new()).await,
        InstallOutcome::Spawned
    )
}

/// Like [`spawn_corpus_install`] but threads recipe parameters and
/// returns the full [`InstallOutcome`] instead of a bool — the HTTP
/// handler needs to distinguish a failure from a benign no-op. Most
/// callers want the bool projection [`spawn_corpus_install_with_parameters`].
///
/// The recipe is fetched up front, its parameter schema validated via
/// [`Recipe::resolve_parameters`], and the stamped recipe passed to
/// `engine.ingest` via [`CorpusSpec::Inline`] so the runtime carries the
/// resolved values into `http_api` URL/body interpolation. Mismatched /
/// missing parameters — and an unresolvable recipe — surface as a
/// typed failure here, *before* the background task spawns, so the
/// caller sees a 4xx on the install POST instead of a silent "ingest
/// failed" three minutes later.
pub async fn spawn_corpus_install_outcome(
    state: AppState,
    corpus_id: String,
    parameters: std::collections::BTreeMap<String, serde_json::Value>,
) -> InstallOutcome {
    spawn_install(state, corpus_id, parameters, InstallSource::Registry, false).await
}

/// [`spawn_corpus_install_outcome`] from either [`InstallSource`].
///
/// A supplied recipe is idempotent by its bytes: the same `(corpus_id,
/// recipe_sha256)` as the stamp on an installed corpus is
/// [`InstallOutcome::AlreadyInstalled`], and a different one reingests the
/// corpus — validated first, so a recipe that does not load never costs the
/// installed corpus. `allow_lookups` is part of the install (OICP v0.6
/// §2.16): the same recipe with the other allowance is a new one.
pub async fn spawn_install(
    state: AppState,
    corpus_id: String,
    parameters: std::collections::BTreeMap<String, serde_json::Value>,
    source: InstallSource,
    allow_lookups: bool,
) -> InstallOutcome {
    let Some(engine) = state.inner.node.corpus_engine.clone() else {
        tracing::warn!(
            corpus = %corpus_id,
            "spawn_corpus_install: no corpus engine — ignoring"
        );
        return InstallOutcome::NoEngine;
    };
    {
        let mut active = state.inner.ingest.active_ingests.write().await;
        if active.contains(&corpus_id) {
            tracing::info!(
                corpus = %corpus_id,
                "spawn_corpus_install: already active — not spawning a second task"
            );
            return InstallOutcome::AlreadyActive;
        }
        active.insert(corpus_id.clone());
    }

    // What is installed under this id now, and from which recipe bytes.
    let installed = corpus_index::corpus::Corpus::named(engine.index_dir(), &corpus_id);
    let installed = installed.filter(|c| c.is_installed());
    // The stamp the installed corpus carries and the sha of the recipe sent,
    // named on the reingest line below (cec-rc1-reach: zoracite's E5 read
    // 282 of them without knowing which recipe each replaced).
    let mut replaced: Option<(Option<String>, String)> = None;
    if let InstallSource::Recipe(toml) = &source {
        let sha = corpus_index::corpus::recipe_sha256(toml);
        let stamped = installed
            .as_ref()
            .and_then(|c| corpus_index::corpus::Corpus::recipe_sha256_in(c.root()));
        tracing::debug!(corpus = %corpus_id, %sha, stamped = ?stamped, "spawn_corpus_install: recipe install");
        replaced = Some((stamped.clone(), sha.clone()));
        // Held only with its documents recorded (v0.6 §2.9): a corpus from
        // before the record existed is read again, so progress can list it.
        let documented = installed
            .as_ref()
            .is_some_and(|c| c.install_documents().is_some());
        // `None` (records that do not read) is unknown: never the same.
        let same_allowance = installed
            .as_ref()
            .and_then(crate::records_by_identifier::allowed_by_last_install)
            == Some(allow_lookups);
        if stamped.as_deref() == Some(sha.as_str()) {
            if documented && same_allowance {
                // Held, but a lookup that was `unreachable` is a fact about
                // one moment: ask those again (records only, no texts read)
                // while the install is still listed active.
                if let Some(c) = installed.as_ref() {
                    let fetch = state.inner.node.record_fetch.as_ref();
                    crate::records_by_identifier::retry_last_install(c, fetch).await;
                }
                release(&state, &corpus_id).await;
                return InstallOutcome::AlreadyInstalled;
            }
            tracing::info!(corpus = %corpus_id, documented, same_allowance, "spawn_corpus_install: held with no documents record or another allowance, reading it again");
        }
    }

    clear_last_attempt(&state, &corpus_id).await;

    // Resolve the recipe + apply parameters BEFORE spawning the
    // background task so a parameter mismatch surfaces as a
    // synchronous failure instead of a silent crash later. The port
    // loads (a supplied recipe) or fetches (by id), coerces and resolves
    // in that order and names which step refused.
    let prepared = match &source {
        InstallSource::Registry => {
            engine
                .clone()
                .prepare_registry_install(&corpus_id, &parameters)
                .await
        }
        InstallSource::Recipe(toml) => {
            engine
                .clone()
                .prepare_recipe_install(&corpus_id, toml, &parameters)
                .await
        }
    };
    let prepared = match prepared {
        Ok(p) => p,
        Err(refusal) => {
            // Roll back the active_ingests insert so a subsequent
            // retry isn't blocked.
            release(&state, &corpus_id).await;
            return match refusal {
                InstallRefusal::RecipeNotFound(e) => InstallOutcome::RecipeNotFound(e),
                InstallRefusal::InvalidParameters(e) => InstallOutcome::InvalidParameters(e),
                InstallRefusal::InvalidRecipe(e) => InstallOutcome::InvalidRecipe(e),
            };
        }
    };
    // A different recipe for an installed corpus reingests it: the new one
    // validated above, so only now is the old index removed.
    if let (InstallSource::Recipe(_), Some(old)) = (&source, &installed) {
        // The same recipe is read again only for a missing documents record
        // or another allowance (logged above); only a stamp that differs is
        // a different recipe.
        let (stamped, sha) = replaced.unwrap_or_default();
        if stamped.as_deref() == Some(sha.as_str()) {
            tracing::info!(corpus = %old, recipe_sha256 = %sha, "spawn_corpus_install: the same recipe, reingesting");
        } else {
            tracing::info!(
                corpus = %old,
                stamped = stamped.as_deref().unwrap_or("none"),
                recipe_sha256 = %sha,
                "spawn_corpus_install: a different recipe, reingesting"
            );
        }
        if let Err(e) = engine.remove_corpus_everything(&corpus_id) {
            release(&state, &corpus_id).await;
            return InstallOutcome::ReplaceFailed(e.to_string());
        }
    }

    let state_for_task = state.clone();
    let corpus_id_for_task = corpus_id.clone();
    let documents_at = corpus_index::corpus::Corpus::named(engine.index_dir(), &corpus_id);
    tokio::spawn(async move {
        // Progress callback: latest-wins per corpus, except that a
        // terminal failure is never clobbered. See
        // `ingest_progress_callback`.
        let progress_cb =
            ingest_progress_callback(state_for_task.clone(), corpus_id_for_task.clone());

        // Respect a recipe's explicit retrieval-only opt-out: a recipe with
        // `[enrichment] enabled = false` skips the default post-install
        // structural-atlas + Tier-2 RAPTOR pass below, keeping retrieval sealed
        // to its own chunks (e.g. the chaos-monkey bench corpus). A recipe with
        // NO [enrichment] keeps the default-on hook.
        let recipe_opts_out_of_auto_enrichment = prepared.opts_out_of_auto_enrichment;
        // The run gets a task of its own, so a panic inside it ends as a
        // recorded failure (PL6). Awaited inline, a panic killed this task
        // before anything was recorded: the corpus stayed in
        // `active_ingests` and a poller saw no failure, only absence.
        let joined = tokio::spawn((prepared.run)(Some(progress_cb))).await;
        // OICP v0.8 §2.21: the run has written what it will, returned,
        // failed or died, so the corpora are digested again and a change
        // raises the identity's generation, answering every held read.
        state_for_task.inner.identity.refresh(&state_for_task).await;
        // Records by identifier (OICP v0.6 §2.16) are part of the install, so
        // kept while it is still listed active: its lookups can take seconds,
        // and a poll must never find a returned install listed nowhere.
        if let (Ok(Ok(info)), Some(c)) = (&joined, documents_at.as_ref()) {
            let fetch = state_for_task.inner.node.record_fetch.as_ref();
            crate::records_by_identifier::record_install(c, &info.documents, allow_lookups, fetch)
                .await;
        }

        state_for_task
            .inner
            .ingest
            .active_ingests
            .write()
            .await
            .remove(&corpus_id_for_task);

        let result = match joined {
            Ok(result) => result,
            Err(join) => {
                let reason = install_task_died(join);
                record_failure(&state_for_task, &corpus_id_for_task, reason.clone()).await;
                tracing::warn!(
                    corpus = %corpus_id_for_task,
                    %reason,
                    "spawn_corpus_install: ingest task died"
                );
                return;
            }
        };

        match result {
            Ok(info) => {
                let failed = info
                    .documents
                    .iter()
                    .filter(|d| {
                        matches!(
                            d.state,
                            corpus_index::ingest_port::daemon::DocumentState::Failed { .. }
                        )
                    })
                    .count();
                tracing::info!(
                    corpus = %corpus_id_for_task,
                    chunks = info.chunks_created,
                    duration_secs = info.duration_secs,
                    documents = info.documents.len(),
                    documents_failed = failed,
                    documents_unlisted = info.documents_unlisted,
                    "spawn_corpus_install: ingest complete"
                );
                // Kept with the corpus, so a restart does not lose it (PH).
                let documents = corpus_index::ingest_port::daemon::InstallDocuments {
                    documents: info.documents.clone(),
                    unlisted: info.documents_unlisted,
                };
                if let Some(Err(e)) = documents_at
                    .as_ref()
                    .map(|c| c.stamp_install_documents(&documents))
                {
                    tracing::warn!(
                        corpus = %corpus_id_for_task, error = %e,
                        "spawn_corpus_install: the documents record did not write; progress lists none for this corpus"
                    );
                }
                // The install returned, so it is complete, whether or not the
                // engine's last progress callback has landed yet (that task is
                // spawned, so it can trail this): a poller never sees a
                // returned install vanish (OICP v0.6 §2.9).
                state_for_task
                    .inner
                    .ingest
                    .corpus_progress
                    .write()
                    .await
                    .insert(
                        corpus_id_for_task.clone(),
                        corpus_index::ingest_port::ingest_progress::IngestProgress::Complete {
                            total_chunks: info.chunks_created,
                            duration_secs: info.duration_secs,
                        },
                    );
                // Cut (port-corpus-routes): upstream records the ingest on
                // the Activity ledger, places the SEC fact sidecar and
                // detaches the structural atlas, triage and Tier-2 pass
                // here, skipped for a recipe that opts out. The port has no
                // activity store and no atlas port, so the install ends at
                // its progress and documents record; the opt-out is logged
                // so a reader sees which branch upstream would have taken.
                tracing::debug!(
                    corpus = %corpus_id_for_task,
                    recipe_opts_out_of_auto_enrichment,
                    "spawn_corpus_install: no post-install enrichment on this host"
                );
            }
            Err(corpus_index::Error::Cancelled(_)) => {
                // Cancel route handles the wipe; we only clean up
                // the progress map so the UI returns to
                // "not_installed" on the next poll.
                state_for_task
                    .inner
                    .ingest
                    .corpus_progress
                    .write()
                    .await
                    .remove(&corpus_id_for_task);
                tracing::info!(
                    corpus = %corpus_id_for_task,
                    "spawn_corpus_install: ingest cancelled"
                );
            }
            Err(e) => {
                // Recorded, not merely logged — see `record_failure`.
                // A log-only handler here is the bug that made every
                // ingest failure render as a completed install.
                record_failure(&state_for_task, &corpus_id_for_task, e.to_string()).await;
                tracing::warn!(
                    corpus = %corpus_id_for_task,
                    error = %e,
                    "spawn_corpus_install: ingest failed"
                );
            }
        }
    });
    InstallOutcome::Spawned
}

/// The failure message for an install task that did not return: its panic
/// message when it panicked.
fn install_task_died(join: tokio::task::JoinError) -> String {
    if !join.is_panic() {
        return format!("the install task was cancelled: {join}");
    }
    let payload = join.into_panic();
    let message = payload
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "a non-string panic payload".to_string());
    format!("the install task panicked: {message}")
}

/// Take `corpus_id` back out of `active_ingests` on a path that spawned
/// nothing, so a retry is not blocked.
async fn release(state: &AppState, corpus_id: &str) {
    state
        .inner
        .ingest
        .active_ingests
        .write()
        .await
        .remove(corpus_id);
}

/// THE mapping from an install's outcome to its HTTP answer, shared by the
/// internal and the OICP install routes: `Ok(spawned)` for a start or a
/// benign no-op, and a named 4xx/5xx for everything that is a failure.
/// Until 2026-10-08 the OICP route projected the outcome to a `bool`, so an
/// invalid recipe or parameters answered 200 `spawned: false`
/// (ADDRESSED_TEXT appendix defect 2; OICP v0.4 §5.1 requires the 400).
pub fn install_status(
    outcome: InstallOutcome,
    corpus_id: &str,
) -> Result<bool, (axum::http::StatusCode, axum::Json<super::ErrorBody>)> {
    use axum::http::StatusCode;
    let refuse = |status: StatusCode, error: String| {
        tracing::info!(corpus = %corpus_id, %status, %error, "install: refused");
        Err((status, axum::Json(super::ErrorBody { error })))
    };
    match outcome {
        InstallOutcome::Spawned => Ok(true),
        InstallOutcome::AlreadyActive | InstallOutcome::AlreadyInstalled => Ok(false),
        InstallOutcome::NoEngine => refuse(
            StatusCode::SERVICE_UNAVAILABLE,
            crate::hosted_ingest::NO_INGEST.into(),
        ),
        InstallOutcome::RecipeNotFound(reason) => refuse(
            StatusCode::NOT_FOUND,
            format!("cannot install '{corpus_id}': {reason}"),
        ),
        InstallOutcome::InvalidParameters(reason) => refuse(
            StatusCode::BAD_REQUEST,
            format!("invalid parameters for '{corpus_id}': {reason}"),
        ),
        InstallOutcome::InvalidRecipe(reason) => refuse(
            StatusCode::BAD_REQUEST,
            format!("invalid recipe for '{corpus_id}': {reason}"),
        ),
        InstallOutcome::ReplaceFailed(reason) => refuse(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not remove the installed '{corpus_id}' to reingest it: {reason}"),
        ),
    }
}

/// POST /internal/corpus/install — start (or resume) a corpus ingest.
///
/// Thin entry point to [`CorpusEngine::ingest`]. Desktop's Tauri
/// `install_corpus` command and the daemon's auto-collaborate loop
/// both call this so there is exactly one place where an ingest gets
/// spawned on this node: the shared helper
/// [`spawn_corpus_install`]. That helper owns `active_ingests`
/// bookkeeping and the `corpus_progress` map, so the
/// `/internal/corpus/progress` route and the `/internal/corpus/cancel`
/// route have consistent views of what is running.
///
/// Idempotent: a second call while the same corpus is already in
/// `active_ingests` returns `spawned: false` without starting a new
/// task. That's the "dual-path guard" — clicking Install in Desktop
/// while the daemon is already working on this corpus just no-ops.
pub async fn corpus_install(
    axum::extract::State(state): axum::extract::State<AppState>,
    axum::Json(req): axum::Json<InstallRequest>,
) -> Result<axum::Json<InstallResponse>, (axum::http::StatusCode, axum::Json<super::ErrorBody>)> {
    // The one outcome-to-status mapping, shared with the OICP route.
    let outcome = spawn_corpus_install_outcome(state, req.corpus_id.clone(), req.parameters).await;
    let spawned = install_status(outcome, &req.corpus_id)?;
    Ok(axum::Json(InstallResponse {
        corpus_id: req.corpus_id,
        spawned,
    }))
}

#[derive(Debug, Deserialize)]
pub struct InstallRequest {
    pub corpus_id: String,
    /// Recipe-parameter values supplied by the user at install time.
    /// Validated against the recipe's `[recipe.parameters]` schema
    /// before the ingest task spawns, so a missing required param
    /// fails the request rather than silently producing an empty
    /// corpus. JSON shape: `{"name": value, ...}` where value can
    /// be a string, integer, or string array.
    #[serde(default)]
    pub parameters: std::collections::BTreeMap<String, serde_json::Value>,
}

#[derive(Debug, Serialize)]
pub struct InstallResponse {
    pub corpus_id: String,
    /// True when a new task was spawned, false when an ingest for
    /// this corpus was already running on this node.
    pub spawned: bool,
}

/// The outcome of an install attempt, richer than the `bool` the
/// mesh/OICP callers consume. It exists so the HTTP handler can tell a
/// *benign* idempotent no-op (`AlreadyActive`) apart from a *genuine
/// failure* (`RecipeNotFound` / `InvalidParameters`) — the former is a
/// 200 with `spawned:false`, the latter a 4xx with a reason. Before this
/// split, every non-spawn collapsed to `spawned:false` + HTTP 200, so a
/// mistyped corpus id or a private recipe the daemon can't resolve looked
/// identical to "already running" and the CLI printed "Install requested"
/// over a silent failure. Glassbox: the caller now sees why nothing ran.
pub enum InstallOutcome {
    /// A new background ingest task was started.
    Spawned,
    /// An ingest for this corpus was already in flight — no new task.
    AlreadyActive,
    /// No corpus engine is wired on this node.
    NoEngine,
    /// The recipe could not be resolved: no local override, no catalog
    /// entry, and no bundled fallback. Carries the resolver's message.
    RecipeNotFound(String),
    /// Supplied parameters failed JSON→TOML coercion or schema
    /// validation against the recipe's `[recipe.parameters]` block.
    InvalidParameters(String),
    /// The corpus is installed from these exact recipe bytes already: the
    /// same `(corpus_id, recipe_sha256)` twice is a no-op.
    AlreadyInstalled,
    /// A supplied recipe did not load, or names another corpus.
    InvalidRecipe(String),
    /// A different recipe validated, and the installed index it replaces
    /// would not remove.
    ReplaceFailed(String),
}
