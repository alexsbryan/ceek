// SPDX-License-Identifier: AGPL-3.0-or-later
//! `content_tokens` and `token_labels` on the jsonl extractor (operator
//! Addition, 2026-11-07, third batch; docs/OPEN_LAYERS.md §10.1). FiNER-139
//! holds each sentence as a list of tokens with an IOB2 label on each. Joined
//! by one space the text read "Credco ’ s" and "$ 11 million", and nothing
//! read the labels. Here the tokens are joined by the rule below and each
//! labelled run becomes a span of the text with its label.
//!
//! The rule, token by token (a token is written with no space before it
//! when any of these holds, else with one space):
//!
//! - it closes: `,` `.` `;` `:` `!` `?` `%` `)` `]` `}` `”` `’` `'` `''`
//!   `...` `..` `…`;
//! - the token before it opens: `(` `[` `{` `$` `€` `£` `¥` `“` `‘` `` `` ``;
//! - the token before it is `’` or `'` and it is a contraction's end (`s`,
//!   `t`, `re`, `ve`, `ll`, `d`, `m`, any case): "Credco’s";
//! - it is `-` or `/` between two tokens that both end and start with a
//!   letter or digit, or the token before it is such a `-` or `/`:
//!   "long-term", "2016-13", "and/or";
//! - a straight `"` alternates within a sentence, opening then closing: an
//!   opening one takes no space after it, a closing one none before it.
//!
//! Anything else keeps its space, so "STATEMENTS - (" and "_ _" read as
//! written. The rule is a reading aid; the tokens stay the record's, and a
//! span's text is always the slice of the rendered text it names.

/// A labelled run of tokens, located in the rendered text in code points.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabelledSpan {
    /// The label with its IOB2 prefix removed (`DebtInstrumentFaceAmount`).
    pub label: String,
    /// The first code point of the span in the text.
    pub start: usize,
    /// One past its last code point.
    pub end: usize,
}

const CLOSES: &[&str] = &[
    ",", ".", ";", ":", "!", "?", "%", ")", "]", "}", "”", "’", "'", "''", "...", "..", "…",
];
const OPENS: &[&str] = &["(", "[", "{", "$", "€", "£", "¥", "“", "‘", "``"];
const CONTRACTION_ENDS: &[&str] = &["s", "t", "re", "ve", "ll", "d", "m"];

fn alnum_end(t: &str) -> bool {
    t.chars().last().is_some_and(char::is_alphanumeric)
}

fn alnum_start(t: &str) -> bool {
    t.chars().next().is_some_and(char::is_alphanumeric)
}

/// The tokens joined by the module's rule, and each token's code-point range
/// in the text.
pub fn detokenize(tokens: &[&str]) -> (String, Vec<(usize, usize)>) {
    let mut text = String::new();
    let mut chars = 0usize;
    let mut ranges = Vec::with_capacity(tokens.len());
    let mut quote_open = false;
    // Whether the token just written takes no space after it.
    let mut glue_next = true;
    for (i, tok) in tokens.iter().enumerate() {
        let prev = i.checked_sub(1).map(|p| tokens[p]);
        let next = tokens.get(i + 1).copied();
        let joiner = (*tok == "-" || *tok == "/")
            && prev.is_some_and(alnum_end)
            && next.is_some_and(alnum_start);
        let mut glue_after = false;
        let mut no_space = glue_next || CLOSES.contains(tok) || joiner;
        if *tok == "\"" {
            if quote_open {
                no_space = true;
            } else {
                glue_after = true;
            }
            quote_open = !quote_open;
        }
        if prev.is_some_and(|p| p == "’" || p == "'")
            && CONTRACTION_ENDS.contains(&tok.to_ascii_lowercase().as_str())
        {
            no_space = true;
        }
        if OPENS.contains(tok) || joiner {
            glue_after = true;
        }
        if !no_space {
            text.push(' ');
            chars += 1;
        }
        let start = chars;
        text.push_str(tok);
        chars += tok.chars().count();
        ranges.push((start, chars));
        glue_next = glue_after;
    }
    (text, ranges)
}

