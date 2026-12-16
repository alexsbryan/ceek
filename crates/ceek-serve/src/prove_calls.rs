// SPDX-License-Identifier: AGPL-3.0-or-later
//! `judge/prove`'s model calls (zoracite order c3-proof, row P2b): the
//! frozen instrument's reader, blind verifier and second reading, ported
//! unchanged from zoracite `explorations/proof-distill/distill.py`
//! (`propose` :127, `ask` :293 with `_ask_step` :242, `_ask_claim` :274
//! and `choose` :181, `second_reading` :571, `parse_json` :109) and
//! `text.py` (`norm`, `locate`, `quoted`). Nothing is decided here: the
//! proposal and the ledger come out in the instrument's own JSON shapes,
//! and [`crate::prove`] decides them.
//!
//! The module-level prompts are `data/prove_prompts.json`, written from
//! distill.py by `json.dumps` of its templates with their fields left as
//! `{name}` (`READER`, `WINDOW`, `PROPOSE` with `SCHEMA` filled, `VERIFY`,
//! `SECOND`, `FORMS`), and filled here in one pass as `str.format` fills
//! them. The questions distill.py writes inline are written inline here.
//! The requests are the instrument's byte for byte: `zai::key` is
//! `backend.py`'s, and a prompt changed by one character asks another
//! question, which a replay refuses.
//!
//! Where distill.py raises on a shape the reader never gives (a proposal
//! that is a list, a label that is a list), this reads the shape as
//! absent; the decision then refuses it as `prove_ledger` does.

use std::sync::LazyLock;

use futures::future::join_all;
use oicp_client::zai::Zai;
use serde_json::{json, Map, Value};

use crate::prove::ledger::{py_str, truthy};

/// `distill.py`'s module-level prompts, verbatim.
pub struct Prompts {
    pub reader: String,
    pub window: usize,
    pub propose: String,
    pub verify: String,
    pub second: String,
    pub forms: Map<String, Value>,
}

/// The prompts the instrument asks with.
pub static PROMPTS: LazyLock<Prompts> = LazyLock::new(|| {
    let v: Value = serde_json::from_str(include_str!("../data/prove_prompts.json"))
        .expect("data/prove_prompts.json is JSON");
    let s = |k: &str| v[k].as_str().expect("a prompt is a string").to_string();
    Prompts {
        reader: s("reader"),
        window: v["window"].as_u64().expect("the window is a count") as usize,
        propose: s("propose"),
        verify: s("verify"),
        second: s("second"),
        forms: v["forms"].as_object().expect("FORMS").clone(),
    }
});

/// `str.format` over `{name}` fields, in one pass: a value holding a
/// field's spelling is never filled again.
fn fill(template: &str, fields: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    'scan: while let Some(at) = rest.find('{') {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        for (name, value) in fields {
            if tail.len() > name.len() + 1
                && tail[1..].starts_with(name)
                && tail[1 + name.len()..].starts_with('}')
            {
                out.push_str(value);
                rest = &tail[name.len() + 2..];
                continue 'scan;
            }
        }
        out.push('{');
        rest = &tail[1..];
    }
    out.push_str(rest);
    out
}

// ---- text.py -------------------------------------------------------------

/// `text.py`'s fold: curly quotes and dashes to plain, a no-break space
/// to a space.
fn fold(c: char) -> char {
    match c {
        '\u{2018}' | '\u{2019}' | '\u{201b}' | '\u{2032}' => '\'',
        '\u{201c}' | '\u{201d}' | '\u{201f}' | '\u{2033}' => '"',
        '\u{2013}' | '\u{2014}' | '\u{2015}' | '\u{2012}' => '-',
        '\u{a0}' => ' ',
        other => other,
    }
}

/// `text.norm`: quote marks and dashes folded, whitespace collapsed and
/// stripped. Case is kept.
pub fn norm(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut space = false;
    for c in s.chars().map(fold) {
        if c.is_whitespace() {
            space = !out.is_empty();
            continue;
        }
        if space {
            out.push(' ');
            space = false;
        }
        out.push(c);
    }
    out
}

/// A normalised source, its code points addressable as Python's indices.
pub struct Normed {
    pub text: String,
    /// Each code point's byte offset, and the text's length last.
    at: Vec<usize>,
}

