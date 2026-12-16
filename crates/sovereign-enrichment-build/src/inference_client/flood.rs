// SPDX-License-Identifier: AGPL-3.0-or-later
//! A schema-shaped answer that has stopped writing JSON and writes only
//! whitespace: constrained decoding degenerated. JSON lets whitespace stand
//! between any two tokens, so a grammar never stops it, and the answer runs
//! on until its budget. Failing input, named: rung 8 attempt 5 (2026-12-01),
//! window sec_00167 asked twice under the verdict schema; each answer was `{`
//! and then 49,063 and 63,839 characters of spaces and `\r\n`. Earlier stores
//! hold the same flood after some JSON (`{"d1":[],"d1…` then 162,885
//! characters, rung8-mini data-S; 163,599, rung8-v4).
//!
//! The bound is from the stores under `E` (`evidence-studies`, 682 answer
//! stores, 2026-12-01): the longest whitespace run in any chat answer that
//! was not a flood is 64 characters (court floor-v3 reader-qwen); the
//! shortest flood is 42,994 (rung8-v5). 2,000 is 31 times the first and a
//! twenty-first of the second.

/// Whitespace outside a JSON string, in one run, past which an answer is a
/// flood.
pub(super) const FLOOD_CHARS: usize = 2_000;

/// Reads an answer as it arrives and says when it floods.
#[derive(Debug, Default)]
pub(super) struct Flood {
    in_string: bool,
    escaped: bool,
    run: usize,
}

impl Flood {
    /// Read `piece`, the next of the answer: whether whitespace outside a
    /// string has now run past [`FLOOD_CHARS`]. Whitespace inside a string
    /// is a document's words, never counted.
    pub(super) fn floods(&mut self, piece: &str) -> bool {
        for c in piece.chars() {
            if self.in_string {
                match (self.escaped, c) {
                    (true, _) => self.escaped = false,
                    (false, '\\') => self.escaped = true,
                    (false, '"') => self.in_string = false,
                    _ => {}
                }
                continue;
            }
            match c {
                ' ' | '\t' | '\n' | '\r' => {
                    self.run += 1;
                    if self.run > FLOOD_CHARS {
                        return true;
                    }
                }
                '"' => (self.in_string, self.run) = (true, 0),
                _ => self.run = 0,
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The recorded flood's opening, `{` then `\r\n ` repeated, floods once
    /// past the bound, however it is cut into pieces.
    #[test]
    fn a_whitespace_run_past_the_bound_floods() {
        let answer = format!("{{\n \n  {}", "\r\n ".repeat(1_000));
        for size in [1, 7, 4096] {
            let mut flood = Flood::default();
            let chars: Vec<char> = answer.chars().collect();
            let at = chars
                .chunks(size)
                .position(|c| flood.floods(&c.iter().collect::<String>()));
            assert!(at.is_some(), "piece size {size}");
        }
        let mut flood = Flood::default();
        assert!(!flood.floods(&format!("{{{}", " ".repeat(FLOOD_CHARS))));
        assert!(flood.floods(" "));
    }

    /// Whitespace inside a string is the document's, and an honest answer's
    /// indentation never comes near the bound.
    #[test]
    fn whitespace_in_a_string_or_between_tokens_does_not_flood() {
        let mut flood = Flood::default();
        let quoted = format!(r#"{{"d1": [{{"line": "a\"{}b"}}],"#, " ".repeat(10_000));
        assert!(!flood.floods(&quoted));
        let pretty = format!("\n{}\"d2\": []}}", " ".repeat(64)).repeat(100);
        assert!(!flood.floods(&pretty));
    }
}
