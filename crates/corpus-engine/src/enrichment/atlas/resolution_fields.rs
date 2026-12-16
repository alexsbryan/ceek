// SPDX-License-Identifier: AGPL-3.0-or-later
//! Claim fields RESOLVE reads from the page rather than the reader, and one
//! cell's claims at two precisions (spec/ONTOLOGY.md 4.8).
//!
//! - `heading` ([`HeadingDecl`]): whose statement a figure is in, read from
//!   the page's heading, compared with the filer's names. The reader, asked,
//!   answered "the filer" for every figure of 20 development filings,
//!   Amcor's cross-guarantee group included (rung 8-SEC, 2026-11-29).
//! - `scales` ([`ScalesDecl`]): a figure's scale from its page's own words
//!   (a fixed scale by unit, the word after the figure, the nearest header
//!   above it); a page stating none refuses the claim. The reader read
//!   Adobe's "(in thousands)" figures as ones.
//! - `cells` ([`CellsDecl`]): an MD&A's "$2,199.7 million" and the statement's
//!   exact 2,199,728 thousand are one statement at two precisions; the finer
//!   is kept and records the coarser, and figures that disagree are both kept.

use std::collections::{BTreeMap, BTreeSet};

use regex::Regex;
use serde_json::{json, Value};
use tracing::info;

use super::resolution_documents::{SectionDocuments, SourceDocument};
use super::resolution_rules::PIN_ATTRIBUTE;
use crate::enrichment::ontology::{CellsDecl, HeadingDecl, OntologyPolicies, ScalesDecl};
use crate::enrichment::pipeline::atlas::ClaimSketch;
use crate::enrichment::pipeline::document_read::SOURCE_DOCUMENT_ATTRIBUTE;
use crate::enrichment::pipeline::types::{PhaseFailure, PhaseFailureKind, PipelinePhase};
use crate::enrichment::pipeline::SectionExtraction;

/// How a heading field was read, on each claim given one.
pub const HEADING_ATTRIBUTE: &str = "__heading";
/// How a scale was read.
pub const SCALE_ATTRIBUTE: &str = "__scale";
/// The coarser claims a kept claim is consistent with.
pub const CONSISTENT_ATTRIBUTE: &str = "__consistent";

const SUFFIXES: &[&str] = &[
    "company",
    "corporation",
    "corp",
    "inc",
    "incorporated",
    "plc",
    "llc",
    "ltd",
    "limited",
    "co",
    "holdings",
    "group",
    "nv",
    "sa",
    "ag",
    "lp",
];
const STOP: &[&str] = &["the", "and", "of", "&"];

fn words(name: &str) -> Vec<String> {
    name.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// A name's core words (no articles, no corporate suffix) and its suffix.
fn core(name: &str) -> (Vec<String>, Option<String>) {
    let mut w: Vec<String> = words(name)
        .into_iter()
        .filter(|w| !STOP.contains(&w.as_str()))
        .collect();
    // "and Subsidiaries" and the like follow a heading's name.
    if let Some(i) = w
        .iter()
        .position(|x| x == "subsidiaries" || x == "consolidated")
    {
        w.truncate(i);
    }
    let suffix = w.last().filter(|x| SUFFIXES.contains(&x.as_str())).cloned();
    if suffix.is_some() {
        w.pop();
    }
    (w, suffix)
}

/// Whether `a` and `b` name one company: their cores' letters, one holding
/// the other, or one's initials the other, and never two different suffixes
/// ("PG&E Corporation" is not "Pacific Gas and Electric Company").
pub fn same_company(a: &str, b: &str) -> bool {
    let ((wa, sa), (wb, sb)) = (core(a), core(b));
    if let (Some(x), Some(y)) = (&sa, &sb) {
        if x != y {
            return false;
        }
    }
    let (ca, cb) = (wa.concat(), wb.concat());
    if ca.len() < 2 || cb.len() < 2 {
        return false;
    }
    let initials = |w: &[String]| {
        w.iter()
            .filter_map(|x| x.chars().next())
            .collect::<String>()
    };
    ca.contains(&cb)
        || cb.contains(&ca)
        || (wa.len() > 1 && initials(&wa) == cb)
        || (wb.len() > 1 && initials(&wb) == ca)
}

struct Heading<'a> {
    decl: &'a HeadingDecl,
    names: Regex,
    aliases: Option<Regex>,
    others: Vec<Regex>,
}

