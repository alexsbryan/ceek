// SPDX-License-Identifier: AGPL-3.0-or-later
//! v0.7 §2.19 (`docs/oicp-v0.7.md`, `evidence:verify_proofs`): the proof a
//! verified claim may carry. corpus-engine-core's own, not ported: the
//! Addition the operator approved with zoracite's order c3-proof (row P1,
//! "as written", 2026-10-24), its encoding zoracite's ratified Z0 proposal
//! §3 (`spec/proposals/z0-derivation-timeline.md`) member for member, so a
//! client parses `proof` straight into its own derivation type.
//!
//! A proof is a timeline derivation: terms that each read one fact from the
//! words of one operand span, the readings those facts admit with the steps
//! that compute each, the policy it was decided under, and its conclusion
//! and grade. Its law is PL14: a verified claim carrying a proof follows
//! from it ([`proof_follows`]).
//!
//! **Encoding.** Members are written in JCS order (each struct declares its
//! fields sorted), and an optional member is absent, never `null`; the only
//! `null`s are an interval's unbounded end, a date part not read, and
//! `years`, which a timeline derivation keeps `null`. A number that may be
//! fractional is an [`Exact`] string (a decimal or `p/q`). Every closed set
//! is an enum spelled through its one table (`NAMES`), both ways, and a name
//! outside it is a decode error, never a default.

use std::fmt;

use serde::{de, Deserialize, Deserializer, Serialize, Serializer};

use crate::evidence::Span;

/// A closed set: the enum, its one spelling table, and serde through that
/// table. A name outside the table is a decode error naming the set.
macro_rules! closed_set {
    (
        $(#[$meta:meta])*
        $name:ident, $what:literal {
            $( $(#[$vmeta:meta])* $variant:ident => $spelling:literal, )+
        }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum $name {
            $( $(#[$vmeta])* $variant, )+
        }

        impl $name {
            /// The set's one spelling table: each member and its wire name.
            pub const NAMES: &'static [($name, &'static str)] = &[
                $( ($name::$variant, $spelling), )+
            ];

            /// The wire spelling.
            pub fn as_str(self) -> &'static str {
                match self {
                    $( $name::$variant => $spelling, )+
                }
            }

            /// The member a wire name spells; `None` outside the set.
            pub fn named(name: &str) -> Option<Self> {
                Self::NAMES
                    .iter()
                    .find(|(_, spelling)| *spelling == name)
                    .map(|(member, _)| *member)
            }
        }

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(self.as_str())
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let name = String::deserialize(deserializer)?;
                Self::named(&name).ok_or_else(|| {
                    de::Error::custom(format!(concat!("unknown ", $what, " `{}`"), name))
                })
            }
        }
    };
}

closed_set! {
    /// How a timeline derivation's terms combine: along a path of edges
    /// between events (a date, a duration, an age, an order), or a count
    /// over quantities. A client's derivation may name other combinations;
    /// a proof is only these two.
    Combination, "combination" {
        /// Along the fewest-edge path between the target's events.
        Path => "path",
        /// Over the target's quantities.
        Count => "count",
    }
}

closed_set! {
    /// How a term reduces its operand. A proof's terms each read one fact.
    Reduction, "reduction" {
        /// The fact one operand's words give, as read.
        Read => "read",
    }
}

closed_set! {
    /// What a proof computes.
    TargetKind, "target kind" {
        /// An event's date.
        Date => "date",
        /// The time between two events.
        Duration => "duration",
        /// A person's age at an event.
        Age => "age",
        /// Which of two events came first.
        Order => "order",
        /// A count over named quantities.
        Count => "count",
    }
}

closed_set! {
    /// How a count combines its quantities.
    Combine, "combine" {
        /// One quantity.
        Single => "single",
        /// Their sum.
        Sum => "sum",
        /// The first less the rest.
        Difference => "difference",
    }
}

