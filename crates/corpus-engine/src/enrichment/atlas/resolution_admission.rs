// SPDX-License-Identifier: AGPL-3.0-or-later
//! Which documents a claim kind may come from (`documents` on a claim type,
//! [`DocumentFilter`]), held to every claim before RESOLVE makes records of
//! them: a reader's and a rule's alike.
//!
//! A claim whose own document the kind does not admit is refused, recorded as
//! a failure naming the kind, the document and the claim's words, and is not
//! re-kinded: what it should have been is the reader's to say, not this
//! pass's. A claim whose document cannot be found is kept and counted as not
//! judged, since the filter cannot be applied to a document it cannot see.
//!
//! Failing input, named: court-graph-all (2026-11-11). Of 90 model-read
//! `holding` claims, the declared "what an opinion says the law is", 6 were
//! read from dissents, 1 from a concurrence in part and 1 from counsel's oral
//! argument. Of 37 `disposition` claims, 5 came from dissents and 3 from
//! argument. In San Jacinto a `holding` was said by Stewart, who dissented
//! (court-graph FINDINGS §23).
//!
//! A kind read only by its rules (`read_by = "rules"`, spec/ONTOLOGY.md 4.4)
//! is held here too: a claim of it the window reader read is refused and
//! recorded, a rule's kept ([`refuse_reader_claims_of_rule_kinds`]).

use std::collections::BTreeMap;

use serde_json::Value;
use tracing::{debug, info};

use super::resolution_documents::SectionDocuments;
use super::resolution_rules::RULE_ATTRIBUTE;
use crate::enrichment::ontology::OntologyPolicies;
use crate::enrichment::pipeline::document_read::SOURCE_DOCUMENT_ATTRIBUTE;
use crate::enrichment::pipeline::types::{PhaseFailure, PhaseFailureKind, PipelinePhase};
use crate::enrichment::pipeline::SectionExtraction;

/// What the pass did, per claim kind that declares `documents`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AdmissionReport {
    /// Kind → (admitted, refused, not judged).
    pub kinds: BTreeMap<String, (usize, usize, usize)>,
}

impl AdmissionReport {
    /// One line per kind, for the resolve step's output.
    pub fn summary_lines(&self) -> Vec<String> {
        self.kinds
            .iter()
            .map(|(kind, (admitted, refused, unjudged))| {
                format!(
                    "documents {kind}: {admitted} claim(s) from an admitted document, \
                     {refused} refused, {unjudged} not judged (document not found)"
                )
            })
            .collect()
    }
}

/// Hold each claim of a kind that declares `documents` to its own document;
/// remove those refused, each recorded in `failures`.
pub fn admit_claims_by_document(
    sections: &mut [SectionExtraction],
    documents: &SectionDocuments,
    policies: &OntologyPolicies,
    failures: &mut Vec<PhaseFailure>,
) -> AdmissionReport {
    let filters: BTreeMap<&str, _> = policies
        .shape
        .types
        .iter()
        .filter(|t| !t.documents.is_empty())
        .map(|t| (t.name.as_str(), &t.documents))
        .collect();
    let mut report = AdmissionReport::default();
    if filters.is_empty() {
        return report;
    }
    for section in sections.iter_mut() {
        let sid = section.section_id.clone();
        section.claims.retain(|claim| {
            let Some(kind) = claim.claim_kind.as_deref() else {
                return true;
            };
            let Some(filter) = filters.get(kind) else {
                return true;
            };
            let tally = report.kinds.entry(kind.to_string()).or_default();
            let doc = claim
                .attributes
                .get(SOURCE_DOCUMENT_ATTRIBUTE)
                .and_then(Value::as_str)
                .and_then(|d| documents.document_for_section(&sid, d));
            let Some(doc) = doc else {
                tally.2 += 1;
                return true;
            };
            if filter.admits(doc.metadata()) {
                tally.0 += 1;
                return true;
            }
            tally.1 += 1;
            debug!(section = %sid, document = %doc.key(), kind, "atlas/admission: claim refused by its kind's documents");
            failures.push(PhaseFailure {
                phase: PipelinePhase::Resolve,
                subject: format!("sketch:claim:{sid}@{}", doc.key()),
                kind: PhaseFailureKind::ClaimDocumentNotAdmitted,
                reason: format!(
                    "a `{kind}` from document `{}`, which `{kind}`'s `documents` does not admit: {:?}",
                    doc.key(),
                    claim.content
                ),
                raw_response_head: None,
            });
            false
        });
    }
    for (kind, (a, r, u)) in &report.kinds {
        info!(
            kind,
            admitted = a,
            refused = r,
            unjudged = u,
            "atlas/admission: claims held to their kind's documents"
        );
    }
    report
}

/// Refuse every claim the window reader read of a kind read only by its rules
/// (`read_by = "rules"`, spec/ONTOLOGY.md 4.4, law R1), each recorded in
/// `failures` with its kind, document and words; keep every claim a rule read
/// (it carries [`RULE_ATTRIBUTE`]). Run on the sections once the rules' claims
/// are added, so a store read before the kind was given to its rules
/// re-resolves from its recorded reads with no new read. Returns the count
/// refused per kind.
pub fn refuse_reader_claims_of_rule_kinds(
    sections: &mut [SectionExtraction],
    policies: &OntologyPolicies,
    failures: &mut Vec<PhaseFailure>,
) -> BTreeMap<String, usize> {
    let ruled: Vec<&str> = policies
        .shape
        .types
        .iter()
        .filter(|t| t.read_only_by_rules())
        .map(|t| t.name.as_str())
        .collect();
    let mut refused: BTreeMap<String, usize> = ruled.iter().map(|k| (k.to_string(), 0)).collect();
    if ruled.is_empty() {
        return refused;
    }
    for section in sections.iter_mut() {
        let sid = section.section_id.clone();
        section.claims.retain(|claim| {
            let Some(kind) = claim.claim_kind.as_deref().filter(|k| ruled.contains(k)) else {
                return true;
            };
            if claim.attributes.contains_key(RULE_ATTRIBUTE) {
                return true;
            }
            *refused.entry(kind.to_string()).or_default() += 1;
            let doc = claim
                .attributes
                .get(SOURCE_DOCUMENT_ATTRIBUTE)
                .and_then(Value::as_str);
            let words = claim.quotable_excerpt.as_deref().unwrap_or(&claim.content);
            failures.push(PhaseFailure {
                phase: PipelinePhase::Resolve,
                subject: match doc {
                    Some(d) => format!("sketch:claim:{sid}@{d}"),
                    None => format!("sketch:claim:{sid}"),
                },
                kind: PhaseFailureKind::ClaimKindReadByRules,
                reason: format!(
                    "a `{kind}` the reader read from document `{}`, and `{kind}` is read only \
                     by its rules (read_by = \"rules\"): {words:?}",
                    doc.unwrap_or("(none named)")
                ),
                raw_response_head: None,
            });
            false
        });
    }
    for (kind, n) in &refused {
        info!(
            kind,
            refused = n,
            "atlas/admission: reader claims of a kind read only by its rules refused"
        );
    }
    refused
}

#[cfg(test)]
#[path = "resolution_admission_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "read_by_laws_tests.rs"]
mod read_by_laws_tests;
