// SPDX-License-Identifier: AGPL-3.0-or-later
//! The listed-value check: a statement's listed value (a stance, `values`)
//! read toward a record it names (a ref field) is held to the statement's
//! own quote by a second, narrow reading, and a value its quote takes the
//! other way is refused.
//!
//! Failing input, named: the pinned graphs of 2026-12-07 (cec-graphs). The
//! window reader wrote `stance = argues for, theory = physicalism` for "some
//! neodualists have tried to use the existence of the gap to refute
//! physicalism (Foster 1996, Chalmers 1996)", `advocates licensing` for
//! Milton's "if one of your published Orders ... were called in", `proposes`
//! "a problem for evolutionary theory" for "evolution poses no special
//! problem (Chalmers 1996, 171)", and `argues for` the conceivability
//! argument for Balog's reductio of it. The value it picked is the quote's
//! speech act ("argues", "suggest", "tried to use"), not its direction toward
//! the record named beside it.
//!
//! The check is two readings, neither of which sees the value it judges:
//!
//! 1. **Each listed value's direction**, once per field: `for`, `against` or
//!    `neither`, read from the field's declared values and descriptions
//!    (`advocates` is for, `opposes` against, `explains` neither). A value
//!    with no direction has no reverse, so a statement holding it is not
//!    asked (the first check refused true `explains` and `predicts` readings
//!    for "the reverse" of a value that has none, 2026-12-07).
//!    The same call says who stands toward whom in the field: the subject
//!    toward the record it names (a stance), or the text toward the subject
//!    (a verdict on a body, a citation's use of a person).
//! 2. **Each statement's standing**, blind: not the statement but a question
//!    on it ("Where does Katalin Balog stand on the conceivability
//!    argument?"), beside its quote, answered for, against or neither with
//!    the words that decide it. A quote that takes no side is asked again
//!    beside the same subject's other quotes on the same record in the same
//!    section.
//!
//! The first check showed the value and asked "does the quote say this?":
//! on the re-resolve of 2026-12-07 it answered `says` for Marx "advocates"
//! private property over "you reproach us with intending to do away with
//! your property. Precisely so; that is just what we intend" (words: "that
//! is just what we intend"), and for Chalmers "proposes" a problem for
//! evolutionary theory over "to suggest that there might be fundamental laws
//! ... evolution poses no special problem": the shown value's verb matched
//! the quote's speech act, the very confusion the window reader made. With
//! the value hidden, the speech act has less to match; but asked "the
//! direction the quote takes the field `stance: ?`" (a first cut, run
//! 2026-12-08), Qwen4 still answered `for` on "She further argues" and "One
//! response ... is to suggest": the field it was asked about is the act of
//! reporting. So the question is the standing of one named toward the
//! other, which the reporting verb does not answer. Balog's quote ("if
//! the conceivability argument were sound in actual philosophers' mouths,
//! then it would be sound in the mouths of zombie philosophers too") takes no
//! side alone; its next sentence, a statement of its own by the same subject
//! on the same record ("Therefore the conceivability argument used by actual
//! philosophers is not sound either"), does. That is why the nearby quotes
//! are shown; only after the quote alone took no side, because shown at
//! once a neighbour's words decided statements their own quotes settle.
//!
//! The question follows who stands toward whom. A view held: "Where does S
//! stand on R?". Two parties of one declared type (a body's relation to
//! another body): "Does S act with R or against R?". The text judging the
//! subject (a verdict, a citation's use): "How does the text treat S
//! concerning R: for S or against S?", beside the field's own declared
//! description. Asked "where does the text stand on S?", with neither the
//! record nor the field's meaning named, the text's standing on another
//! person beside the subject answered it (Socrates cited in support, read
//! against for the Apollinarius comparison, 2026-12-08). A view's field is
//! not shown: its description is the reporting act, which the question
//! must not answer.
//!
//! The answer names who takes the side in its words and toward whom, and a
//! side counts only when that is the pair asked: `who` names the subject
//! and `toward` a name of the record (or, where the text judges, `toward`
//! names the subject). On the graphs of 2026-12-08, 7 of 13 wrong refusals
//! were words between another pair: Milton against the worriers, not sects;
//! the State's act toward Thoreau, not toward the church; Kant against
//! associationism, not phenomenal consciousness.
//!
//! A direction whose words are not the shown quotes' is no verdict ("could
//! not judge"): the reading stands. Only the opposite direction changes
//! anything: the listed field becomes `unknown`, its reason naming the value
//! refused and the deciding words, so the statement stays (its quote, its
//! subject, its record) and no query that picks that value returns it.
//! `neither` is counted, not acted on.
//!
//! Cost: one call for the directions of every listed field, then one call
//! per [`PER_CALL`] statements whose value has a direction, and one per
//! [`PER_CALL`] of those whose quote took no side and has neighbours, asked
//! as many at
//! once as the window read is (`window_in_flight`). Run through the
//! resolve's asker, so `--asker recorded` replays it without a call.

use std::collections::BTreeMap;

use futures::StreamExt;
use serde_json::{json, Map, Value};
use tracing::{debug, info, warn};

use super::{DocumentReadField, CLAIM_FIELDS_ATTRIBUTE};
use crate::enrichment::ontology::{AttrFamily, OntologyPolicies, TypeIndex};
use crate::enrichment::pipeline::atlas::SectionExtraction;
use crate::enrichment::pipeline::types::ChatPrompt;
use crate::InferenceFn;

/// Statements one call judges. A cost knob: the probe's ten-item calls
/// answered every item, keyed, in about 50 output tokens an item.
pub const PER_CALL: usize = 10;

