// SPDX-License-Identifier: AGPL-3.0-or-later
//! The pair reader over a bug tracker: each comment of an issue's thread may
//! name changes; whether it says a change fixes the issue is one question per
//! (issue, change) pair, answered here by a scripted reader.

use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use super::*;
use crate::enrichment::pipeline::document_read::CLAIM_FIELDS_ATTRIBUTE;
use crate::index::EnrichmentChunkRow;
use crate::recipe_ontology::OntologyBlock;

const DECLARATION: &str = r#"
[[types]]
name = "issue"
kind = "entity"
attributes = [{ name = "number", type = "text" }]
identity = ["number"]
source = { metadata = ["issue"], attributes = { number = "value" } }

[[types]]
name = "change"
kind = "entity"
attributes = [{ name = "handle", type = "text" }, { name = "name", type = "text" }]
identity = ["handle"]
source = { metadata = ["changes"], attributes = { handle = "address", name = "display_name" } }

[[types]]
name = "fix"
kind = "claim"
force = "assertive"
subject = "issue"
description = "A comment saying a change fixes the issue."
documents = { kind = ["comment"] }
attributes = [
  { name = "change", type = "ref", of = "change" },
  { name = "certainty", type = "text", values = ["asserted", "proposed"], description = "asserted when stated; proposed when hedged." },
]
pairs = { other = "change", answer = "certainty" }
"#;

fn policies(declaration: &str) -> Result<OntologyPolicies, String> {
    OntologyBlock {
        version: 1,
        body: toml::from_str(declaration).map_err(|e| e.to_string())?,
    }
    .policies()
    .map_err(|e| e.to_string())
}

fn comment(i: u64, kind: &str, changes: &str, text: &str) -> EnrichmentChunkRow {
    EnrichmentChunkRow {
        id: i,
        content: text.into(),
        title: None,
        url: None,
        metadata_raw: Some(json!({ "issue": "7", "kind": kind, "changes": changes }).to_string()),
        source_doc_id: Some(format!("c{i}")),
    }
}

/// A reader answering each question by the first rule whose words its prompt
/// holds, recording every prompt it was asked.
fn scripted(
    answers: Vec<(&'static str, &'static str)>,
) -> (InferenceFn, Arc<Mutex<Vec<ChatPrompt>>>) {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&asked);
    let infer: InferenceFn = Arc::new(move |p: &ChatPrompt, _| {
        log.lock().unwrap().push(p.clone());
        let a = answers
            .iter()
            .find(|(when, _)| p.user.contains(when))
            .map(|(_, a)| a.to_string());
        Box::pin(async move {
            a.ok_or_else(|| crate::error::Error::Extraction("transport: refused".into()))
        })
    });
    (infer, asked)
}

fn read(
    p: &OntologyPolicies,
    rows: &[EnrichmentChunkRow],
    infer: &InferenceFn,
) -> Result<(BTreeMap<String, Vec<ClaimSketch>>, PairsReport), String> {
    let ids: Vec<u64> = rows.iter().map(|r| r.id).collect();
    let docs = SectionDocuments::from_chunk_rows([("s1", &ids[..])], rows);
    let projection = crate::enrichment::atlas::project_source_atoms(&docs, p, "c").unwrap();
    let reader = |key: &str, _: &str| Some(format!("model-of-{}", &key[..8]));
    futures::executor::block_on(pair_sketches(
        p,
        Some(&docs),
        &projection.participants,
        &projection.atoms,
        infer,
        &reader,
    ))
}

fn field(s: &ClaimSketch, name: &str) -> Value {
    s.attributes[CLAIM_FIELDS_ATTRIBUTE][name]["value"].clone()
}

