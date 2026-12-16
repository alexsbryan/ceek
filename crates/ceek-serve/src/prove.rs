// SPDX-License-Identifier: AGPL-3.0-or-later
//! `judge/prove`, the deterministic half (zoracite order c3-proof, row
//! P2a): a claim about a date, a duration, an age, an order or a count,
//! decided from the reader's proposal over the whole source and the
//! verifier's ledger, and the OICP v0.7 proof it rests on
//! (`docs/oicp-v0.7.md` §2.19). No model is called here: the proposal and
//! the ledger are the calls' records, in the frozen instrument's shapes
//! (`explorations/proof-distill/distill.py`), so a recorded session decides
//! again exactly.
//!
//! corpus-engine-core's own, not ported: the instrument c2-general froze,
//! moved unchanged in behaviour. The decision itself is
//! [`oicp_types::verify::proof::timeline::decide`], the one PL14
//! re-derives; this module reads the records into a proof's parts
//! ([`ledger`]), says what a decision without a proof says (a failed
//! ledger, an elimination, an attested judgement), and puts the proof
//! together with its operands as OICP spans.
//!
//! **Out of this slice, and so never a flag here:** the falsifier line. An
//! attested judgement (a reading of the source's own words, not a value)
//! that contradicts the claim is held, never `contradicted`: invariant 1's
//! conservative side. Elimination is the platform fold's.

use serde_json::{Map, Value};

use oicp_types::evidence::{Document, Span};
use oicp_types::verify::proof::timeline::{self, Tier, Verdict};
use oicp_types::verify::proof::{
    Admits, By, Combination, Conclusion, Derivation, Exact, FigureOutcome, Gives, Policy, Proof,
    Read, Reduction, Target, Term,
};
use oicp_types::verify::VerifyVerdict;

#[path = "prove_ledger.rs"]
pub(crate) mod ledger;

use ledger::{truthy, Outside};

/// The development policy the instrument was frozen under,
/// `explorations/proof-distill/policies/c2.json` verbatim.
pub const C2: &str = include_str!("../data/prove_c2.json");

/// Why an attested judgement that contradicts is not a flag here.
pub const JUDGEMENT_HELD: &str =
    "held: an attested judgement flags only with the falsifier line, which this slice leaves out";

/// What the instrument decides for one claim.
#[derive(Debug, Clone, PartialEq)]
pub struct Proved {
    /// The verdict.
    pub verdict: Verdict,
    /// The tier, where one was reached.
    pub tier: Option<Tier>,
    /// The source's value in the target's unit (days; a date as ordinal
    /// days; whole years; the number), where one was reached.
    pub value: Option<(f64, f64)>,
    /// Why nothing was decided, where that is said.
    pub fail: Option<String>,
    /// The proof, where the decision rests on one and every step has its
    /// operand.
    pub proof: Option<Proof>,
}

impl Proved {
    fn not_proved(tier: Option<Tier>, fail: impl Into<String>) -> Self {
        Proved {
            verdict: Verdict::NotProved,
            tier,
            value: None,
            fail: Some(fail.into()),
            proof: None,
        }
    }

    /// The verdict on the wire (v0.6 §2.6): a flag only when contradicted.
    pub fn claim_verdict(&self) -> VerifyVerdict {
        match self.verdict {
            Verdict::Supported | Verdict::SupportedUnderAReading => VerifyVerdict::Supported,
            Verdict::Contradicted => VerifyVerdict::Contradicted,
            Verdict::NotProved => VerifyVerdict::Unsupported,
        }
    }
}

/// `solve.PARAMS` and `distill.POLICY`, the defaults a policy overrides.
const DEFAULTS: &str = r#"{
    "floor": 0.20,
    "max_readings": 64,
    "solve": {"year_cross": true, "human": true, "human_relative": true}
}"#;
const PARAMS: &str = r#"{
    "offset_approx": 1, "age_approx": 1, "age_gap": 1, "age_gap_approx": 2,
    "claim_about": 1, "claim_nearly_under": 1, "claim_nearly_over": 0.5,
    "claim_round": 0.5, "claim_age_about": 1,
    "human": false, "human_relative": false, "year_cross": false
}"#;

