// SPDX-License-Identifier: AGPL-3.0-or-later
//! Two claim-field passes RESOLVE runs before it makes records
//! (spec/ONTOLOGY.md 4.8): a figure's sign normalized against its line's
//! label (`sign` on a claim type, [`SignDecl`]), and a claim kept only when
//! its own fields hold the declared values (`admit`).
//!
//! The sign. The reader states the figure exactly as printed, parentheses
//! included; whether those parentheses make the concept's amount negative is
//! the label's to say, and a model told so in words still flipped it: rung
//! 8-SEC attempt 1 (ledger row 32), 25 of 83 wrong values on "(Provision)
//! benefit for income taxes" and "(expense)/benefit" lines. The label is the
//! run of words before the run of figures holding the claim's value in its
//! quote ("Income tax (expense)/benefit (31) 743 2,535": "Income tax
//! (expense)/benefit"). Its words are matched against the concept's declared
//! positive and negative terms, each noted as inside parentheses or not:
//!
//! - a term in parentheses says what a parenthesized figure is, and the bare
//!   terms what a bare one is: "(expense)/benefit" makes `(31)` an expense
//!   (+31) and `743` a benefit (-743);
//! - one direction named, bare: the figure takes its sign ("Net cash used":
//!   negative whatever the parentheses; "Net income": the printed sign), but
//!   on a `subtracted` concept parentheses on a positive-only line mark a
//!   deduction ("Provision for income taxes (191,722)": +191,722);
//! - no term: the printed sign, except a `subtracted` concept's parenthesized
//!   figure, which is ambiguous and refused;
//! - terms that conflict (both directions bare, or one direction both in and
//!   out of parentheses): refused.
//!
//! A refused claim is recorded with its reason, never signed by guess.
//!
//! The admission. A claim whose declared field holds a value `admit` does not
//! list, or none, is refused and recorded: a combined filing's subsidiary
//! statements read as the registrant's (rung 8-SEC attempt 1: a utility's
//! cash flows stated as its parent's) are kept off the registrant's records.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use tracing::info;

use crate::enrichment::ontology::{OntologyPolicies, PolarityDecl, SignDecl};
use crate::enrichment::pipeline::document_read::SOURCE_DOCUMENT_ATTRIBUTE;
use crate::enrichment::pipeline::types::{PhaseFailure, PhaseFailureKind, PipelinePhase};
use crate::enrichment::pipeline::SectionExtraction;

/// How a claim's figure was signed, on each claim the pass signed.
pub const SIGN_ATTRIBUTE: &str = "__sign";

/// Whether a token is a figure, or a mark beside one ("$", "—", "(31)",
/// "1,285", "10.18", a footnote's "1").
fn is_figure(token: &str) -> bool {
    let t = token.trim_matches(|c: char| matches!(c, ',' | ';' | ':'));
    if matches!(t, "$" | "—" | "–" | "-" | "%" | "(" | ")") {
        return true;
    }
    let core = t
        .trim_start_matches(['(', '$', '-', '−', '–'])
        .trim_end_matches([')', '%']);
    let core = core.trim_start_matches('$');
    !core.is_empty()
        && core.chars().any(|c| c.is_ascii_digit())
        && core
            .chars()
            .all(|c| c.is_ascii_digit() || c == ',' || c == '.')
}

/// A printed figure's digits and whether it prints as negative.
fn printed(value: &str) -> Option<(String, bool)> {
    let v = value.trim();
    let negative = (v.starts_with('(') && v.trim_end().ends_with(')'))
        || v.starts_with('-')
        || v.starts_with('−')
        || v.starts_with('–');
    let digits: String = v
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == ',' || *c == '.')
        .collect();
    let digits = digits.trim_matches(|c| c == ',' || c == '.').to_string();
    (!digits.is_empty() && digits.chars().any(|c| c.is_ascii_digit())).then_some((digits, negative))
}