impl Normed {
    pub fn of(raw: &str) -> Self {
        let text = norm(raw);
        let mut at: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
        at.push(text.len());
        Normed { text, at }
    }

    fn len(&self) -> usize {
        self.at.len() - 1
    }

    /// `normed[a:b]` in code points.
    fn cut(&self, a: usize, b: usize) -> &str {
        let (a, b) = (a.min(self.len()), b.min(self.len()));
        &self.text[self.at[a]..self.at[b.max(a)]]
    }

    /// `text.locate(quote, normed)[0]`: the first code-point offset of the
    /// quote's norm, none when it is empty or absent.
    fn locate(&self, quote: &str) -> Option<usize> {
        let q = norm(quote);
        if q.is_empty() {
            return None;
        }
        let byte = self.text.find(&q)?;
        self.at.binary_search(&byte).ok()
    }
}

/// `bool(text.locate(words, text.norm(quote)))`.
fn located_in(words: &str, quote: &str) -> bool {
    let w = norm(words);
    !w.is_empty() && norm(quote).contains(&w)
}

/// `text.quoted`: a quotation found in order piece by piece, case aside,
/// an elision (`...` or `…`) standing for omitted words.
pub fn quoted(quote: &str, normed: &Normed) -> bool {
    let book = normed.text.to_lowercase();
    let q = norm(quote).to_lowercase();
    let mut pieces = Vec::new();
    let mut piece = String::new();
    let mut rest = q.as_str();
    while let Some(c) = rest.chars().next() {
        if rest.starts_with("...") {
            pieces.push(std::mem::take(&mut piece));
            rest = &rest[3..];
        } else if c == '\u{2026}' {
            pieces.push(std::mem::take(&mut piece));
            rest = &rest[c.len_utf8()..];
        } else {
            piece.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    pieces.push(piece);
    let mut at = 0;
    for p in &pieces {
        let p = p.trim_matches([' ', '.', ',', ';', ':']);
        if p.is_empty() {
            continue;
        }
        match book[at..].find(p) {
            Some(i) => at += i + p.len(),
            None => return false,
        }
    }
    true
}

/// `_window`: the quote's first place in the normalised source with
/// `WINDOW` code points either side, none where it is not there.
fn window(normed: &Normed, quote: &str) -> Option<String> {
    let a = normed.locate(quote)?;
    let w = PROMPTS.window;
    let end = a + norm(quote).chars().count() + w;
    Some(normed.cut(a.saturating_sub(w), end).to_string())
}

// ---- parse_json ------------------------------------------------------------

/// `parse_json`: the JSON after any think block, from the first opener to
/// the last closer; where that does not parse (prose before the answer can
/// hold brackets), the last object that does.
pub fn parse_json(content: &str, opener: char) -> Option<Value> {
    let s = content.rsplit("</think>").next().unwrap_or(content);
    let closer = if opener == '{' { '}' } else { ']' };
    let (a, b) = (s.find(opener)?, s.rfind(closer)?);
    if b <= a {
        return None;
    }
    if let Ok(v) = serde_json::from_str(&s[a..=b]) {
        return Some(v);
    }
    s[a..=b]
        .char_indices()
        .rev()
        .filter(|(_, c)| *c == opener)
        .find_map(|(i, _)| serde_json::from_str(&s[a + i..=b]).ok())
}

/// `parse_json(content) or {"none": True}`.
fn reading_or_none(content: &str) -> Value {
    parse_json(content, '{')
        .filter(|v| truthy(Some(v)))
        .unwrap_or_else(|| json!({"none": true}))
}

// ---- Python's formatting of a member ---------------------------------------

/// `str(x)` of a member read with `.get(k, default)`: the default when
/// absent, `None` when null.
fn get_or(m: &Map<String, Value>, k: &str, default: &str) -> String {
    match m.get(k) {
        None => default.to_string(),
        some => py_str(some),
    }
}

/// `repr(x)` of a scalar, as `f"{g!r}"` writes it.
fn py_repr(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) if s.contains('\'') && !s.contains('"') => format!("\"{s}\""),
        Some(Value::String(s)) => format!(
            "'{}'",
            s.replace('\\', "\\\\")
                .replace('\'', "\\'")
                .replace('\n', "\\n")
                .replace('\t', "\\t")
        ),
        other => py_str(other),
    }
}