/// One question per document of each pair the fields name; the numbered
/// sentences are that document's naming the other record, with context; an
/// answer with a value is a claim quoting the sentence it numbers, about the
/// document's subject, its fields citing the pair reader and the reader named;
/// none is no claim.
#[test]
fn a_pair_answered_with_a_value_is_a_claim_quoting_the_sentence_it_numbers() {
    let p = policies(DECLARATION).unwrap();
    let (infer, asked) = scripted(vec![
        (
            "\"13\"",
            r#"{"reason": "a cause", "answer": "none", "sentence": "none"}"#,
        ),
        (
            "I tried #12.",
            r#"{"reason": "a try", "answer": "none", "sentence": "none"}"#,
        ),
        (
            "\"12\"",
            r#"{"reason": "states it", "answer": "asserted", "sentence": "s1"}"#,
        ),
    ]);
    let (by_section, report) = read(
        &p,
        &[
            comment(
                1,
                "comment",
                "12 <12@c.invalid>",
                "I tried #12. It still crashes.",
            ),
            comment(
                2,
                "comment",
                "12 <12@c.invalid>, 13 <13@c.invalid>",
                "Thanks for the report. This was fixed by #12 yesterday. It broke in #13.",
            ),
            comment(3, "note", "12 <12@c.invalid>", "Fixed by #12."),
        ],
        &infer,
    )
    .unwrap();
    let asked = asked.lock().unwrap();
    assert_eq!(
        asked.len(),
        3,
        "one question per document of a pair; the note is not admitted"
    );
    let tried = asked
        .iter()
        .find(|q| q.user.contains("I tried #12."))
        .unwrap();
    assert!(tried.user.contains("[s1] I tried #12."));
    assert!(
        !tried.user.contains("This was fixed"),
        "another document is another question"
    );
    let q12 = asked
        .iter()
        .find(|q| q.user.contains("[s1] This was fixed by #12 yesterday."))
        .unwrap();
    assert!(
        q12.user.contains("      Thanks for the report."),
        "a neighbour is context, not numbered"
    );
    assert!(!q12.user.contains("Fixed by #12."), "the note is not read");
    assert_eq!(q12.phase_id.as_deref(), Some(PAIR_PHASE));

    let claims = &by_section["s1"];
    assert_eq!(claims.len(), 1);
    let c = &claims[0];
    assert_eq!(c.anchor, "This was fixed by #12 yesterday.");
    assert_eq!(field(c, "change"), json!("12"));
    assert_eq!(field(c, "certainty"), json!("asserted"));
    assert_eq!(
        c.attributes[CLAIM_FIELDS_ATTRIBUTE]["certainty"]["by"]["source"],
        json!("pair_reader")
    );
    let read = &c.attributes[PAIR_ATTRIBUTE];
    let key = crate::enrichment::asker::chat_key(q12, None);
    assert_eq!(read["question"], json!(key));
    assert_eq!(read["reader"], json!(format!("model-of-{}", &key[..8])));
    assert_eq!(read["sentences"], json!(1));
    assert_eq!(
        read["documents"],
        json!([{"document": "c1", "answer": "none"}, {"document": "c2", "answer": "asserted"}])
    );
    let r = &report.kinds[0];
    assert_eq!(
        (r.pairs, r.asked, r.claims, r.none, r.unreadable),
        (2, 3, 1, 2, 0)
    );
    assert_eq!(r.documents, 2);
}