closed_set! {
    /// What a read term's words give: a value (date, offset, weekday, age,
    /// age gap, number) or a link (order, same time, birth, occurrence).
    Gives, "gives" {
        /// An event's date.
        Date => "date",
        /// An event an amount of time after or before an anchor.
        Offset => "offset",
        /// An event's day of the week.
        Weekday => "weekday",
        /// A person's age at an event.
        Age => "age",
        /// How much older or younger one person is than another.
        AgeGap => "age_gap",
        /// A quantity's number.
        Number => "number",
        /// The anchor came before the event.
        Order => "order",
        /// The event and the anchor fell on the same day.
        SameTime => "same_time",
        /// The event is the person's birth.
        Birth => "birth",
        /// The words tell of one instance of the quantity.
        Occurrence => "occurrence",
    }
}

impl Gives {
    /// Whether the term reads a value (and so carries `reader`), rather than
    /// a link chosen by forced choice (and so carries `options`).
    pub fn is_value(self) -> bool {
        match self {
            Gives::Date
            | Gives::Offset
            | Gives::Weekday
            | Gives::Age
            | Gives::AgeGap
            | Gives::Number => true,
            Gives::Order | Gives::SameTime | Gives::Birth | Gives::Occurrence => false,
        }
    }

    /// The labels a term of this kind names: (required, optional).
    fn labels(self) -> (&'static [Label], &'static [Label]) {
        use Label::{Anchor, Event, Other, Person, Quantity};
        match self {
            Gives::Date => (&[Event], &[]),
            Gives::Offset => (&[Anchor, Event], &[]),
            Gives::Weekday => (&[Event], &[Anchor]),
            Gives::Age => (&[Event, Person], &[]),
            Gives::AgeGap => (&[Other, Person], &[]),
            Gives::Number => (&[Quantity], &[]),
            Gives::Order => (&[Anchor, Event], &[]),
            Gives::SameTime => (&[Anchor, Event], &[]),
            Gives::Birth => (&[Event, Person], &[]),
            Gives::Occurrence => (&[Quantity], &[]),
        }
    }
}

closed_set! {
    /// A duration's unit, and a figure's under a timeline.
    Unit, "unit" {
        /// Days.
        Day => "day",
        /// Weeks.
        Week => "week",
        /// Months.
        Month => "month",
        /// Years.
        Year => "year",
    }
}

closed_set! {
    /// Which way an offset runs from its anchor.
    OffsetDirection, "offset direction" {
        /// The event is after the anchor.
        After => "after",
        /// The event is before the anchor.
        Before => "before",
    }
}

closed_set! {
    /// Which way an age gap runs from `person` to `other`.
    AgeGapDirection, "age gap direction" {
        /// `person` is the younger.
        Younger => "younger",
        /// `person` is the older.
        Older => "older",
    }
}

closed_set! {
    /// A day of the week.
    Weekday, "weekday" {
        /// Monday.
        Monday => "monday",
        /// Tuesday.
        Tuesday => "tuesday",
        /// Wednesday.
        Wednesday => "wednesday",
        /// Thursday.
        Thursday => "thursday",
        /// Friday.
        Friday => "friday",
        /// Saturday.
        Saturday => "saturday",
        /// Sunday.
        Sunday => "sunday",
    }
}

closed_set! {
    /// Who read the fact a reading admits from a term, or the figure.
    By, "read-by" {
        /// The reader and an independent reading gave the same value.
        Agreed => "agreed",
        /// The reader's value, which the independent reading did not give.
        Reader => "reader",
        /// The independent reading's value, where it differs.
        Verifier => "verifier",
        /// An option of a forced choice, at or above the policy's floor or
        /// else the best.
        Chosen => "chosen",
        /// The term was refused and admits nothing.
        Refused => "refused",
    }
}

closed_set! {
    /// How the writer bounded the figure.
    Hedge, "hedge" {
        /// As stated.
        Exact => "exact",
        /// About, around.
        Around => "around",
        /// Nearly, almost.
        Nearly => "nearly",
        /// More than.
        Over => "over",
        /// At least.
        AtLeast => "at_least",
        /// Less than.
        Under => "under",
        /// At most.
        AtMost => "at_most",
    }
}