/// The heading field of a claim on `doc`, and how it was read.
fn read_heading(h: &Heading<'_>, doc: &SourceDocument, filer_names: &[String]) -> (String, Value) {
    let text = doc.raw_body();
    let block: Vec<&str> = text
        .lines()
        .filter(|l| l.chars().any(char::is_alphabetic))
        .take(h.decl.lines)
        .collect();
    let block = block.join("\n");
    if let Some(m) = h.others.iter().find_map(|r| r.find(&block)) {
        return (
            h.decl.other_value.clone(),
            json!({ "heading": m.as_str(), "by": "a heading of another entity's statement" }),
        );
    }
    let named: Vec<String> = h
        .names
        .captures_iter(&block)
        .filter_map(|c| c.name("name").map(|m| m.as_str().trim().to_string()))
        .filter(|n| !n.is_empty())
        .collect();
    if named.is_empty() {
        return (
            h.decl.filer_value.clone(),
            json!({ "by": "no heading names an entity: admitted, the absence recorded" }),
        );
    }
    for n in &named {
        if !filer_names.iter().any(|f| same_company(n, f)) {
            return (
                h.decl.other_value.clone(),
                json!({ "heading": n, "by": "a heading naming a company that is none of the filer's names" }),
            );
        }
    }
    (
        h.decl.filer_value.clone(),
        json!({ "heading": named, "by": "a heading naming the filer" }),
    )
}

struct Scales<'a> {
    decl: &'a ScalesDecl,
    headers: Vec<(Regex, &'a str, &'a [String])>,
}

fn digits_of(value: &str) -> String {
    value
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '.')
        .collect::<String>()
        .trim_matches('.')
        .to_string()
}

/// A claim's scale from its page, and how; or why none is stated.
/// The scale a page's first header for a unit states: one whose `units`
/// holds it, else one for every unit.
/// The spans of a page's header matches bound to other units than `unit`
/// ("shares in 000's" for a dollar figure): a header for every unit inside
/// one of them states that unit's scale, not this one's.
fn bound_elsewhere(s: &Scales<'_>, text: &str, unit: &str) -> Vec<(usize, usize)> {
    s.headers
        .iter()
        .filter(|(_, _, units)| !units.is_empty() && !units.iter().any(|u| u == unit))
        .flat_map(|(re, _, _)| re.find_iter(text).map(|m| (m.start(), m.end())))
        .collect()
}

fn inside(spans: &[(usize, usize)], m: &regex::Match<'_>) -> bool {
    spans.iter().any(|(a, b)| m.start() < *b && *a < m.end())
}

fn page_scale<'a>(s: &Scales<'a>, text: &str, unit: &str) -> Option<&'a str> {
    let elsewhere = bound_elsewhere(s, text, unit);
    let first = |fits: bool| {
        s.headers
            .iter()
            .filter(|(_, _, units)| {
                if fits {
                    units.iter().any(|u| u == unit)
                } else {
                    units.is_empty()
                }
            })
            .filter_map(|(re, v, _)| {
                re.find_iter(text)
                    .find(|m| !inside(&elsewhere, m))
                    .map(|m| (m.start(), *v))
            })
            .min_by_key(|(p, _)| *p)
            .map(|(_, v)| v)
    };
    first(true).or_else(|| first(false))
}

