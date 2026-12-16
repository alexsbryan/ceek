// SPDX-License-Identifier: AGPL-3.0-or-later
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use oicp_client::zai::{Endpoint, Zai};
use serde_json::json;

use super::*;

/// The book around the passage, invented for these tests; it begins at
/// code point [`BOOK_AT`] of its book.
const BOOK: &str = "In the dry years the town drew its water from wells. \
When the river ran high it drew from the river. \
The wells were dug before the bridge was built.";
const BOOK_AT: u64 = 1000;
/// The step, invented; it begins at code point [`STEP_AT`] of the note.
const STEP: &str = "The town always drew its water from the river.";
const STEP_AT: u64 = 40;

/// Where `words` stand in `text`, which begins at `at`, as a range of code
/// points (the texts are ASCII).
fn range_in(text: &str, at: u64, words: &str) -> Range {
    let a = text.find(words).expect("the words are in the text") as u64;
    Range {
        start: at + a,
        end: at + a + words.len() as u64,
    }
}

/// A proposal over the invented step and book, of `relation` in its own
/// class, with `stance`.
fn proposal(relation: Relation, stance: Stance) -> Proposal {
    Proposal {
        step: STEP.into(),
        step_at: STEP_AT,
        claim: Claim {
            question: "Where did the town draw its water?".into(),
            claim: "Always from the river.".into(),
            qualifiers: vec!["always".into()],
        },
        frame: Frame {
            text: BOOK.into(),
            at: BOOK_AT,
            window: range_in(
                BOOK,
                BOOK_AT,
                "When the river ran high it drew from the river.",
            ),
        },
        class: Class::of(relation),
        relation,
        evidence: Evidence {
            step: range_in(STEP, STEP_AT, "drew its water from the river"),
            passage: range_in(BOOK, BOOK_AT, "it drew from the river"),
        },
        stance,
    }
}

/// What the fake endpoint gives a question.
#[derive(Clone)]
enum Canned {
    /// This JSON, in a fence.
    Json(Value),
    /// A refused call.
    Refused,
    /// Prose holding no JSON.
    Prose,
}

