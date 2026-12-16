// SPDX-License-Identifier: AGPL-3.0-or-later
//! Placement rule v1 for a field atlas (docs/SEP_EVAL_PLAN.md step 4).
//!
//! A quote places to a chunk when its canonical form appears verbatim in one
//! chunk of its article. Canonical form: NFKC, zero-width characters removed,
//! curly quotes straightened, whitespace collapsed, case kept. Ellipses split
//! the quote into fragments, and every fragment must appear in that same
//! chunk. Anything else stays unplaced, with a reason recorded.
//!
//! This is not `enrichment::atlas::resolution_placement::place_index_chunks`.
//! That rule walks a build's in-memory atoms, maps a section id to its
//! documents, and reads the evidence quote from the same build. A field atlas
//! is a directory of finished `atoms.json`/`edges.json` files beside the main
//! corpus; its section ids name no main-corpus document, so this rule anchors
//! the atlas to its article by the sibling directory's slug and places by the
//! quote alone. The strictness is the point: one chunk must hold every
//! fragment, or the record stays unplaced and says why.

use std::collections::HashMap;
use std::path::Path;

use unicode_normalization::UnicodeNormalization;

use corpus_index::index::{read_chunks_layer, read_documents_layer};

use crate::error::Result;

/// Why a quote did not place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Unplaced {
    /// The sibling atlas directory's slug names no document in the main corpus.
    NoArticle,
    /// The record cites no evidence chunk.
    NoEvidence,
    /// The evidence carries no quote to find.
    NoQuote,
    /// No chunk of the article holds every fragment.
    NoChunk,
    /// More than one chunk of the article holds every fragment.
    SeveralChunks,
}

impl Unplaced {
    /// One line for the export report.
    pub fn label(self) -> &'static str {
        match self {
            Unplaced::NoArticle => "no article",
            Unplaced::NoEvidence => "no evidence",
            Unplaced::NoQuote => "no quote",
            Unplaced::NoChunk => "quote in no chunk",
            Unplaced::SeveralChunks => "quote in several chunks",
        }
    }
}

/// What placement found for one quote.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    /// The one chunk of the article that holds every fragment.
    Placed(u64),
    /// Why it stayed unplaced.
    Unplaced(Unplaced),
}

impl Placement {
    /// The placed chunk id, when there is one.
    pub fn chunk(self) -> Option<u64> {
        match self {
            Placement::Placed(id) => Some(id),
            Placement::Unplaced(_) => None,
        }
    }
}

/// The main corpus's chunks and documents, indexed for rule v1.
pub struct PlacementIndex {
    by_doc: HashMap<String, Vec<(u64, String)>>,
    by_slug: HashMap<String, String>,
}

impl PlacementIndex {
    /// Read the main corpus's open layers once.
    pub fn new(index_dir: &Path) -> Result<Self> {
        let mut by_doc: HashMap<String, Vec<(u64, String)>> = HashMap::new();
        for chunk in read_chunks_layer(index_dir)? {
            let Some(text) = chunk.text else { continue };
            by_doc
                .entry(chunk.doc_id)
                .or_default()
                .push((chunk.chunk_id, canonical(&text)));
        }
        let mut by_slug = HashMap::new();
        for doc in read_documents_layer(index_dir)? {
            if let Some(slug) = slug_of(&doc.doc_id) {
                by_slug.entry(slug.to_string()).or_insert(doc.doc_id);
            }
        }
        Ok(Self { by_doc, by_slug })
    }

    /// The article a sibling atlas directory (`<corpus-id>-<slug>/atlas`)
    /// belongs to, or `None` when the slug names no document.
    pub fn article_of(&self, corpus_id: &str, atlas_dir: &Path) -> Option<&str> {
        let sibling = atlas_dir.parent()?.file_name()?.to_str()?;
        let slug = sibling.strip_prefix(corpus_id)?.strip_prefix('-')?;
        self.by_slug.get(slug).map(String::as_str)
    }

    /// Place `quote` in one chunk of `doc_id`.
    pub fn place(&self, doc_id: &str, quote: &str) -> Placement {
        let Some(chunks) = self.by_doc.get(doc_id) else {
            return Placement::Unplaced(Unplaced::NoArticle);
        };
        let fragments = fragments(quote);
        if fragments.is_empty() {
            return Placement::Unplaced(Unplaced::NoQuote);
        }
        let mut hit = None;
        for (chunk_id, text) in chunks {
            if fragments.iter().all(|fragment| text.contains(fragment)) {
                if hit.is_some() {
                    return Placement::Unplaced(Unplaced::SeveralChunks);
                }
                hit = Some(*chunk_id);
            }
        }
        match hit {
            Some(id) => Placement::Placed(id),
            None => Placement::Unplaced(Unplaced::NoChunk),
        }
    }
}

