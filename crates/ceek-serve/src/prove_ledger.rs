// SPDX-License-Identifier: AGPL-3.0-or-later
//! The reader's proposal and the verifier's ledger, as the frozen
//! instrument records them (`explorations/proof-distill/distill.py`:
//! `propose`, `ask`), read into a proof's parts: its target, a term per
//! step, the figure with its differing readings, and the reader's answer
//! and second reading. Each rule here is `distill.py`'s on the shapes the
//! instrument records; a member outside them (a label that is not a
//! string, a number that is not one, a step kind outside the closed set)
//! is [`Outside`], named, never read as Python's duck typing would. So is
//! a shape the recorded runs never hold where Python would read it
//! loosely: a verifier's value that is no fact, a non-integer claim or
//! answer number, an order's `first` that is not a label.

use serde_json::{Map, Value};

use oicp_types::verify::proof::timeline::{chosen, exact_f64, same, written_date};
use oicp_types::verify::proof::{
    Admits, AgeGapDirection, AgeGapValue, AgeValue, By, Combine, DateValue, Exact, Figure, Gives,
    Hedge, NumberValue, OffsetDirection, OffsetValue, Read, ReadValue, Rounding, Target, Unit,
    Weekday, WeekdayValue,
};

/// A recorded member outside the shapes this reading holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outside(pub String);

fn outside<T>(why: impl Into<String>) -> Result<T, Outside> {
    Err(Outside(why.into()))
}

/// Python's truthiness of a JSON value.
pub(crate) fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|x| x != 0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
    }
}

/// Python's `str()` of a JSON scalar, as `_same` compares it.
pub(crate) fn py_str(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => "None".into(),
        Some(Value::Bool(true)) => "True".into(),
        Some(Value::Bool(false)) => "False".into(),
        Some(Value::Number(n)) => match exact(n) {
            Some(e) => e.as_str().to_string(),
            None => n.to_string(),
        },
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    }
}

/// A JSON number as Python's `str()` writes it, if that is an exact
/// decimal: an integer's digits, a float's shortest repr (`3.0`, `0.5`).
fn exact(n: &serde_json::Number) -> Option<Exact> {
    if n.is_i64() || n.is_u64() {
        return Exact::new(n.to_string());
    }
    let f = n.as_f64()?;
    let text = format!("{f:?}");
    if text.contains(['e', 'E']) || !f.is_finite() {
        return None;
    }
    Exact::new(text)
}

/// A number member: a JSON number (never a bool or a string).
pub(crate) fn number(v: Option<&Value>) -> Option<Exact> {
    v.and_then(Value::as_number).and_then(exact)
}

/// An `int`-or-`None` member (a date's part).
fn part(v: Option<&Value>) -> Result<Option<i64>, ()> {
    match v.filter(|v| !v.is_null()) {
        None => Ok(None),
        Some(v) => v.as_i64().map(Some).ok_or(()),
    }
}

/// An integer member, where Python compares or truncates a number: any
/// other is [`Outside`].
fn integer(what: &str, v: Option<&Value>) -> Result<i64, Outside> {
    v.and_then(Value::as_i64)
        .ok_or_else(|| Outside(format!("{what} {v:?} is not an integer")))
}

/// A label: a string, or absent (the empty string, which no target names).
fn label(v: Option<&Value>) -> Result<String, Outside> {
    match v {
        None | Some(Value::Null) => Ok(String::new()),
        Some(Value::String(s)) => Ok(s.clone()),
        Some(other) => outside(format!("a label {other} is not a string")),
    }
}

fn unit(v: Option<&Value>) -> Option<Unit> {
    let text = py_str(v);
    Unit::named(text.trim_end_matches('s'))
}

fn object(v: Option<&Value>) -> Option<&Map<String, Value>> {
    v.and_then(Value::as_object)
}

