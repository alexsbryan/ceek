// SPDX-License-Identifier: AGPL-3.0-or-later
//! The person name fold across documents (`names.rs`): names are keys under a
//! corpus-wide guard. No network; a join made by key asks no model.

use std::sync::Arc;

use super::super::*;
use super::NameIndex;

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

fn statement(d: &str, body: &str, names: &[&str]) -> Statement {
    Statement {
        id: format!("{d}/s0"),
        start: 0,
        end: body.len(),
        keys: Default::default(),
        read: Default::default(),
        described: Described {
            names: names.iter().map(|s| s.to_string()).collect(),
            values: Default::default(),
        },
    }
}

/// A model that must not be asked: any call fails.
fn never() -> InferenceFn {
    Arc::new(|_, _| Box::pin(async { Err(crate::Error::Extraction("the model was asked".into())) }))
}

/// Resolve one statement per document, in order, with the guard built over
/// all of them first, as the atlas build does. Returns each one's decision
/// label and record.
async fn resolve(docs: &[(&str, &[&str])]) -> Vec<(&'static str, Option<String>)> {
    let bodies: Vec<String> = docs.iter().map(|(d, _)| format!("{d} argued.")).collect();
    let statements: Vec<Statement> = docs
        .iter()
        .zip(&bodies)
        .map(|((d, names), body)| statement(d, body, names))
        .collect();
    let mut resolver = Resolver::default()
        .folding_names()
        .with_names(NameIndex::of(statements.iter()));
    let infer = never();
    let mut out = Vec::new();
    for (((d, _), body), s) in docs.iter().zip(&bodies).zip(&statements) {
        let r = resolver
            .resolve_document(
                &criterion(),
                Document {
                    id: d,
                    title: None,
                    body,
                    stamps: &[],
                },
                std::slice::from_ref(s),
                &[],
                Answerer::Cards(&infer),
            )
            .await;
        let o = &r.outcomes[0].outcome;
        out.push((o.label(), o.record().map(str::to_string)));
    }
    out
}

#[tokio::test]
async fn a_surname_in_another_document_joins_the_full_name_with_no_model() {
    let r = resolve(&[
        ("a", &["David Chalmers"]),
        ("b", &["Chalmers"]),
        ("c", &["David J. Chalmers"]),
    ])
    .await;
    assert_eq!(r[1].0, "key", "{r:?}");
    assert_eq!(r[2].0, "key", "{r:?}");
    assert_eq!(r[0].1, r[1].1);
    assert_eq!(r[0].1, r[2].1);
}

#[tokio::test]
async fn a_surname_two_given_initials_share_in_the_corpus_joins_nothing() {
    // Thomas Nagel and Ernest Nagel both appear, in other documents: a bare
    // "Nagel" is no key, so it is the model's question (here refused: the
    // model is never asked successfully), never joined by the surname.
    let r = resolve(&[
        ("a", &["Thomas Nagel"]),
        ("b", &["Ernest Nagel"]),
        ("c", &["Nagel"]),
        ("d", &["Thomas Nagel"]),
    ])
    .await;
    assert_ne!(r[0].1, r[1].1, "two Nagels are two records: {r:?}");
    assert_ne!(r[2].0, "key", "a bare ambiguous surname is no key: {r:?}");
    assert_eq!(r[3].0, "key", "the full name still joins: {r:?}");
    assert_eq!(r[3].1, r[0].1);
}

