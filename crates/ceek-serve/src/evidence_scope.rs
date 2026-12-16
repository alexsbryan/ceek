// SPDX-License-Identifier: AGPL-3.0-or-later
//! OICP v0.8 §2.22 (`evidence:scoped`): what a scoped evidence request may
//! read, one decider for every route. A request's `documents` names the
//! texts its spans must be cut from, and its `exclude` the ranges no span
//! may overlap. Search, align, verify and consult each push the scope into
//! their retrieval (search's index filter, the sentence rows scanned, align's
//! texts read whole, the source a reader is shown with its excluded ranges
//! blanked), and each checks its reply against [`Scope::admits_span`] before
//! it is sent. A named text no corpus read holds is named
//! ([`documents_unavailable`]), never widened to the corpus. A request that
//! names neither is [`Scope::whole`], and every route reads it as before.
//! corpus-engine-core's own.

use std::borrow::Cow;
use std::collections::HashSet;

use corpus_index::ingest_port::daemon::IngestPort;
use kernel_types::Sha256Hash;
use oicp_types::evidence::{reasons, DocumentUnavailable, Excluded, Span};
use oicp_types::KnowledgeResult;

use crate::oicp_evidence::open_for_reading;

/// Most passage hits one corpus's search reads to fill `limit` past its
/// exclusions: the request's limit doubled until enough are admitted, the
/// index runs out, or this bound.
const EXCLUDED_SEARCH_CEILING: usize = 4096;

/// A request's `documents` and `exclude`, read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Scope {
    /// The texts every span must be cut from, as named, repeats once; `None`
    /// is any text.
    documents: Option<Vec<Sha256Hash>>,
    /// The ranges no span may overlap.
    exclude: Vec<(Sha256Hash, u64, u64)>,
}

impl Scope {
    /// The scope that names nothing: every text, nothing excluded.
    pub fn whole() -> Self {
        Self::default()
    }

    /// The scope `documents` and `exclude` name, or the refusal's reason:
    /// [`reasons::NOT_A_TEXT_NAME`] for a name that is not 64 lowercase
    /// hex, [`reasons::RANGE_OUTSIDE_TEXT`] for a range whose start is past
    /// its end. Refused before any work, never read as "any text".
    pub fn of(documents: &[String], exclude: &[Excluded]) -> Result<Self, &'static str> {
        // v0.6 §2.8's reading of a name, so a search's `documents` means what
        // it meant before the scope existed.
        let documents = crate::oicp_evidence::search_scope(documents)
            .map_err(|_| reasons::NOT_A_TEXT_NAME)?
            .map(|names| {
                let mut seen = HashSet::new();
                names.into_iter().filter(|n| seen.insert(*n)).collect()
            });
        let name = |s: &str| Sha256Hash::from_hex(s).ok_or(reasons::NOT_A_TEXT_NAME);
        let exclude = exclude
            .iter()
            .map(|x| {
                if x.start > x.end {
                    return Err(reasons::RANGE_OUTSIDE_TEXT);
                }
                Ok((name(&x.text_sha256)?, x.start, x.end))
            })
            .collect::<Result<_, _>>()?;
        Ok(Scope { documents, exclude })
    }

    /// Whether the request named no scope at all.
    pub fn is_whole(&self) -> bool {
        self.documents.is_none() && self.exclude.is_empty()
    }

    /// The texts named, when any are.
    pub fn documents(&self) -> Option<&[Sha256Hash]> {
        self.documents.as_deref()
    }

    /// Whether any range is excluded.
    pub fn excludes(&self) -> bool {
        !self.exclude.is_empty()
    }

    /// Whether text `text` is one the scope reads.
    pub fn admits_text(&self, text: &Sha256Hash) -> bool {
        self.documents.as_ref().is_none_or(|d| d.contains(text))
    }

    /// Whether `[start, end)` of `text` overlaps an excluded range.
    pub fn excluded(&self, text: &Sha256Hash, start: u64, end: u64) -> bool {
        self.exclude
            .iter()
            .any(|(t, a, b)| t == text && start.max(*a) < end.min(*b))
    }

    /// Whether `[start, end)` of `text` may be a span of a scoped reply.
    pub fn admits(&self, text: &Sha256Hash, start: u64, end: u64) -> bool {
        self.admits_text(text) && !self.excluded(text, start, end)
    }

    /// Whether `span` may stand in a scoped reply: its text is named (or
    /// none is) and it overlaps no excluded range. A span whose text name
    /// does not read is admitted only by the whole scope.
    pub fn admits_span(&self, span: &Span) -> bool {
        match Sha256Hash::from_hex(&span.document.text_sha256) {
            Some(text) => self.admits(&text, span.start, span.end),
            None => self.is_whole(),
        }
    }

    /// Whether a search hit may be returned: by its span where it has one;
    /// one with no span only when its text is named and none of it is
    /// excluded, since where it stands cannot be checked.
    pub fn admits_hit(&self, hit: &KnowledgeResult) -> bool {
        if let Some(span) = &hit.span {
            return self.admits_span(span);
        }
        let text = hit
            .document
            .as_ref()
            .and_then(|d| Sha256Hash::from_hex(&d.text_sha256));
        match text {
            Some(text) => self.admits_text(&text) && !self.exclude.iter().any(|(t, ..)| *t == text),
            None => self.is_whole(),
        }
    }

    /// `body`, the stored text `text`, as a reader may be shown it: each
    /// excluded code point a space (a line break kept), so every offset is
    /// the stored text's and nothing excluded can be read, quoted or
    /// aligned. Borrowed when nothing of it is excluded.
    pub fn masked<'a>(&self, text: &Sha256Hash, body: &'a str) -> Cow<'a, str> {
        let ranges: Vec<(u64, u64)> = self
            .exclude
            .iter()
            .filter(|(t, a, b)| t == text && a < b)
            .map(|&(_, a, b)| (a, b))
            .collect();
        if ranges.is_empty() {
            return Cow::Borrowed(body);
        }
        Cow::Owned(
            body.chars()
                .enumerate()
                .map(|(i, c)| {
                    let i = i as u64;
                    if c != '\n' && ranges.iter().any(|&(a, b)| a <= i && i < b) {
                        ' '
                    } else {
                        c
                    }
                })
                .collect(),
        )
    }
}