/// An independent reading as recorded (`r.get("verifier") or {"none":
/// True}`): none when absent, falsy or `none`.
fn verifier(v: Option<&Value>) -> Result<Option<&Map<String, Value>>, Outside> {
    match v {
        v if !truthy(v) => Ok(None),
        Some(Value::Object(o)) if truthy(o.get("none")) => Ok(None),
        Some(Value::Object(o)) => Ok(Some(o)),
        Some(other) => outside(format!("a verifier's reading {other}")),
        None => Ok(None),
    }
}

/// A forced choice's weights (`choice.p`), none where it is falsy.
fn weights(choice: Option<&Value>) -> Result<Vec<Exact>, Outside> {
    match object(choice).and_then(|c| c.get("p")) {
        p if !truthy(p) => Ok(Vec::new()),
        Some(Value::Array(ws)) => ws
            .iter()
            .map(|w| number(Some(w)).ok_or_else(|| Outside(format!("a choice's weight {w}"))))
            .collect(),
        Some(other) => outside(format!("a choice's weights {other}")),
        None => Ok(Vec::new()),
    }
}

/// The proposal's target, its labels as written (an absent one empty).
pub(crate) fn target(t: &Map<String, Value>) -> Result<Target, Outside> {
    let get = |k: &str| label(t.get(k));
    match t.get("kind").and_then(Value::as_str) {
        Some("duration") => Ok(Target::Duration {
            from: get("from")?,
            to: get("to")?,
        }),
        Some("date") => Ok(Target::Date {
            event: get("event")?,
        }),
        Some("age") => Ok(Target::Age {
            event: get("event")?,
            person: get("person")?,
        }),
        Some("order") => Ok(Target::Order {
            first: get("first")?,
            second: get("second")?,
        }),
        Some("count") => {
            let quantities = match t.get("quantities") {
                q if !truthy(q) => Vec::new(),
                Some(Value::Array(qs)) => qs
                    .iter()
                    .map(|q| label(Some(q)))
                    .collect::<Result<_, _>>()?,
                Some(other) => return outside(format!("quantities {other}")),
                None => Vec::new(),
            };
            let combine = match t.get("combine") {
                None => Combine::Single,
                Some(v) => v
                    .as_str()
                    .and_then(Combine::named)
                    .ok_or_else(|| Outside(format!("a count's combine {v}")))?,
            };
            Ok(Target::Count {
                combine,
                quantities,
            })
        }
        other => outside(format!("a target of kind {other:?}")),
    }
}

/// A step's value as one reading read it, as `_fact` would take it; none
/// where `_fact` raises (a missing or malformed member).
fn read_value(
    gives: Gives,
    v: &Map<String, Value>,
    direction: Option<&Value>,
    approx: bool,
) -> Option<ReadValue> {
    match gives {
        Gives::Date => Some(ReadValue::Date(DateValue {
            approx,
            day: part(v.get("day"))
                .ok()?
                .map(u32::try_from)
                .transpose()
                .ok()?,
            month: part(v.get("month"))
                .ok()?
                .map(u32::try_from)
                .transpose()
                .ok()?,
            year: part(v.get("year"))
                .ok()?
                .map(i32::try_from)
                .transpose()
                .ok()?,
        })),
        Gives::Offset => Some(ReadValue::Offset(OffsetValue {
            approx,
            // `== "after"` in solve.edges: anything else runs before.
            direction: if direction.and_then(Value::as_str) == Some("after") {
                OffsetDirection::After
            } else {
                OffsetDirection::Before
            },
            n: number(v.get("n"))?,
            unit: unit(Some(v.get("unit")?))?,
        })),
        Gives::Weekday => {
            let day = py_str(Some(v.get("weekday")?)).to_lowercase();
            Some(ReadValue::Weekday(WeekdayValue {
                weekday: Weekday::named(&day)?,
            }))
        }
        Gives::Age => Some(ReadValue::Age(AgeValue {
            approx,
            n: number(v.get("n"))?,
        })),
        Gives::AgeGap => Some(ReadValue::AgeGap(AgeGapValue {
            approx,
            // `== "younger"` in solve.edges: anything else is older.
            direction: if direction.and_then(Value::as_str) == Some("younger") {
                AgeGapDirection::Younger
            } else {
                AgeGapDirection::Older
            },
            n: number(v.get("n"))?,
        })),
        Gives::Number => Some(ReadValue::Number(NumberValue {
            n: number(v.get("n"))?,
        })),
        Gives::Order | Gives::SameTime | Gives::Birth | Gives::Occurrence => None,
    }
}