/// The same subject's other quotes on the same record shown beside a quote,
/// nearest first.
pub const NEARBY: usize = 2;

const SUBJECT_NAME: &str = "__document_read_subject_name";
const OTHER_NAMES: &str = "__document_read_other_names";

const PHASE: &str = "field_check";

const SYSTEM_VALUES: &str =
    "You sort the values of listed fields by direction. Answer with compact \
JSON only.";

const SYSTEM: &str =
    "You read quotes for direction. For each item, judge only what the quote says, \
read beside the nearby quotes shown with it. Answer with compact JSON only.";

const DIRECTIONS: &str = "\"for\" (in favour of it, holding, supporting, praising, siding with \
it), \"against\" (opposing, rejecting, refuting, denying, condemning), or \"neither\" (no side)";

pub const FOR: &str = "for";
pub const AGAINST: &str = "against";
pub const NEITHER: &str = "neither";

/// Who stands toward whom in a field's direction: the statement's subject
/// toward the record it names (a person's stance on a theory), or the text
/// toward the subject (a verdict on a body, a citation's use of a person).
pub const SUBJECT_TO_RECORD: &str = "subject toward record";
pub const TEXT_TO_SUBJECT: &str = "text toward subject";
/// The one speaking the statement toward its own subject: a member's stance
/// on the issue the statement is about, with no record named beside it.
/// Read from the declarations, never asked: a listed value with no ref field
/// of a kind with a declared subject. Without it, every stance a recipe reads
/// toward the subject went unchecked: congress-trades-119's 7,082 speech
/// statements, where a member against cuts to Medicaid was read as opposing
/// Medicaid (2026-12-09 audit, 11 of 60 sampled stances wrong).
pub const VOICE_TO_SUBJECT: &str = "voice toward subject";

const STANDING: &str =
    "\"for\" (takes it as true, sound, real or good; supports, praises or sides \
with it), \"against\" (takes it as false, unsound, unreal or bad; refutes, denies, condemns or \
opposes it), or \"neither\" (takes no side, or the quotes do not say)";

/// What the check did, for the resolve's report.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FieldCheck {
    /// Statements that carry a listed value toward a record they name.
    pub statements: usize,
    /// Of those, the ones not asked: their value has no direction (or none
    /// was read for it), so it has no reverse to refuse.
    pub undirected: usize,
    pub calls: u32,
    /// The quote takes the value's direction.
    pub says: usize,
    /// The quote takes no side (`neither`).
    pub not_said: usize,
    /// A direction with no grounded words, an unknown direction, an item the
    /// answer skipped or a call that failed: the reading stands.
    pub unjudged: usize,
    /// The statements refused, each as (claim content, field, value, words).
    pub reversed: Vec<(String, String, String, String)>,
    /// Disputed statements the tiebreak read the check's way, their value
    /// corrected to the field's one value that way: (claim content, field,
    /// value written, value now).
    pub corrected: Vec<(String, String, String, String)>,
    /// Disputed statements the tiebreak read the reader's way: the reading
    /// stands.
    pub disputed_kept: usize,
}

/// A listed field of a claim kind, as its directions are asked.
#[derive(Debug, Clone, PartialEq)]
struct Field {
    kind: String,
    field: String,
    shown: Value,
    values: Vec<String>,
}

/// One statement to check: where it is, the field asked, its words.
#[derive(Debug, Clone)]
struct Item {
    section: usize,
    claim: usize,
    kind: String,
    field: String,
    value: String,
    quote: String,
    nearby: Vec<String>,
    /// The statement with the asked value hidden (`field: ?`), for the
    /// refusal's reason and the log; the model is not shown it.
    statement: String,
    subject: String,
    /// The records the statement names, with their other names.
    records: String,
    /// Every name of every record the statement names, the one the reader
    /// wrote first: a verdict's `toward` must be one of them.
    record_names: Vec<String>,
    /// The record is of the subject's own type (a body's relation to another
    /// body): two parties acting toward each other, not one holding a view.
    peer: bool,
    /// The field's declared description, shown where the text judges the
    /// subject, so the question says what the field means.
    meaning: String,
    /// Who stands toward whom ([`SUBJECT_TO_RECORD`], [`TEXT_TO_SUBJECT`]),
    /// once the field's directions are read.
    runs: String,
    /// The value is held toward the statement's own subject ([`VOICE_TO_SUBJECT`]).
    toward_subject: bool,
}

fn supported(fields: &Map<String, Value>, name: &str) -> Option<String> {
    match serde_json::from_value::<DocumentReadField>(fields.get(name)?.clone()).ok()? {
        DocumentReadField::Supported { value, .. } => Some(match value {
            Value::String(s) => s,
            v => v.to_string(),
        }),
        DocumentReadField::Unknown { .. } => None,
    }
}

/// A claim's supported reference values, by field.
fn claim_refs(
    attrs: &[&crate::enrichment::ontology::AttrDecl],
    fields: &Map<String, Value>,
) -> Vec<(String, String)> {
    attrs
        .iter()
        .filter(|a| matches!(a.family, AttrFamily::Ref { .. }))
        .filter_map(|a| supported(fields, &a.name).map(|v| (a.name.clone(), v)))
        .collect()
}

fn read_fields(
    claim: &crate::enrichment::pipeline::atlas::ClaimSketch,
) -> Option<&Map<String, Value>> {
    claim
        .attributes
        .get(CLAIM_FIELDS_ATTRIBUTE)
        .and_then(Value::as_object)
}

