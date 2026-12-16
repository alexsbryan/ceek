// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai svrn/crates/sovereign-daemon/src/routes_knowledge.rs@4b029d3d0
//! `/v1/knowledge/search` — the mesh-aware knowledge endpoint.
//!
//! This is the point where a Joiner's local Sovereign runtime (via
//! `MeshKnowledgeClient`) discovers that the SEP corpus it doesn't
//! host is hosted by a peer, and actually retrieves passages from
//! that peer. The handler:
//!
//!   1. Searches our own local `CorpusEngine` for any requested
//!      corpus we host (cheap path, no HTTP).
//!   2. Walks the live mesh membership (`AppState::membership`) — each
//!      member's `capabilities.hosted_corpora` — to find peers that
//!      host corpora we don't, and fires `/internal/knowledge/search`
//!      at them in parallel.
//!   3. Merges results by score (with `(corpus_id, content)` dedupe
//!      so a replica doesn't double-count), truncates to `limit`,
//!      returns the union.
//!
//! Per-peer errors (timeout, 503, unreachable) are swallowed into
//! `corpora_unavailable` — one sleepy peer must not take the whole
//! query down.
//!
//! The local corpora searched are the ones this caller may read
//! ([`crate::oicp_evidence::readable_corpora`], the evidence routes' own
//! decider). A requested corpus held here but outside that set is never
//! fanned out either; it comes back unavailable and unhosted, exactly like
//! a corpus nobody holds.
//!
//! Campaign record (port-corpus-routes): the local path only. Steps 2 and 5
//! (the membership walk and the peer fan-out, with `fanout_one_peer`,
//! `PeerOffering`, `PeerServed`, `is_queryable` and `PEER_TIMEOUT`) are the
//! mesh's; the port has no peers (docs/LIFT_PLAN.md §0), so an
//! unconstrained search is every corpus this caller may read here, and a
//! named corpus not held here is unavailable and unhosted, as upstream
//! answers a corpus no live member advertises.
use std::collections::HashSet;
use std::time::{Duration, Instant};

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use kernel_types::Sha256Hash;
use oicp_types::{Granularity, KnowledgeResult, KnowledgeSearchRequest, KnowledgeSearchResponse};

use crate::search_stage::{self, SearchStage};
use crate::state::AppState;
use tracing::Instrument;

/// A well-shaped empty response for early-return paths (bad request /
/// embedding unavailable) — keeps the endpoint's contract intact even
/// when it can't search.
fn empty_knowledge_response() -> KnowledgeSearchResponse {
    KnowledgeSearchResponse {
        results: Vec::new(),
        corpora_searched: Vec::new(),
        corpora_unavailable: Vec::new(),
        corpora_unhosted: Vec::new(),
        total_chunks_searched: None,
        ..Default::default()
    }
}

/// `POST /v1/knowledge/search`, its model work run under the request's
/// `priority` (v0.6 §2.17; the engine's `priority_gate` holds it).
pub async fn knowledge_search(
    state: State<AppState>,
    attached: Option<axum::Extension<sovereign_contracts::principal::AttachedPrincipal>>,
    Json(request): Json<KnowledgeSearchRequest>,
) -> Response {
    let priority = request.priority;
    // v0.8 §2.23: the search's model calls counted in a ledger of its own.
    crate::served::scoped(sovereign_contracts::request_priority::asked(
        priority,
        answer_search(state, attached, request),
    ))
    .await
}

