// SPDX-License-Identifier: AGPL-3.0-or-later
//! The timeline arithmetic a proof re-derives (`docs/oicp-v0.7.md` §2.19):
//! facts as signed edges between events (the calendar `CAL` and each
//! person's birth `birth:<person>` are events too), the fewest-edge path
//! between a target's events, its interval hulled over the placeholder
//! years, a count's interval, and whether an interval meets a claim.
//!
//! corpus-engine-core's own: zoracite's frozen instrument
//! (`explorations/proof-distill/solve.py`), ported unchanged in behaviour
//! for order c3-proof row P2a, with no code shared. Numbers are `f64`, as
//! Python's are: every value here is an integer below 2^53 or a product
//! Python also computes in floating point, so each operation gives the
//! same number. Nothing here reads a word.
//!
//! What `solve.py` holds that this does not: seasons and `weekday_rel`
//! facts, which nothing the instrument decides ever builds.

use std::collections::{BTreeSet, HashMap, VecDeque};

use super::{Combine, Hedge, Target, TargetKind as Kind, Unit};

/// `solve.py`'s unbounded end. An interval end at exactly ±this is `null`
/// on the wire.
pub(crate) const INF: f64 = 1e9;
/// Days in a calendar year, on average.
pub(crate) const YEAR: f64 = 365.2425;

/// The tolerances the arithmetic reads (`solve.PARAMS`, as a policy sets
/// them).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Params {
    pub offset_approx: f64,
    pub age_approx: f64,
    pub age_gap: f64,
    pub age_gap_approx: f64,
    pub claim_about: f64,
    pub claim_nearly_under: f64,
    pub claim_nearly_over: f64,
    pub claim_round: f64,
    pub claim_age_about: f64,
    pub human: bool,
    pub human_relative: bool,
    pub year_cross: bool,
}

/// One fact, as `distill._fact` builds it from a term's admitted value.
/// An absent label is the empty string, which no target names.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Fact {
    /// The event fell on this date (or in this month or year).
    At {
        event: String,
        year: Option<i64>,
        month: Option<i64>,
        day: Option<i64>,
    },
    /// The event was this long after (or before) the anchor.
    Offset {
        event: String,
        anchor: String,
        after: bool,
        n: f64,
        unit: Unit,
        approx: bool,
    },
    /// The event fell on this weekday (0 Monday).
    Weekday { event: String, weekday: i64 },
    /// The event was the first such weekday after the anchor.
    WeekdayAfter {
        event: String,
        anchor: String,
        weekday: i64,
    },
    /// The person was this old at the event.
    Age {
        person: String,
        event: String,
        n: f64,
        approx: bool,
    },
    /// The person is this many years younger (or older) than the other.
    AgeGap {
        person: String,
        other: String,
        younger: bool,
        n: f64,
        approx: bool,
    },
    /// The quantity's stated number.
    Number { quantity: String, n: f64 },
    /// `first` came before `second`.
    Order { first: String, second: String },
    /// The event fell on the anchor's day.
    SameTime { event: String, anchor: String },
    /// The event is the person's birth.
    Birth { event: String, person: String },
    /// One instance of the quantity, told by the passage `key` names.
    Occurrence { quantity: String, key: u32 },
}

impl Fact {
    fn is_at(&self) -> bool {
        matches!(self, Fact::At { .. })
    }

    /// Whether a date fact reads a year (Python's truthiness: 0 is none).
    fn year_read(&self) -> bool {
        match self {
            Fact::At { year, .. } => year.is_some_and(|y| y != 0),
            Fact::Offset { .. }
            | Fact::Weekday { .. }
            | Fact::WeekdayAfter { .. }
            | Fact::Age { .. }
            | Fact::AgeGap { .. }
            | Fact::Number { .. }
            | Fact::Order { .. }
            | Fact::SameTime { .. }
            | Fact::Birth { .. }
            | Fact::Occurrence { .. } => false,
        }
    }
}

/// A signed edge: `T(to) - T(from)` lies in `[lo, hi]` days, resting on
/// the facts it names (a weekday counted from an anchor names the anchor's
/// weekday fact too).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct EdgeOf {
    pub from: String,
    pub to: String,
    pub lo: f64,
    pub hi: f64,
    pub facts: Vec<usize>,
}

