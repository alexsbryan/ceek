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

/// A model that puts the statement card naming `who` in a group with the
/// first existing record whose card names `with`, and every other statement
/// card alone: a partition joining a mention to a record of another name.
fn joining(who: &'static str, with: &'static str) -> InferenceFn {
    Arc::new(
        move |p: &crate::enrichment::pipeline::types::ChatPrompt, _| {
            let numbered = |l: &str| -> Option<i64> { l.split('.').next()?.trim().parse().ok() };
            let mut groups: Vec<Vec<i64>> = Vec::new();
            let target = p
                .user
                .lines()
                .find(|l| l.contains("existing record") && l.contains(with))
                .and_then(numbered);
            for l in p.user.lines().filter(|l| !l.contains("existing record")) {
                let Some(n) = numbered(l) else { continue };
                match target {
                    Some(t) if l.contains(who) => groups.push(vec![n, t]),
                    _ => groups.push(vec![n]),
                }
            }
            let answer = serde_json::json!({ "groups": groups }).to_string();
            Box::pin(async move { Ok(answer) })
        },
    )
}

#[tokio::test]
async fn a_mention_joins_no_record_outside_its_own_block() {
    // "Lewis" and "Hume" are each two people's surnames here, so a bare one is
    // the model's question; the document naming both is shown all four
    // records, and the model puts Hume with David Lewis. Hume's block holds
    // only the Humes: the join is refused and Hume opens a record of its own.
    let firsts = [
        ("a", "David Lewis"),
        ("b", "Clarence Lewis"),
        ("c", "David Hume"),
        ("d", "Joseph Hume"),
    ];
    let mut all: Vec<Statement> = firsts
        .iter()
        .map(|(d, n)| statement(d, &format!("{n} argued."), &[n]))
        .collect();
    let body = "Lewis and Hume argued.";
    let mut lewis = statement("e", body, &["Lewis"]);
    (lewis.start, lewis.end) = (0, 5);
    let mut hume = statement("e", body, &["Hume"]);
    hume.id = "e/s1".into();
    (hume.start, hume.end) = (10, 14);
    all.push(lewis);
    all.push(hume);
    let mut resolver = Resolver::default()
        .folding_names()
        .with_names(NameIndex::of(all.iter()))
        .with_blocks(super::super::blocks::BlockIndex::of(all.iter()));
    let never = never();
    let mut record_of: Vec<Option<String>> = Vec::new();
    for (k, (d, n)) in firsts.iter().enumerate() {
        let b = format!("{n} argued.");
        let r = resolver
            .resolve_document(
                &criterion(),
                Document {
                    id: d,
                    title: None,
                    body: &b,
                    stamps: &[],
                },
                std::slice::from_ref(&all[k]),
                &[],
                Answerer::Cards(&never),
            )
            .await;
        record_of.push(r.outcomes[0].outcome.record().map(str::to_string));
    }
    let model = joining("Hume", "David Lewis");
    let r = resolver
        .resolve_document(
            &criterion(),
            Document {
                id: "e",
                title: None,
                body,
                stamps: &[],
            },
            &all[4..],
            &[],
            Answerer::Cards(&model),
        )
        .await;
    let hume_record = r.outcomes[1].outcome.record().map(str::to_string);
    assert_ne!(
        hume_record, record_of[0],
        "Hume joined David Lewis: {:?}",
        r.outcomes[1].outcome
    );
    assert_eq!(
        r.outcomes[1].outcome.label(),
        "opened",
        "{:?}",
        r.outcomes[1].outcome
    );
}