/// A policy as `distill.decide` merges it: `POLICY` overridden by the
/// policy's members, its `solve` by theirs, `solve.PARAMS` by the result.
/// The placeholder years and the years apart are `solve.py`'s constants.
pub fn policy(json: &str) -> Result<Policy, String> {
    let parse = |s: &str| serde_json::from_str::<Map<String, Value>>(s).map_err(|e| e.to_string());
    let given = parse(json)?;
    let mut pol = parse(DEFAULTS)?;
    let mut solve = pol["solve"].as_object().cloned().unwrap_or_default();
    if let Some(Value::Object(s)) = given.get("solve") {
        solve.extend(s.clone());
    }
    pol.extend(given);
    let mut sp = parse(PARAMS)?;
    sp.extend(solve);
    let exact = |m: &Map<String, Value>, k: &str| {
        ledger::number(m.get(k)).ok_or_else(|| format!("policy member {k} is not exact"))
    };
    let flag = |m: &Map<String, Value>, k: &str| truthy(m.get(k));
    Ok(Policy {
        age_approx: exact(&sp, "age_approx")?,
        age_gap: exact(&sp, "age_gap")?,
        age_gap_approx: exact(&sp, "age_gap_approx")?,
        attested_second: flag(&pol, "attested_second"),
        bases: vec![1801, 1804],
        claim_about: exact(&sp, "claim_about")?,
        claim_age_about: exact(&sp, "claim_age_about")?,
        claim_nearly_over: exact(&sp, "claim_nearly_over")?,
        claim_nearly_under: exact(&sp, "claim_nearly_under")?,
        claim_round: exact(&sp, "claim_round")?,
        floor: exact(&pol, "floor")?,
        human: flag(&sp, "human"),
        human_relative: flag(&sp, "human_relative"),
        max_readings: pol
            .get("max_readings")
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
            .ok_or("policy member max_readings is not a count")?,
        offset_approx: exact(&sp, "offset_approx")?,
        year_cross: flag(&sp, "year_cross"),
        years_apart: 100,
    })
}

/// `distill.decide` on a recorded proposal and ledger, under `policy`,
/// with the proof. `operands` holds each step's span, in step order; a
/// proof is built only when every step has one.
pub fn prove(
    proposal: Option<&Value>,
    ledger: &Value,
    policy: &Policy,
    operands: &[Option<Span>],
) -> Proved {
    match decide(proposal, ledger, policy, operands) {
        Ok(proved) => proved,
        Err(Outside(why)) => {
            Proved::not_proved(None, format!("outside the instrument's shape: {why}"))
        }
    }
}