/// `_same` on the recorded values, `b` a verifier's: exact on the members
/// that matter, a date's part either leaves unread agreeing.
fn same_raw(gives: Gives, a: &Map<String, Value>, b: &Map<String, Value>) -> bool {
    let s = |m: &Map<String, Value>, k: &str| {
        py_str(m.get(k))
            .to_lowercase()
            .trim_end_matches('s')
            .to_string()
    };
    match gives {
        Gives::Date => ["year", "month", "day"].iter().all(|k| {
            let (x, y) = (a.get(*k), b.get(*k));
            let (x, y) = (x.filter(|v| !v.is_null()), y.filter(|v| !v.is_null()));
            x.is_none() || y.is_none() || x == y
        }),
        Gives::Weekday => {
            let w = |m: &Map<String, Value>| match m.get("weekday") {
                None => String::new(),
                v => py_str(v).to_lowercase(),
            };
            w(a) == w(b)
        }
        Gives::Offset => ["n", "unit", "direction"]
            .iter()
            .all(|k| s(a, k) == s(b, k)),
        Gives::Age | Gives::Number => s(a, "n") == s(b, "n"),
        Gives::AgeGap => ["n", "direction"].iter().all(|k| s(a, k) == s(b, k)),
        Gives::Order | Gives::SameTime | Gives::Birth | Gives::Occurrence => false,
    }
}

/// One step's term (`_step_readings`' input): what it reads and what it
/// admits. A ledger refusal and a reader's value `_fact` cannot take are
/// both refused. Where the wire's typed agreement is not `_same`'s on the
/// recorded values, the term is outside what a proof states.
pub(crate) fn read(st: &Map<String, Value>, r: &Map<String, Value>) -> Result<Read, Outside> {
    let gives_name = py_str(r.get("gives"));
    let Some(gives) = Gives::named(&gives_name) else {
        return outside(format!("a step gives {gives_name:?}"));
    };
    let words = st
        .get("words")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let empty = Map::new();
    let mine = object(st.get("value")).unwrap_or(&empty);
    let reader = read_value(gives, mine, st.get("direction"), truthy(st.get("approx")));
    let admits = match reader {
        _ if truthy(r.get("fail")) => Admits::Refused,
        _ if !gives.is_value() => Admits::Choice {
            options: weights(r.get("choice"))?,
        },
        None => Admits::Refused,
        Some(reader) => {
            let verifier = match verifier(r.get("verifier"))? {
                None => None,
                Some(theirs) => {
                    let direction = match theirs.get("direction") {
                        d if truthy(d) => d,
                        _ => st.get("direction"),
                    };
                    let v = read_value(gives, theirs, direction, truthy(theirs.get("approx")))
                        .ok_or_else(|| Outside(format!("a verifier's value {theirs:?}")))?;
                    let mut mine = mine.clone();
                    mine.insert(
                        "direction".into(),
                        st.get("direction").cloned().unwrap_or(Value::Null),
                    );
                    if same_raw(gives, &mine, theirs) != same(&reader, &v) {
                        return outside("an agreement that is not the wire's");
                    }
                    Some(v)
                }
            };
            Admits::Value { reader, verifier }
        }
    };
    Read::labelled(gives, words, admits, |name, required| {
        if required || truthy(st.get(name)) {
            label(st.get(name)).map(Some)
        } else {
            Ok(None)
        }
    })
}

