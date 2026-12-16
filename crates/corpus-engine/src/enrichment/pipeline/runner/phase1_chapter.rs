// SPDX-License-Identifier: AGPL-3.0-or-later
//! One chapter of phase 1, read apart from the loop that orders them
//! (`phase_1_extract_questions_with_retry`), so a window read can run
//! [`window_in_flight`] chapters at once.
//!
//! The chapter's read returns a [`ChapterStep`] and has no other effect the
//! run keeps but its section-cache entry (keyed by content) and, through the
//! answer store, the answers it was given (held until the chapter's turn,
//! `asker::HeldAnswers`). Its progress line, its checkpoint entry, the
//! daemon-down breaker and the answers it was given all happen in the loop,
//! in chapter order: a run at eight in flight writes the bytes a run at one
//! writes. The body is the loop's former body, `continue` now a returned step.

use super::*;
use crate::enrichment::ontology::OntologyPolicies;
use crate::enrichment::pipeline::document_read::LineClasses;
use crate::enrichment::pipeline::pipelines::relation_focus::RelationFocus;

/// How many window reads run at once unless [`IN_FLIGHT_ENV`] says.
/// The pair reader asks eight questions at once (`resolution_pairs::IN_FLIGHT`);
/// a window read one at a time took a whole llama.cpp slice ~192 hours.
pub const WINDOW_IN_FLIGHT: usize = 8;
/// Set to a positive count, the window reads that run at once.
pub const IN_FLIGHT_ENV: &str = "SOVEREIGN_WINDOW_IN_FLIGHT";

/// The window reads a run keeps in flight: [`IN_FLIGHT_ENV`] when it is a
/// positive count, else [`WINDOW_IN_FLIGHT`]. A value that is not one is
/// named and the default kept (no silent substitution: it is logged).
pub fn window_in_flight() -> usize {
    in_flight_from(std::env::var(IN_FLIGHT_ENV).ok().as_deref())
}

/// [`window_in_flight`] of the env value, `None` when it is unset.
pub(crate) fn in_flight_from(value: Option<&str>) -> usize {
    match value {
        None => WINDOW_IN_FLIGHT,
        Some(v) => match v.trim().parse::<usize>() {
            Ok(n) if n > 0 => n,
            _ => {
                tracing::warn!(
                    value = %v,
                    default = WINDOW_IN_FLIGHT,
                    "phase1: {IN_FLIGHT_ENV} is not a positive count; the default is kept"
                );
                WINDOW_IN_FLIGHT
            }
        },
    }
}

/// What a chapter's read needs that the run computes once.
pub(super) struct Phase1Ctx<'a> {
    pub(super) document_reading: bool,
    pub(super) policies: &'a OntologyPolicies,
    pub(super) line_classes: &'a LineClasses,
    pub(super) bank: Option<&'a ExemplarBank>,
    pub(super) k: usize,
    pub(super) seed: Option<&'a SeedEntities>,
    pub(super) focus: Option<&'a RelationFocus>,
    pub(super) retry_mode: Option<RetryMode>,
}

/// Whether the chapter's chat call was made and how it ended: the loop's
/// daemon-down and deadline breakers read it in chapter order.
pub(super) enum ChatSignal {
    /// No call: the chapter failed before one, or `--dry-run`.
    NotAsked,
    /// A response came back (or the section cache held one).
    Answered,
    /// The call failed with this text.
    Failed(String),
}

/// What one chapter's read came to.
pub(super) enum ChapterStep {
    /// `--dry-run`: the prompt, composed and not sent.
    Prompt(ChatPrompt),
    /// The chapter failed; it is checkpointed as a failure.
    Failed(Phase1Failure, ChatSignal),
    /// The chapter was read.
    Done {
        entry: ExtractedQuestion,
        entity_count: usize,
        declared_types: Vec<String>,
    },
}

