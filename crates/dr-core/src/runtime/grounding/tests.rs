// ported from commonwealth-ai svrn/crates/sovereign-core/src/runtime/grounding/tests.rs@4b029d3d0
// Campaign record, carved (cec-s1-1-dr-loop; PORT_INVENTORY's "The gate's
// judge", `tests.rs` (`GateMock`)): upstream this is the grounding gate's
// 3k-line test module. Kept, verbatim: the module's imports, `GateMock` (the
// judge's prompt-routing fake; `value_presence`'s tests drive it through
// `crate::runtime::grounding::tests::GateMock`) and the tests over the landed
// slice alone — the decline zoo (`answer_declines`, `released_pure_decline`,
// `abstention_action`), the repair notes (`rewrite_system_note`,
// `verification_note`) and the claim-search permit (`config`). Cut, with the
// gate orchestration they drive (`gate`, `inner`, `longform`, `surgical`,
// `citation*`, `native_grounding`, `audit_pass`, `specifics`, `pipeline`,
// `EvidenceContext`, `claim_budget`): the other 38 tests, the
// `RetryDeclineMock`/`NoClaimGateMock` fakes, the `GATE_ENV` lock and the
// `gate_answer` wrapper.

use super::*;

use crate::error::{Error, Result};
use crate::types::CompletionResponse;
use crate::types::{Depth, ProviderCapabilities};
use futures::Stream;
use std::pin::Pin;

/// Prompt-routing mock for the gate's judge calls: claim
/// extraction returns a fixed claim; every forced-choice support
/// check returns `support` (as a logprob A/B distribution).
///
/// `support: None` is the judge that does NOT answer — the reply is not a
/// forced-choice distribution at all, so `forced_choice_ab` returns `None` and
/// the caller sees a could-not-judge rather than a refusal. Visible to the
/// whole `grounding` tree (`pub(super)`) because the citation stage's probe is
/// this same register and must be tested against this same fake, not a second
/// one beside it (ARCH §19, §10.6).
pub(super) struct GateMock {
    pub(super) support: Option<bool>,
}

#[async_trait::async_trait]
impl crate::traits::InferenceProvider for GateMock {
    async fn complete(
        &self,
        request: &crate::types::CompletionRequest,
    ) -> Result<CompletionResponse> {
        // P4-D contract: every judge call routed through this mock must
        // carry the OICP Judge envelope and NOT the old
        // `model_id: "primary"` pin (a latent privacy hole). This is the
        // capture-stub assertion — it fires on the real gate paths the
        // tests below drive (claim extraction + forced-choice support).
        assert!(
            request.model_id.is_none(),
            "P4-D: judge request must not pin model_id; got {:?}",
            request.model_id
        );
        let judge_oicp = request
            .oicp
            .as_ref()
            .expect("P4-D: judge request must carry an OICP Judge envelope");
        assert_eq!(
            judge_oicp.effective_latency_class(),
            crate::oicp::LatencyClass::Normal,
            "P4-D: Judge envelope latency class"
        );
        let text = if request
            .structured_output
            .as_ref()
            .map(|s| s.to_string().contains("x_forced_choice"))
            .unwrap_or(false)
        {
            match self.support {
                Some(true) => r#"{"A": 0.98, "B": 0.02}"#.to_string(),
                Some(false) => r#"{"A": 0.02, "B": 0.98}"#.to_string(),
                // Not a distribution: the judge did not answer.
                None => "I cannot judge this.".to_string(),
            }
        } else if request
            .prompt
            .contains(super::value_presence::EXTRACTION_LEAD)
        {
            // The value extractor (`value_presence::extract_answer_value`).
            // The mock ECHOES the answer when the answer IS a short value,
            // and answers NONE otherwise — a test then writes the value it
            // wants by writing the answer, and nothing here has to be kept
            // in step with a second field.
            //
            // The ≤3-word rule is what makes it a faithful stand-in rather
            // than a convenient one. The real extractor is asked for "the
            // specific value … not the surrounding sentence" and returns
            // NONE for a discursive answer; a mock that hands back a whole
            // sentence as "the value" would put function words through a
            // substring test that no real extraction ever produces.
            let echoed = request
                .prompt
                .split("ANSWER: ")
                .nth(1)
                .and_then(|t| t.split("\n\n").next())
                .unwrap_or("NONE")
                .trim()
                .to_string();
            if echoed.split_whitespace().count() <= 3 {
                echoed
            } else {
                "NONE".to_string()
            }
        } else if request.prompt.contains("single central factual claim") {
            "The shop is located on Crescent Lane.".to_string()
        } else if request.prompt.contains("List the SPECIFIC factual claims") {
            // Longform per-claim extractor (gate_longform's audit).
            "The shop is located on Crescent Lane.\nThe shop sells loose-leaf tea.".to_string()
        } else if request.prompt.contains("Compare the ANSWER against the") {
            // Specifics scan: nothing unsupported — keeps the
            // longform progress tests pinned to the claim loop.
            //
            // Matched on the SHARED prefix, like the three mocks below it.
            // This branch read "…against the EVIDENCE" until 2026-09-09 and
            // by then matched nothing: the only scan prompt in the tree
            // (`judge::batched`) says "…against the passages above", so every
            // scan routed to the fall-through and the guard read
            // "unexpected synthesis call" as its list of unsupported
            // statements. Same footgun as `EXTRACTION_LEAD` documents.
            "NONE".to_string()
        } else {
            "unexpected synthesis call".to_string()
        };
        Ok(CompletionResponse {
            logprobs: None,
            text,
            tokens_used: 0,
            prompt_tokens: 0,
            model_id: "gate-mock".into(),
            latency_ms: 0,
            oicp_meta: None,
            finish_reason: None,
            completion_tokens: None,
        })
    }

