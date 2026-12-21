// SPDX-License-Identifier: AGPL-3.0-or-later
//! The card partition (`cards.rs`) against a scripted model: no network.

use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use super::super::*;
use super::{fold, surname_parts, CARD_WINDOW};
use crate::enrichment::ontology::OntologyTypeDecl;
use crate::enrichment::pipeline::types::ChatPrompt;
use crate::recipe_ontology::resolve_defaults::{base_kind_declaration, is_base_kind};

fn criterion() -> Criterion {
    Criterion {
        type_name: "person".into(),
        description: "A person the statements refer to.".into(),
        same_when: Some("Two mentions are one person when they name the same person.".into()),
        keys: vec![],
        bar: None,
        necessary: vec![],
    }
}

fn doc<'a>(id: &'a str, body: &'a str) -> Document<'a> {
    Document {
        id,
        title: None,
        body,
        stamps: &[],
    }
}

/// A statement of document `d` over line `n` of `body`, read under `names`.
fn named(d: &str, body: &str, n: usize, names: &[&str]) -> Statement {
    let line = body.lines().nth(n).expect("a line");
    let start = body.find(line).unwrap();
    Statement {
        id: format!("{d}/s{n}"),
        start,
        end: start + line.len(),
        keys: Default::default(),
        read: Default::default(),
        described: Described {
            names: names.iter().map(|s| s.to_string()).collect(),
            values: Default::default(),
        },
    }
}

fn lines(n: usize) -> String {
    (0..n)
        .map(|i| format!("Line {i} says something of its own."))
        .collect::<Vec<_>>()
        .join("\n")
}

/// A model that gives `answers` in order and keeps every prompt.
fn scripted(answers: Vec<Value>) -> (InferenceFn, Arc<Mutex<Vec<ChatPrompt>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let queue = Arc::new(Mutex::new(answers.into_iter()));
    let kept = seen.clone();
    let f: InferenceFn = Arc::new(move |p: &ChatPrompt, _| {
        kept.lock().unwrap().push(p.clone());
        let next = queue.lock().unwrap().next().map(|v| v.to_string());
        Box::pin(async move {
            next.ok_or_else(|| crate::Error::Extraction("no scripted answer left".into()))
        })
    });
    (f, seen)
}

fn groups(gs: &[&[i64]]) -> Value {
    json!({ "groups": gs })
}

fn labels(r: &DocumentResolution) -> Vec<&'static str> {
    r.outcomes.iter().map(|o| o.outcome.label()).collect()
}

fn records(r: &DocumentResolution) -> Vec<Option<&str>> {
    r.outcomes.iter().map(|o| o.outcome.record()).collect()
}

fn offered(id: &str) -> Proposal {
    Proposal {
        record: id.into(),
        reasons: vec![Reason::SimilarDocument { similarity: 0.9 }],
    }
}

/// A resolver holding one record per document of `opened`, each opened by
/// its document's one statement with no call.
async fn with_records(opened: &[(&str, &str)]) -> (Resolver, Vec<String>) {
    let mut resolver = Resolver::default();
    let mut ids = Vec::new();
    for (id, body) in opened {
        let s = named(id, body, 0, &[]);
        let r = resolver
            .resolve_document(&criterion(), doc(id, body), &[s], &[], Answerer::Proposed)
            .await;
        ids.push(r.outcomes[0].outcome.record().unwrap().to_string());
    }
    (resolver, ids)
}

#[tokio::test]
async fn a_card_in_no_group_is_unanswered_in_two_duplicated_and_an_unknown_number_is_ignored() {
    let body = lines(3);
    let sts: Vec<Statement> = (0..3).map(|n| named("d", &body, n, &[])).collect();
    let (infer, seen) = scripted(vec![groups(&[&[1, 9], &[1, 2], &[0]])]);
    let r = Resolver::default()
        .resolve_document(
            &criterion(),
            doc("d", &body),
            &sts,
            &[],
            Answerer::Cards(&infer),
        )
        .await;
    assert_eq!(
        labels(&r),
        ["refused:duplicated", "opened", "refused:unanswered"]
    );
    assert_eq!(r.calls, 1);
    let p = &seen.lock().unwrap()[0];
    assert_eq!(p.phase_id.as_deref(), Some("resolve_cards"));
    assert!(
        p.user.contains("1. name: (none)\n   - Line 0 says"),
        "{}",
        p.user
    );
}

