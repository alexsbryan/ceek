// SPDX-License-Identifier: AGPL-3.0-or-later
//! Surface forms folded into the records their evidence names, and names of
//! records written in text (`same_as` and `mentions` on a metadata source,
//! `spec/ONTOLOGY.md` 4.10).
//!
//! A `same_as` field's values are surface forms, not keys: a commit's author
//! email beside the login the documents' author fields key a person by. Each
//! document a form is read from gives at most one vote, the first entry in
//! declaration order that names a record some key field keys: `form`, a
//! pattern over the form itself (a GitHub noreply address names its login);
//! `text`, a pattern over the document's own text naming another document,
//! whose `from` field keys the record (a commit subject's `(#N)` names pull
//! request N and its author). A form folds into the record a strict majority
//! of its votes name, and stays a record of its own otherwise; its mentions
//! all go one way, so a record never splits a form. No table maps one to the
//! other: the evidence is what the documents themselves say.
//!
//! Why per form and by majority, not per document: on the Vulkan, Metal and
//! SYCL dev slices' 1,146 commits whose GitHub login is known (the builder's
//! dev map, 2026-11-29), each commit's own evidence alone put one in the wrong
//! record (a `ggerganov@gmail.com` commit whose subject names another's pull
//! request), unanimity left 278 unfolded, and the majority folded 1,121, none
//! wrongly. A form the target's login was renamed away from (`…+bandoti@users
//! .noreply`, now `mtmcp`) names no record and so gives no vote.
//!
//! `mentions` reads names of records in the text, outside markdown code: a
//! match names the record its key gives when a key field keys that record,
//! and nothing otherwise; it makes no record and is no participant of the
//! document (a mention is not a field: on the same slices `@echo` and
//! `@autoreleasepool` stood in code, `@32k` in prose naming no one).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use regex::Regex;
use serde_json::{json, Map, Value};

use super::fields::{addresses, scalars_of, sighting, Exclusion, Item};
use super::SectionDocuments;
use crate::enrichment::ontology::{FieldReader, MetadataSourceDecl};
use crate::enrichment::reconciliation::identity_signals::exact_identity_value;

/// The attribute a record carries for every surface form a `same_as` field
/// read for it: `[{form, folded, mentions, votes: {record: n}, by: {entry: n}}]`.
pub const SAME_AS_ATTRIBUTE: &str = "__same_as";

/// The attribute counting the documents whose text mentions a record.
pub const MENTIONED_ATTRIBUTE: &str = "__mentioned";

/// The participant field and trace field of a text mention.
pub const TEXT_FIELD: &str = "text";

enum Entry {
    Form {
        re: Regex,
        key: String,
    },
    Text {
        re: Regex,
        document: String,
        from: String,
    },
}

/// One type's compiled `same_as` and `mentions`.
pub(super) struct SameAs {
    /// Field → its entries in declaration order, each with its index.
    entries: BTreeMap<String, Vec<(usize, Entry)>>,
    mentions: Option<(Regex, String)>,
}

fn has_key(re: &Regex) -> bool {
    re.capture_names().any(|n| n == Some("key"))
}

/// Every reason a source's `same_as` and `mentions` cannot be read: run by
/// `recipe validate` and by [`SameAs::compile`], so the two cannot drift.
pub fn same_as_errors(src: &MetadataSourceDecl, identity: &[String]) -> Vec<String> {
    let mut errors = Vec::new();
    if src.same_as.is_empty() && src.mentions.is_none() {
        return errors;
    }
    if identity.len() != 1 {
        errors.push(format!(
            "`same_as` and `mentions` fold forms into records by one identity key; the type has {}",
            identity.len()
        ));
    }
    let pattern = |what: &str, p: &str, errors: &mut Vec<String>| match Regex::new(p) {
        Ok(re) if has_key(&re) => {}
        Ok(_) => errors.push(format!("{what} `{p}` has no `key` group")),
        Err(e) => errors.push(format!("{what} `{p}` is not a regular expression: {e}")),
    };
    let template = |what: &str, t: &Option<String>, errors: &mut Vec<String>| match t {
        Some(t) if t.contains("{key}") => {}
        Some(t) => errors.push(format!("{what} `{t}` holds no `{{key}}`")),
        None => errors.push(format!("{what} is missing")),
    };
    let keyed: BTreeSet<&str> = src
        .metadata
        .iter()
        .map(String::as_str)
        .filter(|f| !src.same_as.iter().any(|s| s.field == *f))
        .collect();
    if keyed.is_empty() {
        errors.push("every `metadata` field is a `same_as` field; a form folds into a record a key field keys".into());
    }
    for (i, s) in src.same_as.iter().enumerate() {
        let at = format!("same_as[{i}]");
        if !src.metadata.contains(&s.field) {
            errors.push(format!("{at}: `{}` is not one of `metadata`", s.field));
        }
        match (&s.form, &s.text) {
            (Some(f), None) => {
                pattern(&format!("{at}: form"), f, &mut errors);
                template(&format!("{at}: key"), &s.key, &mut errors);
                if s.document.is_some() || s.from.is_some() {
                    errors.push(format!(
                        "{at}: `document` and `from` go with `text`, not `form`"
                    ));
                }
            }
            (None, Some(t)) => {
                pattern(&format!("{at}: text"), t, &mut errors);
                template(&format!("{at}: document"), &s.document, &mut errors);
                if s.from.as_deref().is_none_or(|f| f.trim().is_empty()) {
                    errors.push(format!("{at}: `from` must name the other document's field"));
                }
                if s.key.is_some() {
                    errors.push(format!("{at}: `key` goes with `form`, not `text`"));
                }
            }
            _ => errors.push(format!("{at}: declare exactly one of `form` and `text`")),
        }
    }
    if let Some(m) = &src.mentions {
        pattern("mentions: pattern", &m.pattern, &mut errors);
        template("mentions: key", &Some(m.key.clone()), &mut errors);
    }
    errors
}