fn decide(
    proposal: Option<&Value>,
    ledger: &Value,
    policy: &Policy,
    operands: &[Option<Span>],
) -> Result<Proved, Outside> {
    let Some(Value::Object(prop)) = proposal.filter(|p| truthy(Some(p))) else {
        return Ok(Proved::not_proved(None, "no proposal"));
    };
    let Some(led) = ledger.as_object() else {
        return Err(Outside("a ledger that is not an object".into()));
    };
    if truthy(led.get("fail")) {
        let fail = led.get("fail").and_then(Value::as_str).unwrap_or("failed");
        return Ok(Proved::not_proved(None, fail));
    }
    if led.contains_key("statement") {
        return Ok(Proved::not_proved(
            None,
            "an elimination: the platform fold's, out of this slice",
        ));
    }
    if let Some(v) = led.get("verdict") {
        return Ok(judgement(v));
    }

    let empty = Map::new();
    let t = prop
        .get("target")
        .and_then(Value::as_object)
        .unwrap_or(&empty);
    let kind = t.get("kind").and_then(Value::as_str).unwrap_or_default();
    let target = ledger::target(t)?;
    let floor = timeline::exact_f64(&policy.floor).unwrap_or(f64::NAN);

    let no_steps = Vec::new();
    let steps = match prop.get("steps") {
        Some(Value::Array(s)) => s,
        None | Some(Value::Null) => &no_steps,
        Some(other) => return Err(Outside(format!("steps {other}"))),
    };
    let Some(Value::Array(led_steps)) = led.get("steps") else {
        return Err(Outside("a ledger with no steps".into()));
    };
    let no_quantities = Vec::new();
    let quantities = match &target {
        Target::Count { quantities, .. } => quantities,
        Target::Date { .. }
        | Target::Duration { .. }
        | Target::Age { .. }
        | Target::Order { .. } => &no_quantities,
    };
    let mut quotes: Vec<Value> = Vec::new();
    let mut terms = Vec::new();
    let mut spans: Vec<Option<Span>> = Vec::new();
    let mut counted_refused = false;
    for (i, (st, r)) in steps.iter().zip(led_steps).enumerate() {
        let (Some(st), Some(r)) = (st.as_object(), r.as_object()) else {
            return Err(Outside(format!("step {i} is not an object")));
        };
        let read =
            ledger::read(st, r).map_err(|Outside(why)| Outside(format!("step {i}: {why}")))?;
        let counted = st
            .get("quantity")
            .and_then(Value::as_str)
            .is_some_and(|q| quantities.iter().any(|x| x == q));
        if counted && read.admits == Admits::Refused && !truthy(r.get("fail")) {
            // `decide` counts a ledger's refusal, not a value `_fact` cannot
            // take; the wire refuses both alike.
            return Err(Outside(format!("step {i}'s counted value is malformed")));
        }
        if counted && truthy(r.get("fail")) {
            counted_refused = true;
            if !matches!(read.gives, Gives::Number | Gives::Occurrence) {
                return Err(Outside(format!(
                    "step {i} counts a quantity it does not give"
                )));
            }
        }
        // An occurrence is one per distinct passage: steps quoting the
        // same words share one operand.
        let quote = st.get("quote").cloned().unwrap_or(Value::Null);
        let at = match quotes.iter().position(|q| *q == quote) {
            Some(at) => at,
            None => {
                quotes.push(quote);
                spans.push(operands.get(i).cloned().flatten());
                quotes.len() - 1
            }
        };
        terms.push(Term {
            operands: vec![at as u32],
            read,
            reduction: Reduction::Read,
        });
    }

    let Some(figure) = ledger::claim(
        kind,
        prop,
        led.get("claim").and_then(Value::as_object),
        floor,
    )?
    else {
        return Ok(if counted_refused {
            Proved::not_proved(Some(Tier::Reasoning), "a counted step not read")
        } else {
            Proved::not_proved(None, "claim value not read")
        });
    };
    let reading = led
        .get("answer_check")
        .and_then(Value::as_object)
        .and_then(|a| a.get("reading"));
    let mut of = Derivation {
        answer: ledger::answer(kind, t, prop.get("answer"), By::Reader)?,
        combination: match target {
            Target::Count { .. } => Combination::Count,
            Target::Date { .. }
            | Target::Duration { .. }
            | Target::Age { .. }
            | Target::Order { .. } => Combination::Path,
        },
        conclusion: Conclusion {
            figure: FigureOutcome::Undecided,
            grade: None,
        },
        figure,
        policy: policy.clone(),
        readings: Vec::new(),
        scale: Exact::new("1").expect("1 is exact"),
        second: ledger::answer(kind, t, reading, By::Verifier)?,
        target,
        terms,
        value: None,
        years: None,
    };
    let decision = timeline::decide(&of).map_err(|e| Outside(e.0))?;
    let proof = spans
        .into_iter()
        .collect::<Option<Vec<Span>>>()
        .map(|operands| {
            for term in &mut of.terms {
                if term.read.admits != Admits::Refused {
                    let exact = &operands[term.operands[0] as usize].exact;
                    term.read.words = words_in(exact, &term.read);
                }
            }
            let attested = decision.tier == Some(Tier::Attested);
            of.answer = of.answer.filter(|_| attested);
            of.second = of.second.filter(|_| attested);
            of.conclusion = decision.conclusion;
            of.readings = decision.readings.clone().unwrap_or_default();
            of.value = decision.fix.clone();
            Proof { of, operands }
        });
    Ok(Proved {
        verdict: decision.verdict,
        tier: decision.tier,
        value: decision.value,
        fail: decision.fail.map(str::to_string),
        proof,
    })
}

