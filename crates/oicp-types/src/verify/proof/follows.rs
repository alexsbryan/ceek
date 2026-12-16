// SPDX-License-Identifier: AGPL-3.0-or-later
//! PL14 (`docs/oicp-v0.7.md` §2.19): a verified claim that carries a proof
//! follows from it. Each binding is judged in order, and the first that
//! breaks is named: the operands, each operand's quote where its text is
//! held (PL1), the words, the readings, the arithmetic, the conclusion, and
//! the claim's verdict. Everything after the words is re-derived from the
//! proof's own terms, figure and policy by [`timeline::decide`], the
//! decision the instrument itself makes, so a proof follows exactly when
//! it states what its parts decide.

use std::collections::BTreeMap;

use super::timeline;
use super::{Admits, FigureOutcome, Why};
use crate::verify::{VerifiedClaim, VerifyVerdict};

/// Whether `claim` follows from the proof it carries (a claim without one
/// has nothing to follow from). `texts` holds the stored texts the caller
/// has, by `text_sha256`: each operand whose text is held must be found at
/// its code-point range there; one whose text is not held is judged where
/// it is, through `text_endpoint`.
pub fn proof_follows(claim: &VerifiedClaim, texts: &BTreeMap<String, String>) -> Result<(), Why> {
    let Some(proof) = &claim.proof else {
        return Ok(());
    };
    let of = &proof.of;

    for term in &of.terms {
        match term.operands.as_slice() {
            [i] if (*i as usize) < proof.operands.len() => {}
            _ => return Err(Why::Operands),
        }
    }

    for span in &proof.operands {
        if let Some(text) = texts.get(&span.document.text_sha256) {
            if span.end < span.start {
                return Err(Why::Quote);
            }
            let cut: String = text
                .chars()
                .skip(span.start as usize)
                .take((span.end - span.start) as usize)
                .collect();
            if cut.chars().count() as u64 != span.end - span.start || cut != span.exact {
                return Err(Why::Quote);
            }
        }
    }

    for term in &of.terms {
        // A refused term admits nothing, and its words are exempt.
        if term.read.admits == Admits::Refused {
            continue;
        }
        let exact = &proof.operands[term.operands[0] as usize].exact;
        if !exact.contains(term.read.words.as_str()) {
            return Err(Why::Words);
        }
    }

    let decided = timeline::decide(of).map_err(|_| Why::Readings)?;

    match (&decided.readings, of.readings.is_empty()) {
        (None, true) => {}
        (Some(want), false) if want.len() == of.readings.len() => {
            for (want, got) in want.iter().zip(&of.readings) {
                if (want.figure, &want.picks) != (got.figure, &got.picks) {
                    return Err(Why::Readings);
                }
            }
            for (want, got) in want.iter().zip(&of.readings) {
                if (&want.interval, &want.steps) != (&got.interval, &got.steps) {
                    return Err(Why::Arithmetic);
                }
            }
        }
        (Some(_), _) | (None, false) => return Err(Why::Readings),
    }

    if decided.conclusion != of.conclusion || decided.fix != of.value {
        return Err(Why::Conclusion);
    }

    let follows = match claim.verdict {
        VerifyVerdict::Contradicted => of.conclusion.figure == FigureOutcome::Fails,
        VerifyVerdict::Supported => matches!(
            of.conclusion.figure,
            FigureOutcome::Holds | FigureOutcome::HoldsUnderAReading
        ),
        VerifyVerdict::Unsupported
        | VerifyVerdict::CouldNotJudge { .. }
        | VerifyVerdict::Abstained => true,
    };
    if follows {
        Ok(())
    } else {
        Err(Why::Verdict)
    }
}