async fn answer_search(
    State(state): State<AppState>,
    attached: Option<axum::Extension<sovereign_contracts::principal::AttachedPrincipal>>,
    request: KnowledgeSearchRequest,
) -> Response {
    // v0.6 §2.11: sentences, from this host's sentence index, when its data
    // file reads; a host that cannot offer them answers passages with no
    // `scorer`, as one that does not advertise the feature does.
    if request.granularity == Granularity::Sentence {
        match (
            state.inner.node.sentences.config(),
            crate::evidence_scope::Scope::of(&request.documents, &request.exclude),
        ) {
            (Ok(cfg), Ok(scope)) => {
                // v0.8 §2.23: the probe and the query are embedded, and a
                // reranking scorer reranks; admitted before either.
                let mut route = vec![crate::served::embed(&state)];
                if cfg.scorer == oicp_types::SentenceScorer::Rerank {
                    route.push(crate::served::rerank(&state));
                }
                if let Err(refused) = crate::served::admit(route, request.oicp.as_ref()) {
                    return refused;
                }
                let span = search_stage::search_span("sentences", &request.query_text);
                let principal = attached.as_ref().map(|axum::Extension(p)| &p.0);
                return crate::routes_knowledge_sentences::search(
                    state.clone(),
                    principal,
                    request,
                    scope,
                    cfg,
                )
                .instrument(span)
                .await;
            }
            (Err(why), _) => {
                tracing::warn!(%why, "knowledge search: sentences asked and not offered here; answered as passages")
            }
            // The passage search refuses the malformed name, as it always has.
            (_, Err(_)) => {}
        }
    }
    // v0.8 §2.23: a text-only query is embedded here; a caller's vector
    // calls no model.
    let route = if request.query_embedding.is_empty() {
        vec![crate::served::embed(&state)]
    } else {
        Vec::new()
    };
    if let Err(refused) = crate::served::admit(route, request.oicp.as_ref()) {
        return refused;
    }
    // One span per search, its stages' events under it (`search_stage`).
    let span = search_stage::search_span("knowledge", &request.query_text);
    search(state, attached, request)
        .instrument(span)
        .await
        .into_response()
}