fn fill(template: &str, key: &str) -> Option<String> {
    exact_identity_value(&template.replace("{key}", key))
}

/// The byte spans of a markdown text's code: fenced blocks (``` or ~~~, to
/// the closing fence or the end) and inline spans between backtick runs of
/// one length on one line.
pub(super) fn code_spans(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut fence: Option<(usize, &str)> = None;
    let mut at = 0usize;
    for line in text.split_inclusive('\n') {
        let start = at;
        at += line.len();
        let t = line.trim_start();
        let marker = ["```", "~~~"].into_iter().find(|m| t.starts_with(m));
        match (fence, marker) {
            (None, Some(m)) => fence = Some((start, m)),
            (Some((s, open)), Some(m)) if m == open => {
                out.push((s, at));
                fence = None;
            }
            (Some(_), _) => {}
            (None, None) => {
                let b = line.as_bytes();
                let mut i = 0;
                while i < b.len() {
                    if b[i] != b'`' {
                        i += 1;
                        continue;
                    }
                    let run = b[i..].iter().take_while(|c| **c == b'`').count();
                    let open = i;
                    let mut j = i + run;
                    let mut closed = None;
                    while j < b.len() {
                        if b[j] == b'`' {
                            let r = b[j..].iter().take_while(|c| **c == b'`').count();
                            if r == run {
                                closed = Some(j + r);
                                break;
                            }
                            j += r;
                        } else {
                            j += 1;
                        }
                    }
                    match closed {
                        Some(end) => {
                            out.push((start + open, start + end));
                            i = end;
                        }
                        None => i = open + run,
                    }
                }
            }
        }
    }
    if let Some((s, _)) = fence {
        out.push((s, text.len()));
    }
    out
}

/// What the plan decided, per surface form: the record it folds into, if any.
#[derive(Debug, Default)]
pub(super) struct Plan {
    /// Surface form → the key it folds into.
    pub(super) folds: HashMap<String, String>,
    /// Surface form → what its votes were, for its record's attribute.
    pub(super) evidence: HashMap<String, Value>,
    /// The fields whose values are surface forms.
    pub(super) fields: BTreeSet<String>,
    /// Trace lines, one per surface sighting.
    pub(super) trace: Vec<Value>,
    pub(super) report: SameAsReport,
}

/// What `same_as` and `mentions` did for one type.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SameAsReport {
    /// Distinct surface forms read, and those folded into a keyed record.
    pub forms: usize,
    pub folded: usize,
    /// Forms with votes and no strict majority, and forms with no vote.
    pub split: usize,
    pub no_evidence: usize,
    /// Surface sightings folded, and kept on their own record.
    pub sightings_folded: usize,
    pub sightings_kept: usize,
    /// Text mentions naming a keyed record; naming none; inside code.
    pub mentions: usize,
    pub mentions_unknown: usize,
    pub mentions_in_code: usize,
}

impl SameAsReport {
    pub fn summary(&self, ty: &str) -> String {
        format!(
            "same_as {ty}: {} of {} surface form(s) folded into a keyed record ({} sighting(s); \
             {} kept on their own record), {} split, {} with no evidence; mentions: {} name a \
             record, {} name none, {} in code",
            self.folded,
            self.forms,
            self.sightings_folded,
            self.sightings_kept,
            self.split,
            self.no_evidence,
            self.mentions,
            self.mentions_unknown,
            self.mentions_in_code
        )
    }
}