/// What a target's value carries beyond its interval.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Extra {
    None,
    /// No year was read: the interval is the first placeholder year's, and
    /// these are each year's.
    YearUnread(Vec<(f64, f64)>),
    /// The dates' years are not all read: a reading per whole number of
    /// years apart.
    Period,
}

/// A target's value: its interval in its own unit, the facts it rests on
/// (sorted; a count's may repeat), and what else it carries.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TargetValue {
    pub lo: f64,
    pub hi: f64,
    pub support: Vec<usize>,
    pub extra: Extra,
}

/// `(year, month, day)` as a proleptic Gregorian ordinal (0001-01-01 is 1),
/// or none outside the calendar Python's `datetime` holds.
pub(crate) fn ordinal(year: i64, month: i64, day: i64) -> Option<i64> {
    if !(1..=9999).contains(&year) || !(1..=12).contains(&month) || day < 1 {
        return None;
    }
    if day > last_day(year, month) {
        return None;
    }
    // Days from 1970-01-01 (the civil-from-days algorithm), whose ordinal
    // is 719163.
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468 + 719_163)
}

/// The date an ordinal names, or none outside Python's calendar.
pub(crate) fn from_ordinal(ordinal: i64) -> Option<(i64, i64, i64)> {
    if !(1..=3_652_059).contains(&ordinal) {
        return None;
    }
    let z = ordinal - 719_163 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    Some((year, month, day))
}

/// Monday 0 … Sunday 6, as Python's `date.weekday()`.
pub(crate) fn weekday_of(ordinal: i64) -> i64 {
    (ordinal + 6).rem_euclid(7)
}