fn obj(v: Option<&Value>) -> Map<String, Value> {
    v.and_then(Value::as_object).cloned().unwrap_or_default()
}

/// `_label`: the event's or quantity's label, else the key, else the
/// default, each taken when truthy.
fn label(prop: &Map<String, Value>, key: Option<&Value>, default: &str) -> String {
    let named = |table: &str| {
        let k = key.and_then(Value::as_str)?;
        prop.get(table)?
            .as_object()?
            .get(k)
            .filter(|v| truthy(Some(v)))
    };
    match named("events").or_else(|| named("quantities")) {
        Some(v) => py_str(Some(v)),
        None if truthy(key) => py_str(key),
        None => default.to_string(),
    }
}

/// `ev.get(key, default)`: the table's value where it holds the key.
fn table_get(table: &Map<String, Value>, key: Option<&Value>) -> Option<Value> {
    key.and_then(Value::as_str)
        .and_then(|k| table.get(k))
        .cloned()
}

// ---- the calls ---------------------------------------------------------------

const VALUE_KINDS: [&str; 6] = ["date", "offset", "weekday", "age", "age_gap", "number"];
const LINK_KINDS: [&str; 4] = ["order", "same_time", "birth", "occurrence"];

/// A call that did not answer: the run stops, and the claim is not judged.
pub type Failed = String;

async fn generate(
    zai: &Zai,
    phase: &str,
    user: &str,
    think: bool,
    max_tokens: u32,
) -> Result<oicp_client::zai::Reply, Failed> {
    crate::served::called(crate::served::PROVE);
    zai.generate(phase, &PROMPTS.reader, user, think, max_tokens)
        .await
}

/// `propose`: the reader over the whole source, reasoning, 32,768 tokens.
pub async fn propose(zai: &Zai, book: &str, claim: &str) -> Result<Option<Value>, Failed> {
    let user = fill(&PROMPTS.propose, &[("book", book), ("claim", claim)]);
    let r = generate(zai, "propose", &user, true, 32768).await?;
    Ok(parse_json(&r.content, '{'))
}

/// `be.letter` on a backend with no logprobs: thinking off, 64 tokens, the
/// first letter said a one-hot vote. An empty answer is the empty string,
/// which Python finds `in letters`: a vote for none.
async fn letter(zai: &Zai, user: &str, letters: &str) -> Result<(Option<Vec<f64>>, f64), Failed> {
    let r = generate(zai, "letter", user, false, 64).await?;
    let said: String = r
        .content
        .trim()
        .trim_matches(['*', '.', ':', '(', ')', ' '])
        .chars()
        .take(1)
        .collect();
    let probs = letters.contains(said.as_str()).then(|| {
        letters
            .chars()
            .map(|l| if said == l.to_string() { 1.0 } else { 0.0 })
            .collect()
    });
    Ok((probs, r.latency_s))
}

/// `choose`: a forced choice, its options rotated (up to three cyclic
/// shifts) and the votes averaged.
async fn choose(
    zai: &Zai,
    question: &str,
    passage: &str,
    options: &[String],
) -> Result<Value, Failed> {
    let n = options.len();
    let letters: String = "ABCDEFGH".chars().take(n).collect();
    let listed: Vec<String> = letters.chars().map(|l| l.to_string()).collect();
    let (mut acc, mut by_rot, mut lat) = (vec![0.0; n], Vec::new(), Vec::new());
    for s in 0..n.min(3) {
        let order: Vec<usize> = (0..n).map(|i| (i + s) % n).collect();
        let listing: Vec<String> = order
            .iter()
            .enumerate()
            .map(|(k, &i)| format!("{}: {}", listed[k], options[i]))
            .collect();
        let user = format!(
            "PASSAGE:\n{passage}\n\n{question}\n{}\nAnswer with one letter: {}.",
            listing.join("\n"),
            listed.join(", ")
        );
        let (probs, latency) = letter(zai, &user, &letters).await?;
        lat.push(json!(latency));
        let Some(probs) = probs else {
            by_rot.push(Value::Null);
            continue;
        };
        let mut row = vec![0.0; n];
        for (k, &i) in order.iter().enumerate() {
            row[i] = probs[k];
            acc[i] += probs[k];
        }
        by_rot.push(json!(row));
    }
    let used = by_rot.iter().filter(|r| !r.is_null()).count();
    let p = (used > 0).then(|| acc.iter().map(|a| a / used as f64).collect::<Vec<f64>>());
    Ok(json!({"options": options, "p": p, "by_rotation": by_rot, "latency_s": lat}))
}

