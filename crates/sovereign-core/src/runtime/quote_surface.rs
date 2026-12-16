// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai svrn/crates/sovereign-core/src/runtime/quote_surface.rs@4b029d3d0
//! The stored texts a turn's evidence was cut from (ADDRESSED_TEXT §5.3,
//! convergence commit 2): what the post-synthesis quote guard verifies
//! against, ahead of the prompt's rendering and the chunks.
//!
//! A chunk is a re-joined, overlapped, title-headed cut of its document, so a
//! quote from the same document past the chunk's edge is verbatim source text
//! the chunks alone cannot see (the class of GR-19/20, one level out). The
//! text is the string the chunks were cut from, so reading it closes that
//! class, and a quote that verifies there is addressed into it.
//!
//! A corpus that keeps no texts, a chunk that names none, a corpus that is
//! not local: each contributes nothing, counted by name in the trace, and the
//! guard then verifies against exactly what it verified against before.

use std::collections::HashSet;
use std::sync::Arc;

use corpus_index::index::TextAbsence;
use corpus_index::source::CorpusReadPort;
use corpus_index::types::ScoredChunk;
use kernel_types::Sha256Hash;

use crate::quote_verification::{verify_answer_against_turn_texts, VerificationResult};
use crate::types::CitationTarget;
use sovereign_contracts::types::{AnswerSegment, QuoteAddress};

/// What the quote guard read for a turn: its verdict, and the stored texts it
/// verified against, in the order `verification.verified[..].source` indexes
/// them (a source index below `texts.len()` is a text).
#[derive(Debug, Clone, Default)]
pub struct TurnVerification {
    /// The guard's verdict over the answer.
    pub verification: VerificationResult,
    /// The stored texts, listed first among the sources.
    pub texts: Vec<EvidenceText>,
}

/// One stored text behind the turn's evidence, and where it is held.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvidenceText {
    /// The corpus whose chunk named it.
    pub corpus_id: String,
    /// The text's name.
    pub text_sha256: Sha256Hash,
    /// The text.
    pub text: String,
}

/// The `(corpus, chunk)` handles of a retrieved pool, in pool order; a chunk
/// with no stable row id has none and names no text.
pub(crate) fn targets_of(chunks: &[ScoredChunk]) -> Vec<CitationTarget> {
    chunks
        .iter()
        .filter_map(|c| {
            c.chunk_id.map(|chunk_id| CitationTarget {
                corpus_id: c.corpus_id.clone(),
                chunk_id,
            })
        })
        .collect()
}

/// The post-synthesis quote guard for a turn: read the stored texts behind
/// `targets`, then verify `answer` against them, the prompt's `evidence`
/// rendering and the untruncated `chunks`
/// ([`verify_answer_against_turn_texts`]).
pub(crate) async fn verify_against_turn(
    engine: Option<&Arc<dyn CorpusReadPort>>,
    answer: &str,
    evidence: &str,
    chunks: &[String],
    targets: &[CitationTarget],
) -> TurnVerification {
    let texts = if evidence.trim().is_empty() {
        Vec::new() // the parametric path verifies nothing; read nothing for it
    } else {
        evidence_texts(engine, targets).await
    };
    let sources: Vec<&str> = texts.iter().map(|t| t.text.as_str()).collect();
    let verification = verify_answer_against_turn_texts(answer, evidence, chunks, &sources);
    tracing::debug!(
        verified = verification.verified_count,
        verified_in_stored_texts = verification
            .verified
            .iter()
            .filter(|v| v.source < texts.len())
            .count(),
        demoted = verification.demoted_count,
        texts = texts.len(),
        "quote guard: verified against the turn's stored texts, evidence and chunks"
    );
    TurnVerification {
        verification,
        texts,
    }
}