#[tokio::test]
async fn statements_in_one_group_open_one_record_together() {
    let body = lines(3);
    let sts: Vec<Statement> = (0..3).map(|n| named("d", &body, n, &[])).collect();
    let (infer, _) = scripted(vec![groups(&[&[1, 3], &[2]])]);
    let r = Resolver::default()
        .resolve_document(
            &criterion(),
            doc("d", &body),
            &sts,
            &[],
            Answerer::Cards(&infer),
        )
        .await;
    let recs = records(&r);
    assert_eq!(labels(&r), ["opened", "opened", "opened"]);
    assert_eq!(recs[0], recs[2]);
    assert_ne!(recs[0], recs[1]);
}

#[tokio::test]
async fn a_group_with_one_record_card_joins_that_record() {
    let (mut resolver, ids) =
        with_records(&[("old", "David Lewis wrote on counterfactuals.")]).await;
    let body = lines(2);
    let sts: Vec<Statement> = (0..2).map(|n| named("d", &body, n, &[])).collect();
    // Cards 1-2 are the statements, card 3 the record.
    let (infer, seen) = scripted(vec![groups(&[&[1, 3], &[2]])]);
    let r = resolver
        .resolve_document(
            &criterion(),
            doc("new", &body),
            &sts,
            &[offered(&ids[0])],
            Answerer::Cards(&infer),
        )
        .await;
    assert_eq!(labels(&r), ["partitioned", "opened"]);
    assert_eq!(r.outcomes[0].outcome.record(), Some(ids[0].as_str()));
    let p = &seen.lock().unwrap()[0];
    assert!(p.user.contains("3. existing record ("), "{}", p.user);
    assert!(
        p.user.contains(QUOTE_LABEL) && p.user.contains("David Lewis wrote"),
        "a record card quotes its other document, marked: {}",
        p.user
    );
}

#[tokio::test]
async fn a_group_with_two_record_cards_is_a_contradiction_never_a_merge() {
    let (mut resolver, ids) =
        with_records(&[("a", "Alpha line here."), ("b", "Beta line here.")]).await;
    let body = lines(1);
    let sts = vec![named("c", &body, 0, &[])];
    let (infer, _) = scripted(vec![groups(&[&[1, 2, 3]])]);
    let r = resolver
        .resolve_document(
            &criterion(),
            doc("c", &body),
            &sts,
            &[offered(&ids[0]), offered(&ids[1])],
            Answerer::Cards(&infer),
        )
        .await;
    assert_eq!(labels(&r), ["refused:contradiction"]);
    assert_eq!(resolver.records().len(), 2, "no record opened or merged");
}

#[tokio::test]
async fn windows_hold_every_record_card_and_join_statements_only_through_one() {
    let (mut resolver, ids) = with_records(&[("old", "An old line.")]).await;
    let per = CARD_WINDOW - 1;
    let n = per + 3;
    let body = lines(n);
    let sts: Vec<Statement> = (0..n).map(|k| named("new", &body, k, &[])).collect();
    let all = |k: usize| (1..=k as i64).collect::<Vec<_>>();
    // Window one: every statement card in one group with no record. Window
    // two: its first card with the record (card 4), the other two together.
    let first = all(per);
    let (infer, seen) = scripted(vec![groups(&[&first]), groups(&[&[1, 4], &[2, 3]])]);
    let r = resolver
        .resolve_document(
            &criterion(),
            doc("new", &body),
            &sts,
            &[offered(&ids[0])],
            Answerer::Cards(&infer),
        )
        .await;
    assert_eq!(r.calls, 2);
    let prompts = seen.lock().unwrap();
    assert!(prompts[0]
        .user
        .contains(&format!("{}. existing record", per + 1)));
    assert!(prompts[1].user.contains("4. existing record"));
    assert!(!prompts[1].user.contains("5. "), "{}", prompts[1].user);
    let recs = records(&r);
    assert!(recs[..per].iter().all(|x| *x == recs[0]));
    assert_eq!(recs[per], Some(ids[0].as_str()));
    assert_eq!(labels(&r)[per], "partitioned");
    assert_eq!(recs[per + 1], recs[per + 2]);
    // Cards of different windows meet only through a record card.
    assert_ne!(recs[0], recs[per + 1]);
    assert_ne!(recs[0], recs[per]);
}