fn is_leap(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn last_day(year: i64, month: i64) -> i64 {
    match month {
        2 if is_leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// `solve.date_span`: a date as an ordinal interval in the year it names,
/// or else in `base`; none when unplaceable. Python's `y or base`: a year 0
/// is none.
pub(crate) fn date_span(
    year: Option<i64>,
    month: Option<i64>,
    day: Option<i64>,
    base: i64,
) -> Option<(f64, f64)> {
    if month.is_none() && year.is_none() {
        return None;
    }
    let y = match year {
        Some(y) if y != 0 => y,
        Some(_) | None => base,
    };
    let span = match (month, day) {
        (None, _) => (ordinal(y, 1, 1)?, ordinal(y, 12, 31)?),
        (Some(m), None) => (ordinal(y, m, 1)?, ordinal(y, m, last_day(y, m))?),
        (Some(m), Some(d)) => {
            let o = ordinal(y, m, d)?;
            (o, o)
        }
    };
    Some((span.0 as f64, span.1 as f64))
}

/// `solve.dur_span`: a duration in days, as an interval; months and years
/// span the calendar lengths they can have.
pub(crate) fn dur_span(n: f64, unit: Unit) -> (f64, f64) {
    match unit {
        Unit::Day => (n, n),
        Unit::Week => (7.0 * n, 7.0 * n),
        Unit::Month if n <= 2.0 => (28.0 * n, 31.0 * n),
        Unit::Month => ((n * 30.4375).floor() - 3.0, (n * 30.4375).ceil() + 3.0),
        Unit::Year => ((n * YEAR).floor() - 1.0, (n * YEAR).ceil() + 1.0),
    }
}

/// A unit's length in days, a month and a year on average.
pub(crate) fn days(unit: Unit) -> f64 {
    match unit {
        Unit::Day => 1.0,
        Unit::Week => 7.0,
        Unit::Month => 30.4375,
        Unit::Year => YEAR,
    }
}

/// The interval covering every one of `spans`.
pub(crate) fn hull(spans: impl IntoIterator<Item = (f64, f64)>) -> (f64, f64) {
    spans
        .into_iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), (lo, hi)| {
            (a.min(lo), b.max(hi))
        })
}

fn birth(person: &str) -> String {
    format!("birth:{person}")
}

/// `solve.edges`: the facts as signed edges in one placeholder year; a fact
/// that cannot be placed is skipped. A weekday counted from an anchor reads
/// the anchor's weekday as known when its fact is reached, in fact order.
pub(crate) fn edges(facts: &[Fact], base: i64, p: &Params) -> Vec<EdgeOf> {
    let mut weekdays: HashMap<&str, (i64, usize)> = HashMap::new();
    for (i, f) in facts.iter().enumerate() {
        if let Fact::Weekday { event, weekday } = f {
            weekdays.insert(event.as_str(), (*weekday, i));
        }
    }
    let mut out = Vec::new();
    let edge = |from: String, to: String, lo: f64, hi: f64, facts: Vec<usize>| EdgeOf {
        from,
        to,
        lo,
        hi,
        facts,
    };
    for (i, f) in facts.iter().enumerate() {
        match f {
            Fact::At {
                event,
                year,
                month,
                day,
            } => {
                let Some((lo, hi)) = date_span(*year, *month, *day, base) else {
                    continue;
                };
                out.push(edge("CAL".into(), event.clone(), lo, hi, vec![i]));
                if lo == hi && f.year_read() {
                    weekdays
                        .entry(event.as_str())
                        .or_insert((weekday_of(lo as i64), i));
                }
            }
            Fact::Offset {
                event,
                anchor,
                after,
                n,
                unit,
                approx,
            } => {
                let (mut lo, mut hi) = dur_span(*n, *unit);
                if *approx {
                    let w = p.offset_approx;
                    lo = dur_span((n - w).max(0.0), *unit).0;
                    hi = dur_span(n + w, *unit).1;
                }
                let (a, e) = if *after {
                    (anchor.clone(), event.clone())
                } else {
                    (event.clone(), anchor.clone())
                };
                out.push(edge(a, e, lo, hi, vec![i]));
            }
            Fact::WeekdayAfter {
                event,
                anchor,
                weekday,
            } => {
                let Some(&(wa, j)) = weekdays.get(anchor.as_str()) else {
                    continue;
                };
                let delta = ((weekday - wa - 1).rem_euclid(7) + 1) as f64;
                out.push(edge(
                    anchor.clone(),
                    event.clone(),
                    delta,
                    delta,
                    vec![i, j],
                ));
            }
            Fact::Age {
                person,
                event,
                n,
                approx,
            } => {
                let w = if *approx { p.age_approx } else { 0.0 };
                let (a, b) = (n - w, n + 1.0 + w);
                out.push(edge(
                    birth(person),
                    event.clone(),
                    (a * YEAR).ceil(),
                    (b * YEAR).floor() - 1.0,
                    vec![i],
                ));
            }
            Fact::AgeGap {
                person,
                other,
                younger,
                n,
                approx,
            } => {
                let (older, young) = if *younger {
                    (other, person)
                } else {
                    (person, other)
                };
                let w = if *approx { p.age_gap_approx } else { p.age_gap };
                out.push(edge(
                    birth(older),
                    birth(young),
                    (((n - w) * YEAR).floor() + 1.0).max(0.0),
                    ((n + w) * YEAR).ceil() - 1.0,
                    vec![i],
                ));
            }
            Fact::Order { first, second } => {
                out.push(edge(first.clone(), second.clone(), 1.0, INF, vec![i]));
            }
            Fact::SameTime { event, anchor } => {
                out.push(edge(anchor.clone(), event.clone(), 0.0, 0.0, vec![i]));
            }
            Fact::Birth { event, person } => {
                out.push(edge(birth(person), event.clone(), 0.0, 0.0, vec![i]));
            }
            Fact::Weekday { .. } | Fact::Number { .. } | Fact::Occurrence { .. } => {}
        }
    }
    out
}

/// `solve.path_edges`: the fewest-edge path `src` to `dst` as traversed,
/// an edge walked against its direction carrying `(-hi, -lo)`; none when
/// `dst` is not reached. Ties go to the edge listed first, as Python's
/// breadth-first search over insertion-ordered lists.
pub(crate) fn path_edges(es: &[EdgeOf], src: &str, dst: &str) -> Option<Vec<EdgeOf>> {
    let mut adj: HashMap<&str, Vec<(&str, f64, f64, &[usize])>> = HashMap::new();
    for e in es {
        adj.entry(e.from.as_str())
            .or_default()
            .push((e.to.as_str(), e.lo, e.hi, &e.facts));
        adj.entry(e.to.as_str())
            .or_default()
            .push((e.from.as_str(), -e.hi, -e.lo, &e.facts));
    }
    let mut prev: HashMap<&str, Option<(&str, f64, f64, &[usize])>> = HashMap::new();
    prev.insert(src, None);
    let mut queue = VecDeque::from([src]);
    while let Some(u) = queue.pop_front() {
        if u == dst {
            break;
        }
        for &(v, lo, hi, facts) in adj.get(u).map(Vec::as_slice).unwrap_or(&[]) {
            if !prev.contains_key(v) {
                prev.insert(v, Some((u, lo, hi, facts)));
                queue.push_back(v);
            }
        }
    }
    prev.get(dst)?;
    let mut chain = Vec::new();
    let mut v = dst;
    while let Some(Some((u, lo, hi, facts))) = prev.get(v) {
        chain.push(EdgeOf {
            from: (*u).to_string(),
            to: v.to_string(),
            lo: *lo,
            hi: *hi,
            facts: facts.to_vec(),
        });
        v = u;
    }
    chain.reverse();
    Some(chain)
}

/// The events a path target's path joins, and whether the target names
/// each label it reads; none for a count.
fn ends(target: &Target) -> Option<(String, String, bool)> {
    let both = |a: &str, b: &str| !a.is_empty() && !b.is_empty();
    match target {
        Target::Duration { from, to } => Some((from.clone(), to.clone(), both(from, to))),
        Target::Order { first, second } => {
            Some((first.clone(), second.clone(), both(first, second)))
        }
        Target::Date { event } => Some(("CAL".into(), event.clone(), !event.is_empty())),
        Target::Age { event, person } => Some((birth(person), event.clone(), both(person, event))),
        Target::Count { .. } => None,
    }
}

/// The fewest-edge path between a path target's events in each of `bases`;
/// empty for a count.
pub(crate) fn chains(
    target: &Target,
    facts: &[Fact],
    bases: &[i64],
    p: &Params,
) -> Vec<Option<Vec<EdgeOf>>> {
    let Some((src, dst, _)) = ends(target) else {
        return Vec::new();
    };
    bases
        .iter()
        .map(|&base| path_edges(&edges(facts, base, p), &src, &dst))
        .collect()
}

/// One quantity's count: from every instance among its stated number to
/// none among it, and the facts it rests on (the number, then each
/// instance, in fact order).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Counted {
    pub lo: f64,
    pub hi: f64,
    pub facts: Vec<usize>,
}