fn read_scale(
    s: &Scales<'_>,
    claim: &ClaimSketch,
    text: &str,
    group: Option<&(String, usize, usize)>,
) -> Result<(String, Value), String> {
    let get = |f: &str| {
        claim
            .attributes
            .get(f)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_string()
    };
    let by = get(&s.decl.by);
    if let Some(v) = s.decl.fixed.get(&by) {
        return Ok((
            v.clone(),
            json!({ "by": format!("fixed for {} {by:?}", s.decl.by) }),
        ));
    }
    let value = digits_of(&get(&s.decl.value));
    // The word printed right after the figure in its quote ("$73.7 billion").
    let toks: Vec<&str> = claim.content.split_whitespace().collect();
    for (i, t) in toks.iter().enumerate() {
        if !value.is_empty() && digits_of(t) == value {
            if let Some(next) = toks.get(i + 1) {
                let w = next
                    .trim_matches(|c: char| !c.is_alphabetic())
                    .to_lowercase();
                if let Some(v) = s.decl.words.get(&w) {
                    return Ok((
                        v.clone(),
                        json!({ "by": format!("the word after the figure, {w:?}") }),
                    ));
                }
            }
        }
    }
    // A fraction ("1-2/3 cents") is no figure this field can scale.
    let raw = get(&s.decl.value);
    if raw.contains('/') {
        return Err(format!("{raw:?} is a fraction, which no scale reads"));
    }
    // A count printed in full, of a unit whose counts are so printed (a share
    // count of ten digits under a "$ in millions" table): its digits are it.
    let digits = value.chars().filter(char::is_ascii_digit).count();
    if let (Some(n), Some(v)) = (s.decl.full_digits, &s.decl.full_value) {
        if s.decl.full_units.iter().any(|u| u == &by) && digits >= n && !value.contains('.') {
            return Ok((
                v.clone(),
                json!({ "by": format!("a {by} count printed in full, {n} or more digits") }),
            ));
        }
    }
    // The nearest header above the claim on its page; else, for its unit,
    // the page's own header anywhere (a statement continued from its
    // titled page, the header at the foot).
    let at = claim
        .attributes
        .get(PIN_ATTRIBUTE)
        .and_then(|p| p.get("end"))
        .and_then(Value::as_u64)
        .map(|chars| {
            text.char_indices()
                .nth(chars as usize)
                .map_or(text.len(), |(b, _)| b)
        })
        .or_else(|| {
            let first = claim
                .content
                .split_whitespace()
                .take(4)
                .collect::<Vec<_>>()
                .join(" ");
            text.find(&first)
                .map(|i| (i + claim.content.len()).min(text.len()))
        })
        .unwrap_or(text.len());
    let pick = |hay: &str, last: bool| -> Option<(usize, bool, &str, String)> {
        let elsewhere = bound_elsewhere(s, hay, &by);
        let mut best: Option<(usize, bool, &str, String)> = None;
        for (re, v, units) in &s.headers {
            let fits = units.iter().any(|u| u == &by);
            if !units.is_empty() && !fits {
                continue;
            }
            for m in re.find_iter(hay).filter(|m| !inside(&elsewhere, m)) {
                let better = best.as_ref().map_or(true, |(p, f, _, _)| {
                    (if last { m.start() > *p } else { m.start() < *p })
                        || (m.start() == *p && fits && !*f)
                });
                if better {
                    best = Some((m.start(), fits, *v, m.as_str().to_string()));
                }
            }
        }
        best
    };
    if let Some((_, _, v, words)) = pick(&text[..at.min(text.len())], true) {
        return Ok((
            v.to_string(),
            json!({ "by": format!("the header above it, {words:?}") }),
        ));
    }
    if let Some((_, _, v, words)) = pick(text, false) {
        return Ok((
            v.to_string(),
            json!({ "by": format!("its page's header, below it, {words:?}") }),
        ));
    }
    match (s.decl.full_digits, &s.decl.full_value) {
        (Some(n), Some(v)) if s.decl.full_units.iter().any(|u| u == &by) && digits >= n => Ok((
            v.clone(),
            json!({ "by": format!("printed in full, {n} or more digits, under no scale header") }),
        )),
        _ => match group {
            Some((v, n, of)) => Ok((
                v.clone(),
                json!({ "by": format!("its page states none; {n} of the {of} pages of its filing that state one for its unit state {v:?}") }),
            )),
            None => Err("its page states no scale, and none is printed with it".into()),
        },
    }
}

/// What the passes did, per kind.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PageFieldsReport {
    /// Kind → (filer's, another entity's, no heading name).
    pub headings: BTreeMap<String, [usize; 3]>,
    /// Kind → (read, refused).
    pub scales: BTreeMap<String, [usize; 2]>,
}