#[tokio::test]
async fn the_person_fold_joins_names_of_one_document_before_the_cards() {
    let body = lines(4);
    let sts = vec![
        named("d", &body, 0, &["David Lewis"]),
        named("d", &body, 1, &["Lewis"]),
        named("d", &body, 2, &["Peter van Inwagen"]),
        named("d", &body, 3, &["D. Lewis"]),
    ];
    // Two cards: the Lewises, then van Inwagen.
    let (infer, seen) = scripted(vec![groups(&[&[1], &[2]])]);
    let r = Resolver::default()
        .folding_names()
        .resolve_document(
            &criterion(),
            doc("d", &body),
            &sts,
            &[],
            Answerer::Cards(&infer),
        )
        .await;
    let user = seen.lock().unwrap()[0].user.clone();
    assert!(
        user.contains("1. name: David Lewis; other names: Lewis | D. Lewis"),
        "{user}"
    );
    assert!(user.contains("2. name: Peter van Inwagen") && !user.contains("3. "));
    assert_eq!(labels(&r), ["opened", "folded", "opened", "folded"]);
    let recs = records(&r);
    assert_eq!(recs[0], recs[1]);
    assert_eq!(recs[0], recs[3]);
    assert_ne!(recs[0], recs[2]);
    let Outcome::Decided(Decision::Folded { with, name, .. }) = &r.outcomes[1].outcome else {
        panic!("{:?}", r.outcomes[1]);
    };
    assert_eq!((with.as_str(), name.as_str()), ("d/s0", "lewis"));
}

#[tokio::test]
async fn two_given_names_on_one_surname_fold_nothing_by_the_surname() {
    let body = lines(3);
    let sts = vec![
        named("d", &body, 0, &["David Lewis"]),
        named("d", &body, 1, &["C. I. Lewis"]),
        named("d", &body, 2, &["Lewis"]),
    ];
    let (infer, seen) = scripted(vec![groups(&[&[1], &[2], &[3]])]);
    let r = Resolver::default()
        .folding_names()
        .resolve_document(
            &criterion(),
            doc("d", &body),
            &sts,
            &[],
            Answerer::Cards(&infer),
        )
        .await;
    assert!(seen.lock().unwrap()[0].user.contains("3. name: Lewis"));
    assert_eq!(labels(&r), ["opened", "opened", "opened"]);
    let recs = records(&r);
    assert_ne!(recs[0], recs[1]);
    assert_ne!(recs[1], recs[2]);
}

#[tokio::test]
async fn the_person_fold_never_reaches_across_documents() {
    let mut resolver = Resolver::default().folding_names();
    let a = "David Lewis argued.";
    let r1 = resolver
        .resolve_document(
            &criterion(),
            doc("a", a),
            &[named("a", a, 0, &["David Lewis"])],
            &[],
            Answerer::Proposed,
        )
        .await;
    let b = lines(2);
    let sts = vec![
        named("b", &b, 0, &["Lewis"]),
        named("b", &b, 1, &["Someone Else"]),
    ];
    // The record is offered; the model leaves it alone.
    let (infer, _) = scripted(vec![groups(&[&[1], &[2]])]);
    let r2 = resolver
        .resolve_document(
            &criterion(),
            doc("b", &b),
            &sts,
            &[offered(r1.outcomes[0].outcome.record().unwrap())],
            Answerer::Cards(&infer),
        )
        .await;
    assert_eq!(labels(&r2), ["opened", "opened"]);
    assert_ne!(
        r2.outcomes[0].outcome.record(),
        r1.outcomes[0].outcome.record()
    );
}

#[tokio::test]
async fn without_the_fold_a_name_is_shown_never_compared() {
    let body = lines(2);
    let sts = vec![
        named("d", &body, 0, &["Lewis"]),
        named("d", &body, 1, &["Lewis"]),
    ];
    let (infer, _) = scripted(vec![groups(&[&[1], &[2]])]);
    let r = Resolver::default()
        .resolve_document(
            &criterion(),
            doc("d", &body),
            &sts,
            &[],
            Answerer::Cards(&infer),
        )
        .await;
    assert_ne!(records(&r)[0], records(&r)[1]);
}