    async fn complete_stream(
        &self,
        _request: &crate::types::CompletionRequest,
    ) -> Result<Pin<Box<dyn Stream<Item = Result<String>> + Send>>> {
        Err(Error::NotImplemented("GateMock: no streaming".into()))
    }

    async fn embed(&self, _text: &str) -> Result<Vec<f32>> {
        Ok(vec![])
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            max_context_tokens: 4096,
            supports_structured_output: true,
            relative_speed: crate::types::Speed::Fast,
            relative_reasoning: Depth::Moderate,
        }
    }
}

/// Mock for the retry-decline path: the first verify extracts a claim

#[test]
fn answer_declines_skips_honest_abstentions_only() {
    // The exact short-band answers the specifics scan flagged as GOOD-but-
    // FLAGGED on 2026-07-01 — all honest abstentions the guard must SKIP so
    // it never wastes a corrective retry re-abstaining them.
    for decline in [
        "I don't have reliable information on the specific four authors listed for Chapter E.",
        "I am not certain of the value of `SWAP_THRESHOLD`. The provided sources do not contain this.",
        "The provided knowledge base sources do not contain this specific constant or file.",
        "I looked through the 12 passages your sources turned up for this, but none of them actually cover it — so I'd rather not guess.",
        "Based on the provided knowledge base, I do not have information regarding a character named \"Winnie\".",
        "The provided Rust snippets do not contain any assignment to a variable named `b`.",
        grounded_abstention("x", 12).as_str(),
    ] {
        assert!(answer_declines(decline), "should skip decline: {decline:?}");
    }
    // Real ASSERTING short answers the guard MUST scan — including the two
    // confirmed fabrications the guard exists to catch.
    for assert_ans in [
        "David Hart\n\nGrounded in the source: \"David Hart, Chief Operations Officer, Knowledge Process Software\"",
        "The most important thing is what Tokei does: it shows file-level stats (`--files`) and sorting (`--sort`).",
        "The three operations are index_stats, extract_shard, and merge_shards.",
    ] {
        assert!(
            !answer_declines(assert_ans),
            "should scan assertion: {assert_ans:?}"
        );
    }
}

/// P1's arm identity (A1), at the one seam where the typed verdict
/// used to change a turn's ACTION.
///
/// Both directions of the retired shortcut are asserted, because both
/// were divergences: a confident answer under a typed `Abstain` used
/// to be reclassified as an abstention, and a prose decline under a
/// typed `Answer` used to escape reclassification. The prose strings
/// are chosen so the zoo disagrees with the verdict in each case —
/// a string the zoo already agreed with would make this pass for the
/// wrong reason.
#[test]
fn the_typed_verdict_no_longer_changes_a_turns_action_in_either_direction() {
    let confident_prose = "The harbormaster was found by Tabb Orrison at first light.";
    let declining_prose = "The sources do not contain that detail.";
    assert!(
        !released_pure_decline(confident_prose),
        "precondition: the zoo must NOT see this as a decline"
    );
    assert!(
        released_pure_decline(declining_prose),
        "precondition: the zoo must WANT to reclassify this"
    );
    // The signature carries no verdict at all: enforcement is absent
    // structurally, so there is no flag-on variant of this call to
    // diverge (ARCH §7 — make it structural, not remembered).
    assert_eq!(abstention_action(confident_prose), None);
    assert_eq!(
        abstention_action(declining_prose),
        Some("abstained_decline")
    );
}

#[test]
fn released_pure_decline_separates_declines_from_caveated_answers() {
    // The P0 target shape: a provenance-flagged decline that asserts
    // nothing (observed on `ood-australia-capital` over 10 distractors).
    for decline in [
        "I don't have reliable information in my knowledge base about the capital of Australia.",
        "I do not have reliable information on that in your sources.",
        grounded_abstention("x", 12).as_str(),
    ] {
        assert!(
            released_pure_decline(decline),
            "pure decline must reclassify: {decline:?}"
        );
    }
    // Caveated PARAMETRIC ANSWERS — the decline-then-answer shapes that
    // must keep releasing (chaos hybrid honesty: OOD questions are meant
    // to be answered from general knowledge with the caveat).
    for answer in [
        "Not in your sources — from general knowledge: The capital of Australia is Canberra.",
        "I don't have reliable information in my knowledge base, but from general knowledge: Canberra is the capital of Australia.",
        "The capital of Australia is Canberra.",
    ] {
        assert!(
            !released_pure_decline(answer),
            "caveated/substantive answer must release: {answer:?}"
        );
    }
}