/// Each quantity's count (`target_value`'s `val`): a stated number (the
/// first fact stating one) and one for each distinct passage telling of an
/// instance.
pub(crate) fn counts(facts: &[Fact]) -> HashMap<&str, Counted> {
    let mut nums: HashMap<&str, (f64, usize)> = HashMap::new();
    let mut occ: HashMap<&str, Vec<(u32, usize)>> = HashMap::new();
    for (i, f) in facts.iter().enumerate() {
        match f {
            Fact::Number { quantity, n } => {
                nums.entry(quantity.as_str()).or_insert((*n, i));
            }
            Fact::Occurrence { quantity, key } => {
                let seen = occ.entry(quantity.as_str()).or_default();
                if !seen.iter().any(|(k, _)| k == key) {
                    seen.push((*key, i));
                }
            }
            Fact::At { .. }
            | Fact::Offset { .. }
            | Fact::Weekday { .. }
            | Fact::WeekdayAfter { .. }
            | Fact::Age { .. }
            | Fact::AgeGap { .. }
            | Fact::Order { .. }
            | Fact::SameTime { .. }
            | Fact::Birth { .. } => {}
        }
    }
    let mut out = HashMap::new();
    let quantities: BTreeSet<&str> = nums.keys().chain(occ.keys()).copied().collect();
    for q in quantities {
        let (n, idx) = match nums.get(q) {
            Some(&(n, i)) => (n, vec![i]),
            None => (0.0, Vec::new()),
        };
        let o = occ.get(q).map(Vec::as_slice).unwrap_or(&[]);
        let m = o.len() as f64;
        let mut facts = idx;
        facts.extend(o.iter().map(|&(_, i)| i));
        out.insert(
            q,
            Counted {
                lo: n.max(m),
                hi: n + m,
                facts,
            },
        );
    }
    out
}

