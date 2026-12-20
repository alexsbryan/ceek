// SPDX-License-Identifier: AGPL-3.0-or-later
//! The map of what a door serves (`GET /map`, `GET /map.json`).
//!
//! Every document of every served record, placed by time and by the
//! conversation it belongs to, so the owner can see the whole of it is
//! read and where each part sits; and the matters their questions opened,
//! lit on it: from the answers the door checked (its receipts, kept in the
//! data root) and from any notebook (`--notebook`). The page polls
//! `/map.json` and draws what arrived since its last look as arrivals
//! joining their conversations.
//!
//! A cited document the served record no longer holds under its key (a key
//! is its text's sha256, so a changed text has another) is a source that
//! changed after the answer: the question is flagged (`changed` on its
//! matter, every one in `flagged`), and `update` says the same at the change
//! (receipts.rs, `report_flagged`).
//!
//! Nothing here is a new setting. A record's time is its recipe's
//! `[gather] date` (else the first field holding an ISO date), its
//! conversations are `[gather] conversation` (else each document is its own),
//! one that falls silent longer than `[gather] conversation_days` and resumes
//! is drawn as a new one (as `expand_by` gathers it), a conversation is
//! labelled in the case its titles carry, and a quoted copy (`embedded_in`) is counted, not drawn: it is its
//! carrier's text again. The person is the first of PERSON_FIELDS a record's
//! documents carry (the map says which field it used), and names and
//! addresses used together are one person ([`people`]). A record whose
//! conversations seldom overlap in time (at most EVENTS_OVERLAP of them do)
//! is drawn as events (meetings, hearings): an IETF meeting's sessions fall
//! on several days, but the next meeting starts after it ends, where nearly
//! every mail conversation runs alongside others.
//!
//! A matter is questions that rest on the same documents: two questions
//! whose notes cite at least MATTER_SHARED documents in common, and those
//! make at least MATTER_SHARE of the smaller one's, are one matter. Over the
//! QUIC notebook (hl1, lc3, lc6; 2026-12-15) questions of one chain shared
//! 17-66% of the smaller's documents and questions of different chains at
//! most 25% on 3 documents: these thresholds give back the chains.
//! It is named by a conversation its documents fall in ([`matter_name`]), so
//! no model names it and the name can be checked against the record.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use serde_json::{Value, json};

use crate::gather::{Config, Doc};

pub const FORMAT: &str = "ceek-map/1";
pub(crate) const MAP_HTML: &str = include_str!("map.html");

/// Fields read as a document's person, first found wins: the names records
/// give the one who wrote or spoke a document.
const PERSON_FIELDS: [&str; 6] = ["from", "author", "speaker", "sender", "creator", "by"];
/// Characters of a conversation's or person's name the map carries.
const LABEL_CHARS: usize = 120;
/// The most of a record's conversations that may overlap another in time
/// for the record to be drawn as events.
const EVENTS_OVERLAP: f64 = 0.2;
/// Names an address may be used under before it is read as a relay, not a
/// person: in the QUIC list (12,224 From headers, 2026-12-15) the tracker's
/// noreply@ietf.org carries 59 names, and no personal address more than 4
/// (the one name in four encodings).
const RELAY_NAMES: usize = 5;
/// Documents two questions' notes must cite in common to be one matter.
const MATTER_SHARED: usize = 4;
/// And the share of the smaller question's documents those must make.
const MATTER_SHARE: f64 = 0.2;

/// One served record: its id, the name its owner gave it, its documents
/// and its `[gather]` settings.
pub(crate) struct Record {
    pub corpus: String,
    pub name: Option<String>,
    pub docs: Arc<Vec<Doc>>,
    pub cfg: Config,
}

/// A moment as days since 1970-01-01, to the minute when the value carries
/// a time (`YYYY-MM-DDTHH:MM`, the writer's own clock; the offset is not
/// applied, a few hours either way on a ten-year map).
fn moment(s: &str) -> Option<f64> {
    let day = crate::gather::day_number(s)? as f64;
    let b = s.as_bytes();
    let digits = |r: std::ops::Range<usize>| {
        b.get(r.clone())
            .is_some_and(|x| x.iter().all(u8::is_ascii_digit))
    };
    let frac = if b.len() >= 16
        && matches!(b[10], b'T' | b' ')
        && b[13] == b':'
        && digits(11..13)
        && digits(14..16)
    {
        let h: f64 = s[11..13].parse().ok()?;
        let m: f64 = s[14..16].parse().ok()?;
        (h * 60.0 + m) / 1440.0
    } else {
        0.0
    };
    Some(day + frac)
}

/// A person's value as (name, address), either possibly empty: `Name
/// <address>` unquoted, a bare address, or a bare name. A relayed sender's
/// " via <list>" is taken off ("Robert Wilton via Datatracker", "'Ann' via
/// a-group"): the name is the person's, the list only carried it.
fn name_and_address(v: &str) -> (String, String) {
    let v = v.trim();
    let (name, addr) = match (v.find('<'), v.rfind('>')) {
        (Some(a), Some(b)) if a < b => (&v[..a], &v[a + 1..b]),
        _ if v.contains('@') && !v.contains(' ') => ("", v),
        _ => (v, ""),
    };
    let name = name.replace('"', "");
    let mut name = name.trim();
    if let Some(i) = name.rfind(" via ") {
        name = &name[..i];
    }
    let name: String = name
        .trim()
        .trim_matches('\'')
        .trim()
        .chars()
        .take(LABEL_CHARS)
        .collect();
    (name, addr.trim().to_lowercase())
}

/// The people behind a record's documents, one entry per document's
/// (name, address) or none: names and addresses used together are one
/// person, so someone writing from three addresses, or under two spellings
/// from one ("Gorry Fairhurst", "Gorry (erg)"), is counted once. An address
/// used under RELAY_NAMES names or more is a relay and joins no one. Gives
/// each entry's person (-1 for none) and each person's most used name (the
/// address when they gave none) with their other names, most used first.
fn people(uses: &[Option<(String, String)>]) -> (Vec<i32>, Vec<(String, Vec<String>)>) {
    let mut names_at: HashMap<&str, BTreeSet<String>> = HashMap::new();
    for (n, a) in uses.iter().flatten() {
        if !n.is_empty() && !a.is_empty() {
            names_at
                .entry(a.as_str())
                .or_default()
                .insert(n.to_lowercase());
        }
    }
    let relay = |a: &str| names_at.get(a).is_some_and(|s| s.len() >= RELAY_NAMES);
    let mut node: HashMap<String, usize> = HashMap::new();
    let mut parent: Vec<usize> = Vec::new();
    let mut id = |k: String, parent: &mut Vec<usize>| {
        *node.entry(k).or_insert_with(|| {
            parent.push(parent.len());
            parent.len() - 1
        })
    };
    // Each use's node: its name's, else its address's.
    let at: Vec<Option<usize>> = uses
        .iter()
        .map(|u| {
            let (n, a) = u.as_ref()?;
            let nn = (!n.is_empty()).then(|| id(format!("n\0{}", n.to_lowercase()), &mut parent));
            let an = (!a.is_empty() && (nn.is_none() || !relay(a)))
                .then(|| id(format!("a\0{a}"), &mut parent));
            if let (Some(x), Some(y)) = (nn, an) {
                let (rx, ry) = (find(&mut parent, x), find(&mut parent, y));
                parent[rx] = ry;
            }
            nn.or(an)
        })
        .collect();
    let mut person: HashMap<usize, usize> = HashMap::new();
    let mut said: Vec<Vec<(String, usize)>> = Vec::new();
    let mut fallback: Vec<String> = Vec::new();
    let mut out = Vec::with_capacity(uses.len());
    for (u, n) in uses.iter().zip(&at) {
        let (Some((name, addr)), Some(n)) = (u, n) else {
            out.push(-1);
            continue;
        };
        let root = find(&mut parent, *n);
        let pi = *person.entry(root).or_insert_with(|| {
            said.push(Vec::new());
            fallback.push(addr.clone());
            said.len() - 1
        });
        if !name.is_empty() {
            match said[pi]
                .iter_mut()
                .find(|(s, _)| s.to_lowercase() == name.to_lowercase())
            {
                Some(s) => s.1 += 1,
                None => said[pi].push((name.clone(), 1)),
            }
        }
        out.push(pi as i32);
    }
    let named = said
        .into_iter()
        .zip(fallback)
        .map(|(mut s, addr)| {
            // A name that is a name before one that is an address (some write
            // their address where the name goes), then most used first; the
            // first used breaks a tie (a stable sort).
            s.sort_by(|a, b| {
                a.0.contains('@')
                    .cmp(&b.0.contains('@'))
                    .then(b.1.cmp(&a.1))
            });
            let mut names = s.into_iter().map(|(n, _)| n);
            (names.next().unwrap_or(addr), names.collect())
        })
        .collect();
    (out, named)
}