fn subject_of(claim: &crate::enrichment::pipeline::atlas::ClaimSketch) -> &str {
    claim
        .attributes
        .get(SUBJECT_NAME)
        .and_then(Value::as_str)
        .or(claim.subject.as_deref())
        .unwrap_or("the document")
}

fn described(name: &str, description: &str) -> String {
    match description.trim() {
        "" => name.to_string(),
        d => format!("{name} ({d})"),
    }
}

/// The statements to check, in section and claim order, one per listed field
/// of a claim of a declared kind with a supported listed value (`values`)
/// and a supported reference; and the listed fields they hold, once each. A
/// listed value with no record named beside it has no direction to hold, so
/// it is not asked (the probe's "Perry criticizes", with no theory read,
/// came back `says the reverse` on a true reading).
fn items(policies: &OntologyPolicies, sections: &[SectionExtraction]) -> (Vec<Item>, Vec<Field>) {
    let index = TypeIndex::from_policies(policies);
    let mut out = Vec::new();
    let mut fields_out: Vec<Field> = Vec::new();
    for (s, section) in sections.iter().enumerate() {
        for (c, claim) in section.claims.iter().enumerate() {
            let Some(kind) = claim.claim_kind.as_deref() else {
                continue;
            };
            let Some(fields) = read_fields(claim) else {
                continue;
            };
            let attrs = index.effective_attributes(kind);
            let listed: Vec<(&crate::enrichment::ontology::AttrDecl, String)> = attrs
                .iter()
                .filter(|a| matches!(&a.family, AttrFamily::Text { values } if !values.is_empty()))
                .filter_map(|a| supported(fields, &a.name).map(|v| (*a, v)))
                .collect();
            let refs = claim_refs(&attrs, fields);
            if listed.is_empty() {
                continue;
            }
            let subject = subject_of(claim);
            // A kind that declares no ref field holds its listed value toward
            // the statement's own subject, by the one who says it (when it
            // declares a subject and the statement names one). A kind that
            // declares a ref holds it toward that record: with none read
            // beside it, there is no direction to ask ("Perry rejects", no
            // theory read).
            let declares_ref = attrs
                .iter()
                .any(|a| matches!(a.family, AttrFamily::Ref { .. }));
            if refs.is_empty() && declares_ref {
                continue;
            }
            let toward_subject = !declares_ref;
            if toward_subject
                && (index.get(kind).and_then(|k| k.subject.as_deref()).is_none()
                    || subject == "the document")
            {
                continue;
            }
            if toward_subject {
                let names: Vec<String> = std::iter::once(subject.to_string())
                    .chain(
                        claim
                            .attributes
                            .get(OTHER_NAMES)
                            .and_then(Value::as_object)
                            .and_then(|o| o.get(subject))
                            .and_then(Value::as_array)
                            .into_iter()
                            .flatten()
                            .filter_map(Value::as_str)
                            .map(str::to_string),
                    )
                    .collect();
                let kind_shown = described(kind, index.get(kind).map_or("", |k| &k.description));
                for (attr, value) in &listed {
                    let AttrFamily::Text { values } = &attr.family else {
                        continue;
                    };
                    if !fields_out
                        .iter()
                        .any(|f| f.kind == kind && f.field == attr.name)
                    {
                        fields_out.push(Field {
                            kind: kind.to_string(),
                            field: attr.name.clone(),
                            shown: json!({
                                "statement": format!("a {kind_shown}"),
                                "field": described(&attr.name, &attr.description),
                                "subject": "the one who says it",
                                "records": format!("what the statement is about"),
                                "values": values,
                            }),
                            values: values.clone(),
                        });
                    }
                    out.push(Item {
                        section: s,
                        claim: c,
                        kind: kind.to_string(),
                        field: attr.name.clone(),
                        value: value.clone(),
                        quote: claim.content.clone(),
                        nearby: Vec::new(),
                        statement: format!(
                            "a {kind_shown} about {subject} — {}: ?",
                            described(&attr.name, &attr.description)
                        ),
                        subject: "the one speaking".to_string(),
                        records: subject.to_string(),
                        record_names: names.clone(),
                        peer: false,
                        meaning: attr.description.trim().to_string(),
                        runs: VOICE_TO_SUBJECT.to_string(),
                        toward_subject: true,
                    });
                }
                continue;
            }
            let other = claim.attributes.get(OTHER_NAMES).and_then(Value::as_object);
            let named = |v: &str| {
                let names: Vec<&str> = other
                    .and_then(|o| o.get(v))
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).collect())
                    .unwrap_or_default();
                if names.is_empty() {
                    v.to_string()
                } else {
                    format!("{v} (also named: {})", names.join("; "))
                }
            };
            let refs_shown: Vec<String> = refs
                .iter()
                .map(|(f, v)| format!("{f}: {}", named(v)))
                .collect();
            let records: Vec<String> = refs.iter().map(|(_, v)| named(v)).collect();
            let record_names: Vec<String> = refs
                .iter()
                .flat_map(|(_, v)| {
                    std::iter::once(v.clone()).chain(
                        other
                            .and_then(|o| o.get(v))
                            .and_then(Value::as_array)
                            .into_iter()
                            .flatten()
                            .filter_map(Value::as_str)
                            .map(str::to_string),
                    )
                })
                .collect();
            // Two parties of one kind (a body and another body) act with or
            // against each other; a person and an idea is a view held. Read
            // from the declarations: every record named is of the subject's
            // type. Asked "where does S stand on R", a relation's answer took
            // a third party's quarrel or an act toward the author as the
            // subject's tie (merchants -> the South, Massachusetts -> the
            // church, 2026-12-08).
            let peer = index
                .get(kind)
                .and_then(|k| k.subject.as_deref())
                .is_some_and(|st| {
                    refs.iter().all(|(f, _)| {
                        attrs.iter().any(|a| {
                            a.name == *f
                                && matches!(&a.family, AttrFamily::Ref { of } if index.is_a(of, st) || index.is_a(st, of))
                        })
                    })
                });
            // The same subject's other quotes on a record this one names, in
            // the same section, nearest first: the direction a quote leaves
            // open is often in its neighbour (Balog's conditional, then
            // "Therefore ... is not sound either").
            let mut nearby: Vec<(usize, String)> = section
                .claims
                .iter()
                .enumerate()
                .filter(|(k, o)| *k != c && o.content != claim.content)
                .filter(|(_, o)| subject_of(o) == subject)
                .filter(|(_, o)| {
                    let Some(of) = read_fields(o) else {
                        return false;
                    };
                    let Some(okind) = o.claim_kind.as_deref() else {
                        return false;
                    };
                    let orefs = claim_refs(&index.effective_attributes(okind), of);
                    orefs.iter().any(|(_, v)| refs.iter().any(|(_, w)| v == w))
                })
                .map(|(k, o)| (k.abs_diff(c), o.content.clone()))
                .collect();
            nearby.sort_by_key(|(d, _)| *d);
            let mut shown_nearby: Vec<String> = Vec::new();
            for (_, q) in nearby {
                if shown_nearby.len() == NEARBY {
                    break;
                }
                if !shown_nearby.contains(&q) {
                    shown_nearby.push(q);
                }
            }
            let kind_shown = described(kind, index.get(kind).map_or("", |k| &k.description));
            let head = format!("a {kind_shown} about {subject}");
            for (attr, value) in listed {
                let AttrFamily::Text { values } = &attr.family else {
                    continue;
                };
                if !fields_out
                    .iter()
                    .any(|f| f.kind == kind && f.field == attr.name)
                {
                    let toward: Vec<String> = attrs
                        .iter()
                        .filter(|a| matches!(a.family, AttrFamily::Ref { .. }))
                        .map(|a| described(&a.name, &a.description))
                        .collect();
                    // The subject's type, named, so who stands toward whom
                    // is read from the declarations, not guessed from the
                    // kind's prose ("the text argues in its own voice" read
                    // a position as the text's, 2026-12-08).
                    let subject_type = index
                        .get(kind)
                        .and_then(|k| k.subject.as_deref())
                        .map(|t| described(t, index.get(t).map_or("", |d| &d.description)))
                        .unwrap_or_else(|| "the document".to_string());
                    fields_out.push(Field {
                        kind: kind.to_string(),
                        field: attr.name.clone(),
                        shown: json!({
                            "statement": format!("a {kind_shown}"),
                            "field": described(&attr.name, &attr.description),
                            "subject": subject_type,
                            "records": toward.join("; "),
                            "values": values,
                        }),
                        values: values.clone(),
                    });
                }
                let asked = format!("{}: ?", described(&attr.name, &attr.description));
                out.push(Item {
                    section: s,
                    claim: c,
                    kind: kind.to_string(),
                    field: attr.name.clone(),
                    value,
                    quote: claim.content.clone(),
                    nearby: shown_nearby.clone(),
                    statement: format!("{head} — {asked}; {}", refs_shown.join("; ")),
                    subject: subject.to_string(),
                    records: records.join(" and "),
                    record_names: record_names.clone(),
                    peer,
                    meaning: attr.description.trim().to_string(),
                    runs: String::new(),
                    toward_subject: false,
                });
            }
        }
    }
    (out, fields_out)
}