/// `_as_claim`: `{"n", "unit", "hedge"}`, `{"date": {...}, "hedge"}` or
/// `{"n", "hedge"}`, the hedge as recorded; none where it raises.
fn as_claim(kind: &str, v: &Map<String, Value>) -> Option<Value> {
    let hedge = v.get("hedge").cloned().unwrap_or(Value::Null);
    let value = match kind {
        "date" => serde_json::json!({
            "date": {
                "year": v.get("year").cloned().unwrap_or(Value::Null),
                "month": v.get("month").cloned().unwrap_or(Value::Null),
                "day": v.get("day").cloned().unwrap_or(Value::Null),
            },
            "hedge": hedge,
        }),
        "duration" => serde_json::json!({
            "n": v.get("n")?.clone(),
            "unit": py_str(Some(v.get("unit")?)).trim_end_matches('s'),
            "hedge": hedge,
        }),
        _ => serde_json::json!({"n": v.get("n")?.clone(), "hedge": hedge}),
    };
    Some(value)
}

/// The hedge as the wire states it, by the class `solve._consistent`
/// applies: an age widens for about, nearly and almost only, so an age's
/// around, some or roughly is exact.
fn hedge(kind: &str, h: &Value) -> Hedge {
    match h.as_str() {
        Some("about") => Hedge::Around,
        Some("around" | "some" | "roughly") if kind == "age" => Hedge::Exact,
        Some("around" | "some" | "roughly") => Hedge::Around,
        Some("nearly" | "almost") => Hedge::Nearly,
        Some("more than" | "over" | "upwards of") => Hedge::Over,
        Some("less than" | "under" | "within") => Hedge::Under,
        Some(_) | None => Hedge::Exact,
    }
}

fn figure(written: String, unit: Option<Unit>, hedge: Hedge, by: Option<By>) -> Figure {
    Figure {
        by,
        figures: Vec::new(),
        hedge,
        rounding: Rounding::HalfUp,
        unit,
        width: Exact::new("0").expect("0 is exact"),
        written,
    }
}

/// A raw claim as a figure.
fn claim_figure(kind: &str, c: &Value, by: By) -> Result<Figure, Outside> {
    let v = c.as_object().expect("a claim is an object");
    let h = hedge(kind, v.get("hedge").unwrap_or(&Value::Null));
    match kind {
        "date" => {
            let d = object(v.get("date")).expect("a date claim has its date");
            let p = |k: &str| {
                part(d.get(k)).map_err(|()| Outside(format!("a claim's {k} {:?}", d.get(k))))
            };
            let (year, month, day) = (p("year")?, p("month")?, p("day")?);
            if year.is_some_and(|y| y < 0) {
                return outside("a claim's year before 0");
            }
            Ok(figure(written_date(year, month, day), None, h, Some(by)))
        }
        "duration" => {
            let n = integer("a claim's n", v.get("n"))?;
            let u = Unit::named(v.get("unit").and_then(Value::as_str).unwrap_or_default())
                .ok_or_else(|| Outside(format!("a claim's unit {:?}", v.get("unit"))))?;
            Ok(figure(n.to_string(), Some(u), h, Some(by)))
        }
        _ => {
            let n = integer("a claim's n", v.get("n"))?;
            Ok(figure(
                n.to_string(),
                (kind == "age").then_some(Unit::Year),
                h,
                Some(by),
            ))
        }
    }
}

