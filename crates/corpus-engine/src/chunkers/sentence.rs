// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/corpus-engine/src/chunkers/sentence.rs@4b029d3d0
use super::{ChunkSpan, Chunker, TextChunk};

/// Sentence-boundary chunker.
///
/// Splits text on sentence boundaries (". ", "? ", "! ") and accumulates
/// sentences until the max character limit is reached.
pub struct SentenceChunker {
    pub max_chars: usize,
}

impl Default for SentenceChunker {
    fn default() -> Self {
        Self { max_chars: 2048 }
    }
}

impl SentenceChunker {
    pub fn new(max_chars: usize) -> Self {
        Self { max_chars }
    }
}

impl Chunker for SentenceChunker {
    fn chunk(&self, text: &str) -> Vec<TextChunk> {
        let original = text;
        let text = text.trim();
        if text.is_empty() {
            return Vec::new();
        }
        let base = original.len() - original.trim_start().len();

        if text.len() <= self.max_chars {
            return vec![TextChunk {
                content: text.to_string(),
                index: 0,
                span: Some(ChunkSpan {
                    start: base,
                    end: base + text.len(),
                }),
            }];
        }

        let sentences = split_sentences(text);
        let mut chunks = Vec::new();
        let mut current = String::new();
        let mut chunk_index = 0;
        let mut current_start: Option<usize> = None;
        let mut current_end = 0usize;

        for (start, end) in sentences {
            let sentence = &text[start..end];
            let trimmed = sentence.trim();
            if trimmed.is_empty() {
                continue;
            }
            let lead = sentence.len() - sentence.trim_start().len();
            let trimmed_start = start + lead;
            let trimmed_end = trimmed_start + trimmed.len();

            // If adding this sentence would exceed the limit, finalize.
            if !current.is_empty() && current.len() + trimmed.len() + 1 > self.max_chars {
                push_chunk(
                    &mut chunks,
                    &mut current,
                    &mut chunk_index,
                    &mut current_start,
                    &mut current_end,
                    text,
                    base,
                );
            }

            if current.is_empty() {
                current_start = Some(trimmed_start);
            } else {
                current.push(' ');
            }
            current.push_str(trimmed);
            current_end = trimmed_end;
        }

        if !current.is_empty() {
            push_chunk(
                &mut chunks,
                &mut current,
                &mut chunk_index,
                &mut current_start,
                &mut current_end,
                text,
                base,
            );
        }
        chunks
    }
}

/// Push the buffered sentences; the span is exact only when the single-space
/// join is the text's own separator (a newline or extra whitespace makes the
/// content a normalized join, not a slice).
fn push_chunk(
    chunks: &mut Vec<TextChunk>,
    current: &mut String,
    chunk_index: &mut usize,
    current_start: &mut Option<usize>,
    current_end: &mut usize,
    text: &str,
    base: usize,
) {
    let content = current.trim().to_string();
    if content.is_empty() {
        *current_start = None;
        return;
    }
    let span = current_start.and_then(|start| {
        (start <= *current_end && &text[start..*current_end] == content).then_some(ChunkSpan {
            start: base + start,
            end: base + *current_end,
        })
    });
    chunks.push(TextChunk {
        content,
        index: *chunk_index,
        span,
    });
    *chunk_index += 1;
    current.clear();
    *current_start = None;
}

/// Split text into sentences at ". ", "? ", "! " boundaries.
/// Each returned segment includes its trailing punctuation.
fn split_sentences(text: &str) -> Vec<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut sentences = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if matches!(b, b'.' | b'?' | b'!') && i + 1 < bytes.len() && bytes[i + 1] == b' ' {
            sentences.push((start, i + 2)); // the punctuation and its space
            start = i + 2;
            i += 2;
            continue;
        }
        i += 1;
    }
    if start < text.len() {
        sentences.push((start, text.len()));
    }
    sentences
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_empty() {
        let chunker = SentenceChunker::new(100);
        assert!(chunker.chunk("").is_empty());
        assert!(chunker.chunk("   ").is_empty());
    }

    #[test]
    fn chunk_small_text() {
        let chunker = SentenceChunker::new(100);
        let chunks = chunker.chunk("Hello world.");
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].content, "Hello world.");
    }

    #[test]
    fn chunk_splits_at_sentences() {
        let chunker = SentenceChunker::new(50);
        let text = "First sentence. Second sentence. Third sentence. Fourth sentence.";
        let chunks = chunker.chunk(text);
        assert!(
            chunks.len() > 1,
            "Expected multiple chunks, got {}",
            chunks.len()
        );
        for (i, chunk) in chunks.iter().enumerate() {
            assert_eq!(chunk.index, i);
            assert!(!chunk.content.is_empty());
        }
    }

    #[test]
    fn chunk_accumulates_short_sentences() {
        let chunker = SentenceChunker::new(200);
        let text = "A. B. C. D. E.";
        let chunks = chunker.chunk(text);
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].content, text);
    }

    #[test]
    fn chunk_handles_question_and_exclamation() {
        let chunker = SentenceChunker::new(50);
        let text = "What is this? It is great! Another sentence. And more.";
        let chunks = chunker.chunk(text);
        assert!(!chunks.is_empty());
        let all: String = chunks
            .iter()
            .map(|c| c.content.clone())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(all.contains("What is this?"));
        assert!(all.contains("It is great!"));
    }

    #[test]
    fn chunk_indices_sequential() {
        let chunker = SentenceChunker::new(30);
        let text = "One sentence. Two sentence. Three sentence. Four sentence.";
        let chunks = chunker.chunk(text);
        for (i, chunk) in chunks.iter().enumerate() {
            assert_eq!(chunk.index, i);
        }
    }
}