/// `key` in its own case where `title` carries it: a conversation keyed on a
/// lowercased subject ("ecn in quic") reads as its mails title it ("ECN in
/// QUIC"). None when the title does not carry it, or lowercasing would move
/// its letters.
fn cased(key: &str, title: &str) -> Option<String> {
    let (lt, lk) = (title.to_lowercase(), key.to_lowercase());
    if lt.len() != title.len() || lk.is_empty() {
        return None;
    }
    let i = lt.find(&lk)?;
    title.get(i..i + lk.len()).map(str::to_string)
}

fn text_of(d: &Doc, f: &str) -> Option<String> {
    crate::gather::field(d, f)
        .map(|v| match v {
            Value::Array(a) => a.first().map(crate::gather::as_text).unwrap_or_default(),
            other @ (Value::Null
            | Value::Bool(_)
            | Value::Number(_)
            | Value::String(_)
            | Value::Object(_)) => crate::gather::as_text(&other),
        })
        .filter(|s| !s.is_empty() && s != "null")
}

/// Where a cited document sits: its record and conversation.
#[derive(Clone, Copy)]
struct Place {
    record: usize,
    group: u32,
    /// Its date (days since 1970), where it has one.
    t: Option<f64>,
}

/// One record laid out: its JSON (times absolute, made relative in `build`)
/// and where each of its documents sits, quoted copies included.
struct Laid {
    json: Value,
    times: Vec<f64>,
    places: HashMap<String, Place>,
    labels: Vec<String>,
    kind_events: bool,
}

fn lay(index: usize, r: &Record) -> Laid {
    let docs = r.docs.as_slice();
    let date_field = r.cfg.date.clone().or_else(|| {
        docs.iter().find_map(|d| {
            d.fields
                .iter()
                .find(|(_, v)| v.as_str().is_some_and(crate::gather::iso_date))
                .map(|(k, _)| k.clone())
        })
    });
    let group_field = r.cfg.conversation.clone();
    let person_field = PERSON_FIELDS
        .iter()
        .find(|f| docs.iter().take(500).any(|d| text_of(d, f).is_some()))
        .map(|f| f.to_string());
    let when = |d: &Doc| {
        date_field
            .as_deref()
            .and_then(|f| text_of(d, f))
            .and_then(|v| moment(&v))
    };
    let key_of = |d: &Doc| -> String {
        let g = group_field
            .as_deref()
            .and_then(|f| text_of(d, f))
            .unwrap_or_else(|| d.key.clone());
        g.chars().take(LABEL_CHARS).collect()
    };
    // (time, conversation key, document) of each drawn document.
    let mut rows: Vec<(f64, String, &Doc)> = Vec::new();
    // Quoted copies and undated documents: placed in their conversation, not drawn.
    let mut aside: Vec<(Option<f64>, String, &Doc)> = Vec::new();
    let (mut copies, mut undated) = (0usize, 0usize);
    for d in docs {
        let g = key_of(d);
        if crate::gather::quoted_in(d).is_some() {
            copies += 1;
            aside.push((when(d), g, d));
            continue;
        }
        match when(d) {
            Some(t) => rows.push((t, g, d)),
            None => {
                undated += 1;
                aside.push((None, g, d));
            }
        }
    }
    rows.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.2.key.cmp(&b.2.key)));
    // Conversations numbered by first appearance in time. Where the recipe
    // bounds a conversation in days (`conversation_days`, which `expand_by`
    // keeps to), one that falls silent longer than that and resumes is drawn
    // as a new one, as the tools gather it: the QUIC list's "WG Action:
    // Rechartered QUIC" of 2021 and of 2025 are two announcements.
    let silence = r
        .cfg
        .conversation_days
        .filter(|_| group_field.is_some())
        .map(|d| d as f64);
    // key -> (start, conversation) of each of its runs, in time order.
    let mut runs: HashMap<String, Vec<(f64, u32)>> = HashMap::new();
    let mut last: HashMap<String, f64> = HashMap::new();
    let mut labels: Vec<String> = Vec::new();
    let mut gcount: Vec<u32> = Vec::new();
    let mut span: Vec<(f64, f64, u32)> = Vec::new();
    let mut places: HashMap<String, Place> = HashMap::new();
    let (mut ts, mut gs, mut keys) = (Vec::new(), Vec::new(), Vec::new());
    // A new conversation for `g` from `t`, labelled from `d`'s title.
    fn open(
        g: &str,
        t: f64,
        d: &Doc,
        labels: &mut Vec<String>,
        gcount: &mut Vec<u32>,
        runs: &mut HashMap<String, Vec<(f64, u32)>>,
    ) -> u32 {
        let gi = labels.len() as u32;
        labels.push(
            d.title
                .as_deref()
                .and_then(|ti| cased(g, ti))
                .unwrap_or_else(|| g.to_string()),
        );
        gcount.push(0);
        runs.entry(g.to_string()).or_default().push((t, gi));
        gi
    }
    for (t, g, d) in &rows {
        let resumed = matches!((last.get(g), silence), (Some(l), Some(s)) if t - l > s);
        let gi = match runs.get(g).and_then(|v| v.last()) {
            Some(&(_, gi)) if !resumed => gi,
            _ => {
                span.push((*t, *t, 0));
                open(g, *t, d, &mut labels, &mut gcount, &mut runs)
            }
        };
        last.insert(g.clone(), *t);
        gcount[gi as usize] += 1;
        let s = &mut span[gi as usize];
        s.1 = *t;
        s.2 += 1;
        ts.push(*t);
        gs.push(gi);
        keys.push(d.key.clone());
        places.insert(
            d.key.clone(),
            Place {
                record: index,
                group: gi,
                t: Some(*t),
            },
        );
    }
    // A copy or undated document joins the run of its key its date falls in
    // (the last begun by then), else the first; a key with no drawn document
    // is a conversation of its own, not drawn.
    for (t, g, d) in &aside {
        let gi = match runs.get(g) {
            Some(v) => {
                t.and_then(|t| v.iter().rev().find(|(s, _)| *s <= t))
                    .unwrap_or(&v[0])
                    .1
            }
            None => open(g, f64::NAN, d, &mut labels, &mut gcount, &mut runs),
        };
        places.insert(
            d.key.clone(),
            Place {
                record: index,
                group: gi,
                t: *t,
            },
        );
    }
    // People, from the drawn documents in time order.
    let uses: Vec<Option<(String, String)>> = rows
        .iter()
        .map(|(_, _, d)| {
            person_field
                .as_deref()
                .and_then(|f| text_of(d, f))
                .map(|v| name_and_address(&v))
        })
        .collect();
    let (ps, named) = people(&uses);
    let mut pcount = vec![0u32; named.len()];
    for p in ps.iter().filter(|p| **p >= 0) {
        pcount[*p as usize] += 1;
    }
    let kind_events =
        span.len() >= 3 && overlapping(&span) as f64 <= EVENTS_OVERLAP * span.len() as f64;
    let json = json!({
        "corpus": r.corpus,
        "name": r.name,
        "kind": if kind_events { "events" } else { "stream" },
        "date_field": date_field,
        "group_field": group_field,
        "person_field": person_field,
        "silence_days": silence,
        "documents": rows.len(),
        "copies": copies,
        "undated": undated,
        "g": gs,
        "p": ps,
        "keys": keys,
        "groups": labels.iter().zip(&gcount).map(|(l, n)| json!([l, n])).collect::<Vec<_>>(),
        "people": named.iter().zip(&pcount).map(|((n, aka), c)| if aka.is_empty() { json!([n, c]) } else { json!([n, c, aka]) }).collect::<Vec<_>>(),
    });
    Laid {
        json,
        times: ts,
        places,
        labels,
        kind_events,
    }
}

