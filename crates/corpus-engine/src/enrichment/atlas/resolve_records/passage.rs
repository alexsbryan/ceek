// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/corpus-engine/src/enrichment/atlas/resolve_records/passage.rs@4b029d3d0
//! A statement's passage: the words around it in its own document, the one
//! document a question holds (split from `resolve_records.rs`, arch-gate's
//! 800-line band).

use super::super::resolution_documents::fold_ws;
use super::{CONTEXT_BYTES, DOCUMENT_BYTES};

/// What a question quotes of its document: the whole body when it is within
/// `DOCUMENT_BYTES`, and otherwise one excerpt of about that size holding the
/// statement, with its byte range so the question can say it is a part.
///
/// The excerpts are fixed tiles, not a window that follows the statement:
/// they start every `DOCUMENT_BYTES / 2` bytes (the last one is flush with the
/// end), and a statement gets the tile whose centre is nearest its own. So
/// neighbouring statements are shown the same bytes, and a provider's prefix
/// cache can serve them. Each tile's edges are cut back to whitespace, so no
/// word is split, and widened if needed to hold the whole statement.
pub(super) fn document_view(
    body: &str,
    start: usize,
    end: usize,
) -> (&str, Option<(usize, usize)>) {
    if body.len() <= DOCUMENT_BYTES {
        return (body, None);
    }
    let step = DOCUMENT_BYTES / 2;
    let last = body.len() - DOCUMENT_BYTES;
    let mid = start + (end - start) / 2;
    let mut tile = 0;
    let mut best = usize::MAX;
    let mut at = 0;
    loop {
        let lo = at.min(last);
        let distance = (lo + DOCUMENT_BYTES / 2).abs_diff(mid);
        if distance < best {
            best = distance;
            tile = lo;
        }
        if lo == last {
            break;
        }
        at += step;
    }
    let mut lo = tile;
    let mut hi = tile + DOCUMENT_BYTES;
    while !body.is_char_boundary(lo) {
        lo += 1;
    }
    while !body.is_char_boundary(hi) {
        hi -= 1;
    }
    if lo > 0 {
        // Past the first run of whitespace, so the excerpt opens on a word.
        if let Some(cut) = body[lo..].find(char::is_whitespace) {
            lo += cut;
            lo += body[lo..].len() - body[lo..].trim_start().len();
        }
    }
    if hi < body.len() {
        if let Some(cut) = body[..hi].rfind(char::is_whitespace) {
            hi = cut;
        }
    }
    let lo = lo.min(start);
    let hi = hi.max(end);
    (&body[lo..hi], Some((lo, hi)))
}

/// `CONTEXT_BYTES` of `body` either side of a span, cut back to whitespace so
/// no word is split: the bounds of a statement's passage.
fn window(body: &str, start: usize, end: usize) -> (usize, usize) {
    let mut lo = start.saturating_sub(CONTEXT_BYTES);
    while !body.is_char_boundary(lo) {
        lo -= 1;
    }
    let mut hi = (end + CONTEXT_BYTES).min(body.len());
    while !body.is_char_boundary(hi) {
        hi += 1;
    }
    if lo > 0 {
        if let Some(cut) = body[lo..start].find(char::is_whitespace) {
            lo += cut;
        }
    }
    if hi < body.len() {
        if let Some(cut) = body[end..hi].rfind(char::is_whitespace) {
            hi = end + cut;
        }
    }
    (lo, hi)
}

/// A statement's passage, whitespace folded.
pub(super) fn context(body: &str, start: usize, end: usize) -> String {
    let (lo, hi) = window(body, start, end);
    fold_ws(&body[lo..hi])
}

/// A statement's passage with its own words in `[[` `]]`.
pub(crate) fn marked_context(body: &str, start: usize, end: usize) -> String {
    let (lo, hi) = window(body, start, end);
    fold_ws(&format!(
        "{}[[{}]]{}",
        &body[lo..start],
        &body[start..end],
        &body[end..hi]
    ))
}

/// The whole lines a statement's span lies on, whitespace folded: the lines
/// it cites. What a later RESOLVE question quotes of its document (C2,
/// narrowed). A span narrower than a line (a gold mention) is widened to its
/// line. A body with no line break is the default path's folded text
/// (`resolution_documents::body`), where the span is the reader's cited lines
/// already, so it stands as it is.
pub(super) fn lines_of(body: &str, start: usize, end: usize) -> String {
    if !body.contains('\n') {
        return fold_ws(&body[start..end]);
    }
    let lo = body[..start].rfind('\n').map_or(0, |at| at + 1);
    let hi = body[end..].find('\n').map_or(body.len(), |at| end + at);
    fold_ws(&body[lo..hi])
}

#[cfg(test)]
mod document_view_tests {
    use super::super::DOCUMENT_BYTES;
    use super::document_view;

    fn long_doc() -> String {
        (0..4000).map(|i| format!("word{i} ")).collect()
    }

    #[test]
    fn a_document_within_the_budget_is_quoted_whole() {
        let body = "A short ticket. The customer asks for a refund.";
        let (shown, excerpt) = document_view(body, 16, 47);
        assert_eq!(shown, body);
        assert_eq!(excerpt, None);
    }

    #[test]
    fn a_long_document_is_quoted_as_an_excerpt_holding_the_statement() {
        let body = long_doc();
        assert!(body.len() > 2 * DOCUMENT_BYTES);
        let start = body.find("word2500 ").unwrap();
        let end = start + "word2500".len();
        let (shown, excerpt) = document_view(&body, start, end);
        let (lo, hi) = excerpt.expect("cut");
        assert!(lo <= start && end <= hi, "{lo}..{hi} misses {start}..{end}");
        assert!(shown.len() <= DOCUMENT_BYTES, "{}", shown.len());
        assert!(shown.contains("word2500 "));
        assert!(!shown.starts_with(char::is_whitespace) || lo == 0);
    }

    #[test]
    fn neighbouring_statements_share_one_excerpt() {
        let body = long_doc();
        let a = body.find("word2500 ").unwrap();
        let b = body.find("word2510 ").unwrap();
        assert_eq!(
            document_view(&body, a, a + 8),
            document_view(&body, b, b + 8)
        );
    }

    #[test]
    fn the_ends_of_a_long_document_are_reachable() {
        let body = long_doc();
        let (first, _) = document_view(&body, 0, 5);
        assert!(first.starts_with("word0 "));
        let tail = body.trim_end().rfind(' ').unwrap() + 1;
        let (last, ex) = document_view(&body, tail, body.trim_end().len());
        assert!(
            last.ends_with("word3999") || last.ends_with("word3999 "),
            "{:?}",
            &last[last.len() - 20..]
        );
        assert_eq!(ex.unwrap().1 >= tail, true);
    }
}