#[test]
fn the_fold_drops_case_punctuation_a_leading_article_and_whitespace() {
    assert_eq!(fold("The  Consequence Argument."), "consequence argument");
    assert_eq!(fold("van Inwagen’s"), "van inwagen's");
    assert_eq!(fold("Anscombe"), "anscombe");
    assert_eq!(
        surname_parts("Peter van Inwagen"),
        Some(("van inwagen".into(), "peter".into()))
    );
    assert_eq!(
        surname_parts("D. Lewis"),
        Some(("lewis".into(), "d".into()))
    );
    assert_eq!(surname_parts("the incompatibilist"), None);
}

#[test]
fn only_the_base_kind_the_method_declares_is_the_base_kind() {
    let base = base_kind_declaration("person");
    assert!(is_base_kind(&base, "person"));
    let own = OntologyTypeDecl {
        description: "A philosopher the entry discusses.".into(),
        ..base.clone()
    };
    assert!(!is_base_kind(&own, "person"), "a recipe's own person type");
    assert!(!is_base_kind(
        &base_kind_declaration("position"),
        "position"
    ));
}

#[tokio::test]
async fn a_record_a_supplied_value_forbids_is_no_card_and_nothing_is_asked() {
    let numbered = Criterion {
        necessary: vec![ClosedAttr {
            name: "number".into(),
            description: String::new(),
            values: vec!["17".into(), "18".into()],
        }],
        ..criterion()
    };
    let keyed = |d: &str, body: &str, number: &str| {
        let mut s = named(d, body, 0, &[]);
        s.keys.insert("number".into(), number.into());
        s
    };
    let mut resolver = Resolver::default();
    let a = "Case 17 opened.";
    let first = resolver
        .resolve_document(
            &numbered,
            doc("a", a),
            &[keyed("a", a, "17")],
            &[],
            Answerer::Proposed,
        )
        .await;
    let record = first.outcomes[0].outcome.record().unwrap().to_string();
    let b = "Case 18 opened.";
    let (infer, seen) = scripted(vec![]);
    let r = resolver
        .resolve_document(
            &numbered,
            doc("b", b),
            &[keyed("b", b, "18")],
            &[offered(&record)],
            Answerer::Cards(&infer),
        )
        .await;
    assert!(seen.lock().unwrap().is_empty(), "nothing is asked");
    assert_eq!((r.calls, r.vetoed), (0, 1));
    assert_eq!(labels(&r), ["opened"]);
    assert_ne!(r.outcomes[0].outcome.record(), Some(record.as_str()));
}

/// The windows of one document are asked at once and judged in order: three
/// windows whose calls each wait until all three are in flight finish (asked
/// in turn, the first would wait forever), and each window's cards are one
/// group, apart from the other windows'.
#[tokio::test]
async fn a_documents_card_windows_are_asked_at_once_and_judged_in_order() {
    let mut resolver = Resolver::default();
    let n = 3 * CARD_WINDOW;
    let body = lines(n);
    let sts: Vec<Statement> = (0..n).map(|k| named("one", &body, k, &[])).collect();
    let all: Vec<i64> = (1..=CARD_WINDOW as i64).collect();
    let answer = groups(&[&all]).to_string();
    let met = Arc::new(tokio::sync::Barrier::new(3));
    let infer: InferenceFn = Arc::new(move |_p: &ChatPrompt, _| {
        let met = met.clone();
        let answer = answer.clone();
        Box::pin(async move {
            met.wait().await;
            Ok(answer)
        })
    });
    let r = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        resolver.resolve_document(
            &criterion(),
            doc("one", &body),
            &sts,
            &[],
            Answerer::Cards(&infer),
        ),
    )
    .await
    .expect("the three windows' calls were in flight together");
    assert_eq!(r.calls, 3);
    let recs = records(&r);
    for w in 0..3 {
        let window = &recs[w * CARD_WINDOW..(w + 1) * CARD_WINDOW];
        assert!(
            window.iter().all(|x| x.is_some() && *x == window[0]),
            "window {w}: {window:?}"
        );
    }
    assert_ne!(recs[0], recs[CARD_WINDOW]);
    assert_ne!(recs[CARD_WINDOW], recs[2 * CARD_WINDOW]);
}