/// How many of these (first, last) spans overlap another.
fn overlapping(span: &[(f64, f64, u32)]) -> usize {
    let mut s: Vec<(f64, f64)> = span.iter().map(|x| (x.0, x.1)).collect();
    s.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut hit = vec![false; s.len()];
    let mut reach = f64::NEG_INFINITY;
    let mut who = 0usize;
    for i in 0..s.len() {
        if s[i].0 <= reach {
            hit[i] = true;
            hit[who] = true;
        }
        if s[i].1 > reach {
            reach = s[i].1;
            who = i;
        }
    }
    hit.iter().filter(|h| **h).count()
}

/// The documents an entry rests on, as (record, key): `cites` (the evidence
/// notebook's pointers) and `docs` ("record key", the notes').
fn cited(e: &Value) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for c in e["cites"].as_array().into_iter().flatten() {
        if let (Some(r), Some(d)) = (c["record"].as_str(), c["doc"].as_str()) {
            out.push((r.to_string(), d.to_string()));
        }
    }
    for d in e["docs"].as_array().into_iter().flatten() {
        if let Some((r, k)) = d.as_str().and_then(|s| s.split_once(' ')) {
            out.push((r.to_string(), k.trim().to_string()));
        }
    }
    out
}

fn find(parent: &mut [usize], i: usize) -> usize {
    let mut i = i;
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}

/// The words of `s` a name can be matched on: lowercased, letters and digits,
/// three or more characters. A plural's s is dropped, so "milestones" meets
/// "milestone".
fn words(s: &str) -> BTreeSet<String> {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 3)
        .map(|w| {
            let w = w.to_lowercase();
            match w.strip_suffix('s') {
                // Not "consensus", "address", "analysis": their s is no plural.
                Some(stem) if stem.chars().count() >= 4 && !stem.ends_with(['s', 'u', 'i']) => {
                    stem.to_string()
                }
                _ => w,
            }
        })
        .collect()
}

/// How rare each word is among a record's conversation labels: ln(labels /
/// labels carrying it). "quic" in the QUIC list's subjects is common and
/// says little; "ecn" is rare and says what a conversation is about.
fn rarity(labels: &[String]) -> HashMap<String, f64> {
    let distinct: BTreeSet<String> = labels.iter().map(|l| l.to_lowercase()).collect();
    let mut df: HashMap<String, usize> = HashMap::new();
    for l in &distinct {
        for w in words(l) {
            *df.entry(w).or_default() += 1;
        }
    }
    let n = distinct.len().max(1) as f64;
    df.into_iter()
        .map(|(w, d)| (w, (n / d as f64).ln()))
        .collect()
}

/// A matter's name: of the conversations its documents fall in (a subject's
/// runs counted as one), the one that best joins being cited much with
/// sharing the questions' rare words, documents x (1 + the rarity of the
/// words its label shares with the questions). Most-cited alone named a
/// question about ECN after a busy decision thread; the asker's own words
/// say which thread is the matter's. Event records name it only when no
/// stream record holds its documents. Gives the name and the best three
/// with their documents and shared words, so the choice can be checked.
fn matter_name(
    laid: &[Laid],
    rare: &[HashMap<String, f64>],
    per: &BTreeMap<usize, BTreeMap<u32, usize>>,
    qwords: &BTreeSet<String>,
) -> (String, Value) {
    let pick = |events: bool| {
        let mut cited: BTreeMap<(usize, &str), usize> = BTreeMap::new();
        for (ri, gs) in per
            .iter()
            .filter(|(ri, _)| laid[**ri].kind_events == events)
        {
            for (gi, n) in gs {
                *cited
                    .entry((*ri, laid[*ri].labels[*gi as usize].as_str()))
                    .or_default() += n;
            }
        }
        let mut scored: Vec<(f64, usize, &str, Vec<String>)> = cited
            .into_iter()
            .map(|((ri, label), n)| {
                let shared: Vec<String> = words(label).intersection(qwords).cloned().collect();
                let rarity: f64 = shared
                    .iter()
                    .map(|w| rare[ri].get(w).copied().unwrap_or(0.0))
                    .sum();
                (n as f64 * (1.0 + rarity), n, label, shared)
            })
            .collect();
        scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(b.1.cmp(&a.1)).then(a.2.cmp(b.2)));
        scored
    };
    let mut scored = pick(false);
    if scored.is_empty() {
        scored = pick(true);
    }
    let name = scored.first().map(|s| s.2.to_string()).unwrap_or_default();
    let from = scored
        .iter()
        .take(3)
        .map(|(_, n, l, w)| json!([l, n, w]))
        .collect::<Vec<_>>();
    (name, json!(from))
}

/// What a question's notes rest on.
#[derive(Default)]
struct Asked {
    /// The documents (record, key) the served records hold.
    docs: BTreeSet<(usize, String)>,
    /// The notes, by kind.
    kinds: BTreeMap<String, usize>,
    /// Documents cited in a record this map does not serve.
    not_served: usize,
    /// Documents cited in a served record that it no longer holds as they
    /// were: their text changed (a key is its text's sha256) or they went.
    changed: BTreeSet<(usize, String)>,
    /// The receipts of the checked answers among its notes.
    receipts: BTreeSet<String>,
}