closed_set! {
    /// How a figure written at its precision rounds a tie.
    Rounding, "rounding" {
        /// Half away from zero.
        HalfUp => "half_up",
        /// Half to even.
        HalfEven => "half_even",
    }
}

closed_set! {
    /// Whether the figure holds under the proof's results.
    FigureOutcome, "conclusion" {
        /// It holds under every result.
        Holds => "holds",
        /// It holds under at least one result and fails under another.
        HoldsUnderAReading => "holds_under_a_reading",
        /// It fails under every result, with no value one reading alone saw
        /// on their steps (and, at grade attested, a second reading failing
        /// too).
        Fails => "fails",
        /// It fails under every result, and a value one reading alone saw is
        /// on their steps (or an attested answer's second reading does not
        /// confirm it).
        FailsUnconfirmed => "fails_unconfirmed",
        /// Nothing decides it.
        Undecided => "undecided",
    }
}

closed_set! {
    /// How the conclusion was reached. Never a verify tier.
    Grade, "grade" {
        /// One result, which reaches the target, with no value one reading
        /// alone saw on its steps.
        Proved => "proved",
        /// The first result reaches, and there is more than one result or
        /// such a value.
        ProvedUnderReadings => "proved_under_readings",
        /// No reading reaches the target, and the reader's answer stands,
        /// compared with the figure in the open.
        Attested => "attested",
    }
}

/// An exact number: a decimal (`-1.25`) or a ratio `p/q` with `q` nonzero,
/// as written. Never a float, so a client's arithmetic is exact.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
#[serde(transparent)]
pub struct Exact(String);

impl Exact {
    /// The number, if `text` is a decimal or `p/q`.
    pub fn new(text: impl Into<String>) -> Option<Self> {
        let text = text.into();
        Self::well_formed(&text).then_some(Self(text))
    }

    /// As written.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    fn well_formed(text: &str) -> bool {
        let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        let unsigned = text.strip_prefix('-').unwrap_or(text);
        match unsigned.split_once('/') {
            Some((p, q)) => digits(p) && digits(q) && q.bytes().any(|b| b != b'0'),
            None => match unsigned.split_once('.') {
                Some((whole, fraction)) => digits(whole) && digits(fraction),
                None => digits(unsigned),
            },
        }
    }
}

impl fmt::Display for Exact {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for Exact {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Exact::new(text.clone())
            .ok_or_else(|| de::Error::custom(format!("not an exact number `{text}`")))
    }
}

/// A closed interval of whole units (days for a date, a duration or an
/// order, the date as a proleptic Gregorian ordinal; whole years for an age;
/// the number for a count). `None` is an unbounded end.
pub type Interval = [Option<i64>; 2];

/// `VerifiedClaim::proof`: a timeline derivation and the operand spans its
/// terms read, by place.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Proof {
    /// The derivation.
    pub of: Derivation,
    /// The operand spans, each v0.5 §2.3's [`Span`], which dereferences
    /// through `text_endpoint` (PL1).
    pub operands: Vec<Span>,
}

/// A timeline derivation: what it computes, from which terms, over which
/// readings, under which policy, and what follows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Derivation {
    /// At grade attested: the reader's answer, as a figure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<Figure>,
    /// `path` or `count`.
    pub combination: Combination,
    /// Whether the figure holds, and how that was reached.
    pub conclusion: Conclusion,
    /// The figure as the claim states it, with its differing readings.
    pub figure: Figure,
    /// The policy it was decided under.
    pub policy: Policy,
    /// Every admitted fact per term crossed with every reading of the
    /// figure. Absent when they number more than `policy.max_readings`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub readings: Vec<Reading>,
    /// `"1"` under a timeline.
    pub scale: Exact,
    /// At grade attested: an independent second reading's answer, where one
    /// was read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second: Option<Figure>,
    /// What it computes.
    pub target: Target,
    /// The terms, each reading one operand.
    pub terms: Vec<Term>,
    /// The value the source gives, in the figure's unit and `written`'s
    /// form: the fix a client may offer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// A growth span in a client's other derivations; `null` under a
    /// timeline, always written.
    pub years: Option<Exact>,
}