fn values_prompt(fields: &[Field]) -> ChatPrompt {
    let shown: Vec<Value> = fields
        .iter()
        .enumerate()
        .map(|(k, f)| {
            let mut v = f.shown.clone();
            v["n"] = json!(k + 1);
            v
        })
        .collect();
    let user = format!(
        "Fields:\n{}\n\nFor each field, read as its description says, say who stands toward whom \
         in it: \"{SUBJECT_TO_RECORD}\" when the field says what the subject does with, holds of or \
         is to the record named (a person's stance on an idea, a body's relation to another) or \
         \"{TEXT_TO_SUBJECT}\" when it says how the text itself judges or uses the subject (a \
         verdict on a body, a person cited). Then for each of its \
         values say which way one holding it stands: {DIRECTIONS}. A value is \"{FOR}\" or \
         \"{AGAINST}\" only when it is itself a side taken: holding, supporting, praising or \
         allying with; rejecting, opposing, condemning or attacking. A value that says what \
         something is, how it works, what will come of it, what role or rank one has (rules, \
         an example), or what kind or tie it is, is \"{NEITHER}\". Return {{\"fields\": [{{\"n\": <its n>, \"runs\": \"{SUBJECT_TO_RECORD}\" | \
         \"{TEXT_TO_SUBJECT}\", \"values\": [{{\"value\": <the value>, \"direction\": \"{FOR}\" | \
         \"{AGAINST}\" | \"{NEITHER}\"}}]}}]}}.",
        Value::Array(shown)
    );
    let schema = json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["fields"],
        "properties": {"fields": {"type": "array", "items": {
            "type": "object",
            "additionalProperties": false,
            "required": ["n", "runs", "values"],
            "properties": {
                "n": {"type": "integer"},
                "runs": {"type": "string", "enum": [SUBJECT_TO_RECORD, TEXT_TO_SUBJECT]},
                "values": {"type": "array", "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["value", "direction"],
                    "properties": {
                        "value": {"type": "string"},
                        "direction": {"type": "string", "enum": [FOR, AGAINST, NEITHER]}
                    }
                }}
            }
        }}}
    });
    let values: usize = fields.iter().map(|f| f.values.len()).sum();
    let mut p = ChatPrompt::new(SYSTEM_VALUES, user)
        .with_phase_id(PHASE)
        .with_temperature(0.0)
        .with_max_output_tokens((256 + 40 * values as u32).min(4000));
    p.response_schema = Some(schema);
    p
}