/// Each text `scope` names that none of `corpora` holds with its words, in
/// the order named: [`reasons::TEXT_NOT_HELD`] when no corpus holds its
/// record, [`reasons::TEXT_NOT_STORED`] when one does without its words.
/// Empty when the scope names no text. A corpus that does not open, or keeps
/// no texts, holds none of them.
pub async fn documents_unavailable(
    engine: &dyn IngestPort,
    corpora: &[String],
    scope: &Scope,
) -> Vec<DocumentUnavailable> {
    let Some(named) = scope.documents() else {
        return Vec::new();
    };
    let (mut stored, mut recorded) = (HashSet::new(), HashSet::new());
    for corpus_id in corpora {
        let Ok(index) = open_for_reading(engine, corpus_id).await else {
            continue;
        };
        if let Ok(Ok(by_name)) = index.documents_for(named).await {
            for (name, records) in by_name {
                recorded.insert(name);
                if records.iter().any(|r| r.text_stored) {
                    stored.insert(name);
                }
            }
        }
    }
    let unavailable: Vec<DocumentUnavailable> = named
        .iter()
        .filter(|n| !stored.contains(*n))
        .map(|n| DocumentUnavailable {
            text_sha256: n.to_hex(),
            reason: if recorded.contains(n) {
                reasons::TEXT_NOT_STORED
            } else {
                reasons::TEXT_NOT_HELD
            }
            .into(),
        })
        .collect();
    if !unavailable.is_empty() {
        tracing::info!(
            named = named.len(),
            unavailable = unavailable.len(),
            "oicp scope: named texts not read, each named"
        );
    }
    unavailable
}

/// One corpus's passage hits under `scope`: its texts filtered inside the
/// index, as v0.6 §2.8's search is, and, when it excludes ranges, read
/// deeper until `limit` hits are admitted or the index runs out, so an
/// exclusion never shortens a reply the corpus can fill.
pub async fn search_corpus(
    index: &corpus_index::index::CorpusIndex,
    corpus_id: &str,
    query_embedding: &[f32],
    query_text: &str,
    limit: usize,
    scope: &Scope,
) -> corpus_index::error::Result<Vec<KnowledgeResult>> {
    let search = |k| {
        crate::oicp_evidence::search_corpus(
            index,
            corpus_id,
            query_embedding,
            query_text,
            k,
            scope.documents(),
        )
    };
    if !scope.excludes() {
        return search(limit).await;
    }
    let mut k = limit.max(1);
    loop {
        let hits = search(k).await?;
        let read = hits.len();
        let mut kept: Vec<KnowledgeResult> =
            hits.into_iter().filter(|h| scope.admits_hit(h)).collect();
        if kept.len() >= limit || read < k || k >= EXCLUDED_SEARCH_CEILING {
            tracing::debug!(
                corpus = corpus_id,
                read,
                kept = kept.len(),
                "oicp scope: passage hits read past the exclusions"
            );
            kept.truncate(limit);
            return Ok(kept);
        }
        k = (k * 2).min(EXCLUDED_SEARCH_CEILING);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(c: char) -> String {
        c.to_string().repeat(64)
    }

    #[test]
    fn a_malformed_name_or_range_is_refused_by_name() {
        assert_eq!(
            Scope::of(&["okafor2019".into()], &[]),
            Err(reasons::NOT_A_TEXT_NAME)
        );
        let backwards = Excluded {
            text_sha256: name('a'),
            start: 9,
            end: 3,
        };
        assert_eq!(
            Scope::of(&[], &[backwards]),
            Err(reasons::RANGE_OUTSIDE_TEXT)
        );
        assert!(Scope::of(&[], &[]).unwrap().is_whole());
    }

    #[test]
    fn a_masked_text_keeps_every_offset_and_hides_the_range() {
        let text = Sha256Hash::from_hex(&name('a')).unwrap();
        let scope = Scope::of(
            &[],
            &[Excluded {
                text_sha256: name('a'),
                start: 2,
                end: 9,
            }],
        )
        .unwrap();
        let masked = scope.masked(&text, "naïve\ncafé au lait");
        assert_eq!(masked, "na   \n   é au lait");
        assert_eq!(
            masked.chars().count(),
            "naïve\ncafé au lait".chars().count()
        );
        let other = Sha256Hash::from_hex(&name('b')).unwrap();
        assert!(matches!(scope.masked(&other, "x"), Cow::Borrowed("x")));
        assert!(scope.excluded(&text, 8, 12) && !scope.excluded(&text, 9, 12));
        assert!(scope.admits(&other, 2, 9));
    }
}
