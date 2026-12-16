// SPDX-License-Identifier: AGPL-3.0-or-later
//! The fact graph's stages, each alone (zoracite c12-stages-skeleton): the
//! compatibility table and its shared fixture, the binary bearing's rule,
//! the voice, the evidence, the keep, and the graph's revs. The graph end to end is in
//! `consult::graph_tests` (over fakes, its section stages replayed) and the
//! e2e harness (its adapters over a fake endpoint).
use super::*;
use crate::consult::extract::{Condition, Dropped};
use serde_json::json;

// ------------------------------------------------------ the table, T11

/// Where the shared fixture of facts and their compatibility relation is
/// kept: beside the wire's types, for zoracite's projection to be held to
/// the same rows.
const FIXTURE: &str = include_str!("../../oicp-types/fixtures/consult_facts_labels.json");

fn facts(bearing: wire::Bearing, holding: Option<wire::Holding>, voice: wire::Voice) -> Facts {
    let paired = matches!(
        bearing,
        wire::Bearing::SamePoint | wire::Bearing::AnotherSide
    );
    Facts {
        bearing,
        holding,
        evidence: paired.then_some(EvidencePair {
            step: Range { start: 3, end: 9 },
            passage: Range {
                start: 94,
                end: 121,
            },
        }),
        limit: None,
        voice,
        source: None,
        verified: None,
        p_right: None,
    }
}

/// The fixture's rows: every bearing and holding the wire allows in every
/// voice, then each of the table's other inputs moved one at a time on the
/// rows that show, and the order in which the table reads them.
fn rows() -> Vec<Facts> {
    use wire::{Bearing as B, Holding as H, Voice as V};
    let holdings = [H::Fully, H::Part, H::Negation, H::OtherAnswer];
    let mut bearings = vec![
        (B::Unrelated, None),
        (B::SameSubject, None),
        (B::NotSamePoint, None),
    ];
    for b in [B::AnotherSide, B::SamePoint] {
        bearings.extend(holdings.iter().map(|&h| (b, Some(h))));
    }
    let voices = [
        V::Author,
        V::Reported,
        V::Rebutted,
        V::Character,
        V::Paratext,
    ];
    let mut out = Vec::new();
    for &(b, h) in &bearings {
        for &v in &voices {
            out.push(facts(b, h, v));
        }
    }
    let fully = facts(B::SamePoint, Some(H::Fully), V::Author);
    let negation = facts(B::SamePoint, Some(H::Negation), V::Author);
    let span = Range { start: 96, end: 99 };
    let checks = [
        Verified::Confirmed,
        Verified::Disagreed,
        Verified::Falsified { span },
        Verified::CouldNotJudge,
    ];
    for base in [&fully, &negation] {
        for v in checks {
            out.push(Facts {
                verified: Some(v),
                ..base.clone()
            });
        }
    }
    for source in [Some(true), Some(false)] {
        out.push(Facts {
            source,
            ..fully.clone()
        });
        out.push(Facts {
            source,
            limit: Some(span),
            ..fully.clone()
        });
    }
    out.push(Facts {
        limit: Some(span),
        ..fully.clone()
    });
    out.push(Facts {
        evidence: None,
        ..negation.clone()
    });
    out.push(Facts {
        source: Some(true),
        ..facts(B::SamePoint, Some(H::Fully), V::Reported)
    });
    out.push(Facts {
        verified: Some(Verified::Falsified { span }),
        ..facts(B::SamePoint, Some(H::Fully), V::Paratext)
    });
    out.push(Facts {
        p_right: Some(Prob {
            p: 0.9,
            calibration: wire::CalibrationRef {
                consulter_rev: "0123456789ab".into(),
                truth_rev: Some("ba9876543210".into()),
                fit_set: "a fit".into(),
                judge: "a judge".into(),
            },
        }),
        ..fully.clone()
    });
    out
}

/// A row as the fixture writes it: the facts, and the relation the table
/// gives them (`null`: none).
fn written(facts: &Facts) -> serde_json::Value {
    json!({"facts": facts, "relation": relation_of(facts)})
}

fn fixture_text() -> String {
    let rows: Vec<String> = rows()
        .iter()
        .map(|f| serde_json::to_string(&written(f)).unwrap())
        .collect();
    format!(
        "{{\"table\": {TABLE}, \"rows\": [\n{}\n]}}\n",
        rows.join(",\n")
    )
}

/// The fixture is what the table says, row for row: re-written only on
/// purpose, by `write_the_compatibility_fixture`, so a change of the table
/// shows in the fixture's diff and zoracite's test reads it.
#[test]
fn the_shared_fixture_is_the_compatibility_tables() {
    assert_eq!(FIXTURE, fixture_text(), "the fixture is the table's");
    let read: serde_json::Value = serde_json::from_str(FIXTURE).unwrap();
    assert_eq!(read["table"], TABLE);
    let rows = read["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 72);
    let mut seen = std::collections::BTreeSet::new();
    for row in rows {
        let facts: Facts = serde_json::from_value(row["facts"].clone()).unwrap();
        assert_eq!(row, &written(&facts));
        seen.insert(row["relation"].to_string());
    }
    assert_eq!(
        seen.into_iter().collect::<Vec<_>>(),
        ["\"contradicts\"", "\"supports\"", "null"],
        "two relations, and none"
    );
}

#[test]
#[ignore = "re-writes the shared fixture: a change of the table, made on purpose"]
fn write_the_compatibility_fixture() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../oicp-types/fixtures/consult_facts_labels.json");
    std::fs::write(path, fixture_text()).unwrap();
}

