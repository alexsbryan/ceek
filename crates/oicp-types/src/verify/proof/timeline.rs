// SPDX-License-Identifier: AGPL-3.0-or-later
//! The decision a timeline derivation's parts fix (`docs/oicp-v0.7.md`
//! §2.19): what each term admits under the policy, every admitted fact per
//! term crossed with every reading of the figure, each reading's steps and
//! interval, whether the figure holds under the results, the grade, and the
//! source's value. The instrument decides through it and PL14
//! ([`super::proof_follows`]) re-derives through it, so a proof follows
//! exactly when it states what these parts decide.
//!
//! corpus-engine-core's own: zoracite's frozen instrument
//! (`explorations/proof-distill/distill.py`: `readings`, `_step_readings`,
//! `_fact`, `_same`, `decide` at :444-526, `_with_answer`,
//! `_answer_interval`), ported unchanged in behaviour for order c3-proof
//! row P2a over the wire's types, with no code shared.

use serde::{de, Deserialize, Deserializer, Serialize, Serializer};

use super::solve::{
    self, chains, consistent, counts, date_span, days, dur_span, hull, target_value, ClaimValue,
    Extra, Fact, Params, INF, YEAR,
};
use super::{
    Admits, By, Conclusion, CountStep, Derivation, Edge, Exact, Figure, FigureOutcome, Gives,
    Grade, Interval, OffsetDirection, PathStep, Pick, Policy, ReadValue, Reading, Step, Target,
    TargetKind as Kind, Term,
};

closed_set! {
    /// The instrument's verdict, as `decide` spells it.
    Verdict, "verdict" {
        /// The figure holds under every result.
        Supported => "supported",
        /// It holds under at least one.
        SupportedUnderAReading => "supported under a reading",
        /// It fails under every result, and nothing holds the flag.
        Contradicted => "contradicted",
        /// Nothing decides it, or a flag is held.
        NotProved => "not proved",
    }
}

closed_set! {
    /// The instrument's tier: how the verdict was reached, as it spells it.
    Tier, "tier" {
        /// One result, reaching the target, with no value one reading alone saw.
        Proved => "proved",
        /// The first result reaches; more than one result, or such a value.
        ProvedUnderReadings => "proved under readings",
        /// The reader's answer, compared in the open.
        Attested => "attested",
        /// The first result reaches nothing and no answer stands.
        Reasoning => "reasoning",
    }
}

impl Tier {
    fn grade(self) -> Option<Grade> {
        match self {
            Tier::Proved => Some(Grade::Proved),
            Tier::ProvedUnderReadings => Some(Grade::ProvedUnderReadings),
            Tier::Attested => Some(Grade::Attested),
            Tier::Reasoning => None,
        }
    }
}

/// What the parts decide.
#[derive(Debug, Clone, PartialEq)]
pub struct Decision {
    /// The verdict.
    pub verdict: Verdict,
    /// The tier, where one was reached.
    pub tier: Option<Tier>,
    /// The first result's interval, or the answer's at grade attested, in
    /// the target's unit.
    pub value: Option<(f64, f64)>,
    /// Why nothing was decided, where that is said.
    pub fail: Option<&'static str>,
    /// Every reading, or none when they number more than the policy's
    /// maximum or a count's counted term was refused.
    pub readings: Option<Vec<Reading>>,
    /// The conclusion and grade.
    pub conclusion: Conclusion,
    /// The source's value in the figure's unit and written form, where the
    /// value names one.
    pub fix: Option<String>,
}

/// A derivation these parts cannot decide: a member outside the shape the
/// decision reads, or an interval the wire cannot state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shape(pub String);

fn shape<T>(why: impl Into<String>) -> Result<T, Shape> {
    Err(Shape(why.into()))
}

/// An exact number as the `f64` Python held: a decimal parsed, `p/q`
/// divided.
pub fn exact_f64(exact: &Exact) -> Option<f64> {
    let text = exact.as_str();
    match text.split_once('/') {
        Some((p, q)) => Some(p.parse::<f64>().ok()? / q.parse::<f64>().ok()?),
        None => text.parse::<f64>().ok(),
    }
}

fn number(exact: &Exact) -> Result<f64, Shape> {
    exact_f64(exact).ok_or_else(|| Shape(format!("not a number `{exact}`")))
}

