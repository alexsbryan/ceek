// SPDX-License-Identifier: AGPL-3.0-or-later
//! The gathering tools: `documents` and `read`, the door's deterministic
//! reach into a record's own documents (operator, 2026-12-10: "more of a
//! query layer ... identifying gaps and then just using query tools to
//! gather information, then using the model for what it's good for").
//!
//! Why these exist beside `ask`: the congress pilot's v5 graph answered 3 of
//! 10 questions. Five of the ten were filters over fields every filing
//! already carries (member, ticker, issuer, amount band, owner); the graph
//! held them right and the query model chose the wrong field. The speech
//! questions failed because the graph decided at ingest which statements
//! were "one issue", before any question was asked. Here no model takes
//! part: a filter over the extractor's per-document fields, an exact
//! whole-word text match, counts, and the passages around each match. The
//! model that calls the tools does the reading, with the question in hand.
//!
//! Every result says what it searched: how many documents the record holds,
//! how many the field filter kept, how many the text matched. A match of
//! none over a named scope is a searched-not-found the caller can repeat.
//!
//! A passage is located by its document key and code-point offsets into the
//! document's stored text, and carries the token that cites it,
//! `[cite:<corpus>:text:<key>:<start>-<end>]`: `check` reopens the span and
//! holds each phrase the citing sentence quotes against it (answer.rs,
//! `check_passage`). The two tools and the token are the operator's frame
//! Addition of 2026-12-10.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::SystemTime;

use serde_json::{Map, Value, json};

/// One document as the tools see it: its key, source, title, fields and
/// text. The key is the text's sha256 (hex), not the source id: one source
/// (a Record page, a filing) holds many documents, so its id names none of
/// them alone (2026-12-10, congress-trades-119: speech turns share their
/// page's url, trades their filing's).
#[derive(Debug, Clone)]
pub struct Doc {
    pub key: String,
    pub source: String,
    pub title: Option<String>,
    pub fields: Map<String, Value>,
    pub text: String,
}

/// The fields the text itself is held in, left out of a row's fields.
const TEXT_FIELDS: [&str; 2] = ["content", "text"];
/// Hex digits of the text's sha256 a key keeps: 64 bits, so two of a
/// record's texts share a key only by a collision no record is near (22,873
/// documents here), and every row and token is 48 characters shorter. A full
/// key filled a 32k-token model's room on Q5 (2026-12-10). `check` opens a
/// token's key as the one text whose sha256 starts with it.
pub const KEY_HEX: usize = 16;
/// Values `describe` shows per field, and characters of each: 45 fields at 6
/// values of 80 characters made 14k characters, half a 32k-token model's
/// room before its first question (Qwen4 on Q5, 2026-12-10). A field's values
/// are all one `group_by` away.
const DESCRIBE_TOP: usize = 4;
const DESCRIBE_CHARS: usize = 50;
/// Rows listed when the caller names no limit.
const DEFAULT_LIMIT: usize = 20;
/// Characters of `index` lines (the matches past the listed rows) when the
/// caller names none: about 40 lines of a mail record's key, subject, date
/// and own words.
const DEFAULT_INDEX_CHARS: usize = 16_000;
/// Characters of `conversations` lines (the matches neither listed nor
/// indexed, one line per conversation) when the caller names none.
const DEFAULT_MAP_CHARS: usize = 8_000;
/// A conversation of up to this many matches carries their keys.
const MAP_KEYS: usize = 3;
/// The field the email extractor gives a quoted copy (an earlier message
/// quoted inside another, kept as a document of its own so that words that
/// survive only in a quote can be found): the carrier's source.
const QUOTED_IN: &str = "embedded_in";
/// How an index line's title marks a quoted copy.
const QUOTED_MARK: &str = "(quoted copy) ";
/// Said once when a result shows a quoted copy. Why (QUIC desk q8,
/// 2026-12-14): a thread of 8 messages was listed as 17 documents, its
/// quoted copies dated by their carriers; every answer, the ceiling's too,
/// reported messages that were never sent ("Robin Marx, again 26 Aug") and
/// "17 messages".
const QUOTED_NOTE: &str = "A row with `quoted_in`, or an index line whose title starts \"(quoted copy)\", is an earlier message quoted inside another (the one `quoted_in` names): not a message of its own and not a second send; when its own quoted header gave no date, its dates show as null (it is earlier than its carrier, by how much is not known). A conversation's `messages` counts messages only; `quoted_copies` counts the copies beside them.";

/// The carrier a quoted copy sits in, when the document is one.
pub(crate) fn quoted_in(d: &Doc) -> Option<String> {
    field(d, QUOTED_IN)
        .map(|v| as_text(&v))
        .filter(|v| !v.is_empty() && v != "null")
}

/// Whether a quoted copy's dates are borrowed: the extractor dates a copy
/// whose own quoted header gave no date just before its carrier (its
/// `date_basis` is then not "header"), so it sorts beside the carrier.
/// Shown, that date reads as the copy's own: after the copies were marked,
/// two of four QUIC q8 answers (q8fix) still had Robin Marx writing on 26 Aug,
/// from the copy of his 17 Aug mail quoted in Mark Nottingham's 26 Aug reply.
fn borrowed_date(d: &Doc) -> bool {
    quoted_in(d).is_some() && field(d, "date_basis").is_some_and(|b| as_text(&b) != "header")
}

/// A quoted copy's borrowed dates, shown as null: it keeps them for sorting.
fn drop_borrowed_dates(d: &Doc, fields: &mut Map<String, Value>) {
    if borrowed_date(d) {
        for v in fields.values_mut() {
            if v.as_str().is_some_and(a_date) {
                *v = Value::Null;
            }
        }
    }
}
/// Characters of its own opening an index line carries when the record's
/// settings name none.
const INDEX_TEXT_CHARS: usize = 240;

/// A record's gathering settings: its recipe's `[gather]` table
/// (`corpus_engine::recipe::GatherConfig`). Each names something about one
/// kind of source the general tools cannot know (where a mail's own words
/// start, what groups a conversation); with none, a document is plain text
/// and `expand_by` has no window or cap.
pub type Config = corpus_engine::recipe::GatherConfig;

/// The `[gather]` table of a recipe's text; none when it has none. A table
/// that does not parse is refused, never defaulted.
pub fn settings_from_recipe(text: &str) -> Result<Config, String> {
    let recipe: toml::Value =
        toml::from_str(text).map_err(|e| format!("the recipe does not parse: {e}"))?;
    match recipe.get("gather") {
        None => Ok(Config::default()),
        Some(t) => t
            .clone()
            .try_into()
            .map_err(|e| format!("the recipe's [gather] table: {e}")),
    }
}

fn index_text_chars(cfg: &Config) -> usize {
    cfg.index_text_chars.unwrap_or(INDEX_TEXT_CHARS)
}

/// What `describe` tells the caller of a record's settings, in its terms:
/// the settings it has, and how to use them.
fn describe_settings(cfg: &Config) -> Option<Value> {
    if *cfg == Config::default() {
        return None;
    }
    let mut v = json!(cfg);
    if let Some(m) = v.as_object_mut() {
        m.retain(|_, x| !x.is_null());
    }
    if let Some(c) = &cfg.conversation {
        let mut how = format!(
            "`expand_by: \"{c}\"` brings each kept document's conversation: a reply seldom repeats the words searched for, and a filter on one sender misses the answers sent back"
        );
        if let Some(n) = cfg.conversation_days {
            how.push_str(&format!(", within {n} days of a kept one"));
        }
        v["conversation_how"] = json!(how);
    }
    if cfg.own_text_from.is_some() || cfg.quoted_spans.is_some() {
        v["lead_how"] = json!(
            "a row's `lead` and an index line's `text` are the document's own words, above any quoted text"
        );
    }
    Some(v)
}

/// Characters either side of a match in a passage.
const DEFAULT_WINDOW: usize = 250;
/// Passages listed per document when the caller names none.
const DEFAULT_PASSAGES: usize = 2;
/// Characters of text `read` returns when the caller names none.
const DEFAULT_READ_CHARS: usize = 12_000;

/// Load a record's documents from its documents layer.
pub fn load(index: &Path) -> Result<Vec<Doc>, String> {
    let rows = corpus_index::index::read_documents_layer(index)
        .map_err(|e| format!("the record's documents could not be read: {e}"))?;
    if rows.is_empty() {
        return Err(format!(
            "{} holds no documents layer, so its documents cannot be filtered or read",
            index.display()
        ));
    }
    Ok(rows
        .into_iter()
        .map(|r| {
            let mut fields = r
                .metadata
                .as_deref()
                .and_then(|m| serde_json::from_str::<Value>(m).ok())
                .and_then(|v| v.as_object().cloned())
                .unwrap_or_default();
            for f in TEXT_FIELDS {
                fields.remove(f);
            }
            Doc {
                key: r.text_sha256.to_hex()[..KEY_HEX].to_string(),
                source: r.doc_id,
                title: r.title,
                fields,
                text: r.text,
            }
        })
        .collect())
}

/// What the documents layer's files are now: each file's name, size and
/// modification time. A reinstall writes new part files, so the stamp moves.
pub(crate) type Stamp = Vec<(String, u64, Option<SystemTime>)>;

pub(crate) fn stamp(index: &Path) -> Stamp {
    let mut s: Stamp = std::fs::read_dir(index.join(corpus_index::index::DOCUMENTS_DIRNAME))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            Some((
                e.file_name().to_string_lossy().into_owned(),
                m.len(),
                m.modified().ok(),
            ))
        })
        .collect();
    s.sort();
    s
}

/// `load`, kept between calls while the layer's files stay as they were.
/// The door loaded the whole record on every call: 13 s a call on 137,588
/// documents (enron-desk, 2026-12-14), against 0.3 s on one 4,017-document
/// mailbox, and the searcher's calls timed out behind each other.
pub fn load_kept(index: &Path) -> Result<Arc<Vec<Doc>>, String> {
    static KEPT: OnceLock<Mutex<BTreeMap<PathBuf, (Stamp, Arc<Vec<Doc>>)>>> = OnceLock::new();
    let kept = KEPT.get_or_init(Default::default);
    let now = stamp(index);
    // Held through a load, so calls arriving together wait for one load
    // rather than each reading its own copy of the record.
    let mut kept = kept.lock().map_err(|e| e.to_string())?;
    if let Some((s, docs)) = kept.get(index) {
        if *s == now {
            return Ok(docs.clone());
        }
    }
    let docs = Arc::new(load(index)?);
    kept.insert(index.to_path_buf(), (now, docs.clone()));
    Ok(docs)
}

/// A field's value as the filter compares it. The document's own fields come
/// first; `doc` (the key), `source` and `title` are fields too where the
/// document carries none of that name.
pub(crate) fn field(d: &Doc, name: &str) -> Option<Value> {
    if let Some(v) = d.fields.get(name) {
        return Some(v.clone());
    }
    match name {
        "doc" => Some(json!(d.key)),
        "source" => Some(json!(d.source)),
        "title" => d.title.as_ref().map(|t| json!(t)),
        _ => None,
    }
}

pub(crate) fn as_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn as_number(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().replace(',', "").parse().ok(),
        _ => None,
    }
}

/// Compare two values: as numbers when both read as numbers, else as text
/// (so ISO dates order as dates).
fn order(a: &Value, b: &Value) -> std::cmp::Ordering {
    match (as_number(a), as_number(b)) {
        (Some(x), Some(y)) => x.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Equal),
        _ => as_text(a).cmp(&as_text(b)),
    }
}

fn same(a: &Value, b: &Value) -> bool {
    match (as_number(a), as_number(b)) {
        (Some(x), Some(y)) => x == y,
        _ => as_text(a).eq_ignore_ascii_case(&as_text(b)),
    }
}

/// A field's members: a list's items, else the value itself. A mail's
/// `to_names` is a list of people: "is Eugenio among them" asks any member,
/// and grouping counts each person, where the whole list as one string made
/// 221 "distinct" recipients of 601 messages (work-mail, 2026-12-11).
fn members(v: &Value) -> Vec<Value> {
    match v {
        Value::Array(a) => a.clone(),
        other => vec![other.clone()],
    }
}

/// Whether a value is a date: ISO, or a mail header's ("Mon, 26 Aug 2019
/// 17:01:25 +1000": a month name, a four-digit year and a time). The copy in
/// q8fix carried both, `sent` and the header-form `date`.
fn a_date(v: &str) -> bool {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let t: Vec<&str> = v.split_whitespace().collect();
    iso_date(v)
        || (t.iter().any(|w| MONTHS.contains(&w.trim_end_matches(',')))
            && t.iter()
                .any(|w| w.len() == 4 && w.bytes().all(|b| b.is_ascii_digit()))
            && t.iter().any(|w| {
                w.matches(':').count() >= 1
                    && w.split(':')
                        .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
            }))
}

/// An ISO date's day, the Monday of its week, its month or its year, as
/// `YYYY-MM-DD`, `YYYY-MM-DD`, `YYYY-MM` and `YYYY`. A date that does not
/// read as one (`2025-02-30`) is kept as its first ten characters.
fn date_bucket(v: &str, bucket: &str) -> String {
    use chrono::Datelike;
    let day = &v[..10];
    match bucket {
        "month" => day[..7].to_string(),
        "year" => day[..4].to_string(),
        "week" => chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").map_or_else(
            |_| day.to_string(),
            |d| {
                (d - chrono::Days::new(u64::from(d.weekday().num_days_from_monday())))
                    .format("%Y-%m-%d")
                    .to_string()
            },
        ),
        _ => day.to_string(),
    }
}

/// Whether a value starts as an ISO date (`YYYY-MM-DD`).
pub(crate) fn iso_date(v: &str) -> bool {
    let b = v.as_bytes();
    b.len() >= 10
        && b[..4].iter().all(u8::is_ascii_digit)
        && b[4] == b'-'
        && b[5..7].iter().all(u8::is_ascii_digit)
        && b[7] == b'-'
        && b[8..10].iter().all(u8::is_ascii_digit)
}

/// Whether one member meets one operator. A range between an ISO date and
/// text that is not one is refused, not answered: it compares letters, so
/// `date` (a mail's header, "Wed, 16 Jan 2002 …") `gte` "2002-01-01" kept
/// nothing, and in run h7 three of the auditor's follow-ups came back empty
/// without saying why (kitchen Q2, Q5, Q12).
fn member_holds(op: &str, h: &Value, arg: &Value) -> Result<bool, String> {
    if matches!(op, "gt" | "gte" | "lt" | "lte") {
        if let (Some(hs), Some(a)) = (h.as_str(), arg.as_str()) {
            let text = |s: &str| !s.trim().is_empty() && as_number(&json!(s)).is_none();
            if text(hs) && text(a) && iso_date(hs) != iso_date(a) {
                let (d, t) = if iso_date(a) { (a, hs) } else { (hs, a) };
                let t: String = t.chars().take(40).collect();
                return Err(format!(
                    "holds text such as \"{t}\", not an ISO date (YYYY-MM-DD) like \"{d}\", so `{op}` would compare letters, not dates"
                ));
            }
        }
    }
    Ok(match op {
        "eq" => same(h, arg),
        "in" => arg
            .as_array()
            .ok_or("`in` takes a list")?
            .iter()
            .any(|a| same(h, a)),
        "gt" => order(h, arg).is_gt(),
        "gte" => !order(h, arg).is_lt(),
        "lt" => order(h, arg).is_lt(),
        "lte" => !order(h, arg).is_gt(),
        _ => as_text(h)
            .to_lowercase()
            .contains(&as_text(arg).to_lowercase()),
    })
}