/// The key of `places` that `k` names: itself, or for a token's shorter key
/// the one key it starts (receipts.rs, `holds`).
fn placed_key(places: &HashMap<String, Place>, k: &str) -> Option<String> {
    if places.contains_key(k) {
        return Some(k.to_string());
    }
    if k.len() >= crate::gather::KEY_HEX {
        return None;
    }
    let mut hit = places.keys().filter(|p| p.starts_with(k));
    match (hit.next(), hit.next()) {
        (Some(one), None) => Some(one.clone()),
        _ => None,
    }
}

/// The matters the notebook's questions opened, placed on the laid records.
fn matters(laid: &[Laid], records: &[Record], notebook: &[Value], t0: f64) -> Value {
    let index: HashMap<&str, usize> = records
        .iter()
        .enumerate()
        .map(|(i, r)| (r.corpus.as_str(), i))
        .collect();
    // Per record, each source's one document now (a source stored in several
    // parts names none): where a cited document whose text changed stands.
    let by_source: Vec<HashMap<&str, Option<&str>>> = records
        .iter()
        .map(|r| {
            let mut m: HashMap<&str, Option<&str>> = HashMap::new();
            for d in r.docs.iter() {
                m.entry(d.source.as_str())
                    .and_modify(|k| *k = None)
                    .or_insert(Some(d.key.as_str()));
            }
            m
        })
        .collect();
    let mut asked: BTreeMap<String, String> = BTreeMap::new();
    let mut by_q: BTreeMap<String, Asked> = BTreeMap::new();
    for e in notebook {
        let Some(q) = e["question"].as_str() else {
            continue;
        };
        let kind = e["kind"].as_str().unwrap_or("note");
        if kind == "question" {
            if let Some(t) = e["text"].as_str() {
                asked.insert(q.to_string(), t.to_string());
            }
            continue;
        }
        let entry = by_q.entry(q.to_string()).or_default();
        *entry.kinds.entry(kind.to_string()).or_default() += 1;
        if let Some(r) = e["receipt"].as_str() {
            entry.receipts.insert(r.to_string());
        }
        for (r, k) in cited(e) {
            match index.get(r.as_str()) {
                Some(&ri) => match placed_key(&laid[ri].places, &k) {
                    Some(k) => {
                        entry.docs.insert((ri, k));
                    }
                    None => {
                        // Placed where its source's text stands now, if the
                        // answer kept its source and the record still has it.
                        let now = e["sources"][format!("{r} {k}")]
                            .as_str()
                            .and_then(|s| by_source[ri].get(s).copied().flatten());
                        if let Some(now) = now.filter(|n| laid[ri].places.contains_key(*n)) {
                            entry.docs.insert((ri, now.to_string()));
                        }
                        entry.changed.insert((ri, k));
                    }
                },
                None => entry.not_served += 1,
            }
        }
    }
    // Per record, how rare each word is among its conversations' labels.
    let rare: Vec<HashMap<String, f64>> = laid.iter().map(|l| rarity(&l.labels)).collect();
    let qs: Vec<&String> = by_q.keys().collect();
    let mut parent: Vec<usize> = (0..qs.len()).collect();
    for a in 0..qs.len() {
        for b in a + 1..qs.len() {
            let (da, db) = (&by_q[qs[a]].docs, &by_q[qs[b]].docs);
            let shared = da.intersection(db).count();
            let smaller = da.len().min(db.len()).max(1);
            if shared >= MATTER_SHARED && shared as f64 >= MATTER_SHARE * smaller as f64 {
                let (ra, rb) = (find(&mut parent, a), find(&mut parent, b));
                parent[ra] = rb;
            }
        }
    }
    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for i in 0..qs.len() {
        let r = find(&mut parent, i);
        groups.entry(r).or_default().push(i);
    }
    let mut out: Vec<Value> = Vec::new();
    for members in groups.values() {
        let mut docs: BTreeSet<(usize, String)> = BTreeSet::new();
        let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
        let mut missing = 0usize;
        let mut receipts: BTreeSet<&String> = BTreeSet::new();
        for &i in members {
            let a = &by_q[qs[i]];
            docs.extend(a.docs.iter().cloned());
            for (kind, n) in &a.kinds {
                *kinds.entry(kind.clone()).or_default() += n;
            }
            missing += a.not_served;
            receipts.extend(&a.receipts);
        }
        // A question none of whose documents is held as it was is not placed
        // here; the map's `flagged` names it all the same.
        if docs.is_empty() {
            continue;
        }
        // The questions whose cited documents changed, each with those documents.
        let changed: Vec<Value> = members
            .iter()
            .filter(|&&i| !by_q[qs[i]].changed.is_empty())
            .map(|&i| {
                json!({
                    "id": qs[i],
                    "documents": by_q[qs[i]].changed.iter().map(|(ri, k)| json!([records[*ri].corpus, k])).collect::<Vec<_>>(),
                })
            })
            .collect();
        // Per record, the conversations its documents fall in, with counts.
        let mut per: BTreeMap<usize, BTreeMap<u32, usize>> = BTreeMap::new();
        for (ri, k) in &docs {
            let p = laid[*ri].places[k];
            *per.entry(p.record).or_default().entry(p.group).or_default() += 1;
        }
        let qwords: BTreeSet<String> = members
            .iter()
            .filter_map(|&i| asked.get(qs[i]))
            .flat_map(|t| words(t))
            .collect();
        let (name, named_from) = matter_name(laid, &rare, &per, &qwords);
        out.push(json!({
            "name": name,
            "named_from": named_from,
            "questions": members.iter().map(|&i| json!({"id": qs[i], "text": asked.get(qs[i])})).collect::<Vec<_>>(),
            "notes": kinds,
            "documents": docs.len(),
            // Cited in records this map does not serve.
            "not_found": missing,
            // Flagged: questions whose answers cite documents the records no
            // longer hold as they were, since a source changed.
            "changed": changed,
            "receipts": receipts,
            "groups": per.iter().map(|(ri, g)| (records[*ri].corpus.clone(), json!(g.keys().collect::<Vec<_>>()))).collect::<serde_json::Map<_, _>>(),
            // Each cited document where it sits: [key, conversation, day or null],
            // by record, so the page and a reader can follow the very documents.
            "cited": records.iter().enumerate().filter_map(|(ri, r)| {
                let at: Vec<Value> = docs.iter().filter(|(dr, _)| *dr == ri).map(|(_, k)| {
                    let p = laid[ri].places[k];
                    json!([k, p.group, p.t.map(|t| ((t - t0) * 1000.0).round() / 1000.0)])
                }).collect();
                (!at.is_empty()).then(|| (r.corpus.clone(), json!(at)))
            }).collect::<serde_json::Map<_, _>>(),
        }));
    }
    out.sort_by(|a, b| b["documents"].as_u64().cmp(&a["documents"].as_u64()));
    // Every flagged question, placed or not.
    let flagged: Vec<Value> = by_q
        .iter()
        .filter(|(_, a)| !a.changed.is_empty())
        .map(|(q, a)| {
            json!({
                "id": q,
                "text": asked.get(q),
                "receipts": a.receipts,
                "documents": a.changed.iter().map(|(ri, k)| json!([records[*ri].corpus, k])).collect::<Vec<_>>(),
            })
        })
        .collect();
    json!({"matters": out, "flagged": flagged})
}