/// `_question`: what the verifier is asked of a value step.
fn question(st: &Map<String, Value>, prop: &Map<String, Value>) -> String {
    let e = label(prop, st.get("event"), "the event");
    let a = label(prop, st.get("anchor"), "the earlier event");
    match st.get("gives").and_then(Value::as_str).unwrap_or_default() {
        "date" => format!("What date does it give for: {e}?"),
        "offset" => format!("How long after or before {a} was {e}?"),
        "weekday" => format!("On what day of the week was {e}?"),
        "age" => format!("How old was {} at {e}?", get_or(st, "person", "the person")),
        "age_gap" => format!(
            "By how many years is {} younger or older than {}?",
            get_or(st, "person", "the one"),
            get_or(st, "other", "the other")
        ),
        _ => format!(
            "How many {} does it state?",
            label(prop, st.get("quantity"), "of what is counted")
        ),
    }
}

/// `_ask_step`: a step's receipts (its quote in the source, its words in
/// its quote) and an independent reading of its passage.
async fn ask_step(
    zai: &Zai,
    st: &Map<String, Value>,
    prop: &Map<String, Value>,
    normed: &Normed,
) -> Result<Value, Failed> {
    let g = st.get("gives");
    let mut rec = Map::new();
    rec.insert("gives".into(), g.cloned().unwrap_or(Value::Null));
    rec.insert(
        "quote".into(),
        st.get("quote").cloned().unwrap_or(Value::Null),
    );
    rec.insert(
        "words".into(),
        st.get("words").cloned().unwrap_or(Value::Null),
    );
    let gives = g.and_then(Value::as_str).unwrap_or_default();
    let is_value = VALUE_KINDS.contains(&gives);
    if !is_value && !LINK_KINDS.contains(&gives) {
        rec.insert(
            "fail".into(),
            json!(format!("gives {} outside the closed set", py_repr(g))),
        );
        return Ok(Value::Object(rec));
    }
    let quote = st.get("quote").and_then(Value::as_str).unwrap_or_default();
    let Some(win) = window(normed, quote) else {
        rec.insert("fail".into(), json!("quote not in the source"));
        return Ok(Value::Object(rec));
    };
    rec.insert("window".into(), json!(win));
    if is_value {
        let words = st.get("words");
        if truthy(words) && !located_in(words.and_then(Value::as_str).unwrap_or_default(), quote) {
            rec.insert("fail".into(), json!("its words not in its quote"));
            return Ok(Value::Object(rec));
        }
        let form = PROMPTS.forms[gives].as_str().unwrap_or_default();
        let user = fill(
            &PROMPTS.verify,
            &[
                ("window", &win),
                ("question", &question(st, prop)),
                ("form", form),
            ],
        );
        let r = generate(zai, "verify", &user, false, 300).await?;
        rec.insert("verifier".into(), reading_or_none(&r.content));
        return Ok(Value::Object(rec));
    }
    let e = label(prop, st.get("event"), "the event");
    let a = label(prop, st.get("anchor"), "the other event");
    let choice = if gives == "order" {
        choose(
            zai,
            "Which happened first, according to this passage?",
            &win,
            &[a, e],
        )
        .await?
    } else {
        let q = match gives {
            "same_time" => {
                format!("Does this passage say that {e} happened on the same day as {a}?")
            }
            "birth" => format!(
                "Does this passage say that {e} is the birth of {}?",
                get_or(st, "person", "the person")
            ),
            _ => format!(
                "Does this passage tell of an instance of {}?",
                label(prop, st.get("quantity"), "what is counted")
            ),
        };
        choose(zai, &q, &win, &["yes".into(), "no".into()]).await?
    };
    rec.insert("choice".into(), choice);
    Ok(Value::Object(rec))
}