/// S7 reads only what is upstream of it (S5's bearing, holding and limit,
/// S4's voice): never S6's words, S8's source or S12's check, so the
/// relation is the same whatever they are, and it is never `is_source`.
#[test]
fn the_compatibility_table_reads_s5_and_the_voice_only() {
    use wire::{Bearing as B, Holding as H, Voice as V};
    let fully = facts(B::SamePoint, Some(H::Fully), V::Author);
    assert_eq!(relation_of(&fully), Some(Relation::Supports));
    let span = Range { start: 1, end: 2 };
    for moved in [
        Facts {
            source: Some(true),
            ..fully.clone()
        },
        Facts {
            evidence: None,
            ..fully.clone()
        },
        Facts {
            verified: Some(Verified::Falsified { span }),
            ..fully.clone()
        },
        Facts {
            verified: Some(Verified::Disagreed),
            ..fully.clone()
        },
    ] {
        assert_eq!(relation_of(&moved), Some(Relation::Supports), "{moved:?}");
    }
    assert_eq!(
        relation_of(&Facts {
            limit: Some(span),
            ..fully.clone()
        }),
        None,
        "a limit the step leaves out backs less than it says (L27)"
    );
    for voice in [V::Reported, V::Rebutted, V::Character, V::Paratext] {
        assert_eq!(
            relation_of(&facts(B::SamePoint, Some(H::Fully), voice)),
            None
        );
    }
    assert_eq!(
        relation_of(&facts(B::SamePoint, Some(H::Negation), V::Author)),
        Some(Relation::Contradicts)
    );
    for (b, h) in [
        (B::SamePoint, Some(H::Part)),
        (B::SamePoint, Some(H::OtherAnswer)),
        (B::SamePoint, None),
        (B::AnotherSide, Some(H::OtherAnswer)),
        (B::NotSamePoint, None),
        (B::SameSubject, None),
        (B::Unrelated, None),
    ] {
        assert_eq!(relation_of(&facts(b, h, V::Author)), None, "{b:?} {h:?}");
    }
    let bore = Bore {
        bearing: B::SamePoint,
        holding: Some(H::Negation),
        paired: None,
        score: None,
    };
    assert_eq!(
        Compatibility::Table3.run(&bore, V::Author),
        Some(Relation::Contradicts),
        "the stage is the table over S5's output and S4's voice"
    );
}

// ------------------------------------------------------- the sides

fn step() -> Step {
    let text = "The tide tables were wrong only at the turn of the tide.";
    Step {
        range: (10, 10 + text.chars().count()),
        heading: "H".into(),
        text: text.into(),
        at: 10,
    }
}

const BOOK: &str = "Before it all. The tables were wrong at the turn, the master said. The gulls flew. After it all.";

fn book() -> Vec<char> {
    BOOK.chars().collect()
}

/// The window: the second and third sentences.
fn window() -> At {
    let a = BOOK.find("The tables").unwrap();
    let b = BOOK.find(" After").unwrap();
    (a, b)
}

fn reading(step: &Step) -> StepReading {
    let anchor = in_step(step, "The tide tables were wrong").unwrap();
    let only = in_step(step, "only").unwrap();
    StepReading {
        question: "Why?".into(),
        answer: "The tables.".into(),
        statements: vec![
            StepStatement {
                says: "The tide tables were wrong.".into(),
                anchor,
                qualifiers: vec![Qualifier {
                    at: only,
                    kind: Some(ConditionKind::Scope),
                    words: "only".into(),
                }],
            },
            StepStatement {
                says: "It was at the turn.".into(),
                anchor: in_step(step, "at the turn of the tide").unwrap(),
                qualifiers: vec![],
            },
        ],
        dropped: 0,
    }
}

fn claim(frame: &Frame<'_>, voices: &[Voice]) -> PassageClaim {
    let words = ["The tables were wrong at the turn", "The gulls flew"];
    PassageClaim {
        frame: frame.key(),
        rev: passage_rev(),
        statements: voices
            .iter()
            .zip(words)
            .map(|(&voice, w)| {
                let a = BOOK.find(w).unwrap();
                Statement {
                    says: w.into(),
                    anchor: range_of((a, a + w.chars().count())),
                    conditions: vec![Condition {
                        at: range_of((a, a + 3)),
                        kind: ConditionKind::Time,
                        words: w[..3].into(),
                    }],
                    voice,
                    cue: None,
                }
            })
            .collect(),
        dropped: Dropped::default(),
    }
}

fn bore_of(reply: serde_json::Value) -> Option<Bore> {
    let (step, book) = (step(), book());
    let frame = Frame::new(&book, window());
    let reading = reading(&step);
    let claim = claim(&frame, &[Voice::Author, Voice::Character]);
    let sides = Sides {
        step: &step,
        reading: &reading,
        annotation: None,
        frame: &frame,
        claim: &claim,
    };
    binary(&reply, &sides)
}

fn row(
    step: &str,
    matched: &str,
    holds: &str,
    unsupported: serde_json::Value,
) -> serde_json::Value {
    json!({"step": step, "match": matched, "holds": holds, "left_out": ["p1.c1"], "unsupported": unsupported})
}

