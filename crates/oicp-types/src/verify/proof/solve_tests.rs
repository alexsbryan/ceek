// SPDX-License-Identifier: AGPL-3.0-or-later
//! The arithmetic against values Python's `datetime` and `solve.py` give,
//! each printed by Python 3 from `explorations/proof-distill`.

use super::*;

fn params() -> Params {
    Params {
        offset_approx: 1.0,
        age_approx: 1.0,
        age_gap: 1.0,
        age_gap_approx: 2.0,
        claim_about: 1.0,
        claim_nearly_under: 1.0,
        claim_nearly_over: 0.5,
        claim_round: 0.5,
        claim_age_about: 1.0,
        human: false,
        human_relative: true,
        year_cross: true,
    }
}

fn duration() -> Target {
    Target::Duration {
        from: "E1".into(),
        to: "E2".into(),
    }
}

fn at(event: &str, year: Option<i64>, month: i64, day: i64) -> Fact {
    Fact::At {
        event: event.into(),
        year,
        month: Some(month),
        day: Some(day),
    }
}

#[test]
fn ordinals_are_pythons() {
    // date(y, m, d).toordinal(), each printed by Python 3.
    assert_eq!(ordinal(1, 1, 1), Some(1));
    assert_eq!(ordinal(1801, 5, 5), Some(657_561));
    assert_eq!(ordinal(1804, 2, 29), Some(658_591));
    assert_eq!(ordinal(9999, 12, 31), Some(3_652_059));
    assert_eq!(ordinal(1801, 2, 29), None);
    assert_eq!(ordinal(0, 1, 1), None);
    for o in [1, 657_561, 658_591, 700_000, 3_652_059] {
        let (y, m, d) = from_ordinal(o).unwrap();
        assert_eq!(ordinal(y, m, d), Some(o));
    }
    assert_eq!(weekday_of(1), 0);
}

#[test]
fn durations_span_their_calendar_lengths() {
    assert_eq!(dur_span(10.0, Unit::Year), (3651.0, 3654.0));
    assert_eq!(dur_span(3.0, Unit::Month), (88.0, 95.0));
    assert_eq!(dur_span(2.0, Unit::Month), (56.0, 62.0));
    assert_eq!(dur_span(6.0, Unit::Week), (42.0, 42.0));
}

#[test]
fn a_path_walks_an_edge_against_its_direction() {
    let facts = [at("E1", None, 5, 5), at("E2", None, 6, 30)];
    let es = edges(&facts, 1801, &params());
    let chain = path_edges(&es, "E1", "E2").unwrap();
    assert_eq!(chain[0].from, "E1");
    assert_eq!((chain[0].lo, chain[0].hi), (-657_561.0, -657_561.0));
    let v = target_value(&duration(), &facts, &[1801, 1804], &params()).unwrap();
    assert_eq!((v.lo, v.hi, v.extra), (56.0, 56.0, Extra::Period));
}

#[test]
fn a_yearless_duration_wholly_negative_is_read_across_a_year_end() {
    let facts = [at("E1", None, 12, 20), at("E2", None, 1, 5)];
    let v = target_value(&duration(), &facts, &[1801, 1804], &params()).unwrap();
    // solve.target_value gives (15, 17): 1801 and 1804 hulled, then a year on.
    assert_eq!((v.lo, v.hi, v.extra), (15.0, 17.0, Extra::Period));
}

#[test]
fn an_age_is_whole_years_and_a_count_runs_from_all_to_none() {
    let facts = [Fact::Age {
        person: "Ann".into(),
        event: "E1".into(),
        n: 16.0,
        approx: false,
    }];
    let age = Target::Age {
        event: "E1".into(),
        person: "Ann".into(),
    };
    let v = target_value(&age, &facts, &[1801, 1804], &params()).unwrap();
    // solve.target_value gives (16, 17): sixteen runs to the eve of seventeen.
    assert_eq!((v.lo, v.hi), (16.0, 17.0));
    let facts = [
        Fact::Number {
            quantity: "Q".into(),
            n: 3.0,
        },
        Fact::Occurrence {
            quantity: "Q".into(),
            key: 0,
        },
        Fact::Occurrence {
            quantity: "Q".into(),
            key: 0,
        },
        Fact::Occurrence {
            quantity: "Q".into(),
            key: 1,
        },
    ];
    let count = Target::Count {
        combine: Combine::Single,
        quantities: vec!["Q".into()],
    };
    let v = target_value(&count, &facts, &[1801, 1804], &params()).unwrap();
    assert_eq!((v.lo, v.hi, v.support), (3.0, 5.0, vec![0, 1, 3]));
}

#[test]
fn a_claim_meets_an_interval_under_its_hedge() {
    let p = params();
    let years = |n: f64, hedge| ClaimValue::Number {
        n,
        unit: Some(Unit::Year),
        hedge,
    };
    let (lo, hi) = dur_span(10.0, Unit::Year);
    assert_eq!(
        consistent(Kind::Duration, lo, hi, &years(10.0, Hedge::Exact), &p),
        Some(true)
    );
    assert_eq!(
        consistent(Kind::Duration, lo, hi, &years(8.0, Hedge::Exact), &p),
        Some(false)
    );
    assert_eq!(
        consistent(Kind::Duration, lo, hi, &years(9.0, Hedge::Around), &p),
        Some(true)
    );
    assert_eq!(
        consistent(Kind::Order, -3.0, 5.0, &ClaimValue::Orient(1), &p),
        None
    );
    let may = ClaimValue::Date {
        year: None,
        month: Some(5),
        day: Some(5),
    };
    let o = ordinal(1801, 5, 5).unwrap() as f64;
    assert_eq!(consistent(Kind::Date, o, o, &may, &p), Some(true));
    assert_eq!(
        consistent(Kind::Date, o + 1.0, o + 1.0, &may, &p),
        Some(false)
    );
}