/// `_ask_claim`: an independent reading of what the claim itself states.
async fn ask_claim(zai: &Zai, claim: &str, prop: &Map<String, Value>) -> Result<Value, Failed> {
    let t = obj(prop.get("target"));
    let k = t.get("kind").and_then(Value::as_str).unwrap_or_default();
    if k == "order" {
        let ev = obj(prop.get("events"));
        let named = |end: &str| {
            py_str(Some(
                &table_get(&ev, t.get(end))
                    .unwrap_or_else(|| t.get(end).cloned().unwrap_or(Value::Null)),
            ))
        };
        let choice = choose(
            zai,
            "Read only this sentence's own words: which does it put first?",
            &format!("CLAIM: \"{claim}\""),
            &[named("first"), named("second")],
        )
        .await?;
        return Ok(json!({ "choice": choice }));
    }
    let form = match k {
        "duration" => "{\"n\": <number>, \"unit\": \"day | week | month | year\"}",
        "date" => PROMPTS.forms["date"].as_str().unwrap_or_default(),
        "age" | "count" => "{\"n\": <number>}",
        _ => return Ok(json!({})),
    };
    let user = format!(
        "CLAIM: \"{claim}\"\n\nWhat {k} does this sentence itself state? Answer with JSON only: \
         {}, \"hedge\": null | \"about\" | \"nearly\" | \"more than\" | \"less than\"}}, or {{\"none\": true}}.",
        &form[..form.len() - 1]
    );
    let r = generate(zai, "claim", &user, false, 200).await?;
    Ok(json!({ "verifier": reading_or_none(&r.content) }))
}

