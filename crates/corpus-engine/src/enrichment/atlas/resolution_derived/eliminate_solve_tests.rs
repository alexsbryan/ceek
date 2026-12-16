// SPDX-License-Identifier: AGPL-3.0-or-later
//! The search alone, over indices: each fact kind decides, rules out and
//! conflicts as finite.py's judge does, and each support is a minimal set of facts.

use super::*;

fn is(subject: usize, value: usize) -> Fact {
    Fact::Is { subject, value }
}

fn is_not(subject: usize, value: usize) -> Fact {
    Fact::IsNot { subject, value }
}

fn judge(subjects: usize, values: usize, facts: &[Fact]) -> Judged {
    World {
        subjects,
        values,
        facts,
    }
    .judge()
}

fn judgements(subjects: usize, values: usize, facts: &[Fact]) -> Vec<Judgement> {
    match judge(subjects, values, facts) {
        Judged::Consistent(j) => j,
        other @ (Judged::Inconsistent { .. } | Judged::Unknown) => {
            panic!("not consistent: {other:?}")
        }
    }
}

/// No fact: every value is possible and nothing is eliminated.
#[test]
fn an_unread_world_decides_nothing() {
    let j = judgements(2, 3, &[]);
    assert_eq!(j[0].possible, [0, 1, 2]);
    assert!(j[0].eliminated.is_empty() && j[0].support.is_empty());
}

/// `is` decides its subject, and each other value is ruled out by it alone;
/// a fact stated twice is needed once.
#[test]
fn a_holding_decides_and_rules_out_each_other_value_by_itself() {
    let facts = [is(0, 1), is_not(1, 0), is(0, 1)];
    let j = judgements(2, 3, &facts);
    assert_eq!(j[0].possible, [1]);
    assert_eq!(j[0].support, [2]);
    assert_eq!(j[0].eliminated, [(0, vec![2]), (2, vec![2])]);
    assert_eq!(j[1].possible, [1, 2]);
    assert_eq!(j[1].eliminated, [(0, vec![1])]);
    assert_eq!(j[1].support, [1]);
}

/// Ruling out all but one value decides it, and the support is every
/// ruling-out, while a fact about another subject is no part of it.
#[test]
fn ruling_out_all_but_one_value_decides_it() {
    let facts = [is_not(0, 0), is(1, 2), is_not(0, 2)];
    let j = judgements(2, 3, &facts);
    assert_eq!(j[0].possible, [1]);
    assert_eq!(j[0].support, [0, 2]);
}

/// One of {0, 1} holds value 0 and subject 0 does not: subject 1 does.
#[test]
fn one_of_a_group_less_the_others_is_the_one() {
    let facts = [
        Fact::OneOf {
            subjects: vec![0, 1],
            value: 0,
        },
        is_not(0, 0),
        is_not(2, 1),
    ];
    let j = judgements(3, 2, &facts);
    assert_eq!(j[1].possible, [0]);
    assert_eq!(j[1].support, [0, 1]);
    // A subject outside the group is decided by its own fact.
    assert_eq!(j[2].possible, [0]);
}

/// A value held by exactly one of three subjects, and held by the first:
/// the other two do not hold it. Exactly two of all, the first ruled out:
/// the other two hold it.
#[test]
fn a_count_rules_out_and_fills_in() {
    let facts = [
        Fact::Count {
            value: 1,
            n: 1,
            among: vec![0, 1, 2],
        },
        is(0, 1),
    ];
    let j = judgements(3, 2, &facts);
    assert_eq!(j[1].possible, [0]);
    assert_eq!(j[1].support, [0, 1]);
    let facts = [
        Fact::Count {
            value: 1,
            n: 2,
            among: vec![0, 1, 2],
        },
        is_not(0, 1),
    ];
    let j = judgements(3, 2, &facts);
    assert_eq!(j[1].possible, [1]);
    assert_eq!(j[2].possible, [1]);
    assert_eq!(j[2].support, [0, 1]);
}

/// Two holdings of one subject cannot both hold: the conflict is the two,
/// and the unrelated fact is no part of it.
#[test]
fn a_conflict_is_a_minimal_set_of_facts_that_cannot_all_hold() {
    let facts = [is(0, 0), is_not(1, 1), is(0, 1)];
    assert_eq!(
        judge(2, 2, &facts),
        Judged::Inconsistent {
            conflict: vec![0, 2],
            exact: true
        }
    );
    // A count no subjects can meet.
    let facts = [
        Fact::Count {
            value: 0,
            n: 2,
            among: vec![0, 1],
        },
        is_not(1, 0),
        is(0, 0),
    ];
    assert_eq!(
        judge(2, 2, &facts),
        Judged::Inconsistent {
            conflict: vec![0, 1],
            exact: true
        }
    );
}

/// Eleven subjects, ten values each held by exactly one of them: a counting
/// contradiction no one count shows, which Hall's condition over the counts
/// shows at once.
#[test]
fn counts_that_ask_more_than_the_subjects_hold_conflict_at_once() {
    let facts: Vec<Fact> = (0..10)
        .map(|value| Fact::Count {
            value,
            n: 1,
            among: (0..11).collect(),
        })
        .collect();
    assert_eq!(
        judge(11, 10, &facts),
        Judged::Inconsistent {
            conflict: (0..10).collect(),
            exact: true
        }
    );
}

/// Fourteen subjects, thirteen values each held by exactly one of them: more
/// values than Hall's condition weighs, so showing no assignment exists is a
/// search past the budget, and the world is unanswered rather than called
/// consistent or not.
#[test]
fn a_question_past_the_budget_is_unanswered() {
    let facts: Vec<Fact> = (0..13)
        .map(|value| Fact::Count {
            value,
            n: 1,
            among: (0..14).collect(),
        })
        .collect();
    assert_eq!(judge(14, 13, &facts), Judged::Unknown);
}

/// Subjects no fact over several subjects can see are no choice: the search
/// does not branch on them, so a contradiction among five subjects is found
/// although eight others each keep four values.
#[test]
fn a_subject_no_fact_can_see_is_no_choice() {
    let mut facts: Vec<Fact> = [20, 3, 10, 0, 17, 1, 2, 7]
        .into_iter()
        .map(|subject| is_not(subject, 2))
        .collect();
    facts.extend(
        [
            (15, 3),
            (6, 4),
            (5, 1),
            (12, 0),
            (4, 0),
            (13, 3),
            (11, 3),
            (14, 1),
        ]
        .map(|(s, v)| is(s, v)),
    );
    facts.extend([
        Fact::OneOf {
            subjects: vec![16, 19],
            value: 1,
        },
        Fact::OneOf {
            subjects: vec![16, 18],
            value: 4,
        },
        Fact::Count {
            value: 2,
            n: 4,
            among: (0..21).collect(),
        },
    ]);
    let world = World {
        subjects: 21,
        values: 5,
        facts: &facts,
    };
    let all: Vec<usize> = (0..facts.len()).collect();
    assert_eq!(world.satisfiable(&all, None), Answer::No);
}