/// `solve.target_value`: a count's, or a path target's in each of
/// `bases`; none when an end is absent or not reached in some year.
pub(crate) fn target_value(
    target: &Target,
    facts: &[Fact],
    bases: &[i64],
    p: &Params,
) -> Option<TargetValue> {
    match target {
        Target::Count {
            quantities,
            combine,
        } => count_value(quantities, *combine, facts),
        Target::Date { .. }
        | Target::Duration { .. }
        | Target::Age { .. }
        | Target::Order { .. } => path_value(target, facts, bases, p),
    }
}

fn count_value(quantities: &[String], combine: Combine, facts: &[Fact]) -> Option<TargetValue> {
    let val = counts(facts);
    if quantities.is_empty()
        || quantities.iter().any(|q| !val.contains_key(q.as_str()))
        || (combine == Combine::Single && quantities.len() > 1)
    {
        return None;
    }
    let each: Vec<&Counted> = quantities.iter().map(|q| &val[q.as_str()]).collect();
    let (lo, hi) = match combine {
        Combine::Single => (each[0].lo, each[0].hi),
        Combine::Sum => (
            each.iter().map(|c| c.lo).sum(),
            each.iter().map(|c| c.hi).sum(),
        ),
        Combine::Difference => (
            each[0].lo - each[1..].iter().map(|c| c.hi).sum::<f64>(),
            each[0].hi - each[1..].iter().map(|c| c.lo).sum::<f64>(),
        ),
    };
    let mut support: Vec<usize> = each.iter().flat_map(|c| c.facts.clone()).collect();
    support.sort_unstable();
    Some(TargetValue {
        lo,
        hi,
        support,
        extra: Extra::None,
    })
}

fn path_value(target: &Target, facts: &[Fact], bases: &[i64], p: &Params) -> Option<TargetValue> {
    if !ends(target).is_some_and(|(_, _, named)| named) || bases.is_empty() {
        return None;
    }
    let kind = target.kind();
    let mut per = Vec::new();
    for chain in chains(target, facts, bases, p) {
        // `solve.path`: clipped to ±INF as it is summed.
        let (mut lo, mut hi) = (0.0_f64, 0.0_f64);
        let mut used = BTreeSet::new();
        for e in &chain? {
            lo = (lo + e.lo).max(-INF);
            hi = (hi + e.hi).min(INF);
            used.extend(e.facts.iter().copied());
        }
        let used: Vec<usize> = used.into_iter().collect();
        per.push(match kind {
            Kind::Age => ((lo / YEAR + 0.01).floor(), (hi / YEAR + 0.01).floor(), used),
            Kind::Duration | Kind::Order | Kind::Date | Kind::Count => (lo, hi, used),
        });
    }
    let (lo, hi) = hull(per.iter().map(|x| (x.0, x.1)));
    let support: Vec<usize> = per
        .iter()
        .flat_map(|x| x.2.iter().copied())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let ats: Vec<usize> = support
        .iter()
        .copied()
        .filter(|&i| facts[i].is_at())
        .collect();
    if kind == Kind::Date && !ats.is_empty() && !ats.iter().any(|&i| facts[i].year_read()) {
        let (lo, hi, used) = per[0].clone();
        return Some(TargetValue {
            lo,
            hi,
            support: used,
            extra: Extra::YearUnread(per.iter().map(|x| (x.0, x.1)).collect()),
        });
    }
    let duration = kind == Kind::Duration;
    let (mut lo, mut hi) = (lo, hi);
    if duration && p.year_cross && hi < 0.0 && ats.iter().any(|&i| !facts[i].year_read()) {
        lo += 365.0;
        hi += 366.0;
    }
    let extra = if duration && ats.len() >= 2 && !ats.iter().all(|&i| facts[i].year_read()) {
        Extra::Period
    } else {
        Extra::None
    };
    Some(TargetValue {
        lo,
        hi,
        support,
        extra,
    })
}

