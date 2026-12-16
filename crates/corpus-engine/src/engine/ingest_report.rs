// SPDX-License-Identifier: AGPL-3.0-or-later
//! What an ingest read and did not keep, said at its end (recipe hardening,
//! 2026-11-07): records the extractor skipped, by reason; what the recipe's
//! `[[filter]]` dropped, by filter; documents that failed to read. And the
//! refusal of a build that stored no document, which had exited 0 with
//! `0 documents` or with a read error counted as "1 documents".

use corpus_index::ingest_port::daemon::{DocumentOutcome, DocumentState};

use crate::error::Error;
use crate::extractors::SkipTally;
use crate::filters::FilterPipeline;

/// The lines to print, empty when nothing was skipped, dropped or failed.
pub(super) fn lines(
    skips: &SkipTally,
    filter: Option<&FilterPipeline>,
    documents: &[DocumentOutcome],
) -> Vec<String> {
    let mut out = Vec::new();
    let skipped = skips.counts();
    if !skipped.is_empty() {
        let total: u64 = skipped.iter().map(|(_, n)| n).sum();
        let reasons: Vec<String> = skipped.iter().map(|(r, n)| format!("{n} {r}")).collect();
        out.push(format!(
            "the extractor skipped {total} record(s): {}",
            reasons.join("; ")
        ));
    }
    if let Some(filter) = filter {
        out.push(filter.report().to_string());
    }
    let failed: Vec<&str> = documents
        .iter()
        .filter_map(|d| match &d.state {
            DocumentState::Failed { reason } => Some(reason.as_str()),
            _ => None,
        })
        .collect();
    if !failed.is_empty() {
        out.push(format!(
            "{} document(s) failed to read; first: {}",
            failed.len(),
            failed[0]
        ));
    }
    out
}

/// A build that stored no document: a failed pull, named with what it read.
pub(super) fn no_documents(corpus_id: &str, report: &[String]) -> Error {
    let why = if report.is_empty() {
        "the source yielded no record".to_string()
    } else {
        report.join(". ")
    };
    Error::Extraction(format!(
        "ingest of '{corpus_id}' stored 0 documents: {why}. Check the extractor's \
         content field or column against the source, and the [[filter]] entries."
    ))
}
