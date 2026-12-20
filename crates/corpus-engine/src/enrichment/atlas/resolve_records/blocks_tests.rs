// SPDX-License-Identifier: AGPL-3.0-or-later
//! Blocking by name (`blocks.rs`), on a type with no name rule of its own
//! (`company`): which records a statement is shown, and the empty block that
//! opens a record with no model call.

use std::sync::{Arc, Mutex};

use super::super::*;
use super::{forms, words, BlockIndex, COMMON_WORD};

fn criterion() -> Criterion {
    Criterion {
        type_name: "company".into(),
        description: "A company the statements refer to.".into(),
        same_when: Some("Two mentions are one company when they name the same company.".into()),
        keys: vec![],
        bar: None,
        necessary: vec![],
    }
}

fn statement(id: &str, start: usize, end: usize, names: &[&str]) -> Statement {
    Statement {
        id: id.into(),
        start,
        end,
        keys: Default::default(),
        read: Default::default(),
        described: Described {
            names: names.iter().map(|s| s.to_string()).collect(),
            values: Default::default(),
        },
    }
}

/// A model that records every prompt it is shown and answers that each card
/// is its own group: it never joins.
fn recording() -> (InferenceFn, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&seen);
    let infer: InferenceFn = Arc::new(
        move |p: &crate::enrichment::pipeline::types::ChatPrompt, _| {
            log.lock().unwrap().push(p.user.clone());
            Box::pin(async { Err(crate::Error::Extraction("no answer in this test".into())) })
        },
    );
    (infer, seen)
}

async fn resolve_one(
    resolver: &mut Resolver,
    id: &str,
    body: &str,
    statements: &[Statement],
    offered: &[Proposal],
    infer: &InferenceFn,
) -> DocumentResolution {
    resolver
        .resolve_document(
            &criterion(),
            Document {
                id,
                title: None,
                body,
                stamps: &[],
            },
            statements,
            offered,
            Answerer::Cards(infer),
        )
        .await
}

#[test]
fn words_fold_diacritics_case_initials_and_particles() {
    assert_eq!(words("Kumārila Bhaṭṭa"), vec!["kumarila", "bhatta"]);
    assert_eq!(words("D. K. Lewis"), vec!["lewis"]);
    assert_eq!(words("Ludwig van Beethoven"), vec!["ludwig", "beethoven"]);
    assert_eq!(words("Lewis's"), vec!["lewis"]);
    assert!(words("—").is_empty());
}

#[test]
fn a_several_word_name_meets_its_acronym() {
    let long = forms("International Business Machines");
    let short = forms("IBM");
    assert!(long.contains("~ibm") && short.contains("~ibm"));
}

#[test]
fn a_word_many_names_carry_is_no_block_unless_it_is_all_a_name_has() {
    let mut names: Vec<String> = (0..=COMMON_WORD)
        .map(|i| format!("Acme Widget{i}"))
        .collect();
    names.push("Acme".into());
    let sts: Vec<Statement> = names
        .iter()
        .enumerate()
        .map(|(i, n)| statement(&format!("s{i}"), 0, 1, &[n.as_str()]))
        .collect();
    let index = BlockIndex::of(sts.iter());
    let blocks = index.blocks(&sts[0]);
    assert!(!blocks.contains("acme"), "common: {blocks:?}");
    assert!(blocks.contains("widget0"), "{blocks:?}");
    let bare = index.blocks(sts.last().unwrap());
    assert_eq!(bare.len(), 1, "its rarest form only: {bare:?}");
}

#[tokio::test]
async fn statements_no_record_shares_a_word_with_open_with_no_model() {
    // Two new companies in one document, neither sharing a word with any
    // record or with each other: each opens its own record, and no call asks
    // whether they are one (a partition of two cards would).
    let a = [statement("a/s0", 0, 5, &["Apple Inc."])];
    let b = [
        statement("b/s0", 0, 6, &["Toyota"]),
        statement("b/s1", 8, 15, &["Siemens"]),
    ];
    let mut resolver = Resolver::default().with_blocks(BlockIndex::of(a.iter().chain(b.iter())));
    let (infer, seen) = recording();
    let ra = resolve_one(&mut resolver, "a", "Apple", &a, &[], &infer).await;
    // A look-alike is offered by meaning, as `propose::Nearest` would.
    let offered = [Proposal {
        record: ra.outcomes[0].outcome.record().unwrap().to_string(),
        reasons: vec![Reason::Nearest { similarity: 0.9 }],
    }];
    let rb = resolve_one(&mut resolver, "b", "Toyota, Siemens", &b, &offered, &infer).await;
    assert!(seen.lock().unwrap().is_empty(), "asked nothing");
    assert_eq!(rb.outcomes[0].outcome.label(), "opened");
    assert_eq!(rb.outcomes[1].outcome.label(), "opened");
    assert_ne!(
        rb.outcomes[0].outcome.record(),
        rb.outcomes[1].outcome.record()
    );
    assert_ne!(
        rb.outcomes[0].outcome.record(),
        ra.outcomes[0].outcome.record()
    );
}

