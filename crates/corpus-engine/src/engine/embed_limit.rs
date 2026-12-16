// SPDX-License-Identifier: AGPL-3.0-or-later
//! One long embedding input never fails an install (cec-rc1-reach; zoracite
//! orders/rc1-root-causes, row rc1-reach).
//!
//! zoracite's m1 bank failed its whole 57-book install on one embedding of
//! 8,197 tokens over the model's 8,192 (milton1667), and nietzsche1886 the
//! same at 8,722: the model service refused the request, the embed retried
//! twice, and the install failed. The chunker that made those inputs is
//! fixed (`chunkers::paragraph`), but any chunker, recipe or text can still
//! hand the embedder something longer than its model takes. Here, before a
//! chunk is embedded, one longer than the host's declared limit is **split**
//! into consecutive pieces, each its own chunk with its own vector.
//!
//! Split, not truncated, because a truncated input leaves the chunk's tail
//! with no vector, so a passage there is never found by meaning. A piece is
//! as exact as the chunk it came from: its span is the sub-range of the
//! chunk's span it covers in the stored text, so `text[span]` is the piece's
//! body whenever `text[span]` was the chunk's. A chunk with no exact span (a
//! normalized join) gives pieces with none, as before. The stored document
//! text is never changed, so an alignment against it is unaffected.
//!
//! The limit is in bytes because the host derives it from its model's
//! context in tokens, and a byte-level tokenizer never makes more tokens
//! than bytes (each token decodes to at least one byte). Pieces end at the
//! last whitespace in the second half of the window, otherwise at a char
//! boundary, and carry no overlap.

use corpus_index::chunkers::{title_headed, title_unheaded, ChunkSpan};

/// The chunks of one document with each one longer than `limit` bytes
/// split into exact pieces of at most `limit` bytes, title header included.
/// `text` is the stored text the spans index; `None` leaves them as they
/// are.
pub(crate) fn fit_embed_limit(
    chunks: Vec<(String, Option<ChunkSpan>)>,
    title: Option<&str>,
    text: &str,
    limit: Option<usize>,
) -> Vec<(String, Option<ChunkSpan>)> {
    let Some(limit) = limit else {
        return chunks;
    };
    let mut out = Vec::with_capacity(chunks.len());
    for (content, span) in chunks {
        if content.len() <= limit {
            out.push((content, span));
            continue;
        }
        // The body is the text's own slice when the span is exact.
        let exact = span.filter(|s| text.get(s.start..s.end).is_some());
        let body = match exact {
            Some(s) => &text[s.start..s.end],
            None => title_unheaded(title, &content),
        };
        let header = title.map_or(0, |t| t.len() + 2);
        let budget = limit.saturating_sub(header).max(1);
        let pieces = pieces(body, budget);
        tracing::warn!(
            bytes = content.len(),
            limit,
            pieces = pieces.len(),
            "ingest: a chunk over the embed model's limit is split before it is embedded"
        );
        for (start, end) in pieces {
            let piece = &body[start..end];
            let span = exact.map(|s| ChunkSpan {
                start: s.start + start,
                end: s.start + end,
            });
            out.push((title_headed(title, piece), span));
        }
    }
    out
}

/// A document-level embedding override (`ExtractedDoc::embed_text`, a
/// summary, not text a span is cut from) cut to `limit` bytes at the last
/// char boundary within it. It cannot be split: its one chunk has one
/// vector. Said in the log, never silent.
pub(crate) fn truncate_override(summary: &str, limit: Option<usize>) -> String {
    match limit {
        Some(limit) if summary.len() > limit => {
            let cut = floor_boundary(summary, limit);
            tracing::warn!(
                bytes = summary.len(),
                limit,
                "ingest: a document's embedding override over the embed model's limit is cut to it"
            );
            summary[..cut].to_string()
        }
        _ => summary.to_string(),
    }
}

/// Byte ranges of `body`, consecutive, each at most `budget` bytes and none
/// empty, with the whitespace between them left out.
fn pieces(body: &str, budget: usize) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = skip_space(body, 0);
    while start < body.len() {
        let rest = &body[start..];
        let end = if rest.len() <= budget {
            body.len()
        } else {
            let window = floor_boundary(rest, budget);
            let cut = rest[..window]
                .rfind(char::is_whitespace)
                .filter(|at| *at > window / 2)
                .unwrap_or(window);
            // A first char wider than the budget still makes progress.
            let cut = if cut == 0 {
                rest.chars().next().map_or(rest.len(), char::len_utf8)
            } else {
                cut
            };
            start + cut
        };
        let trimmed = body[start..end].trim_end();
        if !trimmed.is_empty() {
            out.push((start, start + trimmed.len()));
        }
        start = skip_space(body, end);
    }
    out
}

fn skip_space(body: &str, from: usize) -> usize {
    body[from..]
        .char_indices()
        .find(|(_, c)| !c.is_whitespace())
        .map_or(body.len(), |(at, _)| from + at)
}

fn floor_boundary(s: &str, at: usize) -> usize {
    let mut at = at.min(s.len());
    while !s.is_char_boundary(at) {
        at -= 1;
    }
    at
}

#[cfg(test)]
mod tests {
    use super::*;

    fn whole(text: &str, title: Option<&str>) -> Vec<(String, Option<ChunkSpan>)> {
        vec![(
            title_headed(title, text),
            Some(ChunkSpan {
                start: 0,
                end: text.len(),
            }),
        )]
    }

    /// A chunk over the limit becomes pieces under it, each the exact slice
    /// its span names, together covering every word of the chunk in order.
    #[test]
    fn a_chunk_over_the_limit_is_split_into_exact_pieces() {
        let text = "Of Man's first disobedience, and the fruit ".repeat(400);
        let title = Some("milton1667");
        let fitted = fit_embed_limit(whole(&text, title), title, &text, Some(1000));
        println!("{} bytes in {} pieces", text.len(), fitted.len());
        assert!(fitted.len() > 1, "split");
        let mut words = Vec::new();
        for (content, span) in &fitted {
            assert!(content.len() <= 1000, "a piece of {} bytes", content.len());
            let span = span.expect("an exact chunk's pieces are exact");
            let body = &text[span.start..span.end];
            assert_eq!(content, &title_headed(title, body));
            words.extend(body.split_whitespace());
        }
        assert_eq!(words, text.split_whitespace().collect::<Vec<_>>());
    }

    #[test]
    fn with_no_limit_or_under_it_the_chunks_are_unchanged() {
        let text = "short text";
        assert_eq!(
            fit_embed_limit(whole(text, None), None, text, None),
            whole(text, None)
        );
        assert_eq!(
            fit_embed_limit(whole(text, None), None, text, Some(64)),
            whole(text, None)
        );
    }

    /// A chunk with no exact span is split all the same, and claims none.
    #[test]
    fn a_normalized_chunk_is_split_and_claims_no_span() {
        let content = "word ".repeat(100);
        let fitted = fit_embed_limit(vec![(content.clone(), None)], None, "", Some(64));
        assert!(fitted.len() > 1);
        assert!(fitted.iter().all(|(c, s)| c.len() <= 64 && s.is_none()));
    }

    /// Text with no whitespace and wide chars is cut at char boundaries.
    #[test]
    fn unbroken_text_is_cut_at_char_boundaries() {
        let text = "\u{00e9}".repeat(500);
        let fitted = fit_embed_limit(whole(&text, None), None, &text, Some(101));
        let joined: String = fitted.iter().map(|(c, _)| c.as_str()).collect();
        assert_eq!(joined, text);
        assert!(fitted.iter().all(|(c, _)| c.len() <= 101));
    }
}