/// A pair whose other record its fields name and its text does not is not
/// asked, counted; an answer not offered, or a value without a sentence, is
/// unreadable and no claim; a question the transport fails fails the read.
#[test]
fn an_unreadable_answer_is_no_claim_and_a_failed_question_fails_the_read() {
    let p = policies(DECLARATION).unwrap();
    let (infer, asked) = scripted(vec![
        (
            "\"12\"",
            r#"{"reason": "x", "answer": "fixed", "sentence": "s1"}"#,
        ),
        (
            "\"13\"",
            r#"{"reason": "x", "answer": "asserted", "sentence": "none"}"#,
        ),
    ]);
    let rows = [
        comment(
            1,
            "comment",
            "12 <12@c.invalid>, 14 <14@c.invalid>",
            "See #12.",
        ),
        comment(2, "comment", "13 <13@c.invalid>", "Maybe #13 fixes it."),
    ];
    let (by_section, report) = read(&p, &rows, &infer).unwrap();
    assert!(by_section.is_empty());
    let r = &report.kinds[0];
    assert_eq!(asked.lock().unwrap().len(), 2, "14 is named by fields only");
    assert_eq!((r.asked, r.unreadable, r.unnamed_in_text), (2, 2, 1));
    assert!(r
        .first_unreadable
        .as_deref()
        .unwrap()
        .contains("not offered"));

    let (fails, _) = scripted(vec![("\"12\"", r#"{"answer": "none"}"#)]);
    let err = read(&p, &rows, &fails).unwrap_err();
    assert!(err.contains("could not ask 1 of 2"), "{err}");
}

/// The sentence cut: lines, and a stop that whitespace follows, so a URL's
/// dots and a version number stay inside their sentence.
#[test]
fn sentences_are_lines_cut_at_a_stop_before_whitespace() {
    let text = "See https://x.org/a.b/pull/12. Works in v1.2!\r\n\n  Next line? yes";
    let got: Vec<&str> = sentences(text).iter().map(|&(b, e)| &text[b..e]).collect();
    assert_eq!(
        got,
        [
            "See https://x.org/a.b/pull/12.",
            "Works in v1.2!",
            "Next line?",
            "yes"
        ]
    );
    assert_eq!(names_in("build b1234 and #123", "123"), Some(17));
    assert_eq!(names_in("build b1234", "123"), None);
}

/// The declaration is checked: `other` a ref attribute, `answer` a text one
/// with values, and an unknown key is refused.
#[test]
fn a_pairs_declaration_naming_no_ref_or_no_values_is_refused() {
    let block = |d: &str| OntologyBlock {
        version: 1,
        body: toml::from_str(d).unwrap(),
    };
    let good = crate::enrichment::ontology::validate_block(&block(DECLARATION));
    assert!(good.errors.is_empty(), "{:?}", good.errors);
    let bad = DECLARATION.replace(
        "pairs = { other = \"change\", answer = \"certainty\" }",
        "pairs = { other = \"certainty\", answer = \"change\" }",
    );
    let errors = crate::enrichment::ontology::validate_block(&block(&bad)).errors;
    assert!(
        errors
            .iter()
            .any(|e| e.contains("pairs.other = `certainty`")),
        "{errors:?}"
    );
    assert!(
        errors.iter().any(|e| e.contains("pairs.answer = `change`")),
        "{errors:?}"
    );
    let unknown = DECLARATION.replace(
        "answer = \"certainty\" }",
        "answer = \"certainty\", x = 1 }",
    );
    assert!(policies(&unknown).is_err());
}

/// With `forms` declared, a sentence names the other record only in one of
/// them: a change named by its commit's hex prefix in a version line is not
/// numbered, and a pair named only so is named by fields only and not asked;
/// the claim's reference is the name a form found. A form without `{name}`
/// is refused.
#[test]
fn declared_forms_decide_which_sentences_name_the_other_record() {
    let declared = DECLARATION.replace(
        "pairs = { other = \"change\", answer = \"certainty\" }",
        "pairs = { other = \"change\", answer = \"certainty\", forms = ['#{name}', '/pull/{name}'] }",
    );
    let p = policies(&declared).unwrap();
    let (infer, asked) = scripted(vec![(
        "\"12\"",
        r#"{"reason": "states it", "answer": "asserted", "sentence": "s1"}"#,
    )]);
    let (by_section, report) = read(
        &p,
        &[
            comment(
                1,
                "comment",
                "\"abc1234\" <12@c.invalid>, 12 <12@c.invalid>",
                "version: 4012 (abc1234). Fixed by https://x.org/pull/12 today.",
            ),
            comment(
                2,
                "comment",
                "\"def5678\" <13@c.invalid>",
                "Built at def5678, still crashes.",
            ),
            comment(3, "comment", "123 <123@c.invalid>", "See #1234 instead."),
        ],
        &infer,
    )
    .unwrap();
    let asked = asked.lock().unwrap();
    assert_eq!(asked.len(), 1, "13 and 123 are named in no declared form");
    assert!(asked[0]
        .user
        .contains("[s1] Fixed by https://x.org/pull/12 today."));
    assert!(
        !asked[0].user.contains("[s1] version"),
        "the version line is context, not numbered"
    );
    assert_eq!(report.kinds[0].unnamed_in_text, 2);
    let c = &by_section["s1"][0];
    assert_eq!(field(c, "change"), json!("12"));

    let bad = DECLARATION.replace(
        "answer = \"certainty\" }",
        "answer = \"certainty\", forms = ['#N'] }",
    );
    let errors = crate::enrichment::ontology::validate_block(&OntologyBlock {
        version: 1,
        body: toml::from_str(&bad).unwrap(),
    })
    .errors;
    assert!(
        errors.iter().any(|e| e.contains("pairs.forms")),
        "{errors:?}"
    );
}

/// A naming sentence that is only the reference, a link on its own line, is
/// numbered together with the sentence before it, and the claim quotes both;
/// a reference inside a sentence of words is numbered alone.
#[test]
fn a_bare_reference_line_is_numbered_with_the_sentence_before_it() {
    let p = policies(DECLARATION).unwrap();
    let (infer, asked) = scripted(vec![
        (
            "\"12\"",
            r#"{"reason": "offers it", "answer": "proposed", "sentence": "s1"}"#,
        ),
        (
            "\"13\"",
            r#"{"reason": "a cause", "answer": "none", "sentence": "none"}"#,
        ),
    ]);
    let (by_section, _) = read(
        &p,
        &[comment(
            1,
            "comment",
            "12 <12@c.invalid>, 13 <13@c.invalid>",
            "Thanks. Wait for the build with this change, it looks like it fixes your issue.\nhttps://x.org/pull/12\nUnrelated: #13 broke it.",
        )],
        &infer,
    )
    .unwrap();
    let asked = asked.lock().unwrap();
    let q12 = asked.iter().find(|q| q.user.contains("\"12\"")).unwrap();
    assert!(
        q12.user.contains(
            "[s1] Wait for the build with this change, it looks like it fixes your issue. https://x.org/pull/12"
        ),
        "{}",
        q12.user
    );
    assert!(q12.user.contains("      Thanks."));
    let q13 = asked.iter().find(|q| q.user.contains("\"13\"")).unwrap();
    assert!(q13.user.contains("[s1] Unrelated: #13 broke it."));
    let c = &by_section["s1"][0];
    assert_eq!(
        c.anchor,
        "Wait for the build with this change, it looks like it fixes your issue.\nhttps://x.org/pull/12"
    );
    assert!(bare("- [#12](https://x.org/pull/12)"));
    assert!(bare("PR: #12"));
    assert!(!bare("Fixed by #12."));
}

/// Stances kept apart (promise 10): a kind may declare denied and quoted
/// beside asserted and proposed. The question lists the values in their
/// declared order and asks for the first one stated; a sentence on a markdown
/// quote line is shown as quoted, a second sentence of the line too (the cut
/// leaves its `>` with the first); an answer of any declared value is a claim
/// with that value.
#[test]
fn declared_stances_are_ordered_and_a_quoted_line_is_shown_quoted() {
    let declaration = DECLARATION.replace(
        r#"values = ["asserted", "proposed"]"#,
        r#"values = ["asserted", "proposed", "denied", "quoted"]"#,
    );
    let p = policies(&declaration).unwrap();
    let (infer, asked) = scripted(vec![(
        "\"12\"",
        r#"{"reason": "a quotation", "answer": "quoted", "sentence": "s1"}"#,
    )]);
    let (by_section, _) = read(
        &p,
        &[comment(
            1,
            "comment",
            "12 <12@c.invalid>",
            "The pull said:\n> It was slow. This fixes #12 for good.\nI tried #12 and it still crashes.",
        )],
        &infer,
    )
    .unwrap();
    let asked = asked.lock().unwrap();
    let q = &asked[0].user;
    assert!(
        q.contains(r#"answer the one listed first in this order: "asserted", "proposed", "denied", "quoted"."#),
        "{q}"
    );
    assert!(q.contains("[s1] > This fixes #12 for good."), "{q}");
    assert!(q.contains("[s2] I tried #12 and it still crashes."), "{q}");
    let c = &by_section["s1"][0];
    assert_eq!(field(c, "certainty"), json!("quoted"));
}

/// A list of bare references, one a line, is numbered with the sentence that
/// introduces the list, over the list's other lines: "It fix the issues:" over
/// two issue URLs, the second this pair's (SYCL dev, change 9939, 2026-11-30),
/// was numbered with the first URL only and answered none.
#[test]
fn a_bare_reference_in_a_list_is_numbered_with_the_sentence_introducing_the_list() {
    let p = policies(DECLARATION).unwrap();
    let (infer, asked) = scripted(vec![(
        "\"12\"",
        r#"{"reason": "states it", "answer": "asserted", "sentence": "s1"}"#,
    )]);
    let (by_section, _) = read(
        &p,
        &[comment(
            1,
            "comment",
            "12 <12@c.invalid>",
            "Some background first.\nIt fixes the issues:\nhttps://x.org/pull/11\nhttps://x.org/pull/12\n\nThat is all.",
        )],
        &infer,
    )
    .unwrap();
    let asked = asked.lock().unwrap();
    let q12 = &asked[0].user;
    assert!(
        q12.contains("[s1] It fixes the issues: https://x.org/pull/11 https://x.org/pull/12"),
        "{q12}"
    );
    assert!(q12.contains("      Some background first."), "{q12}");
    assert_eq!(
        by_section["s1"][0].anchor,
        "It fixes the issues:\nhttps://x.org/pull/11\nhttps://x.org/pull/12"
    );
}

/// A pair's stance across its documents (promise 10): each document is asked
/// about its own sentences, and code combines the answers by the declared
/// order, the first any document states. The issue says the change fixed it;
/// a later comment says it was tried and did not: the pair is asserted,
/// quoting the issue, and the denial is traced as outranked, not lost.
#[test]
fn a_pairs_stance_is_the_first_in_declared_order_that_any_document_states() {
    let declaration = DECLARATION.replace(
        r#"values = ["asserted", "proposed"]"#,
        r#"values = ["asserted", "proposed", "denied", "quoted"]"#,
    );
    let p = policies(&declaration).unwrap();
    let (infer, asked) = scripted(vec![
        (
            "still crashes",
            r#"{"reason": "tried", "answer": "denied", "sentence": "s1"}"#,
        ),
        (
            "eliminated the crash",
            r#"{"reason": "states it", "answer": "asserted", "sentence": "s1"}"#,
        ),
    ]);
    let (by_section, report) = read(
        &p,
        &[
            comment(
                1,
                "comment",
                "12 <12@c.invalid>",
                "#12 eliminated the crash entirely.",
            ),
            comment(
                2,
                "comment",
                "12 <12@c.invalid>",
                "With #12 applied it still crashes.",
            ),
        ],
        &infer,
    )
    .unwrap();
    assert_eq!(asked.lock().unwrap().len(), 2);
    let claims = &by_section["s1"];
    assert_eq!(claims.len(), 1, "one claim a pair");
    assert_eq!(field(&claims[0], "certainty"), json!("asserted"));
    assert_eq!(claims[0].anchor, "#12 eliminated the crash entirely.");
    let r = &report.kinds[0];
    assert_eq!((r.pairs, r.asked, r.claims, r.outranked), (1, 2, 1, 1));
    assert!(report
        .trace
        .iter()
        .any(|l| l["outcome"] == "outranked" && l["value"] == "denied"));
}