/// An attested judgement (`decide`'s `"verdict" in led`): what the reader
/// said the source does with the claim. Backing is said; a contradiction
/// is held without the falsifier line.
fn judgement(v: &Value) -> Proved {
    // `str(about or "")`: only a string can begin "this".
    let about_source = v
        .get("about")
        .and_then(Value::as_str)
        .is_some_and(|a| a.to_lowercase().starts_with("this"));
    let says = v.get("verdict").and_then(Value::as_str);
    let located = match v.get("located") {
        Some(Value::Array(l)) => !l.is_empty() && l.iter().all(|x| truthy(Some(x))),
        _ => false,
    };
    match says {
        Some("backs") => Proved {
            verdict: Verdict::Supported,
            tier: Some(Tier::Attested),
            value: None,
            fail: None,
            proof: None,
        },
        Some("contradicts") if about_source && located => Proved::not_proved(None, JUDGEMENT_HELD),
        Some("contradicts") if !about_source => {
            Proved::not_proved(None, "held: not about this source")
        }
        Some("contradicts") => Proved::not_proved(None, "held: a quote not found"),
        Some(_) | None => Proved::not_proved(None, "not addressed"),
    }
}

/// A term's words as a verbatim cut of its operand's `exact`: as recorded
/// where they are one, else the cut whose norm-v1 form is theirs (quote
/// marks and dashes folded, whitespace collapsed), else the whole quote. A
/// link's words were never checked against its quote by the instrument.
fn words_in(exact: &str, read: &Read) -> String {
    if exact.contains(read.words.as_str()) {
        return read.words.clone();
    }
    match norm_find(exact, &read.words) {
        Some((a, b)) => exact.chars().skip(a).take(b - a).collect(),
        None => exact.to_string(),
    }
}

/// `text.py`'s fold: curly quotes and dashes to their plain forms, a
/// no-break space to a space.
fn fold(c: char) -> char {
    match c {
        '\u{2018}' | '\u{2019}' | '\u{201b}' | '\u{2032}' => '\'',
        '\u{201c}' | '\u{201d}' | '\u{201f}' | '\u{2033}' => '"',
        '\u{2013}' | '\u{2014}' | '\u{2015}' | '\u{2012}' => '-',
        '\u{a0}' => ' ',
        other => other,
    }
}

/// `text.norm` of `s`, with each kept code point's index in `s`.
fn normalised(s: &str) -> (Vec<char>, Vec<usize>) {
    let (mut out, mut at) = (Vec::new(), Vec::new());
    let mut space = None;
    for (i, c) in s.chars().enumerate() {
        let c = fold(c);
        if c.is_whitespace() {
            if !out.is_empty() && space.is_none() {
                space = Some(i);
            }
            continue;
        }
        if let Some(j) = space.take() {
            out.push(' ');
            at.push(j);
        }
        out.push(c);
        at.push(i);
    }
    (out, at)
}

/// The first code-point range of `text` whose norm-v1 form is `quote`'s
/// (`text.locate`'s first offset, mapped back to the text as stored).
pub fn norm_find(text: &str, quote: &str) -> Option<(usize, usize)> {
    let (hay, at) = normalised(text);
    let (needle, _) = normalised(quote);
    if needle.is_empty() || needle.len() > hay.len() {
        return None;
    }
    let pos = hay
        .windows(needle.len())
        .position(|w| w == needle.as_slice())?;
    Some((at[pos], at[pos + needle.len() - 1] + 1))
}

/// A step's operand cut on the stored text: the first range whose norm-v1
/// form is the quote's, as an OICP span with up to 32 code points of
/// context either side. None where the quote is not in the text.
pub fn operand(corpus_id: &str, document: &Document, text: &str, quote: &str) -> Option<Span> {
    let (start, end) = norm_find(text, quote)?;
    operand_at(corpus_id, document, text, start, end)
}

/// The operand at code points `start..end` of `text`, with its context:
/// [`operand`]'s span once the place is found (v0.8 §2.22 finds it in the
/// text a reader was shown and cuts it from the stored one). `None` when the
/// range is not inside the text.
pub fn operand_at(
    corpus_id: &str,
    document: &Document,
    text: &str,
    start: usize,
    end: usize,
) -> Option<Span> {
    let cut = |a: usize, b: usize| -> String { text.chars().skip(a).take(b - a).collect() };
    let total = text.chars().count();
    if start > end || end > total {
        return None;
    }
    Some(Span {
        corpus_id: corpus_id.to_string(),
        document: document.clone(),
        start: start as u64,
        end: end as u64,
        exact: cut(start, end),
        prefix: cut(start.saturating_sub(32), start),
        suffix: cut(end, (end + 32).min(total)),
        locator: None,
    })
}

#[cfg(test)]
#[path = "prove_tests.rs"]
mod tests;