type Doc<'a> = (&'a str, &'a str, &'a Map<String, Value>);

impl SameAs {
    /// `None` when the source declares neither; an error naming every fault.
    pub(super) fn compile(
        src: &MetadataSourceDecl,
        identity: &[String],
    ) -> Result<Option<Self>, String> {
        let errors = same_as_errors(src, identity);
        if !errors.is_empty() {
            return Err(errors.join("; "));
        }
        if src.same_as.is_empty() && src.mentions.is_none() {
            return Ok(None);
        }
        let re = |p: &str| Regex::new(p).expect("validated");
        let mut entries: BTreeMap<String, Vec<(usize, Entry)>> = BTreeMap::new();
        for (i, s) in src.same_as.iter().enumerate() {
            let e = match (&s.form, &s.text) {
                (Some(f), _) => Entry::Form {
                    re: re(f),
                    key: s.key.clone().expect("validated"),
                },
                (_, Some(t)) => Entry::Text {
                    re: re(t),
                    document: s.document.clone().expect("validated"),
                    from: s.from.clone().expect("validated"),
                },
                _ => unreachable!("validated"),
            };
            entries.entry(s.field.clone()).or_default().push((i, e));
        }
        let mentions = src
            .mentions
            .as_ref()
            .map(|m| (re(&m.pattern), m.key.clone()));
        Ok(Some(Self { entries, mentions }))
    }

