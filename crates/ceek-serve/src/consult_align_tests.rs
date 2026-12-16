// SPDX-License-Identifier: AGPL-3.0-or-later
use serde_json::json;

use super::super::extract::tests::{
    always, asker, book, fake, models, refusing, window, zai, Answer,
};
use super::super::extract::{Condition, ConditionKind, Dropped, Statement, Voice};
use super::super::locate;
use super::*;

/// A made-up step, standing 10 code points into its document.
const STEP: &str = "The mill stopped \u{201c}because the river fell\u{201d} in the dry years.";
const AT: usize = 10;

fn step() -> Step {
    Step {
        range: (AT, AT + STEP.chars().count()),
        heading: "Mills".into(),
        text: STEP.into(),
        at: AT,
    }
}

fn annotation(claim: &str) -> StepAnnotation {
    StepAnnotation {
        question: "Why did the mill stop?".into(),
        claim: claim.into(),
        qualifiers: vec!["because".into()],
        names: Vec::new(),
    }
}

/// Where `words` stand in `chars[span]`, as a range.
fn at(chars: &[char], span: (usize, usize), words: &str) -> Range {
    let (a, b) = locate(chars, span, words).expect("the test's words are in the text");
    Range {
        start: a as u64,
        end: b as u64,
    }
}

/// A claim of `frame` with one statement per voice, each anchored in the
/// window, the first with a condition the step leaves out.
fn claim(frame: &Frame<'_>, voices: &[Voice]) -> PassageClaim {
    let (book, w) = (frame.book(), frame.window());
    let anchors = [
        "the river fell below the old mill",
        "the millers moved upstream",
        "the mill had never turned at all",
        "the records do not bear out",
        "In the dry years",
    ];
    PassageClaim {
        frame: frame.key(),
        rev: super::super::extract::passage_rev(),
        statements: voices
            .iter()
            .zip(anchors)
            .map(|(&voice, anchor)| Statement {
                says: format!("The passage says {anchor}."),
                anchor: at(book, w, anchor),
                conditions: Vec::new(),
                voice,
                cue: None,
            })
            .collect(),
        dropped: Dropped::default(),
    }
}