/// The conclusion: whether the figure holds, and its grade.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Conclusion {
    /// Whether the figure holds under the results.
    pub figure: FigureOutcome,
    /// How. Absent only when the conclusion is `undecided` with no result
    /// reaching the target and no answer standing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grade: Option<Grade>,
}

/// A figure: the claim's value as written, or as a reading of it read it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Figure {
    /// Who read it, when it was read rather than written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<By>,
    /// The figure's differing readings; a reading's `figure` indexes this
    /// figure (0) and then these (1, 2, …).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub figures: Vec<Figure>,
    /// Its hedge.
    pub hedge: Hedge,
    /// `half_up` under a timeline.
    pub rounding: Rounding,
    /// Its unit, where it names one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<Unit>,
    /// `"0"` under a timeline: the policy sets the band.
    pub width: Exact,
    /// A decimal, an ISO 8601 date reduced to what is stated (`--05-05`),
    /// or `before`/`after` for an order.
    pub written: String,
}

/// The policy's parameters, so the arithmetic is redone under the same
/// tolerances.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    /// A source's "about N" age: N less this to N + 1 + this.
    pub age_approx: Exact,
    /// "N years apart": the birth gap N ± this many years.
    pub age_gap: Exact,
    /// The same, under the source's hedge.
    pub age_gap_approx: Exact,
    /// An attested contradiction needs a second reading failing too.
    pub attested_second: bool,
    /// The placeholder years a yearless date is placed in (non-leap, leap).
    pub bases: Vec<i32>,
    /// A claim's about/around: ± this many units.
    pub claim_about: Exact,
    /// A hedged age claim: ± this many years.
    pub claim_age_about: Exact,
    /// A claim's nearly/almost: up to this many units over.
    pub claim_nearly_over: Exact,
    /// A claim's nearly/almost: from this many units under.
    pub claim_nearly_under: Exact,
    /// An unhedged week, month or year value covers ± this many units.
    pub claim_round: Exact,
    /// A forced-choice option at or above this weight is a reading.
    pub floor: Exact,
    /// The comparison's human tolerance.
    pub human: bool,
    /// No fixed ±1 at small values under the human tolerance.
    pub human_relative: bool,
    /// The most readings decided; more is undecided.
    pub max_readings: u32,
    /// A source's "about N units": N ± this many units.
    pub offset_approx: Exact,
    /// A wholly negative duration between yearless dates is read across one
    /// year end.
    pub year_cross: bool,
    /// The most whole years apart two dates whose years are not read are
    /// taken to be.
    pub years_apart: u32,
}

/// What a proof computes, between events or over quantities named by label.
/// Nothing reads a label's words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawTarget", into = "RawTarget")]
pub enum Target {
    /// An event's date.
    Date {
        /// The event.
        event: String,
    },
    /// The time from one event to another.
    Duration {
        /// The earlier end.
        from: String,
        /// The later end.
        to: String,
    },
    /// A person's age at an event.
    Age {
        /// The event.
        event: String,
        /// The person.
        person: String,
    },
    /// That `first` came before `second`, as the claim orders them.
    Order {
        /// The claim's first.
        first: String,
        /// The claim's second.
        second: String,
    },
    /// A count over quantities.
    Count {
        /// How they combine.
        combine: Combine,
        /// The quantities, in order.
        quantities: Vec<String>,
    },
}