/// The map of `records` with the matters `notebook` opened.
pub(crate) fn build(records: &[Record], notebook: &[Value]) -> Value {
    let laid: Vec<Laid> = records.iter().enumerate().map(|(i, r)| lay(i, r)).collect();
    let t0 = laid
        .iter()
        .flat_map(|l| l.times.first())
        .fold(f64::INFINITY, |a, b| a.min(*b))
        .floor();
    let t0 = if t0.is_finite() { t0 } else { 0.0 };
    let mut opened = matters(&laid, records, notebook, t0);
    let (matters, flagged) = (opened["matters"].take(), opened["flagged"].take());
    let recs: Vec<Value> = laid
        .into_iter()
        .map(|mut l| {
            l.json["t"] = json!(
                l.times
                    .iter()
                    .map(|t| ((t - t0) * 1000.0).round() / 1000.0)
                    .collect::<Vec<_>>()
            );
            l.json
        })
        .collect();
    json!({
        "format": FORMAT,
        // Day 0 of every `t`, as an ISO date.
        "t0": chrono::DateTime::from_timestamp((t0 * 86_400.0) as i64, 0).map(|d| d.format("%Y-%m-%d").to_string()),
        "records": recs,
        "matters": matters,
        "flagged": flagged,
        "notebook_entries": notebook.len(),
    })
}

/// The door's checked answers over `corpora` as notebook entries: each a
/// question, and the passages its answer cites as `docs` with its receipt.
/// The answers a person asked through the door light the map as a learn
/// run's notes do, with nothing kept by hand. Receipts that cannot be read
/// are returned to be named.
fn receipt_entries(dir: &std::path::Path, corpora: &[String]) -> (Vec<Value>, Vec<String>) {
    let (answers, unread) = crate::receipts::checked_answers(dir);
    let mut out = Vec::new();
    for c in answers
        .iter()
        .filter(|c| corpora.contains(&c.corpus) && !c.question.is_empty())
    {
        out.push(json!({"question": c.question, "kind": "question", "text": c.question}));
        out.push(json!({
            "question": c.question,
            "kind": "checked",
            "receipt": c.id,
            "docs": c.cites.iter().map(|(r, k)| format!("{r} {k}")).collect::<Vec<_>>(),
            "sources": c.sources.iter().map(|((r, k), s)| (format!("{r} {k}"), json!(s))).collect::<serde_json::Map<_, _>>(),
        }));
    }
    (out, unread)
}

/// Every line of the notebook files, each a JSON object. A file that cannot
/// be read is named, never skipped.
fn read_notebook(files: &[PathBuf]) -> Result<Vec<Value>, String> {
    let mut out = Vec::new();
    for f in files {
        let text =
            std::fs::read_to_string(f).map_err(|e| format!("the notebook {}: {e}", f.display()))?;
        for (n, line) in text
            .lines()
            .enumerate()
            .filter(|(_, l)| !l.trim().is_empty())
        {
            out.push(
                serde_json::from_str(line)
                    .map_err(|e| format!("the notebook {} line {}: {e}", f.display(), n + 1))?,
            );
        }
    }
    Ok(out)
}

/// What the map is drawn from now: each record's documents layer, each
/// notebook file's size and time, and the kept receipts. The map is made
/// again only when one moves.
fn generation(corpora: &[String], files: &[PathBuf], receipts: &std::path::Path) -> String {
    let mut h = blake3::Hasher::new();
    h.update(format!("{:?}", crate::receipts::stamp(receipts)).as_bytes());
    for c in corpora {
        h.update(c.as_bytes());
        h.update(
            format!(
                "{:?}",
                crate::gather::stamp(&sovereign_enrichment_catalog::paths::index_root(c))
            )
            .as_bytes(),
        );
    }
    for f in files {
        let m = std::fs::metadata(f).ok();
        h.update(
            format!(
                "{}{:?}{:?}",
                f.display(),
                m.as_ref().map(|m| m.len()),
                m.and_then(|m| m.modified().ok())
            )
            .as_bytes(),
        );
    }
    h.finalize().to_hex()[..16].to_string()
}

/// A made map: its generation and its JSON.
type Made = (String, Arc<String>);

/// The map's JSON for `corpora` and the `notebook` files, and its
/// generation, made once per generation.
pub(crate) fn body(
    corpora: &[String],
    notebook: &[PathBuf],
) -> Result<(String, Arc<String>), String> {
    static KEPT: OnceLock<Mutex<Option<Made>>> = OnceLock::new();
    let kept = KEPT.get_or_init(Default::default);
    let mut kept = kept.lock().map_err(|e| e.to_string())?;
    let receipts = crate::receipts::Receipts::default_dir();
    let gen_now = generation(corpora, notebook, &receipts);
    if let Some((g, b)) = kept.as_ref()
        && *g == gen_now
    {
        return Ok((g.clone(), b.clone()));
    }
    let mut records = Vec::new();
    for c in corpora {
        let docs = crate::gather::load_kept(&sovereign_enrichment_catalog::paths::index_root(c))?;
        records.push(Record {
            corpus: c.clone(),
            name: crate::mcp::record_name(c),
            docs,
            cfg: crate::mcp::gather_settings(c)?,
        });
    }
    let mut entries = read_notebook(notebook)?;
    let (checked, unread) = receipt_entries(&receipts, corpora);
    entries.extend(checked);
    let mut v = build(&records, &entries);
    v["generation"] = json!(gen_now);
    v["receipts_unread"] = json!(unread);
    let b = Arc::new(v.to_string());
    *kept = Some((gen_now.clone(), b.clone()));
    Ok((gen_now, b))
}

/// The explorer (`GET /explore`): a record's documents counted over time,
/// by a field and by words, each figure one call to the door's own
/// `documents` tool, which the page shows. The film's Congress, llama.cpp
/// and city hall pictures were drawn from such calls by hand; this page
/// draws them for any record the door serves.
pub(crate) const EXPLORE_HTML: &str = include_str!("explore.html");
/// deck.gl, which the map and the claims map draw with, served by the door
/// itself so neither page needs the network (MIT; demo/film/vendor.sh
/// fetched this copy from unpkg).
pub(crate) const DECK_GL: &[u8] = include_bytes!("../assets/deck.gl-9.1.14.min.js");
pub(crate) const DECK_GL_FILE: &str = "deck.gl-9.1.14.min.js";

/// `GET /map` (the page) and `GET /map.json` (what it draws). The JSON's
/// ETag is its generation, so a page polling for arrivals is answered 304
/// until a record or the notebook moves. Beside them: `/explore`,
/// `/records.json` (the served records, for the pages' record picker), the
/// pages' deck.gl, and `/claims/<corpus>/`, a record's claims map where
/// `claims-map <corpus>` wrote it (its default folder).
pub(crate) fn routes(door: crate::mcp::Door) -> axum::Router {
    axum::Router::new()
        .route(
            "/map",
            axum::routing::get(|| async { axum::response::Html(MAP_HTML) }),
        )
        .route("/map.json", axum::routing::get(map_json))
        .route(
            "/explore",
            axum::routing::get(|| async { axum::response::Html(EXPLORE_HTML) }),
        )
        .route("/records.json", axum::routing::get(records_json))
        .route(
            &format!("/vendor/{DECK_GL_FILE}"),
            axum::routing::get(|| async {
                use axum::http::header;
                (
                    [
                        (header::CONTENT_TYPE, "text/javascript"),
                        (header::CACHE_CONTROL, "max-age=86400"),
                    ],
                    DECK_GL,
                )
            }),
        )
        .route(
            "/claims/{corpus}",
            axum::routing::get(
                |axum::extract::Path(corpus): axum::extract::Path<String>| async move {
                    // The page fetches its data by relative path, so it must
                    // be opened as a folder.
                    axum::response::Redirect::permanent(&format!("/claims/{corpus}/"))
                },
            ),
        )
        .route("/claims/{corpus}/", axum::routing::get(claims_index))
        .route("/claims/{corpus}/{*path}", axum::routing::get(claims_file))
        .with_state(door)
}