#[tokio::test]
async fn a_name_is_shown_no_record_of_its_surname_with_another_first_initial() {
    // "Lewis" is two people's surname here. "Peter Lewis" is shown neither
    // David's nor Clarence's record, so the model cannot put him with David:
    // he opens his own. "D. Lewis" is still shown David's record and may join.
    let firsts = [("a", "David Lewis"), ("b", "Clarence Lewis")];
    let mut all: Vec<Statement> = firsts
        .iter()
        .map(|(d, n)| statement(d, &format!("{n} argued."), &[n]))
        .collect();
    all.push(statement("e", "Peter Lewis argued.", &["Peter Lewis"]));
    all.push(statement("f", "D. Lewis argued.", &["D. Lewis"]));
    let mut resolver = Resolver::default()
        .folding_names()
        .with_names(NameIndex::of(all.iter()))
        .with_blocks(super::super::blocks::BlockIndex::of(all.iter()));
    let never = never();
    let mut record_of: Vec<Option<String>> = Vec::new();
    for (k, (d, n)) in firsts.iter().enumerate() {
        let b = format!("{n} argued.");
        let r = resolver
            .resolve_document(
                &criterion(),
                Document {
                    id: d,
                    title: None,
                    body: &b,
                    stamps: &[],
                },
                std::slice::from_ref(&all[k]),
                &[],
                Answerer::Cards(&never),
            )
            .await;
        record_of.push(r.outcomes[0].outcome.record().map(str::to_string));
    }
    let model = joining("Peter Lewis", "David Lewis");
    let r = resolver
        .resolve_document(
            &criterion(),
            Document {
                id: "e",
                title: None,
                body: "Peter Lewis argued.",
                stamps: &[],
            },
            &all[2..3],
            &[],
            Answerer::Cards(&model),
        )
        .await;
    let peter = r.outcomes[0].outcome.record().map(str::to_string);
    assert_ne!(
        peter, record_of[0],
        "Peter Lewis joined David Lewis: {:?}",
        r.outcomes[0].outcome
    );
    assert_eq!(
        r.outcomes[0].outcome.label(),
        "opened",
        "{:?}",
        r.outcomes[0].outcome
    );
    let model = joining("D. Lewis", "David Lewis");
    let r = resolver
        .resolve_document(
            &criterion(),
            Document {
                id: "f",
                title: None,
                body: "D. Lewis argued.",
                stamps: &[],
            },
            &all[3..4],
            &[],
            Answerer::Cards(&model),
        )
        .await;
    assert_eq!(
        r.outcomes[0].outcome.record().map(str::to_string),
        record_of[0],
        "D. Lewis did not join David Lewis: {:?}",
        r.outcomes[0].outcome
    );
}

#[tokio::test]
async fn a_surname_one_given_initial_mostly_bears_is_that_ones_key() {
    // Immanuel Kant nine times, Anna Kant once: a bare "Kant" joins Immanuel
    // by key, and Anna is never joined to him by the surname.
    let mut docs: Vec<(String, Vec<&str>)> = (0..9)
        .map(|i| (format!("i{i}"), vec!["Immanuel Kant"]))
        .collect();
    docs.push(("anna".into(), vec!["Anna Kant"]));
    docs.push(("bare".into(), vec!["Kant"]));
    let docs: Vec<(&str, &[&str])> = docs
        .iter()
        .map(|(d, n)| (d.as_str(), n.as_slice()))
        .collect();
    let r = resolve(&docs).await;
    assert_eq!(r[10].0, "key", "a bare Kant is Immanuel's key: {r:?}");
    assert_eq!(r[10].1, r[0].1);
    assert_ne!(r[9].1, r[0].1, "Anna Kant joined Immanuel: {r:?}");
}

#[test]
fn a_surname_no_initial_mostly_bears_stays_ambiguous() {
    let s = |names: &[&str]| statement("x", "x", names);
    let lewis = [
        s(&["David Lewis"]),
        s(&["David Lewis"]),
        s(&["David Lewis"]),
        s(&["C. I. Lewis"]),
    ];
    assert!(NameIndex::of(lewis.iter()).is_ambiguous("lewis"));
}

#[tokio::test]
async fn names_spelled_with_and_without_diacritics_are_one_key() {
    let r = resolve(&[
        ("a", &["al-Fārābī"]),
        ("b", &["al-Farabi"]),
        ("c", &["Al-Farabi"]),
    ])
    .await;
    assert_eq!(r[1].0, "key", "{r:?}");
    assert_eq!(r[1].1, r[0].1);
    assert_eq!(r[2].1, r[0].1);
}