/// The canonical form rule v1 matches on: NFKC, zero-width characters
/// removed, curly quotes straightened, whitespace collapsed, case kept.
pub fn canonical(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut space = false;
    for c in text.nfkc() {
        match c {
            '\u{200b}' | '\u{200c}' | '\u{200d}' | '\u{2060}' | '\u{feff}' => {}
            '\u{2018}' | '\u{2019}' | '\u{02bc}' => {
                push_space(&mut out, &mut space);
                out.push('\'');
            }
            '\u{201c}' | '\u{201d}' => {
                push_space(&mut out, &mut space);
                out.push('"');
            }
            c if c.is_whitespace() => space = true,
            c => {
                push_space(&mut out, &mut space);
                out.push(c);
            }
        }
    }
    out
}

fn push_space(out: &mut String, space: &mut bool) {
    if *space && !out.is_empty() {
        out.push(' ');
    }
    *space = false;
}

/// The quote's fragments: ellipses (`...` or `…`, in runs) split it, and each
/// fragment is canonicalised. Empty fragments are dropped.
pub fn fragments(quote: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut dots = 0;
    for c in quote.chars() {
        if c == '.' {
            dots += 1;
            continue;
        }
        if c == '\u{2026}' {
            dots += 3;
            continue;
        }
        if dots >= 3 {
            out.push(canonical(&current));
            current.clear();
        } else {
            for _ in 0..dots {
                current.push('.');
            }
        }
        dots = 0;
        current.push(c);
    }
    if dots >= 3 {
        out.push(canonical(&current));
    } else {
        for _ in 0..dots {
            current.push('.');
        }
        out.push(canonical(&current));
    }
    out.retain(|fragment| !fragment.is_empty());
    out
}

/// The last path segment of a document id: the slug an atlas directory names.
fn slug_of(doc_id: &str) -> Option<&str> {
    let trimmed = doc_id.trim_end_matches('/');
    let last = trimmed.rsplit('/').next()?;
    (!last.is_empty()).then_some(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_folds_the_rule_and_keeps_case() {
        assert_eq!(
            canonical("  The\u{200b} \u{201c}Thing\u{201d}\n\tis  here  "),
            "The \"Thing\" is here"
        );
        assert_eq!(canonical("ＡＢＣ"), "ABC", "NFKC folds fullwidth forms");
        assert_eq!(canonical("A  B"), "A B");
    }

    #[test]
    fn an_ellipsis_splits_fragments_and_requires_every_one() {
        assert_eq!(
            fragments("alpha\u{2026}beta...gamma"),
            vec!["alpha", "beta", "gamma"]
        );
        let index = PlacementIndex {
            by_doc: HashMap::from([(
                "doc".to_string(),
                vec![(7, "alpha and beta but not the third".to_string())],
            )]),
            by_slug: HashMap::new(),
        };
        assert_eq!(index.place("doc", "alpha...beta"), Placement::Placed(7));
        assert_eq!(
            index.place("doc", "alpha...missing"),
            Placement::Unplaced(Unplaced::NoChunk),
            "plant 1: a fragment not in the text must not place"
        );
    }

    #[test]
    fn several_chunks_holding_the_quote_stay_unplaced() {
        let index = PlacementIndex {
            by_doc: HashMap::from([(
                "doc".to_string(),
                vec![
                    (1, "the same words".to_string()),
                    (2, "the same words".to_string()),
                ],
            )]),
            by_slug: HashMap::new(),
        };
        assert_eq!(
            index.place("doc", "the same words"),
            Placement::Unplaced(Unplaced::SeveralChunks)
        );
    }

    #[test]
    fn the_sibling_slug_names_the_article() {
        let index = PlacementIndex {
            by_doc: HashMap::new(),
            by_slug: HashMap::from([(
                "abduction".to_string(),
                "https://plato.stanford.edu/entries/abduction/".to_string(),
            )]),
        };
        assert_eq!(
            index.article_of("sep", Path::new("/indexes/sep-abduction/atlas")),
            Some("https://plato.stanford.edu/entries/abduction/")
        );
        assert_eq!(
            index.article_of("sep", Path::new("/indexes/sep-unknown/atlas")),
            None
        );
    }
}