/// The label of the line printing `value` in `quote`, the words before the run
/// of figures that holds it, and whether the quote prints that figure as
/// negative: the page's own parentheses, not the reader's copy of them (asked
/// to keep them, the reader wrote Boeing's "(31)" as "31", rung 8-SEC
/// development, 2026-11-29).
pub fn label_of(quote: &str, value: &str) -> Option<(String, bool)> {
    let (digits, _) = printed(value)?;
    let tokens: Vec<&str> = quote.split_whitespace().collect();
    let bare = |t: &str| printed(t).map(|(d, _)| d);
    let at = tokens
        .iter()
        .position(|t| is_figure(t) && bare(t).as_deref() == Some(digits.as_str()))?;
    let mut i = at;
    while i > 0 && is_figure(tokens[i - 1]) {
        i -= 1;
    }
    let mut j = i;
    while j > 0 && !is_figure(tokens[j - 1]) {
        j -= 1;
    }
    let token = tokens[at];
    let negative = token.starts_with(['(', '-', '−', '–'])
        || token.trim_start_matches('$').starts_with(['(', '-', '−'])
        || (at > 0 && tokens[at - 1] == "(");
    (j < i).then(|| (tokens[j..i].join(" "), negative))
}

/// The label's words, lowercased, each with whether it stands in parentheses.
fn label_words(label: &str) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut word = String::new();
    let mut in_paren = false;
    let mut flush = |word: &mut String, in_paren: bool, out: &mut Vec<(String, bool)>| {
        if !word.is_empty() {
            out.push((word.to_lowercase(), in_paren));
            word.clear();
        }
    };
    for c in label.chars() {
        match c {
            '(' => {
                flush(&mut word, in_paren, &mut out);
                depth += 1;
            }
            ')' => {
                flush(&mut word, in_paren, &mut out);
                depth = (depth - 1).max(0);
            }
            c if c.is_alphabetic() => {
                if word.is_empty() {
                    in_paren = depth > 0;
                }
                word.push(c);
            }
            _ => flush(&mut word, in_paren, &mut out),
        }
    }
    flush(&mut word, in_paren, &mut out);
    out
}

/// The sign (+1 or -1) a figure printed `negative` on a line labelled `label`
/// takes under `entry`, and how; or why it is not decided.
pub fn sign_of(label: &str, negative: bool, entry: &PolarityDecl) -> Result<(i8, String), String> {
    let has = |terms: &[String], w: &str| terms.iter().any(|t| t.eq_ignore_ascii_case(w));
    let mut found: BTreeMap<(bool, i8), usize> = BTreeMap::new();
    for (w, in_paren) in label_words(label) {
        if has(&entry.positive, &w) {
            *found.entry((in_paren, 1)).or_default() += 1;
        }
        if has(&entry.negative, &w) {
            *found.entry((in_paren, -1)).or_default() += 1;
        }
    }
    let inside: Vec<i8> = found.keys().filter(|(p, _)| *p).map(|(_, s)| *s).collect();
    let outside: Vec<i8> = found.keys().filter(|(p, _)| !*p).map(|(_, s)| *s).collect();
    let printed_sign = if negative { -1 } else { 1 };
    match (inside.as_slice(), outside.as_slice()) {
        // A term in parentheses: it names what a parenthesized figure is.
        ([p], []) => Ok((if negative { *p } else { -*p }, format!("{label:?}: a figure in parentheses is its parenthesized term's"))),
        ([p], [o]) if p != o => Ok((if negative { *p } else { *o }, format!("{label:?}: a figure in parentheses is its parenthesized term's, a bare one its bare term's"))),
        ([], [-1]) => Ok((-1, format!("{label:?} names only the negative direction"))),
        ([], [1]) if entry.subtracted => Ok((1, format!("{label:?} names only the positive direction; parentheses there mark a deduction"))),
        ([], [1]) => Ok((printed_sign, format!("{label:?} names only the positive direction: the printed sign"))),
        ([], []) if entry.subtracted && negative => Err(format!(
            "{label:?} names neither direction, and a figure in parentheses on such a line may be a deduction or a negative amount"
        )),
        ([], []) => Ok((printed_sign, format!("{label:?} names neither direction: the printed sign"))),
        _ => Err(format!("{label:?} names both directions in a way that decides no sign")),
    }
}

/// What the passes did, per claim kind.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FieldsReport {
    /// Kind → (signed by the label, kept printed, refused by sign).
    pub signs: BTreeMap<String, [usize; 3]>,
    /// Kind → (admitted, refused by `admit`).
    pub admitted: BTreeMap<String, [usize; 2]>,
}

impl FieldsReport {
    pub fn summary_lines(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .signs
            .iter()
            .map(|(k, [s, p, r])| {
                format!("sign {k}: {s} figure(s) signed by their label's polarity, {p} with no entry kept as printed; {r} claim(s) refused")
            })
            .collect();
        out.extend(self.admitted.iter().map(|(k, [a, r])| {
            format!("admit {k}: {a} claim(s) whose fields hold an admitted value, {r} refused")
        }));
        out
    }
}