/// `ask`: every call one claim needs after its proposal, the ledger
/// `decide` reads. The proposal's steps are kept as `ask` keeps them: the
/// objects among them, at most twelve.
pub async fn ask(
    zai: &Zai,
    prop: &mut Value,
    claim: &str,
    normed: &Normed,
) -> Result<Value, Failed> {
    let Some(p) = prop.as_object_mut() else {
        return Ok(json!({"steps": [], "claim": {}, "fail": "no proposal"}));
    };
    let Some(t) = p.get("target").and_then(Value::as_object).cloned() else {
        return Ok(json!({"steps": [], "claim": {}, "fail": "no proposal"}));
    };
    match t.get("kind").and_then(Value::as_str) {
        Some("verdict") => {
            let a = obj(p.get("answer"));
            let qs: Vec<String> = a
                .get("quotes")
                .and_then(Value::as_array)
                .map(|q| {
                    q.iter()
                        .filter_map(Value::as_str)
                        .map(String::from)
                        .collect()
                })
                .unwrap_or_default();
            let located: Vec<bool> = qs.iter().map(|q| quoted(q, normed)).collect();
            let field = |k: &str| a.get(k).cloned().unwrap_or(Value::Null);
            return Ok(json!({"steps": [], "claim": {}, "verdict": {
                "about": field("about"), "verdict": field("verdict"), "says": field("says"),
                "quotes": qs, "located": located,
            }}));
        }
        Some("statement") => {
            // `distil_statement`: elimination, the platform fold's and out
            // of this slice. Nothing is read; `prove` names it.
            return Ok(json!({"steps": [], "claim": {}, "statement": {}}));
        }
        _ => {}
    }
    let steps: Vec<Value> = p
        .get("steps")
        .and_then(Value::as_array)
        .map(|s| {
            s.iter()
                .filter(|x| x.is_object())
                .take(12)
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    p.insert("steps".into(), Value::Array(steps.clone()));
    let p = &*p;
    // ThreadPoolExecutor(8) maps them in order; the backend's own gate
    // holds four in flight.
    let asked = join_all(steps.iter().map(|st| {
        ask_step(
            zai,
            st.as_object().expect("kept steps are objects"),
            p,
            normed,
        )
    }))
    .await;
    let steps = asked.into_iter().collect::<Result<Vec<Value>, Failed>>()?;
    let claim = ask_claim(zai, claim, p).await?;
    Ok(json!({"steps": steps, "claim": claim}))
}

/// `second_reading`, over the passages the reader's steps quote (the
/// frozen instrument's view): the target's value asked without the
/// reader's answer or the claim's, reasoning, 32,768 tokens; "unread"
/// when the reasoning ran past its budget and no answer came.
pub async fn second_reading(zai: &Zai, prop: &Value, normed: &Normed) -> Result<Value, Failed> {
    let empty = Map::new();
    let p = prop.as_object().unwrap_or(&empty);
    let (t, ev, qs) = (
        obj(p.get("target")),
        obj(p.get("events")),
        obj(p.get("quantities")),
    );
    let e = |k: &str| match table_get(&ev, t.get(k)) {
        Some(v) => py_str(Some(&v)),
        None if truthy(t.get(k)) => py_str(t.get(k)),
        None => "the event".to_string(),
    };
    let k = t.get("kind").and_then(Value::as_str).unwrap_or_default();
    let asked = match k {
        "duration" => Some((
            format!("how long was it from {} to {}?", e("from"), e("to")),
            "{\"duration\": {\"n\": <number>, \"unit\": \"day | week | month | year\"}}",
        )),
        "date" => Some((
            format!("on what date was {}?", e("event")),
            "{\"date\": {\"year\": <or null>, \"month\": <1-12>, \"day\": <or null>}}",
        )),
        "age" => Some((
            format!("how old was {} at {}?", py_str(t.get("person")), e("event")),
            "{\"age\": <whole years>}",
        )),
        "count" => {
            let names: Vec<String> = t
                .get("quantities")
                .and_then(Value::as_array)
                .map(|q| {
                    q.iter()
                        .map(|q| {
                            py_str(Some(&table_get(&qs, Some(q)).unwrap_or_else(|| q.clone())))
                        })
                        .collect()
                })
                .unwrap_or_default();
            let combine = match t.get("combine") {
                None => "single".to_string(),
                some => py_str(some),
            };
            let of = if combine == "single" {
                String::new()
            } else {
                format!(" ({combine} of these)")
            };
            Some((
                format!("how many: {}{of}?", names.join(", ")),
                "{\"count\": <number>}",
            ))
        }
        "order" => Some((
            format!(
                "which came first: E1 ({}) or E2 ({})?",
                e("first"),
                e("second")
            ),
            "{\"order\": {\"first\": \"<E1 or E2>\"}}",
        )),
        _ => None,
    };
    let mut wins: Vec<String> = Vec::new();
    for st in p
        .get("steps")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let quote = st.get("quote").and_then(Value::as_str).unwrap_or_default();
        if let Some(w) = window(normed, quote).filter(|w| !w.is_empty()) {
            if !wins.contains(&w) {
                wins.push(w);
            }
        }
    }
    let Some((question, form)) = asked.filter(|_| !wins.is_empty()) else {
        return Ok(json!({"reading": null, "why": "nothing to read"}));
    };
    let user = fill(
        &PROMPTS.second,
        &[
            ("view", "PASSAGES (from one source, in its order)"),
            ("passages", &wins.join("\n\n---\n\n")),
            ("question", &question),
            ("form", form),
        ],
    );
    let r = generate(zai, "second", &user, true, 32768).await?;
    if r.content.trim().is_empty() {
        return Ok(
            json!({"reading": null, "why": "unread", "stop": r.stop_type, "latency_s": r.latency_s}),
        );
    }
    let mut a = parse_json(&r.content, '{')
        .filter(|v| truthy(Some(v)))
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    if k == "order" {
        if let Some(Value::Object(o)) = a.get("order") {
            let first = if o.get("first") == Some(&json!("E1")) {
                t.get("first")
            } else {
                t.get("second")
            };
            a = json!({"order": {"first": first.cloned().unwrap_or(Value::Null)}})
                .as_object()
                .cloned()
                .unwrap_or_default();
        }
    }
    let reading = if truthy(a.get("none")) {
        Value::Null
    } else {
        Value::Object(a)
    };
    Ok(json!({"reading": reading, "latency_s": r.latency_s}))
}

#[cfg(test)]
#[path = "prove_calls_tests.rs"]
mod tests;
