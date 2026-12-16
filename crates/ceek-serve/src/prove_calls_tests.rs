// SPDX-License-Identifier: AGPL-3.0-or-later
use super::*;

/// `tests/fixtures/prove/calls.*.jsonl`, written by zoracite's
/// `explorations/proof-distill/to_cec_calls.py`: distill.py's own
/// `propose`, `ask` and `second_reading` over scripted proposals and
/// replies, every request keyed as `backend.py` keys it. Each kind of
/// target and step is there, with a curly-quoted, dashed, wrapped source;
/// a step outside the closed set, one whose quote is not in the source, two
/// whose words are not in their quotes, one that is no object; forced
/// choices voted, voted for none (an empty letter) and not voted; a reader
/// whose answer follows prose with brackets, and one with no answer; an
/// unread second reading; an attested value its second reading confirms.
const EXPECTED: &str = include_str!("../tests/fixtures/prove/calls.expected.jsonl");

fn answers() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/prove/calls.answers.jsonl")
}

/// Failing input (c3-proof P2b): the instrument's calls ported by hand,
/// where one character of a prompt, a question or a field read otherwise
/// asks another question or makes another ledger. Every request here is
/// one distill.py sent (a replay that misses fails the case by name), and
/// every proposal, ledger and second reading is distill.py's.
#[tokio::test]
async fn the_calls_send_distill_pys_requests_and_read_its_ledgers() {
    let zai = Zai::replay(&answers()).unwrap();
    let mut lines = EXPECTED
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap());
    let source = lines.next().unwrap()["source"]
        .as_str()
        .unwrap()
        .to_string();
    let normed = Normed::of(&source);
    let mut cases = 0;
    for want in lines {
        let claim = want["claim"].as_str().unwrap();
        let parsed = propose(&zai, &source, claim)
            .await
            .unwrap_or_else(|e| panic!("{claim}: {e}"));
        let mut prop = parsed.clone().unwrap_or(Value::Null);
        assert_eq!(prop, want["parsed"], "{claim}: the proposal as parsed");
        let ledger = ask(&zai, &mut prop, claim, &normed)
            .await
            .unwrap_or_else(|e| panic!("{claim}: {e}"));
        assert_eq!(ledger, want["ledger"], "{claim}: the ledger");
        assert_eq!(prop, want["proposal"], "{claim}: the proposal's kept steps");
        if parsed.is_some() {
            let second = second_reading(&zai, &prop, &normed)
                .await
                .unwrap_or_else(|e| panic!("{claim}: {e}"));
            assert_eq!(second, want["second"], "{claim}: the second reading");
        }
        cases += 1;
    }
    assert_eq!(cases, 9);
    assert_eq!(
        zai.counts(),
        (0, 43),
        "distill.py's 43 calls (to_cec_calls.py printed it), each answered by the store"
    );
}

/// `str.format` fills each field once: a value holding a field's spelling
/// is left as written, and a brace that opens no field stays.
#[test]
fn a_template_is_filled_in_one_pass() {
    let got = fill(
        "{book} | {claim} | {\"none\": true} | {",
        &[("book", "says {claim}"), ("claim", "c")],
    );
    assert_eq!(got, "says {claim} | c | {\"none\": true} | {");
}

/// The prompts file is distill.py's: its reader, window and the four
/// templates' fields.
#[test]
fn the_prompts_are_distill_pys_templates() {
    assert_eq!(PROMPTS.reader, "You are a careful reader.");
    assert_eq!(PROMPTS.window, 700);
    assert!(PROMPTS
        .propose
        .starts_with("SOURCE:\n{book}\n\nA writer claims: \"{claim}\""));
    assert!(PROMPTS
        .verify
        .starts_with("PASSAGE:\n{window}\n\n{question}\n"));
    assert!(PROMPTS
        .second
        .starts_with("{view}:\n{passages}\n\nFrom this alone, {question}"));
    assert_eq!(PROMPTS.forms.len(), 6);
}

/// `text.norm` folds quote marks and dashes and collapses whitespace,
/// stripped at both ends; case is kept.
#[test]
fn norm_is_text_pys() {
    assert_eq!(
        norm("  \u{201c}A\u{201d}\u{2014}b\n\t c\u{a0} "),
        "\"A\"-b c"
    );
}