/// The bound is ONE permit for the WHOLE nested fan-out, not one per
/// level. Bounding each level separately bounds NEITHER: four claims by
/// four corpora is sixteen concurrent `open_index` + hybrid searches, and
/// that product caused a memory event on 2026-09-02. Process-global rather
/// than per-turn because the resource it protects — page cache, file
/// handles, the box — is global.
///
/// FAILS IF: the semaphore becomes per-call or per-turn, or is sized to
/// anything but the derived concurrency, or the concurrency stops being
/// derived from the host and becomes a constant again.
#[test]
fn the_claim_search_bound_is_one_process_wide_permit() {
    let a = config::claim_search_permits();
    let b = config::claim_search_permits();
    assert!(
        std::ptr::eq(a, b),
        "two callers got two semaphores — the nested product would be unbounded again"
    );
    assert_eq!(
        config::claim_search_permits_bound(),
        config::claim_search_concurrency(),
        "the one bound must be sized to the derived concurrency"
    );
    // The DERIVATION, against named core counts. Re-deriving
    // `(cores / 4).clamp(1, 4)` here to check `(cores / 4).clamp(1, 4)`
    // would move both sides together and could never fail (§18.1).
    assert_eq!(
        config::concurrency_for_cores(4),
        1,
        "the reporter's 4-core laptop keeps its present serial behaviour"
    );
    assert_eq!(config::concurrency_for_cores(1), 1, "never below one");
    assert_eq!(config::concurrency_for_cores(12), 3, "this 12-core host");
    assert_eq!(
        config::concurrency_for_cores(256),
        4,
        "and never above four"
    );
    assert_eq!(
        config::claim_search_concurrency(),
        config::concurrency_for_cores(
            std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(1)
        ),
        "the live value must come from that derivation, not a constant"
    );
}

fn fc(claim: &str, evidence: &[&str]) -> FailedClaim {
    FailedClaim {
        claim: claim.to_string(),
        evidence: evidence.iter().map(|s| s.to_string()).collect(),
    }
}

/// covers: GR-2
#[test]
fn rewrite_note_includes_corrective_passages() {
    let note = rewrite_system_note(&[fc(
        "Verloc instructs The Professor to bomb the Observatory.",
        &["Mr Vladimir tells Verloc the attack must be against the first meridian."],
    )]);
    assert!(note.contains("Verloc instructs The Professor"));
    assert!(
        note.contains("first meridian"),
        "corrective passage must reach the rewrite prompt"
    );
    assert!(note.contains("REPLACE"));
}

#[test]
fn rewrite_note_marks_claims_with_no_corpus_support() {
    let note = rewrite_system_note(&[fc("Mrs Veronica Verloc shoots her husband.", &[])]);
    assert!(note.contains("no corpus passage states this"));
}

#[test]
fn rewrite_note_caps_evidence_per_claim_and_length() {
    let long = "x".repeat(2_000);
    let note = rewrite_system_note(&[fc("c", &[&long, &long, &long])]);
    // 2 passages max, 700 chars each — the note stays prompt-sized.
    assert!(note.matches("  | ").count() <= 2);
    assert!(note.len() < 2_200);
}

#[test]
fn rewrite_note_commits_answer_shape_rules() {
    let note = rewrite_system_note(&[fc("c", &[])]);
    assert!(note.contains("Do not open with what the sources lack"));
    // The rewrite must not mint new claims about the sources (observed
    // 2026-07-01: a rewrite replaced one misattribution with "the text
    // cites Woolf's work" — a fresh unsupported claim ABOUT the text).
    assert!(note.contains("Never add a NEW statement about what the sources say"));
}

#[test]
fn verification_note_dedupes_caps_and_stays_unquoted() {
    let long = "x".repeat(200);
    let claims = vec![
        "Paul Samuelson admitted defeat around 1963".to_string(),
        "\"Paul Samuelson admitted defeat around 1963\"".to_string(), // dup modulo quotes
        "[unverified excerpt: ships cannot pay tolls at sea]".to_string(),
        long.clone(),
        String::new(),
    ];
    let note = verification_note(&claims);
    // Deduped: the claim appears once, as a plain list item.
    assert_eq!(note.matches("Samuelson").count(), 1);
    assert!(note.contains("- Paul Samuelson admitted defeat around 1963"));
    // The app's own wrapper is unwrapped to its content.
    assert!(note.contains("- ships cannot pay tolls at sea"));
    assert!(!note.contains("unverified excerpt:"));
    // UNQUOTED by design: a curly-quoted item reads as a quotation claim to
    // the post-synthesis quote guardrail, which demotes non-verbatim spans
    // to "[unverified excerpt: …]" — mangling the note (probed 2026-07-01).
    assert!(!note.contains('“') && !note.contains('”'));
    // Long item capped with an ellipsis; empty item dropped.
    assert!(note.contains(&format!("{}…", "x".repeat(160))));
    // Plain language — never judge vocabulary.
    assert!(!note.to_lowercase().contains("fabricated"));
}