impl Target {
    /// Its kind.
    pub fn kind(&self) -> TargetKind {
        match self {
            Target::Date { .. } => TargetKind::Date,
            Target::Duration { .. } => TargetKind::Duration,
            Target::Age { .. } => TargetKind::Age,
            Target::Order { .. } => TargetKind::Order,
            Target::Count { .. } => TargetKind::Count,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTarget {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    combine: Option<Combine>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    event: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    first: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    from: Option<String>,
    kind: Option<TargetKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    person: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    quantities: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    second: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    to: Option<String>,
}

impl TryFrom<RawTarget> for Target {
    type Error = String;

    fn try_from(raw: RawTarget) -> Result<Self, String> {
        let kind = raw.kind.ok_or("a target names its kind")?;
        let RawTarget {
            combine,
            event,
            first,
            from,
            person,
            quantities,
            second,
            to,
            ..
        } = raw;
        let target = match kind {
            TargetKind::Date => event.clone().map(|event| Target::Date { event }),
            TargetKind::Duration => match (&from, &to) {
                (Some(from), Some(to)) => Some(Target::Duration {
                    from: from.clone(),
                    to: to.clone(),
                }),
                _ => None,
            },
            TargetKind::Age => match (&event, &person) {
                (Some(event), Some(person)) => Some(Target::Age {
                    event: event.clone(),
                    person: person.clone(),
                }),
                _ => None,
            },
            TargetKind::Order => match (&first, &second) {
                (Some(first), Some(second)) => Some(Target::Order {
                    first: first.clone(),
                    second: second.clone(),
                }),
                _ => None,
            },
            TargetKind::Count => match (combine, &quantities) {
                (Some(combine), Some(quantities)) => Some(Target::Count {
                    combine,
                    quantities: quantities.clone(),
                }),
                _ => None,
            },
        }
        .ok_or_else(|| format!("a {} target lacks one of its members", kind.as_str()))?;
        // Every member the kind does not name is absent.
        let back = RawTarget::from(target.clone());
        let present = |a: bool, b: bool| a == b;
        if present(combine.is_some(), back.combine.is_some())
            && present(event.is_some(), back.event.is_some())
            && present(first.is_some(), back.first.is_some())
            && present(from.is_some(), back.from.is_some())
            && present(person.is_some(), back.person.is_some())
            && present(quantities.is_some(), back.quantities.is_some())
            && present(second.is_some(), back.second.is_some())
            && present(to.is_some(), back.to.is_some())
        {
            Ok(target)
        } else {
            Err(format!(
                "a {} target carries a member of another kind",
                kind.as_str()
            ))
        }
    }
}

impl From<Target> for RawTarget {
    fn from(target: Target) -> Self {
        let kind = Some(target.kind());
        match target {
            Target::Date { event } => RawTarget {
                kind,
                event: Some(event),
                ..RawTarget::default()
            },
            Target::Duration { from, to } => RawTarget {
                kind,
                from: Some(from),
                to: Some(to),
                ..RawTarget::default()
            },
            Target::Age { event, person } => RawTarget {
                kind,
                event: Some(event),
                person: Some(person),
                ..RawTarget::default()
            },
            Target::Order { first, second } => RawTarget {
                kind,
                first: Some(first),
                second: Some(second),
                ..RawTarget::default()
            },
            Target::Count {
                combine,
                quantities,
            } => RawTarget {
                kind,
                combine: Some(combine),
                quantities: Some(quantities),
                ..RawTarget::default()
            },
        }
    }
}

/// One term: the fact its one operand's words give, as read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Term {
    /// The operand it reads, by place in [`Proof::operands`]; exactly one.
    pub operands: Vec<u32>,
    /// What it read.
    pub read: Read,
    /// `read`.
    pub reduction: Reduction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Label {
    Anchor,
    Event,
    Other,
    Person,
    Quantity,
}

impl Label {
    fn as_str(self) -> &'static str {
        match self {
            Label::Anchor => "anchor",
            Label::Event => "event",
            Label::Other => "other",
            Label::Person => "person",
            Label::Quantity => "quantity",
        }
    }
}

impl Read {
    /// A term of kind `gives` whose labels are those its kind names, each
    /// as `label(name, required)` gives it; any other label is absent.
    pub fn labelled<E>(
        gives: Gives,
        words: String,
        admits: Admits,
        mut label: impl FnMut(&'static str, bool) -> Result<Option<String>, E>,
    ) -> Result<Read, E> {
        let mut read = Read {
            gives,
            anchor: None,
            event: None,
            other: None,
            person: None,
            quantity: None,
            words,
            admits,
        };
        let (required, optional) = gives.labels();
        let named = required.iter().map(|&l| (l, true));
        for (l, needed) in named.chain(optional.iter().map(|&l| (l, false))) {
            *match l {
                Label::Anchor => &mut read.anchor,
                Label::Event => &mut read.event,
                Label::Other => &mut read.other,
                Label::Person => &mut read.person,
                Label::Quantity => &mut read.quantity,
            } = label(l.as_str(), needed)?;
        }
        Ok(read)
    }
}

/// What a read term's words give: its kind, the labels it relates, the
/// words, and what it admits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawRead", into = "RawRead")]
pub struct Read {
    /// What the words give.
    pub gives: Gives,
    /// The earlier event, for an offset, a weekday counted from one, an
    /// order or a same time.
    pub anchor: Option<String>,
    /// The event it places.
    pub event: Option<String>,
    /// The other person of an age gap.
    pub other: Option<String>,
    /// The person of an age, an age gap or a birth.
    pub person: Option<String>,
    /// The quantity of a number or an occurrence.
    pub quantity: Option<String>,
    /// The words that give it, a verbatim cut of its operand's `exact`.
    pub words: String,
    /// What it admits.
    pub admits: Admits,
}

/// What a read term admits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Admits {
    /// A value: the reader's, and an independent reading's where one was
    /// read. Equal, they admit one fact (`agreed`); differing, each.
    Value {
        /// The reader's.
        reader: ReadValue,
        /// The independent reading's, or none.
        verifier: Option<ReadValue>,
    },
    /// A link chosen by forced choice: each option's weight, in the order
    /// the link kind fixes (an order: 0 the anchor first, 1 the event
    /// first; a same time, birth or occurrence: 0 yes, 1 not confirmed).
    Choice {
        /// The weights, each in `[0, 1]`.
        options: Vec<Exact>,
    },
    /// Refused: it admits nothing.
    Refused,
}

/// A value as one reading read it, in its kind's shape.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum ReadValue {
    /// A date.
    Date(DateValue),
    /// An offset.
    Offset(OffsetValue),
    /// A weekday.
    Weekday(WeekdayValue),
    /// An age.
    Age(AgeValue),
    /// An age gap.
    AgeGap(AgeGapValue),
    /// A number.
    Number(NumberValue),
}

impl ReadValue {
    fn parse(gives: Gives, value: serde_json::Value) -> Result<Self, String> {
        let shaped = match gives {
            Gives::Date => serde_json::from_value(value).map(ReadValue::Date),
            Gives::Offset => serde_json::from_value(value).map(ReadValue::Offset),
            Gives::Weekday => serde_json::from_value(value).map(ReadValue::Weekday),
            Gives::Age => serde_json::from_value(value).map(ReadValue::Age),
            Gives::AgeGap => serde_json::from_value(value).map(ReadValue::AgeGap),
            Gives::Number => serde_json::from_value(value).map(ReadValue::Number),
            Gives::Order | Gives::SameTime | Gives::Birth | Gives::Occurrence => {
                return Err(format!("a {} term reads no value", gives.as_str()));
            }
        };
        shaped.map_err(|e| format!("a {} value: {e}", gives.as_str()))
    }
}

/// A date, each part `null` where the words do not give it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DateValue {
    /// The words give it only roughly.
    pub approx: bool,
    /// The day of the month.
    pub day: Option<u32>,
    /// The month, 1-12.
    pub month: Option<u32>,
    /// The year.
    pub year: Option<i32>,
}

