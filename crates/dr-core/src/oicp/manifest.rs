// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai shared/crates/oicp-types/src/manifest.rs@4b029d3d0
//! Provider manifest schema (v0.3 §4, v0.4 §2): model advertisement,
//! embed-model compatibility, knowledge plane, federation, and the
//! feature-string vocabulary.

//!
//! Campaign record (cec-s1-1-dr-loop): the DR core carries the `features`
//! vocabulary only — `completion.rs` and `forced_choice.rs` name
//! `features::X_FORCED_CHOICE{,_WAVE}`. The manifest schema below it
//! (`ProviderManifest` .. `FederatedMeshDescriptor`, the v0.3 §4 provider
//! advertisement) reaches the evidence, ingest and knowledge planes and is
//! the live port's (`dr-live`, PORT_INVENTORY `oicp-client`), not the
//! loop's; it is the named cut, with its `use` lines and the tests that
//! build a manifest. The `features` block and its two tests are verbatim.

// -----------------------------------------------------------------
// v0.4 §2.1 — Feature advertisement vocabulary
// -----------------------------------------------------------------

/// Registered feature strings for [`ProviderManifest::features`] (v0.4
/// §2.1). A host advertises the request-level capabilities it honours
/// so a decoupled client can negotiate (§3) instead of guessing.
/// Extension features carry the `x:` prefix; unknown features are
/// preserved verbatim and treated as absent by clients.
pub mod features {
    /// `response_format: {type: "json_schema"}` is grammar-enforced —
    /// output is guaranteed to validate against the supplied schema.
    pub const CONSTRAINT_JSON_SCHEMA: &str = "constraint:json_schema";
    /// `response_format: {type: "json_object"}` guarantees syntactically
    /// valid JSON (no schema-conformance guarantee).
    pub const CONSTRAINT_JSON_OBJECT: &str = "constraint:json_object";
    /// The `lark_grammar` body field is honoured; output is guaranteed
    /// to be in the grammar's language. More expressive than JSON Schema.
    pub const CONSTRAINT_LARK: &str = "constraint:lark";
    /// The `url_allowlist` sampler constraint is honoured.
    pub const CONSTRAINT_ALLOWLIST_URL: &str = "constraint:allowlist:url";
    /// The `evidence_id_allowlist` sampler constraint is honoured.
    pub const CONSTRAINT_ALLOWLIST_EVIDENCE_ID: &str = "constraint:allowlist:evidence_id";
    /// The `cmd_prefix` / `assistant_prefix` sampler constraints are honoured.
    pub const CONSTRAINT_ALLOWLIST_CMD_PREFIX: &str = "constraint:allowlist:cmd_prefix";
    /// The `think_budget` body field (a reasoning-token cap) is honoured.
    pub const THINK_BUDGET: &str = "think_budget";
    /// The `oicp` request envelope ([`InferenceRequirements`]) is
    /// consumed for routing.
    pub const OICP_REQUEST_PROPERTIES: &str = "oicp:request_properties";
    /// The §5 ingest extension (install + progress) is mounted; MUST
    /// co-occur with a populated `knowledge.ingest`.
    pub const INGEST_V1: &str = "ingest:v1";
    /// The §5.4 recipe-test endpoint is mounted; MUST co-occur with
    /// `knowledge.ingest.test_endpoint`.
    pub const INGEST_RECIPE_TEST: &str = "ingest:recipe_test";
    /// v0.6 §2.9: progress lists every install from its spawn and, once it
    /// has returned, each document it read, ready or failed; requires
    /// `ingest:v1`.
    pub const INGEST_DOCUMENTS: &str = "ingest:documents";
    /// v0.6 §2.16: for an install that allows it, a document's DOI or ISBN
    /// is looked up and the record merged under its declared metadata,
    /// listed on progress and on its hits; requires `ingest:documents` and
    /// `ingest:recipe`.
    pub const INGEST_LOOKUPS: &str = "ingest:lookups";
    /// §6 fingerprints are populated on manifest models and echoed in
    /// response metadata.
    pub const MODEL_FINGERPRINT: &str = "model_fingerprint";
    /// v0.5 §2.2: texts are stored and `knowledge.evidence.text_endpoint`
    /// reads them; MUST co-occur with a populated `knowledge.evidence`.
    pub const EVIDENCE_TEXT: &str = "evidence:text";
    /// v0.5 §2.3: `knowledge.evidence.align_endpoint` aligns a quote against
    /// stored texts; MUST co-occur with that endpoint.
    pub const EVIDENCE_ALIGN: &str = "evidence:align";
    /// v0.6 §2.6: `knowledge.evidence.verify_endpoint` judges a unit against
    /// stored texts at the tiers `verify_tiers` names; MUST co-occur with
    /// that endpoint.
    pub const EVIDENCE_VERIFY: &str = "evidence:verify";
    /// v0.6 §2.10: `knowledge.evidence.verify_correction_endpoint` takes a
    /// client's correction of a verify decision; requires
    /// `evidence:verify`.
    pub const EVIDENCE_VERIFY_CORRECTIONS: &str = "evidence:verify_corrections";
    /// v0.6 §2.15: verify retrieves a claim's candidates through sentence
    /// search, names its specifics by kind, and decides nothing from the
    /// fast tier's literal miss; requires `evidence:verify` and
    /// `knowledge:sentences`.
    pub const EVIDENCE_VERIFY_SENTENCES: &str = "evidence:verify_sentences";
    /// v0.5 §3: knowledge-search hits carry `document`.
    pub const KNOWLEDGE_DOCUMENT: &str = "knowledge:document";
    /// v0.6 §2.8: knowledge search takes `documents`, the text names its
    /// hits must be cut from; requires `knowledge:document`.
    pub const KNOWLEDGE_SCOPED: &str = "knowledge:scoped";
    /// v0.6 §2.8: every knowledge-search hit carries `span`, its range of
    /// its stored text, or names why not in `span_absent`; requires
    /// `knowledge:document`.
    pub const KNOWLEDGE_RANGE: &str = "knowledge:range";
    /// v0.6 §2.11: knowledge search takes `granularity: sentence` and
    /// answers sentences ranked by `knowledge.sentence_scorer`; requires
    /// `knowledge:range` and `knowledge:scoped`.
    pub const KNOWLEDGE_SENTENCES: &str = "knowledge:sentences";
    /// v0.6 §2.11: a sentence reply on the `passages` route names, per
    /// scoped corpus with sentences waiting, its place in the host's
    /// embedding queue (`sentence_queue`); requires `knowledge:sentences`.
    pub const KNOWLEDGE_SENTENCE_QUEUE: &str = "knowledge:sentence_queue";
    /// v0.6 §2.13: every span carries `locator` where the extraction that
    /// stored its text found one, the plain-text extractor's heading paths
    /// by that section's rule; requires `knowledge:range`.
    pub const KNOWLEDGE_LOCATOR: &str = "knowledge:locator";
    /// v0.6 §2.17: knowledge search, and verify where offered, take
    /// `priority`; while an `interactive` request's model work is in flight a
    /// `background` request starts none.
    pub const KNOWLEDGE_PRIORITY: &str = "knowledge:priority";
    /// v0.6 §2.14: a recipe `[[document]]` takes `format = "transcript"`,
    /// read by turn, each turn's start and speaker its spans' locator;
    /// requires `knowledge:locator` and `ingest:recipe`.
    pub const INGEST_TRANSCRIPTS: &str = "ingest:transcripts";
    /// v0.5 §4: install accepts `recipe_toml`; requires `ingest:v1`.
    pub const INGEST_RECIPE: &str = "ingest:recipe";
    /// v0.5 §5.1: a presented named credential is honoured, and a bogus
    /// one refused, from any address.
    pub const AUTH_NAMED_CLIENT: &str = "auth:named_client";