/// The stored texts behind `targets`, one per distinct `(corpus, text)`, in
/// the order their first chunk appears.
pub(crate) async fn evidence_texts(
    engine: Option<&Arc<dyn CorpusReadPort>>,
    targets: &[CitationTarget],
) -> Vec<EvidenceText> {
    let Some(engine) = engine else {
        tracing::debug!(
            chunks = targets.len(),
            "evidence texts: no corpus engine on this runtime; none read"
        );
        return Vec::new();
    };
    let mut corpora: Vec<(&str, Vec<u64>)> = Vec::new();
    for t in targets {
        match corpora.iter_mut().find(|(k, _)| *k == t.corpus_id) {
            Some((_, ids)) => ids.push(t.chunk_id),
            None => corpora.push((t.corpus_id.as_str(), vec![t.chunk_id])),
        }
    }
    let mut out: Vec<EvidenceText> = Vec::new();
    let (mut not_local, mut unnamed, mut unread) = (0usize, 0usize, 0usize);
    let mut absent = [0usize; 3];
    for (corpus, ids) in corpora {
        let index = match engine.open_index_for_corpus(corpus).await {
            Ok(i) => i,
            Err(e) => {
                tracing::debug!(%corpus, error = %e, "evidence texts: corpus not readable here (a peer's, or gone); its chunks stand alone");
                not_local += ids.len();
                continue;
            }
        };
        let names = match index.chunk_text_sha256s(&ids).await {
            Ok(n) => n,
            Err(e) => {
                tracing::warn!(%corpus, error = %e, "evidence texts: chunk text names unread; its chunks stand alone");
                unread += ids.len();
                continue;
            }
        };
        let mut seen = HashSet::new();
        for id in &ids {
            let Some(name) = names.get(id) else {
                unnamed += 1;
                continue;
            };
            if !seen.insert(*name) {
                continue;
            }
            match index.text(name).await {
                Ok(Ok(stored)) => out.push(EvidenceText {
                    corpus_id: corpus.to_string(),
                    text_sha256: *name,
                    text: stored.text,
                }),
                Ok(Err(a)) => {
                    absent[match a {
                        TextAbsence::NotHeld => 0,
                        TextAbsence::TextsNotStored => 1,
                        TextAbsence::TextNotStored => 2,
                    }] += 1
                }
                Err(e) => {
                    tracing::warn!(%corpus, %name, error = %e, "evidence texts: a recorded text is unreadable; not used");
                    unread += 1;
                }
            }
        }
    }
    tracing::debug!(
        chunks = targets.len(),
        texts = out.len(),
        chunks_not_local = not_local,
        chunks_naming_no_text = unnamed,
        unread,
        not_held = absent[0],
        texts_not_stored = absent[1],
        text_not_stored = absent[2],
        "evidence texts: read for the quote guard"
    );
    out
}

/// Each verified quotation that stands in a stored text, as a
/// [`QuoteAddress`] on the display segment holding its first byte
/// (ADDRESSED_TEXT §5.2's second user: a reader opens a quote where it
/// stands, through the text read, not a chunk window).
///
/// `released` is the string the segments were computed over. The guard ran on
/// an earlier binding of the answer and later passes may rewrite it (the
/// lesson transform, the authority guard), so each quotation is found again
/// in `released`, in answer order, as the guard re-emitted it ([`quoted_at`]).
/// A quotation the released text no longer holds, or that verified against
/// the prompt's evidence or a chunk rather than a text, gets no address, and
/// the trace counts each by name: nothing is placed by guess.
pub(crate) fn address_quotes(
    segments: &mut [AnswerSegment],
    released: &str,
    turn: &TurnVerification,
) {
    let (mut addressed, mut not_released, mut not_in_a_text, mut outside_text, mut no_segment) =
        (0usize, 0usize, 0usize, 0usize, 0usize);
    let mut from = 0usize;
    for v in &turn.verification.verified {
        let Some(at) = quoted_at(released, &v.span, from) else {
            not_released += 1;
            continue;
        };
        from = at + v.span.len();
        let Some(text) = turn.texts.get(v.source) else {
            not_in_a_text += 1;
            continue;
        };
        let Some(exact) = quote_align::code_point_slice(&text.text, v.source_range.clone()) else {
            outside_text += 1;
            continue;
        };
        let Some(segment) = segments.iter_mut().find(|s| s.text_range.contains(&at)) else {
            no_segment += 1;
            continue;
        };
        segment.quotes.push(QuoteAddress {
            answer_range: at..from,
            corpus_id: text.corpus_id.clone(),
            text_sha256: text.text_sha256,
            start: v.source_range.start as u64,
            end: v.source_range.end as u64,
            exact: exact.to_string(),
        });
        addressed += 1;
    }
    tracing::debug!(
        verified = turn.verification.verified.len(),
        addressed,
        not_in_released_text = not_released,
        verified_outside_the_texts = not_in_a_text,
        range_outside_text = outside_text,
        in_no_segment = no_segment,
        "quote guard: verified quotations addressed onto the answer's segments"
    );
}