fn text(v: Option<&Value>) -> Option<String> {
    match v? {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        _ => None,
    }
}

/// Sign every claim of a kind that declares `sign`, and hold every claim of a
/// kind that declares `admit` to it, in place; remove those refused, each
/// recorded in `failures`.
pub fn normalize_claim_fields(
    sections: &mut [SectionExtraction],
    policies: &OntologyPolicies,
    failures: &mut Vec<PhaseFailure>,
) -> FieldsReport {
    let signs: BTreeMap<&str, &SignDecl> = policies
        .shape
        .types
        .iter()
        .filter_map(|t| Some((t.name.as_str(), t.sign.as_ref()?)))
        .collect();
    let admits: BTreeMap<&str, &BTreeMap<String, Vec<String>>> = policies
        .shape
        .types
        .iter()
        .filter(|t| !t.admit.is_empty())
        .map(|t| (t.name.as_str(), &t.admit))
        .collect();
    let mut report = FieldsReport::default();
    if signs.is_empty() && admits.is_empty() {
        return report;
    }
    for section in sections.iter_mut() {
        let sid = section.section_id.clone();
        section.claims.retain_mut(|claim| {
            let Some(kind) = claim.claim_kind.clone() else {
                return true;
            };
            let refuse = |why: String,
                          claim: &crate::enrichment::pipeline::atlas::ClaimSketch,
                          failures: &mut Vec<PhaseFailure>| {
                let doc = claim
                    .attributes
                    .get(SOURCE_DOCUMENT_ATTRIBUTE)
                    .and_then(Value::as_str)
                    .unwrap_or("?");
                failures.push(PhaseFailure {
                    phase: PipelinePhase::Resolve,
                    subject: format!("sketch:claim:{sid}@{doc}"),
                    kind: PhaseFailureKind::Other,
                    reason: format!("a `{kind}` refused: {why}: {:?}", claim.content),
                    raw_response_head: None,
                });
            };
            if let Some(allowed) = admits.get(kind.as_str()) {
                let tally = report.admitted.entry(kind.clone()).or_default();
                let bad = allowed.iter().find_map(|(field, values)| {
                    let held = text(claim.attributes.get(field));
                    match held {
                        Some(v) if values.iter().any(|a| a.eq_ignore_ascii_case(&v)) => None,
                        Some(v) => Some(format!(
                            "its `{field}` is {v:?}, which `admit` does not list"
                        )),
                        None => Some(format!("it states no `{field}`, which `admit` requires")),
                    }
                });
                if let Some(why) = bad {
                    tally[1] += 1;
                    refuse(why, claim, failures);
                    return false;
                }
                tally[0] += 1;
            }
            let Some(decl) = signs.get(kind.as_str()) else {
                return true;
            };
            let tally = report.signs.entry(kind.clone()).or_default();
            let by = text(claim.attributes.get(&decl.by)).unwrap_or_default();
            let Some(entry) = decl
                .polarity
                .iter()
                .find(|e| e.concepts.iter().any(|c| c == &by))
            else {
                tally[1] += 1;
                return true;
            };
            let value = text(claim.attributes.get(&decl.value)).unwrap_or_default();
            let decided = printed(&value)
                .ok_or_else(|| format!("its `{}` {value:?} is no figure", decl.value))
                .and_then(|(digits, _)| {
                    let (label, negative) = label_of(&claim.content, &value)
                        .ok_or_else(|| format!("no label stands before {value:?} in its quote"))?;
                    let (sign, how) = sign_of(&label, negative, entry)?;
                    Ok((digits, negative, sign, how))
                });
            match decided {
                Ok((digits, negative, sign, how)) => {
                    tally[0] += 1;
                    let signed = if sign < 0 {
                        format!("-{digits}")
                    } else {
                        digits
                    };
                    claim
                        .attributes
                        .insert(decl.value.clone(), Value::String(signed));
                    claim.attributes.insert(
                        SIGN_ATTRIBUTE.into(),
                        json!({ "printed": value, "printed_negative": negative, "by": how }),
                    );
                    true
                }
                Err(why) => {
                    tally[2] += 1;
                    refuse(format!("its sign is not decided: {why}"), claim, failures);
                    false
                }
            }
        });
    }
    for (kind, t) in &report.signs {
        info!(
            kind,
            signed = t[0],
            printed = t[1],
            refused = t[2],
            "atlas/signs: figures signed"
        );
    }
    report
}

#[cfg(test)]
#[path = "resolution_signs_tests.rs"]
mod tests;