/// A group the model forms over two particulars one window read apart is
/// split again by what code reads: here the names. Without the split the
/// gate kept the first statement and refused its window sibling, and the
/// sibling's statement in the next window joined the first's record
/// (brothers-karamazov-book-1-doc, 2026-12-07: Ivan on Alexey's record).
#[tokio::test]
async fn a_group_one_window_read_apart_is_split_by_the_readers_names() {
    let keyed = Criterion {
        keys: vec![CHAPTER_SUBJECT_KEY.to_string()],
        ..criterion()
    };
    let body = lines(4);
    let at = |n: usize, names: &[&str], reference: &str| {
        let mut s = named("d", &body, n, names);
        s.keys
            .insert(CHAPTER_SUBJECT_KEY.to_string(), reference.to_string());
        s
    };
    let sts = vec![
        at(0, &["Alexey"], "w1/p1"),
        at(1, &["Ivan"], "w1/p2"),
        at(2, &["Ivan", "Ivan Fyodorovitch"], "w2/p1"),
        at(3, &["Alexey", "Alyosha"], "w2/p2"),
    ];
    let (infer, _) = scripted(vec![groups(&[&[1, 2, 3, 4]])]);
    let r = Resolver::default()
        .resolve_document(&keyed, doc("d", &body), &sts, &[], Answerer::Cards(&infer))
        .await;
    assert_eq!(labels(&r), ["opened", "opened", "opened", "opened"]);
    let recs = records(&r);
    assert_eq!(recs[0], recs[3], "the Alexeys are one record");
    assert_eq!(recs[1], recs[2], "the Ivans are one record");
    assert_ne!(recs[0], recs[1], "Ivan is not Alexey");
}

/// Two particulars one window read apart, met in one document with no record
/// to show, are two records and nothing is asked: no answer could join them,
/// and a failed one left both in no record. With a third statement that
/// window did not read (no reference), the question is asked as before.
/// Failing input, named: wessex-hoard-read (2026-12-20), one window: the
/// essay on Offa names Offa and Beonna, and the question about them was one
/// of the three still asked once a particular's statements carried the
/// window's reference.
#[tokio::test]
async fn cards_one_window_read_apart_with_no_record_are_not_asked() {
    let keyed = Criterion {
        keys: vec![CHAPTER_SUBJECT_KEY.to_string()],
        ..criterion()
    };
    let body = lines(3);
    let at = |n: usize, names: &[&str], reference: Option<&str>| {
        let mut s = named("d", &body, n, names);
        if let Some(reference) = reference {
            s.keys
                .insert(CHAPTER_SUBJECT_KEY.to_string(), reference.to_string());
        }
        s
    };
    let apart = vec![
        at(0, &["Offa"], Some("w1/p1")),
        at(1, &["Beonna"], Some("w1/p2")),
    ];
    let (infer, seen) = scripted(vec![]);
    let r = Resolver::default()
        .resolve_document(
            &keyed,
            doc("d", &body),
            &apart,
            &[],
            Answerer::Cards(&infer),
        )
        .await;
    assert!(seen.lock().unwrap().is_empty(), "nothing is asked");
    assert_eq!(r.calls, 0);
    assert_eq!(labels(&r), ["opened", "opened"]);
    assert_ne!(records(&r)[0], records(&r)[1], "Beonna is not Offa");

    let mut with_unread = apart;
    with_unread.push(at(2, &["Offa of Mercia"], None));
    let (infer, seen) = scripted(vec![groups(&[&[1, 3], &[2]])]);
    let r = Resolver::default()
        .resolve_document(
            &keyed,
            doc("d", &body),
            &with_unread,
            &[],
            Answerer::Cards(&infer),
        )
        .await;
    assert_eq!(
        seen.lock().unwrap().len(),
        1,
        "a card that could be one of them is asked"
    );
    assert_eq!(r.calls, 1);
    let recs = records(&r);
    assert_eq!(recs[0], recs[2]);
    assert_ne!(recs[0], recs[1]);
}

