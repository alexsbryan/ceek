// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai svrn/crates/sovereign-daemon/src/routes_oicp.rs@4b029d3d0
//! Campaign record (port-corpus-routes): `GET /oicp/v1/capabilities` over
//! the port's state. Cut, as the mesh's: the hub path's model rows (the
//! inference store's models, plan and llama-server addresses, and
//! `synthesize_default_claims` that shaped them), the federation peers, the
//! mesh name (the provider is named by this host's manifest,
//! `state::Manifest`), and the per-peer affinity multiplier
//! (`apply_peer_preference`, read from the mesh store).
use axum::extract::{Extension, State};
use axum::response::{IntoResponse, Response};
use axum::Json;

use oicp_types::features::{self, EMBEDDED_FEATURES};
use oicp_types::{
    CorpusDescriptor, EvidenceEndpoints, IngestEndpoints, KnowledgeManifest, ProviderInfo,
    ProviderManifest, ProviderType, OICP_VERSION,
};

use crate::state::AppState;

// `EMBEDDED_FEATURES` lives in `oicp-types::features` (moved by domains
// REVIEW-build-serving-move-synthesis): the serving host's gossip manifest
// (`oicp_synthesis::build_self_manifest`) reads the identical set, and the
// host may not name `sovereign-api` (SERVING_BOUNDARY.md rule 4). Imported
// above through the `oicp_types::features` re-export — one
// source of truth for "what the embedded path can do" (SLOT_POLICY §6).

/// Conservative feature set for the standalone-Commonwealth orchestrator
/// path, which may front heterogeneous backends: only what any
/// OpenAI-compatible server reliably honours. The same list a hosted engine
/// advertises over the mesh (`oicp_synthesis::build_self_manifest`).
const HUB_FEATURES: &[&str] = features::OPENAI_COMPATIBLE_FEATURES;

// NOTE: `features::MODEL_FINGERPRINT` is intentionally NOT advertised
// yet. We populate `ProviderModel.fingerprint` below (harmless extra
// data a client may read), but the feature's contract (§6) also requires
// the concrete model's fingerprint to be echoed in every response's OICP
// meta — that response-echo, and the PhaseCache keying that consumes it,
// land together in the behavior-change phase. Advertise the feature there.

/// Opaque model fingerprint (OICP v0.4 §6): changes when the served
/// weights / quantization / template change, so a client can key
/// model-dependent caches on `(id, fingerprint)`. Synthesized from the
/// stable identity a manifest already carries — id, quantization, size.
/// Alias rows (`primary` / `fast`) carry no quant/size and fall back to
/// the bare id; the concrete model rows they front carry the real ones,
/// and a response's `model` field resolves to a concrete id (§6).
pub(crate) fn synthesize_fingerprint(
    id: &str,
    quantization: Option<&str>,
    size_gb: Option<f32>,
) -> String {
    match (quantization.filter(|q| !q.is_empty()), size_gb) {
        (Some(q), Some(gb)) => format!("{id}@{q}#{gb:.3}"),
        (Some(q), None) => format!("{id}@{q}"),
        (None, Some(gb)) => format!("{id}#{gb:.3}"),
        (None, None) => id.to_string(),
    }
}

/// Whether consult is offered, and whether its replies carry facts.
#[derive(Clone, Copy)]
struct Consults {
    offered: bool,
    facts: bool,
}