/// An amount of time after or before an anchor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OffsetValue {
    /// The words give it only roughly.
    pub approx: bool,
    /// After or before the anchor.
    pub direction: OffsetDirection,
    /// How many units.
    pub n: Exact,
    /// The unit.
    pub unit: Unit,
}

/// A day of the week.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WeekdayValue {
    /// The day.
    pub weekday: Weekday,
}

/// An age in years.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgeValue {
    /// The words give it only roughly.
    pub approx: bool,
    /// The years.
    pub n: Exact,
}

/// How many years one person is younger or older than another.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgeGapValue {
    /// The words give it only roughly.
    pub approx: bool,
    /// Younger or older.
    pub direction: AgeGapDirection,
    /// The years.
    pub n: Exact,
}

/// A quantity's number.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NumberValue {
    /// The number.
    pub n: Exact,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRead {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    anchor: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    event: Option<String>,
    gives: Gives,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    options: Option<Vec<Exact>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    other: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    person: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    quantity: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reader: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    refused: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    verifier: Option<serde_json::Value>,
    words: String,
}

impl TryFrom<RawRead> for Read {
    type Error = String;

    fn try_from(raw: RawRead) -> Result<Self, String> {
        let gives = raw.gives;
        let (required, optional) = gives.labels();
        for (label, value) in [
            (Label::Anchor, &raw.anchor),
            (Label::Event, &raw.event),
            (Label::Other, &raw.other),
            (Label::Person, &raw.person),
            (Label::Quantity, &raw.quantity),
        ] {
            let named = required.contains(&label) || optional.contains(&label);
            if value.is_none() && required.contains(&label) {
                return Err(format!(
                    "a {} term names its {}",
                    gives.as_str(),
                    label.as_str()
                ));
            }
            if value.is_some() && !named {
                return Err(format!(
                    "a {} term names no {}",
                    gives.as_str(),
                    label.as_str()
                ));
            }
        }
        let admits = match (raw.refused, raw.reader, raw.verifier, raw.options) {
            (Some(true), None, None, None) => Admits::Refused,
            (Some(true), ..) => return Err("a refused term carries no value".into()),
            (Some(false), ..) => return Err("`refused` is true or absent".into()),
            (None, Some(reader), verifier, None) if gives.is_value() => Admits::Value {
                reader: ReadValue::parse(gives, reader)?,
                verifier: verifier.map(|v| ReadValue::parse(gives, v)).transpose()?,
            },
            (None, None, None, Some(options)) if !gives.is_value() => Admits::Choice { options },
            (None, ..) => {
                return Err(format!(
                    "a {} term carries {}",
                    gives.as_str(),
                    if gives.is_value() {
                        "`reader` (and `verifier`), never `options`"
                    } else {
                        "`options`, never `reader` or `verifier`"
                    }
                ));
            }
        };
        Ok(Read {
            gives,
            anchor: raw.anchor,
            event: raw.event,
            other: raw.other,
            person: raw.person,
            quantity: raw.quantity,
            words: raw.words,
            admits,
        })
    }
}

