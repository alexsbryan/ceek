// SPDX-License-Identifier: AGPL-3.0-or-later
//! A document of a window whose every statement was refused is read again
//! alone, once.
//!
//! The window read is one question about many documents; a refused statement
//! is the reader's own failure on that question, shown with no truth
//! consulted. A document left with only refusals is `could_not_judge`, and
//! the window's second ask (`read_window`) is about the window, not about it.
//! Here it is asked a question of its own: a window of that one document,
//! composed and read as any window is (same reader, same settings, same
//! checks, the first ask's budget), recorded under its own key because its
//! prompt shows only that document, and counted as any call is.
//!
//! The document's outcome comes only from the reader's verdict on that
//! question: `read`, with what it kept, or `nothing_applicable` because the
//! reader itself stated nothing there. Anything else (refused again,
//! unreadable, failed, not asked) leaves the window's outcome as it was,
//! `could_not_judge`, with the re-read's reason added. No refusal is turned
//! into `nothing_applicable` by a rule, and `required` refuses as before.
//! A window with no such document asks nothing more, so a store without one
//! replays as it did. A window of one document is not read again: its read
//! was already the document's alone.
//!
//! Failing input, named: rung 8 attempt 6's miniature (2026-12-01), where 1
//! of 584 documents ended `could_not_judge`: its one statement was refused
//! (`required`, its `change` reference not named in the claim's quote), and
//! nothing else was kept there (auditor ruling rung8-a6 mini-1, 2).

use tracing::{info, warn};

use super::super::{DocumentReadOutcome, DocumentReadStatus};
use super::{ask, prepare, Asked, Contract, LineClasses};
use crate::enrichment::ontology::{OntologyPolicies, TypeIndex};
use crate::enrichment::pipeline::types::ChapterInput;
use crate::InferenceFn;

/// Whether a window's outcome for a document is one whose every statement was
/// refused: nothing kept, at least one refusal, not judged.
pub(super) fn every_statement_refused(o: &DocumentReadOutcome) -> bool {
    o.status == DocumentReadStatus::CouldNotJudge
        && o.claims.is_empty()
        && o.particulars.is_empty()
        && !o.refused.is_empty()
}

/// Read again alone, once, each document of `chapter` (of more than one)
/// whose every statement `documents` refused, in document order, and take
/// the reader's own verdict where it is `read` or `nothing_applicable`.
pub(super) async fn again(
    chapter: &ChapterInput,
    policies: &OntologyPolicies,
    classes: &LineClasses,
    infer: &InferenceFn,
    verdicts: bool,
    documents: &mut [DocumentReadOutcome],
) {
    if chapter.source_documents.len() < 2 {
        return;
    }
    for k in 0..documents.len() {
        if !every_statement_refused(&documents[k]) {
            continue;
        }
        let one = ChapterInput {
            source_documents: vec![chapter.source_documents[k].clone()],
            ..chapter.clone()
        };
        let refused = documents[k].refused.len();
        let said = format!(
            "read again alone, once, after the window read's {refused} statement(s) here were \
             all refused"
        );
        match read_once(&one, policies, classes, infer, verdicts).await {
            Ok(mut alone) => {
                info!(chapter = %chapter.chapter_id, document = %alone.document_id, status = ?alone.status, kept = alone.claims.len(), "document_read/window: every statement refused; read again alone, the reader's verdict stands");
                alone.reason = Some(match alone.reason.take() {
                    Some(why) => format!("{said}: {why}"),
                    None => said,
                });
                documents[k] = adopt(documents, k, alone);
            }
            Err(why) => {
                let window = &mut documents[k];
                warn!(chapter = %chapter.chapter_id, document = %window.document_id, %why, "document_read/window: every statement refused; read again alone, still not judged");
                let was = window.reason.take().unwrap_or_default();
                window.reason = Some(format!("{was}; {said}, and still not judged: {why}"));
            }
        }
    }
}

/// The one ask of a window of one document, at the first ask's budget: its
/// outcome when the reader's verdict is `read` or `nothing_applicable`, else
/// why it is not.
async fn read_once(
    one: &ChapterInput,
    policies: &OntologyPolicies,
    classes: &LineClasses,
    infer: &InferenceFn,
    verdicts: bool,
) -> std::result::Result<DocumentReadOutcome, String> {
    let index = TypeIndex::from_policies(policies);
    let contract = Contract::of(policies);
    let window = prepare(one, policies, &index, &contract, classes, verdicts)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| {
            "it is not asked alone: it names no record its required reference could land on"
                .to_string()
        })?;
    let shown = window.shown(one, policies, &index, &contract);
    let alone = match ask(&shown, &window.prompt, infer, None).await {
        Ok(Asked::Read(mut documents)) if documents.len() == 1 => documents.remove(0),
        Ok(Asked::Read(documents)) => {
            return Err(format!(
                "its read gave {} outcomes, not one",
                documents.len()
            ))
        }
        Ok(Asked::Unreadable(why)) => return Err(why),
        Err(e) => return Err(e.to_string()),
    };
    match alone.status {
        DocumentReadStatus::Read | DocumentReadStatus::NothingApplicable => Ok(alone),
        DocumentReadStatus::CouldNotJudge | DocumentReadStatus::NotRead => Err(alone
            .reason
            .unwrap_or_else(|| format!("{:?}", alone.status))),
    }
}

/// `alone`, its particular references (`<chapter>/<ref>`, numbered within its
/// own read) made the window's: a particular the window's other documents
/// already name, by type and name, takes their reference, as a window read
/// gives one particular one reference (`merge`); any other keeps its own
/// when the window does not use it, else takes the first `<chapter>/p<n>` it
/// does not.
fn adopt(
    documents: &[DocumentReadOutcome],
    k: usize,
    mut alone: DocumentReadOutcome,
) -> DocumentReadOutcome {
    let mut known: Vec<(String, String, String)> = Vec::new();
    for (j, o) in documents.iter().enumerate() {
        if j == k {
            continue;
        }
        let claims = o
            .claims
            .iter()
            .map(|c| (&c.subject_type, &c.subject_name, &c.subject_local_ref));
        let particulars = o
            .particulars
            .iter()
            .map(|p| (&p.subject_type, &p.subject_name, &p.subject_local_ref));
        for (ty, name, r) in claims.chain(particulars) {
            if !known.iter().any(|(t, n, _)| t == ty && n == name) {
                known.push((ty.clone(), name.clone(), r.clone()));
            }
        }
    }
    let mut map = |ty: &str, name: &str, own: &str| {
        if let Some((_, _, r)) = known.iter().find(|(t, n, _)| t == ty && n == name) {
            return r.clone();
        }
        let used = |r: &str| known.iter().any(|(_, _, u)| u == r);
        let to = if used(own) {
            let chapter = own.rsplit_once('/').map_or("", |(c, _)| c);
            (1..)
                .map(|n| format!("{chapter}/p{n}"))
                .find(|r| !used(r))
                .unwrap_or_default()
        } else {
            own.to_string()
        };
        known.push((ty.to_string(), name.to_string(), to.clone()));
        to
    };
    for c in &mut alone.claims {
        c.subject_local_ref = map(&c.subject_type, &c.subject_name, &c.subject_local_ref);
    }
    for p in &mut alone.particulars {
        p.subject_local_ref = map(&p.subject_type, &p.subject_name, &p.subject_local_ref);
    }
    alone
}

#[cfg(test)]
#[path = "window_alone_tests.rs"]
mod tests;