/// The byte where `span` stands in `released`, at or after `from`, as the
/// quote guard re-emits a verified span: right after a double quote mark
/// (`quote_verification::is_double_quote_open`, the guard's own test). The
/// same words written outside quotation marks are not the quotation.
fn quoted_at(released: &str, span: &str, from: usize) -> Option<usize> {
    if span.is_empty() {
        return None;
    }
    let mut at = from;
    loop {
        let pos = at + released.get(at..)?.find(span)?;
        if released[..pos]
            .chars()
            .next_back()
            .is_some_and(crate::quote_verification::is_double_quote_open)
        {
            return Some(pos);
        }
        at = pos + released[pos..].chars().next().map_or(1, char::len_utf8);
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use corpus_index::index::{CorpusIndex, DocSource, DocumentInput, InsertChunk, TextWriter};

    use super::*;
    use crate::quote_verification::VerifiedQuote;
    use crate::runtime::native_grounding::segments::segments_for_display;

    // Campaign cut (lift-dr): `the_guard_reads_the_text_behind_a_chunk` and
    // its `install` fixture. The fixture wrote the on-disk corpus through
    // `corpus_index::ingest_port::double::IngestPortDouble` — LIVE_INVENTORY
    // decision 6 dropped that double with the old daemon/double contract,
    // and re-landing it would re-open the dropped write-port traits whole.
    // The test returns with the line's corpus-serve fixture (LIFT_PLAN L2)
    // or with a decision to re-land the double; the two quotation-marks /
    // segment tests below run unchanged.

    const DIM: usize = 4;

    /// A verified quotation lands on the segment holding its first byte, at
    /// its address in the stored text it verified against: the text's name,
    /// the code points it covers and those code points exactly. A quotation
    /// that verified against a chunk, not a text, gets no address, and
    /// neither does one the released text no longer holds.
    #[test]
    fn a_verified_quotation_is_addressed_on_its_segment() {
        let text = "Before the storm. Widow Hetch, who kept The Cold Lantern, gave her \
                    evidence at her own bar with her arms folded.";
        let quoted = "Widow Hetch, who kept The Cold Lantern, gave her evidence at her own bar";
        let chunk_only = "a sentence the chunk holds and no stored text holds at all";
        let gone = "a sentence a later pass took out of the released answer text";
        let released = format!("First. Then \u{201C}{quoted}\u{201D} and \"{chunk_only}\".");
        let start = text.find("Widow").unwrap();
        let turn = TurnVerification {
            verification: VerificationResult {
                verified: vec![
                    VerifiedQuote {
                        span: quoted.into(),
                        source: 0,
                        source_range: start..start + quoted.chars().count(),
                    },
                    VerifiedQuote {
                        span: gone.into(),
                        source: 0,
                        source_range: 0..10,
                    },
                    VerifiedQuote {
                        span: chunk_only.into(),
                        source: 2,
                        source_range: 0..10,
                    },
                ],
                ..VerificationResult::default()
            },
            texts: vec![EvidenceText {
                corpus_id: "kept".into(),
                text_sha256: Sha256Hash::of_str(text),
                text: text.into(),
            }],
        };
        let mut segments = segments_for_display(&released, &[]);
        address_quotes(&mut segments, &released, &turn);
        let at = released.find(quoted).unwrap();
        let holding: Vec<_> = segments.iter().filter(|s| !s.quotes.is_empty()).collect();
        assert_eq!(holding.len(), 1, "{segments:?}");
        assert!(holding[0].text_range.contains(&at));
        assert_eq!(
            holding[0].quotes,
            vec![QuoteAddress {
                answer_range: at..at + quoted.len(),
                corpus_id: "kept".into(),
                text_sha256: Sha256Hash::of_str(text),
                start: start as u64,
                end: (start + quoted.chars().count()) as u64,
                exact: quoted.into(),
            }]
        );
    }

    /// The quotation is the span the guard re-emitted inside quotation
    /// marks: the same words earlier in the answer, unquoted, are not it.
    #[test]
    fn a_quotation_is_found_inside_its_quotation_marks() {
        let span = "the same words twice over";
        let released = format!("As {span} says, \"{span}\".");
        assert_eq!(
            quoted_at(&released, span, 0),
            Some(released.rfind(span).unwrap())
        );
        assert_eq!(quoted_at(&released, span, released.len()), None);
    }
}