/// The calls the fake was asked: the model, and which question.
type Seen = Arc<Mutex<Vec<(String, &'static str)>>>;

/// An OpenAI-shaped chat endpoint on loopback answering the premise
/// check's prompt (its exact bytes, a retry's newlines aside) with
/// `premise` and the falsifier's with `falsifier`.
async fn fake(prompts: (String, String), premise: Canned, falsifier: Canned) -> (SocketAddr, Seen) {
    use axum::routing::post;
    let seen: Seen = Arc::default();
    let log = seen.clone();
    let route = post(move |axum::Json(body): axum::Json<Value>| {
        let (log, prompts) = (log.clone(), prompts.clone());
        let (premise, falsifier) = (premise.clone(), falsifier.clone());
        async move {
            let prompt = body["messages"]
                .as_array()
                .and_then(|m| m.last())
                .and_then(|m| m["content"].as_str())
                .unwrap_or_default()
                .trim_end()
                .to_string();
            let model = body["model"].as_str().unwrap_or_default().to_string();
            let (which, canned) = if prompt == prompts.0.trim_end() {
                ("premise", premise)
            } else if prompt == prompts.1.trim_end() {
                ("falsifier", falsifier)
            } else {
                ("unknown", Canned::Refused)
            };
            log.lock().unwrap().push((model, which));
            let content = match canned {
                Canned::Json(v) => format!("```json\n{v}\n```"),
                Canned::Prose => "I could not say.".to_string(),
                Canned::Refused => return Err(axum::http::StatusCode::BAD_REQUEST),
            };
            Ok(axum::Json(json!({
                "choices": [{"message": {"content": content}, "finish_reason": "stop"}],
                "usage": {"prompt_tokens": 1, "completion_tokens": 1},
            })))
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            axum::Router::new().route("/v1/chat/completions", route),
        )
        .await
        .unwrap();
    });
    (addr, seen)
}

/// `p` verified against the fake answering `premise` and `falsifier`:
/// the verification, its usage and the calls made.
async fn verified(p: &Proposal, premise: Canned, falsifier: Canned) -> (Verification, Usage, Seen) {
    let prompts = match (p.blind(), falsifier_prompt(p)) {
        (Ok(blind), Ok(f)) => (premise_prompt(&blind), f),
        (Ok(_) | Err(_), Ok(_) | Err(_)) => (String::new(), String::new()),
    };
    let (addr, seen) = fake(prompts, premise, falsifier).await;
    let store = tempfile::tempdir().unwrap();
    let zai = |model: &str| {
        let endpoint = Endpoint {
            url: format!("http://{addr}/v1/chat/completions"),
            model: model.into(),
            max_concurrency: 4,
            isaura: None,
        };
        Zai::at(
            endpoint,
            &store.path().join(format!("{model}.jsonl")),
            Some("k".into()),
        )
        .unwrap()
    };
    let (cheap, reader, second) = (zai("cheap"), zai("reader"), zai("second"));
    let models = Models {
        cheap: &cheap,
        reader: &reader,
        second: &second,
        in_flight: 1,
    };
    let (v, usage) = verify(&models, p).await;
    (v, usage, seen)
}

fn holds() -> Canned {
    Canned::Json(json!({"says": "yes", "same": "same"}))
}

fn cannot() -> Canned {
    Canned::Json(json!({"reason": "cannot", "words": ""}))
}

fn reason(reason: &str, words: &str) -> Canned {
    Canned::Json(json!({"reason": reason, "words": words}))
}

/// Both premises hold and the falsifier cannot: verified, each question
/// asked once, both on the second endpoint.
#[tokio::test]
async fn a_proposal_whose_premises_hold_and_that_is_not_falsified_is_verified() {
    let p = proposal(Relation::Supports, Stance::Author);
    let (v, usage, seen) = verified(&p, holds(), cannot()).await;
    assert_eq!(v.verdict, Verdict::Verified);
    assert_eq!(v.notes, Notes::default());
    let mut seen = seen.lock().unwrap().clone();
    seen.sort();
    assert_eq!(
        seen,
        [
            ("second".to_string(), "falsifier"),
            ("second".to_string(), "premise")
        ],
        "each question once, on the second endpoint"
    );
    assert_eq!(usage.calls, 2);
    assert!(
        v.premise.is_some() && v.falsifier.is_some(),
        "both replies kept"
    );
}

/// A reason with its words found in the frame (here in the book around the
/// passage) falsifies, its span in the book's code points.
#[tokio::test]
async fn a_falsification_with_located_words_is_falsified_with_its_span() {
    let p = proposal(Relation::Supports, Stance::Author);
    let words = "In the dry years the town drew its water from wells.";
    let (v, _, _) = verified(&p, holds(), reason("says_less", words)).await;
    assert_eq!(
        v.verdict,
        Verdict::Falsified {
            reason: Reason::SaysLess,
            span: range_in(BOOK, BOOK_AT, words),
        }
    );
    // Typography aside, as a quotation is found.
    let typed = "In the dry years the town drew its water  from\nwells.";
    let (v, _, _) = verified(&p, holds(), reason("opposite", typed)).await;
    assert_eq!(
        v.verdict,
        Verdict::Falsified {
            reason: Reason::Opposite,
            span: range_in(BOOK, BOOK_AT, words),
        }
    );
    assert_eq!(v.notes, Notes::default());
}

/// A premise the blind check refuses is named; a refusal settles the
/// verdict before a falsification does.
#[tokio::test]
async fn a_refused_premise_is_named() {
    let p = proposal(Relation::Nuances, Stance::Author);
    for (says, same, which) in [
        ("no", "same", Premise::Says),
        ("yes", "same_subject", Premise::SameThing),
        ("yes", "other", Premise::SameThing),
        ("no", "other", Premise::Both),
    ] {
        let premise = Canned::Json(json!({"says": says, "same": same}));
        let (v, _, _) = verified(&p, premise, cannot()).await;
        assert_eq!(
            v.verdict,
            Verdict::PremiseRefused { which },
            "{says} {same}"
        );
    }
    let refused = Canned::Json(json!({"says": "no", "same": "same"}));
    let (v, _, _) = verified(&p, refused, reason("off_point", "it drew from the river")).await;
    assert_eq!(
        v.verdict,
        Verdict::PremiseRefused {
            which: Premise::Says
        }
    );
}

/// A call that failed, or a reply in no closed term, is could not judge,
/// never verified, and lends no agreement.
#[tokio::test]
async fn a_failed_or_unparsed_call_could_not_judge_never_verified() {
    let p = proposal(Relation::Supports, Stance::Author);
    let cases = [
        (Canned::Refused, cannot(), Question::Premise, true),
        (holds(), Canned::Refused, Question::Falsifier, true),
        (Canned::Prose, cannot(), Question::Premise, true),
        (holds(), Canned::Prose, Question::Falsifier, true),
        (
            Canned::Json(json!({"says": "perhaps", "same": "same"})),
            cannot(),
            Question::Premise,
            false,
        ),
        (
            holds(),
            reason("elsewhere", "it drew from the river"),
            Question::Falsifier,
            false,
        ),
        (
            Canned::Json(json!({"same": "same"})),
            cannot(),
            Question::Premise,
            false,
        ),
    ];
    for (k, (premise, falsifier, question, failed)) in cases.into_iter().enumerate() {
        let (v, _, _) = verified(&p, premise, falsifier).await;
        let Verdict::CouldNotJudge { why } = &v.verdict else {
            panic!("case {k}: {:?}", v.verdict);
        };
        match why {
            Unjudged::Failed { question: q, .. } => {
                assert!(failed, "case {k}: {why:?}");
                assert_eq!(*q, question, "case {k}");
            }
            Unjudged::Unparsed { question: q } => {
                assert!(!failed, "case {k}: {why:?}");
                assert_eq!(*q, question, "case {k}");
            }
            Unjudged::Proposal(f) => panic!("case {k}: {f:?}"),
        }
        assert_eq!(agreement(&v.verdict), None, "case {k}");
    }
}

/// A reason whose words code cannot find in the frame is cannot falsify,
/// and counted: here the proposal is verified.
#[tokio::test]
async fn an_unlocated_falsification_is_cannot_falsify_and_counted() {
    let p = proposal(Relation::Supports, Stance::Author);
    let (v, _, _) = verified(
        &p,
        holds(),
        reason("opposite", "the town never used the river"),
    )
    .await;
    assert_eq!(v.verdict, Verdict::Verified);
    assert_eq!(
        v.notes,
        Notes {
            unlocated: 1,
            moot: 0
        }
    );
    assert_eq!(
        v.falsifier.as_ref().and_then(|f| f.get("reason")),
        Some(&json!("opposite")),
        "the unlocated reply is recorded"
    );
    let (v, _, _) = verified(&p, holds(), reason("off_point", "")).await;
    assert_eq!(v.verdict, Verdict::Verified, "no words at all");
    assert_eq!(v.notes.unlocated, 1);
}

/// "Reported, not held" falsifies only a view given as the author's; against
/// any other voice it is moot, cannot falsify, and counted.
#[tokio::test]
async fn reported_not_held_falsifies_only_the_authors_view() {
    let words = "it drew from the river";
    let author = proposal(Relation::Supports, Stance::Author);
    let (v, _, _) = verified(&author, holds(), reason("reported", words)).await;
    assert_eq!(
        v.verdict,
        Verdict::Falsified {
            reason: Reason::Reported,
            span: range_in(BOOK, BOOK_AT, words),
        }
    );
    for stance in [Stance::Reported, Stance::Rebutted, Stance::Character] {
        let p = proposal(Relation::Supports, stance);
        let (v, _, _) = verified(&p, holds(), reason("reported", words)).await;
        assert_eq!(v.verdict, Verdict::Verified, "{stance:?}");
        assert_eq!(
            v.notes,
            Notes {
                unlocated: 0,
                moot: 1
            },
            "{stance:?}"
        );
    }
}

/// A proposal that does not hold together is not put to the verifier.
#[tokio::test]
async fn a_proposal_that_does_not_hold_together_could_not_judge_and_asks_nothing() {
    let good = proposal(Relation::Supports, Stance::Author);
    let mut class = good.clone();
    class.class = Class::PushesBack;
    let mut step = good.clone();
    step.evidence.step = Range {
        start: STEP_AT - 1,
        end: STEP_AT + 3,
    };
    let mut window = good.clone();
    window.frame.window.end = BOOK_AT + BOOK.len() as u64 + 1;
    let mut passage = good.clone();
    passage.evidence.passage.end = passage.evidence.passage.start;
    for (p, fault) in [
        (class, Fault::Class),
        (step, Fault::StepWords),
        (window, Fault::Window),
        (passage, Fault::PassageWords),
    ] {
        let (v, usage, seen) = verified(&p, holds(), cannot()).await;
        assert_eq!(
            v.verdict,
            Verdict::CouldNotJudge {
                why: Unjudged::Proposal(fault)
            }
        );
        assert_eq!(usage.calls, 0, "{fault:?}");
        assert!(seen.lock().unwrap().is_empty(), "{fault:?}");
    }
}

/// Every relation, class and voice a proposal can carry, by its wire name
/// and as the falsifier is told it.
fn proposal_terms() -> Vec<String> {
    let mut terms: Vec<String> = [
        Relation::Supports,
        Relation::IsSource,
        Relation::Nuances,
        Relation::AnswersOtherwise,
        Relation::Contradicts,
    ]
    .iter()
    .map(|r| {
        serde_json::to_value(r)
            .unwrap()
            .as_str()
            .unwrap()
            .to_string()
    })
    .collect();
    terms.extend(["author", "reported", "rebutted", "character", "tests_edge"].map(String::from));
    terms.extend(["backs", "pushes_back", "pushes back"].map(String::from));
    let p = &*PROMPTS;
    terms.extend(
        [
            &p.class.backs,
            &p.class.pushes_back,
            &p.relation.supports,
            &p.relation.is_source,
            &p.relation.nuances,
            &p.relation.answers_otherwise,
            &p.relation.contradicts,
            &p.stance.author,
            &p.stance.reported,
            &p.stance.rebutted,
            &p.stance.character,
        ]
        .map(|s| s.to_string()),
    );
    terms
}

/// The premise check is blind to the proposal: its prompt's bytes are the
/// same whatever relation, class and voice the proposal carries, and name
/// none of them; the falsifier's, which sees the proposal, does.
#[test]
fn the_premise_prompt_holds_no_proposed_relation() {
    let relations = [
        Relation::Supports,
        Relation::IsSource,
        Relation::Nuances,
        Relation::AnswersOtherwise,
        Relation::Contradicts,
    ];
    let stances = [
        Stance::Author,
        Stance::Reported,
        Stance::Rebutted,
        Stance::Character,
    ];
    let base = proposal(Relation::Supports, Stance::Author);
    let rendered = premise_prompt(&base.blind().unwrap());
    // Not blind by showing nothing: the step, its evidence pair and the
    // marked passage are there.
    for shown in [
        STEP,
        "drew its water from the river",
        "it drew from the river",
        ">>>When the river ran high it drew from the river.<<<",
        "Where did the town draw its water?",
        "[\"always\"]",
    ] {
        assert!(rendered.contains(shown), "the prompt shows {shown:?}");
    }
    let terms = proposal_terms();
    for relation in relations {
        for stance in stances {
            for class in [Class::Backs, Class::PushesBack] {
                let mut p = proposal(relation, stance);
                p.class = class;
                let prompt = premise_prompt(&p.blind().unwrap());
                assert_eq!(
                    prompt.as_bytes(),
                    rendered.as_bytes(),
                    "{relation:?} {stance:?} {class:?}"
                );
                for term in &terms {
                    assert!(
                        !prompt.contains(term.as_str()),
                        "{relation:?} {stance:?} {class:?}: {term:?}"
                    );
                }
                let falsifier = falsifier_prompt(&p).unwrap();
                let told = [
                    &PROMPTS.relation.supports,
                    &PROMPTS.relation.is_source,
                    &PROMPTS.relation.nuances,
                    &PROMPTS.relation.answers_otherwise,
                    &PROMPTS.relation.contradicts,
                ];
                assert_eq!(
                    told.iter()
                        .filter(|g| falsifier.contains(g.as_str()))
                        .count(),
                    1,
                    "the falsifier is told the proposed relation: {relation:?}"
                );
            }
        }
    }
}

/// L24: only a verified proposal carries the second reading's agreement,
/// and it is the class.
#[test]
fn only_a_verified_proposal_carries_an_agreement_and_it_is_the_class() {
    let span = Range { start: 1, end: 2 };
    assert_eq!(agreement(&Verdict::Verified), Some(Agreement::Class));
    for v in [
        Verdict::Falsified {
            reason: Reason::OffPoint,
            span,
        },
        Verdict::PremiseRefused {
            which: Premise::SameThing,
        },
        Verdict::CouldNotJudge {
            why: Unjudged::Failed {
                question: Question::Falsifier,
                error: "refused".into(),
            },
        },
    ] {
        assert_eq!(agreement(&v), None, "{v:?}");
    }
}

/// PL3: the consulter's rev, with the verifier joined, changes with the
/// verifier's prompts and with each constant its calls depend on, and is
/// not consult's own.
#[test]
fn the_revision_changes_with_the_verifier_prompts() {
    let consult_own =
        super::super::revision(super::super::PROMPTS_JSON.as_bytes(), super::super::READING);
    let base = revision();
    assert_eq!(base.len(), 12, "{base}");
    assert_ne!(base, consult_own, "the verifier's prompts join the rev");
    assert_eq!(revision(), base, "the same inputs, the same rev");
    let prompts = PROMPTS_JSON.as_bytes();
    let mut edited = prompts.to_vec();
    edited[prompts.len() / 2] ^= 1;
    assert_ne!(revision_joined(&edited, VERIFYING), base, "a prompt's byte");
    for k in 0..VERIFYING.len() {
        let mut changed = VERIFYING.to_vec();
        changed[k].1 += 1;
        assert_ne!(
            revision_joined(prompts, &changed),
            base,
            "{}",
            VERIFYING[k].0
        );
    }
}