    /// Extension (§4.3): a request may carry the forced-choice sentinel
    /// (`structured_output: {"x_forced_choice": true, "enum": [...]}`) and
    /// the host returns a calibrated next-token distribution over the
    /// candidate labels in ONE forward pass instead of K sampling draws.
    /// Deliberately an `x:` extension, NOT a `REGISTERED` string — it is a
    /// Commonwealth-local capability pending a spec revision, so
    /// `is_valid` admits it via the `x:` prefix without touching the
    /// conformance registry. Advertised in `EMBEDDED_FEATURES`; the mesh
    /// scheduler excludes peers that don't advertise it from forced-choice
    /// dispatch (SLOT_POLICY §6).
    pub const X_FORCED_CHOICE: &str = "x:forced_choice";

    /// Extension: a request may carry a forced-choice WAVE
    /// (`structured_output: {"x_forced_choice_wave": [...]}`, built by
    /// `forced_choice::wave`): several closed questions over one shared
    /// prompt, answered as a list of distributions off one decoded state.
    /// A host that does not advertise it would read the body as an ordinary
    /// schema, so routing excludes it (`CompletionRequest::forced_choice_feature`).
    pub const X_FORCED_CHOICE_WAVE: &str = "x:forced_choice_wave";

    /// OICP v0.4 §2.1 features the *embedded* llama.cpp inference path
    /// honours. The embedded sampler enforces JSON-Schema and Lark grammars
    /// and the sampler allow-lists, consumes the `oicp` request envelope,
    /// honours `think_budget`, and stamps model fingerprints — the full set.
    ///
    /// One source of truth for "what the embedded path can do": the HTTP
    /// `/oicp/v1/capabilities` route (`sovereign-api`'s `routes_oicp::
    /// apply_v04_enrichment`) and the mesh gossip manifest
    /// (`sovereign-serving-host`'s `oicp_synthesis::build_self_manifest`)
    /// both advertise this identical set rather than re-deriving it
    /// (SLOT_POLICY §6). It lives here, in the shared leaf both sides already
    /// name, because the host may not reach the API crate (SERVING_BOUNDARY.md
    /// rule 4) and the API crate may not reach the host.
    pub const EMBEDDED_FEATURES: &[&str] = &[
        CONSTRAINT_JSON_SCHEMA,
        CONSTRAINT_JSON_OBJECT,
        CONSTRAINT_LARK,
        CONSTRAINT_ALLOWLIST_URL,
        CONSTRAINT_ALLOWLIST_EVIDENCE_ID,
        CONSTRAINT_ALLOWLIST_CMD_PREFIX,
        THINK_BUDGET,
        OICP_REQUEST_PROPERTIES,
        // Commonwealth-local: the embedded path answers the forced-choice
        // sentinel with a one-pass calibrated distribution (see model_slot).
        X_FORCED_CHOICE,
        // ... and a wave of them off one decoded prompt (model_slot, decide_wave).
        X_FORCED_CHOICE_WAVE,
    ];