/// A split group with a part read apart from neither side is asked again,
/// told which parts a reader read apart, and the part joins where the second
/// answer puts it. Without the second ask it stood alone: on
/// brothers-karamazov-book-1-doc (2026-12-07) "Alyosha's mother" was split
/// off Sofya Ivanovna's record, because her group also held the general's
/// widow, read apart from Sofya Ivanovna in one window, and no name of hers
/// meets either.
#[tokio::test]
async fn a_split_groups_third_part_joins_where_the_second_ask_puts_it() {
    let keyed = Criterion {
        keys: vec![CHAPTER_SUBJECT_KEY.to_string()],
        ..criterion()
    };
    let body = lines(5);
    let at = |n: usize, names: &[&str], reference: &str| {
        let mut s = named("d", &body, n, names);
        s.keys
            .insert(CHAPTER_SUBJECT_KEY.to_string(), reference.to_string());
        s
    };
    let sts = vec![
        at(0, &["Sofya Ivanovna"], "w1/p1"),
        at(1, &["the general's widow"], "w1/p2"),
        at(2, &["Sofya Ivanovna"], "w2/p1"),
        at(3, &["Alyosha's mother", "the crazy woman"], "w3/p1"),
        at(4, &["Alyosha's mother"], "w4/p1"),
    ];
    // First the model's group of all five; then the split's three parts
    // (Sofya Ivanovna, the widow, Alyosha's mother) grouped 1 with 3.
    let (infer, seen) = scripted(vec![groups(&[&[1, 2, 3, 4, 5]]), groups(&[&[1, 3], &[2]])]);
    let r = Resolver::default()
        .resolve_document(&keyed, doc("d", &body), &sts, &[], Answerer::Cards(&infer))
        .await;
    let recs = records(&r);
    assert_eq!(
        seen.lock().unwrap().len(),
        2,
        "the split group is asked again"
    );
    let asked = seen.lock().unwrap()[1].user.clone();
    assert!(
        asked.contains("1 and 2"),
        "the second ask names the parts read apart: {asked}"
    );
    assert_eq!(recs[0], recs[3], "Alyosha's mother is Sofya Ivanovna");
    assert_eq!(recs[3], recs[4]);
    assert_ne!(
        recs[0], recs[1],
        "Sofya Ivanovna is not the general's widow"
    );
}

/// A second answer that joins two parts a reader read apart is refused, and
/// the rebuild stands: each part its own record.
#[tokio::test]
async fn a_split_groups_second_answer_that_rejoins_the_read_apart_is_refused() {
    let keyed = Criterion {
        keys: vec![CHAPTER_SUBJECT_KEY.to_string()],
        ..criterion()
    };
    let body = lines(4);
    let at = |n: usize, names: &[&str], reference: &str| {
        let mut s = named("d", &body, n, names);
        s.keys
            .insert(CHAPTER_SUBJECT_KEY.to_string(), reference.to_string());
        s
    };
    let sts = vec![
        at(0, &["Sofya Ivanovna"], "w1/p1"),
        at(1, &["the general's widow"], "w1/p2"),
        at(2, &["Alyosha's mother"], "w2/p1"),
    ];
    let (infer, _) = scripted(vec![groups(&[&[1, 2, 3]]), groups(&[&[1, 2, 3]])]);
    let r = Resolver::default()
        .resolve_document(&keyed, doc("d", &body), &sts, &[], Answerer::Cards(&infer))
        .await;
    let recs = records(&r);
    assert_ne!(recs[0], recs[1]);
    assert_ne!(recs[0], recs[2]);
    assert_ne!(recs[1], recs[2]);
}

/// More cards than a window holds: cards whose readers gave a name in
/// common are shown in one window, so the model can group them. In document
/// order the first and the last "monarchy" fell in different windows and
/// could never be one record (common-sense-doc, 2026-12-07: two `idea`
/// records named "monarchy").
#[tokio::test]
async fn cards_sharing_a_name_are_shown_in_one_window() {
    let per = CARD_WINDOW;
    let n = per + 1;
    let body = lines(n);
    let sts: Vec<Statement> = (0..n)
        .map(|k| {
            let name = if k == 0 || k == n - 1 {
                "monarchy".to_string()
            } else {
                format!("idea {k}")
            };
            named("d", &body, k, &[name.as_str()])
        })
        .collect();
    // Window one: the two monarchy cards (1 and 2) together, the rest alone.
    let mut first: Vec<Vec<i64>> = vec![vec![1, 2]];
    first.extend((3..=per as i64).map(|k| vec![k]));
    let first: Vec<&[i64]> = first.iter().map(Vec::as_slice).collect();
    let (infer, seen) = scripted(vec![groups(&first)]);
    let r = Resolver::default()
        .resolve_document(
            &criterion(),
            doc("d", &body),
            &sts,
            &[],
            Answerer::Cards(&infer),
        )
        .await;
    let prompts = seen.lock().unwrap();
    assert!(
        prompts[0].user.contains("1. name: monarchy")
            && prompts[0].user.contains("2. name: monarchy"),
        "{}",
        prompts[0].user
    );
    let recs = records(&r);
    assert_eq!(
        recs[0],
        recs[n - 1],
        "the two monarchy cards are one record"
    );
}