impl PageFieldsReport {
    pub fn summary_lines(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .headings
            .iter()
            .map(|(k, [f, o, n])| format!("heading {k}: {f} claim(s) on the filer's headings ({n} with no heading name), {o} on another entity's"))
            .collect();
        out.extend(self.scales.iter().map(|(k, [r, x])| format!("scales {k}: {r} scale(s) read from the page, {x} claim(s) refused (no scale stated)")));
        out
    }
}

fn refuse(
    sid: &str,
    kind: &str,
    claim: &ClaimSketch,
    why: String,
    failures: &mut Vec<PhaseFailure>,
) {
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
}

/// Read each `heading` and `scales` field of the kinds that declare them from
/// the claims' pages, in place; remove the claims refused, each recorded.
pub fn read_page_fields(
    sections: &mut [SectionExtraction],
    documents: &SectionDocuments,
    policies: &OntologyPolicies,
    failures: &mut Vec<PhaseFailure>,
) -> Result<PageFieldsReport, String> {
    let compile = |p: &str| Regex::new(p).map_err(|e| format!("pattern {p:?}: {e}"));
    let mut headings: BTreeMap<&str, Heading<'_>> = BTreeMap::new();
    let mut scales: BTreeMap<&str, Scales<'_>> = BTreeMap::new();
    for t in &policies.shape.types {
        if let Some(h) = &t.heading {
            headings.insert(
                &t.name,
                Heading {
                    decl: h,
                    names: compile(&h.names)?,
                    aliases: h.aliases.as_deref().map(compile).transpose()?,
                    others: h
                        .others
                        .iter()
                        .map(|p| compile(p))
                        .collect::<Result<_, _>>()?,
                },
            );
        }
        if let Some(s) = &t.scales {
            let headers = s
                .headers
                .iter()
                .map(|h| Ok((compile(&h.pattern)?, h.value.as_str(), h.units.as_slice())))
                .collect::<Result<Vec<_>, String>>()?;
            scales.insert(&t.name, Scales { decl: s, headers });
        }
    }
    let mut report = PageFieldsReport::default();
    if headings.is_empty() && scales.is_empty() {
        return Ok(report);
    }
    // The filer's names per group: its `filer` fields' values, and the cover's
    // registrant names (all when it names one, those matching a filer field
    // when it names several).
    let mut filer_names: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
    for (kind, h) in &headings {
        let mut fields: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut aliases: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for section in documents.sections() {
            for doc in documents.documents_for_section(section) {
                let Some(group) = doc.metadata().get(&h.decl.within).and_then(Value::as_str) else {
                    continue;
                };
                for f in &h.decl.filer {
                    if let Some(v) = doc.metadata().get(f).and_then(Value::as_str) {
                        fields
                            .entry(group.to_string())
                            .or_default()
                            .insert(v.to_string());
                    }
                }
                if let Some(re) = &h.aliases {
                    for c in re.captures_iter(&doc.raw_body()) {
                        if let Some(n) = c.name("name") {
                            let n = n.as_str().split_whitespace().collect::<Vec<_>>().join(" ");
                            if !n.is_empty() {
                                aliases.entry(group.to_string()).or_default().insert(n);
                            }
                        }
                    }
                }
            }
        }
        for (group, own) in fields {
            let mut names: Vec<String> = own.iter().cloned().collect();
            let found = aliases.get(&group).cloned().unwrap_or_default();
            let distinct: Vec<&String> =
                found.iter().fold(Vec::new(), |mut acc: Vec<&String>, n| {
                    if !acc.iter().any(|a| same_company(a, n)) {
                        acc.push(n);
                    }
                    acc
                });
            if distinct.len() == 1 {
                names.extend(found.iter().cloned());
            } else {
                names.extend(
                    found
                        .iter()
                        .filter(|n| own.iter().any(|o| same_company(o, n)))
                        .cloned(),
                );
            }
            filer_names.insert((kind.to_string(), group), names);
        }
    }
    // The filing's own scale per unit (`scales.within`): of its pages that
    // state one for the unit, the scale most state, with how many and of how
    // many; a page stating none takes it.
    let mut group_scales: BTreeMap<(String, String, String), (String, usize, usize)> =
        BTreeMap::new();
    for (kind, s) in &scales {
        let Some(within) = &s.decl.within else {
            continue;
        };
        let units: BTreeSet<String> = sections
            .iter()
            .flat_map(|sec| sec.claims.iter())
            .filter(|c| c.claim_kind.as_deref() == Some(*kind))
            .filter_map(|c| c.attributes.get(&s.decl.by).and_then(Value::as_str))
            .map(|u| u.trim().to_string())
            .collect();
        let mut counts: BTreeMap<(String, String), BTreeMap<String, usize>> = BTreeMap::new();
        let mut seen: BTreeSet<String> = BTreeSet::new();
        for section in documents.sections() {
            for doc in documents.documents_for_section(section) {
                if !seen.insert(doc.key().to_string()) {
                    continue;
                }
                let Some(group) = doc.metadata().get(within).and_then(Value::as_str) else {
                    continue;
                };
                let text = doc.raw_body();
                for u in &units {
                    if let Some(v) = page_scale(s, &text, u) {
                        *counts
                            .entry((group.to_string(), u.clone()))
                            .or_default()
                            .entry(v.to_string())
                            .or_default() += 1;
                    }
                }
            }
        }
        for ((group, unit), by) in counts {
            let of: usize = by.values().sum();
            // Only a scale most of them state: a filing split between two is none.
            if let Some((v, n)) = by
                .into_iter()
                .max_by_key(|(_, n)| *n)
                .filter(|(_, n)| 2 * n > of)
            {
                group_scales.insert((kind.to_string(), group, unit), (v, n, of));
            }
        }
    }
    for section in sections.iter_mut() {
        let sid = section.section_id.clone();
        section.claims.retain_mut(|claim| {
            let Some(kind) = claim.claim_kind.clone() else {
                return true;
            };
            let doc = claim
                .attributes
                .get(SOURCE_DOCUMENT_ATTRIBUTE)
                .and_then(Value::as_str)
                .and_then(|d| documents.document_for_section(&sid, d));
            if let Some(h) = headings.get(kind.as_str()) {
                let tally = report.headings.entry(kind.clone()).or_default();
                let Some(doc) = doc else {
                    return true;
                };
                let group = doc
                    .metadata()
                    .get(&h.decl.within)
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let empty = Vec::new();
                let names = filer_names
                    .get(&(kind.clone(), group.to_string()))
                    .unwrap_or(&empty);
                let (value, how) = read_heading(h, doc, names);
                if value == h.decl.other_value {
                    tally[1] += 1;
                } else {
                    tally[0] += 1;
                    if how.get("heading").is_none() {
                        tally[2] += 1;
                    }
                }
                claim
                    .attributes
                    .insert(h.decl.field.clone(), Value::String(value));
                claim.attributes.insert(HEADING_ATTRIBUTE.into(), how);
            }
            if let Some(s) = scales.get(kind.as_str()) {
                let tally = report.scales.entry(kind.clone()).or_default();
                let text = doc.map(|d| d.raw_body()).unwrap_or_default();
                // The figure as its quote prints it: a reader's ".01" for the
                // page's "0.01", or the reverse, is the page's spelling.
                if let Some(v) = claim
                    .attributes
                    .get(&s.decl.value)
                    .and_then(Value::as_str)
                    .map(str::to_string)
                {
                    if let Some(p) = as_printed(&v, &claim.content) {
                        claim
                            .attributes
                            .insert(s.decl.value.clone(), Value::String(p));
                    }
                }
                let unit = claim
                    .attributes
                    .get(&s.decl.by)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                let group = s.decl.within.as_ref().and_then(|w| {
                    let g = doc?.metadata().get(w)?.as_str()?;
                    group_scales.get(&(kind.clone(), g.to_string(), unit))
                });
                match read_scale(s, claim, &text, group) {
                    Ok((v, how)) => {
                        tally[0] += 1;
                        claim
                            .attributes
                            .insert(s.decl.field.clone(), Value::String(v));
                        claim.attributes.insert(SCALE_ATTRIBUTE.into(), how);
                    }
                    Err(why) => {
                        tally[1] += 1;
                        refuse(
                            &sid,
                            &kind,
                            claim,
                            format!("its scale is not stated: {why}"),
                            failures,
                        );
                        return false;
                    }
                }
            }
            true
        });
    }
    for (k, t) in &report.headings {
        info!(
            kind = k,
            filer = t[0],
            other = t[1],
            unnamed = t[2],
            "atlas/fields: headings read"
        );
    }
    Ok(report)
}