fn body_json(raw: &str) -> Option<Value> {
    let body = match raw.find("</think>") {
        Some(at) => &raw[at + "</think>".len()..],
        None => raw,
    };
    let s = body.find('{')?;
    let e = body.rfind('}')?;
    serde_json::from_str(&body[s..=e]).ok()
}

/// Who stands toward whom in a field, and its values' directions.
type Directions = BTreeMap<(String, String), (String, BTreeMap<String, String>)>;

/// Each field's values with the direction read for them, keyed by (kind,
/// field). A value the answer left out, or named outside the field's
/// declared values, has no direction read; nor has any value of a field
/// whose answer says not who stands toward whom.
fn read_values(raw: &str, fields: &[Field]) -> Directions {
    let mut out = BTreeMap::new();
    let Some(parsed) = body_json(raw) else {
        return out;
    };
    let Some(list) = parsed.get("fields").and_then(Value::as_array) else {
        return out;
    };
    for f in list {
        let Some(n) = f.get("n").and_then(Value::as_u64).map(|n| n as usize) else {
            continue;
        };
        if n == 0 || n > fields.len() {
            continue;
        }
        let field = &fields[n - 1];
        let Some(runs) = f
            .get("runs")
            .and_then(Value::as_str)
            .filter(|r| [SUBJECT_TO_RECORD, TEXT_TO_SUBJECT].contains(r))
        else {
            continue;
        };
        let (_, entry) = out
            .entry((field.kind.clone(), field.field.clone()))
            .or_insert_with(|| (runs.to_string(), BTreeMap::new()));
        for v in f
            .get("values")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let (Some(value), Some(dir)) = (
                v.get("value").and_then(Value::as_str),
                v.get("direction").and_then(Value::as_str),
            ) else {
                continue;
            };
            if !field.values.iter().any(|d| d == value) || ![FOR, AGAINST, NEITHER].contains(&dir) {
                continue;
            }
            entry
                .entry(value.to_string())
                .or_insert_with(|| dir.to_string());
        }
    }
    out
}

/// The question an item is asked, by who stands toward whom: a view held
/// ("where does S stand on R?"), two parties' tie ("does S act with R or
/// against R?"), or the text's judgement of the subject on the record it
/// names ("how does the text treat S concerning R?").
fn question(it: &Item) -> String {
    if it.runs == TEXT_TO_SUBJECT {
        format!(
            "How does the text treat {} concerning {}: for {} or against {}?",
            it.subject, it.records, it.subject, it.subject
        )
    } else if it.runs == VOICE_TO_SUBJECT {
        // "itself": a side on a cut, a rule or a rival of it is not a side
        // on it (against cuts to Medicaid is for Medicaid).
        format!("Where does {} stand on {} itself?", it.subject, it.records)
    } else if it.peer {
        format!(
            "Does {} act with {} or against {}?",
            it.subject, it.records, it.records
        )
    } else {
        format!("Where does {} stand on {}?", it.subject, it.records)
    }
}

const NOT_NAMES: &[&str] = &[
    "the", "and", "of", "a", "an", "to", "in", "on", "for", "with", "from", "by", "its", "his",
    "her", "their", "our",
];

/// The words of a name or answer, folded, that can name something.
fn name_words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric())
        .map(str::to_lowercase)
        .filter(|w| !w.is_empty() && !NOT_NAMES.contains(&w.as_str()))
        .collect()
}

/// Whether two words are one word in another form: equal, or sharing their
/// first five letters ("slaves", "slavery"; "zombie", "zombies").
fn same_word(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    a == b || (a.len() >= 5 && b.len() >= 5 && a[..5] == b[..5])
}

/// Whether `answer` names `name`: every word of the name is in it (all, so
/// "zombies" does not name "anti-zombies").
fn names_all(answer: &str, name: &str) -> bool {
    let said = name_words(answer);
    let wanted = name_words(name);
    !wanted.is_empty() && wanted.iter().all(|w| said.iter().any(|s| same_word(s, w)))
}

/// Whether `answer` names the person or body `name`: one word of it is
/// enough ("Thoreau" names Henry David Thoreau).
fn names_any(answer: &str, name: &str) -> bool {
    let said = name_words(answer);
    name_words(name)
        .iter()
        .any(|w| said.iter().any(|s| same_word(s, w)))
}

/// Whether an answer's `who` and `toward` are the pair the item asks about:
/// the deciding words must join this subject to this record, not some other
/// pair the quote mentions. Where the text judges the subject, `toward` is
/// the subject (the text is who); else `who` is the subject and `toward` one
/// of the records' names.
fn paired(it: &Item, who: &str, toward: &str) -> bool {
    if it.runs == TEXT_TO_SUBJECT {
        names_any(toward, &it.subject)
    } else if it.runs == VOICE_TO_SUBJECT {
        // Who is the one speaking, however the answer calls them; the side
        // counts only toward the subject itself.
        it.record_names.iter().any(|n| names_all(toward, n))
    } else {
        names_any(who, &it.subject) && it.record_names.iter().any(|n| names_all(toward, n))
    }
}