/// Apply OICP v0.4 additive enrichment to an outbound manifest (§2/§4/§5/§6),
/// on BOTH the local-inference and hub-synthesized paths so a client sees
/// identical v0.4 posture regardless of daemon shape: advertise the
/// honoured `features`, stamp per-model fingerprints, publish the local
/// embed model (with its query-instruction prefix), and — when a corpus
/// engine is wired — advertise the ingest endpoints (§5) that
/// `routes_oicp_ingest` serves.
async fn apply_v04_enrichment(
    state: &AppState,
    embedded: bool,
    proves: bool,
    consults: Consults,
    manifest: &mut ProviderManifest,
) {
    let (consults, facts) = (consults.offered, consults.facts);
    // §2 features.
    let mut feats: Vec<String> = if embedded {
        EMBEDDED_FEATURES
    } else {
        HUB_FEATURES
    }
    .iter()
    .map(|s| s.to_string())
    .collect();
    // v0.5 §5.1: a presented named credential decides, from any address, on
    // every route `client_auth` guards (`client_principal::presented`).
    // Structural on this daemon, so unconditional.
    feats.push(features::AUTH_NAMED_CLIENT.to_string());

    // §5 ingest surface — advertised iff a corpus engine is wired on this
    // node (the routes 503 without one). The `knowledge.ingest` endpoints
    // and these feature strings MUST travel together, so they are derived
    // in one place: the `.then` both pushes the features and yields the
    // endpoints, or neither happens.
    let ingest = state.inner.node.corpus_engine.is_some().then(|| {
        feats.push(features::INGEST_V1.to_string());
        feats.push(features::INGEST_RECIPE_TEST.to_string());
        // v0.5 §4: install accepts `recipe_toml` (`routes_oicp_ingest`).
        feats.push(features::INGEST_RECIPE.to_string());
        // v0.6 §2.9: progress lists installs from their spawn and each
        // install's documents (`routes_oicp_ingest::corpus_progress`).
        feats.push(features::INGEST_DOCUMENTS.to_string());
        // v0.6 §2.14: a declared transcript is read by turn at ingest
        // (`recipe_documents::DeclaredMetadata::read`); its turns' locators
        // are served with `knowledge:locator`, advertised below on the same
        // condition.
        feats.push(features::INGEST_TRANSCRIPTS.to_string());
        // v0.6 §2.16: an install that allows lookups gets its documents'
        // records by identifier (`records_by_identifier`), listed on progress
        // and on hits.
        feats.push(features::INGEST_LOOKUPS.to_string());
        // v0.8 §2.23: an install takes the privacy envelope, and its
        // progress names where its calls are served (`served`).
        feats.push(features::INGEST_SERVED.to_string());
        IngestEndpoints {
            install_endpoint: "/oicp/v1/corpus/install".into(),
            progress_endpoint: "/oicp/v1/corpus/progress".into(),
            test_endpoint: Some("/oicp/v1/recipe/test".into()),
            // v0.6 §2.12: the bound the install route reads to (`server.rs`).
            max_install_bytes: Some(crate::routes_oicp_ingest::MAX_INSTALL_BYTES as u64),
        }
    });
    // v0.5 §2.2-2.3 stored texts, read by name and aligned against, on the
    // same condition: each feature and its endpoint are derived together or
    // not at all. `evidence:align` requires `evidence:text`: an alignment's
    // span is only checkable by reading its text back.
    let evidence = state.inner.node.corpus_engine.is_some().then(|| {
        feats.push(features::EVIDENCE_TEXT.to_string());
        feats.push(features::EVIDENCE_ALIGN.to_string());
        // v0.6 §2.6: verify, mounted beside align on the same condition.
        feats.push(features::EVIDENCE_VERIFY.to_string());
        // v0.6 §2.10: verify's decisions are journaled and correctable
        // (`routes_oicp_verify_journal`).
        feats.push(features::EVIDENCE_VERIFY_CORRECTIONS.to_string());
        // §3: every local hit carries its text's record
        // (`oicp_evidence::knowledge_results`).
        feats.push(features::KNOWLEDGE_DOCUMENT.to_string());
        // v0.6 §2.8: search scoped by text name, inside the index
        // (`oicp_evidence::search_corpus`), and every hit's range of its
        // text located at serve time (`oicp_evidence::span_of`).
        feats.push(features::KNOWLEDGE_SCOPED.to_string());
        feats.push(features::KNOWLEDGE_RANGE.to_string());
        // v0.6 §2.13: every span carries the locator its text's writer kept
        // beside it (`oicp_evidence::locator_at`): a transcript's turns today.
        feats.push(features::KNOWLEDGE_LOCATOR.to_string());
        // v0.6 §2.17: search and verify run under their `priority`, held at
        // the embed slot and the generation slots' admission
        // (`sovereign_inference::priority_gate`).
        feats.push(features::KNOWLEDGE_PRIORITY.to_string());
        // v0.6 §2.11: sentences from the sentence index
        // (`routes_knowledge_sentences`), scored by the data file's scorer,
        // advertised beside it below; not offered when the file does not read.
        if state.inner.node.sentences.config().is_ok() {
            feats.push(features::KNOWLEDGE_SENTENCES.to_string());
            // v0.6 §2.11: a passages reply places each waiting corpus in the
            // worker's queue (`sentence_index::queue::places`).
            feats.push(features::KNOWLEDGE_SENTENCE_QUEUE.to_string());
            // v0.6 §2.15: verify reads its candidates through that sentence
            // search, under the same data file's floor (`routes_oicp_verify`).
            feats.push(features::EVIDENCE_VERIFY_SENTENCES.to_string());
        }
        // v0.7 §2.19: proofs, from the `judge` tier's `judge/prove` rung,
        // where its model calls are layered on (`routes_oicp_verify_prove`).
        if proves {
            feats.push(features::EVIDENCE_VERIFY_PROOFS.to_string());
        }
        // v0.7 §2.20: consult, where its models are layered on
        // (`routes_oicp_verify::consult_route`).
        if consults {
            feats.push(features::EVIDENCE_CONSULT.to_string());
        }
        // consult's facts, where its host composes the facts profile
        // (`consult::host`; zoracite c12-stages-skeleton).
        if facts {
            feats.push(features::CONSULT_FACTS.to_string());
        }
        // v0.8 §2.21: the identity report, its held read and `identity` on
        // every verify, align and consult reply (`routes_oicp_identity`),
        // wherever the evidence routes are.
        feats.push(features::EVIDENCE_IDENTITY.to_string());
        // v0.8 §2.22: align, verify and consult scoped by `documents`, and
        // every evidence route and search honouring `exclude`
        // (`evidence_scope`), wherever `knowledge:scoped` is, above.
        feats.push(features::EVIDENCE_SCOPED.to_string());
        // v0.8 §2.23: search, align, verify and consult take the privacy
        // envelope, and each reply names where its calls were served
        // (`served`), wherever the evidence routes are.
        feats.push(features::EVIDENCE_SERVED.to_string());
        EvidenceEndpoints {
            text_endpoint: crate::routes_oicp_text::TEXT_ENDPOINT.into(),
            align_endpoint: Some("/oicp/v1/align".into()),
            verify_endpoint: Some(crate::routes_oicp_verify::VERIFY_ENDPOINT.into()),
            verify_tiers: crate::routes_oicp_verify::tiers(proves),
            verify_correction_endpoint: Some(
                crate::routes_oicp_verify_journal::VERIFY_CORRECTION_ENDPOINT.into(),
            ),
            consult_endpoint: consults.then(|| oicp_types::consult::CONSULT_ENDPOINT.into()),
            identity_endpoint: Some(crate::routes_oicp_identity::IDENTITY_ENDPOINT.into()),
        }
    });
    manifest.features = feats;

    // §6 per-model fingerprints (leave any already set by the source).
    for model in &mut manifest.models {
        if model.fingerprint.is_none() {
            model.fingerprint = Some(synthesize_fingerprint(
                &model.id,
                model.quantization.as_deref(),
                model.size_gb,
            ));
        }
    }

    // §4 embed-model completeness + §5 ingest endpoints, both published in
    // the knowledge section. The embed model (with its v0.4 query-
    // instruction prefix) already lives in the inference store, set by the
    // daemon at bootstrap; a client reconstructs bit-compatible query
    // embeddings from it for federated search.
    let Ok(embed_model) = state.local_embed_model().await;
    // v0.6 §2.11: the scorer the data file names, iff the feature is offered.
    let sentence_scorer = state
        .inner
        .node
        .sentences
        .config()
        .ok()
        .filter(|_| {
            manifest
                .features
                .iter()
                .any(|f| f == features::KNOWLEDGE_SENTENCES)
        })
        .map(|c| c.scorer);
    if embed_model.is_some() || ingest.is_some() || evidence.is_some() {
        match &mut manifest.knowledge {
            Some(k) => {
                if embed_model.is_some() {
                    k.embed_model = embed_model;
                }
                if ingest.is_some() {
                    k.ingest = ingest;
                }
                if evidence.is_some() {
                    k.evidence = evidence;
                }
                k.sentence_scorer = sentence_scorer;
            }
            None => {
                manifest.knowledge = Some(KnowledgeManifest {
                    corpora: Vec::new(),
                    search_endpoint: "/v1/knowledge/search".into(),
                    embed_model,
                    ingest,
                    evidence,
                    sentence_scorer,
                });
            }
        }
    }
}