/// A printed figure's amount and the half-unit of its last digit.
fn amount(value: &str, factor: f64) -> Option<(f64, f64)> {
    let v = value.trim();
    let negative = v.starts_with('-') || v.starts_with('(');
    let body: String = v
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    let x: f64 = body.trim_matches('.').parse().ok()?;
    let decimals = body.split_once('.').map_or(0, |(_, f)| f.len()) as i32;
    let sign = if negative { -1.0 } else { 1.0 };
    Some((sign * x * factor, 0.5 * 10f64.powi(-decimals) * factor))
}

/// Resolve each `cells` kind's claims of one cell at two precisions, in place:
/// a claim whose amount agrees with a finer claim's within its own rounding is
/// removed and recorded on the finer as consistent. Returns kind → removed.
pub fn resolve_cells(
    sections: &mut [SectionExtraction],
    documents: &SectionDocuments,
    policies: &OntologyPolicies,
) -> BTreeMap<String, usize> {
    let decls: BTreeMap<&str, &CellsDecl> = policies
        .shape
        .types
        .iter()
        .filter_map(|t| Some((t.name.as_str(), t.cells.as_ref()?)))
        .collect();
    let mut removed: BTreeMap<String, usize> = BTreeMap::new();
    if decls.is_empty() {
        return removed;
    }
    // Every claim of a cell: (section index, claim index, amount, half-unit).
    type Key = (String, String, Vec<String>);
    let mut cells: BTreeMap<Key, Vec<(usize, usize, f64, f64)>> = BTreeMap::new();
    for (si, section) in sections.iter().enumerate() {
        for (ci, claim) in section.claims.iter().enumerate() {
            let Some((kind, d)) = claim
                .claim_kind
                .as_deref()
                .and_then(|k| Some((k, *decls.get(k)?)))
            else {
                continue;
            };
            let get = |f: &str| {
                claim
                    .attributes
                    .get(f)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            };
            let group = claim
                .attributes
                .get(SOURCE_DOCUMENT_ATTRIBUTE)
                .and_then(Value::as_str)
                .and_then(|doc| documents.document_for_section(&section.section_id, doc))
                .and_then(|doc| {
                    doc.metadata()
                        .get(&d.within)
                        .and_then(Value::as_str)
                        .map(str::to_string)
                });
            let (Some(group), Some(factor)) = (group, d.scales.get(&get(&d.scale))) else {
                continue;
            };
            let Some((a, half)) = amount(&get(&d.value), *factor) else {
                continue;
            };
            let key = (
                kind.to_string(),
                group,
                d.fields.iter().map(|f| get(f)).collect(),
            );
            cells.entry(key).or_default().push((si, ci, a, half));
        }
    }
    let mut drop: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
    for ((kind, _, _), claims) in &cells {
        let Some(&(fs, fc, fa, fh)) = claims.iter().min_by(|x, y| x.3.total_cmp(&y.3)) else {
            continue;
        };
        let mut consistent = Vec::new();
        for &(si, ci, a, h) in claims {
            // A coarser figure the finer one rounds to: one statement.
            if h > fh && (a - fa).abs() <= h + 1e-9 * fa.abs().max(1.0) {
                drop.entry(si).or_default().insert(ci);
                consistent.push(json!({ "quote": sections[si].claims[ci].content, "amount": a }));
                *removed.entry(kind.clone()).or_default() += 1;
            }
        }
        if !consistent.is_empty() {
            sections[fs].claims[fc]
                .attributes
                .insert(CONSISTENT_ATTRIBUTE.into(), Value::Array(consistent));
        }
        // Disagreeing claims of a concept with a preferred label: keep those
        // whose label matches, when some do and some do not.
        let concept = sections[fs].claims[fc]
            .attributes
            .get(
                decls[kind.as_str()]
                    .fields
                    .first()
                    .map(String::as_str)
                    .unwrap_or_default(),
            )
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if let Some(re) = decls[kind.as_str()]
            .prefer
            .get(&concept)
            .and_then(|p| regex::Regex::new(p).ok())
        {
            let label = |si: usize, ci: usize| {
                let c = &sections[si].claims[ci].content;
                c.split(|ch: char| ch.is_ascii_digit() || ch == '$')
                    .next()
                    .unwrap_or_default()
                    .to_string()
            };
            let kept: Vec<&(usize, usize, f64, f64)> = claims
                .iter()
                .filter(|x| !drop.get(&x.0).is_some_and(|d| d.contains(&x.1)))
                .collect();
            let labels: Vec<String> = kept.iter().map(|x| label(x.0, x.1)).collect();
            let amounts: Vec<(f64, f64)> = kept.iter().map(|x| (x.2, x.3)).collect();
            if let Some(keep) = preferred(&labels, &amounts, &re) {
                for (x, k) in kept.iter().zip(&keep) {
                    if !k {
                        drop.entry(x.0).or_default().insert(x.1);
                        *removed.entry(kind.clone()).or_default() += 1;
                    }
                }
            }
        }
    }
    for (si, cis) in drop {
        let mut i = 0usize;
        sections[si].claims.retain(|_| {
            let keep = !cis.contains(&i);
            i += 1;
            keep
        });
    }
    for (k, n) in &removed {
        info!(
            kind = k,
            removed = n,
            "atlas/fields: coarser claims of a cell kept as consistent with the finer"
        );
    }
    removed
}