#[test]
fn the_binary_question_reads_the_same_point_from_its_rows() {
    use wire::{Bearing as B, Holding as H};
    let at = |reply| bore_of(reply).map(|b| (b.bearing, b.holding, b.paired.map(|p| p.statement)));
    // The opposite first, wherever it stands.
    assert_eq!(
        at(
            json!({"statements": [row("s1", "p1", "same", json!([])), row("s2", "p2", "opposite", json!([]))], "answers": "same"})
        ),
        Some((B::SamePoint, Some(H::Negation), Some(1)))
    );
    assert_eq!(
        at(json!({"statements": [row("s1", "p1", "same", json!([]))], "answers": "no"})),
        Some((B::SamePoint, Some(H::Fully), Some(0)))
    );
    // A qualifier the passage does not support makes it part; a left-out
    // condition never makes a nuance.
    assert_eq!(
        at(json!({"statements": [row("s1", "p1", "same", json!(["s1.q1"]))]})),
        Some((B::SamePoint, Some(H::Part), Some(0)))
    );
    assert_eq!(
        at(json!({"statements": [row("s1", "p1", "same", json!(["s2.q1", "s1.q9"]))]})),
        Some((B::SamePoint, Some(H::Fully), Some(0))),
        "only the row's own qualifiers count"
    );
    assert_eq!(
        at(
            json!({"statements": [row("s1", "p2", "same", json!([])), row("s2", "p1", "part", json!([]))]})
        ),
        Some((B::SamePoint, Some(H::Part), Some(0))),
        "one part, and it backs no more than that"
    );
    assert_eq!(
        at(json!({"statements": [row("s1", "none", "same", json!([]))], "answers": "other"})),
        Some((B::AnotherSide, Some(H::OtherAnswer), None))
    );
    assert_eq!(
        at(json!({"statements": [], "answers": "same"})),
        Some((B::NotSamePoint, None, None)),
        "no row matched: the coarse value, never a guessed same subject"
    );
    // Ids outside either side's statements, or a holds outside the closed
    // terms, are no row.
    assert_eq!(
        at(
            json!({"statements": [row("s3", "p1", "same", json!([])), row("s1", "p3", "same", json!([])), row("s1", "p1", "most", json!([]))]})
        ),
        Some((B::NotSamePoint, None, None))
    );
    assert_eq!(
        at(json!({"answers": "same"})),
        None,
        "no rows: no reply in its shape"
    );
    assert_eq!(at(json!({"statements": "s1"})), None);

    let b = bore_of(json!({"statements": [row("s2", "p1", "same", json!([]))]})).unwrap();
    let (step, _) = (step(), ());
    let p = b.paired.unwrap();
    assert_eq!(p.step, in_step(&step, "at the turn of the tide").unwrap());
    let a = BOOK.find("The tables").unwrap();
    assert_eq!(
        p.passage,
        (a, a + "The tables were wrong at the turn".len())
    );
    assert_eq!(b.score, None, "the binary question gives no score");
}

