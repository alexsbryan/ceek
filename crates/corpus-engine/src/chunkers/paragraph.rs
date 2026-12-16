// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/corpus-engine/src/chunkers/paragraph.rs@4b029d3d0
use super::{floor_char_boundary, ChunkSpan, Chunker, TextChunk};

/// Paragraph-boundary chunker.
///
/// - Max chunk size: configurable (default 2048 chars, ~512 tokens)
/// - Overlap: configurable (default 256 chars, ~64 tokens)
/// - Splits on double-newlines first, then single newlines, then sentence
///   boundaries, then word boundaries.
/// - Handles documents of any size.
pub struct ParagraphChunker {
    pub max_chars: usize,
    pub overlap_chars: usize,
}

impl Default for ParagraphChunker {
    fn default() -> Self {
        Self {
            max_chars: 2048,
            overlap_chars: 256,
        }
    }
}

impl ParagraphChunker {
    pub fn new(max_chars: usize, overlap_chars: usize) -> Self {
        Self {
            max_chars,
            overlap_chars,
        }
    }
}

impl Chunker for ParagraphChunker {
    fn chunk(&self, text: &str) -> Vec<TextChunk> {
        chunk_text(text, self.max_chars, self.overlap_chars)
    }
}

/// Split text into semantic chunks on paragraph boundaries.
/// Handles documents of any size -- from a sentence to a full book.
fn chunk_text(text: &str, max_chars: usize, overlap_chars: usize) -> Vec<TextChunk> {
    let original = text;
    let text = text.trim();
    if text.is_empty() {
        return Vec::new();
    }
    // The chunkers work on the trimmed text; the span is reported in the
    // string they were handed, so the trim's prefix is added back.
    let base = original.len() - original.trim_start().len();

    if text.len() <= max_chars {
        return vec![TextChunk {
            content: text.to_string(),
            index: 0,
            span: Some(ChunkSpan {
                start: base,
                end: base + text.len(),
            }),
        }];
    }

    let segments = split_into_segments(text);

    let mut chunks = Vec::new();
    let mut current = String::new();
    let mut chunk_index = 0;
    let mut current_start: Option<usize> = None;
    let mut current_end = 0usize;

    for (seg_start, seg_end) in &segments {
        let segment = &text[*seg_start..*seg_end];
        let trimmed = segment.trim();
        if trimmed.is_empty() {
            continue;
        }
        let lead = segment.len() - segment.trim_start().len();
        let trimmed_start = *seg_start + lead;
        let trimmed_end = trimmed_start + trimmed.len();

        // If this single segment exceeds max, break it down further.
        if trimmed.len() > max_chars {
            if !current.is_empty() {
                finalize_chunk(
                    &mut chunks,
                    &mut current,
                    &mut chunk_index,
                    overlap_chars,
                    &mut current_start,
                    &mut current_end,
                    text,
                    base,
                );
            }
            split_oversized_segment(
                trimmed,
                trimmed_start,
                &mut chunks,
                &mut chunk_index,
                max_chars,
                overlap_chars,
                base,
            );
            // The buffer restarts after the segment. It held the overlap of
            // the chunk before it, and a chunk's content is the text's slice
            // from the buffer's first segment to its last: carried on, the
            // next chunk's slice would have reached back across the whole
            // segment just split, which carried its own overlap. Found twice
            // (fourth batch 2026-11-07, FinanceBench chunks of 79,841 bytes at
            // 4,096; cec-rc1-reach, milton1667's 51,248 bytes at 2,048).
            current.clear();
            current_start = None;
            continue;
        }

        // If adding this segment exceeds the limit, finalize current chunk.
        // The chunk is the document's slice from its start to this segment's
        // end, blank lines between included, so that is what the limit holds
        // (fourth batch, 2026-11-07); a buffer with no start is its join.
        let would_be = |current: &str, current_start: Option<usize>| match current_start {
            Some(start) if !current.is_empty() => trimmed_end.saturating_sub(start),
            _ => current.len() + trimmed.len() + 2,
        };
        if !current.is_empty() && would_be(&current, current_start) > max_chars {
            finalize_chunk(
                &mut chunks,
                &mut current,
                &mut chunk_index,
                overlap_chars,
                &mut current_start,
                &mut current_end,
                text,
                base,
            );
            // The overlap it left, with the gap, may leave no room for this
            // segment: then the next chunk starts at the segment.
            if !current.is_empty() && would_be(&current, current_start) > max_chars {
                current.clear();
                current_start = None;
            }
        }

        if current.is_empty() {
            current_start = Some(trimmed_start);
        }
        if !current.is_empty() {
            current.push_str("\n\n");
        }
        current.push_str(trimmed);
        current_end = trimmed_end;
    }

    if !current.is_empty() {
        finalize_chunk(
            &mut chunks,
            &mut current,
            &mut chunk_index,
            overlap_chars,
            &mut current_start,
            &mut current_end,
            text,
            base,
        );
    }

    chunks
}