async fn search(
    state: AppState,
    attached: Option<axum::Extension<sovereign_contracts::principal::AttachedPrincipal>>,
    mut request: KnowledgeSearchRequest,
) -> (StatusCode, Json<KnowledgeSearchResponse>) {
    let admitted_at = Instant::now();
    let mut embedding = Duration::ZERO;
    let limit = request.effective_limit() as usize;
    // v0.6 §2.8: a `documents` filter is text names; anything else is refused
    // before any work, never searched as "no filter". v0.8 §2.22: so is an
    // `exclude` range naming no text, or one ending before it starts.
    let scope = match crate::evidence_scope::Scope::of(&request.documents, &request.exclude) {
        Ok(s) => s,
        Err(why) => {
            tracing::warn!(%why, "knowledge search: `documents` or `exclude` is malformed");
            return (StatusCode::BAD_REQUEST, Json(empty_knowledge_response()));
        }
    };

    // OICP thin-client search (v0.4 §6): a client MAY send only `query`
    // / `query_text` and let the host embed it — the host owns the embed
    // model, so a client built against the manifest alone need not embed.
    // When `query_embedding` is absent we embed the text here on the QUERY
    // side (`embed_query`), so the provider applies the embed space's query
    // instruction and EOS and the vector lands in the corpus's space. Mesh
    // peers pre-embed (query_embedding non-empty) and skip this; the vector
    // we fill then fans out to peers unchanged, so no hop re-embeds.
    if request.query_embedding.is_empty() {
        if request.query_text.trim().is_empty() {
            return (StatusCode::BAD_REQUEST, Json(empty_knowledge_response()));
        }
        let Some(local) = state.inner.serving.local_inference.as_ref() else {
            tracing::warn!("knowledge search: text-only query but no local inference to embed it");
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(empty_knowledge_response()),
            );
        };
        let embed_at = Instant::now();
        crate::served::called(crate::served::EMBED);
        let embedded = local.embed_query(&request.query_text).await;
        embedding = embed_at.elapsed();
        SearchStage::QueryEmbed.emit(embedding, None, usize::from(embedded.is_ok()));
        match embedded {
            Ok(v) => request.query_embedding = v,
            Err(e) => {
                tracing::warn!(error = %e, "knowledge search: host-side query embedding failed");
                return (
                    StatusCode::SERVICE_UNAVAILABLE,
                    Json(empty_knowledge_response()),
                );
            }
        }
    } else {
        SearchStage::QueryEmbed.emit(Duration::ZERO, None, 0);
    }

    // Step 1: figure out what corpora are locally installed, keyed
    // by id. This drives the "search here vs. fan out" split; of those, the
    // ones this caller may read are the ones searched here.
    let installed = match &state.inner.node.corpus_engine {
        Some(e) => e.installed_indexes().await.unwrap_or_default(),
        None => Vec::new(),
    };
    let local_corpora: HashSet<String> = installed.iter().map(|i| i.corpus_id.clone()).collect();
    let principal = attached.as_ref().map(|axum::Extension(p)| &p.0);
    let readable_local: HashSet<String> =
        crate::oicp_evidence::readable_corpora(&state, principal, &installed)
            .into_iter()
            .collect();

    // Step 2 (the peer roster) is the mesh's; cut (module record). The
    // reachable set is what this caller may read here.
    let target_corpora_if_unconstrained = readable_local.clone();
    tracing::info!(
        local_corpora = ?local_corpora,
        "knowledge: search plan — local view (the port has no peers)"
    );

    // Step 3: resolve the actual target set. If the caller passed
    // `corpora`, honour it; otherwise search every corpus reachable
    // on the mesh (local OR peer-hosted).
    // What the CALLER named, kept for the response envelope: `target_corpora`
    // below loses the distinction between "asked for these" and "asked for
    // everything", and the envelope needs it to tell an unserved corpus from
    // one that was never in scope.
    let requested_corpora: Option<Vec<String>> = match &request.corpora {
        Some(c) if !c.is_empty() => Some(c.clone()),
        _ => None,
    };
    let target_corpora: HashSet<String> = match &request.corpora {
        Some(c) if !c.is_empty() => c.iter().cloned().collect(),
        _ => target_corpora_if_unconstrained,
    };

    // Step 4: search locally for target corpora we host.
    let local_targets: Vec<String> = target_corpora
        .iter()
        .filter(|c| readable_local.contains(*c))
        .cloned()
        .collect();
    let unreadable = target_corpora
        .iter()
        .filter(|c| local_corpora.contains(*c) && !readable_local.contains(*c))
        .count();
    if unreadable > 0 {
        tracing::debug!(
            unreadable,
            "knowledge: held here, outside this caller's read scope; not searched"
        );
    }
    SearchStage::Admission.emit(
        admitted_at.elapsed().saturating_sub(embedding),
        None,
        local_targets.len(),
    );
    let mut all_results: Vec<KnowledgeResult> = Vec::new();
    let mut corpora_searched: HashSet<String> = HashSet::new();
    let mut corpora_unavailable: HashSet<String> = HashSet::new();

    if !local_targets.is_empty() {
        if let Some(engine) = state.inner.node.corpus_engine.as_ref() {
            for corpus_id in &local_targets {
                match engine.open_index_for_corpus(corpus_id).await {
                    Ok(index) => match crate::evidence_scope::search_corpus(
                        &index,
                        corpus_id,
                        &request.query_embedding,
                        &request.query_text,
                        limit,
                        &scope,
                    )
                    .await
                    {
                        Ok(results) => {
                            corpora_searched.insert(corpus_id.clone());
                            // Each hit carries its text's record (v0.5 §3)
                            // and its range of it (v0.6 §2.8).
                            all_results.extend(results);
                        }
                        Err(e) => {
                            tracing::warn!(
                                corpus = corpus_id,
                                error = %e,
                                "knowledge: local search failed"
                            );
                            corpora_unavailable.insert(corpus_id.clone());
                        }
                    },
                    Err(e) => {
                        tracing::warn!(
                            corpus = corpus_id,
                            error = %e,
                            "knowledge: open_index_for_corpus failed"
                        );
                        corpora_unavailable.insert(corpus_id.clone());
                    }
                }
            }
        }
    }

    // Step 5 (the peer fan-out) is the mesh's; cut (module record).

    let searched: Vec<String> = corpora_searched.iter().cloned().collect();
    let (status, Json(mut reply)) = build_response(
        all_results,
        corpora_searched,
        corpora_unavailable,
        requested_corpora.as_deref(),
        limit,
        &scope,
    );
    // v0.8 §2.22: a named text no corpus searched holds is named.
    if let Some(engine) = state.inner.node.corpus_engine.as_ref() {
        reply.documents_unavailable =
            crate::evidence_scope::documents_unavailable(engine.as_ref(), &searched, &scope).await;
    }
    reply.served = crate::served::so_far();
    (status, Json(reply))
}