/// The records the door serves, each with its name, its date field and
/// whether a claims map was written for it.
async fn records_json(
    axum::extract::State(door): axum::extract::State<crate::mcp::Door>,
) -> axum::response::Response {
    use axum::http::{StatusCode, header};
    use axum::response::IntoResponse;
    let made = tokio::task::spawn_blocking(move || {
        door.served_records().map(|ids| {
            ids.iter()
                .map(|c| {
                    json!({
                        "corpus": c,
                        "name": crate::mcp::record_name(c),
                        "claims": crate::claims_map::default_dir(c).join("claims-map.json").is_file(),
                    })
                })
                .collect::<Vec<_>>()
        })
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r);
    match made {
        Ok(list) => (
            [
                (header::CONTENT_TYPE, "application/json"),
                (header::CACHE_CONTROL, "no-cache"),
            ],
            json!({ "records": list }).to_string(),
        )
            .into_response(),
        Err(why) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            [(header::CONTENT_TYPE, "application/json")],
            json!({ "error": why }).to_string(),
        )
            .into_response(),
    }
}

async fn claims_index(
    door: axum::extract::State<crate::mcp::Door>,
    axum::extract::Path(corpus): axum::extract::Path<String>,
) -> axum::response::Response {
    claims_served(&door, &corpus, "")
}

async fn claims_file(
    door: axum::extract::State<crate::mcp::Door>,
    axum::extract::Path((corpus, path)): axum::extract::Path<(String, String)>,
) -> axum::response::Response {
    claims_served(&door, &corpus, &path)
}

/// A file of a served record's claims map, or 404: a record the door does
/// not serve, or one with no map in its default folder, has none here.
fn claims_served(door: &crate::mcp::Door, corpus: &str, path: &str) -> axum::response::Response {
    use axum::http::StatusCode;
    use axum::response::IntoResponse;
    let served = door
        .served_records()
        .is_ok_and(|ids| ids.iter().any(|c| c == corpus));
    if !served {
        return (StatusCode::NOT_FOUND, "this door serves no such record").into_response();
    }
    let dir = crate::claims_map::default_dir(corpus);
    if path.is_empty() && !dir.join("claims-map.json").is_file() {
        return (
            StatusCode::NOT_FOUND,
            format!(
                "no claims map for {corpus}: write one with `ceek claims-map {corpus}` (it goes to {})",
                dir.display()
            ),
        )
            .into_response();
    }
    crate::claims_map::serve_file(&dir, path)
}