impl PhaseRunner {
    /// Read one chapter (the former loop body). `Err` ends the run as it did.
    pub(super) async fn read_phase1_chapter(
        &self,
        chapter: &ChapterInput,
        ctx: &Phase1Ctx<'_>,
    ) -> Result<ChapterStep> {
        let document_reading = ctx.document_reading;
        let policies = ctx.policies;
        let retry_mode = ctx.retry_mode;
        if let Some(failure) = runner_missing_source_documents(document_reading, chapter) {
            return Ok(ChapterStep::Failed(failure, ChatSignal::NotAsked));
        }

        // Skip sections with essentially no body. The chapter-regex
        // detector treats `Part I` headings as their own section
        // even though the body between them and the first real
        // chapter is just front-matter (e.g. "Book I. The History
        // Of A Family\n\n"). Sending that to chat produces a
        // schema-template echo — not a real analysis. Register the
        // skip as a failure so the run file surfaces it rather
        // than silently caching `"..."`.
        // A section its source marks paratext is not the work's text: reading
        // it mints atoms from a contents page's headings (shaikh-capitalism,
        // 2026-12-04: 274 atoms whose evidence was front matter).
        use corpus_engine_atlas_reader::chapter_manifest::{is_paratext, VOICE_KEY};
        if is_paratext(chapter.metadata.get(VOICE_KEY).map(String::as_str)) {
            tracing::debug!(chapter = %chapter.chapter_id, "phase1: paratext section; skipped");
            let failure = Phase1Failure {
                chapter_id: chapter.chapter_id.clone(),
                reason: "skipped: the source marks this section voice = paratext \
                         (not the work's text)"
                    .into(),
                raw_response_head: None,
                failure_kind: PhaseFailureKind::Skipped,
            };
            return Ok(ChapterStep::Failed(failure, ChatSignal::NotAsked));
        }

        // The document reader has no floor (abfe32a14: it skipped 12 uv states).
        let words = approx_word_count(&chapter.text);
        if !document_reading && words < self.min_body_words {
            let floor = self.min_body_words;
            tracing::debug!(
                chapter = %chapter.chapter_id,
                words,
                floor,
                "phase1: section below the corpus's body-word floor; skipped"
            );
            let reason = format!(
                "skipped: chapter body is too short to analyze ({words} words < \
                 {floor} word minimum, min_section_body_words) — likely a Part-level \
                 heading or front-matter section"
            );
            let failure = Phase1Failure {
                chapter_id: chapter.chapter_id.clone(),
                reason,
                raw_response_head: None,
                failure_kind: PhaseFailureKind::Skipped,
            };
            return Ok(ChapterStep::Failed(failure, ChatSignal::NotAsked));
        }

        // Build the query-side embedding used to score exemplars
        // against this chapter.
        let query_text = phase1_query_text(chapter);
        let picked: Vec<&Exemplar> = match ctx.bank {
            None => Vec::new(),
            Some(bank) if bank.is_empty() => Vec::new(),
            Some(bank) => {
                let query_emb = (self.embed)(&query_text).await?;
                bank.select_top_k(&query_emb, ctx.k)
            }
        };

        // Prompt composition + chat dispatch branch on retry
        // mode. Default: `compose_phase1_with_seed` (threads the
        // Stage 1a seed list if available) + shared `chat`.
        // Terse: `compose_phase1_terse` (error if pipeline doesn't
        // support it) + token-aware chat if configured, else
        // fall back to shared `chat` with its existing cap.
        //
        // Seed lookup: the cache holds the Stage 1a output. Read
        // once per map loop, not once per chapter — all chapters
        // share the same seed.
        let prompt = match retry_mode {
            Some(RetryMode::Terse { .. }) => match self.pipeline.compose_phase1_terse(chapter) {
                Some(p) => p,
                None => {
                    return Err(Error::InvalidInput(format!(
                        "retry mode `terse` requested, but pipeline `{}` does not \
                             implement `compose_phase1_terse`. Either use a pipeline that \
                             supports a terse variant (e.g. `literary_atlas`) or drop the \
                             --terse flag.",
                        self.pipeline.id()
                    )));
                }
            },
            None => self
                .pipeline
                .compose_phase1_with_seed(chapter, &picked, ctx.seed),
        };

        // `--dry-run` stops here: the prompt is composed, nothing is
        // dispatched, and no cache entry is consulted or written. The
        // section cache below is keyed on the RESPONSE, so consulting it
        // for a run that produces none would only be able to mislead.
        if self.dry_run {
            return Ok(ChapterStep::Prompt(prompt));
        }

        // ── Move 6 P4: section-cache lookup ──────────────
        // Cache key incorporates the chapter text + prompt
        // version + model id. Only the default retry mode
        // consults the cache — terse retries are by definition
        // a different prompt shape and would corrupt the entry.
        let cache_text = runner_cache_text(
            document_reading,
            policies,
            chapter,
            &ctx.line_classes.digest(&chapter.source_documents),
            &prompt,
        )?;
        let section_cache_key = if retry_mode.is_none() {
            self.section_cache.as_ref().map(|cfg| {
                crate::enrichment::atlas::section_cache::cache_key(
                    &cache_text,
                    &cfg.prompt_version,
                    &cfg.model_id,
                )
            })
        } else {
            None
        };
        let cached_response: Option<String> =
            match (&self.section_cache, section_cache_key.as_deref()) {
                (Some(cfg), Some(key)) => {
                    match crate::enrichment::atlas::section_cache::lookup(&cfg.atlas_dir, key) {
                        Ok(Some(bytes)) => match String::from_utf8(bytes) {
                            Ok(s) => {
                                tracing::debug!(
                                    chapter_id = %chapter.chapter_id,
                                    cache_key = %key,
                                    "phase1.section_cache_hit"
                                );
                                Some(s)
                            }
                            Err(e) => {
                                tracing::warn!(
                                    chapter_id = %chapter.chapter_id,
                                    error = %e,
                                    "phase1.section_cache_corrupt — re-dispatching"
                                );
                                None
                            }
                        },
                        Ok(None) => None,
                        Err(e) => {
                            tracing::warn!(
                                chapter_id = %chapter.chapter_id,
                                error = %e,
                                "phase1.section_cache_io_err — re-dispatching"
                            );
                            None
                        }
                    }
                }
                _ => None,
            };

        let chat_result: Result<String> = if let Some(cached) = cached_response {
            Ok(cached)
        } else if document_reading {
            // The one reader of a declaration (ONTOLOGY_METHOD §Reading):
            // one call per window through the chat port, answered into
            // the envelope the parse, validation and cache below read.
            tracing::debug!(chapter_id = %chapter.chapter_id, "phase1.document_read");
            crate::enrichment::pipeline::document_read::read_documents(
                chapter,
                policies,
                ctx.line_classes,
                &self.chat,
            )
            .await
        } else {
            match retry_mode {
                Some(RetryMode::Terse { max_output_tokens }) => match &self.chat_with_tokens {
                    Some(chat_t) => (chat_t)(&prompt, Some(max_output_tokens)).await,
                    None => (self.chat)(&prompt, None).await,
                },
                None => {
                    // Seed-threaded default path gets a per-call
                    // output-budget bump. The seed block adds ~500
                    // tokens of input, the reasoning trace typically
                    // grows to match the extra context, and the
                    // six-facet JSON output then starves on the
                    // standard 16384 cap — observed as `parse_drift`
                    // on 3/5 chapters in the Landing 1 smoke test.
                    // Cap at `PHASE1_SEED_OUTPUT_BUDGET` so a chapter
                    // that was going to truncate mid-relations now
                    // has headroom to finish its JSON on first pass.
                    //
                    // No-seed default also routes through chat_with_tokens
                    // when available, at a tight first-pass budget
                    // (`PHASE1_DEFAULT_OUTPUT_BUDGET`). Sized to fit
                    // inside the daemon's per-request inference deadline
                    // on a fast chat slot. Sections that legitimately
                    // need more tokens get caught by the orchestrator's
                    // auto-retry pass at a 16384 terse budget. Fallback
                    // to the un-budgeted closure preserves backwards
                    // compatibility for callers that didn't install
                    // `chat_with_tokens` (older tests, embedded callers).
                    match (ctx.seed, &self.chat_with_tokens) {
                        (Some(_), Some(chat_t)) => {
                            (chat_t)(&prompt, Some(PHASE1_SEED_OUTPUT_BUDGET)).await
                        }
                        (None, Some(chat_t)) => {
                            (chat_t)(&prompt, Some(PHASE1_DEFAULT_OUTPUT_BUDGET)).await
                        }
                        _ => (self.chat)(&prompt, None).await,
                    }
                }
            }
        };

        let response = match chat_result {
            Ok(r) => r,
            Err(e) => {
                let err_str = format!("{e}");
                let reason = format!("chat error: {err_str}");
                // Distinguish daemon-down (connection refused) from
                // daemon-up-but-slow (inference deadline exceeded).
                // The orchestrator's auto-retry pass treats
                // `DeadlineExceeded` as retriable (terse retry with
                // a tighter prompt fits in the deadline), while
                // `ChatError` stays a transport-level concern that
                // the operator has to triage.
                let failure_kind = if looks_like_deadline(&err_str) {
                    PhaseFailureKind::DeadlineExceeded
                } else {
                    PhaseFailureKind::ChatError
                };
                let failure = Phase1Failure {
                    chapter_id: chapter.chapter_id.clone(),
                    reason,
                    // No response body ever arrived — nothing to capture.
                    raw_response_head: None,
                    failure_kind,
                };
                return Ok(ChapterStep::Failed(failure, ChatSignal::Failed(err_str)));
            }
        };

        let mut parsed = match self.pipeline.parse_phase1(&response) {
            Ok(p) => p,
            Err(e) => {
                let head = truncate_response_head(&response);
                // Keep a one-line excerpt in `reason` so the CLI's
                // streaming progress printer shows something useful
                // without having to open the run file. The full head
                // still goes to `raw_response_head` for the file.
                let excerpt = head
                    .as_deref()
                    .map(one_line_excerpt)
                    .unwrap_or_else(|| "<empty response>".into());
                let reason = format!("parse error: {e} | response[head]: {excerpt}");
                let failure_kind = classify_phase1_parse_failure(&response, &e);
                let failure = Phase1Failure {
                    chapter_id: chapter.chapter_id.clone(),
                    reason,
                    raw_response_head: head,
                    failure_kind,
                };
                return Ok(ChapterStep::Failed(failure, ChatSignal::Answered));
            }
        };

        if document_reading {
            if let Err(failure) = runner_validate_response(
                chapter,
                policies,
                parsed.section_extraction.as_mut(),
                &response,
            ) {
                return Ok(ChapterStep::Failed(failure, ChatSignal::Answered));
            }
        }

        // `EntityType` is a closed set of six plus `Other(String)`, so a
        // type the parser did not recognise as a base kind IS a declared
        // one — no second list of names to keep in step (§10.6).
        let sketches = parsed
            .section_extraction
            .as_ref()
            .map_or(&[][..], |se| se.entities_introduced.as_slice());
        let mut declared_types: Vec<String> = Vec::new();
        for sketch in sketches {
            if let crate::enrichment::pipeline::atlas::EntityType::Other(name) = &sketch.entity_type
            {
                if !declared_types.iter().any(|seen| seen == name) {
                    declared_types.push(name.clone());
                }
            }
        }
        let entity_count = sketches.len();

        // Move 6 P4: persist the raw response under the cache
        // key so the next run skips the LLM round-trip when the
        // chapter text + prompt + model haven't changed. Only
        // store on the default retry path — terse responses
        // come from a different prompt and would poison the
        // entry.
        if let (Some(cfg), Some(key)) = (self.section_cache.as_ref(), section_cache_key.as_ref()) {
            if let Err(e) = crate::enrichment::atlas::section_cache::store(
                &cfg.atlas_dir,
                key,
                response.as_bytes(),
            ) {
                tracing::warn!(
                    chapter_id = %chapter.chapter_id,
                    error = %e,
                    "phase1.section_cache_store_failed — run continues"
                );
            }
        }

        // Stamp the runner-known chapter_id over whatever the model
        // emitted as `section_id`. Models routinely truncate or
        // mangle the section id (`sec_00`, `sec_002`, etc. instead
        // of `sec_0001`); preserving those mangled ids cascades
        // into Phase 2 cluster refs that don't resolve in Phase 3,
        // producing empty clusters that fail naming. We always
        // know which chapter we sent — trust that, not the echo.
        let mut section_extraction = parsed.section_extraction;
        if let Some(ref mut sx) = section_extraction {
            sx.section_id = chapter.chapter_id.clone();
            // Before the chain, so its sketches are snapped like the joint pass's.
            if let Some(focus) = ctx.focus {
                focus.apply(&self.chat, &prompt, sx).await;
            }
            // Cross-cutting post-process chain. Every pipeline's
            // output flows through this registry — adding a new
            // shared transform (path canonicalisation, dedupe,
            // …) is a `register` call on the registry, not a
            // runner edit. See `atom_normalizer` for the trait
            // contract and current default chain.
            if !document_reading {
                self.atom_post_processors.process(sx, &chapter.text);
            }
            // Phase 1b coverage check — an audit pass that asks
            // the model "what did you miss?" against its own
            // extraction. Disabled by default because the SEP
            // 2026-05-07 ablation found it a net-negative for
            // bench: it recovers ~55% additional Entity atoms
            // that never seed into the retriever's cosine top-12,
            // and slightly suppresses ArgumentReconstruction
            // richness (because each Phase 1 call has less budget
            // when shadowed by a downstream coverage pass). Costs
            // ~7-8 min per atlas of LLM time for ≤+1 essay point.
            //
            // Re-enable with `SOVEREIGN_RUN_PHASE1B=1` for
            // domains where coverage recall matters more than
            // arg richness (e.g., entity-dense reference works
            // where the bench credits broad-name attribution).
            // Skipped on retry runs because the original failure
            // is the signal we care about.
            let run_1b = std::env::var("SOVEREIGN_RUN_PHASE1B")
                .ok()
                .filter(|v| !v.trim().is_empty() && v != "0")
                .is_some();
            if !document_reading && retry_mode.is_none() && run_1b {
                run_phase1b_coverage(self.pipeline.as_ref(), chapter, sx, &self.chat).await;
            }
        }
        let entry = ExtractedQuestion {
            chapter_id: chapter.chapter_id.clone(),
            questions: parsed.questions,
            reveals: parsed.reveals,
            thematic_carriers: parsed.thematic_carriers,
            setting: parsed.setting,
            plot: parsed.plot,
            section_extraction,
        };
        Ok(ChapterStep::Done {
            entry,
            entity_count,
            declared_types,
        })
    }
}

/// A chat error that says the daemon could not be reached.
pub(super) fn looks_like_daemon_down(err: &str) -> bool {
    err.contains("error sending request")
        || err.contains("connection refused")
        || err.contains("Connection refused")
}

/// A chat error that says the daemon gave up on the generation.
pub(super) fn looks_like_deadline(err: &str) -> bool {
    err.contains("inference deadline exceeded")
        || err.contains("pathological JSON-Schema mask state")
}