/// `_claim_readings` as a figure with its differing readings, in the order
/// the decision ranges over them; none where no claim value was read. An
/// order's figure is the claim's own order (`before`), and the
/// orientations the independent reading of the claim chose follow it.
pub(crate) fn claim(
    kind: &str,
    proposal: &Map<String, Value>,
    led_claim: Option<&Map<String, Value>>,
    floor: f64,
) -> Result<Option<Figure>, Outside> {
    let empty = Map::new();
    let c = led_claim.unwrap_or(&empty);
    if kind == "order" {
        let mut f = figure("before".into(), None, Hedge::Exact, Some(By::Reader));
        if truthy(c.get("choice")) {
            let weights = weights(c.get("choice"))?;
            let weights: Vec<f64> = weights.iter().filter_map(exact_f64).collect();
            let rs = chosen(&weights, floor);
            if rs.is_empty() {
                return Ok(None);
            }
            f.figures = rs
                .into_iter()
                .map(|i| {
                    let written = if i == 0 { "before" } else { "after" };
                    figure(written.into(), None, Hedge::Exact, Some(By::Chosen))
                })
                .collect();
        }
        return Ok(Some(f));
    }
    // `{"duration": {...}, "hedge"}` and `{"count": 3, "hedge"}` as well
    // as `{..., "hedge"}`; a value that is no object is no reading.
    let mut mine = object(proposal.get("claim_value"))
        .cloned()
        .unwrap_or_default();
    let hedge = (
        "hedge".to_string(),
        mine.get("hedge").cloned().unwrap_or(Value::Null),
    );
    match mine.get(kind).cloned() {
        Some(Value::Object(inner)) => mine = inner.into_iter().chain([hedge]).collect(),
        Some(n @ Value::Number(_)) => mine = Map::from_iter([("n".to_string(), n), hedge]),
        Some(_) | None => {}
    }
    let reader = as_claim(kind, &mine);
    let verifier = verifier(c.get("verifier"))?.and_then(|theirs| as_claim(kind, theirs));
    let mut out: Vec<(Value, By)> = Vec::new();
    match (reader, verifier) {
        (Some(r), Some(v)) if r == v => out.push((r, By::Agreed)),
        (Some(r), Some(v)) => {
            out.push((r, By::Reader));
            out.push((v, By::Verifier));
        }
        (Some(r), None) => out.push((r, By::Reader)),
        (None, Some(v)) => out.push((v, By::Verifier)),
        (None, None) => return Ok(None),
    }
    let mut figures = out
        .iter()
        .map(|(c, by)| claim_figure(kind, c, *by))
        .collect::<Result<Vec<_>, _>>()?;
    let mut first = figures.remove(0);
    first.figures = figures;
    Ok(Some(first))
}

/// `_answer_interval`'s input as a figure: the first of duration, date,
/// age, count and order the answer names, read as Python reads it; none
/// where Python's reading raises. One naming a kind other than the
/// target's is [`Outside`].
pub(crate) fn answer(
    kind: &str,
    target: &Map<String, Value>,
    a: Option<&Value>,
    by: By,
) -> Result<Option<Figure>, Outside> {
    let Some(Value::Object(a)) = a else {
        return Ok(None);
    };
    let Some(key) = ["duration", "date", "age", "count", "order"]
        .into_iter()
        .find(|k| a.contains_key(*k))
    else {
        return Ok(None);
    };
    let fits = key == kind || (matches!(key, "age" | "count") && matches!(kind, "age" | "count"));
    if !fits {
        return outside(format!("a {kind} target's answer names a {key}"));
    }
    let v = a.get(key);
    let f = |written: String, unit| Some(figure(written, unit, Hedge::Exact, Some(by)));
    Ok(match key {
        "duration" => object(v).and_then(|d| {
            let n = number(d.get("n"))?;
            let u = unit(Some(d.get("unit")?))?;
            f(n.as_str().to_string(), Some(u))
        }),
        // A date `date_span` cannot place has no interval in the decision.
        "date" => object(v).and_then(|d| {
            let month = part(Some(d.get("month")?)).ok()?;
            let (year, day) = (part(d.get("year")).ok()?, part(d.get("day")).ok()?);
            f(written_date(year, month, day), None)
        }),
        "age" | "count" => {
            let n = integer("an answer's number", v)?;
            f(n.to_string(), (kind == "age").then_some(Unit::Year))
        }
        _ => match object(v).and_then(|o| o.get("first")) {
            None => None,
            Some(Value::String(first)) => {
                let ours = target.get("first").and_then(Value::as_str);
                let order = if ours == Some(first) {
                    "before"
                } else {
                    "after"
                };
                f(order.into(), None)
            }
            Some(other) => return outside(format!("an answer's first {other}")),
        },
    })
}
