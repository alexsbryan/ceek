// SPDX-License-Identifier: AGPL-3.0-or-later
//! Each expected value is what zoracite's Python answered for the same
//! input (`splitter.py`, `j5.py`), run when these were written.

use serde_json::json;

use super::*;

const TEXT: &str = "Mr. Hume wrote the History. He died in 1776.\n\n\
    The 25th of Edward III. was a year. See No. 5 and Sect. 1. Then 30s. 6d. The end";

#[test]
fn the_v3_walk_keeps_titles_regnal_years_locators_and_old_money_whole() {
    let chars: Vec<char> = TEXT.chars().collect();
    assert_eq!(
        split::indexed(&chars),
        [
            (0, 27),
            (28, 44),
            (46, 81),
            (82, 104),
            (105, 118),
            (119, 126)
        ]
    );
}

#[test]
fn a_hit_is_re_cut_and_widened_to_its_paragraph_or_its_cap() {
    let t = Text::new(TEXT);
    assert_eq!(split::resegment(&t.chars, &t.sentences, 0, 10), (0, 27));
    assert_eq!(
        split::paragraph(&t.chars, &t.sentences, 0, 10, 1200),
        (0, 44)
    );
    assert_eq!(
        split::paragraph(&t.chars, &t.sentences, 50, 60, 40),
        (46, 81)
    );
}

#[test]
fn a_gutenberg_wrapper_yields_no_sentence() {
    let wrapped = "Title: X\n*** START OF THE PROJECT GUTENBERG EBOOK X ***\nIt is. So.\n\
        *** END OF THE PROJECT GUTENBERG EBOOK X ***\nLicence.";
    let chars: Vec<char> = wrapped.chars().collect();
    let cut: Vec<String> = split::indexed(&chars)
        .into_iter()
        .map(|(a, b)| chars[a..b].iter().collect())
        .collect();
    assert_eq!(cut, ["It is.", "So."]);
}

#[test]
fn a_quote_is_the_passage_s_words_typography_aside_and_its_ellipsis_in_order() {
    let q = |v: Value, t: &str| verbatim(Some(&v), t);
    assert!(!q(
        json!("“the mad sea” — parts"),
        "the mad sea - parts the log-line"
    ));
    assert!(q(
        json!("the mad ... log-line"),
        "the mad sea parts the log-line"
    ));
    assert!(!q(
        json!("log-line ... the mad"),
        "the mad sea parts the log-line"
    ));
    assert!(q(json!("the _mad_ sea"), "THE MAD SEA"));
    assert!(!verbatim(None, "x"));
    assert!(!q(Value::Null, "x"));
    assert!(q(json!(1776), "in 1776 he"));
    assert!(q(json!("1820–1830"), "from 1820-1830 the"));
    assert!(q(json!("said ‘ark’ then"), "he said 'ark' then"));
    assert!(q(json!("ﬁne"), "a fine day"));
}

#[test]
fn the_judge_s_answer_is_its_last_flat_brace_group_naming_verdict() {
    let a = parse(
        r#"think {"verdict": "backs"} then {"a": {"verdict": "x"}} and {"verdict": "contradicts", "passage": 2}"#,
    );
    assert_eq!(
        a,
        json!({"verdict": "contradicts", "passage": 2})
            .as_object()
            .cloned()
    );
    assert_eq!(parse("no json"), None);
    assert_eq!(parse(r#"{"verdict": bad}"#), None);
}

#[test]
fn a_generated_reply_is_read_through_its_fence_or_its_widest_braces() {
    assert_eq!(
        generated("```json\n{\"queries\": [\"a\"]}\n```"),
        Some(json!({"queries": ["a"]}))
    );
    assert_eq!(
        generated("Sure: {\"quote\": \"x\"} done"),
        Some(json!({"quote": "x"}))
    );
    assert_eq!(generated("nothing"), None);
}

#[test]
fn a_placeholder_is_filled_once_never_from_a_filled_value() {
    assert_eq!(
        fill("<<claim>> and <<n>>", &[("claim", "<<n>>"), ("n", "2")]),
        "<<n>> and 2"
    );
}

#[test]
fn a_hit_of_fewer_than_three_words_is_never_shown() {
    assert_eq!(words("I. 2 ab"), 1);
    assert_eq!(words("Of the Idea of God."), 5);
}