/// The IOB2 runs of `labels` over the tokens at `ranges`: a `B-X` opens a
/// span of label `X`, each following `I-X` extends it, and an `I-X` with no
/// open span of `X` opens one (counted by the caller as a stray). `O` and any
/// other label close the open span. `Err` names the first label that is
/// neither `O` nor `B-`/`I-` prefixed.
pub fn spans(
    ranges: &[(usize, usize)],
    labels: &[&str],
) -> std::result::Result<(Vec<LabelledSpan>, usize), String> {
    let mut out: Vec<LabelledSpan> = Vec::new();
    let mut open: Option<LabelledSpan> = None;
    let mut strays = 0usize;
    for (range, label) in ranges.iter().zip(labels) {
        let (inside, name) = match *label {
            "O" => {
                out.extend(open.take());
                continue;
            }
            l if l.starts_with("B-") => (false, &l[2..]),
            l if l.starts_with("I-") => (true, &l[2..]),
            other => {
                return Err(format!(
                    "token label `{other}` is not O, B-<label> or I-<label>"
                ))
            }
        };
        match open.as_mut() {
            Some(span) if inside && span.label == name => span.end = range.1,
            _ => {
                if inside {
                    strays += 1;
                }
                out.extend(open.take());
                open = Some(LabelledSpan {
                    label: name.to_string(),
                    start: range.0,
                    end: range.1,
                });
            }
        }
    }
    out.extend(open);
    Ok((out, strays))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn joined(tokens: &str) -> String {
        let toks: Vec<&str> = tokens.split(' ').collect();
        detokenize(&toks).0
    }

    #[test]
    fn the_rule_reads_finer_sentences_naturally() {
        assert_eq!(
            joined("net gains of $ 11 million and $ 23 million for the three months ended March 31 , 2020 ."),
            "net gains of $11 million and $23 million for the three months ended March 31, 2020."
        );
        assert_eq!(
            joined("summarizes Credco ’ s financial assets"),
            "summarizes Credco’s financial assets"
        );
        assert_eq!(
            joined("Stockholders ’ Equity ( Deficit )"),
            "Stockholders’ Equity (Deficit)"
        );
        assert_eq!(
            joined("long - term debt under ASU 2016 - 13"),
            "long-term debt under ASU 2016-13"
        );
        assert_eq!(
            joined("represented 13 % of assets"),
            "represented 13% of assets"
        );
        assert_eq!(
            joined("or \" Structured Business , \" and"),
            "or \"Structured Business,\" and"
        );
        assert_eq!(
            joined("STATEMENTS - ( continued )"),
            "STATEMENTS - (continued)"
        );
        assert_eq!(joined("a “ quoted ” word"), "a “quoted” word");
    }

    #[test]
    fn ranges_name_each_token_in_the_text() {
        let toks = ["$", "11", "million", "."];
        let (text, ranges) = detokenize(&toks);
        let chars: Vec<char> = text.chars().collect();
        for (tok, (s, e)) in toks.iter().zip(&ranges) {
            assert_eq!(chars[*s..*e].iter().collect::<String>(), *tok);
        }
    }

    #[test]
    fn iob2_runs_become_spans_and_a_stray_inside_is_counted() {
        let toks = ["rate", "of", "47.6", "percent", "and", "two", "segments"];
        let (_, ranges) = detokenize(&toks);
        let labels = ["O", "O", "B-Rate", "I-Rate", "O", "I-Count", "O"];
        let (found, strays) = spans(&ranges, &labels).unwrap();
        assert_eq!(strays, 1);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].label, "Rate");
        assert_eq!((found[0].start, found[0].end), (8, 20));
        assert!(spans(&ranges[..1], &["X-Bad"]).is_err());
    }
}
