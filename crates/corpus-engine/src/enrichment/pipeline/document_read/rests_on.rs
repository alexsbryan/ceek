// SPDX-License-Identifier: AGPL-3.0-or-later
//! Where a reference may rest besides its quote (`AttrDecl::rests_on`): the
//! people a document field lists. A message's "Can you reschedule?" names no
//! one; its addressee is the one its `to` field lists. The reference stands
//! when the declared fields list its person, and, when they list several, the
//! reader's evidence names that one: a field of several people with words that
//! name none of them is refused, never guessed.
//!
//! A field is read as an address list in any of the forms extractors write:
//! `a@x.org, b@y.org`, `"Name" <a@x.org>`, a display-name list
//! (`Last, First </O=ORG/...>`), or several forms of one list joined by `; `
//! (`email_rfc5322::combine_identity`). The people it lists are counted by
//! their addresses (`local@domain.tld`); a field with none is counted as
//! unknown, so it grounds only a reference its evidence names.

use serde_json::{Map, Value};

/// Why the reference read as `value` (its particular going by `names`, the
/// reader citing `evidence`) does not rest on the document `fields` named,
/// or `None` when it does.
pub(super) fn ungrounded_by_fields(
    metadata: &Map<String, Value>,
    fields: &[&str],
    value: &str,
    names: &[String],
    evidence: &str,
    body: &str,
) -> Option<String> {
    let listed: Vec<(&str, String)> = fields
        .iter()
        .filter_map(|f| field_text(metadata, f).map(|t| (*f, t)))
        .collect();
    let declared = fields.join(", ");
    if listed.is_empty() {
        return Some(format!(
            "reference ({value:?}) is not named in the claim's quote, and the document has none of the fields it may rest on ({declared})"
        ));
    }
    let mut wanted: Vec<String> = names.to_vec();
    wanted.push(value.to_string());
    let holding: Vec<&(&str, String)> = listed
        .iter()
        .filter(|(_, text)| wanted.iter().any(|w| lists(text, w)))
        .collect();
    let Some((field, _)) = holding.first() else {
        return Some(format!(
            "reference ({value:?}) is not named in the claim's quote, and the document's {declared} do not list it"
        ));
    };
    let people: usize = listed.iter().map(|(_, t)| addresses(t).len()).sum();
    if people == 1 {
        return None;
    }
    // Several people, or a list whose people cannot be counted: the words the
    // reader cites must name the one (a greeting, "Andrea,"), and be the
    // document's own words, not a name its metadata carries.
    let ev = evidence.trim();
    let fold = |t: &str| {
        t.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    if !ev.is_empty()
        && fold(body).contains(&fold(ev))
        && wanted.iter().any(|w| names_same(ev, w))
        && lists(&listed_text(&listed), ev)
    {
        return None;
    }
    let several = if people == 0 {
        "lists people it does not count".to_string()
    } else {
        format!("lists {people} people")
    };
    Some(format!(
        "reference ({value:?}) is not named in the claim's quote; the document's `{field}` {several}, and the words cited ({ev:?}) name none of them"
    ))
}

fn listed_text(listed: &[(&str, String)]) -> String {
    listed
        .iter()
        .map(|(_, t)| t.as_str())
        .collect::<Vec<_>>()
        .join("; ")
}

/// A metadata field's text: a string, or a list of strings joined.
fn field_text(metadata: &Map<String, Value>, field: &str) -> Option<String> {
    let text = match metadata.get(field)? {
        Value::String(s) => s.clone(),
        Value::Array(items) => items
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", "),
        _ => return None,
    };
    let text = text.trim().to_string();
    (!text.is_empty()).then_some(text)
}

/// The distinct addresses (`local@domain.tld`) a list text holds, lowercased.
fn addresses(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in
        text.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '<' | '>' | '"' | '\''))
    {
        let t = raw
            .trim_matches(|c: char| !c.is_alphanumeric())
            .to_lowercase();
        let Some((local, domain)) = t.split_once('@') else {
            continue;
        };
        if local.is_empty() || !domain.contains('.') || domain.starts_with('.') {
            continue;
        }
        if !out.contains(&t) {
            out.push(t);
        }
    }
    out
}

/// The words of a name, lowercased, each of two or more characters.
fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 2)
        .map(str::to_lowercase)
        .collect()
}

/// Whether the list `text` lists the person `who` (an address, or a name):
/// the address itself, or every word of the name among the list's words or
/// its addresses' local parts (`Andrea` in `Reed, Andrea` or `andrea.reed@x`).
fn lists(text: &str, who: &str) -> bool {
    let who = who.trim();
    if who.is_empty() {
        return false;
    }
    let addrs = addresses(text);
    let lowered = who.to_lowercase();
    if lowered.contains('@') {
        return addrs.contains(&lowered);
    }
    let want = words(who);
    if want.is_empty() {
        return false;
    }
    let mut have = words(text);
    for a in &addrs {
        if let Some((local, _)) = a.split_once('@') {
            have.extend(words(local));
        }
    }
    want.iter().all(|w| have.contains(w))
}

/// Whether two namings plausibly name one person: an address equal, or every
/// word of the shorter among the words of the longer.
fn names_same(a: &str, b: &str) -> bool {
    let (a, b) = (a.trim().to_lowercase(), b.trim().to_lowercase());
    if a.contains('@') || b.contains('@') {
        let (wa, wb) = (address_words(&a), address_words(&b));
        return !wa.is_empty()
            && !wb.is_empty()
            && (wa.iter().all(|w| wb.contains(w)) || wb.iter().all(|w| wa.contains(w)));
    }
    let (wa, wb) = (words(&a), words(&b));
    let (short, long) = if wa.len() <= wb.len() {
        (wa, wb)
    } else {
        (wb, wa)
    };
    !short.is_empty() && short.iter().all(|w| long.contains(w))
}

fn address_words(text: &str) -> Vec<String> {
    match text.split_once('@') {
        Some((local, _)) => words(local),
        None => words(text),
    }
}

#[cfg(test)]
#[path = "rests_on_tests.rs"]
mod tests;