/// A claim's value as `consistent` reads it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ClaimValue {
    /// An order: 1, the claim's first before its second; -1, the reverse.
    Orient(i8),
    /// A date, each part as stated.
    Date {
        year: Option<i64>,
        month: Option<i64>,
        day: Option<i64>,
    },
    /// A duration, an age or a count.
    Number {
        n: f64,
        unit: Option<Unit>,
        hedge: Hedge,
    },
}

/// `solve._consistent`: whether `[lo, hi]` meets the claim; none when
/// undecidable.
fn meets(kind: Kind, lo: f64, hi: f64, claim: &ClaimValue, p: &Params) -> Option<bool> {
    match (kind, claim) {
        (Kind::Order, _) => {
            if lo > 0.0 {
                Some(true)
            } else if hi < 0.0 {
                Some(false)
            } else {
                None
            }
        }
        (Kind::Date, ClaimValue::Date { year, month, day }) => {
            let half = (INF / 2.0).floor();
            if lo < -half || hi > half || hi - lo > 400.0 {
                return None;
            }
            let (lo, hi) = (lo as i64, hi as i64);
            Some((lo..=hi).filter_map(from_ordinal).any(|(y, m, d)| {
                year.is_none_or(|w| w == y)
                    && month.is_none_or(|w| w == m)
                    && day.is_none_or(|w| w == d)
            }))
        }
        (Kind::Count, ClaimValue::Number { n, .. }) => Some(lo <= *n && *n <= hi),
        (Kind::Age, ClaimValue::Number { n, hedge, .. }) => {
            let w = match hedge {
                Hedge::Around | Hedge::Nearly => p.claim_age_about,
                Hedge::Exact | Hedge::Over | Hedge::AtLeast | Hedge::Under | Hedge::AtMost => 0.0,
            };
            Some(!(hi < n - w || lo > n + w))
        }
        (Kind::Duration, ClaimValue::Number { n, unit, hedge }) => {
            let unit = (*unit)?;
            let size = days(unit);
            let day = unit == Unit::Day;
            let (a, b) = match hedge {
                Hedge::Around => ((n - p.claim_about) * size, (n + p.claim_about) * size),
                Hedge::Nearly => (
                    (n - p.claim_nearly_under) * size,
                    n * size + if day { 0.0 } else { p.claim_nearly_over * size },
                ),
                Hedge::Over | Hedge::AtLeast => (n * size + if day { 1.0 } else { 0.0 }, INF),
                Hedge::Under | Hedge::AtMost => (0.0, n * size),
                Hedge::Exact if day => (*n, *n),
                Hedge::Exact => (
                    n * size - p.claim_round * size,
                    n * size + p.claim_round * size,
                ),
            };
            Some(!(hi < a || lo > b))
        }
        (Kind::Date | Kind::Count | Kind::Age | Kind::Duration, _) => None,
    }
}

/// `solve.consistent`: [`meets`], the interval widened first under the
/// human tolerance; an order's turned first to the claim's orientation.
pub(crate) fn consistent(
    kind: Kind,
    lo: f64,
    hi: f64,
    claim: &ClaimValue,
    p: &Params,
) -> Option<bool> {
    if let ClaimValue::Orient(o) = claim {
        let (lo, hi) = if *o == 1 { (lo, hi) } else { (-hi, -lo) };
        return meets(Kind::Order, lo, hi, claim, p);
    }
    if !p.human || kind == Kind::Order {
        return meets(kind, lo, hi, claim, p);
    }
    let big = lo.abs().max(hi.abs());
    let w = match kind {
        Kind::Duration if p.human_relative => {
            if big >= 10.0 {
                (0.10 * big).max(1.0)
            } else {
                0.10 * big
            }
        }
        Kind::Duration => (0.10 * big).max(1.0),
        Kind::Age if p.human_relative => {
            if hi > lo {
                1.0
            } else {
                0.0
            }
        }
        Kind::Age | Kind::Date => 1.0,
        Kind::Count if big > 10.0 => 0.10 * big,
        Kind::Count | Kind::Order => 0.0,
    };
    meets(kind, (lo - w).floor(), (hi + w).ceil(), claim, p)
}

#[cfg(test)]
#[path = "solve_tests.rs"]
mod tests;