    /// What an OpenAI-compatible backend honours whatever is behind it (a
    /// spawned llama-server, a hosted vendor): structured output and the
    /// routing envelope. Lark grammars, the sampler allow-lists and the
    /// forced-choice sentinel are the embedded path's alone.
    pub const OPENAI_COMPATIBLE_FEATURES: &[&str] = &[
        CONSTRAINT_JSON_SCHEMA,
        CONSTRAINT_JSON_OBJECT,
        OICP_REQUEST_PROPERTIES,
    ];

    /// Extension-feature prefix (§2.1). A host MAY advertise
    /// `x:`-prefixed features not registered in this crate build.
    pub const EXTENSION_PREFIX: &str = "x:";

    /// Every feature this crate build knows how to name. Grows by spec
    /// revision; a host MAY advertise `x:`-prefixed features not listed.
    pub const REGISTERED: &[&str] = &[
        CONSTRAINT_JSON_SCHEMA,
        CONSTRAINT_JSON_OBJECT,
        CONSTRAINT_LARK,
        CONSTRAINT_ALLOWLIST_URL,
        CONSTRAINT_ALLOWLIST_EVIDENCE_ID,
        CONSTRAINT_ALLOWLIST_CMD_PREFIX,
        THINK_BUDGET,
        OICP_REQUEST_PROPERTIES,
        INGEST_V1,
        INGEST_RECIPE_TEST,
        INGEST_DOCUMENTS,
        INGEST_LOOKUPS,
        MODEL_FINGERPRINT,
        EVIDENCE_TEXT,
        EVIDENCE_ALIGN,
        EVIDENCE_VERIFY,
        EVIDENCE_VERIFY_CORRECTIONS,
        EVIDENCE_VERIFY_SENTENCES,
        KNOWLEDGE_DOCUMENT,
        KNOWLEDGE_SCOPED,
        KNOWLEDGE_RANGE,
        KNOWLEDGE_SENTENCES,
        KNOWLEDGE_SENTENCE_QUEUE,
        KNOWLEDGE_LOCATOR,
        KNOWLEDGE_PRIORITY,
        INGEST_TRANSCRIPTS,
        INGEST_RECIPE,
        AUTH_NAMED_CLIENT,
    ];

    /// True iff `f` is a registered feature string or a well-formed
    /// `x:`-prefixed extension feature (non-empty tag). This is the
    /// validity predicate the conformance suite's `manifest.features`
    /// check applies.
    pub fn is_valid(f: &str) -> bool {
        REGISTERED.contains(&f)
            || f.strip_prefix(EXTENSION_PREFIX)
                .is_some_and(|tag| !tag.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn features_validity_predicate() {
        assert!(features::is_valid(features::CONSTRAINT_JSON_SCHEMA));
        assert!(features::is_valid(features::INGEST_V1));
        assert!(features::is_valid("x:prose"), "well-formed extension");
        assert!(!features::is_valid("x:"), "empty extension tag is invalid");
        assert!(!features::is_valid("bogus"), "unregistered bare feature");
    }

    // ───── v0.5 additivity ─────────────────────────────────

    #[test]
    fn v05_features_are_registered() {
        for f in [
            features::EVIDENCE_TEXT,
            features::EVIDENCE_ALIGN,
            features::KNOWLEDGE_DOCUMENT,
            features::INGEST_RECIPE,
            features::AUTH_NAMED_CLIENT,
        ] {
            assert!(features::REGISTERED.contains(&f), "{f} not registered");
            assert!(features::is_valid(f));
            assert!(
                !features::EMBEDDED_FEATURES.contains(&f)
                    && !features::OPENAI_COMPATIBLE_FEATURES.contains(&f),
                "{f}: registered only; each row's own work turns it on"
            );
        }
    }
}
