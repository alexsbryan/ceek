// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai shared/crates/corpus-index/src/index/texts_holding.rs@4b029d3d0
//! Every stored text a predicate keeps: the align route's verbatim recall
//! (OICP v0.6 §2.18), which reads the corpus's texts rather than trusting a
//! lexical top-k to have reached the one a quotation stands in.

use std::collections::BTreeSet;

use kernel_types::Sha256Hash;

use super::{documents, CorpusIndex, TextLookup};
use crate::corpus::Corpus;
use crate::error::Result;

impl CorpusIndex {
    /// The names of the stored texts whose words `keep` accepts, in name
    /// order. Each text is read from the documents layer, or the old `texts/`
    /// file when the corpus predates the layer; the predicate is a filter, so
    /// the bytes are not rehashed here (a text a caller then reads through
    /// [`CorpusIndex::text`] is). A text recorded stored whose row or file is
    /// missing or not UTF-8 is skipped and said at warn. One scan of the
    /// record table, then one row selection (or file read) per distinct
    /// stored text.
    pub async fn texts_holding(
        &self,
        keep: impl Fn(&str) -> bool,
    ) -> Result<TextLookup<Vec<Sha256Hash>>> {
        let records = match self.documents().await? {
            Ok((_, records)) => records,
            Err(absence) => return Ok(Err(absence)),
        };
        let names: BTreeSet<Sha256Hash> = records
            .iter()
            .filter(|r| r.text_stored)
            .map(|r| r.text_sha256)
            .collect();
        let wanted: BTreeSet<Sha256Hash> = names.clone();
        let mut seen: BTreeSet<Sha256Hash> = BTreeSet::new();
        let (mut kept, mut bytes, mut unread) = (Vec::new(), 0usize, 0usize);
        // The layer is scanned one row group at a time: the verbatim scan
        // reads every text, so holding the corpus in memory is not an option.
        documents::for_each_text(self.path(), |name, text, _| {
            if !wanted.contains(&name) || !seen.insert(name) {
                return Ok(());
            }
            bytes += text.len();
            if keep(text) {
                kept.push(name);
            }
            Ok(())
        })?;
        // A corpus built before the layer, or one whose layer is partial,
        // keeps the rest in `texts/`.
        let dir = Corpus::texts_in(self.path());
        for name in names.iter().filter(|n| !seen.contains(n)) {
            let path = dir.join(name.to_hex());
            let text = match std::fs::read(&path).map(String::from_utf8) {
                Ok(Ok(text)) => text,
                Ok(Err(e)) => {
                    tracing::warn!(corpus = %self.corpus_id(), %name, error = %e, "texts_holding: a stored text is not UTF-8; skipped");
                    unread += 1;
                    continue;
                }
                Err(e) => {
                    tracing::warn!(corpus = %self.corpus_id(), %name, path = %path.display(), error = %e, "texts_holding: a stored text is unreadable; skipped");
                    unread += 1;
                    continue;
                }
            };
            bytes += text.len();
            if keep(&text) {
                kept.push(*name);
            }
        }
        tracing::debug!(
            corpus = %self.corpus_id(),
            texts = names.len(),
            bytes,
            unread,
            kept = kept.len(),
            "texts_holding: stored texts read"
        );
        Ok(Ok(kept))
    }
}
