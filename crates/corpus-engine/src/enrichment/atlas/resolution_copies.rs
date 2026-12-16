// SPDX-License-Identifier: AGPL-3.0-or-later
//! One statement read twice, once in its own message and once in a copy of
//! that message embedded in a later one (a reply's quoted original, a
//! forward), is one claim.
//!
//! The mail extractor splits an embedded message out as a document of its
//! own and marks it `embedded_in` its carrier (`extractors::email_embedded`).
//! When the original is also stored, the reader reads the same words twice,
//! in two documents, and two claims stand for one act. Two claims are one
//! when they have the same kind, the same speaker (or both none), the same
//! quoted words (whitespace and case folded), and their documents are the same
//! message: at least one is embedded, and both carry a date equal to the
//! minute. Claims from two stored messages never fold ("Done!" twice is two
//! acts), nor when a date is missing or unreadable. The kept claim is the
//! stored document's, else the earliest dated, else the first; it records the
//! other documents in `also_read_in`, and the copy is removed with every edge
//! to or from it.
//!
//! Why: the work-mail miniature (one mailbox, 10 windows, 2026-12-09) held 4
//! of 56 statements twice, each once in its message and once in a later
//! message's embedded copy, so "every promise" would count one promise twice.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, FixedOffset};
use serde_json::Value;
use tracing::{debug, info};

use super::atoms::{AtomId, Claim};
use super::edges::Edge;
use super::resolution::fold;
use super::resolution_documents::{locate, SectionDocuments};

/// The attribute a kept claim lists the other documents it was read in.
pub const ALSO_READ_IN_ATTRIBUTE: &str = "also_read_in";

/// The document field that marks a message embedded in another.
const EMBEDDED_IN: &str = "embedded_in";

/// What the fold did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CopiesReport {
    /// Claims removed as a reading of an embedded copy of another's message.
    pub folded: usize,
    /// Edges removed with them.
    pub edges_removed: usize,
    /// Each removed claim, and the claim it is now: what still names the
    /// removed id (a position's evidence, an opposition's side) names the kept.
    pub replaced: BTreeMap<AtomId, AtomId>,
}

impl CopiesReport {
    pub fn summary(&self) -> String {
        format!(
            "{} claim(s) read again in an embedded copy folded into their original ({} edge(s) removed)",
            self.folded, self.edges_removed
        )
    }
}

struct Reading {
    index: usize,
    doc: String,
    embedded: bool,
    minute: DateTime<FixedOffset>,
}

/// Fold each claim read again in an embedded copy of its message into the one
/// read in the message itself (module note). `claims` and `edges` are edited
/// in place; nothing else may hold the removed claims' ids yet.
pub fn fold_embedded_copies(
    claims: &mut Vec<Claim>,
    edges: &mut Vec<Edge>,
    documents: &SectionDocuments,
) -> CopiesReport {
    let mut groups: BTreeMap<(String, String, String), Vec<Reading>> = BTreeMap::new();
    for (index, claim) in claims.iter().enumerate() {
        let Ok(doc) = locate(claim, documents) else {
            continue;
        };
        let meta = doc.metadata();
        let Some(minute) = meta.get("date").and_then(Value::as_str).and_then(to_minute) else {
            continue;
        };
        let embedded = meta
            .get(EMBEDDED_IN)
            .and_then(Value::as_str)
            .is_some_and(|c| !c.trim().is_empty());
        let words = claim
            .quotable_excerpt
            .as_deref()
            .unwrap_or(claim.content.as_str());
        let key = (
            claim.claim_kind.clone().unwrap_or_default(),
            claim
                .attributed_to
                .as_ref()
                .map(|a| a.as_str().to_string())
                .unwrap_or_default(),
            fold(&words.split_whitespace().collect::<Vec<_>>().join(" ")),
        );
        groups.entry(key).or_default().push(Reading {
            index,
            doc: doc.key().to_string(),
            embedded,
            minute,
        });
    }
    let mut drop: BTreeSet<usize> = BTreeSet::new();
    let mut also: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    let mut kept_for: BTreeMap<usize, usize> = BTreeMap::new();
    for readings in groups.values() {
        // Same message: the same minute. Within one minute, any embedded
        // reading joins the others; two stored ones alone never do.
        let mut by_minute: BTreeMap<DateTime<FixedOffset>, Vec<&Reading>> = BTreeMap::new();
        for r in readings {
            by_minute.entry(r.minute).or_default().push(r);
        }
        for same in by_minute.values() {
            let docs: BTreeSet<&str> = same.iter().map(|r| r.doc.as_str()).collect();
            if docs.len() < 2 || !same.iter().any(|r| r.embedded) {
                continue;
            }
            let stored: Vec<&&Reading> = same.iter().filter(|r| !r.embedded).collect();
            if stored.len() > 1 {
                // Two stored messages in one minute are two messages.
                continue;
            }
            let keep = stored
                .first()
                .map(|r| r.index)
                .unwrap_or_else(|| same.iter().map(|r| r.index).min().unwrap_or(0));
            let keep_doc = same
                .iter()
                .find(|r| r.index == keep)
                .map(|r| r.doc.clone())
                .unwrap_or_default();
            for r in same.iter().filter(|r| r.index != keep) {
                drop.insert(r.index);
                kept_for.insert(r.index, keep);
                if r.doc != keep_doc {
                    let list = also.entry(keep).or_default();
                    if !list.contains(&r.doc) {
                        list.push(r.doc.clone());
                    }
                }
            }
        }
    }
    let mut report = CopiesReport::default();
    if drop.is_empty() {
        return report;
    }
    for (keep, docs) in &also {
        debug!(claim = %claims[*keep].id.as_str(), also = ?docs, "atlas/copies: a statement read again in an embedded copy is one claim");
        claims[*keep].attributes.insert(
            ALSO_READ_IN_ATTRIBUTE.to_string(),
            Value::from(docs.clone()),
        );
    }
    report.replaced = kept_for
        .iter()
        .map(|(d, k)| (claims[*d].id.clone(), claims[*k].id.clone()))
        .collect();
    let gone: BTreeSet<AtomId> = drop.iter().map(|i| claims[*i].id.clone()).collect();
    let before = edges.len();
    edges.retain(|e| !gone.contains(&e.source) && !gone.contains(&e.target));
    report.edges_removed = before - edges.len();
    let mut i = 0;
    claims.retain(|_| {
        let keep = !drop.contains(&i);
        i += 1;
        keep
    });
    report.folded = drop.len();
    info!(
        folded = report.folded,
        edges_removed = report.edges_removed,
        "atlas/copies: claims read again in embedded copies folded"
    );
    report
}

/// A document date to the minute: RFC 2822 (mail) or RFC 3339.
fn to_minute(raw: &str) -> Option<DateTime<FixedOffset>> {
    let t = DateTime::parse_from_rfc2822(raw.trim())
        .or_else(|_| DateTime::parse_from_rfc3339(raw.trim()))
        .ok()?;
    let secs = t.timestamp() - t.timestamp().rem_euclid(60);
    DateTime::from_timestamp(secs, 0).map(|u| u.fixed_offset())
}

#[cfg(test)]
#[path = "resolution_copies_tests.rs"]
mod tests;