/// A date's parts as a figure writes them: ISO 8601 reduced to what is
/// stated (`1897-05-05`, `1897-05`, `1897`, `--05-05`, `--05`, `---05`),
/// `1897--05` for a year and day without a month, empty for none.
pub fn written_date(year: Option<i64>, month: Option<i64>, day: Option<i64>) -> String {
    let y = year.map(|y| format!("{y:04}"));
    let m = month.map(|m| format!("{m:02}"));
    let d = day.map(|d| format!("{d:02}"));
    match (y, m, d) {
        (Some(y), Some(m), Some(d)) => format!("{y}-{m}-{d}"),
        (Some(y), Some(m), None) => format!("{y}-{m}"),
        (Some(y), None, Some(d)) => format!("{y}--{d}"),
        (Some(y), None, None) => y,
        (None, Some(m), Some(d)) => format!("--{m}-{d}"),
        (None, Some(m), None) => format!("--{m}"),
        (None, None, Some(d)) => format!("---{d}"),
        (None, None, None) => String::new(),
    }
}

type DateParts = (Option<i64>, Option<i64>, Option<i64>);

/// The parts [`written_date`] wrote; none for any other text.
pub fn parse_date(written: &str) -> Option<DateParts> {
    let n = |s: &str| -> Option<i64> {
        (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
            .then(|| s.parse().ok())
            .flatten()
    };
    let parsed = match written.split('-').collect::<Vec<_>>().as_slice() {
        [""] => (None, None, None),
        ["", "", "", d] => (None, None, Some(n(d)?)),
        ["", "", m] => (None, Some(n(m)?), None),
        ["", "", m, d] => (None, Some(n(m)?), Some(n(d)?)),
        [y] => (Some(n(y)?), None, None),
        [y, m] => (Some(n(y)?), Some(n(m)?), None),
        [y, "", d] => (Some(n(y)?), None, Some(n(d)?)),
        [y, m, d] => (Some(n(y)?), Some(n(m)?), Some(n(d)?)),
        _ => return None,
    };
    (written_date(parsed.0, parsed.1, parsed.2) == written).then_some(parsed)
}

/// The policy's numbers.
struct Numbers {
    params: Params,
    floor: f64,
    max_readings: u64,
    bases: Vec<i64>,
    years_apart: i64,
    attested_second: bool,
}

impl Numbers {
    fn of(p: &Policy) -> Result<Self, Shape> {
        Ok(Numbers {
            params: Params {
                offset_approx: number(&p.offset_approx)?,
                age_approx: number(&p.age_approx)?,
                age_gap: number(&p.age_gap)?,
                age_gap_approx: number(&p.age_gap_approx)?,
                claim_about: number(&p.claim_about)?,
                claim_nearly_under: number(&p.claim_nearly_under)?,
                claim_nearly_over: number(&p.claim_nearly_over)?,
                claim_round: number(&p.claim_round)?,
                claim_age_about: number(&p.claim_age_about)?,
                human: p.human,
                human_relative: p.human_relative,
                year_cross: p.year_cross,
            },
            floor: number(&p.floor)?,
            max_readings: u64::from(p.max_readings),
            bases: p.bases.iter().map(|&b| i64::from(b)).collect(),
            years_apart: i64::from(p.years_apart),
            attested_second: p.attested_second,
        })
    }
}

/// A figure as the claim value `consistent` reads.
fn claim_of(kind: Kind, figure: &Figure) -> Result<ClaimValue, Shape> {
    let n = || {
        Exact::new(figure.written.clone())
            .and_then(|e| exact_f64(&e))
            .ok_or_else(|| Shape(format!("a figure `{}` is not a number", figure.written)))
    };
    match kind {
        Kind::Order => match figure.written.as_str() {
            "before" => Ok(ClaimValue::Orient(1)),
            "after" => Ok(ClaimValue::Orient(-1)),
            other => shape(format!("an order's figure `{other}`")),
        },
        Kind::Date => {
            let (year, month, day) = parse_date(&figure.written)
                .ok_or_else(|| Shape(format!("a date's figure `{}`", figure.written)))?;
            Ok(ClaimValue::Date { year, month, day })
        }
        Kind::Duration if figure.unit.is_none() => shape("a duration's figure names no unit"),
        Kind::Duration | Kind::Age | Kind::Count => Ok(ClaimValue::Number {
            n: n()?,
            unit: figure.unit,
            hedge: figure.hedge,
        }),
    }
}

/// The readings of the claim the decision ranges over, each with its
/// index: an order's chosen orientations where they were read, else the
/// figure; any other kind's figure and then its differing readings.
fn claims(kind: Kind, figure: &Figure) -> Result<Vec<(u32, ClaimValue)>, Shape> {
    let all = std::iter::once(figure).chain(figure.figures.iter());
    let mut out = Vec::new();
    for (i, f) in all.enumerate() {
        if kind == Kind::Order && i == 0 && !figure.figures.is_empty() {
            continue;
        }
        out.push((i as u32, claim_of(kind, f)?));
    }
    Ok(out)
}

/// The claim as the reader's answer is compared with it: an order as the
/// claim orders it; any other kind's figure unless the verifier alone read
/// it.
fn reader_claims(kind: Kind, figure: &Figure) -> Result<Vec<ClaimValue>, Shape> {
    match kind {
        Kind::Order => Ok(vec![ClaimValue::Orient(1)]),
        Kind::Date | Kind::Duration | Kind::Age | Kind::Count => {
            if figure.by == Some(By::Verifier) {
                Ok(Vec::new())
            } else {
                Ok(vec![claim_of(kind, figure)?])
            }
        }
    }
}

/// `_answer_interval`: an answer's interval in the target's unit.
fn answer_span(kind: Kind, answer: &Figure, bases: &[i64]) -> Result<Option<(f64, f64)>, Shape> {
    match claim_of(kind, answer)? {
        ClaimValue::Orient(1) => Ok(Some((1.0, INF))),
        ClaimValue::Orient(_) => Ok(Some((-INF, -1.0))),
        ClaimValue::Date { year, month, day } => {
            let spans: Option<Vec<(f64, f64)>> = bases
                .iter()
                .map(|&b| date_span(year, month, day, b))
                .collect();
            Ok(spans.filter(|s| !s.is_empty()).map(hull))
        }
        ClaimValue::Number { n, unit, .. } => match kind {
            Kind::Duration => Ok(unit.map(|u| dur_span(n, u))),
            Kind::Age | Kind::Count | Kind::Order | Kind::Date => Ok(Some((n, n))),
        },
    }
}

/// One fact a term admits under a reading, whether one reading alone saw
/// it, and the pick that names it.
type Admitted = (Option<(Fact, bool)>, Pick);

fn label(l: &Option<String>) -> String {
    l.clone().unwrap_or_default()
}

/// `_fact`: a read value as a fact, under the term's labels.
fn fact_of(term: &Term, value: &ReadValue) -> Result<Fact, Shape> {
    let r = &term.read;
    let (fact, gives) = match value {
        ReadValue::Date(d) => (
            Fact::At {
                event: label(&r.event),
                year: d.year.map(i64::from),
                month: d.month.map(i64::from),
                day: d.day.map(i64::from),
            },
            Gives::Date,
        ),
        ReadValue::Offset(o) => (
            Fact::Offset {
                event: label(&r.event),
                anchor: label(&r.anchor),
                after: o.direction == OffsetDirection::After,
                n: number(&o.n)?,
                unit: o.unit,
                approx: o.approx,
            },
            Gives::Offset,
        ),
        ReadValue::Weekday(w) => {
            let weekday = w.weekday as i64; // Monday 0, the table's order
            let anchor = label(&r.anchor);
            let fact = if anchor.is_empty() {
                Fact::Weekday {
                    event: label(&r.event),
                    weekday,
                }
            } else {
                Fact::WeekdayAfter {
                    event: label(&r.event),
                    anchor,
                    weekday,
                }
            };
            (fact, Gives::Weekday)
        }
        ReadValue::Age(a) => (
            Fact::Age {
                person: label(&r.person),
                event: label(&r.event),
                n: number(&a.n)?,
                approx: a.approx,
            },
            Gives::Age,
        ),
        ReadValue::AgeGap(g) => (
            Fact::AgeGap {
                person: label(&r.person),
                other: label(&r.other),
                younger: g.direction == super::AgeGapDirection::Younger,
                n: number(&g.n)?,
                approx: g.approx,
            },
            Gives::AgeGap,
        ),
        ReadValue::Number(v) => (
            Fact::Number {
                quantity: label(&r.quantity),
                n: number(&v.n)?,
            },
            Gives::Number,
        ),
    };
    if gives != r.gives {
        return shape(format!(
            "a {} term reads a {} value",
            r.gives.as_str(),
            gives.as_str()
        ));
    }
    Ok(fact)
}

/// `_same`: two readings of one value agree, exact on the members that
/// matter; a date's part either reading leaves unread agrees.
pub fn same(a: &ReadValue, b: &ReadValue) -> bool {
    let part = |x: Option<i64>, y: Option<i64>| x.is_none() || y.is_none() || x == y;
    match a {
        ReadValue::Date(x) => matches!(b, ReadValue::Date(y)
            if part(x.year.map(i64::from), y.year.map(i64::from))
                && part(x.month.map(i64::from), y.month.map(i64::from))
                && part(x.day.map(i64::from), y.day.map(i64::from))),
        ReadValue::Offset(x) => matches!(b, ReadValue::Offset(y)
            if x.n == y.n && x.unit == y.unit && x.direction == y.direction),
        ReadValue::Weekday(x) => matches!(b, ReadValue::Weekday(y) if x == y),
        ReadValue::Age(x) => matches!(b, ReadValue::Age(y) if x.n == y.n),
        ReadValue::AgeGap(x) => {
            matches!(b, ReadValue::AgeGap(y) if x.n == y.n && x.direction == y.direction)
        }
        ReadValue::Number(x) => matches!(b, ReadValue::Number(y) if x.n == y.n),
    }
}

/// `readings`: a forced choice's options at or above the floor, best
/// first (ties in order), else its best.
pub fn chosen(weights: &[f64], floor: f64) -> Vec<usize> {
    if weights.is_empty() {
        return Vec::new();
    }
    let mut idx: Vec<usize> = (0..weights.len())
        .filter(|&i| weights[i] >= floor)
        .collect();
    idx.sort_by(|&a, &b| {
        weights[b]
            .partial_cmp(&weights[a])
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    if idx.is_empty() {
        let mut best = 0;
        for (i, w) in weights.iter().enumerate() {
            if *w > weights[best] {
                best = i;
            }
        }
        idx.push(best);
    }
    idx
}

/// `_step_readings`: what one term admits.
fn admits(term: &Term, floor: f64) -> Result<Vec<Admitted>, Shape> {
    let r = &term.read;
    match &r.admits {
        Admits::Refused => Ok(vec![(None, Pick::Refused)]),
        Admits::Value { reader, verifier } => {
            let mine = fact_of(term, reader)?;
            match verifier {
                Some(theirs) if same(reader, theirs) => {
                    Ok(vec![(Some((mine, false)), Pick::Agreed)])
                }
                Some(theirs) => Ok(vec![
                    (Some((mine, true)), Pick::Reader),
                    (Some((fact_of(term, theirs)?, false)), Pick::Verifier),
                ]),
                None => Ok(vec![(Some((mine, true)), Pick::Reader)]),
            }
        }
        Admits::Choice { options } => {
            let weights: Vec<f64> = options.iter().map(number).collect::<Result<_, _>>()?;
            let (event, anchor) = (label(&r.event), label(&r.anchor));
            let mut out = Vec::new();
            for i in chosen(&weights, floor) {
                let fact = match r.gives {
                    Gives::Order if i == 0 => Some(Fact::Order {
                        first: anchor.clone(),
                        second: event.clone(),
                    }),
                    Gives::Order => Some(Fact::Order {
                        first: event.clone(),
                        second: anchor.clone(),
                    }),
                    Gives::SameTime | Gives::Birth | Gives::Occurrence if i == 1 => None,
                    Gives::SameTime => Some(Fact::SameTime {
                        event: event.clone(),
                        anchor: anchor.clone(),
                    }),
                    Gives::Birth => Some(Fact::Birth {
                        event: event.clone(),
                        person: label(&r.person),
                    }),
                    Gives::Occurrence => Some(Fact::Occurrence {
                        quantity: label(&r.quantity),
                        key: term.operands.first().copied().unwrap_or(u32::MAX),
                    }),
                    Gives::Date
                    | Gives::Offset
                    | Gives::Weekday
                    | Gives::Age
                    | Gives::AgeGap
                    | Gives::Number => {
                        return shape(format!("a {} term carries options", r.gives.as_str()))
                    }
                };
                out.push((fact.map(|f| (f, false)), Pick::Chosen(i as u32)));
            }
            if out.is_empty() {
                out.push((None, Pick::Refused));
            }
            Ok(out)
        }
    }
}

/// An interval end on the wire: ±[`INF`] is unbounded; any other end is a
/// whole number of units.
fn end(v: f64) -> Result<Option<i64>, Shape> {
    if v.abs() == INF {
        Ok(None)
    } else if v.fract() == 0.0 && v.is_finite() {
        Ok(Some(v as i64))
    } else {
        shape(format!("an interval end {v} is not a whole number"))
    }
}

fn interval(lo: f64, hi: f64) -> Result<Interval, Shape> {
    Ok([end(lo)?, end(hi)?])
}

/// One reading's steps: its path in each placeholder year, or each counted
/// quantity's interval, the facts named by their terms.
fn steps(target: &Target, facts: &[Fact], idx: &[usize], n: &Numbers) -> Result<Vec<Step>, Shape> {
    let term = |i: &usize| idx[*i] as u32;
    match target {
        Target::Count { quantities, .. } => {
            let val = counts(facts);
            let mut out = Vec::new();
            for q in quantities {
                if let Some(c) = val.get(q.as_str()) {
                    out.push(Step::Count(CountStep {
                        interval: interval(c.lo, c.hi)?,
                        quantity: q.clone(),
                        terms: c.facts.iter().map(term).collect(),
                    }));
                }
            }
            Ok(out)
        }
        Target::Date { .. }
        | Target::Duration { .. }
        | Target::Age { .. }
        | Target::Order { .. } => {
            let edge = |e: &solve::EdgeOf| {
                Ok(Edge {
                    from: e.from.clone(),
                    interval: interval(e.lo, e.hi)?,
                    terms: e.facts.iter().map(term).collect(),
                    to: e.to.clone(),
                })
            };
            let chains = chains(target, facts, &n.bases, &n.params);
            n.bases
                .iter()
                .zip(chains)
                .map(|(&base, chain)| {
                    Ok(Step::Path(PathStep {
                        base: base as i32,
                        edges: chain.map(|c| c.iter().map(edge).collect()).transpose()?,
                    }))
                })
                .collect()
        }
    }
}

/// One result of the decision.
#[derive(Debug, Clone)]
struct Result1 {
    reached: bool,
    value: (f64, f64),
    consistent: Option<bool>,
    unconfirmed: bool,
    year_unread: bool,
}

/// `True if any(oks) else None if None in oks else False`.
fn any_of(oks: &[Option<bool>]) -> Option<bool> {
    if oks.contains(&Some(true)) {
        Some(true)
    } else if oks.contains(&None) {
        None
    } else {
        Some(false)
    }
}

/// The decision before the reader's answer is weighed.
struct Derived {
    verdict: Verdict,
    tier: Option<Tier>,
    value: Option<(f64, f64)>,
    fail: Option<&'static str>,
    held: bool,
    year_unread: bool,
}

/// `decide` (`distill.py` :444-526) over a derivation's target, terms,
/// figure, policy, answer and second reading, then `_with_answer`. Its
/// readings, conclusion and value are not read: they are what this decides.
pub fn decide(parts: &Derivation) -> Result<Decision, Shape> {
    let n = Numbers::of(&parts.policy)?;
    let kind = parts.target.kind();
    let compiled: Vec<Vec<Admitted>> = parts
        .terms
        .iter()
        .map(|t| admits(t, n.floor))
        .collect::<Result<_, _>>()?;
    let claims = claims(kind, &parts.figure)?;
    if let Target::Count { quantities, .. } = &parts.target {
        let counted_refused = parts.terms.iter().any(|t| {
            t.read.admits == Admits::Refused
                && t.read
                    .quantity
                    .as_ref()
                    .is_some_and(|q| quantities.contains(q))
        });
        if counted_refused {
            // A count rests on every member it lists.
            let derived = Derived {
                verdict: Verdict::NotProved,
                tier: Some(Tier::Reasoning),
                value: None,
                fail: Some("a counted step not read"),
                held: false,
                year_unread: false,
            };
            return with_answer(parts, kind, &n, derived, None);
        }
    }
    let total = compiled
        .iter()
        .map(Vec::len)
        .chain([claims.len()])
        .fold(1u64, |acc, k| acc.saturating_mul(k as u64));
    if total > n.max_readings {
        return Ok(Decision {
            verdict: Verdict::NotProved,
            tier: None,
            value: None,
            fail: Some("too many readings"),
            readings: None,
            conclusion: Conclusion {
                figure: FigureOutcome::Undecided,
                grade: None,
            },
            fix: None,
        });
    }

    let mut readings = Vec::new();
    let mut results: Vec<Result1> = Vec::new();
    // itertools.product: the last factor (the claim's readings) fastest.
    let radix: Vec<usize> = compiled
        .iter()
        .map(Vec::len)
        .chain([claims.len()])
        .collect();
    let mut at = vec![0usize; radix.len()];
    for _ in 0..total {
        let mut facts = Vec::new();
        let mut unconfirmed = Vec::new();
        let mut idx = Vec::new();
        let mut picks = Vec::new();
        for (t, options) in compiled.iter().enumerate() {
            let (fact, pick) = &options[at[t]];
            picks.push(*pick);
            if let Some((f, u)) = fact {
                facts.push(f.clone());
                unconfirmed.push(*u);
                idx.push(t);
            }
        }
        let (figure, claim) = &claims[at[radix.len() - 1]];
        let tv = target_value(&parts.target, &facts, &n.bases, &n.params);
        readings.push(Reading {
            figure: *figure,
            interval: tv.as_ref().map(|v| interval(v.lo, v.hi)).transpose()?,
            picks,
            steps: steps(&parts.target, &facts, &idx, &n)?,
        });
        match tv {
            None => results.push(Result1 {
                reached: false,
                value: (0.0, 0.0),
                consistent: None,
                unconfirmed: false,
                year_unread: false,
            }),
            Some(tv) => {
                let mut ok = consistent(kind, tv.lo, tv.hi, claim, &n.params);
                let unconf = tv.support.iter().any(|&i| unconfirmed[i]);
                let year_unread = matches!(tv.extra, Extra::YearUnread(_));
                if let (Extra::YearUnread(bases), ClaimValue::Date { year, month, day }) =
                    (&tv.extra, claim)
                {
                    // The month and day in each placeholder year; a year the
                    // claim states is not read.
                    let yearless = ClaimValue::Date {
                        year: None,
                        month: *month,
                        day: *day,
                    };
                    let oks: Vec<Option<bool>> = bases
                        .iter()
                        .map(|&(lo, hi)| consistent(kind, lo, hi, &yearless, &n.params))
                        .collect();
                    let any = any_of(&oks);
                    ok = if any == Some(true) && year.is_some_and(|y| y != 0) {
                        None
                    } else {
                        any
                    };
                }
                results.push(Result1 {
                    reached: true,
                    value: (tv.lo, tv.hi),
                    consistent: ok,
                    unconfirmed: unconf,
                    year_unread,
                });
                if tv.extra == Extra::Period {
                    // The same dates a whole number of years further apart.
                    let oks: Vec<Option<bool>> = (-n.years_apart..=n.years_apart)
                        .filter(|&k| k != 0)
                        .map(|k| {
                            let shift = k as f64 * YEAR;
                            consistent(kind, tv.lo + shift, tv.hi + shift, claim, &n.params)
                        })
                        .collect();
                    let mut again = results[results.len() - 1].clone();
                    again.consistent = any_of(&oks);
                    results.push(again);
                }
            }
        }
        for d in (0..radix.len()).rev() {
            at[d] += 1;
            if at[d] < radix[d] {
                break;
            }
            at[d] = 0;
        }
    }

    let decided: Vec<&Result1> = results
        .iter()
        .filter(|r| r.reached && r.consistent.is_some())
        .collect();
    let mut verdict = Verdict::NotProved;
    let mut held = false;
    if !decided.is_empty() && decided.len() == results.len() {
        if decided.iter().all(|r| r.consistent == Some(false)) {
            if decided.iter().any(|r| r.unconfirmed) {
                held = true; // a flag needs more than a silence
            } else {
                verdict = Verdict::Contradicted;
            }
        } else if decided.iter().all(|r| r.consistent == Some(true)) {
            verdict = Verdict::Supported;
        } else {
            verdict = Verdict::SupportedUnderAReading;
        }
    } else if results
        .iter()
        .any(|r| r.reached && r.consistent == Some(true))
    {
        verdict = Verdict::SupportedUnderAReading;
    }
    let top = &results[0];
    let tier = if !top.reached {
        Tier::Reasoning
    } else if results.len() == 1 && !top.unconfirmed {
        Tier::Proved
    } else {
        Tier::ProvedUnderReadings
    };
    // An unreached result reads no year and holds no value.
    let derived = Derived {
        verdict,
        tier: Some(tier),
        value: top.reached.then_some(top.value),
        fail: None,
        held,
        year_unread: top.year_unread,
    };
    with_answer(parts, kind, &n, derived, Some(readings))
}

/// `_with_answer`: where nothing compiled, the reader's answer stands as
/// attested; where a proof compiled, it decides. An attested value flags
/// only when an independent second reading contradicts the claim too.
fn with_answer(
    parts: &Derivation,
    kind: Kind,
    n: &Numbers,
    mut d: Derived,
    readings: Option<Vec<Reading>>,
) -> Result<Decision, Shape> {
    let proved = matches!(d.tier, Some(Tier::Proved | Tier::ProvedUnderReadings));
    let mut attested_answer = None;
    if !proved {
        let claims = reader_claims(kind, &parts.figure)?;
        let av = match &parts.answer {
            Some(a) => answer_span(kind, a, &n.bases)?,
            None => None,
        };
        if let (Some(av), false) = (av, claims.is_empty()) {
            let against = |v: (f64, f64), c| consistent(kind, v.0, v.1, c, &n.params);
            let oks: Vec<Option<bool>> = claims.iter().map(|c| against(av, c)).collect();
            d.tier = Some(Tier::Attested);
            d.value = Some(av);
            d.held = false;
            d.verdict = if oks.iter().all(|o| *o == Some(true)) {
                Verdict::Supported
            } else if oks.iter().all(|o| *o == Some(false)) {
                Verdict::Contradicted
            } else {
                Verdict::SupportedUnderAReading
            };
            if d.verdict == Verdict::Contradicted && n.attested_second {
                let sv = match &parts.second {
                    Some(s) => answer_span(kind, s, &n.bases)?,
                    None => None,
                };
                let confirmed =
                    sv.is_some_and(|sv| claims.iter().all(|c| against(sv, c) == Some(false)));
                if !confirmed {
                    d.verdict = Verdict::NotProved;
                    d.held = true;
                }
            }
            attested_answer = parts.answer.as_ref();
        }
    }
    let figure = match d.verdict {
        Verdict::Supported => FigureOutcome::Holds,
        Verdict::SupportedUnderAReading => FigureOutcome::HoldsUnderAReading,
        Verdict::Contradicted => FigureOutcome::Fails,
        Verdict::NotProved if d.held => FigureOutcome::FailsUnconfirmed,
        Verdict::NotProved => FigureOutcome::Undecided,
    };
    let fix = d
        .value
        .and_then(|v| fix(kind, &parts.figure, attested_answer, d.year_unread, v));
    Ok(Decision {
        verdict: d.verdict,
        tier: d.tier,
        value: d.value,
        fail: d.fail,
        readings,
        conclusion: Conclusion {
            figure,
            grade: d.tier.and_then(Tier::grade),
        },
        fix,
    })
}

/// The source's value in the figure's unit and written form, where the
/// interval names one: a duration whose ends round (half up) to one whole
/// number of the figure's unit; an age or count of one number; a date of
/// one day (its month and day where no year was read, or an attested
/// answer's day as written); an order's sign.
fn fix(
    kind: Kind,
    figure: &Figure,
    answer: Option<&Figure>,
    year_unread: bool,
    (lo, hi): (f64, f64),
) -> Option<String> {
    let whole = |v: f64| (v.is_finite() && v.fract() == 0.0).then(|| format!("{}", v as i64));
    match kind {
        Kind::Duration => {
            let size = figure.unit.map_or(1.0, days);
            let (a, b) = ((lo / size + 0.5).floor(), (hi / size + 0.5).floor());
            if a == b {
                whole(a)
            } else {
                None
            }
        }
        Kind::Age | Kind::Count => {
            if lo == hi {
                whole(lo)
            } else {
                None
            }
        }
        Kind::Date => match answer {
            Some(a) => match parse_date(&a.written) {
                Some((_, Some(_), Some(_))) => Some(a.written.clone()),
                Some(_) | None => None,
            },
            None if lo == hi => {
                let (y, m, d) = solve::from_ordinal(lo as i64)?;
                Some(written_date((!year_unread).then_some(y), Some(m), Some(d)))
            }
            None => None,
        },
        Kind::Order => {
            if lo > 0.0 {
                Some("before".to_string())
            } else if hi < 0.0 {
                Some("after".to_string())
            } else {
                None
            }
        }
    }
}

#[cfg(test)]
#[path = "timeline_tests.rs"]
mod tests;