/// The step's claim aligned with `claim` against a fake answering
/// `answer`: what the stage gave, and the prompts it asked.
async fn aligned_with(
    answer: Answer,
    annotation: &StepAnnotation,
    claim: impl Fn(&Frame<'_>) -> PassageClaim,
) -> (Result<Aligned, String>, Vec<String>) {
    let (addr, seen) = fake(answer).await;
    let dir = tempfile::tempdir().unwrap();
    let zai = zai(addr, &dir.path().join("reader.jsonl"));
    let models = models(&zai);
    let book = book();
    let frame = Frame::new(&book, window());
    let claim = claim(&frame);
    let got = align(&asker(&models), annotation, &step(), &frame, &claim).await;
    let seen = seen.lock().unwrap().clone();
    (got, seen)
}

fn reply(nearest: &str, grade: &str, holds: &str, step_words: &str, passage_words: &str) -> Answer {
    always(
        &json!({"nearest": nearest, "grade": grade, "holds": holds,
                "step_words": step_words, "passage_words": passage_words})
        .to_string(),
    )
}

fn author(frame: &Frame<'_>) -> PassageClaim {
    claim(frame, &[Voice::Author, Voice::Reported])
}

#[tokio::test]
async fn a_meeting_carries_its_evidence_pair_found_verbatim() {
    let (got, seen) = aligned_with(
        reply(
            "p1",
            "same point",
            "same",
            "\"because the river fell\"",
            "the river fell below the old mill",
        ),
        &annotation("The mill stopped because the river fell."),
        author,
    )
    .await;
    let Ok(Aligned::Alignment(Alignment {
        nearest: 0,
        grade: Grade::SamePoint(meets),
    })) = got
    else {
        panic!("a same-point meeting with the first statement: {got:?}");
    };
    assert_eq!(meets.holds, Holds::Same);
    let chars: Vec<char> = STEP.chars().collect();
    let (a, b) = (
        meets.step_words.start as usize - AT,
        meets.step_words.end as usize - AT,
    );
    assert_eq!(
        chars[a..b].iter().collect::<String>(),
        "\u{201c}because the river fell\u{201d}",
        "the step's words, typography aside, in the document's code points"
    );
    let book = book();
    let frame = Frame::new(&book, window());
    assert_eq!(
        frame.words(meets.passage_words),
        "the river fell below the old mill"
    );
    assert_eq!(seen.len(), 1);
    assert!(
        seen[0].contains(&frame.shown()),
        "the stage is shown the frame"
    );
    assert!(
        seen[0].contains("The mill stopped because the river fell."),
        "and the step's claim"
    );
    assert!(
        seen[0].contains("p1 (author): The passage says the river fell below the old mill."),
        "and the passage's statements by id and voice"
    );
}

#[tokio::test]
async fn every_grade_is_read_and_only_a_meeting_needs_its_holds_and_words() {
    let ann = annotation("The mill stopped because the river fell.");
    let (got, _) = aligned_with(
        reply(
            "p2",
            "another side",
            "part",
            "in the dry years",
            "the millers moved upstream",
        ),
        &ann,
        author,
    )
    .await;
    assert!(
        matches!(
            got,
            Ok(Aligned::Alignment(Alignment {
                nearest: 1,
                grade: Grade::AnotherSide(Meets {
                    holds: Holds::Part,
                    ..
                })
            }))
        ),
        "{got:?}"
    );
    for (grade, wanted) in [
        ("same subject", Grade::SameSubject),
        ("unrelated", Grade::Unrelated),
    ] {
        let (got, _) = aligned_with(
            always(&json!({"nearest": "p2", "grade": grade}).to_string()),
            &ann,
            author,
        )
        .await;
        assert_eq!(
            got,
            Ok(Aligned::Alignment(Alignment {
                nearest: 1,
                grade: wanted
            })),
            "{grade}"
        );
    }
}

#[tokio::test]
async fn each_way_of_giving_no_alignment_is_an_abstain_with_its_reason() {
    let ann = annotation("The mill stopped because the river fell.");
    for (answer, wanted, why) in [
        (
            reply("none", "unrelated", "", "", ""),
            Abstain::NoStatementNear,
            "no statement near",
        ),
        (
            reply(
                "p1",
                "same point",
                "same",
                "because the river fell",
                "the ledger was full",
            ),
            Abstain::UnlocatedEvidence,
            "the passage's words stand after the window",
        ),
        (
            reply(
                "p1",
                "same point",
                "same",
                "the river rose",
                "the river fell below the old mill",
            ),
            Abstain::UnlocatedEvidence,
            "the step's words are not the step's",
        ),
        (
            reply(
                "p1",
                "another side",
                "part",
                "",
                "the river fell below the old mill",
            ),
            Abstain::UnlocatedEvidence,
            "another side needs its words too",
        ),
        (
            always("The passage meets the step."),
            Abstain::Unparseable,
            "no JSON",
        ),
        (
            reply("p1", "close", "same", "", ""),
            Abstain::Unparseable,
            "a grade unknown",
        ),
        (
            reply("p9", "same point", "same", "", ""),
            Abstain::Unparseable,
            "no such statement",
        ),
        (
            reply(
                "p1",
                "same point",
                "",
                "because the river fell",
                "the river fell below the old mill",
            ),
            Abstain::Unparseable,
            "a meeting without its holds",
        ),
        (
            reply(
                "p1",
                "same point",
                "limits",
                "because the river fell",
                "the river fell below the old mill",
            ),
            Abstain::Unparseable,
            "the reserved holds is never read from a reply",
        ),
    ] {
        let (got, _) = aligned_with(answer, &ann, author).await;
        assert_eq!(got, Ok(Aligned::Abstain(wanted)), "{why}");
    }
    let (got, seen) = aligned_with(refusing(), &ann, author).await;
    assert!(got.is_err(), "a failed call is no abstain: {got:?}");
    assert_eq!(seen.len(), 1);
}

#[tokio::test]
async fn nothing_asserted_on_either_side_makes_no_call() {
    let (got, seen) = aligned_with(
        reply(
            "p1",
            "same point",
            "same",
            "because the river fell",
            "the river fell below the old mill",
        ),
        &annotation("The mill stopped because the river fell."),
        |frame| claim(frame, &[]),
    )
    .await;
    assert_eq!(
        got,
        Ok(Aligned::Abstain(Abstain::NothingAsserted)),
        "the passage"
    );
    assert!(seen.is_empty());
    let (got, seen) = aligned_with(
        reply(
            "p1",
            "same point",
            "same",
            "because the river fell",
            "the river fell below the old mill",
        ),
        &annotation("  "),
        author,
    )
    .await;
    assert_eq!(
        got,
        Ok(Aligned::Abstain(Abstain::NothingAsserted)),
        "the step"
    );
    assert!(seen.is_empty());
}

fn meets(holds: Holds) -> Meets {
    Meets {
        holds,
        step_words: Range { start: 27, end: 49 },
        passage_words: Range {
            start: 70,
            end: 103,
        },
    }
}

const HOLDS: [Holds; 4] = [Holds::Same, Holds::Part, Holds::Opposite, Holds::Limits];
const VOICES: [Voice; 5] = [
    Voice::Author,
    Voice::Reported,
    Voice::Rebutted,
    Voice::Character,
    Voice::Paratext,
];

/// Every grade, with every holds where it carries one.
fn grades() -> Vec<Grade> {
    let mut out: Vec<Grade> = HOLDS.iter().map(|&h| Grade::SamePoint(meets(h))).collect();
    out.extend(HOLDS.iter().map(|&h| Grade::AnotherSide(meets(h))));
    out.extend([Grade::SameSubject, Grade::Unrelated]);
    out
}

#[test]
fn the_relation_is_derived_from_the_alignment_and_the_voice_by_the_table() {
    let book = book();
    let frame = Frame::new(&book, window());
    let claim = claim(&frame, &[Voice::Author]);
    let shown = |class, relation, scope| {
        Derived::Shown(Shown {
            class,
            relation,
            scope,
            stance: Stance::Author,
            statement: 0,
            step_words: meets(Holds::Same).step_words,
            passage_words: meets(Holds::Same).passage_words,
        })
    };
    for (holds, wanted) in [
        (
            Holds::Same,
            shown(Class::Backs, Relation::Supports, Scope::Step),
        ),
        (
            Holds::Part,
            shown(Class::Backs, Relation::Supports, Scope::StepWords),
        ),
        (
            Holds::Opposite,
            shown(Class::PushesBack, Relation::Contradicts, Scope::Step),
        ),
        (Holds::Limits, Derived::NotShown(Unshown::NuanceUndecided)),
    ] {
        let a = Alignment {
            nearest: 0,
            grade: Grade::SamePoint(meets(holds)),
        };
        assert_eq!(derive(&a, &claim), wanted, "same point, {holds:?}");
        let a = Alignment {
            nearest: 0,
            grade: Grade::AnotherSide(meets(holds)),
        };
        assert_eq!(
            derive(&a, &claim),
            Derived::NotShown(Unshown::AnotherSide),
            "another side, {holds:?}"
        );
    }
    for (grade, why) in [
        (Grade::SameSubject, Unshown::SameSubject),
        (Grade::Unrelated, Unshown::Unrelated),
    ] {
        let a = Alignment { nearest: 0, grade };
        assert_eq!(derive(&a, &claim), Derived::NotShown(why));
    }
    let a = Alignment {
        nearest: 1,
        grade: Grade::SamePoint(meets(Holds::Same)),
    };
    assert_eq!(
        derive(&a, &claim),
        Derived::NotShown(Unshown::NoSuchStatement)
    );
}

#[test]
fn the_voice_gives_the_stance_and_paratext_is_not_shown() {
    let book = book();
    let frame = Frame::new(&book, window());
    let claim = claim(&frame, &VOICES);
    for (k, wanted) in [
        Some(Stance::Author),
        Some(Stance::Reported),
        Some(Stance::Rebutted),
        Some(Stance::Character),
        None,
    ]
    .into_iter()
    .enumerate()
    {
        let a = Alignment {
            nearest: k,
            grade: Grade::SamePoint(meets(Holds::Same)),
        };
        let got = derive(&a, &claim);
        match wanted {
            Some(stance) => assert!(
                matches!(got, Derived::Shown(Shown { stance: s, statement, relation: Relation::Supports, .. }) if s == stance && statement == k),
                "{:?}: {got:?}",
                VOICES[k]
            ),
            None => assert_eq!(got, Derived::NotShown(Unshown::Paratext)),
        }
    }
}

/// CONVERGENCE §1's dead end: a passage condition the step leaves out is
/// never a nuance. Every row of the table derives the same with every
/// statement carrying conditions as with none, and none is a nuance.
#[test]
fn a_passage_condition_never_yields_nuance() {
    let book = book();
    let frame = Frame::new(&book, window());
    let bare = claim(&frame, &VOICES);
    let mut conditioned = bare.clone();
    let condition = |words| Condition {
        at: at(&book, frame.around(), words),
        kind: ConditionKind::Exception,
        words: words.to_string(),
    };
    for s in &mut conditioned.statements {
        s.conditions = vec![
            condition("In the dry years"),
            condition("in a single ledger"),
            condition("which the records do not bear out"),
        ];
    }
    let mut rows = 0;
    for grade in grades() {
        for nearest in 0..VOICES.len() {
            let a = Alignment { nearest, grade };
            let got = derive(&a, &conditioned);
            assert_eq!(got, derive(&a, &bare), "{a:?}");
            assert!(
                !matches!(
                    got,
                    Derived::Shown(Shown {
                        relation: Relation::Nuances,
                        ..
                    })
                ),
                "{a:?}: {got:?}"
            );
            rows += 1;
        }
    }
    assert_eq!(rows, 50);
}

#[test]
fn an_alignment_reads_back_as_it_was_written() {
    let aligned = Aligned::Alignment(Alignment {
        nearest: 2,
        grade: Grade::SamePoint(meets(Holds::Part)),
    });
    let text = serde_json::to_string(&aligned).unwrap();
    assert_eq!(
        text,
        r#"{"alignment":{"nearest":2,"grade":"same_point","holds":"part","step_words":{"start":27,"end":49},"passage_words":{"start":70,"end":103}}}"#
    );
    assert_eq!(serde_json::from_str::<Aligned>(&text).unwrap(), aligned);
    let abstain = Aligned::Abstain(Abstain::UnlocatedEvidence);
    let text = serde_json::to_string(&abstain).unwrap();
    assert_eq!(text, r#"{"abstain":"unlocated_evidence"}"#);
    assert_eq!(serde_json::from_str::<Aligned>(&text).unwrap(), abstain);
    let unrelated = Aligned::Alignment(Alignment {
        nearest: 0,
        grade: Grade::Unrelated,
    });
    let text = serde_json::to_string(&unrelated).unwrap();
    assert_eq!(text, r#"{"alignment":{"nearest":0,"grade":"unrelated"}}"#);
    assert_eq!(serde_json::from_str::<Aligned>(&text).unwrap(), unrelated);
}