fn build_response(
    mut all_results: Vec<KnowledgeResult>,
    corpora_searched: HashSet<String>,
    mut corpora_unavailable: HashSet<String>,
    requested: Option<&[String]>,
    limit: usize,
    scope: &crate::evidence_scope::Scope,
) -> (StatusCode, Json<KnowledgeSearchResponse>) {
    // v0.6 §2.8: under a `documents` filter only hits naming one of its texts
    // are returned. Local hits are scoped inside the index; this holds a
    // peer's to the same law, one that predates the filter and searched the
    // whole corpus included, and drops any hit naming no text. v0.8 §2.22:
    // likewise any hit overlapping an excluded range, or of an excluded text
    // with no span to say where it stands.
    if let Some(named) = scope.documents() {
        let before = all_results.len();
        all_results.retain(|r| {
            r.document
                .as_ref()
                .and_then(|d| Sha256Hash::from_hex(&d.text_sha256))
                .is_some_and(|h| named.contains(&h))
        });
        if all_results.len() < before {
            tracing::debug!(
                dropped = before - all_results.len(),
                "knowledge: hits outside the `documents` scope dropped"
            );
        }
    }
    if scope.excludes() {
        all_results.retain(|r| scope.admits_hit(r));
    }
    // Dedupe: keep the highest-scored entry for each (corpus, content).
    all_results.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut seen: HashSet<(String, String)> = HashSet::new();
    all_results.retain(|r| seen.insert((r.corpus_id.clone(), r.content.clone())));
    all_results.truncate(limit);

    // A NAMED CORPUS THAT NOBODY SEARCHED IS UNAVAILABLE, NOT EMPTY.
    //
    // The two loss families above only cover corpora somebody TRIED: a local
    // index that failed to open, or a peer that was dialed and did not serve.
    // A corpus the caller asked for that no live member advertises is in
    // neither — it never reached `fanout_jobs`, so the response came back
    // well-shaped, `results: []`, `corpora_unavailable: []`. Indistinguishable
    // from "searched it, found nothing".
    //
    // Measured 2026-08-29 on flight 49188146: a rented peer asked for `sep`,
    // the founder was switched to `query_sharing = false`, and the pod's next
    // query returned exactly that shape — zero hits, nothing flagged. The same
    // shape appears whenever the hosting peer simply goes offline mid-run,
    // which is the failure this whole path is supposed to make visible: a
    // measurement scored on a pool a corpus fell out of, reported as a number
    // (ARCH §18.3 — absence is REPORTED, never defaulted).
    //
    // Only for an EXPLICIT corpus list. An unconstrained request means "search
    // whatever the mesh can reach", and nothing can be missing from that.
    //
    // A corpus nobody even TRIED is additionally named in `corpora_unhosted`:
    // no member advertises it, which is a different fact from "its host is
    // offline" and must read differently (ring-room bar
    // ra-room-answer-names-the-machine).
    let mut corpora_unhosted: HashSet<String> = HashSet::new();
    if let Some(named) = requested {
        for c in named {
            if !corpora_searched.contains(c) && corpora_unavailable.insert(c.clone()) {
                corpora_unhosted.insert(c.clone());
            }
        }
    }
    if !corpora_unhosted.is_empty() {
        tracing::info!(
            unhosted = ?corpora_unhosted,
            "knowledge: named corpora no live member hosts"
        );
    }

    // Corpora that appear in `unavailable` but also appear in
    // `searched` shouldn't be flagged — a replica found it even if a
    // primary missed.
    for c in &corpora_searched {
        corpora_unavailable.remove(c);
    }

    (
        StatusCode::OK,
        Json(KnowledgeSearchResponse {
            results: all_results,
            corpora_searched: corpora_searched.into_iter().collect(),
            corpora_unavailable: corpora_unavailable.into_iter().collect(),
            corpora_unhosted: corpora_unhosted.into_iter().collect(),
            total_chunks_searched: None,
            ..Default::default()
        }),
    )
}