/// Split text into byte ranges, preferring double-newlines, falling back to
/// single. The ranges index the trimmed text, so a chunk's span can be
/// mapped back to the caller's string.
fn split_into_segments(text: &str) -> Vec<(usize, usize)> {
    let separator = if text.contains("\n\n") {
        "\n\n"
    } else if text.contains('\n') {
        "\n"
    } else {
        return vec![(0, text.len())];
    };
    let mut out = Vec::new();
    let mut start = 0;
    for (at, _) in text.match_indices(separator) {
        out.push((start, at));
        start = at + separator.len();
    }
    out.push((start, text.len()));
    out
}

/// Break an oversized segment into chunks at sentence or word boundaries.
/// `segment_base` is the segment's offset in the trimmed text; `doc_base`
/// is the trim's offset in the caller's string.
fn split_oversized_segment(
    text: &str,
    segment_base: usize,
    chunks: &mut Vec<TextChunk>,
    chunk_index: &mut usize,
    max_chars: usize,
    overlap_chars: usize,
    doc_base: usize,
) {
    let mut remaining = text;
    let mut remaining_base = segment_base;

    while !remaining.is_empty() {
        if remaining.len() <= max_chars {
            let trimmed = remaining.trim();
            if !trimmed.is_empty() {
                let lead = remaining.len() - remaining.trim_start().len();
                let start = remaining_base + lead;
                let end = start + trimmed.len();
                chunks.push(TextChunk {
                    content: trimmed.to_string(),
                    index: *chunk_index,
                    span: Some(ChunkSpan {
                        start: doc_base + start,
                        end: doc_base + end,
                    }),
                });
                *chunk_index += 1;
            }
            break;
        }

        // Find the best split point within max_chars.
        let split_at = find_split_point(remaining, max_chars);
        let (chunk_text, _) = remaining.split_at(split_at);
        let trimmed = chunk_text.trim();
        if !trimmed.is_empty() {
            let lead = chunk_text.len() - chunk_text.trim_start().len();
            let start = remaining_base + lead;
            let end = start + trimmed.len();
            chunks.push(TextChunk {
                content: trimmed.to_string(),
                index: *chunk_index,
                span: Some(ChunkSpan {
                    start: doc_base + start,
                    end: doc_base + end,
                }),
            });
            *chunk_index += 1;
        }

        // Apply overlap: start the next chunk a bit before where we cut.
        let overlap_start = floor_char_boundary(remaining, split_at.saturating_sub(overlap_chars));
        let overlap_start = remaining[overlap_start..split_at]
            .rfind(' ')
            .map(|i| overlap_start + i + 1)
            .unwrap_or(overlap_start);

        let rest = &remaining[overlap_start..];
        let trimmed_start = rest.len() - rest.trim_start().len();
        remaining_base += overlap_start + trimmed_start;
        remaining = rest.trim_start();
    }
}