#[cfg(test)]
#[path = "resolution_fields_tests.rs"]
mod tests;

/// The quote's own spelling of `value` when the reader wrote it otherwise
/// (".01" for "0.01"): the quote's figure of equal amount, signed as `value`
/// is. None when the quote prints `value`'s digits as they are, or no figure
/// of its amount.
pub fn as_printed(value: &str, quote: &str) -> Option<String> {
    let num = |t: &str| -> Option<f64> {
        let d: String = t
            .chars()
            .filter(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        d.trim_matches('.')
            .parse()
            .ok()
            .filter(|_| d.chars().any(|c| c.is_ascii_digit()))
            .map(|x: f64| {
                if d.starts_with('.') {
                    format!("0{d}").parse().unwrap_or(x)
                } else {
                    x
                }
            })
    };
    let bare = |t: &str| {
        t.trim_matches(|c: char| !(c.is_ascii_digit() || c == '.'))
            .replace(',', "")
    };
    let want = bare(value);
    let amount = num(value)?;
    let toks: Vec<String> = quote
        .split_whitespace()
        .map(bare)
        .filter(|t| !t.is_empty())
        .collect();
    if toks.iter().any(|t| *t == want) {
        return None;
    }
    let found = toks
        .iter()
        .find(|t| num(t).is_some_and(|x| (x - amount).abs() < 1e-9))?;
    let negative = value.trim_start().starts_with(['-', '(']);
    Some(if negative {
        format!("-{found}")
    } else {
        found.clone()
    })
}

/// Which of one cell's claims a `prefer` pattern keeps: when their amounts
/// disagree and some labels match and some do not, those that match; else none
/// is decided (None).
pub fn preferred(
    labels: &[String],
    amounts: &[(f64, f64)],
    re: &regex::Regex,
) -> Option<Vec<bool>> {
    let first = amounts.first()?;
    let disagree = amounts
        .iter()
        .any(|(a, h)| (a - first.0).abs() > h.max(first.1));
    let matching: Vec<bool> = labels.iter().map(|l| re.is_match(l)).collect();
    (disagree && matching.iter().any(|m| *m) && matching.iter().any(|m| !*m)).then_some(matching)
}