fn prompt(batch: &[Item]) -> ChatPrompt {
    let shown: Vec<Value> = batch
        .iter()
        .enumerate()
        .map(|(k, it)| {
            let mut v = json!({"n": k + 1, "quote": it.quote, "question": question(it)});
            // What the field means, where the question alone does not say:
            // asked "where does the text stand on Socrates?", the text's
            // standing on Apollinarius beside him answered it (2026-12-08).
            if (it.runs == TEXT_TO_SUBJECT || it.runs == VOICE_TO_SUBJECT || it.peer)
                && !it.meaning.is_empty()
            {
                v["field"] = json!(it.meaning);
            }
            if !it.nearby.is_empty() {
                v["nearby"] = json!(it.nearby);
            }
            v
        })
        .collect();
    let user = format!(
        "Items:\n{}\n\n\"nearby\" holds the same subject's other quotes on the same record from \
         the same passage; \"field\", where given, says what the question asks. For each item, \
         answer its question from the quote, read beside its nearby quotes: {STANDING}. Judge the \
         side taken by the one the question asks about, on the one it names: not the verb that \
         reports it, and not a side taken on someone or something else the words mention. Give \
         {{\"n\": <its n>, \"words\": <the exact words of the quote or of a nearby quote that \
         decide it>, \"who\": <who takes that side in those words>, \"toward\": <whom or what \
         they take it on in those words>, \"direction\": \"{FOR}\" | \"{AGAINST}\" | \
         \"{NEITHER}\"}}. Name \"who\" and \"toward\" as the question names them when they are \
         the ones it asks about. Return {{\"checks\": [ ... ]}}.",
        Value::Array(shown)
    );
    let schema = json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["checks"],
        "properties": {"checks": {"type": "array", "items": {
            "type": "object",
            "additionalProperties": false,
            "required": ["n", "words", "who", "toward", "direction"],
            "properties": {
                "n": {"type": "integer"},
                "words": {"type": "string"},
                "who": {"type": "string"},
                "toward": {"type": "string"},
                "direction": {"type": "string", "enum": [FOR, AGAINST, NEITHER]}
            }
        }}}
    });
    let mut p = ChatPrompt::new(SYSTEM, user)
        .with_phase_id(PHASE)
        .with_temperature(0.0)
        .with_max_output_tokens((256 + 150 * batch.len() as u32).min(4000));
    p.response_schema = Some(schema);
    p
}