/// One condition on one field. A bare value is `eq`; an object names its
/// operators, all of which must hold. On a list, an operator holds when a
/// member meets it, `ne` when none equals it, `exists` when it has a member.
fn holds(have: Option<&Value>, want: &Value) -> Result<bool, String> {
    let all: Vec<Value> = have.map(members).unwrap_or_default();
    let Value::Object(ops) = want else {
        return Ok(all.iter().any(|h| same(h, want)));
    };
    for (op, arg) in ops {
        let ok = match op.as_str() {
            "exists" => all.iter().any(|h| !as_text(h).is_empty()) == (arg != &json!(false)),
            "ne" => !all.iter().any(|h| same(h, arg)),
            "eq" | "in" | "gt" | "gte" | "lt" | "lte" | "contains" => {
                if op == "in" && !arg.is_array() {
                    return Err("`in` takes a list".into());
                }
                let mut any = false;
                for h in &all {
                    if member_holds(op, h, arg)? {
                        any = true;
                        break;
                    }
                }
                any
            }
            other => {
                return Err(format!(
                    "unknown operator `{other}`: use eq, ne, in, gt, gte, lt, lte, contains or exists"
                ));
            }
        };
        if !ok {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Whether a document passes every field condition of `where`.
fn kept(d: &Doc, conditions: &Map<String, Value>) -> Result<bool, String> {
    for (name, want) in conditions {
        let ok = holds(field(d, name).as_ref(), want).map_err(|e| {
            if e.starts_with("holds text") {
                format!("`{name}` {e}: {ISO_ADVICE}")
            } else {
                e
            }
        })?;
        if !ok {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Every place `term` stands in `text` as whole words, case folded, as
/// code-point offsets `(start, end)`. A trailing `*` lets the last word run
/// on to its end ("insur*": insurer, insurers, insurance), so a caller need
/// not list every ending.
pub fn find_term(text: &str, term: &str) -> Vec<(usize, usize)> {
    if text.is_ascii() && term.is_ascii() {
        find_term_ascii(text, term)
    } else {
        find_term_chars(text, term)
    }
}

/// `find_term` where text and term are both ASCII, so a byte is a code
/// point and folding is ASCII lower-casing: the same places, found by the
/// standard library's substring search, which stays fast in this debug
/// build. Searching character by character, one search over the 44,451
/// emails of one year in enron-desk took 50 s (2026-12-14), and the
/// searcher's calls timed out.
fn find_term_ascii(text: &str, term: &str) -> Vec<(usize, usize)> {
    let term = term.trim();
    let (term, open_end) = match term.strip_suffix('*') {
        Some(t) => (t.trim_end(), true),
        None => (term, false),
    };
    let needle = term.to_ascii_lowercase();
    let hay = text.to_ascii_lowercase();
    let (h, n) = (hay.as_bytes(), needle.as_bytes());
    if n.is_empty() || n.len() > h.len() {
        return Vec::new();
    }
    let word = |c: u8| c.is_ascii_alphanumeric();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(at) = hay.get(i..).and_then(|s| s.find(needle.as_str())) {
        let at = i + at;
        let left = at == 0 || !word(h[at - 1]) || !word(n[0]);
        let mut end = at + n.len();
        if open_end {
            while end < h.len() && word(h[end]) {
                end += 1;
            }
        }
        let right = end == h.len() || !word(h[end]) || !word(n[n.len() - 1]);
        if left && right {
            out.push((at, end));
            i = end;
        } else {
            i = at + 1;
        }
    }
    out
}

/// `find_term` one code point at a time, for text or terms outside ASCII.
fn find_term_chars(text: &str, term: &str) -> Vec<(usize, usize)> {
    let hay: Vec<char> = text.chars().collect();
    let term = term.trim();
    let (term, open_end) = match term.strip_suffix('*') {
        Some(t) => (t.trim_end(), true),
        None => (term, false),
    };
    let needle: Vec<char> = term.chars().collect();
    if needle.is_empty() || needle.len() > hay.len() {
        return Vec::new();
    }
    let fold = |c: char| c.to_lowercase().next().unwrap_or(c);
    let word = |c: char| c.is_alphanumeric();
    let mut out = Vec::new();
    let mut i = 0;
    while i + needle.len() <= hay.len() {
        let hit = needle
            .iter()
            .zip(&hay[i..i + needle.len()])
            .all(|(a, b)| fold(*a) == fold(*b));
        let left = i == 0 || !word(hay[i - 1]) || !word(needle[0]);
        let mut end = i + needle.len();
        if open_end && hit {
            while end < hay.len() && word(hay[end]) {
                end += 1;
            }
        }
        let right = end == hay.len() || !word(hay[end]) || !word(needle[needle.len() - 1]);
        if hit && left && right {
            out.push((i, end));
            i = end;
        } else {
            i += 1;
        }
    }
    out
}

fn terms(args: &Value, key: &str) -> Result<Vec<String>, String> {
    match &args[key] {
        Value::Null => Ok(Vec::new()),
        Value::String(s) => Ok(vec![s.clone()]),
        Value::Array(a) => a
            .iter()
            .map(|t| {
                t.as_str()
                    .map(str::to_string)
                    .ok_or_else(|| format!("`{key}` takes words or phrases"))
            })
            .collect(),
        _ => Err(format!("`{key}` takes a phrase or a list of phrases")),
    }
}

/// The words of a text: runs of letters and digits, lower-cased, each with
/// its code-point offsets.
fn words(text: &str) -> Vec<(usize, usize, String)> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut start = 0;
    let mut i = 0;
    for c in text.chars() {
        if c.is_alphanumeric() {
            if cur.is_empty() {
                start = i;
            }
            cur.extend(c.to_lowercase());
        } else if !cur.is_empty() {
            out.push((start, i, std::mem::take(&mut cur)));
        }
        i += 1;
    }
    if !cur.is_empty() {
        out.push((start, i, cur));
    }
    out
}

/// `text_values`: the values one field takes over the documents another
/// filter keeps, each found in the text as a phrase (its words in order,
/// case folded, punctuation between them ignored: "JOHNSON & JOHNSON" is
/// "Johnson & Johnson"). Why: "did he speak about a company he traded" asks
/// which of his 1,453 traded assets his speeches name; Qwen4 guessed names
/// to search for instead (Q4, 2026-12-10). A value is matched as written, so
/// an issuer filed as ALPHABET does not match "Google", and a value that is
/// also a common word (TARGET, BALL) matches that word: read the passages.
#[derive(Debug, Default)]
struct Names {
    field: String,
    from: Map<String, Value>,
    min_letters: usize,
    values: Vec<(String, Vec<String>)>,
    by_first: std::collections::HashMap<String, Vec<usize>>,
}

impl Names {
    fn parse(docs: &[Doc], v: &Value) -> Result<Option<Names>, String> {
        if v.is_null() {
            return Ok(None);
        }
        let field = v["field"]
            .as_str()
            .ok_or(
                "`text_values` needs `field`: the field whose values are looked for in the text",
            )?
            .to_string();
        let from = conditions_of(docs, &v["where"])?;
        let min_letters = v["min_letters"].as_u64().unwrap_or(3) as usize;
        let mut seen = std::collections::BTreeSet::new();
        for d in docs {
            if kept(d, &from)? {
                if let Some(x) = self::field(d, &field) {
                    let x = as_text(&x);
                    if !x.trim().is_empty() {
                        seen.insert(x);
                    }
                }
            }
        }
        let mut names = Names {
            field,
            from,
            min_letters,
            ..Names::default()
        };
        for x in seen {
            let ws: Vec<String> = words(&x).into_iter().map(|w| w.2).collect();
            let letters: usize = ws.iter().map(|w| w.chars().count()).sum();
            if ws.is_empty() || letters < min_letters {
                continue;
            }
            names
                .by_first
                .entry(ws[0].clone())
                .or_default()
                .push(names.values.len());
            names.values.push((x, ws));
        }
        Ok(Some(names))
    }

    fn find(&self, text: &str) -> Vec<(usize, usize, String)> {
        let ws = words(text);
        let mut out = Vec::new();
        for i in 0..ws.len() {
            for &k in self.by_first.get(&ws[i].2).into_iter().flatten() {
                let (name, seq) = &self.values[k];
                if i + seq.len() <= ws.len() && seq.iter().zip(&ws[i..]).all(|(a, b)| *a == b.2) {
                    out.push((ws[i].0, ws[i + seq.len() - 1].1, name.clone()));
                }
            }
        }
        out
    }

    fn describe(&self) -> Value {
        json!({ "field": self.field, "where": self.from, "values": self.values.len(),
            "min_letters": self.min_letters,
            "how": "each value's words in order, case folded, punctuation between them ignored" })
    }
}

/// The text conditions of one filter: any of `text_any`, all of `text_all`,
/// none of `text_none`, and from each list of `text_groups` at least one
/// ("any of these and any of those": an industry's names and words of
/// criticism, 2026-12-10, which run 1 joined by hand).
#[derive(Debug, Default)]
struct TextQuery {
    any: Vec<String>,
    all: Vec<String>,
    none: Vec<String>,
    groups: Vec<Vec<String>>,
    values: Option<Names>,
}

impl TextQuery {
    fn parse(docs: &[Doc], args: &Value) -> Result<TextQuery, String> {
        let groups = match &args["text_groups"] {
            Value::Null => Vec::new(),
            Value::Array(gs) => gs
                .iter()
                .map(|g| terms(&json!({ "g": g }), "g"))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| "`text_groups` takes a list of lists of phrases".to_string())?,
            _ => return Err("`text_groups` takes a list of lists of phrases".into()),
        };
        if groups.iter().any(Vec::is_empty) {
            return Err("a list in `text_groups` is empty: it would match nothing".into());
        }
        Ok(TextQuery {
            any: terms(args, "text_any")?,
            all: terms(args, "text_all")?,
            none: terms(args, "text_none")?,
            groups,
            values: Names::parse(docs, &args["text_values"])?,
        })
    }

    fn is_empty(&self) -> bool {
        self.any.is_empty()
            && self.all.is_empty()
            && self.none.is_empty()
            && self.groups.is_empty()
            && self.values.is_none()
    }

    fn describe(&self) -> Value {
        json!({ "any": self.any, "all": self.all, "none": self.none, "groups": self.groups,
            "values": self.values.as_ref().map(Names::describe),
            "how": "whole words, case folded, exact spelling (a trailing * matches any ending: \
                    insur* is insurer, insurers, insurance); a paraphrase or another spelling is not matched" })
    }

    /// The matched places (of every term that must or may match), or `None`
    /// when the document fails.
    fn matches(&self, d: &Doc) -> Option<Vec<(usize, usize, String)>> {
        let mut places = Vec::new();
        let found = |t: &String| {
            find_term(&d.text, t)
                .into_iter()
                .map(|(a, b)| (a, b, t.clone()))
                .collect::<Vec<_>>()
        };
        let mut one_of = |list: &[String]| {
            let hits: Vec<_> = list.iter().flat_map(found).collect();
            let hit = !hits.is_empty();
            places.extend(hits);
            hit
        };
        if !self.any.is_empty() && !one_of(&self.any) {
            return None;
        }
        for g in &self.groups {
            if !one_of(g) {
                return None;
            }
        }
        if let Some(n) = &self.values {
            let hits = n.find(&d.text);
            if hits.is_empty() {
                return None;
            }
            places.extend(hits);
        }
        for t in &self.all {
            let f = found(t);
            if f.is_empty() {
                return None;
            }
            places.extend(f);
        }
        if self.none.iter().any(|t| !find_term(&d.text, t).is_empty()) {
            return None;
        }
        places.sort();
        Some(places)
    }
}

/// The token that cites `[start, end)` of a document's text (answer.rs,
/// `check_passage`): what `check` reopens to hold a quote from it.
pub(crate) fn cite(corpus: &str, key: &str, start: usize, end: usize) -> String {
    format!("[cite:{corpus}:text:{key}:{start}-{end}]")
}

/// The passages around matched places: merged where they overlap, at most
/// `max` of them, each with its offsets, the terms it holds and, given the
/// corpus, the token that cites it.
fn passages(
    d: &Doc,
    corpus: Option<&str>,
    places: &[(usize, usize, String)],
    window: usize,
    max: usize,
) -> Vec<Value> {
    let text = &d.text;
    let chars: Vec<char> = text.chars().collect();
    let mut spans: Vec<(usize, usize, Vec<String>)> = Vec::new();
    for (a, b, t) in places {
        let s = a.saturating_sub(window);
        let e = (b + window).min(chars.len());
        match spans.last_mut() {
            // Overlapping windows merge, up to three windows long: a
            // passage grown by every nearby match ran to 1,000 characters
            // and filled a small model's room (Q5, 2026-12-10).
            Some(last) if s <= last.1 && e.saturating_sub(last.0) <= 3 * window.max(1) => {
                last.1 = last.1.max(e);
                if !last.2.contains(t) {
                    last.2.push(t.clone());
                }
            }
            _ => spans.push((s, e, vec![t.clone()])),
        }
    }
    spans
        .into_iter()
        .take(max)
        .map(|(s, e, ts)| {
            let mut p = json!({
                "span": [s, e],
                "terms": ts,
                "text": chars[s..e].iter().collect::<String>(),
            });
            if let Some(c) = corpus {
                p["cite"] = json!(cite(c, &d.key, s, e));
            }
            p
        })
        .collect()
}

/// Characters of a document's own opening a listed row carries as `lead`.
const LEAD_CHARS: usize = 500;

/// A document's own opening: its own words (`own_span`) to at most
/// `LEAD_CHARS`, with its cite token. A reply's own words sit there and its
/// matches often do not: Causholli Q5 in h2 (Haiku, 2026-12-12) got
/// passages around "Understanding Options" in the quoted class notice, and
/// never the ruling above it.
fn lead(d: &Doc, corpus: Option<&str>, cfg: &Config) -> Option<Value> {
    let chars: Vec<char> = d.text.chars().collect();
    let (start, own_end) = own_span(d, chars.len(), cfg);
    let end = own_end.min(start + LEAD_CHARS);
    let body: String = chars[start..end].iter().collect();
    let skip = body.len() - body.trim_start().len();
    let s = start + body[..skip].chars().count();
    if body.trim().is_empty() {
        return None;
    }
    let mut p = json!({ "span": [s, end], "text": body.trim() });
    if let Some(c) = corpus {
        p["cite"] = json!(cite(c, &d.key, s, end));
    }
    Some(p)
}

/// Where a document's own words run, in characters: from the settings'
/// `own_text_from` field (or 0) to the first start among its
/// `quoted_spans` (or its end).
fn own_span(d: &Doc, len: usize, cfg: &Config) -> (usize, usize) {
    let start = cfg
        .own_text_from
        .as_deref()
        .and_then(|f| d.fields.get(f))
        .and_then(as_number)
        .map_or(0, |n| n as usize)
        .min(len);
    let quoted = cfg
        .quoted_spans
        .as_deref()
        .and_then(|f| d.fields.get(f))
        .map(members)
        .unwrap_or_default()
        .iter()
        .filter_map(|s| s["start"].as_u64().map(|n| n as usize))
        .filter(|s| *s >= start)
        .min();
    (start, quoted.unwrap_or(len).min(len))
}

fn usize_arg(args: &Value, key: &str, default: usize) -> usize {
    args[key]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or(default)
}

/// Members a listed row shows of a list field, and characters of a text
/// field, when `show` names no fields. Why: a mail row carried its 29 fields
/// with the 32 names of a broadcast twice, as the header written and as a
/// list (Causholli, FOEX for 11/06), so ten rows took four pages, and Q4
/// (Qwen4, 2026-12-11) stopped paging before the request it was asked for.
/// A field named in `show` is listed whole.
const ROW_MEMBERS: usize = 5;
const ROW_CHARS: usize = 160;
/// What a row's `cut` means, said once per listing.
const CUT_NOTE: &str = "A row lists each field shortened unless `show` names it: a list past 5 members as its `first` 5 and `of` its count, text past 160 characters ending in …, and empty fields left out. `cut` names a row's shortened fields; name one in `documents`' `show` to see it whole.";

/// A field's value as a row lists it when `show` names no fields: `None`
/// when empty, else the value shortened and whether it was.
fn brief(v: &Value) -> Option<(Value, bool)> {
    match v {
        Value::Null => None,
        Value::Array(a) if a.is_empty() => None,
        Value::String(s) if s.is_empty() => None,
        Value::Array(a) if a.len() > ROW_MEMBERS => Some((
            json!({ "first": a[..ROW_MEMBERS].iter().map(|m| brief(m).map_or(Value::Null, |b| b.0)).collect::<Vec<_>>(), "of": a.len() }),
            true,
        )),
        Value::String(s) if s.chars().count() > ROW_CHARS => {
            let head: String = s.chars().take(ROW_CHARS).collect();
            Some((json!(format!("{head}…")), true))
        }
        Value::Object(o) => {
            let mut cut = false;
            let m: Map<String, Value> = o
                .iter()
                .filter_map(|(k, v)| {
                    brief(v).map(|(b, c)| {
                        cut |= c;
                        (k.clone(), b)
                    })
                })
                .collect();
            Some((Value::Object(m), cut))
        }
        _ => Some((v.clone(), false)),
    }
}

/// One row as listed: its key, source, title, the fields asked for (all,
/// shortened, unless `show` names some) and its length. A row with fields
/// shortened names them in `cut`.
fn row(d: &Doc, show: &[String]) -> Value {
    let mut cut: Vec<&str> = Vec::new();
    let fields: Map<String, Value> = if show.is_empty() {
        d.fields
            .iter()
            .filter_map(|(k, v)| {
                brief(v).map(|(b, c)| {
                    if c {
                        cut.push(k);
                    }
                    (k.clone(), b)
                })
            })
            .collect()
    } else {
        show.iter()
            .filter_map(|f| field(d, f).map(|v| (f.clone(), v)))
            .collect()
    };
    let mut fields = fields;
    drop_borrowed_dates(d, &mut fields);
    let mut r = json!({
        "doc": d.key,
        "source": d.source,
        "title": d.title,
        "fields": fields,
        "chars": d.text.chars().count(),
    });
    if !cut.is_empty() {
        cut.sort_unstable();
        r["cut"] = json!(cut);
    }
    if let Some(c) = quoted_in(d) {
        r["quoted_in"] = json!(c);
    }
    r
}

/// Say once what a quoted copy is, when the result shows one.
fn note_quoted(out: &mut Value) {
    fn any_copy(v: &Value) -> bool {
        match v {
            Value::Object(o) => o.contains_key("quoted_in") || o.values().any(any_copy),
            Value::Array(a) => a.iter().any(any_copy),
            Value::String(s) => s.starts_with(QUOTED_MARK),
            _ => false,
        }
    }
    let copies_in_map = out["conversations"]["list"]
        .as_array()
        .is_some_and(|l| l.iter().any(|e| e[5].as_u64().is_some_and(|n| n > 0)));
    if any_copy(out) || copies_in_map {
        out["quoted_note"] = json!(QUOTED_NOTE);
    }
}

/// Say once what a row's `cut` means, when a row anywhere in the result has one.
fn note_cut(out: &mut Value) {
    fn any_cut(v: &Value) -> bool {
        match v {
            Value::Object(o) => o.contains_key("cut") || o.values().any(any_cut),
            Value::Array(a) => a.iter().any(any_cut),
            _ => false,
        }
    }
    if any_cut(out) {
        out["cut_note"] = json!(CUT_NOTE);
    }
}

/// The fields the record's documents carry: for each, how many documents
/// carry it, how many distinct values it takes, and its commonest values.
pub fn describe(docs: &[Doc]) -> Value {
    let mut seen: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
    let mut carried_by: BTreeMap<String, usize> = BTreeMap::new();
    let mut lists: std::collections::BTreeSet<String> = Default::default();
    for d in docs {
        for (k, v) in &d.fields {
            *carried_by.entry(k.clone()).or_default() += 1;
            if v.is_array() {
                lists.insert(k.clone());
            }
            let e = seen.entry(k.clone()).or_default();
            for m in members(v) {
                *e.entry(as_text(&m)).or_default() += 1;
            }
        }
    }
    let fields: Vec<Value> = seen
        .into_iter()
        .map(|(k, values)| {
            let carried = carried_by.get(&k).copied().unwrap_or(0);
            let mut top: Vec<(String, usize)> =
                values.iter().map(|(v, n)| (v.clone(), *n)).collect();
            top.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
            let numeric: Vec<f64> = values.keys().filter_map(|v| as_number(&json!(v))).collect();
            let mut out = json!({
                "field": k,
                "documents": carried,
                "distinct": values.len(),
                "commonest": top.iter().take(DESCRIBE_TOP).map(|(v, n)| {
                    let shown: String = v.chars().take(DESCRIBE_CHARS).collect();
                    json!([shown, n])
                }).collect::<Vec<_>>(),
            });
            if !numeric.is_empty() && numeric.len() == values.len() {
                let min = numeric.iter().cloned().fold(f64::INFINITY, f64::min);
                let max = numeric.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
                out["range"] = json!([min, max]);
            } else if !values.is_empty() && values.keys().all(|v| iso_date(v)) {
                // ISO dates order as text, so their range is the first and
                // last key: "what came in after 1 October" needs to know the
                // record's dates are ISO and where they run.
                out["range"] = json!([values.keys().next(), values.keys().next_back()]);
            }
            if lists.contains(&k) {
                out["list"] = json!(true);
            }
            out
        })
        .collect();
    json!({ "documents": docs.len(), "fields": fields })
}

/// `documents` over a record with no gathering settings.
pub fn documents(docs: &[Doc], args: &Value) -> Result<Value, String> {
    documents_with(docs, args, &Config::default())
}

/// `documents`: filter a record's documents by their fields and their text,
/// and list, count or group what is kept, under the record's settings.
///
/// A date range on a field of written-out dates is refused; where the record
/// names its date field, the refusal names it. Told only to find "a field that
/// holds ISO dates", Haiku retried `date` and lost four desk searches (h13 Q5,
/// 2026-12-14), one of which would have found the key's termination emails.
pub fn documents_with(docs: &[Doc], args: &Value, cfg: &Config) -> Result<Value, String> {
    documents_in(docs, args, cfg).map_err(|e| match cfg.date.as_deref() {
        Some(f) if e.contains(ISO_ADVICE) => e.replace(
            ISO_ADVICE,
            &format!("filter `{f}`, this record's date, which holds ISO dates"),
        ),
        _ => e,
    })
}

const ISO_ADVICE: &str =
    "filter a field that holds ISO dates (`describe` shows each field's values)";

fn documents_in(docs: &[Doc], args: &Value, cfg: &Config) -> Result<Value, String> {
    if args["describe"] == true {
        let mut out = describe(docs);
        if let Some(s) = describe_settings(cfg) {
            out["settings"] = s;
        }
        return Ok(out);
    }
    let corpus = args["corpus"].as_str();
    let conditions = conditions_of(docs, &args["where"])?;
    let text = TextQuery::parse(docs, args)?;
    let mut by_where = 0usize;
    let mut matched: Vec<(&Doc, Vec<(usize, usize, String)>)> = Vec::new();
    for d in docs {
        if !kept(d, &conditions)? {
            continue;
        }
        by_where += 1;
        if let Some(places) = text.matches(d) {
            matched.push((d, places));
        }
    }
    let mut scope = json!({
        "documents_in_record": docs.len(),
        "kept_by_where": by_where,
        "where": conditions,
    });
    let absent = values_in_no_document(docs, &conditions);
    if absent.as_object().is_some_and(|m| !m.is_empty()) {
        scope["values_in_no_document"] = absent;
    }
    if !text.is_empty() {
        scope["kept_by_text"] = json!(matched.len());
        scope["text"] = text.describe();
    }
    // `expand_by`: every document sharing that field's value with a match
    // joins it, whatever the filters, marked `via`. A reply seldom repeats
    // the words searched for: in mail game h2 (Haiku, 2026-12-12) about 8 of
    // 21 misses were a thread's answer that held none of them ("cash in" for
    // an OBA, a room notice that never says Citigroup).
    let expand_by = args["expand_by"].as_str();
    let mut expanded: std::collections::HashSet<&str> = std::collections::HashSet::new();
    if let Some(f) = expand_by {
        if !docs.iter().any(|d| field(d, f).is_some()) {
            return Err(format!(
                "`expand_by` names `{f}`, a field no document carries; `describe` lists the fields"
            ));
        }
        let key_of = |v: &Value| {
            members(v)
                .iter()
                .map(as_text)
                .filter(|s| !s.is_empty() && s != "null")
                .collect::<Vec<_>>()
        };
        // On the record's conversation field, its settings may bound a
        // conversation: a window of days around a match (a conversation
        // runs days; a subject such as "hello" spans months of strangers)
        // and a most a value may bring. On any other field, none.
        let on_conversation = cfg.conversation.as_deref() == Some(f);
        let days = cfg.conversation_days.filter(|_| on_conversation);
        let max = cfg.conversation_max.filter(|_| on_conversation);
        let day = |d: &Doc| {
            cfg.date
                .as_deref()
                .and_then(|df| field(d, df))
                .and_then(|v| v.as_str().and_then(day_number))
        };
        let mut near: std::collections::HashMap<String, Vec<Option<i64>>> =
            std::collections::HashMap::new();
        for (d, _) in &matched {
            let dd = day(d);
            for k in field(d, f).map(|v| key_of(&v)).unwrap_or_default() {
                near.entry(k).or_default().push(dd);
            }
        }
        let joins = |k: &str, dd: Option<i64>| {
            near.get(k).is_some_and(|ds| {
                ds.iter().any(|m| match (days, m, dd) {
                    (Some(n), Some(a), Some(b)) => (a - b).abs() <= n,
                    _ => true,
                })
            })
        };
        let have: std::collections::HashSet<&str> =
            matched.iter().map(|(d, _)| d.key.as_str()).collect();
        let mut joining: Vec<(&Doc, Vec<String>)> = Vec::new();
        let mut sizes: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        for d in docs {
            if have.contains(d.key.as_str()) {
                continue;
            }
            let dd = day(d);
            let ks: Vec<String> = field(d, f)
                .map(|v| key_of(&v))
                .unwrap_or_default()
                .into_iter()
                .filter(|k| joins(k, dd))
                .collect();
            if !ks.is_empty() {
                for k in &ks {
                    *sizes.entry(k.clone()).or_default() += 1;
                }
                joining.push((d, ks));
            }
        }
        let mut skipped: Vec<(String, usize)> = sizes
            .iter()
            .filter(|(_, n)| max.is_some_and(|m| **n > m))
            .map(|(k, n)| (k.clone(), *n))
            .collect();
        skipped.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        let skip: std::collections::HashSet<&str> =
            skipped.iter().map(|(k, _)| k.as_str()).collect();
        if let (Some(m), false) = (max, skipped.is_empty()) {
            scope["expand_skipped"] = json!({
                "over": m,
                "values": skipped.iter().take(5).map(|(k, n)| json!([k, n])).collect::<Vec<_>>(),
                "count": skipped.len(),
            });
        }
        if let (Some(n), Some(df)) = (days, cfg.date.as_deref()) {
            scope["expand_within_days"] = json!({ "field": df, "days": n });
        }
        for (d, ks) in joining {
            if ks.iter().any(|k| !skip.contains(k.as_str())) {
                expanded.insert(d.key.as_str());
                matched.push((d, Vec::new()));
            }
        }
        // Each shared value's documents together, in the record's order.
        let pos: std::collections::HashMap<&str, usize> = docs
            .iter()
            .enumerate()
            .map(|(i, d)| (d.key.as_str(), i))
            .collect();
        // A group stands where its first document does; a document without
        // the field stands alone at its own place.
        let first_key = |d: &Doc| {
            field(d, f)
                .map(|v| key_of(&v))
                .and_then(|k| k.into_iter().next())
        };
        let mut group_at: std::collections::HashMap<String, usize> =
            std::collections::HashMap::new();
        for (d, _) in &matched {
            if let Some(k) = first_key(d) {
                let p = pos[d.key.as_str()];
                group_at
                    .entry(k)
                    .and_modify(|g| *g = (*g).min(p))
                    .or_insert(p);
            }
        }
        let place = |d: &Doc| {
            let p = pos[d.key.as_str()];
            (
                first_key(d)
                    .and_then(|k| group_at.get(&k).copied())
                    .unwrap_or(p),
                p,
            )
        };
        matched.sort_by_key(|(d, _)| place(d));
        scope["expand_by"] = json!(f);
        scope["added_by_expand"] = json!(expanded.len());
    }
    // How many of the kept are quoted copies: a writer read "kept 17" as a
    // thread of 17 messages where there were 8 (q8fix2).
    let copies = matched
        .iter()
        .filter(|(d, _)| quoted_in(d).is_some())
        .count();
    if copies > 0 {
        scope["of_which_quoted_copies"] = json!(copies);
    }
    let mut out = json!({ "scope": scope });
    // Which values were found, in how many documents, most first: the
    // answer to "which of these does it name" before any passage is read.
    if text.values.is_some() {
        let mut found: BTreeMap<String, usize> = BTreeMap::new();
        for (_, places) in &matched {
            let mut here: Vec<&String> = places.iter().map(|p| &p.2).collect();
            here.sort();
            here.dedup();
            for t in here {
                *found.entry(t.clone()).or_default() += 1;
            }
        }
        let mut list: Vec<_> = found.into_iter().collect();
        list.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        out["terms_found"] = json!(list.iter().map(|(t, n)| json!([t, n])).collect::<Vec<_>>());
    }
    let window = usize_arg(args, "window", DEFAULT_WINDOW);
    let per_doc = usize_arg(args, "passages", DEFAULT_PASSAGES);
    let show = terms(args, "show")?;
    let listed = |d: &Doc, places: &[(usize, usize, String)]| {
        let mut r = row(d, &show);
        let mut first = usize::MAX;
        if !places.is_empty() {
            r["matches"] = json!(places.len());
            if per_doc > 0 {
                let ps = passages(d, corpus, places, window, per_doc);
                first = ps
                    .iter()
                    .filter_map(|p| p["span"][0].as_u64())
                    .min()
                    .map_or(usize::MAX, |n| n as usize);
                r["passages"] = json!(ps);
            }
        }
        // The document's own opening, unless a passage already starts in it,
        // and with `passages: 0` too: Haiku asked for no passages to save
        // room and got rows of headers alone (h3, kitchen Q2, lokay Q7).
        if let Some(l) = lead(d, corpus, cfg)
            && l["span"][1].as_u64().is_some_and(|e| (e as usize) <= first)
        {
            r["lead"] = l;
        }
        if expanded.contains(d.key.as_str()) {
            r["via"] = json!(expand_by);
        }
        // A row with no passage is cited whole: Q8 through the door (Qwen4,
        // 2026-12-10) listed trade rows with no token, cited them as
        // `[doc ...]`, and `check` found every sentence uncited.
        if r.get("passages").is_none()
            && let Some(c) = corpus
        {
            r["cite"] = json!(cite(c, &d.key, 0, d.text.chars().count()));
        }
        r
    };
    if !args["join"].is_null() {
        return join(docs, args, &matched, out, &listed);
    }
    if let Some(g) = args["group_by"].as_str() {
        // `group_values` names another field whose distinct values each group
        // lists: "who traded Alphabet, and when" is the members with their
        // trade dates; counts alone left "when" to 35 more calls (Q9,
        // 2026-12-10).
        let gv = args["group_values"].as_str();
        // `bucket` reads an ISO date as its day, week (the Monday it falls
        // in), month or year, in the group's value and in `group_values`:
        // the QUIC list's 12,221 mails by week are about 500 groups, where
        // their `sent` stamps are 12,221.
        let bucket = match args["bucket"].as_str() {
            None => None,
            Some(b @ ("day" | "week" | "month" | "year")) => Some(b),
            Some(other) => {
                return Err(format!("bucket is day, week, month or year, not `{other}`"));
            }
        };
        let text_of = |v: &Value| {
            let t = as_text(v);
            match bucket {
                Some(b) if iso_date(&t) => date_bucket(&t, b),
                _ => t,
            }
        };
        let mut groups: BTreeMap<String, (usize, usize)> = BTreeMap::new();
        let mut values: BTreeMap<String, std::collections::BTreeSet<String>> = BTreeMap::new();
        let mut missing = 0usize;
        for (d, places) in &matched {
            // A list counts its document once under each of its members.
            let mut keys: Vec<String> = field(d, g)
                .map(|v| members(&v).iter().map(text_of).collect())
                .unwrap_or_default();
            keys.sort();
            keys.dedup();
            if keys.is_empty() {
                missing += 1;
            }
            let shown: Vec<String> = gv
                .and_then(|f| field(d, f))
                .map(|x| members(&x).iter().map(text_of).collect())
                .unwrap_or_default();
            for key in keys {
                values
                    .entry(key.clone())
                    .or_default()
                    .extend(shown.iter().cloned());
                let e = groups.entry(key).or_default();
                e.0 += 1;
                e.1 += places.len();
            }
        }
        let mut list: Vec<(String, (usize, usize))> = groups.into_iter().collect();
        list.sort_by(|a, b| b.1.0.cmp(&a.1.0).then(a.0.cmp(&b.0)));
        let limit = usize_arg(args, "limit", 200);
        let offset = usize_arg(args, "offset", 0);
        out["group_by"] = json!(g);
        if let Some(b) = bucket {
            out["bucket"] = json!(b);
        }
        if let Some(f) = gv {
            out["group_values"] = json!(f);
        }
        out["distinct"] = json!(list.len());
        out["groups_without_field"] = json!(missing);
        out["groups"] = json!(
            list.iter()
                .skip(offset)
                .take(limit)
                .map(|(v, (n, m))| {
                    // [value, documents] or, when text was matched,
                    // [value, documents, matches]: an object per group cost
                    // about 30 characters, and "which companies did his spouse
                    // sell" is 493 of them (Q8, 2026-12-10).
                    let mut e = if text.is_empty() {
                        json!([v, n])
                    } else {
                        json!([v, n, m])
                    };
                    if gv.is_some() {
                        let vs: Vec<&String> = values
                            .get(v)
                            .map(|s| s.iter().collect())
                            .unwrap_or_default();
                        e.as_array_mut().unwrap().push(json!(vs));
                    }
                    e
                })
                .collect::<Vec<_>>()
        );
        let shown_to = (offset + limit).min(list.len());
        if shown_to < list.len() {
            out["groups_not_listed"] = json!(list.len() - shown_to);
            out["next_offset"] = json!(shown_to);
        }
        return Ok(out);
    }
    if args["count_only"] == true {
        // A count lists nothing, so what it matched is never seen: in desk
        // h11 a count was the only search to match 43 key emails, and the
        // listings that followed narrowed by adding words.
        if let Some(m) = conversation_map(
            &matched,
            cfg,
            usize_arg(args, "map_chars", DEFAULT_MAP_CHARS),
        ) {
            out["conversations"] = m;
        }
        note_quoted(&mut out);
        return Ok(out);
    }
    if let Some(key) = args["sort_by"].as_str() {
        let desc = args["descending"] == true;
        matched.sort_by(|a, b| {
            let o = match (field(a.0, key), field(b.0, key)) {
                (Some(x), Some(y)) => order(&x, &y),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            };
            if desc { o.reverse() } else { o }
        });
    }
    let limit = usize_arg(args, "limit", DEFAULT_LIMIT);
    let offset = usize_arg(args, "offset", 0);
    // Rows stop at `max_chars` (default 10,000), at least one listed, so a
    // page fits a small model's room and `more.next_offset` says where the
    // next one starts: Q7 through the door (Qwen4, 2026-12-10) asked for 36
    // of Chip Roy's speeches with passages, the client cut the reply
    // mid-row, and three of the six bills he opposed were never seen.
    let max_chars = usize_arg(args, "max_chars", 10_000);
    let mut used = 0usize;
    let mut rows: Vec<Value> = Vec::new();
    for (d, places) in matched.iter().skip(offset).take(limit) {
        let r = listed(d, places);
        let size = r.to_string().len();
        if !rows.is_empty() && used + size > max_chars {
            break;
        }
        used += size;
        rows.push(r);
    }
    let shown_to = offset + rows.len();
    out["rows"] = json!(rows);
    // Past the rows, each further match as one short line, to `index_chars`:
    // a model shown 18 rows of 72 matches and a `next_offset` never asked for
    // the next page. In mail game h1 (Haiku, 2026-12-12) about 10 of 23
    // misses were a fact in a match it never saw, and Qwen4 did the same
    // (g1). Listed, the line is a choice it can make: open it with `read`.
    let index_chars = usize_arg(args, "index_chars", DEFAULT_INDEX_CHARS);
    let rest = &matched[shown_to.min(matched.len())..];
    let line_of = |d: &Doc, places: &[(usize, usize, String)]| {
        let mut line = index_line(d, &show, (!text.is_empty()).then_some(places.len()));
        if let Some(l) = line.as_array_mut() {
            if let Some(f) = expand_by {
                l.push(json!(expanded.contains(d.key.as_str()).then_some(f)));
            }
        }
        line
    };
    let mut cols: Vec<&str> = ["doc", "title"]
        .into_iter()
        .chain(
            show.iter()
                .map(String::as_str)
                .filter(|f| *f != "title" && *f != "doc"),
        )
        .chain((!text.is_empty()).then_some("matches"))
        .chain(expand_by.map(|_| "via"))
        .collect();
    let mut lines: Vec<Value> = rest
        .iter()
        .map(|(d, places)| {
            let mut l = line_of(d, places);
            l.as_array_mut().unwrap().push(index_text(d, places, cfg));
            l
        })
        .collect();
    let sizes: Vec<usize> = lines.iter().map(|l| l.to_string().len()).collect();
    let mut spread: Option<Value> = None;
    let sort_by = args["sort_by"].as_str();
    let by = match sort_by {
        Some(s) => Some(s.to_string()),
        None => date_field(&matched, cfg.date.as_deref()),
    };
    if sizes.iter().sum::<usize>() > index_chars {
        // More than the budget holds: the lines are spread evenly over every
        // match past the rows, not the first that fit. In h5 (Haiku,
        // 2026-12-12) 50 of 51 sorts were oldest first and one call in 314
        // asked for a next page, so a listing that stopped at its budget hid
        // its latest matches: kitchen Q5 stopped at 2 January, the decision
        // was on the 16th. Spread, every stretch has a line, and `skipped`
        // says how many lie between it and the line above.
        let value_of = |i: usize| by.as_deref().and_then(|f| field(rest[i].0, f));
        let mut seq: Vec<usize> = (0..rest.len()).collect();
        if sort_by.is_none() && by.is_some() {
            // In the record's own order a spread says nothing of dates: it
            // is laid over the dates instead, undated documents last.
            seq.sort_by(|&a, &b| match (value_of(a), value_of(b)) {
                (Some(x), Some(y)) => order(&x, &y),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            });
        }
        let by_column = by
            .as_deref()
            .filter(|f| *f != "title" && *f != "doc" && !show.iter().any(|s| s == f));
        // Each spread line also carries `skipped` and, when `show` lacks it,
        // the spread field's value.
        let extra = |i: usize| {
            8 + by_column
                .and_then(|_| value_of(i))
                .and_then(|v| brief(&v))
                .map_or(4, |b| b.0.to_string().len() + 1)
        };
        let n = seq.len();
        let pick = |k: usize| -> Vec<usize> {
            match k {
                0 => vec![],
                1 => vec![0],
                _ => (0..k)
                    .map(|j| (j * (n - 1) + (k - 1) / 2) / (k - 1))
                    .collect(),
            }
        };
        let cost =
            |ps: &[usize]| -> usize { ps.iter().map(|&p| sizes[seq[p]] + extra(seq[p])).sum() };
        let avg = (0..n).map(|p| sizes[seq[p]] + extra(seq[p])).sum::<usize>() / n.max(1);
        let mut k = (index_chars / avg.max(1) + 1).min(n);
        while k > 0 && cost(&pick(k)) > index_chars {
            k -= 1;
        }
        let ps = pick(k);
        let mut picked: Vec<Value> = Vec::with_capacity(k);
        let mut last: Option<usize> = None;
        for &p in &ps {
            let i = seq[p];
            let mut l = std::mem::take(&mut lines[i]);
            let a = l.as_array_mut().unwrap();
            let t = a.pop().unwrap();
            if by_column.is_some() {
                a.push(
                    value_of(i)
                        .and_then(|v| brief(&v))
                        .map_or(Value::Null, |b| b.0),
                );
            }
            a.push(json!(last.map_or(p, |q| p - q - 1)));
            a.push(t);
            picked.push(l);
            last = Some(p);
        }
        let range = |p: Option<&usize>| {
            p.and_then(|&p| value_of(seq[p]))
                .and_then(|v| brief(&v))
                .map(|b| b.0)
        };
        let dated: Vec<usize> = (0..n).filter(|&p| value_of(seq[p]).is_some()).collect();
        spread = Some(json!({
            "by": by,
            "over": n,
            "from": range(dated.first()),
            "to": range(dated.last()),
            "undated": n - dated.len(),
        }));
        if let Some(f) = by_column {
            cols.push(f);
        }
        cols.push("skipped");
        lines = picked;
    }
    cols.push("text");
    let indexed = lines.len();
    if !lines.is_empty() {
        out["index"] = json!({ "columns": cols, "lines": lines });
        if let Some(s) = spread {
            out["index"]["spread"] = s;
        }
    }
    if shown_to < matched.len() {
        out["more"] = json!({ "next_offset": shown_to, "indexed": indexed, "not_listed": rest.len() - indexed });
    }
    // Matches neither listed nor indexed are mapped by conversation.
    if indexed < rest.len() {
        if let Some(m) =
            conversation_map(rest, cfg, usize_arg(args, "map_chars", DEFAULT_MAP_CHARS))
        {
            out["conversations"] = m;
        }
    }
    note_cut(&mut out);
    note_quoted(&mut out);
    Ok(out)
}

/// The conversations (the record's `conversation` field, a mail's base
/// subject) of matches a listing does not show, one line each to `budget`
/// characters: its value, how many of the matches it holds, their first and
/// last dates, and the keys of a conversation of up to MAP_KEYS. Largest first:
/// a conversation holding many matches is more likely on the subject.
///
/// Why: in desk h11 (Haiku, 16 Enron mailboxes, 2026-12-14) searches kept a
/// median of about a hundred documents and listed some 55, and 194 of the 348
/// key emails the writer never saw had been matched by a search and not shown.
/// Replayed over the recorded searches, index lines ranked by matches showed
/// no more than lines spread by date (346 and 366 of 785 against 362), while
/// these lines beside them reached 506 (scratchpad sim-submap.sh, a
/// conversation of up to 10 documents counted as shown).
fn conversation_map(
    matched: &[(&Doc, Vec<(usize, usize, String)>)],
    cfg: &Config,
    budget: usize,
) -> Option<Value> {
    let f = cfg.conversation.as_deref()?;
    if budget == 0 || matched.is_empty() {
        return None;
    }
    let by = date_field(matched, cfg.date.as_deref());
    // value -> (messages, first date, last date, keys); quoted copies apart.
    let mut groups: BTreeMap<String, (usize, String, String, Vec<&str>)> = BTreeMap::new();
    let mut copies: BTreeMap<String, usize> = BTreeMap::new();
    let mut without = 0usize;
    for (d, _) in matched {
        let v = match field(d, f).map(|v| as_text(&v)) {
            Some(v) if !v.is_empty() && v != "null" => v,
            _ => {
                without += 1;
                continue;
            }
        };
        // A quoted copy is counted beside the messages, not among them, and
        // gives the conversation no date (its date is its carrier's).
        if quoted_in(d).is_some() {
            *copies.entry(v.clone()).or_default() += 1;
            groups
                .entry(v)
                .or_insert_with(|| (0, String::new(), String::new(), Vec::new()));
            continue;
        }
        let date: String = by
            .as_deref()
            .and_then(|b| field(d, b))
            .map(|v| as_text(&v).chars().take(10).collect())
            .unwrap_or_default();
        let g = groups
            .entry(v)
            .or_insert_with(|| (0, date.clone(), date.clone(), Vec::new()));
        g.0 += 1;
        if !date.is_empty() && (g.1.is_empty() || date < g.1) {
            g.1 = date.clone();
        }
        if date > g.2 {
            g.2 = date;
        }
        if g.3.len() <= MAP_KEYS {
            g.3.push(d.key.as_str());
        }
    }
    let mut list: Vec<(String, (usize, String, String, Vec<&str>))> = groups.into_iter().collect();
    list.sort_by(|a, b| {
        b.1.0
            .cmp(&a.1.0)
            .then(b.1.2.cmp(&a.1.2))
            .then(a.0.cmp(&b.0))
    });
    let total = list.len();
    let mut used = 0usize;
    let mut lines: Vec<Value> = Vec::new();
    for (v, (n, first, last, keys)) in list {
        let shown: String = v.chars().take(ROW_CHARS).collect();
        let keys = if n <= MAP_KEYS {
            json!(keys)
        } else {
            Value::Null
        };
        let c = copies.get(&v).copied().unwrap_or(0);
        let line = json!([shown, n, first, last, keys, c]);
        let size = line.to_string().len() + 1;
        if used + size > budget {
            continue;
        }
        used += size;
        lines.push(line);
    }
    if lines.is_empty() {
        return None;
    }
    Some(json!({
        "by": f,
        "columns": [f, "messages", "first", "last", "docs", "quoted_copies"],
        "lines": lines.len(),
        "of": total,
        "without": without,
        "list": lines,
    }))
}

/// The field a spread of index lines is laid over when the listing is not
/// sorted: the record's `date` setting, else the first field of the first
/// match that holds an ISO date.
fn date_field(
    matched: &[(&Doc, Vec<(usize, usize, String)>)],
    date: Option<&str>,
) -> Option<String> {
    if let Some(d) = date {
        return Some(d.to_string());
    }
    matched
        .first()?
        .0
        .fields
        .iter()
        .find(|(_, v)| v.as_str().is_some_and(iso_date))
        .map(|(k, _)| k.clone())
}

/// An ISO date's day number (days since 1970-01-01), from its first ten
/// characters.
pub(crate) fn day_number(s: &str) -> Option<i64> {
    if !iso_date(s) {
        return None;
    }
    let y: i64 = s[0..4].parse().ok()?;
    let m: i64 = s[5..7].parse().ok()?;
    let d: i64 = s[8..10].parse().ok()?;
    // Howard Hinnant's days_from_civil.
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

/// One match past the listed rows, as an `index` line: its key, its title,
/// each field `show` names (shortened), and its match count when text was
/// asked (0 for a document `expand_by` brought). No passage: `read` opens it.
fn index_line(d: &Doc, show: &[String], matches: Option<usize>) -> Value {
    let title = match (quoted_in(d), &d.title) {
        (Some(_), Some(t)) => json!(format!("{QUOTED_MARK}{t}")),
        (Some(_), None) => json!(QUOTED_MARK.trim_end()),
        (None, t) => json!(t),
    };
    let mut line = vec![json!(d.key), title];
    for f in show.iter().filter(|f| *f != "title" && *f != "doc") {
        // A field that only repeats the title (a mail's subject) is left
        // null: 50 characters a line, 40 lines a listing.
        let v = field(d, f)
            .and_then(|v| brief(&v))
            .map_or(Value::Null, |b| b.0);
        let v = if borrowed_date(d) && v.as_str().is_some_and(a_date) {
            Value::Null
        } else {
            v
        };
        line.push(if d.title.as_ref().is_some_and(|t| v == json!(t)) {
            Value::Null
        } else {
            v
        });
    }
    if let Some(n) = matches {
        line.push(json!(n));
    }
    Value::Array(line)
}

/// An index line's last column: the document's own opening, cut to
/// `INDEX_TEXT_CHARS` and ending in … when cut. A title alone was not
/// enough for Haiku to open the line: in h3 about 7 of 22 misses were an
/// answer named only by key and title (kitchen Q2, Q5; lokay Q3, Q7).
///
/// When the document's own words hold a match past what the opening shows,
/// the line shows the words around that match instead, between … marks: in
/// h4 kitchen Q6 the "turned EnronOnline off" email matched below its
/// opening and was listed with words that did not say why.
fn index_text(d: &Doc, places: &[(usize, usize, String)], cfg: &Config) -> Value {
    let width = index_text_chars(cfg);
    let chars: Vec<char> = d.text.chars().collect();
    let (start, own_end) = own_span(d, chars.len(), cfg);
    let flat = |a: usize, b: usize| -> String {
        let s: String = chars[a..b].iter().collect();
        s.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    let shown_to = (start + width).min(own_end);
    let in_opening = places.iter().any(|p| p.0 >= start && p.1 <= shown_to);
    let below = places.iter().find(|p| p.0 >= shown_to && p.1 <= own_end);
    if let (false, Some(p)) = (in_opening, below) {
        let a = p.0.saturating_sub(60).max(start);
        let b = (a + width).min(own_end);
        let tail = if b < own_end { "…" } else { "" };
        return json!(format!("…{}{tail}", flat(a, b)));
    }
    let Some(l) = lead(d, None, cfg) else {
        return Value::Null;
    };
    let t = l["text"].as_str().unwrap_or("");
    let flat: String = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() > width {
        let head: String = flat.chars().take(width).collect();
        json!(format!("{head}…"))
    } else {
        json!(flat)
    }
}

/// A `where`, refused when it names a field no document carries: that
/// filter keeps nothing, and its empty answer would read as an absence
/// (Qwen4 put `text_any` inside `where` and was told 0 kept, 2026-12-10).
fn conditions_of(docs: &[Doc], v: &Value) -> Result<Map<String, Value>, String> {
    let m = match v {
        Value::Null => return Ok(Map::new()),
        Value::Object(m) => m.clone(),
        _ => return Err("`where` takes an object of field conditions".into()),
    };
    for name in m.keys() {
        let known = matches!(name.as_str(), "doc" | "source" | "title")
            || docs.iter().any(|d| d.fields.contains_key(name));
        if !known {
            let hint = if name.starts_with("text_") {
                format!(" (`{name}` is an argument of its own, beside `where`, not a field)")
            } else {
                String::new()
            };
            return Err(format!(
                "no document carries a field `{name}`{hint}; `describe: true` lists the fields"
            ));
        }
    }
    Ok(m)
}

/// The `where` values (bare, `eq` or `in`) that no document's field holds,
/// each with the field's nearest values. Q5 through the door (Qwen4,
/// 2026-12-10) asked for industry "Crude Petroleum and Natural Gas"; the
/// record writes "Crude Petroleum & Natural Gas", and the empty result read
/// as "no member traded oil". An empty result over a value the record never
/// holds is named, with what it does hold.
fn values_in_no_document(docs: &[Doc], conditions: &Map<String, Value>) -> Value {
    fn norm(s: &str) -> String {
        s.to_lowercase()
            .replace('&', " and ")
            .chars()
            .map(|c| if c.is_alphanumeric() { c } else { ' ' })
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    }
    let mut out = Map::new();
    for (name, want) in conditions {
        let wanted: Vec<&Value> = match want {
            Value::String(_) => vec![want],
            Value::Object(ops) => {
                let mut w: Vec<&Value> = ops.get("eq").into_iter().collect();
                if let Some(Value::Array(a)) = ops.get("in") {
                    w.extend(a.iter());
                }
                w
            }
            _ => Vec::new(),
        };
        let wanted: Vec<&Value> = wanted
            .into_iter()
            .filter(|v| v.is_string() && as_number(v).is_none())
            .collect();
        if wanted.is_empty() {
            continue;
        }
        let mut held: BTreeMap<String, usize> = BTreeMap::new();
        for d in docs {
            if let Some(h) = field(d, name) {
                for m in members(&h) {
                    *held.entry(as_text(&m)).or_default() += 1;
                }
            }
        }
        for w in wanted {
            if held.keys().any(|h| same(&json!(h), w)) {
                continue;
            }
            let nw = norm(&as_text(w));
            let words: Vec<&str> = nw.split(' ').filter(|x| x.len() > 2).collect();
            let mut near: Vec<(usize, usize, &String)> = held
                .iter()
                .filter_map(|(h, n)| {
                    let nh = norm(h);
                    let score = if nh == nw {
                        100
                    } else if nh.contains(&nw) || nw.contains(&nh) {
                        50
                    } else {
                        words
                            .iter()
                            .filter(|x| nh.split(' ').any(|y| y == **x))
                            .count()
                    };
                    (score > 0).then_some((score, *n, h))
                })
                .collect();
            near.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
            let entry = out.entry(name.clone()).or_insert_with(|| json!([]));
            entry.as_array_mut().unwrap().push(json!({
                "value": w,
                "nearest": near.iter().take(5).map(|(_, n, h)| json!([h, n])).collect::<Vec<_>>(),
            }));
        }
    }
    Value::Object(out)
}

/// `documents` with `join`: the documents kept, grouped by the `join.on`
/// field, beside the documents another filter (`join.where`, `join.text_*`)
/// keeps with the same value of that field. Only values both sides hold are
/// listed (run 1's Q5: a member's critical speech beside the same member's
/// trades, about 70 calls by hand). Per value: the kept documents (at most
/// `per_value`, with passages) and the other side's count, its groups by
/// `join.group_by` or its documents. The scope says how many values each
/// side holds and how many both do, so a short list is read as a short list.
fn join(
    docs: &[Doc],
    args: &Value,
    matched: &[(&Doc, Vec<(usize, usize, String)>)],
    mut out: Value,
    listed: &dyn Fn(&Doc, &[(usize, usize, String)]) -> Value,
) -> Result<Value, String> {
    let j = &args["join"];
    let on = j["on"]
        .as_str()
        .ok_or("`join` needs `on`: the field both sides share (as `member_id`)")?;
    let conditions = conditions_of(docs, &j["where"])?;
    let text = TextQuery::parse(docs, j)?;
    let mut other: BTreeMap<String, Vec<(&Doc, Vec<(usize, usize, String)>)>> = BTreeMap::new();
    let mut other_kept = 0usize;
    for d in docs {
        if !kept(d, &conditions)? {
            continue;
        }
        if let Some(places) = text.matches(d) {
            other_kept += 1;
            // A list joins its document under each of its members.
            let mut keys: Vec<String> = field(d, on)
                .map(|v| members(&v).iter().map(as_text).collect())
                .unwrap_or_default();
            keys.sort();
            keys.dedup();
            for k in keys {
                other.entry(k).or_default().push((d, places.clone()));
            }
        }
    }
    let mut mine: Vec<(String, Vec<&(&Doc, Vec<(usize, usize, String)>)>)> = Vec::new();
    let mut without = 0usize;
    for m in matched {
        let mut keys: Vec<String> = field(m.0, on)
            .map(|v| members(&v).iter().map(as_text).collect())
            .unwrap_or_default();
        keys.sort();
        keys.dedup();
        if keys.is_empty() {
            without += 1;
        }
        for v in keys {
            match mine.iter_mut().find(|(k, _)| *k == v) {
                Some((_, list)) => list.push(m),
                None => mine.push((v, vec![m])),
            }
        }
    }
    let mine_values = mine.len();
    let mut both: Vec<_> = mine
        .into_iter()
        .filter(|(v, _)| other.contains_key(v))
        .collect();
    both.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then(a.0.cmp(&b.0)));
    let mut jscope = json!({
        "on": on,
        "values_kept_here": mine_values,
        "kept_here_without_the_field": without,
        "other_side_kept": other_kept,
        "values_on_the_other_side": other.len(),
        "values_on_both": both.len(),
        "other_where": conditions,
    });
    let absent = values_in_no_document(docs, &conditions);
    if absent.as_object().is_some_and(|m| !m.is_empty()) {
        jscope["other_values_in_no_document"] = absent;
    }
    if !text.is_empty() {
        jscope["other_text"] = text.describe();
    }
    out["scope"]["join"] = jscope;
    let limit = usize_arg(args, "limit", DEFAULT_LIMIT);
    let offset = usize_arg(args, "offset", 0);
    let per_value = usize_arg(args, "per_value", 5);
    let show = terms(j, "show")?;
    let values: Vec<Value> = both
        .iter()
        .skip(offset)
        .take(limit)
        .map(|(v, here)| {
            let there = &other[v];
            let mut side = json!({ "documents": there.len() });
            match j["group_by"].as_str() {
                Some(g) => {
                    let mut groups: BTreeMap<String, usize> = BTreeMap::new();
                    for (d, _) in there {
                        if let Some(x) = field(d, g) {
                            let mut ms: Vec<String> = members(&x).iter().map(as_text).collect();
                            ms.sort();
                            ms.dedup();
                            for m in ms {
                                *groups.entry(m).or_default() += 1;
                            }
                        }
                    }
                    let mut list: Vec<_> = groups.into_iter().collect();
                    list.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
                    side["group_by"] = json!(g);
                    // Value to count, most first: as `[value, count]` pairs; an object per group cost a
                    // reader about 50 characters each, and one member traded
                    // 171 industries (Q5, 2026-12-10).
                    side["groups"] =
                        json!(list.iter().map(|(x, n)| json!([x, n])).collect::<Vec<_>>());
                }
                None => {
                    side["rows"] = json!(
                        there
                            .iter()
                            .take(per_value)
                            .map(|(d, _)| row(d, &show))
                            .collect::<Vec<_>>()
                    );
                }
            }
            // The shared value names whose documents these are, so a row
            // carries only its key, title and passages unless `show` asks for
            // fields: every speech's dozen fields and its URL, per value,
            // filled a 32k-token model's room (2026-12-10, Qwen4 on Q5).
            let lean = args["show"].is_null();
            let rows: Vec<Value> = here
                .iter()
                .take(per_value)
                .map(|(d, p)| {
                    let mut r = listed(d, p);
                    if lean && let Some(o) = r.as_object_mut() {
                        o.remove("fields");
                        o.remove("source");
                        o.remove("chars");
                        o.remove("cut");
                        o.remove("lead");
                    }
                    r
                })
                .collect();
            let mut entry = json!({
                "value": v,
                "documents": here.len(),
                "rows": rows,
                "other": side,
            });
            // An id names nobody to a reader: `join.label` (as common_name)
            // gives the value a name, from the first document holding it.
            if let Some(l) = j["label"].as_str() {
                entry["label"] = json!(here.first().and_then(|(d, _)| field(d, l)));
            }
            entry
        })
        .collect();
    let shown_to = offset + values.len();
    out["joined"] = json!(values);
    if shown_to < both.len() {
        out["more"] = json!({ "not_listed": both.len() - shown_to, "next_offset": shown_to });
    }
    note_cut(&mut out);
    Ok(out)
}

/// `read`: one or more documents' text, whole (from `from`, up to
/// `max_chars`) or, with `around`, only the passages around those phrases.
pub fn read(docs: &[Doc], args: &Value) -> Result<Value, String> {
    let ids = terms(args, "doc")?;
    if ids.is_empty() {
        return Err("`read` needs a `doc` (or a list of them), as `documents` lists them".into());
    }
    let corpus = args["corpus"].as_str();
    let around = terms(args, "around")?;
    let from = usize_arg(args, "from", 0);
    let max = usize_arg(args, "max_chars", DEFAULT_READ_CHARS);
    let window = usize_arg(args, "window", DEFAULT_WINDOW);
    let mut out = Vec::new();
    for id in &ids {
        // The whole key, or a prefix of at least 12 characters that only one
        // document's key starts with.
        let found: Vec<&Doc> = if id.len() >= 12 {
            docs.iter()
                .filter(|d| d.key.starts_with(id.as_str()))
                .collect()
        } else {
            docs.iter().filter(|d| &d.key == id).collect()
        };
        // Copies of one email filed in two folders share a key, the key
        // `documents` lists for both: the whole key opens the first copy and
        // says how many there are (in h7-team 12 of 35 lokay emails a
        // screener kept came back unopened as "2 documents' keys start with
        // this").
        let copies = found.len();
        let d = match found.as_slice() {
            [d] => *d,
            [d, ..] if found.iter().all(|f| &f.key == id) => *d,
            [] => {
                out.push(json!({ "doc": id, "absent": "no document of this record has this key (a `doc` from `documents`, or 12 or more of its first characters)" }));
                continue;
            }
            many => {
                out.push(json!({ "doc": id, "absent": format!("{} documents' keys start with this; give more of the key", many.len()) }));
                continue;
            }
        };
        // An opened document gives every field whole: a listing shortens
        // them so many rows fit, but the reader opened this one to see it,
        // and a mail's To shown as its first 5 of 40 hid who the 19 Oct
        // Market Wrap went to (Causholli Q1, 2026-12-13).
        let mut r = row(d, &[]);
        r["fields"] = Value::Object(
            d.fields
                .iter()
                .filter(|(_, v)| brief(v).is_some())
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        );
        if let Some(f) = r["fields"].as_object_mut() {
            drop_borrowed_dates(d, f);
        }
        if let Some(o) = r.as_object_mut() {
            o.remove("cut");
        }
        if copies > 1 {
            r["copies"] = json!(copies);
        }
        if around.is_empty() {
            let chars: Vec<char> = d.text.chars().collect();
            let s = from.min(chars.len());
            let e = (s + max).min(chars.len());
            r["span"] = json!([s, e]);
            r["text"] = json!(chars[s..e].iter().collect::<String>());
            if let (Some(c), true) = (corpus, s < e) {
                r["cite"] = json!(cite(c, &d.key, s, e));
            }
            if e < chars.len() {
                r["more_from"] = json!(e);
            }
        } else {
            let mut places = Vec::new();
            for t in &around {
                places.extend(
                    find_term(&d.text, t)
                        .into_iter()
                        .map(|(a, b)| (a, b, t.clone())),
                );
            }
            places.sort();
            r["matches"] = json!(places.len());
            r["passages"] = json!(passages(d, corpus, &places, window, usize::MAX));
        }
        out.push(r);
    }
    let mut out = json!({ "documents": out });
    note_cut(&mut out);
    note_quoted(&mut out);
    Ok(out)
}

/// The parts of a result that are lists a client can be spared the end of:
/// the rows, the index lines, the conversation lines, a read's documents.
const FIT_PARTS: [(&str, &str, &str); 4] = [
    ("rows", "", "rows"),
    ("index", "lines", "index_lines"),
    ("conversations", "list", "conversation_lines"),
    ("documents", "", "documents"),
];

/// Fit a result to `budget` characters of JSON, the most a client will hand
/// its model: the longest of its lists loses its last item until the whole
/// fits, and `fitted` says how many each lost (a read names the documents it
/// did not open; a listing's `more.next_offset` moves back by the rows).
///
/// Why: Claude Code sets aside a tool result past about 50 KB and shows its
/// model a 2 KB preview, and the searcher has no tool to open the rest. The
/// searcher asks for big pages itself (`max_chars` 20,000 or 30,000 in 65 of
/// 255 desk calls, 2026-12-14); in h14 Q16 one such result (52.7 KB: rows
/// 27.4, index 15.8, conversations 8.1) hid the 2 Aug Skilling call.
pub fn fit(out: &mut Value, budget: usize) {
    let size = |v: &Value| v.to_string().len();
    if size(out) <= budget {
        return;
    }
    let mut dropped = [0usize; FIT_PARTS.len()];
    let mut not_opened: Vec<Value> = Vec::new();
    let note = |dropped: &[usize], not_opened: &[Value]| {
        let mut lost = serde_json::Map::new();
        for (i, n) in dropped.iter().enumerate().filter(|(_, n)| **n > 0) {
            lost.insert(FIT_PARTS[i].2.to_string(), json!(n));
        }
        let mut note = json!({
            "budget": budget,
            "dropped": lost,
            "why": "the reply was cut from the end to fit what the client shows: ask for less (`max_chars`, `index_chars`, `map_chars`, fewer documents), narrow the search, or page from `more.next_offset`",
        });
        if !not_opened.is_empty() {
            note["not_opened"] = json!(not_opened);
        }
        note
    };
    // The note counts too ("fitted": and a comma, 11 characters).
    while size(out) + size(&note(&dropped, &not_opened)) + 11 > budget {
        let part = |out: &Value, i: usize| -> Option<usize> {
            let (a, b, _) = FIT_PARTS[i];
            let v = if b.is_empty() { &out[a] } else { &out[a][b] };
            v.as_array().filter(|l| !l.is_empty()).map(|_| size(v))
        };
        let Some(i) = (0..FIT_PARTS.len())
            .filter_map(|i| part(out, i).map(|s| (i, s)))
            .max_by_key(|&(_, s)| s)
            .map(|(i, _)| i)
        else {
            break;
        };
        let (a, b, _) = FIT_PARTS[i];
        let list = if b.is_empty() {
            &mut out[a]
        } else {
            &mut out[a][b]
        };
        let last = list.as_array_mut().and_then(Vec::pop);
        if a == "documents" {
            if let Some(d) = last.as_ref().and_then(|d| d.get("doc")) {
                not_opened.push(d.clone());
            }
        }
        dropped[i] += 1;
    }
    if dropped[0] > 0 {
        if let Some(n) = out["more"]["next_offset"].as_u64() {
            out["more"]["next_offset"] = json!(n.saturating_sub(dropped[0] as u64));
        } else if let Some(n) = out["next_offset"].as_u64() {
            out["next_offset"] = json!(n.saturating_sub(dropped[0] as u64));
        }
    }
    if dropped[2] > 0 {
        if let Some(n) = out["conversations"]["list"].as_array().map(Vec::len) {
            out["conversations"]["lines"] = json!(n);
        }
    }
    out["fitted"] = note(&dropped, &not_opened);
}

/// A short line saying what a result searched, for the text part of a reply.
pub fn summary(out: &Value) -> String {
    let s = &out["scope"];
    let mut line = format!(
        "{} documents in the record; {} kept by the field filter",
        s["documents_in_record"], s["kept_by_where"]
    );
    if s["kept_by_text"].is_number() {
        line.push_str(&format!("; {} matched the text", s["kept_by_text"]));
    }
    if let Some(n) = s["added_by_expand"].as_u64() {
        line.push_str(&format!(
            "; {n} more share their `{}`",
            s["expand_by"].as_str().unwrap_or("?")
        ));
    }
    if let Some(n) = out["distinct"].as_u64() {
        line.push_str(&format!(
            "; {n} distinct values of `{}`",
            out["group_by"].as_str().unwrap_or("?")
        ));
    }
    if let Some(r) = out["rows"].as_array() {
        line.push_str(&format!("; {} listed", r.len()));
    }
    let spread = &out["index"]["spread"];
    if let Some(n) = out["index"]["lines"].as_array().map(Vec::len) {
        if spread.is_null() {
            line.push_str(&format!("; {n} more as index lines"));
        } else {
            let over = &spread["over"];
            let skipped = out["more"]["not_listed"].as_u64().unwrap_or(0);
            match spread["by"].as_str() {
                Some(f) => {
                    let span = match (spread["from"].as_str(), spread["to"].as_str()) {
                        (Some(lo), Some(hi)) => format!(" from {lo} to {hi}"),
                        _ => String::new(),
                    };
                    line.push_str(&format!(
                        "; {n} more as index lines spread evenly by `{f}` over all {over} past the rows{span}, {skipped} between them not shown (a line's `skipped` counts those just above it): to see a stretch in full, narrow `where` by `{f}` to it"
                    ));
                }
                None => line.push_str(&format!(
                    "; {n} more as index lines spread evenly over all {over} past the rows, {skipped} between them not shown (a line's `skipped` counts those just above it): narrow `where` to see them in full"
                )),
            }
        }
    } else if let Some(n) = out["more"]["not_listed"].as_u64().filter(|n| *n > 0) {
        line.push_str(&format!("; {n} not shown (`more.next_offset` pages them)"));
    }
    if let Some(n) = out["scope"]["expand_skipped"]["count"].as_u64() {
        line.push_str(&format!(
            "; {n} value(s) shared by over {} documents not expanded",
            out["scope"]["expand_skipped"]["over"]
        ));
    }
    line.push('.');
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(id: &str, fields: Value, text: &str) -> Doc {
        Doc {
            key: id.into(),
            source: "one-page".into(),
            title: Some(format!("t {id}")),
            fields: fields.as_object().cloned().unwrap(),
            text: text.into(),
        }
    }

    fn fixture() -> Vec<Doc> {
        vec![
            doc(
                "t1",
                json!({"kind":"trade","member":"Khanna","amount_low":"1000001","ticker":"NVDA"}),
                "a purchase",
            ),
            doc(
                "t2",
                json!({"kind":"trade","member":"Khanna","amount_low":"15001","ticker":"GOOGL"}),
                "a sale",
            ),
            doc(
                "t3",
                json!({"kind":"trade","member":"Pelosi","amount_low":"5000001","ticker":"NVDA"}),
                "a purchase",
            ),
            doc(
                "s1",
                json!({"kind":"speech","member":"Pelosi","date":"2025-03-01"}),
                "They would cut Medicaid. Medicaid expansion saved lives.",
            ),
            doc(
                "s2",
                json!({"kind":"speech","member":"Pelosi","date":"2025-05-01"}),
                "The SNAP program; a snapshot of hunger.",
            ),
        ]
    }

    #[test]
    fn a_numeric_floor_keeps_the_open_band() {
        // The v5 query missed the "Over $1,000,000" band by filtering its
        // absent upper bound; the lower bound, compared as a number, keeps it.
        let out = documents(
            &fixture(),
            &json!({"where":{"kind":"trade","amount_low":{"gt":1000000}}}),
        )
        .unwrap();
        let ids: Vec<&str> = out["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["doc"].as_str().unwrap())
            .collect();
        assert_eq!(ids, ["t1", "t3"]);
        assert_eq!(out["scope"]["kept_by_where"], 2);
    }

    #[test]
    fn grouping_counts_by_value_most_first() {
        let out = documents(
            &fixture(),
            &json!({"where":{"kind":"trade"},"group_by":"member"}),
        )
        .unwrap();
        assert_eq!(out["groups"][0], json!(["Khanna", 2]));
        assert_eq!(out["distinct"], 2);
        let page = documents(
            &fixture(),
            &json!({"where":{"kind":"trade"},"group_by":"member","limit":1,"offset":1}),
        )
        .unwrap();
        assert_eq!(
            page["groups"],
            json!([["Pelosi", 1]]),
            "offset pages the groups"
        );
        assert!(page["next_offset"].is_null());
        let dated = documents(
            &fixture(),
            &json!({"where":{"kind":"speech"},"group_by":"member","group_values":"date"}),
        )
        .unwrap();
        assert_eq!(
            dated["groups"],
            json!([["Pelosi", 2, ["2025-03-01", "2025-05-01"]]])
        );
    }

    #[test]
    fn grouping_by_a_date_bucket_counts_each_day_week_month_or_year() {
        let weeks = documents(&fixture(), &json!({"group_by":"date","bucket":"week"})).unwrap();
        assert_eq!(
            weeks["groups"],
            json!([["2025-02-24", 1], ["2025-04-28", 1]]),
            "each week is named by its Monday"
        );
        assert_eq!(weeks["bucket"], "week");
        let months = documents(
            &fixture(),
            &json!({"where":{"kind":"speech"},"group_by":"member","group_values":"date","bucket":"month"}),
        )
        .unwrap();
        assert_eq!(
            months["groups"],
            json!([["Pelosi", 2, ["2025-03", "2025-05"]]])
        );
        let years = documents(&fixture(), &json!({"group_by":"date","bucket":"year"})).unwrap();
        assert_eq!(years["groups"], json!([["2025", 2]]));
        assert_eq!(date_bucket("2025-06-15T10:00:00Z", "week"), "2025-06-09");
        assert_eq!(date_bucket("2025-06-15T10:00:00Z", "day"), "2025-06-15");
        let refused = documents(&fixture(), &json!({"group_by":"date","bucket":"decade"}));
        assert!(refused.unwrap_err().contains("day, week, month or year"));
    }

    #[test]
    fn text_matches_whole_words_only_and_says_its_scope() {
        let out = documents(
            &fixture(),
            &json!({"where":{"member":"Pelosi","kind":"speech"},"text_any":["snap"]}),
        )
        .unwrap();
        let rows = out["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 1);
        // "snapshot" is not a match for "SNAP".
        assert_eq!(rows[0]["matches"], 1);
        assert_eq!(out["scope"]["kept_by_where"], 2);
        assert_eq!(out["scope"]["kept_by_text"], 1);
        let none = documents(
            &fixture(),
            &json!({"where":{"member":"Pelosi"},"text_any":"drug prices"}),
        )
        .unwrap();
        assert_eq!(none["scope"]["kept_by_text"], 0);
        assert_eq!(none["rows"], json!([]));
    }

    #[test]
    fn passages_merge_and_carry_offsets_into_the_text() {
        let out = documents(
            &fixture(),
            &json!({"where":{"doc":"s1"},"text_any":"medicaid","window":5}),
        )
        .unwrap();
        let p = &out["rows"][0]["passages"];
        assert_eq!(out["rows"][0]["matches"], 2);
        let text: Vec<char> = fixture()[3].text.chars().collect();
        for passage in p.as_array().unwrap() {
            let (s, e) = (
                passage["span"][0].as_u64().unwrap() as usize,
                passage["span"][1].as_u64().unwrap() as usize,
            );
            assert_eq!(
                passage["text"].as_str().unwrap(),
                text[s..e].iter().collect::<String>()
            );
        }
    }

    #[test]
    fn a_where_value_no_document_holds_is_named_with_the_nearest() {
        let mut docs = fixture();
        docs.push(doc(
            "t4",
            json!({"kind":"trade","member":"Hill","industry":"Crude Petroleum & Natural Gas"}),
            "a sale",
        ));
        let out = documents(
            &docs,
            &json!({"where":{"industry":"Crude Petroleum and Natural Gas"},"count_only":true}),
        )
        .unwrap();
        assert_eq!(out["scope"]["kept_by_where"], 0);
        assert_eq!(
            out["scope"]["values_in_no_document"]["industry"][0]["nearest"][0],
            json!(["Crude Petroleum & Natural Gas", 1])
        );
        // A listed row with no passage carries a token for its whole text.
        let rows = documents(&docs, &json!({"corpus":"c","where":{"ticker":"GOOGL"}})).unwrap();
        assert_eq!(rows["rows"][0]["cite"], json!("[cite:c:text:t2:0-6]"));
        // A value the record holds is not named.
        let held = documents(
            &docs,
            &json!({"where":{"member":"khanna"},"count_only":true}),
        )
        .unwrap();
        assert!(held["scope"]["values_in_no_document"].is_null());
    }

    #[test]
    fn rows_stop_at_the_character_budget_and_say_where_the_next_page_starts() {
        let all = documents(&fixture(), &json!({"where":{"kind":"trade"}})).unwrap();
        assert_eq!(all["rows"].as_array().unwrap().len(), 3);
        let one = documents(
            &fixture(),
            &json!({"where":{"kind":"trade"},"max_chars":10}),
        )
        .unwrap();
        assert_eq!(
            one["rows"].as_array().unwrap().len(),
            1,
            "at least one row, then the budget"
        );
        assert_eq!(one["more"]["next_offset"], 1);
        // The two past the budget are index lines, not left unseen.
        assert_eq!(one["more"]["indexed"], 2);
        assert_eq!(one["more"]["not_listed"], 0);
    }

    #[test]
    fn matches_past_the_rows_are_listed_as_index_lines_to_their_own_budget() {
        let docs: Vec<Doc> = (0..30)
            .map(|i| {
                doc(
                    &format!("d{i:02}"),
                    json!({"date": format!("2001-10-{:02}", i + 1)}),
                    "the pulp weekly meeting",
                )
            })
            .collect();
        let out = documents(
            &docs,
            &json!({"text_any":["pulp"],"show":["date"],"limit":5}),
        )
        .unwrap();
        assert_eq!(out["rows"].as_array().unwrap().len(), 5);
        assert_eq!(
            out["index"]["columns"],
            json!(["doc", "title", "date", "matches", "text"])
        );
        let lines = out["index"]["lines"].as_array().unwrap();
        assert_eq!(lines.len(), 25, "every match past the rows");
        assert_eq!(
            lines[24],
            json!(["d29", "t d29", "2001-10-30", 1, "the pulp weekly meeting"]),
            "each line carries its own words"
        );
        // A shown field that only repeats the title is left null.
        let dup = documents(
            &docs,
            &json!({"text_any":["pulp"],"show":["title","date"],"limit":5}),
        )
        .unwrap();
        assert_eq!(
            dup["index"]["columns"],
            json!(["doc", "title", "date", "matches", "text"])
        );
        let long = vec![doc("x", json!({"subject": "t x"}), &"word ".repeat(100))];
        let cut_text = documents(&long, &json!({"show":["subject"],"limit":0})).unwrap();
        let line = &cut_text["index"]["lines"][0];
        assert!(line[2].is_null(), "the subject repeats the title");
        let t = line[3].as_str().unwrap();
        assert!(t.ends_with('…') && t.chars().count() == INDEX_TEXT_CHARS + 1);
        assert_eq!(out["more"]["not_listed"], 0);
        assert!(out["more"]["next_index_offset"].is_null());
        // A small index budget spreads the lines over the rest.
        let cut = documents(
            &docs,
            &json!({"text_any":["pulp"],"show":["date"],"limit":5,"index_chars":200}),
        )
        .unwrap();
        let n = cut["index"]["lines"].as_array().unwrap().len();
        assert!(n > 0 && n < 25);
        assert_eq!(cut["more"]["not_listed"], 25 - n);
        assert!(summary(&cut).contains("more as index lines spread evenly"));
    }

    #[test]
    fn expand_by_brings_each_matchs_group_whatever_the_filters() {
        let docs = vec![
            doc(
                "a1",
                json!({"thread": "T", "from": "karen"}),
                "was the budget approved?",
            ),
            doc(
                "b1",
                json!({"thread": "U", "from": "karen"}),
                "the budget for 2002",
            ),
            doc(
                "a2",
                json!({"thread": "T", "from": "monika"}),
                "no: EIM is not approving classes",
            ),
            doc("c1", json!({"from": "dave"}), "lunch"),
        ];
        let out = documents(
            &docs,
            &json!({"where":{"from":"karen"},"text_any":["budget"],"expand_by":"thread"}),
        )
        .unwrap();
        let ids: Vec<&str> = out["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["doc"].as_str().unwrap())
            .collect();
        assert_eq!(
            ids,
            ["a1", "a2", "b1"],
            "the reply joins its thread, past the sender filter and the words"
        );
        assert_eq!(out["rows"][1]["via"], "thread");
        assert!(out["rows"][0].get("via").is_none());
        assert_eq!(out["scope"]["added_by_expand"], 1);
        assert!(summary(&out).contains("1 more share their `thread`"));
        // Past the rows, an index line says which came by the expansion.
        let lines = documents(
            &docs,
            &json!({"where":{"from":"karen"},"text_any":["budget"],"expand_by":"thread","limit":1}),
        )
        .unwrap();
        assert_eq!(
            lines["index"]["columns"],
            json!(["doc", "title", "matches", "via", "text"])
        );
        assert_eq!(
            lines["index"]["lines"][0],
            json!([
                "a2",
                "t a2",
                0,
                "thread",
                "no: EIM is not approving classes"
            ])
        );
        assert_eq!(
            lines["index"]["lines"][1],
            json!(["b1", "t b1", 1, null, "the budget for 2002"])
        );
        assert!(documents(&docs, &json!({"text_any":["budget"],"expand_by":"nope"})).is_err());
    }

    #[test]
    fn a_row_carries_its_own_opening_above_the_quoted_part() {
        let text =
            "From: x\n\nRuling: no budget.\n\n-----Original-----\nUnderstanding Options class";
        let d = doc(
            "r1",
            json!({"body_start": 9, "segments": [{"start": 29, "end": 75, "kind": "reply"}]}),
            text,
        );
        let quoting = Config {
            own_text_from: Some("body_start".into()),
            quoted_spans: Some("segments".into()),
            ..Config::default()
        };
        let out = documents_with(
            std::slice::from_ref(&d),
            &json!({"corpus":"c","text_any":["Understanding"],"window":5}),
            &quoting,
        )
        .unwrap();
        let lead = &out["rows"][0]["lead"];
        assert_eq!(lead["text"], "Ruling: no budget.");
        assert_eq!(lead["span"], json!([9, 29]));
        assert_eq!(lead["cite"], "[cite:c:text:r1:9-29]");
        // A passage that starts in the opening already shows it.
        let near = documents_with(
            std::slice::from_ref(&d),
            &json!({"corpus":"c","text_any":["Ruling"]}),
            &quoting,
        )
        .unwrap();
        assert!(near["rows"][0].get("lead").is_none());
        // With no passages asked for, the row still carries its own words.
        let bare = documents_with(
            std::slice::from_ref(&d),
            &json!({"text_any":["Understanding"],"passages":0}),
            &quoting,
        )
        .unwrap();
        assert_eq!(bare["rows"][0]["lead"]["text"], "Ruling: no budget.");
        // With no settings the text is plain: its opening is its start, and
        // with no passages it is the whole of this short text.
        let plain = documents(
            std::slice::from_ref(&d),
            &json!({"text_any":["Understanding"],"passages":0}),
        )
        .unwrap();
        assert_eq!(
            plain["rows"][0]["lead"]["span"],
            json!([0, text.chars().count()])
        );
    }

    #[test]
    fn a_quoted_copy_is_marked_and_not_counted_as_a_message() {
        // A thread of two messages, the second quoting the first: the quote
        // is a document of its own (the email extractor's embedded copy).
        let docs = vec![
            doc(
                "m1",
                json!({"subject": "call", "sent": "2019-08-16T10:00:00", "from": "Mark"}),
                "Call for consensus on OBA",
            ),
            doc(
                "m2",
                json!({"subject": "call", "sent": "2019-08-26T10:00:00", "from": "Mark"}),
                "Re: OBA, see below",
            ),
            doc(
                "c1",
                json!({"subject": "call", "sent": "2019-08-26T09:59:59", "date": "Mon, 26 Aug 2019 09:59:59 +1000", "from": "Robin", "embedded_in": "m2-source", "date_basis": "before its carrier: its header gives no date"}),
                "I object to OBA",
            ),
            doc(
                "c2",
                json!({"subject": "call", "sent": "2019-08-17T08:00:00", "from": "Jana", "embedded_in": "m2-source", "date_basis": "header"}),
                "+1 to OBA",
            ),
        ];
        let cfg = Config {
            conversation: Some("subject".into()),
            date: Some("sent".into()),
            ..Config::default()
        };
        // A count's map: two messages, one quoted copy beside them.
        let count =
            documents_with(&docs, &json!({"text_any":["OBA"],"count_only":true}), &cfg).unwrap();
        assert_eq!(count["conversations"]["columns"][1], "messages");
        assert_eq!(
            count["scope"]["of_which_quoted_copies"], 2,
            "the scope says how many kept are copies"
        );
        assert_eq!(
            count["conversations"]["list"][0],
            json!(["call", 2, "2019-08-16", "2019-08-26", ["m1", "m2"], 2])
        );
        assert!(
            count["quoted_note"].is_string(),
            "the map holds a copy: the note says what one is"
        );
        // A listing: the copy's row names its carrier, and the note is given once.
        let listed =
            documents_with(&docs, &json!({"text_any":["OBA"],"sort_by":"sent"}), &cfg).unwrap();
        let rows = listed["rows"].as_array().unwrap();
        let copy = rows.iter().find(|r| r["doc"] == "c1").unwrap();
        assert_eq!(copy["quoted_in"], "m2-source");
        // Its date was borrowed from its carrier: shown as none. A copy whose
        // own quoted header gave a date keeps it.
        assert!(copy["fields"]["sent"].is_null(), "{copy}");
        assert!(
            copy["fields"]["date"].is_null(),
            "a header-form date is a date too: {copy}"
        );
        assert_eq!(copy["fields"]["from"], "Robin");
        let dated = rows.iter().find(|r| r["doc"] == "c2").unwrap();
        assert_eq!(dated["fields"]["sent"], "2019-08-17T08:00:00");
        let opened = read(&docs, &json!({"doc": ["c1"]})).unwrap();
        assert!(
            opened["documents"][0]["fields"]["sent"].is_null(),
            "{opened}"
        );
        assert!(
            rows.iter()
                .filter(|r| r["doc"] != "c1" && r["doc"] != "c2")
                .all(|r| r.get("quoted_in").is_none())
        );
        assert!(
            listed["quoted_note"]
                .as_str()
                .unwrap()
                .contains("not a message of its own")
        );
        // An index line marks it in its title.
        let indexed = documents_with(
            &docs,
            &json!({"text_any":["OBA"],"sort_by":"sent","limit":1,"max_chars":1}),
            &cfg,
        )
        .unwrap();
        let lines = indexed["index"]["lines"].as_array().unwrap();
        assert!(
            lines
                .iter()
                .any(|l| l[1].as_str().is_some_and(|t| t.starts_with(QUOTED_MARK))),
            "{lines:?}"
        );
        // No copy, no note.
        let plain = documents_with(&docs[..2], &json!({"text_any":["OBA"]}), &cfg).unwrap();
        assert!(plain["quoted_note"].is_null());
        assert!(plain["scope"]["of_which_quoted_copies"].is_null());
    }
    #[test]
    fn matches_neither_listed_nor_indexed_are_mapped_by_conversation() {
        let day = |n: u32| format!("2001-10-{n:02}T09:00:00");
        let mut docs: Vec<Doc> = (0..30)
            .map(|i| {
                doc(
                    &format!("b{i:02}"),
                    json!({"subject": "big", "sent": day(1 + i % 20)}),
                    "the OBA list",
                )
            })
            .collect();
        docs.push(doc(
            "x1",
            json!({"subject": "deal", "sent": day(3)}),
            "the OBA deal",
        ));
        docs.push(doc(
            "x2",
            json!({"subject": "deal", "sent": day(9)}),
            "OBA signed",
        ));
        docs.push(doc(
            "s1",
            json!({"subject": "solo", "sent": day(5)}),
            "OBA alone",
        ));
        docs.push(doc("n1", json!({"sent": day(5)}), "OBA, no subject"));
        docs.push(doc(
            "z1",
            json!({"subject": "deal", "sent": day(4)}),
            "no match here",
        ));
        let cfg = Config {
            conversation: Some("subject".into()),
            date: Some("sent".into()),
            ..Config::default()
        };
        // A count maps all its matches; largest first, keys for a small one.
        let count =
            documents_with(&docs, &json!({"text_any":["OBA"],"count_only":true}), &cfg).unwrap();
        let m = &count["conversations"];
        assert_eq!(m["by"], "subject");
        assert_eq!(m["of"], 3);
        assert_eq!(m["without"], 1);
        assert_eq!(m["list"][0][0], "big");
        assert_eq!(m["list"][0][1], 30);
        assert!(
            m["list"][0][4].is_null(),
            "a big conversation carries no keys"
        );
        assert_eq!(
            m["list"][1],
            json!(["deal", 2, "2001-10-03", "2001-10-09", ["x1", "x2"], 0])
        );
        assert_eq!(
            m["list"][2],
            json!(["solo", 1, "2001-10-05", "2001-10-05", ["s1"], 0])
        );
        // A listing maps only what it neither lists nor indexes.
        let cut = documents_with(
            &docs,
            &json!({"text_any":["OBA"],"limit":1,"index_chars":0}),
            &cfg,
        )
        .unwrap();
        assert_eq!(cut["rows"].as_array().unwrap().len(), 1);
        assert_eq!(
            cut["conversations"]["list"][0][1], 29,
            "the listed row is not mapped"
        );
        let all = documents_with(&docs, &json!({"text_any":["OBA"],"limit":1}), &cfg).unwrap();
        assert!(
            all["index"]["spread"].is_null(),
            "every match past the row is indexed"
        );
        assert!(all["conversations"].is_null(), "nothing is left to map");
        // The budget holds whole lines; 0 is none; a record with no
        // conversation field has no map.
        let one = documents_with(
            &docs,
            &json!({"text_any":["OBA"],"count_only":true,"map_chars":50}),
            &cfg,
        )
        .unwrap();
        assert_eq!(one["conversations"]["lines"], 1);
        let none = documents_with(
            &docs,
            &json!({"text_any":["OBA"],"count_only":true,"map_chars":0}),
            &cfg,
        )
        .unwrap();
        assert!(none["conversations"].is_null());
        assert!(documents(&docs, &json!({"text_any":["OBA"],"count_only":true})).unwrap()["conversations"].is_null());
    }

    #[test]
    fn a_conversation_is_bounded_only_by_the_records_settings() {
        let day = |n: u32| format!("2001-10-{n:02}T09:00:00");
        let mut docs: Vec<Doc> = (0..30)
            .map(|i| {
                doc(
                    &format!("h{i:02}"),
                    json!({"subject": "hello", "sent": day(1)}),
                    "hi there",
                )
            })
            .collect();
        docs.push(doc(
            "x1",
            json!({"subject": "cash", "sent": day(1)}),
            "the OBA payment",
        ));
        docs.push(doc(
            "x2",
            json!({"subject": "cash", "sent": day(3)}),
            "received, thanks",
        ));
        docs.push(doc(
            "x3",
            json!({"subject": "cash", "sent": day(30)}),
            "a later cash note",
        ));
        docs.push(doc(
            "h99",
            json!({"subject": "hello", "sent": day(1)}),
            "the OBA hello",
        ));
        let args = json!({"text_any":["OBA"],"expand_by":"subject"});
        // No settings: every document sharing a value joins.
        let plain = documents(&docs, &args).unwrap();
        assert_eq!(plain["scope"]["added_by_expand"], 32);
        assert!(plain["scope"]["expand_skipped"].is_null());
        // The record's settings: a window and a cap on its conversation field.
        let cfg = Config {
            conversation: Some("subject".into()),
            conversation_days: Some(14),
            conversation_max: Some(25),
            date: Some("sent".into()),
            ..Config::default()
        };
        let out = documents_with(&docs, &args, &cfg).unwrap();
        assert_eq!(
            out["scope"]["added_by_expand"], 1,
            "x2 joins; x3 is 29 days out; the 30 hellos pass the cap"
        );
        assert_eq!(
            out["scope"]["expand_skipped"]["values"],
            json!([["hello", 30]])
        );
        assert_eq!(
            out["scope"]["expand_within_days"],
            json!({"field": "sent", "days": 14})
        );
        assert!(summary(&out).contains("1 value(s) shared by over 25 documents not expanded"));
        // On another field the settings do not apply.
        let other =
            documents_with(&docs, &json!({"text_any":["OBA"],"expand_by":"sent"}), &cfg).unwrap();
        assert!(other["scope"]["expand_within_days"].is_null());
    }

    #[test]
    fn a_recipes_gather_table_is_read_and_an_unknown_key_refused() {
        let cfg = settings_from_recipe(
            "[corpus]\nid = \"m\"\n[gather]\nconversation = \"base_subject\"\nconversation_days = 14\ndate = \"sent\"\n",
        )
        .unwrap();
        assert_eq!(cfg.conversation.as_deref(), Some("base_subject"));
        assert_eq!(cfg.conversation_days, Some(14));
        assert_eq!(
            settings_from_recipe("[corpus]\nid = \"m\"\n").unwrap(),
            Config::default()
        );
        assert!(settings_from_recipe("[gather]\nconversations = \"x\"\n").is_err());
        // `describe` names the settings, and how to use the conversation field.
        let d = documents_with(&fixture(), &json!({"describe": true}), &cfg).unwrap();
        assert_eq!(d["settings"]["conversation"], "base_subject");
        assert!(
            d["settings"]["conversation_how"]
                .as_str()
                .unwrap()
                .contains("expand_by: \"base_subject\"")
        );
        assert!(documents(&fixture(), &json!({"describe": true})).unwrap()["settings"].is_null());
    }

    #[test]
    fn an_index_line_shows_the_words_around_a_match_below_the_opening() {
        let text = format!(
            "{} we turned EnronOnline off worldwide today",
            "filler ".repeat(60)
        );
        let docs = vec![doc("e1", json!({}), &text)];
        let out = documents(&docs, &json!({"text_any":["EnronOnline"],"limit":0})).unwrap();
        let t = out["index"]["lines"][0]
            .as_array()
            .unwrap()
            .last()
            .unwrap()
            .as_str()
            .unwrap();
        assert!(
            t.starts_with('…') && t.contains("turned EnronOnline off"),
            "{t}"
        );
        // A match the opening shows keeps the opening.
        let short = vec![doc("e2", json!({}), "EnronOnline is off")];
        let o2 = documents(&short, &json!({"text_any":["EnronOnline"],"limit":0})).unwrap();
        assert_eq!(
            o2["index"]["lines"][0].as_array().unwrap().last().unwrap(),
            "EnronOnline is off"
        );
    }

    #[test]
    fn index_lines_past_their_budget_are_spread_over_every_date_and_count_the_gaps() {
        let docs: Vec<Doc> = (0..40)
            .map(|i| {
                doc(
                    &format!("d{i:02}"),
                    json!({"sent": format!("2001-{:02}-01T09:00:00", i % 12 + 1)}),
                    "steffes report",
                )
            })
            .collect();
        let cfg = Config {
            date: Some("sent".into()),
            ..Config::default()
        };
        let check = |out: &Value, first: &str, last: &str| {
            let cols = out["index"]["columns"].as_array().unwrap();
            let at = |c: &str| cols.iter().position(|x| x == c).unwrap();
            let (sent, skipped) = (at("sent"), at("skipped"));
            let lines = out["index"]["lines"].as_array().unwrap();
            assert!(lines.len() > 1 && lines.len() < 38, "{}", lines.len());
            assert!(lines[0][sent].as_str().unwrap().starts_with(first));
            assert!(
                lines.last().unwrap()[sent]
                    .as_str()
                    .unwrap()
                    .starts_with(last),
                "the spread reaches the far end of the dates"
            );
            let gaps: u64 = lines.iter().map(|l| l[skipped].as_u64().unwrap()).sum();
            assert_eq!(gaps, out["more"]["not_listed"].as_u64().unwrap());
            assert_eq!(
                gaps as usize + lines.len(),
                38,
                "every match is a line or a gap"
            );
            assert_eq!(out["index"]["spread"]["over"], 38);
        };
        // In the record's order the spread is laid over the dates.
        let out = documents_with(
            &docs,
            &json!({"text_any":["steffes"],"limit":2,"index_chars":600}),
            &cfg,
        )
        .unwrap();
        check(&out, "2001-01", "2001-12");
        assert_eq!(out["index"]["spread"]["by"], "sent");
        assert!(
            summary(&out)
                .contains("spread evenly by `sent` over all 38 past the rows from 2001-01-01"),
            "{}",
            summary(&out)
        );
        // Sorted newest first, it keeps that order to the oldest.
        let desc = documents_with(
            &docs,
            &json!({"text_any":["steffes"],"limit":2,"index_chars":600,"sort_by":"sent","descending":true}),
            &cfg,
        )
        .unwrap();
        check(&desc, "2001-12", "2001-01");
        // A listing whose lines all fit is not spread.
        let all = documents_with(&docs, &json!({"text_any":["steffes"],"limit":2}), &cfg).unwrap();
        assert!(all["index"]["spread"].is_null());
        assert_eq!(all["index"]["lines"].as_array().unwrap().len(), 38);
    }

    #[test]
    fn a_listed_row_shortens_long_fields_unless_show_names_them() {
        let names: Vec<String> = (0..32).map(|i| format!("n{i}")).collect();
        let docs = vec![doc(
            "m1",
            json!({"to_names": names, "to": "x".repeat(400), "cc": null, "cc_names": [], "kind": "mail"}),
            "body",
        )];
        let out = documents(&docs, &json!({})).unwrap();
        let r = &out["rows"][0];
        assert_eq!(r["fields"]["to_names"]["of"], 32);
        assert_eq!(
            r["fields"]["to_names"]["first"].as_array().unwrap().len(),
            5
        );
        assert_eq!(r["fields"]["to"].as_str().unwrap().chars().count(), 161);
        assert!(r["fields"].get("cc").is_none() && r["fields"].get("cc_names").is_none());
        assert_eq!(r["fields"]["kind"], "mail");
        assert_eq!(r["cut"], json!(["to", "to_names"]));
        assert!(out["cut_note"].is_string());
        let whole = documents(&docs, &json!({"show": ["to_names"]})).unwrap();
        assert_eq!(
            whole["rows"][0]["fields"]["to_names"]
                .as_array()
                .unwrap()
                .len(),
            32
        );
        assert!(whole["rows"][0].get("cut").is_none() && whole.get("cut_note").is_none());
    }

    #[test]
    fn a_where_naming_no_field_is_refused_not_answered_empty() {
        let err = documents(&fixture(), &json!({"where":{"text_any":["x"]}})).unwrap_err();
        assert!(err.contains("argument of its own"), "{err}");
        assert!(documents(&fixture(), &json!({"where":{"nope":1}})).is_err());
        assert!(documents(&fixture(), &json!({"where":{"doc":"t1"}})).is_ok());
    }

    #[test]
    fn a_list_field_is_matched_and_grouped_by_each_member() {
        let mail = vec![
            doc(
                "m1",
                json!({"from_name":"Causholli, Monika","to_names":["Perez, Eugenio","Allan, David"],"sent":"2001-10-15T11:02:03-07:00"}),
                "a",
            ),
            doc(
                "m2",
                json!({"from_name":"Causholli, Monika","to_names":["Allan, David"],"sent":"2001-11-06T07:28:01-08:00"}),
                "b",
            ),
            doc(
                "m3",
                json!({"from_name":"Allan, David","to_names":[],"sent":"2001-09-30T09:00:00-07:00"}),
                "c",
            ),
        ];
        let kept = |w: Value| {
            documents(&mail, &json!({"where": w})).unwrap()["scope"]["kept_by_where"].clone()
        };
        assert_eq!(kept(json!({"to_names":"perez, eugenio"})), 1);
        assert_eq!(kept(json!({"to_names":{"contains":"allan"}})), 2);
        assert_eq!(
            kept(json!({"to_names":{"in":["Perez, Eugenio","Nobody"]}})),
            1
        );
        assert_eq!(kept(json!({"to_names":{"ne":"Allan, David"}})), 1);
        assert_eq!(kept(json!({"to_names":{"exists":true}})), 2);
        assert_eq!(
            kept(json!({"sent":{"gte":"2001-10-01","lt":"2001-11-01"}})),
            1
        );
        let g = documents(&mail, &json!({"group_by":"to_names","group_values":"sent"})).unwrap();
        assert_eq!(g["groups"][0][0], "Allan, David");
        assert_eq!(g["groups"][0][1], 2);
        assert_eq!(
            g["groups"][1],
            json!(["Perez, Eugenio", 1, ["2001-10-15T11:02:03-07:00"]])
        );
        assert_eq!(g["groups_without_field"], 1);
        let near = documents(&mail, &json!({"where":{"to_names":"Perez, Eugenia"}})).unwrap();
        assert_eq!(
            near["scope"]["values_in_no_document"]["to_names"][0]["nearest"][0][0],
            "Perez, Eugenio",
            "{near}"
        );
        let d = describe(&mail);
        let to = d["fields"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["field"] == "to_names")
            .unwrap();
        assert_eq!(
            (
                to["documents"].clone(),
                to["distinct"].clone(),
                to["list"].clone()
            ),
            (json!(3), json!(2), json!(true))
        );
        let sent = d["fields"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["field"] == "sent")
            .unwrap();
        assert_eq!(
            sent["range"],
            json!(["2001-09-30T09:00:00-07:00", "2001-11-06T07:28:01-08:00"])
        );
    }

    #[test]
    fn a_reply_past_the_clients_budget_loses_its_longest_lists_ends_and_says_so() {
        let row = |i: usize| json!({"doc": format!("r{i}"), "passages": ["x".repeat(300)]});
        let mut out = json!({
            "scope": {"documents_in_record": 9},
            "rows": (0..10).map(row).collect::<Vec<_>>(),
            "index": {"lines": (0..10).map(|i| json!([format!("i{i}"), "y".repeat(50)])).collect::<Vec<_>>()},
            "more": {"next_offset": 10},
        });
        let before = out.to_string().len();
        fit(&mut out, 2500);
        assert!(out.to_string().len() <= 2500, "{}", out.to_string().len());
        let lost = out["rows"].as_array().map_or(0, Vec::len);
        assert!(lost < 10 && lost > 0);
        assert_eq!(out["fitted"]["dropped"]["rows"], json!(10 - lost));
        assert_eq!(out["more"]["next_offset"], json!(lost));
        // The longest list goes first: the index keeps lines while rows remain long.
        assert!(out["index"]["lines"].as_array().map_or(0, Vec::len) > 0);
        // Within the budget, nothing changes.
        let mut small = json!({"rows": [row(0)]});
        let same = small.clone();
        fit(&mut small, before);
        assert_eq!(small, same);
        // A read names what it did not open.
        let mut read = json!({"documents": (0..5).map(|i| json!({"doc": format!("d{i}"), "text": "z".repeat(400)})).collect::<Vec<_>>()});
        fit(&mut read, 1000);
        assert_eq!(
            read["fitted"]["not_opened"].as_array().map_or(0, Vec::len),
            5 - read["documents"].as_array().map_or(0, Vec::len)
        );
    }

    #[test]
    fn an_unknown_operator_is_refused_not_ignored() {
        let err = documents(&fixture(), &json!({"where":{"amount_low":{"above":1}}})).unwrap_err();
        assert!(err.contains("unknown operator `above`"));
    }

    #[test]
    fn a_date_range_on_text_that_is_not_a_date_is_refused_naming_the_field() {
        let docs = vec![doc(
            "m1",
            json!({"date": "Wed, 16 Jan 2002 07:56:00 -0800 (PST)", "sent": "2002-01-16T07:56:00-08:00", "count": "12"}),
            "the decision",
        )];
        let err = documents(&docs, &json!({"where":{"date":{"gte":"2002-01-01"}}})).unwrap_err();
        assert!(err.contains("`date`") && err.contains("ISO date"), "{err}");
        // The other way round too: an ISO field against a written-out date.
        assert!(documents(&docs, &json!({"where":{"sent":{"lt":"Jan 2002"}}})).is_err());
        // A range on ISO dates, or on numbers, is answered.
        let ok = documents(
            &docs,
            &json!({"where":{"sent":{"gte":"2002-01-01","lt":"2002-02-01"}}}),
        )
        .unwrap();
        assert_eq!(ok["scope"]["kept_by_where"], 1);
        let n = documents(&docs, &json!({"where":{"count":{"gte":"10"}}})).unwrap();
        assert_eq!(n["scope"]["kept_by_where"], 1);
        // A record that names its date field: the refusal names it.
        let cfg = Config {
            date: Some("sent".into()),
            ..Config::default()
        };
        let err = documents_with(&docs, &json!({"where":{"date":{"gte":"2002-01-01"}}}), &cfg)
            .unwrap_err();
        assert!(err.contains("filter `sent`, this record's date"), "{err}");
        assert!(!err.contains("`describe` shows"), "{err}");
    }

    #[test]
    fn read_names_an_absent_id_and_pages_long_text() {
        let out = read(&fixture(), &json!({"doc":["s1","nope"],"max_chars":10})).unwrap();
        assert_eq!(out["documents"][0]["text"], "They would");
        assert_eq!(out["documents"][0]["more_from"], 10);
        assert!(out["documents"][1]["absent"].is_string());
    }

    #[test]
    fn a_whole_key_shared_by_copies_opens_the_first_and_counts_them() {
        let docs = vec![
            doc(
                "076cc5869a4bf45d",
                json!({"source_path": "inbox/41."}),
                "Sun Devil Fuel",
            ),
            doc(
                "076cc5869a4bf45d",
                json!({"source_path": "tw/9."}),
                "Sun Devil Fuel",
            ),
            doc("076cc5869a4bf45e", json!({}), "another"),
            doc("076cc5869a4bf45f", json!({}), "a third"),
        ];
        let out = read(&docs, &json!({"doc":["076cc5869a4bf45d"]})).unwrap();
        assert_eq!(out["documents"][0]["text"], "Sun Devil Fuel");
        assert_eq!(out["documents"][0]["copies"], 2);
        // A prefix that starts several different keys is still refused.
        let out = read(&docs, &json!({"doc":["076cc5869a4b"]})).unwrap();
        assert!(out["documents"][0]["absent"].is_string(), "{out}");
    }

    #[test]
    fn an_opened_document_gives_every_field_whole() {
        let names: Vec<String> = (0..40).map(|i| format!("n{i}")).collect();
        let docs = vec![doc(
            "m1",
            json!({"to_names": names, "to": "x".repeat(400), "cc": null}),
            "body",
        )];
        let out = read(&docs, &json!({"doc":["m1"]})).unwrap();
        let r = &out["documents"][0];
        assert_eq!(r["fields"]["to_names"].as_array().unwrap().len(), 40, "{r}");
        assert_eq!(r["fields"]["to"].as_str().unwrap().chars().count(), 400);
        assert!(r["fields"]["cc"].is_null() && r["cut"].is_null(), "{r}");
        assert!(out["cut_note"].is_null(), "{out}");
    }

    #[test]
    fn text_groups_need_one_term_of_each_and_a_star_runs_to_the_word_end() {
        let docs = vec![
            doc(
                "a",
                json!({}),
                "Insurers are greedy and the insurance lobby wins.",
            ),
            doc("b", json!({}), "Insurance helps families."),
            doc("c", json!({}), "Greedy drug makers."),
        ];
        let out = documents(
            &docs,
            &json!({"text_groups":[["insur*","drug makers"],["greed*","gouging"]]}),
        )
        .unwrap();
        let ids: Vec<&str> = out["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["doc"].as_str().unwrap())
            .collect();
        assert_eq!(ids, ["a", "c"]);
        assert_eq!(find_term("Insurers insure; insurance.", "insur*").len(), 3);
        assert!(
            find_term("reinsurance", "insur*").is_empty(),
            "the word's start still binds"
        );
        assert!(documents(&docs, &json!({"text_groups":[[]]})).is_err());
    }

    #[test]
    fn a_join_lists_values_both_sides_hold_with_the_other_sides_groups() {
        let docs = vec![
            doc(
                "s1",
                json!({"kind":"speech","m":"A"}),
                "Drug makers gouge us.",
            ),
            doc(
                "s2",
                json!({"kind":"speech","m":"B"}),
                "Drug makers gouge us too.",
            ),
            doc(
                "t1",
                json!({"kind":"trade","m":"A","industry":"Pharma"}),
                "x",
            ),
            doc(
                "t2",
                json!({"kind":"trade","m":"A","industry":"Pharma"}),
                "x",
            ),
            doc("t3", json!({"kind":"trade","m":"A","industry":"Oil"}), "x"),
            doc("t4", json!({"kind":"trade","m":"C","industry":"Oil"}), "x"),
        ];
        let out = documents(
            &docs,
            &json!({"corpus":"c","where":{"kind":"speech"},"text_any":"drug makers",
                "join":{"on":"m","where":{"kind":"trade"},"group_by":"industry"}}),
        )
        .unwrap();
        let j = &out["scope"]["join"];
        assert_eq!(j["values_kept_here"], 2);
        assert_eq!(j["values_on_the_other_side"], 2);
        assert_eq!(j["values_on_both"], 1);
        let a = &out["joined"][0];
        assert_eq!(a["value"], "A");
        assert_eq!(a["other"]["groups"][0], json!(["Pharma", 2]));
        let p = &a["rows"][0]["passages"][0];
        assert_eq!(
            p["cite"],
            format!("[cite:c:text:s1:{}-{}]", p["span"][0], p["span"][1])
        );
        assert!(documents(&docs, &json!({"join":{"where":{}}})).is_err());
    }

    #[test]
    fn text_values_finds_another_filters_field_values_as_phrases() {
        let docs = vec![
            doc("t1", json!({"kind":"trade","issuer":"APPLE"}), "x"),
            doc(
                "t2",
                json!({"kind":"trade","issuer":"JOHNSON & JOHNSON"}),
                "x",
            ),
            doc("t3", json!({"kind":"trade","issuer":"GE"}), "x"),
            doc("t4", json!({"kind":"trade","issuer":"PINEAPPLE CO"}), "x"),
            doc(
                "s1",
                json!({"kind":"speech"}),
                "Apple and Johnson & Johnson; GE too.",
            ),
            doc("s2", json!({"kind":"speech"}), "Pineapples and apples."),
        ];
        let out = documents(
            &docs,
            &json!({"where":{"kind":"speech"},
                "text_values":{"where":{"kind":"trade"},"field":"issuer"}}),
        )
        .unwrap();
        let ids: Vec<&str> = out["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["doc"].as_str().unwrap())
            .collect();
        assert_eq!(ids, ["s1"], "whole words only; GE is under 3 letters");
        assert_eq!(
            out["terms_found"],
            json!([["APPLE", 1], ["JOHNSON & JOHNSON", 1]])
        );
        assert_eq!(out["scope"]["text"]["values"]["values"], 3);
    }

    #[test]
    fn describe_lists_each_field_with_its_commonest_values() {
        let out = describe(&fixture());
        let member = out["fields"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["field"] == "member")
            .unwrap();
        assert_eq!(member["documents"], 5);
        assert_eq!(member["commonest"][0], json!(["Pelosi", 3]));
    }

    /// The ASCII search finds exactly the places the code-point search does:
    /// 20,000 generated texts and terms over a small alphabet (so words
    /// touch, repeat and overlap), mixed case, digits, punctuation, spaced
    /// phrases and trailing stars.
    #[test]
    fn the_ascii_search_finds_what_the_character_search_finds() {
        let mut seed: u64 = 0x5eed;
        let mut next = |n: u64| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        let alphabet = b"aAbB1 .-*";
        let mut differ = 0;
        let mut hits = 0;
        for _ in 0..20_000 {
            let text: String = (0..next(40))
                .map(|_| alphabet[next(8) as usize] as char)
                .collect();
            let mut term: String = (0..1 + next(4))
                .map(|_| alphabet[next(6) as usize] as char)
                .collect();
            if next(3) == 0 {
                term.push('*');
            }
            let (fast, slow) = (find_term_ascii(&text, &term), find_term_chars(&text, &term));
            hits += slow.len();
            if fast != slow {
                differ += 1;
                eprintln!("{text:?} {term:?}: ascii {fast:?}, chars {slow:?}");
            }
        }
        assert_eq!(differ, 0);
        assert!(hits > 5_000, "the cases find something: {hits}");
    }

    /// The door keeps a loaded record between calls and loads it again when
    /// the layer's files change (enron-desk took 13 s a call, 2026-12-14).
    #[tokio::test]
    async fn a_loaded_record_is_kept_until_its_layer_changes() {
        use corpus_index::index::{CorpusIndex, DocumentRow, DocumentsLayerWriter};
        use kernel_types::Sha256Hash;
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("index");
        CorpusIndex::create(&dir, "c", "c", "m", 4, true, "MIT")
            .await
            .unwrap();
        let add = |text: &str, ordinal: u32| {
            let mut w = DocumentsLayerWriter::open(&dir).unwrap();
            w.append([DocumentRow {
                doc_id: format!("mail/{ordinal}"),
                text_sha256: Sha256Hash::of_str(text),
                title: None,
                url: None,
                text: text.to_string(),
                extractor: "email@test".into(),
                source_sha256: None,
                custody: None,
                metadata: Some(r#"{"from":"a@b"}"#.into()),
                locators: None,
                ordinal,
            }]);
            w.flush().unwrap();
        };
        add("first mail", 0);
        let one = load_kept(&dir).unwrap();
        let again = load_kept(&dir).unwrap();
        assert!(
            Arc::ptr_eq(&one, &again),
            "an unchanged layer is loaded once"
        );
        assert_eq!(one.len(), 1);
        add("second mail", 1);
        let after = load_kept(&dir).unwrap();
        assert!(
            !Arc::ptr_eq(&one, &after),
            "a changed layer is loaded again"
        );
        assert_eq!(after.len(), 2, "the new mail is seen");
    }
}