    /// Decide every surface form of one type: read the keys the key fields
    /// give, every vote each surface sighting's document gives, and fold each
    /// form by a strict majority of its votes.
    pub(super) fn plan(
        &self,
        type_name: &str,
        src: &MetadataSourceDecl,
        identity: &[(&str, FieldReader)],
        excluded: &Exclusion,
        docs: &[Doc<'_>],
        documents: &SectionDocuments,
    ) -> Plan {
        let mut plan = Plan {
            fields: self.entries.keys().cloned().collect(),
            ..Plan::default()
        };
        let reads_addresses = src.reads_addresses();
        let keys_of = |fields: &Map<String, Value>, field: &str| -> Vec<(String, Option<String>)> {
            let Some(Ok(Some(scalars))) = fields.get(field).map(scalars_of) else {
                return Vec::new();
            };
            let mut out = Vec::new();
            for scalar in scalars {
                let items = if reads_addresses {
                    addresses(&scalar).unwrap_or_default()
                } else {
                    vec![Item {
                        addr: None,
                        name: None,
                    }]
                };
                for item in items {
                    if let super::fields::Sighting::Key(k) =
                        sighting(identity, excluded, &item, field, &scalar)
                    {
                        out.push((k.join("\u{1f}"), item.name.clone()));
                    }
                }
            }
            out
        };
        // The records the key fields key: the only ones a form may fold into.
        let mut keyed: HashSet<String> = HashSet::new();
        for (_, _, fields) in docs {
            for f in src.metadata.iter().filter(|f| !plan.fields.contains(*f)) {
                keyed.extend(keys_of(fields, f).into_iter().map(|(k, _)| k));
            }
        }
        let by_key = documents.by_key();
        let mut by_id: HashMap<&str, &Map<String, Value>> = HashMap::new();
        for (_, key, fields) in docs {
            by_id.insert(key, fields);
            if let Some(id) = fields.get("id").and_then(Value::as_str) {
                by_id.entry(id).or_insert(fields);
            }
        }
        // Form → (target → votes), (entry → votes), and each sighting's vote.
        let mut votes: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
        let mut by_entry: BTreeMap<String, BTreeMap<usize, usize>> = BTreeMap::new();
        let mut sightings: Vec<(String, String, String, Option<(String, usize)>)> = Vec::new();
        for (_, doc, fields) in docs {
            let text = || by_key.get(doc).map(|d| d.raw_body()).unwrap_or_default();
            let mut body: Option<String> = None;
            for (field, entries) in &self.entries {
                for (form, _) in keys_of(fields, field) {
                    if keyed.contains(&form) {
                        // a key in its own right: never a surface form
                        continue;
                    }
                    let mut vote = None;
                    for (i, e) in entries {
                        let target = match e {
                            Entry::Form { re, key } => re
                                .captures(&form)
                                .and_then(|c| c.name("key").map(|m| m.as_str().to_string()))
                                .and_then(|k| fill(key, &k)),
                            Entry::Text { re, document, from } => {
                                let body = body.get_or_insert_with(text);
                                re.captures(body)
                                    .and_then(|c| c.name("key").map(|m| m.as_str().to_string()))
                                    .and_then(|k| fill(document, &k))
                                    .and_then(|other| by_id.get(other.as_str()).copied())
                                    .and_then(|o| {
                                        let ks: BTreeSet<String> =
                                            keys_of(o, from).into_iter().map(|(k, _)| k).collect();
                                        (ks.len() == 1).then(|| ks.into_iter().next().expect("one"))
                                    })
                            }
                        };
                        if let Some(t) = target.filter(|t| keyed.contains(t)) {
                            vote = Some((t, *i));
                            break;
                        }
                    }
                    if let Some((t, i)) = &vote {
                        *votes
                            .entry(form.clone())
                            .or_default()
                            .entry(t.clone())
                            .or_default() += 1;
                        *by_entry
                            .entry(form.clone())
                            .or_default()
                            .entry(*i)
                            .or_default() += 1;
                    } else {
                        votes.entry(form.clone()).or_default();
                    }
                    sightings.push((doc.to_string(), field.clone(), form, vote));
                }
            }
        }
        plan.report.forms = votes.len();
        for (form, v) in &votes {
            let total: usize = v.values().sum();
            let top = v
                .iter()
                .max_by(|a, b| a.1.cmp(b.1).then_with(|| b.0.cmp(a.0)));
            let folds = match top {
                Some((t, n)) if 2 * n > total => Some(t.clone()),
                _ => None,
            };
            match (&folds, total) {
                (Some(t), _) => {
                    plan.report.folded += 1;
                    plan.folds.insert(form.clone(), t.clone());
                }
                (None, 0) => plan.report.no_evidence += 1,
                (None, _) => plan.report.split += 1,
            }
            plan.evidence.insert(
                form.clone(),
                json!({
                    "form": form,
                    "folded": folds.is_some(),
                    "votes": v,
                    "by": by_entry.get(form).map(|b| b.iter().map(|(i, n)| (format!("same_as[{i}]"), json!(n))).collect::<Map<_, _>>()).unwrap_or_default(),
                }),
            );
        }
        for (doc, field, form, vote) in sightings {
            let into = plan.folds.get(&form).cloned();
            if into.is_some() {
                plan.report.sightings_folded += 1;
            } else {
                plan.report.sightings_kept += 1;
            }
            plan.trace.push(json!({
                "type": type_name,
                "document": doc,
                "field": field,
                "form": form,
                "record": into.clone().unwrap_or_else(|| form.clone()),
                "folded": into.is_some(),
                "vote": vote.map(|(t, i)| json!({"record": t, "by": format!("same_as[{i}]")})),
            }));
        }
        plan
    }

    /// The records each document's text mentions, outside its code: key →
    /// documents, counted on `plan`'s report and traced. A key no record of
    /// `known` holds is counted and names nothing.
    pub(super) fn mentions(
        &self,
        type_name: &str,
        docs: &[Doc<'_>],
        documents: &SectionDocuments,
        known: &HashSet<String>,
        plan: &mut Plan,
    ) -> HashMap<String, BTreeSet<String>> {
        let mut out: HashMap<String, BTreeSet<String>> = HashMap::new();
        let Some((re, key)) = &self.mentions else {
            return out;
        };
        let by_key = documents.by_key();
        for (_, doc, _) in docs {
            let Some(text) = by_key.get(doc).map(|d| d.raw_body()) else {
                continue;
            };
            let code = code_spans(&text);
            for c in re.captures_iter(&text) {
                let Some(m) = c.name("key") else { continue };
                let whole = c.get(0).expect("match");
                if code.iter().any(|(b, e)| *b <= m.start() && m.start() < *e) {
                    plan.report.mentions_in_code += 1;
                    continue;
                }
                let Some(k) = fill(key, &m.as_str().to_lowercase()) else {
                    continue;
                };
                let names = known.contains(&k);
                if names {
                    plan.report.mentions += 1;
                    out.entry(k.clone()).or_default().insert(doc.to_string());
                } else {
                    plan.report.mentions_unknown += 1;
                }
                plan.trace.push(json!({
                    "type": type_name,
                    "document": doc,
                    "field": TEXT_FIELD,
                    "form": whole.as_str(),
                    "at": m.start(),
                    "record": names.then_some(k),
                }));
            }
        }
        out
    }
}

#[cfg(test)]
#[path = "same_as_tests.rs"]
mod tests;