/// The whole question's sides: the binary question's, two statements a
/// side.
fn whole_sides<R>(f: impl FnOnce(&Sides<'_>) -> R) -> R {
    let (step, book) = (step(), book());
    let frame = Frame::new(&book, window());
    let reading = reading(&step);
    let claim = claim(&frame, &[Voice::Author, Voice::Character]);
    let sides = Sides {
        step: &step,
        reading: &reading,
        annotation: None,
        frame: &frame,
        claim: &claim,
    };
    f(&sides)
}

/// The whole adapter's pairs are the rows the binary rule reads, each once,
/// their own holdings dropped; its holding is the whole question's answer,
/// never composed from the rows; its paired statements are the pair it
/// names, or the first.
#[test]
fn the_whole_question_reads_the_whole_steps_holding_with_the_pairs_its_evidence() {
    use wire::{Bearing as B, Holding as H};
    whole_sides(|sides| {
        let reply = json!({"statements": [
            row("s1", "p1", "part", json!([])),
            row("s2", "p2", "same", json!(["s2.q1"])),
            row("s1", "p1", "same", json!([])),
            row("s3", "p1", "same", json!([])),
            row("s1", "p2", "most", json!([])),
            row("s2", "none", "same", json!([])),
        ], "answers": "no"});
        let got = pairs(&reply, sides);
        assert_eq!(
            got,
            [
                Pair {
                    step: 0,
                    passage: 0
                },
                Pair {
                    step: 1,
                    passage: 1
                }
            ],
            "the rows binary reads, each pair once, in order"
        );
        assert_eq!(listed_pairs(&got), "e1: s1 and p1\ne2: s2 and p2");
        assert_eq!(
            binary(&reply, sides).map(|b| b.holding),
            Some(Some(H::Part)),
            "binary composes part from the rows"
        );
        let at = |answer| {
            whole_holding(&answer, &got, sides)
                .map(|b| (b.bearing, b.holding, b.paired.map(|p| p.statement)))
        };
        assert_eq!(
            at(json!({"holds": "whole", "pair": "e2"})),
            Some((B::SamePoint, Some(H::Fully), Some(1))),
            "the whole question's holding, not the rows'"
        );
        assert_eq!(
            at(json!({"holds": "part", "pair": "e1"})),
            Some((B::SamePoint, Some(H::Part), Some(0)))
        );
        assert_eq!(
            at(json!({"holds": "opposite", "pair": "e2"})),
            Some((B::SamePoint, Some(H::Negation), Some(1)))
        );
        for unnamed in [
            json!({"holds": "whole"}),
            json!({"holds": "whole", "pair": "e3"}),
            json!({"holds": "whole", "pair": "p2"}),
            json!({"holds": "whole", "pair": true}),
        ] {
            assert_eq!(
                at(unnamed.clone()),
                Some((B::SamePoint, Some(H::Fully), Some(0))),
                "a pair it does not name is the first: {unnamed}"
            );
        }
        for unread in [
            json!({"holds": "same", "pair": "e1"}),
            json!({"holds": "fully"}),
            json!({"pair": "e1"}),
            json!({"holds": 1}),
        ] {
            assert_eq!(at(unread.clone()), None, "no holds in its terms: {unread}");
        }
        let b = whole_holding(&json!({"holds": "whole", "pair": "e2"}), &got, sides).unwrap();
        let p = b.paired.unwrap();
        assert_eq!(p.step, sides.reading.statements[1].anchor);
        let a = BOOK.find("The gulls flew").unwrap();
        assert_eq!(p.passage, (a, a + "The gulls flew".len()));
        assert_eq!(b.score, None, "the whole question gives no score");
        assert!(
            pairs(&json!({"statements": [], "answers": "other"}), sides).is_empty(),
            "no row, no pair"
        );
    });
}

/// The whole adapter asks the binary question exactly as the binary
/// adapter asks it, so the two share its store key; its own question is
/// that one's sides and the pairs, listed under it.
#[test]
fn the_whole_adapter_asks_the_binary_question_as_binary_asks_it() {
    whole_sides(|sides| {
        let binary_prompt = fill(
            &PROMPTS.align,
            &[
                ("step", sides.step.text.as_str()),
                ("question", sides.reading.question.as_str()),
                ("answer", sides.reading.answer.as_str()),
                ("step_statements", &listed_step(sides.reading)),
                ("passage", &sides.frame.shown()),
                ("passage_statements", &align::listed(sides.claim)),
            ],
        );
        assert_eq!(asked(&PROMPTS.align, sides, None), binary_prompt);
        let pairs = [Pair {
            step: 1,
            passage: 0,
        }];
        let prompt = asked(WHOLE_PROMPT, sides, Some(&pairs));
        for key in [
            "pairs",
            "step",
            "question",
            "answer",
            "step_statements",
            "passage",
            "passage_statements",
        ] {
            assert!(
                WHOLE_PROMPT.contains(&format!("<<{key}>>"))
                    && !prompt.contains(&format!("<<{key}>>")),
                "{key} filled"
            );
        }
        assert!(prompt.ends_with("THE PAIRS:\ne1: s2 and p1\n"), "{prompt}");
        assert!(prompt.contains(&listed_step(sides.reading)));
        assert!(prompt.contains(&align::listed(sides.claim)));
        assert!(prompt.contains(&sides.frame.shown()));
    });
}

#[test]
fn the_voice_is_the_paired_statements_or_the_most_cautious_given() {
    let book = book();
    let frame = Frame::new(&book, window());
    let bore = |paired: Option<usize>| Bore {
        bearing: wire::Bearing::SamePoint,
        holding: Some(wire::Holding::Fully),
        paired: paired.map(|statement| Paired {
            statement,
            step: (0, 1),
            passage: (0, 1),
        }),
        score: None,
    };
    let c = claim(&frame, &[Voice::Author, Voice::Character]);
    assert_eq!(voice_of(&c, &bore(Some(0))), wire::Voice::Author);
    assert_eq!(voice_of(&c, &bore(Some(1))), wire::Voice::Character);
    assert_eq!(
        voice_of(&c, &bore(None)),
        wire::Voice::Character,
        "unpaired: no more than every statement claims"
    );
    let c = claim(&frame, &[Voice::Author, Voice::Author]);
    assert_eq!(voice_of(&c, &bore(None)), wire::Voice::Author);
    let c = claim(&frame, &[Voice::Reported, Voice::Rebutted]);
    assert_eq!(voice_of(&c, &bore(None)), wire::Voice::Rebutted);
}

#[test]
fn evidence_stands_only_inside_the_step_and_the_window() {
    let (step, book) = (step(), book());
    let frame = Frame::new(&book, window());
    let w = window();
    let inside = Paired {
        statement: 0,
        step: in_step(&step, "only").unwrap(),
        passage: (w.0, w.0 + 4),
    };
    let bore = |paired, bearing| Bore {
        bearing,
        holding: Some(wire::Holding::Fully),
        paired,
        score: None,
    };
    let got = Evidence::Pair.run(&bore(Some(inside), wire::Bearing::SamePoint), &step, &frame);
    assert_eq!(
        got.and_then(|l| l.evidence),
        Some(EvidencePair {
            step: range_of(inside.step),
            passage: range_of(inside.passage),
        })
    );
    assert_eq!(
        got.unwrap().limit,
        None,
        "no limit composed from conditions (T6)"
    );
    for out in [
        Paired {
            passage: (0, 4),
            ..inside
        },
        Paired {
            step: (0, 4),
            ..inside
        },
        Paired {
            passage: (w.0, w.0),
            ..inside
        },
    ] {
        let b = bore(Some(out), wire::Bearing::AnotherSide);
        assert_eq!(Evidence::Pair.run(&b, &step, &frame), None, "{out:?}");
    }
    for bearing in [
        wire::Bearing::NotSamePoint,
        wire::Bearing::AnotherSide,
        wire::Bearing::SamePoint,
    ] {
        assert_eq!(
            Evidence::Pair.run(&bore(None, bearing), &step, &frame),
            Some(Located {
                evidence: None,
                limit: None
            }),
            "an item with no pairing passes, no evidence: {bearing:?}"
        );
    }
}

// --------------------------------------------------------- the keep

fn item(p: usize, key: &str, holding: wire::Holding, p_right: Option<f64>) -> Item {
    Item {
        p,
        doc: "d".into(),
        window: (0, 1),
        key: key.into(),
        label: (0, key.into()),
        facts: Facts {
            p_right: p_right.map(|p| Prob {
                p,
                calibration: wire::CalibrationRef {
                    consulter_rev: String::new(),
                    truth_rev: None,
                    fit_set: String::new(),
                    judge: String::new(),
                },
            }),
            ..facts(wire::Bearing::SamePoint, Some(holding), wire::Voice::Author)
        },
        relation: None,
        held: None,
    }
}

#[test]
fn the_keep_orders_by_the_policy_then_p_right_then_the_content_hash() {
    use super::super::host::FactPattern;
    use wire::Holding as H;
    let items = || {
        vec![
            item(1, "e", H::Fully, None),
            item(2, "b", H::Negation, None),
            item(3, "d", H::Fully, Some(0.4)),
            item(4, "c", H::Negation, Some(0.9)),
            item(5, "a", H::Fully, None),
        ]
    };
    let ps = |xs: &[Item]| xs.iter().map(|x| x.p).collect::<Vec<_>>();
    let knobs = Knobs {
        keep: 3,
        ..Knobs::default()
    };
    let (kept, cut) = Keep::ByPolicy.run(items(), &knobs);
    assert_eq!(
        (ps(&kept), ps(&cut)),
        (vec![4, 3, 5], vec![2, 1]),
        "p_right, then the content hash, never the order read"
    );
    let mut reversed = items();
    reversed.reverse();
    assert_eq!(ps(&Keep::ByPolicy.run(reversed, &knobs).0), ps(&kept));
    let policy = |rows: Vec<FactPattern>| Knobs {
        keep: 3,
        verification_policy: rows,
        ..Knobs::default()
    };
    let negation = FactPattern {
        holding: Some(H::Negation),
        ..Default::default()
    };
    let (kept, cut) = Keep::ByPolicy.run(items(), &policy(vec![negation]));
    assert_eq!((ps(&kept), ps(&cut)), (vec![4, 2, 3], vec![5, 1]));
    let likely = FactPattern {
        p_right_at_least: Some(0.5),
        ..Default::default()
    };
    let (kept, _) = Keep::ByPolicy.run(items(), &policy(vec![likely, negation]));
    assert_eq!(ps(&kept), vec![4, 2, 3], "the first row a fact matches");
    let (kept, cut) = Keep::ByPolicy.run(items(), &Knobs::default());
    assert_eq!(
        (kept.len(), cut.len()),
        (5, 0),
        "within the budget, all kept"
    );
}

// --------------------------------------------------------- the revs

#[test]
fn every_facts_stage_has_its_rev_in_graph_order() {
    let k = Knobs::default();
    let revs = Ports::FIRST.revs(&k);
    let stages: Vec<&str> = revs.iter().map(|s| s.stage).collect();
    assert_eq!(
        stages,
        [
            "map",
            "queries",
            "retrieve",
            "screen",
            "step",
            "passage",
            "bearing",
            "evidence",
            "compatibility",
            "source",
            "calibrate",
            "keep",
            "verify"
        ]
    );
    let adapters: Vec<&str> = revs.iter().map(|s| s.adapter).collect();
    assert_eq!(
        adapters,
        [
            "legacy",
            "legacy",
            "legacy",
            "by_content",
            "statements",
            "extract",
            "binary",
            "pair",
            "table_3",
            "unknown",
            "uncalibrated",
            "by_policy_only",
            "second_reading"
        ]
    );
    let mut distinct: Vec<&str> = revs.iter().map(|s| s.rev.as_str()).collect();
    distinct.sort_unstable();
    distinct.dedup();
    assert_eq!(distinct.len(), revs.len(), "no two stages share a rev");
    // The section stages and S1 are the legacy profile's, rev for rev; S2
    // is keyed by content.
    let legacy = crate::consult::stages::Profile::Legacy.revs();
    assert_eq!(revs[..3], legacy[..3]);
    assert_ne!(revs[3], legacy[3]);

    // Every adapter, the fakes among them, is its own rev.
    let others = [
        rev_of(StepReader::MapClaim, &k),
        rev_of(StepReader::Fake, &k),
        rev_of(PassageReader::Fake(Voice::Author), &k),
        rev_of(Bearing::Graded, &k),
        rev_of(Bearing::Whole, &k),
        rev_of(Bearing::Fake(wire::Bearing::SamePoint, None), &k),
        rev_of(Source::Fake(true), &k),
        rev_of(Calibrate::Fake(80), &k),
        rev_of(Verify::Falsifier, &k),
        rev_of(Verify::Fake(Answers::Confirms), &k),
    ];
    for o in &others {
        let first = revs.iter().find(|r| r.stage == o.stage).unwrap();
        assert_ne!(first.rev, o.rev, "{o:?}");
    }
    assert_ne!(
        crate::consult::stages::graph_rev(&revs),
        crate::consult::stages::Profile::Legacy.rev()
    );
}

fn ids() -> ModelIds<'static> {
    ModelIds {
        cheap: "cheap-model",
        reader: "reader-model",
        second: "second-model",
    }
}