fn fold(s: &str) -> String {
    // Quote marks of any kind are dropped, not matched: the model writes
    // 'petites perceptions' for the quote's “petites perceptions”.
    s.chars()
        .filter(|c| !matches!(c, '‘' | '’' | '`' | '\'' | '“' | '”' | '"'))
        .map(|c| match c {
            '—' | '–' => '-',
            c => c.to_ascii_lowercase(),
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Whether `words` are the quote's own: each piece between an ellipsis is
/// in the quote, after folding case, quotes and spacing.
fn grounded(quote: &str, words: &str) -> bool {
    let quote = fold(quote);
    let pieces: Vec<String> = words
        .split("...")
        .flat_map(|p| p.split('…'))
        .map(|p| fold(p.trim_matches(|c: char| c.is_whitespace() || c == ',' || c == '.')))
        .filter(|p| !p.is_empty())
        .collect();
    !pieces.is_empty() && pieces.iter().all(|p| quote.contains(p.as_str()))
}

/// The direction for each item of a batch, in order: `Some((direction,
/// words))` when the answer judged it with words of the quote or of one
/// nearby quote, else `None`.
fn judge(raw: &str, batch: &[Item]) -> Vec<Option<(String, String)>> {
    let mut out: Vec<Option<(String, String)>> = vec![None; batch.len()];
    let Some(parsed) = body_json(raw) else {
        return out;
    };
    let Some(checks) = parsed.get("checks").and_then(Value::as_array) else {
        return out;
    };
    for c in checks {
        let Some(n) = c.get("n").and_then(Value::as_u64).map(|n| n as usize) else {
            continue;
        };
        let (Some(direction), Some(words)) = (
            c.get("direction").and_then(Value::as_str),
            c.get("words").and_then(Value::as_str),
        ) else {
            continue;
        };
        if n == 0 || n > batch.len() || out[n - 1].is_some() {
            continue;
        }
        if ![FOR, AGAINST, NEITHER].contains(&direction) {
            continue;
        }
        let it = &batch[n - 1];
        if !std::iter::once(&it.quote)
            .chain(it.nearby.iter())
            .any(|q| grounded(q, words))
        {
            debug!(
                n,
                words, "field_check: the deciding words are not the quotes'; no verdict"
            );
            continue;
        }
        // A side for or against counts only when its words join this subject
        // to this record: "we shall not need that solicitude ... of them that
        // vex" is Milton against the worriers, not against sects (2026-12-08).
        // `neither` decides nothing, so it needs no pair.
        if direction != NEITHER {
            let who = c.get("who").and_then(Value::as_str).unwrap_or("");
            let toward = c.get("toward").and_then(Value::as_str).unwrap_or("");
            if !paired(it, who, toward) {
                debug!(
                    n,
                    words,
                    who,
                    toward,
                    "field_check: the words take a side between another pair; no verdict"
                );
                continue;
            }
        }
        out[n - 1] = Some((direction.to_string(), words.to_string()));
    }
    out
}

/// Refuse the item's listed field: it becomes `unknown`, naming the value
/// and the words; the flattened value goes too.
fn refuse(sections: &mut [SectionExtraction], it: &Item, words: &str, read: &str) -> bool {
    let claim = &mut sections[it.section].claims[it.claim];
    let fields = claim
        .attributes
        .get_mut(CLAIM_FIELDS_ATTRIBUTE)
        .and_then(Value::as_object_mut)
        .expect("an item's claim carries its read fields");
    if supported(fields, &it.field).is_none() {
        return false;
    }
    let reason = format!(
        "the reader wrote {:?}; the field check read the quote as {read} on \"{}\": {words:?}",
        it.value, it.statement
    );
    fields.insert(
        it.field.clone(),
        serde_json::to_value(DocumentReadField::Unknown { reason })
            .expect("a read field serializes"),
    );
    claim.attributes.remove(&it.field);
    true
}

/// The reasoning budget of a tiebreak: a cost knob; it decides nothing.
const TIEBREAK_TOKENS: u32 = 400;

/// The tiebreak on a disputed statement: a third reading, reasoned, of the
/// quote and its question, never the value. A one-token forced choice was
/// tried first (2026-12-09, congress-dev-c): DeepInfra's DeepSeek-V4.1-Flash
/// answers no logprobs, its schema-bound label moved with the labels' order
/// ("Why not cut the fossil fuel subsidies?" answered A, F, F), and its
/// unbound label repeated the reader's inversions (a plan to lower deficits:
/// for deficits). Given a sentence to say what side the quote shows first,
/// it answered 8 of 9 disputes with known truth.
fn tiebreak_prompt(it: &Item) -> ChatPrompt {
    let mut u = format!("Quote: \"{}\"\n", it.quote);
    if !it.meaning.is_empty() {
        u.push_str(&format!("What is asked: {}\n", it.meaning));
    }
    u.push_str(&format!(
        "Question: {}\nWhat side does the quote show {} taking on {} itself: for it (wants it \
         kept, grown, defended or protected, holds it or argues for it), against it (wants it \
         cut, ended, reduced, stopped, attacks it or rejects it), or neither? A side against \
         something that harms {} is for it; wanting to cut or end it is against it. In one short \
         sentence say what side the quote shows, then end with one letter alone on its own line: \
         F (for), A (against) or N (neither).",
        question(it),
        it.subject,
        it.records,
        it.records
    ));
    ChatPrompt::new(SYSTEM, u)
        .with_phase_id("field_check_tiebreak")
        .with_max_output_tokens(TIEBREAK_TOKENS)
        .with_temperature(0.0)
}

/// The direction a tiebreak's answer ends with, `None` when its last line is
/// not one letter of F, A or N. A host that wraps its text as a JSON string
/// is read inside it.
fn read_tiebreak(raw: &str) -> Option<&'static str> {
    let text = serde_json::from_str::<String>(raw.trim()).unwrap_or_else(|_| raw.to_string());
    let last = text.lines().map(str::trim).rfind(|l| !l.is_empty())?;
    let letter: String = last.chars().filter(|c| c.is_ascii_alphabetic()).collect();
    match letter.as_str() {
        "F" => Some(FOR),
        "A" => Some(AGAINST),
        "N" => Some(NEITHER),
        _ => None,
    }
}

/// Set a disputed statement's value to `now`, with why: the reader's value
/// and the check's words.
fn correct(sections: &mut [SectionExtraction], it: &Item, now: &str, words: &str) -> bool {
    let claim = &mut sections[it.section].claims[it.claim];
    let fields = claim
        .attributes
        .get_mut(CLAIM_FIELDS_ATTRIBUTE)
        .and_then(Value::as_object_mut)
        .expect("an item's claim carries its read fields");
    if supported(fields, &it.field).is_none() {
        return false;
    }
    fields.insert(
        it.field.clone(),
        json!({
            "status": "supported",
            "value": now,
            "evidence": words,
            "corrected": {"reader_wrote": it.value, "by": "field_check and its tiebreak"},
        }),
    );
    claim.attributes.insert(it.field.clone(), json!(now));
    true
}

fn opposite(a: &str, b: &str) -> bool {
    (a == FOR && b == AGAINST) || (a == AGAINST && b == FOR)
}

/// The items' calls: at most [`PER_CALL`] items each, and never two
/// sections' items in one. Batches across the whole run shifted with any
/// window read again: on all of SEP, 4,731 windows read again re-asked all
/// 19,000 checks, the answer store holding none of the shifted prompts
/// (2026-12-19). Within a section, a call changes only when its section does.
fn batches(items: &[Item]) -> Vec<&[Item]> {
    let mut out = Vec::new();
    let mut start = 0;
    for i in 1..=items.len() {
        if i == items.len() || items[i].section != items[start].section || i - start == PER_CALL {
            if i > start {
                out.push(&items[start..i]);
            }
            start = i;
        }
    }
    out
}

/// Ask the items, [`PER_CALL`] to a call at most, one section's to a call:
/// each judged item's (direction, words) by its index, and the calls made.
async fn ask(items: &[Item], infer: &InferenceFn) -> (BTreeMap<usize, (String, String)>, u32) {
    let batches: Vec<&[Item]> = batches(items);
    let pending: Vec<_> = batches
        .iter()
        .map(|b| {
            let p = prompt(b);
            let infer = infer.clone();
            async move { infer(&p, None).await }
        })
        .collect();
    let answers: Vec<_> = futures::stream::iter(pending)
        .buffered(crate::enrichment::pipeline::window_in_flight())
        .collect()
        .await;
    let mut verdicts: BTreeMap<usize, (String, String)> = BTreeMap::new();
    let mut at = 0;
    for (batch, answer) in batches.iter().zip(answers) {
        match answer {
            Ok(raw) => {
                for (k, v) in judge(&raw, batch).into_iter().enumerate() {
                    if let Some(v) = v {
                        verdicts.insert(at + k, v);
                    }
                }
            }
            Err(e) => {
                warn!(error = %e, items = batch.len(), "field_check: the call failed; its readings stand")
            }
        }
        at += batch.len();
    }
    (verdicts, batches.len() as u32)
}

/// Check every statement with a listed value toward a record it names, and
/// refuse the values their own quotes take the other way.
pub async fn check_listed_fields(
    policies: &OntologyPolicies,
    sections: &mut [SectionExtraction],
    infer: &InferenceFn,
) -> FieldCheck {
    let (all, fields) = items(policies, sections);
    let mut report = FieldCheck {
        statements: all.len(),
        ..FieldCheck::default()
    };
    if all.is_empty() {
        return report;
    }
    let directions = match infer(&values_prompt(&fields), None).await {
        Ok(raw) => read_values(&raw, &fields),
        Err(e) => {
            warn!(error = %e, "field_check: the values' directions call failed; no statement is checked");
            BTreeMap::new()
        }
    };
    report.calls = 1;
    let direction_of = |it: &Item| -> Option<(&str, &str)> {
        let (runs, values) = directions.get(&(it.kind.clone(), it.field.clone()))?;
        values
            .get(&it.value)
            .map(String::as_str)
            .filter(|d| *d == FOR || *d == AGAINST)
            .map(|d| (runs.as_str(), d))
    };
    let items: Vec<Item> = all
        .iter()
        .filter_map(|it| {
            let (runs, _) = direction_of(it)?;
            let mut it = it.clone();
            if !it.toward_subject {
                it.runs = runs.to_string();
            }
            Some(it)
        })
        .collect();
    report.undirected = all.len() - items.len();
    if items.is_empty() {
        return report;
    }
    // The quote alone first; its neighbours only where it takes no side.
    // Shown at once, a neighbour's words decided a statement its own quote
    // settles: "In Germany they fight with the bourgeoisie" refused as
    // `allied with` on the France sentence's "against the conservative and
    // radical bourgeoisie" (2026-12-08).
    let alone: Vec<Item> = items
        .iter()
        .map(|it| Item {
            nearby: Vec::new(),
            ..it.clone()
        })
        .collect();
    let (mut verdicts, calls) = ask(&alone, infer).await;
    report.calls += calls;
    let open: Vec<usize> = (0..items.len())
        .filter(|k| !items[*k].nearby.is_empty())
        .filter(|k| verdicts.get(k).is_none_or(|(d, _)| d == NEITHER))
        .collect();
    if !open.is_empty() {
        let again: Vec<Item> = open.iter().map(|k| items[*k].clone()).collect();
        let (more, calls) = ask(&again, infer).await;
        report.calls += calls;
        for (j, v) in more {
            verdicts.insert(open[j], v);
        }
    }
    for (k, it) in items.iter().enumerate() {
        let (_, wrote) = direction_of(it).expect("only directed values are asked");
        match verdicts.get(&k) {
            None => {
                debug!(statement = %it.statement, quote = %it.quote, "field_check: no grounded direction; the reading stands");
                report.unjudged += 1;
            }
            Some((d, words)) if d == NEITHER => {
                debug!(statement = %it.statement, words, "field_check: the quote takes no side; the reading stands");
                report.not_said += 1;
            }
            Some((d, words)) if opposite(wrote, d) => {
                // Three readings: the reader's, the check's, and a reasoned
                // tiebreak. Two agreeing decide; with no second, the value
                // is refused as before.
                report.calls += 1;
                let third = match infer(&tiebreak_prompt(it), None).await {
                    Ok(raw) => read_tiebreak(&raw),
                    Err(e) => {
                        warn!(error = %e, statement = %it.statement, "field_check: a tiebreak call failed");
                        None
                    }
                };
                // The field's one value the check's way, when it has one.
                let reverse: Vec<&String> = directions
                    .get(&(it.kind.clone(), it.field.clone()))
                    .map(|(_, values)| {
                        values
                            .iter()
                            .filter(|(_, v)| *v == d)
                            .map(|(k, _)| k)
                            .collect()
                    })
                    .unwrap_or_default();
                match (third, reverse.as_slice()) {
                    (Some(t), [now]) if t == d => {
                        info!(statement = %it.statement, value = %it.value, now = %now, words, "field_check: the tiebreak reads it the check's way; the value is corrected");
                        if correct(sections, it, now, words) {
                            report.corrected.push((
                                it.quote.clone(),
                                it.field.clone(),
                                it.value.clone(),
                                (*now).clone(),
                            ));
                        }
                        continue;
                    }
                    (Some(t), _) if t == wrote => {
                        info!(statement = %it.statement, value = %it.value, words, "field_check: the tiebreak reads it the reader's way; the reading stands");
                        report.disputed_kept += 1;
                        continue;
                    }
                    _ => {}
                }
                info!(statement = %it.statement, value = %it.value, words, "field_check: the quote goes the other way; the listed value is refused");
                if refuse(sections, it, words, d) {
                    report.reversed.push((
                        it.quote.clone(),
                        it.field.clone(),
                        it.value.clone(),
                        words.clone(),
                    ));
                }
            }
            Some((_, words)) => {
                debug!(statement = %it.statement, words, "field_check: the quote takes the value's direction");
                report.says += 1;
            }
        }
    }
    report
}

#[cfg(test)]
#[path = "field_check_tests.rs"]
mod tests;