/// Find the best character position to split at, up to max_len.
/// Prefers: sentence end (. ! ?) > comma/semicolon > word boundary.
fn find_split_point(text: &str, max_len: usize) -> usize {
    // Clamp to a valid UTF-8 char boundary — byte index max_len may land
    // inside a multi-byte character (e.g. curly quotes, em-dashes).
    let max_len = floor_char_boundary(text, max_len);
    let search_region = &text[..max_len];

    // Try sentence boundary (last '. ' or '! ' or '? ' in the region).
    if let Some(pos) = search_region.rfind(". ") {
        if pos > max_len / 2 {
            return pos + 2;
        }
    }
    if let Some(pos) = search_region.rfind("? ") {
        if pos > max_len / 2 {
            return pos + 2;
        }
    }
    if let Some(pos) = search_region.rfind("! ") {
        if pos > max_len / 2 {
            return pos + 2;
        }
    }

    // Try clause boundary (last ', ' or '; ').
    if let Some(pos) = search_region.rfind(", ") {
        if pos > max_len / 2 {
            return pos + 2;
        }
    }

    // Fall back to word boundary.
    if let Some(pos) = search_region.rfind(' ') {
        return pos + 1;
    }

    // Absolute last resort: hard cut.
    max_len
}

/// Finalize the current buffer into a chunk, applying overlap to start the
/// next buffer. The span is exact only when the rejoined content is one
/// contiguous slice of the text; the paragraph chunker rejoins with `\n\n`,
/// so a document with single newlines or extra whitespace yields `None`.
#[allow(clippy::too_many_arguments)]
fn finalize_chunk(
    chunks: &mut Vec<TextChunk>,
    current: &mut String,
    chunk_index: &mut usize,
    overlap_chars: usize,
    current_start: &mut Option<usize>,
    current_end: &mut usize,
    text: &str,
    base: usize,
) {
    // The published chunk is the document's own slice, not the buffer's
    // normalized join: `content` is the exact text from the first segment's
    // first non-space to the last's last, so `title_headed` of the slice is
    // the chunk a reader rebuilds.
    let start = current_start.unwrap_or(0);
    let exact = start <= *current_end && start <= text.len();
    let content = if exact {
        text[start..*current_end].to_string()
    } else {
        current.trim().to_string()
    };
    if content.is_empty() {
        *current_start = None;
        return;
    }
    let span = exact.then_some(ChunkSpan {
        start: base + start,
        end: base + *current_end,
    });
    chunks.push(TextChunk {
        content: content.clone(),
        index: *chunk_index,
        span,
    });
    *chunk_index += 1;

    // Start next chunk with overlap from the end of this one.
    let overlap_start = floor_char_boundary(&content, content.len().saturating_sub(overlap_chars));
    let overlap_start = content[overlap_start..]
        .find(' ')
        .map(|i| overlap_start + i + 1)
        .unwrap_or(overlap_start);
    *current = content[overlap_start..].to_string();
    if current.is_empty() {
        *current_start = None;
    } else if span.is_some() {
        *current_start = Some(*current_end - (content.len() - overlap_start));
    } else {
        // The overlap came from a normalized chunk; its place in the text is
        // not known, so the next chunk's span is not claimed either.
        *current_start = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default_chunk(text: &str) -> Vec<TextChunk> {
        chunk_text(text, 2048, 256)
    }

    #[test]
    fn chunk_empty() {
        assert!(default_chunk("").is_empty());
        assert!(default_chunk("   ").is_empty());
    }

    #[test]
    fn chunk_small_text() {
        let chunks = default_chunk("Hello world.");
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].content, "Hello world.");
        assert_eq!(chunks[0].index, 0);
    }

    #[test]
    fn chunk_preserves_paragraphs() {
        let text = "First paragraph.\n\nSecond paragraph.\n\nThird paragraph.";
        let chunks = default_chunk(text);
        assert_eq!(chunks.len(), 1);
        assert!(chunks[0].content.contains("First paragraph."));
        assert!(chunks[0].content.contains("Third paragraph."));
    }

    #[test]
    fn chunk_splits_large_text() {
        let paragraph =
            "This is a test paragraph with enough words to take up some space. ".repeat(10);
        let text = (0..20)
            .map(|i| format!("Section {i}. {paragraph}"))
            .collect::<Vec<_>>()
            .join("\n\n");

        let chunks = default_chunk(&text);
        assert!(
            chunks.len() > 1,
            "Expected multiple chunks, got {}",
            chunks.len()
        );

        for (i, chunk) in chunks.iter().enumerate() {
            assert_eq!(chunk.index, i);
        }

        // No chunk should vastly exceed the max (some slack for overlap).
        for chunk in &chunks {
            assert!(
                chunk.content.len() <= 2048 + 256 + 200,
                "Chunk {} too large: {} chars",
                chunk.index,
                chunk.content.len()
            );
        }
    }

    /// A paragraph after one longer than `max_chars` is not chunked with it
    /// (fourth batch, 2026-11-07): the overlap kept from before the long one
    /// still named its start, so the next chunk's exact slice ran across the
    /// long paragraph, already split, to the end of the next. FinanceBench's
    /// filings held 5,215 chunks over their 4,096, the longest 79,841 bytes,
    /// which the embedder refused (10,534 tokens).
    #[test]
    fn a_paragraph_after_an_oversized_one_is_its_own_chunk() {
        let long = "A sentence of the long paragraph runs on. ".repeat(150); // ~6,300 bytes
        let text = format!(
            "Intro paragraph that sets the scene.\n\n{long}\n\nClosing paragraph after it."
        );
        let chunks = chunk_text(&text, 2048, 256);
        for c in &chunks {
            assert!(
                c.content.len() <= 2048,
                "chunk {} is {} bytes: {:?}...",
                c.index,
                c.content.len(),
                &c.content[..80]
            );
        }
        let last = chunks.last().unwrap();
        assert!(last.content.ends_with("Closing paragraph after it."));
        assert!(
            !last.content.contains("Intro paragraph"),
            "{:?}",
            &last.content[..80]
        );
    }

    /// A chunk is the document's own slice, so the blank lines between its
    /// paragraphs count toward `max_chars` (fourth batch, 2026-11-07): the
    /// limit was held on the paragraphs joined by one blank line, and a PDF
    /// page's runs of empty lines made FinanceBench chunks of up to 6,258
    /// bytes against their 4,096.
    #[test]
    fn the_blank_lines_between_paragraphs_count_toward_the_limit() {
        let para = "A paragraph of a filing, one line long. ".repeat(10); // ~400 bytes
        let gap = "\n\n".repeat(200); // 400 bytes of empty paragraphs
        let text = (0..8).map(|_| para.clone()).collect::<Vec<_>>().join(&gap);
        let chunks = chunk_text(&text, 2048, 256);
        for c in &chunks {
            assert!(
                c.content.len() <= 2048,
                "chunk {} is {} bytes",
                c.index,
                c.content.len()
            );
        }
        // Each paragraph is in some chunk.
        let joined: String = chunks.iter().map(|c| c.content.as_str()).collect();
        assert!(joined.matches("one line long.").count() >= 80);
    }

    #[test]
    fn chunk_overlap_exists() {
        let paragraph = "Word ".repeat(200); // ~1000 chars
        let text = format!("{paragraph}\n\n{paragraph}\n\n{paragraph}\n\n{paragraph}");

        let chunks = default_chunk(&text);
        if chunks.len() >= 2 {
            let end_of_first = &chunks[0].content[chunks[0].content.len().saturating_sub(50)..];
            assert!(
                chunks[1].content.contains(end_of_first.trim()),
                "Expected overlap between chunks"
            );
        }
    }

    #[test]
    fn chunk_handles_single_newlines() {
        let lines: Vec<String> = (0..100)
            .map(|i| format!("Line {i} with some content that makes it a reasonable length."))
            .collect();
        let text = lines.join("\n");

        let chunks = default_chunk(&text);
        assert!(chunks.len() > 1, "Should split single-newline text");
        for chunk in &chunks {
            assert!(!chunk.content.is_empty());
        }
    }

    #[test]
    fn chunk_handles_no_newlines() {
        let text = "This is a sentence. ".repeat(500);

        let chunks = default_chunk(&text);
        assert!(
            chunks.len() > 1,
            "Should split text without newlines, got {} chunks",
            chunks.len()
        );

        for chunk in &chunks {
            assert!(
                chunk.content.len() <= 2048 + 256 + 200,
                "Chunk {} too large: {} chars",
                chunk.index,
                chunk.content.len()
            );
        }
    }

    #[test]
    fn chunk_handles_book_sized_document() {
        let sentence = "The quick brown fox jumps over the lazy dog. ";
        let paragraph = sentence.repeat(50);
        let text = (0..250)
            .map(|_| paragraph.as_str())
            .collect::<Vec<_>>()
            .join("\n\n");

        assert!(text.len() > 500_000, "Test text should be >500k chars");

        let chunks = default_chunk(&text);
        assert!(
            chunks.len() > 100,
            "100k-word doc should produce many chunks, got {}",
            chunks.len()
        );

        for chunk in &chunks {
            assert!(
                chunk.content.len() <= 2048 + 256 + 200,
                "Chunk {} too large: {} chars",
                chunk.index,
                chunk.content.len()
            );
            assert!(!chunk.content.is_empty());
        }

        for (i, chunk) in chunks.iter().enumerate() {
            assert_eq!(chunk.index, i);
        }
    }

    #[test]
    fn chunk_oversized_single_paragraph() {
        let text = "word ".repeat(2000);

        let chunks = default_chunk(&text);
        assert!(
            chunks.len() > 1,
            "Should split oversized paragraph, got {} chunks",
            chunks.len()
        );
    }

    #[test]
    fn custom_sizes() {
        let chunker = ParagraphChunker::new(100, 20);
        let text = "Short sentence. ".repeat(50);
        let chunks = chunker.chunk(&text);
        assert!(chunks.len() > 1);
        for chunk in &chunks {
            // Allow some slack for overlap
            assert!(chunk.content.len() <= 100 + 20 + 50);
        }
    }

    /// cec-rc1-reach: the shape of milton1667 and nietzsche1886, whose installs
    /// failed in zoracite's m1 bank (an embedding of 8,197 and of 8,722 tokens
    /// over the model's 8,192): a short paragraph, then paragraphs longer
    /// than the limit, then short ones again. Before the fix the chunk after
    /// the long paragraphs was the slice from the short paragraph's overlap
    /// to the next short one, the long paragraphs included (the books gave
    /// chunks of 51,248 and 40,340 bytes at a 2,048 limit). Every chunk is
    /// still its text's own slice.
    #[test]
    fn no_chunk_reaches_back_across_a_paragraph_split_for_its_length() {
        let short = "A short paragraph of verse, under the limit. ".repeat(6);
        let long = "The long paragraph runs on, line after line, unbroken. ".repeat(120);
        let text = [
            short.as_str(),
            long.as_str(),
            long.as_str(),
            short.as_str(),
            short.as_str(),
        ]
        .join("\n\n");
        assert!(
            long.len() > 2 * 2048,
            "the fixture's long paragraph is over the limit"
        );

        let chunks = default_chunk(&text);
        let longest = chunks.iter().map(|c| c.content.len()).max().unwrap();
        println!(
            "chunks = {}, longest = {longest} bytes (limit 2048 + overlap 256)",
            chunks.len()
        );
        for chunk in &chunks {
            assert!(
                chunk.content.len() <= 2048 + 256,
                "chunk {} is {} bytes, over the limit and its overlap",
                chunk.index,
                chunk.content.len()
            );
            let span = chunk.span.expect("every chunk of this text is one slice");
            assert_eq!(
                &text[span.start..span.end],
                chunk.content,
                "chunk {}",
                chunk.index
            );
        }
    }

    #[test]
    fn chunker_trait_impl() {
        let chunker = ParagraphChunker::default();
        let chunks = chunker.chunk("Hello world.");
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].content, "Hello world.");
    }
}