/// The truth rev moves with what the facts depend on and the volume rev
/// with what only moves how much is read, never the other's
/// (`spec/CONSULT.md` §2).
#[test]
fn the_truth_rev_and_the_volume_rev_move_apart() {
    let k = Knobs::default();
    let base = Ports::FIRST.revs3(&k, ids());
    for r in [&base.truth, &base.volume] {
        assert!(r.len() == 12 && r.chars().all(|c| c.is_ascii_hexdigit()));
    }
    assert_ne!(base.truth, base.volume);
    let truth_moves = [
        Ports::FIRST
            .choose("bearing", "graded")
            .unwrap()
            .revs3(&k, ids()),
        Ports::FIRST
            .choose("step", "map_claim")
            .unwrap()
            .revs3(&k, ids()),
        Ports::FIRST
            .choose("verify", "falsifier")
            .unwrap()
            .revs3(&k, ids()),
        Ports::FIRST.revs3(
            &Knobs {
                context: 701,
                ..k.clone()
            },
            ids(),
        ),
        Ports::FIRST
            .choose("bearing", "binary_no_thinking")
            .unwrap()
            .revs3(&k, ids()),
        Ports::FIRST.revs3(
            &k,
            ModelIds {
                second: "another-model",
                ..ids()
            },
        ),
        Ports::FIRST
            .choose("bearing", "whole")
            .unwrap()
            .revs3(&k, ids()),
    ];
    for (n, r) in truth_moves.iter().enumerate() {
        assert_ne!(r.truth, base.truth, "case {n}: the truth rev moves");
    }
    for (n, r) in truth_moves[..3].iter().enumerate() {
        assert_eq!(r.volume, base.volume, "case {n}: an adapter is no volume");
    }
    let volume_moves = [
        Knobs {
            keep: 7,
            ..k.clone()
        },
        Knobs {
            top: 17,
            ..k.clone()
        },
        Knobs {
            screen: 9,
            ..k.clone()
        },
        Knobs {
            budget_calls: Some(40),
            ..k.clone()
        },
        Knobs {
            verification_policy: vec![super::super::host::FactPattern {
                bearing: Some(wire::Bearing::SamePoint),
                ..Default::default()
            }],
            ..k.clone()
        },
    ];
    for (n, knobs) in volume_moves.iter().enumerate() {
        let r = Ports::FIRST.revs3(knobs, ids());
        assert_eq!(r.truth, base.truth, "case {n}: volume never uncalibrates");
        assert_ne!(r.volume, base.volume, "case {n}: the volume rev moves");
    }
    // Thinking and the reply budget are the adapter's own: the measured
    // adapter is not moved by a knob it does not read, its variant without
    // thinking is.
    let measured = Ports::FIRST.revs3(
        &Knobs {
            align_tokens: 6001,
            ..k.clone()
        },
        ids(),
    );
    assert_eq!(measured.truth, base.truth);
    let unthinking = Ports::FIRST
        .choose("bearing", "binary_no_thinking")
        .unwrap();
    assert_ne!(
        unthinking
            .revs3(
                &Knobs {
                    align_tokens: 6001,
                    ..k.clone()
                },
                ids()
            )
            .truth,
        unthinking.revs3(&k, ids()).truth
    );
    // The map is truth only where a truth adapter reads it.
    let cheap = ModelIds {
        cheap: "another-model",
        ..ids()
    };
    assert_eq!(Ports::FIRST.revs3(&k, cheap).truth, base.truth);
    let graded = Ports::FIRST.choose("bearing", "graded").unwrap();
    assert_ne!(graded.revs3(&k, cheap).truth, graded.revs3(&k, ids()).truth);
    // It is the code's own content: the same sources, the same rev.
    assert_eq!(Ports::FIRST.revs3(&k, ids()), base);
}