impl From<Read> for RawRead {
    fn from(read: Read) -> Self {
        let value = |v: ReadValue| serde_json::to_value(v).expect("a read value encodes");
        let (reader, verifier, options, refused) = match read.admits {
            Admits::Value { reader, verifier } => {
                (Some(value(reader)), verifier.map(value), None, None)
            }
            Admits::Choice { options } => (None, None, Some(options), None),
            Admits::Refused => (None, None, None, Some(true)),
        };
        RawRead {
            anchor: read.anchor,
            event: read.event,
            gives: read.gives,
            options,
            other: read.other,
            person: read.person,
            quantity: read.quantity,
            reader,
            refused,
            verifier,
            words: read.words,
        }
    }
}

/// One reading: a pick per term, an index into the figure's readings, the
/// steps that compute it, and the interval they give.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reading {
    /// The figure's reading: 0 is [`Derivation::figure`], then its
    /// `figures` in order.
    pub figure: u32,
    /// The interval the steps give in the target's unit, hulled over the
    /// placeholder years; absent when they do not reach the target.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interval: Option<Interval>,
    /// The fact each term admits under this reading, one per term.
    pub picks: Vec<Pick>,
    /// For a path, one per placeholder year; for a count, one per quantity.
    pub steps: Vec<Step>,
}