#[tokio::test]
async fn a_persons_first_statement_opens_with_no_model_even_when_records_are_offered() {
    let bodies = ["a argued.", "b argued.", "c argued."];
    let sts = [
        statement("a", bodies[0], &["Thomas Nagel"]),
        statement("b", bodies[1], &["Philip Goff"]),
        statement("c", bodies[2], &["Goff"]),
    ];
    let mut resolver = Resolver::default()
        .folding_names()
        .with_names(NameIndex::of(sts.iter()));
    let infer = never();
    let mut out: Vec<(&'static str, Option<String>)> = Vec::new();
    for (i, s) in sts.iter().enumerate() {
        // Every record so far is offered, as a proposer offers look-alikes.
        let offered: Vec<Proposal> = out
            .iter()
            .filter_map(|(_, r)| r.clone())
            .map(|record| Proposal {
                record,
                reasons: vec![Reason::SimilarDocument { similarity: 0.9 }],
            })
            .collect();
        let d = ["a", "b", "c"][i];
        let r = resolver
            .resolve_document(
                &criterion(),
                Document {
                    id: d,
                    title: None,
                    body: bodies[i],
                    stamps: &[],
                },
                std::slice::from_ref(s),
                &offered,
                Answerer::Cards(&infer),
            )
            .await;
        let o = &r.outcomes[0].outcome;
        out.push((o.label(), o.record().map(str::to_string)));
    }
    assert_eq!(
        out[1].0, "opened",
        "Goff is no one yet, asked nothing: {out:?}"
    );
    assert_ne!(out[1].1, out[0].1);
    assert_eq!(out[2].0, "key", "{out:?}");
    assert_eq!(out[2].1, out[1].1);
}

#[tokio::test]
async fn a_one_word_name_never_seen_as_a_surname_gives_no_key() {
    // "Ivan" is a given name here ("Ivan Fyodorovitch"): two documents'
    // "Ivan" may be two people, so neither joins by name.
    let r = resolve(&[
        ("a", &["Ivan"]),
        ("b", &["Ivan Fyodorovitch"]),
        ("c", &["Ivan"]),
    ])
    .await;
    assert_ne!(r[2].0, "key", "{r:?}");
    assert_ne!(r[2].1, r[0].1, "{r:?}");
}

#[tokio::test]
async fn a_name_joining_several_people_neither_keys_nor_makes_a_surname_ambiguous() {
    // "Hyslop and Jackson" is two people, not Jackson with the given name
    // Hyslop: Frank Jackson's surname stays a key, and the group joins no one.
    let r = resolve(&[
        ("a", &["Frank Jackson"]),
        ("b", &["Hyslop and Jackson"]),
        ("c", &["Jackson"]),
    ])
    .await;
    assert_ne!(r[1].0, "key", "a group joins no one by name: {r:?}");
    assert_eq!(r[2].0, "key", "{r:?}");
    assert_eq!(r[2].1, r[0].1);
}

#[tokio::test]
async fn a_name_with_no_capitalised_word_gives_no_key() {
    let r = resolve(&[("a", &["some critics"]), ("b", &["some critics"])]).await;
    assert_ne!(r[1].0, "key", "{r:?}");
}

#[test]
fn initials_that_agree_are_one_surname_and_two_that_differ_are_ambiguous() {
    let s = |names: &[&str]| statement("x", "x", names);
    let one = NameIndex::of([&s(&["W. V. Quine"]), &s(&["Willard Quine"]), &s(&["Quine"])]);
    assert!(!one.is_ambiguous("quine"));
    let two = NameIndex::of([&s(&["David Lewis"]), &s(&["C. I. Lewis"])]);
    assert!(two.is_ambiguous("lewis"));
}

#[tokio::test]
async fn a_one_word_name_no_name_begins_or_ends_with_is_a_key() {
    // "Aristotle" is no surname and no given name anywhere in the corpus: a
    // person's one name, so it joins by name with no model; "Ivan" begins a
    // several-word name and does not (as amended 2026-12-18).
    let r = resolve(&[
        ("a", &["Aristotle"]),
        ("b", &["Ivan Fyodorovitch"]),
        ("c", &["Aristotle"]),
        ("d", &["Ivan"]),
        ("e", &["Ivan"]),
    ])
    .await;
    assert_eq!(r[0].0, "opened", "{r:?}");
    assert_eq!(r[2].0, "key", "{r:?}");
    assert_eq!(r[2].1, r[0].1);
    assert_ne!(r[4].0, "key", "{r:?}");
}

#[tokio::test]
async fn a_bare_name_is_shown_no_person_who_bears_it_only_as_a_given_name() {
    // "Martin" in another document is not Martin Heidegger by the given name
    // they share (held-out SEP, 2026-12-18: shown him alone, the model joined
    // them). Blocked on surnames, "Martin" meets no record and opens one with
    // no call; "Anselm" still meets "Anselm of Canterbury".
    let bodies = ["a argued.", "b argued.", "c argued.", "d argued."];
    let sts = [
        statement("a", bodies[0], &["Martin Heidegger"]),
        statement("b", bodies[1], &["Martin"]),
        statement("c", bodies[2], &["Anselm of Canterbury"]),
        statement("d", bodies[3], &["Anselm"]),
    ];
    let mut resolver = Resolver::default()
        .folding_names()
        .with_names(NameIndex::of(sts.iter()))
        .with_blocks(super::super::blocks::BlockIndex::of(sts.iter()));
    let infer = never();
    let mut out: Vec<(&'static str, Option<String>)> = Vec::new();
    for (i, s) in sts.iter().enumerate() {
        let d = ["a", "b", "c", "d"][i];
        let r = resolver
            .resolve_document(
                &criterion(),
                Document {
                    id: d,
                    title: None,
                    body: bodies[i],
                    stamps: &[],
                },
                std::slice::from_ref(s),
                &[],
                Answerer::Cards(&infer),
            )
            .await;
        let o = &r.outcomes[0].outcome;
        out.push((o.label(), o.record().map(str::to_string)));
    }
    assert_eq!(out[1].0, "opened", "Martin meets no record: {out:?}");
    assert_ne!(out[1].1, out[0].1);
    assert_ne!(
        out[3].0, "opened",
        "Anselm is shown Anselm of Canterbury: {out:?}"
    );
}