async fn map_json(
    axum::extract::State(door): axum::extract::State<crate::mcp::Door>,
    headers: axum::http::HeaderMap,
) -> axum::response::Response {
    use axum::http::{StatusCode, header};
    use axum::response::IntoResponse;
    let made = tokio::task::spawn_blocking(move || {
        let corpora = door.served_records()?;
        body(&corpora, door.notebook())
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r);
    match made {
        Err(why) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            [(header::CONTENT_TYPE, "application/json")],
            json!({"error": why}).to_string(),
        )
            .into_response(),
        Ok((generation, body)) => {
            let tag = format!("\"{generation}\"");
            if headers
                .get(header::IF_NONE_MATCH)
                .and_then(|v| v.to_str().ok())
                == Some(tag.as_str())
            {
                return (StatusCode::NOT_MODIFIED, [(header::ETAG, tag)]).into_response();
            }
            (
                [
                    (header::CONTENT_TYPE, "application/json".to_string()),
                    (header::ETAG, tag),
                    (header::CACHE_CONTROL, "no-cache".to_string()),
                ],
                body.as_ref().clone(),
            )
                .into_response()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Map;

    fn doc(key: &str, fields: Value) -> Doc {
        Doc {
            key: key.to_string(),
            source: key.to_string(),
            title: None,
            fields: fields.as_object().cloned().unwrap_or_else(Map::new),
            text: String::new(),
        }
    }

    fn mail() -> Record {
        let docs = vec![
            doc(
                "a1",
                json!({"sent": "2016-05-06T13:50:01-07:00", "subject": "charter", "from": "Ted <ted@x>"}),
            ),
            doc(
                "a2",
                json!({"sent": "2016-05-09T08:00:00Z", "subject": "charter", "from": "\"Mark\" <mn@y>"}),
            ),
            doc(
                "a3",
                json!({"sent": "2016-05-07T10:00:00Z", "subject": "byte order", "from": "Ted <ted@other>"}),
            ),
            doc(
                "a4",
                json!({"sent": "2016-05-10T10:00:00Z", "subject": "byte order", "from": "lars@z"}),
            ),
            doc(
                "c1",
                json!({"sent": "2016-05-09T08:00:00Z", "subject": "charter", "from": "Ted <ted@x>", "embedded_in": "a2"}),
            ),
            doc("u1", json!({"subject": "no date", "from": "Ted <ted@x>"})),
        ];
        Record {
            corpus: "mail".into(),
            name: Some("The list".into()),
            docs: Arc::new(docs),
            cfg: Config {
                date: Some("sent".into()),
                conversation: Some("subject".into()),
                ..Default::default()
            },
        }
    }

    fn notes() -> Record {
        let docs = (0..4)
            .flat_map(|m| {
                // A meeting's sessions on two days, a month from the next.
                vec![
                    doc(&format!("m{m}a"), json!({"date": format!("2016-0{}-15", m + 6), "meeting": format!("{}", 96 + m)})),
                    doc(&format!("m{m}b"), json!({"date": format!("2016-0{}-17", m + 6), "meeting": format!("{}", 96 + m)})),
                ]
            })
            .collect();
        Record {
            corpus: "notes".into(),
            name: None,
            docs: Arc::new(docs),
            cfg: Config {
                date: Some("date".into()),
                conversation: Some("meeting".into()),
                ..Default::default()
            },
        }
    }

    #[test]
    fn lays_documents_in_time_order_by_conversation_and_person() {
        let m = build(&[mail()], &[]);
        let r = &m["records"][0];
        assert_eq!(m["t0"], "2016-05-06");
        assert_eq!(r["kind"], "stream");
        assert_eq!(r["person_field"], "from");
        // a1, a3, a2, a4 by time; the copy and the undated one are counted.
        assert_eq!(r["keys"], json!(["a1", "a3", "a2", "a4"]));
        assert_eq!(r["g"], json!([0, 1, 0, 1]));
        assert_eq!(r["copies"], 1);
        assert_eq!(r["undated"], 1);
        // Ted from two addresses is one person; a quoted name loses its quotes.
        assert_eq!(r["people"][0], json!(["Ted", 2]));
        assert_eq!(r["people"][1], json!(["Mark", 1]));
        assert_eq!(r["people"][2], json!(["lars@z", 1]));
        // 13:50 is 0.576 of a day.
        assert_eq!(r["t"][0], json!(0.576));
    }

    /// A `check` receipt as the door keeps it (receipts.rs), citing `tokens`.
    fn check_receipt(
        dir: &std::path::Path,
        id: &str,
        corpus: &str,
        question: &str,
        tokens: &[&str],
        sources: &[(&str, &str)],
    ) {
        let cites: Vec<Value> = tokens.iter().map(|t| json!({"token": t})).collect();
        let opened: Vec<Value> = sources
            .iter()
            .map(|(t, s)| json!({"token": t, "source": s}))
            .collect();
        let body = json!({
            "format": crate::receipts::FORMAT, "id": id, "kept_at": "2026-12-17T00:00:00Z",
            "tool": "check", "corpus": corpus,
            "result": {"record": {"question": question, "sentences": [{"text": "s", "citations": cites}]},
                       "checked": {"sentences": [{"cited": opened}]}},
        });
        std::fs::write(dir.join(format!("{id}.json")), body.to_string()).unwrap();
    }

    #[test]
    fn the_doors_checked_answers_light_the_map_and_a_changed_source_flags_them() {
        let dir = tempfile::tempdir().unwrap();
        let (r1, r2, r3) = ("1".repeat(32), "2".repeat(32), "3".repeat(32));
        check_receipt(
            dir.path(),
            &r1,
            "mail",
            "Who wrote the charter?",
            &["cite:mail:text:a1:0-10", "cite:mail:text:a2:5-9"],
            &[],
        );
        // a5's text changed after the answer was checked: the record holds it
        // under another key now.
        check_receipt(
            dir.path(),
            &r2,
            "mail",
            "Was byte order settled?",
            &["cite:mail:text:a3:0-4", "cite:mail:text:a5:0-4"],
            &[],
        );
        // Another record's answer, not served by this map.
        check_receipt(
            dir.path(),
            &r3,
            "other",
            "Elsewhere?",
            &["cite:other:text:x:0-1"],
            &[],
        );
        // a9 was the text of a4's source when the answer was checked; a4 is its
        // text now, so the answer is placed there, and flagged.
        let r5 = "5".repeat(32);
        check_receipt(
            dir.path(),
            &r5,
            "mail",
            "Who closed the byte-order thread?",
            &["cite:mail:text:a9:0-4"],
            &[("cite:mail:text:a9:0-4", "a4")],
        );
        std::fs::write(
            dir.path().join(format!("{}.json", "4".repeat(32))),
            "not json",
        )
        .unwrap();
        let (entries, unread) = receipt_entries(dir.path(), &["mail".to_string()]);
        assert_eq!(
            entries.len(),
            6,
            "a question and its checked answer, per served receipt"
        );
        assert_eq!(unread.len(), 1);
        let m = build(&[mail()], &entries);
        let ms = m["matters"].as_array().unwrap();
        let charter = ms
            .iter()
            .find(|x| x["questions"][0]["text"] == "Who wrote the charter?")
            .unwrap();
        assert_eq!(charter["receipts"], json!([r1]));
        assert_eq!(charter["notes"]["checked"], 1);
        assert_eq!(charter["changed"], json!([]));
        let flagged = m["flagged"].as_array().unwrap();
        assert_eq!(flagged.len(), 2);
        let byte = flagged
            .iter()
            .find(|f| f["text"] == "Was byte order settled?")
            .unwrap();
        assert_eq!(byte["receipts"], json!([r2]));
        assert_eq!(byte["documents"], json!([["mail", "a5"]]));
        // Placed where its source's text stands now, and drawn flagged.
        let closed = ms
            .iter()
            .find(|x| x["questions"][0]["text"] == "Who closed the byte-order thread?")
            .unwrap();
        assert_eq!(closed["cited"]["mail"][0][0], "a4");
        assert_eq!(
            closed["changed"],
            json!([{"id": "Who closed the byte-order thread?", "documents": [["mail", "a9"]]}])
        );
        // The same, as `update` reports it (receipts.rs).
        let keys: std::collections::HashSet<&str> = ["a1", "a2", "a3", "a4"].into_iter().collect();
        let (flagged, _) = crate::receipts::flagged(dir.path(), "mail", &keys);
        assert_eq!(flagged.len(), 2);
        assert_eq!(flagged[0].0.id, r2);
        assert_eq!(flagged[0].1, vec!["a5".to_string()]);
        assert_eq!(
            flagged[1]
                .0
                .sources
                .get(&("mail".to_string(), "a9".to_string()))
                .map(String::as_str),
            Some("a4")
        );
    }

    #[test]
    fn a_record_of_conversations_that_do_not_overlap_is_events() {
        let m = build(&[mail(), notes()], &[]);
        assert_eq!(m["records"][1]["kind"], "events");
        assert_eq!(m["records"][0]["kind"], "stream");
    }

    #[test]
    fn questions_resting_on_the_same_documents_are_one_matter() {
        let nb = vec![
            json!({"kind": "fact", "question": "q1", "cites": [{"record": "mail", "doc": "a1"}, {"record": "mail", "doc": "a2"}, {"record": "notes", "doc": "m0a"}, {"record": "notes", "doc": "m0b"}]}),
            json!({"kind": "who", "question": "q2", "docs": ["mail a1", "mail a2", "notes m0a", "notes m0b", "mail gone"]}),
            json!({"kind": "fact", "question": "q3", "cites": [{"record": "mail", "doc": "a3"}]}),
            json!({"kind": "question", "question": "q1", "text": "When was the charter agreed?"}),
        ];
        let m = build(&[mail(), notes()], &nb);
        let ms = m["matters"].as_array().unwrap();
        assert_eq!(ms.len(), 2);
        assert_eq!(ms[0]["name"], "charter");
        assert_eq!(ms[0]["questions"].as_array().unwrap().len(), 2);
        assert_eq!(
            ms[0]["questions"][0]["text"],
            "When was the charter agreed?"
        );
        // "mail gone": a served record no longer holds it, so q2 is flagged
        // (its text changed or it went); none is cited in an unserved record.
        assert_eq!(ms[0]["not_found"], 0);
        assert_eq!(
            ms[0]["changed"],
            json!([{"id": "q2", "documents": [["mail", "gone"]]}])
        );
        assert_eq!(m["flagged"][0]["id"], "q2");
        assert_eq!(ms[1]["changed"], json!([]));
        let unserved = build(
            &[mail()],
            &[json!({"kind": "fact", "question": "q", "docs": ["mail a1", "other x"]})],
        );
        assert_eq!(unserved["matters"][0]["not_found"], 1);
        assert_eq!(unserved["flagged"], json!([]));
        assert_eq!(ms[0]["groups"]["notes"], json!([0]));
        // A cited quoted copy is placed in its conversation too.
        let copy = build(
            &[mail()],
            &[json!({"kind": "fact", "question": "q", "cites": [{"record": "mail", "doc": "c1"}]})],
        );
        assert_eq!(copy["matters"][0]["name"], "charter");
    }

    #[test]
    fn questions_sharing_three_documents_stay_apart() {
        let nb = vec![
            json!({"kind": "fact", "question": "q1", "docs": ["mail a1", "mail a2", "notes m0a"]}),
            json!({"kind": "fact", "question": "q2", "docs": ["mail a1", "mail a2", "notes m0a", "mail a3"]}),
        ];
        assert_eq!(
            build(&[mail(), notes()], &nb)["matters"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
    }

    #[test]
    fn overlapping_counts_spans_that_meet_another() {
        assert_eq!(
            overlapping(&[(0.0, 5.0, 1), (3.0, 4.0, 1), (6.0, 7.0, 1), (8.0, 8.0, 1)]),
            2
        );
        assert_eq!(overlapping(&[(0.0, 2.0, 1), (2.0, 3.0, 1)]), 2);
    }

    #[test]
    fn reads_names_and_addresses() {
        let na = |v: &str| name_and_address(v);
        assert_eq!(
            na("\"\"IETF Secretariat\"\" <agenda@ietf.org>"),
            ("IETF Secretariat".into(), "agenda@ietf.org".into())
        );
        assert_eq!(na("<A@b.org>"), (String::new(), "a@b.org".into()));
        assert_eq!(na("plain@c.org"), (String::new(), "plain@c.org".into()));
        assert_eq!(na("Jana Iyengar"), ("Jana Iyengar".into(), String::new()));
        assert_eq!(
            na("Robert Wilton via Datatracker <noreply@ietf.org>"),
            ("Robert Wilton".into(), "noreply@ietf.org".into())
        );
        assert_eq!(
            na("'Ann Lee' via quic-dev <q@groups.example>"),
            ("Ann Lee".into(), "q@groups.example".into())
        );
    }

    fn use_(n: &str, a: &str) -> Option<(String, String)> {
        Some((n.to_string(), a.to_string()))
    }

    #[test]
    fn names_and_addresses_used_together_are_one_person() {
        let (p, named) = people(&[
            use_("Gorry Fairhurst", "gorry@erg"),
            use_("Gorry (erg)", "gorry@erg"),
            use_("Gorry Fairhurst", "gorry@erg"),
            use_("gorry fairhurst", "g@home"),
            use_("", "g@home"),
            None,
        ]);
        assert_eq!(p, vec![0, 0, 0, 0, 0, -1]);
        assert_eq!(
            named,
            vec![(
                "Gorry Fairhurst".to_string(),
                vec!["Gorry (erg)".to_string()]
            )]
        );
        // An address written where the name goes yields to a name.
        let (_, named) = people(&[
            use_("touch@x.com", "touch@x.com"),
            use_("touch@x.com", "touch@x.com"),
            use_("Joe Touch", "touch@x.com"),
        ]);
        assert_eq!(named[0].0, "Joe Touch");
    }

    #[test]
    fn a_relay_address_joins_no_one() {
        // Five names through one tracker address: a relay. Each name is still
        // its own person, and one of them is also its owner's own address.
        let mut uses: Vec<_> = ["Ann", "Bo", "Cy", "Di", "Ed"]
            .iter()
            .map(|n| use_(n, "noreply@t"))
            .collect();
        uses.push(use_("Ann", "ann@x"));
        uses.push(use_("", "noreply@t"));
        let (p, named) = people(&uses);
        assert_eq!(p, vec![0, 1, 2, 3, 4, 0, 5]);
        assert_eq!(named[5].0, "noreply@t");
        // Four names through one address are one person, under its most used.
        let (p, _) = people(&[
            use_("Mikkel", "m@x"),
            use_("Mikkel F", "m@x"),
            use_("M J", "m@x"),
            use_("Mikkel J", "m@x"),
        ]);
        assert_eq!(p, vec![0, 0, 0, 0]);
    }

    #[test]
    fn a_conversation_silent_longer_than_its_days_resumes_as_another() {
        let d = |k: &str, sent: &str, subject: &str, title: &str| {
            let mut x = doc(k, json!({"sent": sent, "subject": subject}));
            x.title = Some(title.to_string());
            x
        };
        let docs = vec![
            d(
                "r1",
                "2021-03-01T10:00:00Z",
                "wg action: rechartered quic",
                "WG Action: Rechartered QUIC",
            ),
            d(
                "r2",
                "2021-03-10T10:00:00Z",
                "wg action: rechartered quic",
                "Re: WG Action: Rechartered QUIC",
            ),
            d(
                "r3",
                "2025-06-01T10:00:00Z",
                "wg action: rechartered quic",
                "WG Action: Rechartered QUIC",
            ),
            d(
                "e1",
                "2021-03-02T10:00:00Z",
                "ecn in quic",
                "Re: ECN in QUIC",
            ),
            d("e2", "2021-04-20T10:00:00Z", "ecn in quic", "ECN in QUIC"),
        ];
        let rec = |days: Option<i64>| Record {
            corpus: "mail".into(),
            name: None,
            docs: Arc::new(docs.clone()),
            cfg: Config {
                date: Some("sent".into()),
                conversation: Some("subject".into()),
                conversation_days: days,
                ..Default::default()
            },
        };
        let m = build(&[rec(Some(14))], &[]);
        let r = &m["records"][0];
        assert_eq!(r["keys"], json!(["r1", "e1", "r2", "e2", "r3"]));
        assert_eq!(r["g"], json!([0, 1, 0, 2, 3]));
        assert_eq!(r["silence_days"], 14.0);
        // Each run is labelled in the case its titles carry.
        assert_eq!(
            r["groups"],
            json!([
                ["WG Action: Rechartered QUIC", 2],
                ["ECN in QUIC", 1],
                ["ECN in QUIC", 1],
                ["WG Action: Rechartered QUIC", 1]
            ])
        );
        // With no days set, a subject is one conversation however long.
        assert_eq!(
            build(&[rec(None)], &[])["records"][0]["g"],
            json!([0, 1, 0, 1, 0])
        );
    }

    #[test]
    fn a_matter_is_named_by_the_cited_conversation_its_question_names() {
        let mut docs = Vec::new();
        for (i, s) in [
            "consensus calls",
            "consensus calls",
            "consensus calls",
            "ecn in quic",
            "ecn in quic",
            "draft charter",
            "byte orders",
        ]
        .iter()
        .enumerate()
        {
            docs.push(doc(
                &format!("d{i}"),
                json!({"sent": format!("2017-01-0{}T10:00:00Z", i + 1), "subject": s}),
            ));
        }
        let rec = Record {
            corpus: "mail".into(),
            name: None,
            docs: Arc::new(docs),
            cfg: Config {
                date: Some("sent".into()),
                conversation: Some("subject".into()),
                ..Default::default()
            },
        };
        let nb = vec![
            json!({"kind": "fact", "question": "q", "docs": ["mail d0", "mail d1", "mail d2", "mail d3", "mail d4"]}),
            json!({"kind": "question", "question": "q", "text": "How did ECN get into QUIC, and who called consensus?"}),
        ];
        let m = build(&[rec], &nb);
        // The hub thread is cited 3 times, the ECN thread twice; the question
        // shares two words with the ECN thread's label and one with the hub's.
        assert_eq!(m["matters"][0]["name"], "ecn in quic");
        assert_eq!(
            m["matters"][0]["named_from"][1],
            json!(["consensus calls", 3, ["consensus"]])
        );
        assert_eq!(
            words("Byte orders of an address"),
            ["byte", "order", "address"]
                .iter()
                .map(|s| s.to_string())
                .collect()
        );
    }

    #[test]
    fn a_label_keeps_the_key_when_no_title_carries_it() {
        assert_eq!(
            cased("ecn in quic", "Re: ECN in QUIC").as_deref(),
            Some("ECN in QUIC")
        );
        assert_eq!(cased("ecn in quic", "Something else"), None);
        assert_eq!(cased("", "ECN"), None);
    }
}