/// Which fact a reading takes from a term.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawPick", into = "RawPick")]
pub enum Pick {
    /// The value both readings agree on.
    Agreed,
    /// The reader's value, which one reading alone saw.
    Reader,
    /// The verifier's differing value.
    Verifier,
    /// A forced choice's option, by place.
    Chosen(u32),
    /// Nothing: the term was refused.
    Refused,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPick {
    by: By,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    option: Option<u32>,
}

impl TryFrom<RawPick> for Pick {
    type Error = String;

    fn try_from(raw: RawPick) -> Result<Self, String> {
        match (raw.by, raw.option) {
            (By::Chosen, Some(option)) => Ok(Pick::Chosen(option)),
            (By::Chosen, None) => Err("a chosen pick names its option".into()),
            (_, Some(_)) => Err("only a chosen pick names an option".into()),
            (By::Agreed, None) => Ok(Pick::Agreed),
            (By::Reader, None) => Ok(Pick::Reader),
            (By::Verifier, None) => Ok(Pick::Verifier),
            (By::Refused, None) => Ok(Pick::Refused),
        }
    }
}

impl From<Pick> for RawPick {
    fn from(pick: Pick) -> Self {
        let (by, option) = match pick {
            Pick::Agreed => (By::Agreed, None),
            Pick::Reader => (By::Reader, None),
            Pick::Verifier => (By::Verifier, None),
            Pick::Chosen(option) => (By::Chosen, Some(option)),
            Pick::Refused => (By::Refused, None),
        };
        RawPick { by, option }
    }
}

/// A reading's steps: a path's in one placeholder year, or one quantity's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Step {
    /// The path in one placeholder year.
    Path(PathStep),
    /// One quantity of a count.
    Count(CountStep),
}

/// The path's edges in one placeholder year, source first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathStep {
    /// The placeholder year (non-leap 1801, leap 1804 under `c2`).
    pub base: i32,
    /// The edges as traversed; absent when the target is not reached.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edges: Option<Vec<Edge>>,
}

/// One edge between events: `T(to) - T(from)` lies in `interval` days.
/// The calendar is the event `CAL`, a person's birth `birth:<person>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edge {
    /// The event it leaves.
    pub from: String,
    /// The days between them.
    pub interval: Interval,
    /// The terms it rests on, by place.
    pub terms: Vec<u32>,
    /// The event it reaches.
    pub to: String,
}

/// One quantity of a count: its interval and the terms it rests on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CountStep {
    /// From every occurrence among its stated number to none among it.
    pub interval: Interval,
    /// The quantity.
    pub quantity: String,
    /// The terms it rests on, by place.
    pub terms: Vec<u32>,
}

/// Why a proof does not follow (PL14), by the first binding that breaks.
/// Never a pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Why {
    /// A term names other than one operand, or one the proof does not hold.
    Operands,
    /// An operand's `exact` is not its held text's code points at its range
    /// (PL1, judged only where the text is held).
    Quote,
    /// A read term's words are not inside its operand's `exact`.
    Words,
    /// The readings are not those the terms admit under the policy, crossed
    /// with the figure, or the derivation is outside the shape its decision
    /// reads.
    Readings,
    /// A step does not re-solve from the facts it names, the steps do not
    /// join the target's ends, or an interval is not theirs.
    Arithmetic,
    /// The conclusion, the grade or the source's value is not the one that
    /// follows.
    Conclusion,
    /// The claim is `contradicted` without the figure failing, or
    /// `supported` without it holding under every result or under a
    /// reading.
    Verdict,
}

mod follows;
mod solve;
pub mod timeline;

pub use follows::proof_follows;