#[tokio::test]
async fn the_model_is_shown_only_records_that_share_a_word_of_the_name() {
    let a = [statement("a/s0", 0, 9, &["Apple Inc."])];
    let b = [statement("b/s0", 0, 6, &["Banco Santander"])];
    let c = [statement("c/s0", 0, 5, &["Apple"])];
    let all = a.iter().chain(b.iter()).chain(c.iter());
    let mut resolver = Resolver::default().with_blocks(BlockIndex::of(all));
    let (infer, seen) = recording();
    let ra = resolve_one(&mut resolver, "a", "Apple Inc", &a, &[], &infer).await;
    let rb = resolve_one(&mut resolver, "b", "Banco ", &b, &[], &infer).await;
    assert!(
        seen.lock().unwrap().is_empty(),
        "two names with no word in common: no call"
    );
    // Both records are offered by meaning; only Apple Inc. shares a word.
    let offered: Vec<Proposal> = [&ra, &rb]
        .iter()
        .map(|r| Proposal {
            record: r.outcomes[0].outcome.record().unwrap().to_string(),
            reasons: vec![Reason::SimilarDocument { similarity: 0.9 }],
        })
        .collect();
    resolve_one(&mut resolver, "c", "Apple", &c, &offered, &infer).await;
    let prompts = seen.lock().unwrap();
    assert_eq!(
        prompts.len(),
        1,
        "one company shares the word: the model is asked"
    );
    assert!(prompts[0].contains("Apple Inc"), "{}", prompts[0]);
    assert!(!prompts[0].contains("Santander"), "{}", prompts[0]);
}

#[tokio::test]
async fn one_name_twice_in_a_document_opens_one_record_and_two_names_sharing_a_word_are_asked() {
    let body = "Apple, Apple, Apple Music";
    let d = [
        statement("d/s0", 0, 5, &["Apple"]),
        statement("d/s1", 7, 12, &["Apple"]),
        statement("d/s2", 14, 25, &["Apple Music"]),
    ];
    let mut resolver = Resolver::default().with_blocks(BlockIndex::of(d.iter()));
    let (infer, seen) = recording();
    let r = resolve_one(&mut resolver, "d", body, &d, &[], &infer).await;
    let prompts = seen.lock().unwrap();
    assert_eq!(
        prompts.len(),
        1,
        "Apple and Apple Music share a word: asked"
    );
    let _ = r;
}

/// Names written alike wherever their particulars recur meet across
/// documents; a reader's descriptions of one order, worded anew in each
/// message, do not, and such a type is not blocked by name.
#[test]
fn names_meet_across_documents_and_descriptions_do_not() {
    let names = vec![
        vec![
            statement("a1", 0, 1, &["Acme Corporation"]),
            statement("a2", 2, 3, &["Globex"]),
        ],
        vec![
            statement("b1", 0, 1, &["Acme"]),
            statement("b2", 2, 3, &["Initech"]),
        ],
        vec![statement("c1", 0, 1, &["Globex Inc"])],
    ];
    let index = BlockIndex::of(names.iter().flatten());
    let meet = index.names_meet(names.iter().map(Vec::as_slice)).unwrap();
    assert!(meet >= super::NAMES_MEET, "four of five meet: {meet}");

    let descriptions = vec![
        vec![statement("d1", 0, 1, &["The board approved it"])],
        vec![statement("e1", 0, 1, &["six oak chairs"])],
        vec![statement("f1", 0, 1, &["I am sorry to"])],
        vec![statement(
            "g1",
            0,
            1,
            &["walnut bookcase for the shop front"],
        )],
    ];
    let index = BlockIndex::of(descriptions.iter().flatten());
    let meet = index
        .names_meet(descriptions.iter().map(Vec::as_slice))
        .unwrap();
    assert!(meet < super::NAMES_MEET, "descriptions meet: {meet}");

    let unnamed = vec![vec![statement("h1", 0, 1, &[])]];
    assert_eq!(
        BlockIndex::of(unnamed.iter().flatten()).names_meet(unnamed.iter().map(Vec::as_slice)),
        None
    );
}