/// GET /oicp/v1/capabilities — OICP provider manifest per spec §4.
///
/// Upstream reads the optional `X-Node-Id` request header and applies any
/// per-peer affinity multiplier from the mesh store; the port has no peers
/// to prefer (module note), so the manifest goes out as built.
pub async fn capabilities(
    State(state): State<AppState>,
    prover: Option<Extension<crate::routes_oicp_verify_prove::Prover>>,
    consulting: Option<Extension<crate::routes_oicp_verify::consult_route::Consulting>>,
) -> Response {
    let proves = prover.is_some();
    let consults = Consults {
        offered: consulting.is_some(),
        facts: consulting.as_ref().is_some_and(|Extension(c)| c.facts()),
    };
    // If we have a local inference service (Sovereign's
    // EmbeddedLlamaCpp), prefer its manifest — that's the one
    // that actually reflects what we can serve. The scheduler-
    // based manifest below is for the standalone Commonwealth
    // daemon where llama-servers are spawned by the orchestrator;
    // in the Sovereign+mesh embed, those are empty.
    if let Some(local) = state.inner.serving.local_inference.as_ref() {
        if let Some(mut manifest) = local.provider_manifest() {
            // Upstream names the provider by the mesh name; the port by
            // this host's manifest.
            if manifest.provider.is_none() {
                manifest.provider = Some(ProviderInfo {
                    name: Some(state.inner.manifest.name.clone()),
                    provider_type: Some(ProviderType::Mesh),
                });
            }
            apply_v04_enrichment(&state, true, proves, consults, &mut manifest).await;
            tracing::debug!(
                features = manifest.features.len(),
                "capabilities: the local inference manifest"
            );
            return Json(manifest).into_response();
        }
    }

    // Upstream's hub path lists the inference store's models here; the
    // port's models are svrn's, over HTTP (`state::ModelClient`), and are
    // not listed (module note). The knowledge section is the same.
    let mut manifest = ProviderManifest {
        oicp_version: OICP_VERSION.to_string(),
        provider: Some(ProviderInfo {
            name: Some(state.inner.manifest.name.clone()),
            provider_type: Some(ProviderType::Mesh),
        }),
        models: Vec::new(),
        knowledge: Some(KnowledgeManifest {
            corpora: Vec::<CorpusDescriptor>::new(),
            search_endpoint: "/v1/knowledge/search".into(),
            embed_model: None,
            ingest: None,
            evidence: None,
            sentence_scorer: None,
        }),
        federation: None,
        features: Vec::new(),
    };
    apply_v04_enrichment(&state, false, proves, consults, &mut manifest).await;
    tracing::debug!(
        features = manifest.features.len(),
        "capabilities: the hub manifest, no model rows on this host"
    );
    Json(manifest).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprint_distinguishes_quant_and_size() {
        // §6: the fingerprint must change when quant/size change, and
        // fall back to the bare id when neither is known (alias rows).
        let a = synthesize_fingerprint("qwen3-9b", Some("Q4_K_M"), Some(5.2));
        let b = synthesize_fingerprint("qwen3-9b", Some("Q6_K"), Some(7.1));
        let c = synthesize_fingerprint("qwen3-9b", None, None);
        assert_ne!(a, b, "different quant/size ⇒ different fingerprint");
        assert_eq!(c, "qwen3-9b", "alias row falls back to id");
        // Empty-string quant (the ModelInfo default) is treated as absent.
        assert_eq!(synthesize_fingerprint("m", Some(""), None), "m");
    }

    #[test]
    fn feature_sets_are_registered_and_hub_is_a_subset() {
        for f in EMBEDDED_FEATURES.iter().chain(HUB_FEATURES) {
            assert!(
                features::is_valid(f),
                "advertised feature {f} is registered"
            );
        }
        // The hub is more conservative than embedded: every hub feature
        // is also honoured by the embedded path.
        for f in HUB_FEATURES {
            assert!(EMBEDDED_FEATURES.contains(f), "hub feature {f} ⊆ embedded");
        }
        // Lark + allow-lists are embedded-only.
        assert!(!HUB_FEATURES.contains(&features::CONSTRAINT_LARK));
    }
}