// ------------------------------------------------- asked as measured

/// The measured readings (zoracite `compiled.py` `ask`) sent one body:
/// the model, temperature 0, 16000 reply tokens, thinking enabled, the
/// prompt as the one user message. The facts profile's first S3, S4 and S5
/// adapters ask exactly it, so a reading paid there and the same reading
/// asked here share a store key; and the store keeps the reply's content
/// alone, never the reasoning a thinking model gives beside it, read as
/// the JSON between its first `{` and its last `}`.
#[tokio::test]
async fn the_measured_readings_are_asked_as_measured_and_kept_content_only() {
    use std::sync::{Arc, Mutex};
    let bodies = Arc::new(Mutex::new(Vec::<serde_json::Value>::new()));
    let seen = bodies.clone();
    let route = axum::routing::post(move |axum::Json(body): axum::Json<serde_json::Value>| {
        let seen = seen.clone();
        async move {
            seen.lock().unwrap().push(body);
            axum::Json(json!({
                "choices": [{"message": {
                    "content": "Here it is: {\"statements\": []} and no more.",
                    "reasoning_content": "a long reasoning the store never keeps"
                }, "finish_reason": "stop"}],
                "usage": {"prompt_tokens": 10, "completion_tokens": 20},
            }))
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
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("reader.jsonl");
    let endpoint = oicp_client::zai::Endpoint {
        url: format!("http://{addr}/v1/chat/completions"),
        model: "deepseek-flash".into(),
        max_concurrency: 1,
        isaura: None,
    };
    let zai = oicp_client::zai::Zai::at(endpoint, &store, Some("k".into())).unwrap();
    let models = super::super::Models {
        cheap: &zai,
        reader: &zai,
        second: &zai,
        in_flight: 1,
    };
    let asker = super::super::Asker::new(&models, Knobs::default());
    let book = book();
    let frame = Frame::new(&book, window());
    let (a, b) = window();
    let around = frame.around();
    let measured_frame = format!(
        "{} >>> {} <<< {}",
        book[around.0..a].iter().collect::<String>(),
        book[a..b].iter().collect::<String>(),
        book[b..around.1].iter().collect::<String>()
    );
    assert_eq!(frame.shown(), measured_frame, "the measured window frame");
    let prompt = fill(&STAGE_PROMPTS.passage, &[("passage", &frame.shown())]);
    let (got, cost) = asker
        .read(
            "passage",
            Role::Reader,
            "consult-passage",
            prompt.clone(),
            Asking::MEASURED,
        )
        .await;
    assert_eq!(
        got.unwrap(),
        json!({"statements": []}),
        "first brace to last"
    );
    assert_eq!(cost.calls, 1);
    let sent = bodies.lock().unwrap()[0].clone();
    let measured = json!({"model": "deepseek-flash", "temperature": 0, "max_tokens": 16000,
        "thinking": {"type": "enabled"}, "messages": [{"role": "user", "content": prompt}]});
    assert_eq!(sent, measured, "the body compiled.py sent");
    assert_eq!(
        zai.key_for("", &prompt, true, 16000),
        oicp_client::zai::key(&measured),
        "so the same store key"
    );
    let line: serde_json::Value = serde_json::from_str(
        std::fs::read_to_string(&store)
            .unwrap()
            .lines()
            .next()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        line["answer"]["content"],
        "Here it is: {\"statements\": []} and no more."
    );
    assert!(
        !line.to_string().contains("reasoning"),
        "content only: {line}"
    );
    for (adapter, asking) in [
        (
            StepReader::Statements.asking(&Knobs::default()),
            Asking::MEASURED,
        ),
        (
            PassageReader::Extract.asking(&Knobs::default()),
            Asking::MEASURED,
        ),
        (Bearing::Binary.asking(&Knobs::default()), Asking::MEASURED),
        (Bearing::Whole.asking(&Knobs::default()), Asking::MEASURED),
    ] {
        assert_eq!(adapter, Some(asking), "the first adapters ask as measured");
    }
    assert_eq!(
        Bearing::BinaryNoThinking
            .asking(&Knobs::default())
            .map(|a| a.think),
        Some(false)
    );
    // compiled.py fills an empty value, and only an empty one, as (none).
    assert_eq!((or_none(""), or_none(" ")), ("(none)", " "));
}

/// S5's listings give the readings' own words, found in their text, as the
/// measured readings listed them (zoracite `compiled.py` `listed_step` and
/// `listed_passage`), never the text's own spelling of them.
#[test]
fn the_listings_give_the_readings_words_as_measured() {
    let step = step();
    let mut reading = reading(&step);
    reading.statements[0].qualifiers[0].words = "ONLY".into();
    assert_eq!(
        listed_step(&reading),
        "s1: The tide tables were wrong.\n  s1.q1 (scope): ONLY\ns2: It was at the turn."
    );
    assert_eq!(listed_step(&StepReading::default()), "(none)");
    let book = book();
    let frame = Frame::new(&book, window());
    let mut c = claim(&frame, &[Voice::Author]);
    c.statements[0].conditions[0].words = "THE".into();
    assert_eq!(
        align::listed(&c),
        "p1 (author): The tables were wrong at the turn\n  p1.c1 (time): THE"
    );
}

// ------------------------------------------- the Reader's one reading (rc1-cancel)

/// A reading two items rest on is asked once and counted once in its
/// stage, and each item is given what it cost, whichever asked first: the
/// same events give the same provenance (rc1-bench found a passage reading
/// shared by two considerations charged to one of them in one run and to
/// the other in the next). Asked together, the two askers are one call.
#[tokio::test]
async fn a_reading_two_items_rest_on_is_asked_once_and_each_is_given_its_cost() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    let asked = Arc::new(AtomicUsize::new(0));
    let seen = asked.clone();
    let route = axum::routing::post(move |axum::Json(body): axum::Json<serde_json::Value>| {
        let seen = seen.clone();
        async move {
            seen.fetch_add(1, Ordering::Relaxed);
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            let tokens = body["messages"][0]["content"].as_str().unwrap_or("").len();
            axum::Json(json!({
                "choices": [{"message": {"content": "{\"statements\": []}"}, "finish_reason": "stop"}],
                "usage": {"prompt_tokens": tokens, "completion_tokens": 20},
            }))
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
    let dir = tempfile::tempdir().unwrap();
    let endpoint = oicp_client::zai::Endpoint {
        url: format!("http://{addr}/v1/chat/completions"),
        model: "deepseek-flash".into(),
        max_concurrency: 4,
        isaura: None,
    };
    let zai =
        oicp_client::zai::Zai::at(endpoint, &dir.path().join("reader.jsonl"), Some("k".into()))
            .unwrap();
    let models = super::super::Models {
        cheap: &zai,
        reader: &zai,
        second: &zai,
        in_flight: 1,
    };
    let asker = super::super::Asker::new(&models, Knobs::default());
    let read = |prompt: &str| {
        asker.read(
            "passage",
            Role::Reader,
            "consult-passage",
            prompt.to_string(),
            Asking::MEASURED,
        )
    };
    // One after the other: the second asker is answered from the first's.
    let (first, first_cost) = read("one passage").await;
    let (second, second_cost) = read("one passage").await;
    assert_eq!(first, second);
    assert_eq!(first_cost.calls, 1);
    assert_eq!(
        second_cost, first_cost,
        "the second item is given the reading's cost, as the first was"
    );
    // Together: one call, and both given its cost.
    let ((a, a_cost), (b, b_cost)) = tokio::join!(read("another"), read("another"));
    assert_eq!(a, b);
    assert_eq!(a_cost, b_cost);
    assert_eq!(
        asked.load(Ordering::Relaxed),
        2,
        "the endpoint asked once a reading"
    );
    let stage = asker.stage_usage(&Ports::FIRST.revs(&Knobs::default()));
    let passage = stage.iter().find(|s| s.stage == "passage").unwrap();
    assert_eq!(
        passage.calls, 2,
        "the stage counts each reading once, however many items rest on it"
    );
    assert_eq!(passage.tokens_out, 40, "and its tokens once: {passage:?}");
    assert_eq!(asker.usage().calls, 2);
}

// ------------------------------------------- S11 by the policy's rows only (rc1-cancel)

/// `by_policy_only` keeps what `by_policy` keeps first, the items a row
/// matches, in the same order and within the same budget, and cuts every
/// item no row matches: under the default rows, every `not_same_point`
/// item goes unchecked, never to S12. It is a volume choice: the truth rev
/// is the same, the volume rev is not.
#[test]
fn by_the_policy_only_keeps_the_items_a_row_matches_and_cuts_the_rest_unchecked() {
    use wire::{Bearing as B, Holding as H};
    let on = |p: usize, key: &str, bearing: B, holding: Option<H>| Item {
        facts: Facts {
            bearing,
            holding,
            ..item(p, key, H::Fully, None).facts
        },
        ..item(p, key, H::Fully, None)
    };
    let items = || {
        vec![
            on(1, "f", B::NotSamePoint, None),
            on(2, "a", B::NotSamePoint, None),
            on(3, "e", B::SamePoint, Some(H::Part)),
            on(4, "b", B::AnotherSide, Some(H::OtherAnswer)),
            on(5, "c", B::NotSamePoint, None),
            on(6, "d", B::SamePoint, Some(H::Fully)),
            on(7, "g", B::NotSamePoint, None),
        ]
    };
    let ps = |xs: &[Item]| xs.iter().map(|x| x.p).collect::<Vec<_>>();
    let knobs = Knobs::default();
    let (all, all_cut) = Keep::ByPolicy.run(items(), &knobs);
    assert_eq!(
        (ps(&all), ps(&all_cut)),
        (vec![6, 3, 4, 2, 5, 1], vec![7]),
        "by the policy: its rows first, then the rest by content, to the budget"
    );
    let (only, cut) = Keep::ByPolicyOnly.run(items(), &knobs);
    assert_eq!(
        ps(&only),
        vec![6, 3, 4],
        "the rows' items, as by_policy keeps them"
    );
    assert_eq!(ps(&only), ps(&all[..3]));
    assert!(
        cut.iter().all(|x| x.facts.bearing == B::NotSamePoint),
        "only what no row matches is cut"
    );
    assert_eq!(cut.len(), 4);
    let tight = Knobs {
        keep: 2,
        ..Knobs::default()
    };
    let (kept, cut) = Keep::ByPolicyOnly.run(items(), &tight);
    assert_eq!(
        (ps(&kept), cut.len()),
        (vec![6, 3], 5),
        "within the same budget"
    );
    let mut reversed = items();
    reversed.reverse();
    assert_eq!(ps(&Keep::ByPolicyOnly.run(reversed, &knobs).0), ps(&only));
    // It is the first adapter (cec-rc1-defaults); a host names `by_policy`
    // as it names any adapter, and the choice moves the volume rev alone.
    assert_eq!(Ports::FIRST.keep, Keep::ByPolicyOnly, "the default");
    let chosen = Ports::FIRST.choose("keep", "by_policy").unwrap();
    assert_eq!(chosen.keep, Keep::ByPolicy);
    let (base, mine) = (
        Ports::FIRST.revs3(&knobs, ids()),
        chosen.revs3(&knobs, ids()),
    );
    assert_eq!(mine.truth, base.truth, "no reading changes");
    assert_ne!(mine.volume, base.volume, "what is read does");
}
