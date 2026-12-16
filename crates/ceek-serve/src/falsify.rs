// SPDX-License-Identifier: AGPL-3.0-or-later
//! `judge/falsify` (zoracite order c5-facts, row F1): the falsifier line,
//! the attested judgement that can flag a fact a proof cannot reach. A
//! claim is judged on what the library's sentence search shows, and a
//! contradiction stands only when it quotes the cited passage word for
//! word and the judge, shown that passage alone, contradicts again.
//!
//! corpus-engine-core's own, not ported: the line c5-facts F0 read on S2
//! (`explorations/support-judgment/diagnosis/falsifier_books.py --order
//! search --judge-tokens 8192 --confirm`), moved unchanged in behaviour:
//!
//! - **composed:** the claim's sentence search at depth 200 in search
//!   order, the first 8 passages ([`shown`]: each hit re-cut by
//!   [`falsify_split`], widened to its paragraph capped at 1,200 code
//!   points, overlapping windows merged into the first), J6's judge
//!   ([`judged`]), and the quote repair where the judge said contradicts
//!   without a quote the passage holds;
//! - **rescue,** on a claim the composed stage left not contradicted: three
//!   falsifier queries, each searched at depth 50, the pool deduplicated
//!   and shown and judged the same way; it can only flag;
//! - **confirm:** a flag stands only when the judge, shown the cited
//!   passage alone, contradicts again.
//!
//! The Python's arithmetic floor (a figure the passages' own figures yield
//! by derivation, said supported whatever the judge answered) is left out:
//! it fired on none of the 571 development and S2 rows F0 read
//! (`composed_why`, `rescue_why`), and the equivalence test holds that no
//! verdict moves without it.

use std::sync::LazyLock;

use async_trait::async_trait;
use oicp_client::zai::Zai;
use serde::Deserialize;
use serde_json::{Map, Value};
use unicode_normalization::UnicodeNormalization;

use crate::falsify_split::{self as split, py};

/// The rung's name on verify's reply.
pub const RUNG_FALSIFY: &str = "judge/falsify";
/// The composed stage's search depth.
pub const COMPOSED_DEPTH: usize = 200;
/// Each falsifier query's search depth.
pub const RESCUE_DEPTH: usize = 50;
/// Falsifier queries searched.
pub const QUERIES: usize = 3;
/// Passages shown the judge.
pub const SHOWN: usize = 8;
/// A paragraph longer than this is cut on whole sentences around the hit.
pub const PARAGRAPH_CAP: usize = 1200;
/// A hit with fewer words is never shown.
pub const MIN_WORDS: usize = 3;
/// J6's cap, its reasoning kept (F0: 2,048 capped 28% of replies).
pub const JUDGE_TOKENS: u32 = 8192;
const QUERY_TOKENS: u32 = 150;
const REPAIR_TOKENS: u32 = 200;

/// The line's prompts, verbatim from the Python (`to_cec_falsify.py`
/// wrote them).
#[derive(Deserialize)]
struct Prompts {
    judge_system: String,
    judge: String,
    tail: String,
    queries: String,
    repair: String,
}

static PROMPTS: LazyLock<Prompts> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../data/falsify_prompts.json"))
        .expect("data/falsify_prompts.json is the line's prompts")
});

/// A sentence search hit: its text, its document and where it stands
/// there, in code points.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Candidate {
    pub doc: String,
    pub range: (usize, usize),
    pub text: String,
}

/// A library text, with its sentences cut once.
pub struct Text {
    chars: Vec<char>,
    sentences: Vec<(usize, usize)>,
}

impl Text {
    pub fn new(text: &str) -> Self {
        let chars: Vec<char> = text.chars().collect();
        let sentences = split::indexed(&chars);
        Self { chars, sentences }
    }

    /// Its code points `a..b`, clipped to the text.
    pub fn slice(&self, (a, b): (usize, usize)) -> String {
        let n = self.chars.len();
        self.chars[a.min(n)..b.min(n)].iter().collect()
    }

    /// Its length in code points.
    pub fn len(&self) -> usize {
        self.chars.len()
    }

    /// Whether it holds no code point.
    pub fn is_empty(&self) -> bool {
        self.chars.is_empty()
    }

    /// Its code points.
    pub fn chars(&self) -> &[char] {
        &self.chars
    }

    /// `a..b` re-cut on the whole sentences that overlap it.
    pub fn whole_sentences(&self, (a, b): (usize, usize)) -> (usize, usize) {
        split::resegment(&self.chars, &self.sentences, a, b)
    }

    /// The paragraph holding `a..b`, cut on whole sentences around it when
    /// longer than `cap`.
    pub fn window(&self, (a, b): (usize, usize), cap: usize) -> (usize, usize) {
        split::paragraph(&self.chars, &self.sentences, a, b, cap)
    }
}

/// What the line searches and reads.
#[async_trait]
pub trait Library: Send + Sync {
    /// The sentence search's first `limit` hits for `query`, in its order.
    async fn search(&self, query: &str, limit: usize) -> Result<Vec<Candidate>, String>;
    /// The text a hit's `doc` names.
    fn text(&self, doc: &str) -> Option<&Text>;
}

/// A passage shown the judge.
#[derive(Debug, Clone, PartialEq)]
pub struct Shown {
    pub doc: String,
    pub range: (usize, usize),
    /// White space collapsed, as the judge reads it.
    pub text: String,
    /// The search ranks of the hits it holds.
    pub ranks: Vec<usize>,
}

/// The line's verdicts, as the Python names them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Supported,
    Contradicted,
    NotSay,
    CouldNotJudge,
}

impl Verdict {
    pub fn as_str(self) -> &'static str {
        match self {
            Verdict::Supported => "supported",
            Verdict::Contradicted => "contradicted",
            Verdict::NotSay => "not_say",
            Verdict::CouldNotJudge => "could_not_judge",
        }
    }
}

/// One judgement of a shown set.
#[derive(Debug, Clone, PartialEq)]
pub struct Judged {
    pub verdict: Verdict,
    /// Why, where the Python says (`unparsed`, `repaired`, …), else empty.
    pub why: String,
    /// The passage a contradiction cites.
    pub cited: Option<Shown>,
    /// The passage the judge names when it backs the claim (c5-facts F2:
    /// a supported claim carries its evidence, PL2).
    pub backing: Option<Shown>,
}

/// A stage: what it showed and how it was judged.
#[derive(Debug, Clone, PartialEq)]
pub struct Stage {
    pub shown: Vec<Shown>,
    pub judged: Judged,
}

/// The rescue, where it ran.
#[derive(Debug, Clone, PartialEq)]
pub enum Rescue {
    /// The queries call gave none.
    NoQueries,
    /// The queries found nothing.
    EmptyPool(Vec<String>),
    Judged(Vec<String>, Stage),
}

/// The line on one claim.
#[derive(Debug, Clone, PartialEq)]
pub struct Falsified {
    pub composed: Stage,
    pub rescue: Option<Rescue>,
    /// Contradicted when either stage contradicted, else the composed
    /// stage's verdict.
    pub found: Verdict,
    /// The second reading a found contradiction needs.
    pub confirm: Option<Judged>,
    /// The line's verdict: a found contradiction the confirm did not
    /// repeat is `not_say`.
    pub verdict: Verdict,
    /// The passage a standing contradiction cites.
    pub cited: Option<Shown>,
    /// The passage the composed stage's judge names as backing a supported
    /// claim.
    pub backing: Option<Shown>,
}

/// The line on `claim`, as asked (no citation is cleaned from it).
pub async fn falsify(zai: &Zai, library: &dyn Library, claim: &str) -> Result<Falsified, String> {
    let pool = library.search(claim, COMPOSED_DEPTH).await?;
    let shown_set = shown(library, &pool)?;
    let composed = Stage {
        judged: judged(zai, claim, &shown_set).await?,
        shown: shown_set,
    };
    let mut cited = composed.judged.cited.clone();
    let rescue = if composed.judged.verdict == Verdict::Contradicted {
        None
    } else {
        let r = rescue(zai, library, claim).await?;
        if let Rescue::Judged(_, stage) = &r {
            cited = stage.judged.cited.clone();
        }
        Some(r)
    };
    let rescued = match &rescue {
        Some(Rescue::Judged(_, stage)) => Some(stage.judged.verdict),
        _ => None,
    };
    let found = if composed.judged.verdict == Verdict::Contradicted
        || rescued == Some(Verdict::Contradicted)
    {
        Verdict::Contradicted
    } else {
        composed.judged.verdict
    };
    let (confirm, verdict) = match (found, &cited) {
        (Verdict::Contradicted, Some(c)) => {
            let again = judged(zai, claim, std::slice::from_ref(c)).await?;
            let v = if again.verdict == Verdict::Contradicted {
                Verdict::Contradicted
            } else {
                Verdict::NotSay
            };
            (Some(again), v)
        }
        _ => (None, found),
    };
    let cited = cited.filter(|_| verdict == Verdict::Contradicted);
    let backing = composed
        .judged
        .backing
        .clone()
        .filter(|_| verdict == Verdict::Supported);
    Ok(Falsified {
        composed,
        rescue,
        found,
        confirm,
        verdict,
        cited,
        backing,
    })
}

async fn rescue(zai: &Zai, library: &dyn Library, claim: &str) -> Result<Rescue, String> {
    let asked = fill(&PROMPTS.queries, &[("claim", claim)]);
    crate::served::called(crate::served::FALSIFY);
    let reply = zai
        .generate("queries", "", &asked, false, QUERY_TOKENS)
        .await?;
    let queries = match generated(&reply.content) {
        None => Vec::new(),
        Some(Value::Object(m)) => match m.get("queries") {
            Some(Value::Array(qs)) => qs.iter().map(py_str).collect(),
            Some(v) if !truthy(v) => Vec::new(),
            None => Vec::new(),
            Some(v) => return Err(format!("the falsifier queries are not a list: {v}")),
        },
        Some(v) => return Err(format!("the falsifier queries reply is not an object: {v}")),
    };
    if queries.is_empty() {
        return Ok(Rescue::NoQueries);
    }
    let mut pool: Vec<Candidate> = Vec::new();
    for q in queries.iter().take(QUERIES) {
        for c in library.search(q, RESCUE_DEPTH).await? {
            if !pool.iter().any(|p| p.doc == c.doc && p.range == c.range) {
                pool.push(c);
            }
        }
    }
    if pool.is_empty() {
        return Ok(Rescue::EmptyPool(queries));
    }
    let shown_set = shown(library, &pool)?;
    let judged = judged(zai, claim, &shown_set).await?;
    Ok(Rescue::Judged(
        queries,
        Stage {
            shown: shown_set,
            judged,
        },
    ))
}

/// The passages shown for a pool, in its order: each hit of at least
/// [`MIN_WORDS`] words re-cut and widened to its paragraph, a window that
/// overlaps an earlier one of its text merged into the first, until
/// [`SHOWN`] stand.
pub fn shown(library: &dyn Library, pool: &[Candidate]) -> Result<Vec<Shown>, String> {
    let mut out: Vec<Shown> = Vec::new();
    for (rank, c) in pool.iter().enumerate() {
        if words(&c.text) < MIN_WORDS {
            continue;
        }
        let t = library
            .text(&c.doc)
            .ok_or_else(|| format!("the library holds no text named {}", c.doc))?;
        if c.range.1 > t.chars.len() || c.range.0 > c.range.1 {
            return Err(format!("a hit outside its text: {} {:?}", c.doc, c.range));
        }
        let (a, b) = split::resegment(&t.chars, &t.sentences, c.range.0, c.range.1);
        let (a, b) = split::paragraph(&t.chars, &t.sentences, a, b, PARAGRAPH_CAP);
        match out
            .iter_mut()
            .find(|p| p.doc == c.doc && a < p.range.1 && p.range.0 < b)
        {
            Some(p) => {
                p.range = (a.min(p.range.0), b.max(p.range.1));
                p.text = t.slice(p.range);
                p.ranks.push(rank);
            }
            None => out.push(Shown {
                doc: c.doc.clone(),
                range: (a, b),
                text: t.slice((a, b)),
                ranks: vec![rank],
            }),
        }
        if out.len() >= SHOWN {
            break;
        }
    }
    for p in &mut out {
        p.text = py::collapse(&p.text);
    }
    Ok(out)
}

/// `[^\W\d_]{2,}`'s matches: runs of two letters or more.
fn words(text: &str) -> usize {
    let (mut n, mut run) = (0, 0);
    for c in text.chars().chain(std::iter::once(' ')) {
        if py::alpha(c) {
            run += 1;
        } else {
            n += usize::from(run >= 2);
            run = 0;
        }
    }
    n
}

/// J6's prompt for `shown`, `j5.prompt` verbatim.
pub fn prompt(claim: &str, shown: &[Shown]) -> String {
    let numbered: Vec<String> = shown
        .iter()
        .enumerate()
        .map(|(i, p)| format!("[{}] {}", i + 1, p.text))
        .collect();
    let text = PROMPTS
        .judge
        .replace("<<passages>>", &numbered.join("\n"))
        .replace("<<claim>>", claim);
    format!("{}\n{}", py::rstrip(&text), PROMPTS.tail)
}

/// One judgement of `shown`, and the quote repair where the judge said
/// contradicts with a passage but no quote that passage holds.
pub async fn judged(zai: &Zai, claim: &str, shown: &[Shown]) -> Result<Judged, String> {
    crate::served::called(crate::served::FALSIFY);
    let reply = zai
        .generate(
            "judge",
            &PROMPTS.judge_system,
            &prompt(claim, shown),
            true,
            JUDGE_TOKENS,
        )
        .await?;
    let a = parse(&reply.content).unwrap_or_default();
    let said = a.get("verdict").and_then(Value::as_str);
    let n = a.get("passage").and_then(py_int);
    let cited = n
        .filter(|&n| 1 <= n && n as usize <= shown.len())
        .map(|n| shown[n as usize - 1].clone());
    let (verdict, why) = match said {
        _ if a.is_empty() => (Verdict::CouldNotJudge, "unparsed"),
        Some("backs") => (Verdict::Supported, ""),
        Some("not_say") => (Verdict::NotSay, ""),
        Some("contradicts") => match &cited {
            Some(c) if verbatim(a.get("passage_figure"), &c.text) => (Verdict::Contradicted, ""),
            _ => (
                Verdict::NotSay,
                "contradicts without a quoted figure in the cited passage",
            ),
        },
        _ => (Verdict::CouldNotJudge, "unparsed"),
    };
    if let (Verdict::NotSay, Some("contradicts"), Some(c)) = (verdict, said, &cited) {
        let n = n.unwrap_or_default().to_string();
        let old = py_str(a.get("passage_figure").unwrap_or(&Value::Null));
        let asked = fill(
            &PROMPTS.repair,
            &[
                ("claim", claim),
                ("n", &n),
                ("passage", &c.text),
                ("old", &old),
            ],
        );
        crate::served::called(crate::served::FALSIFY);
        let reply = zai
            .generate("repair", "", &asked, false, REPAIR_TOKENS)
            .await?;
        let quote = match generated(&reply.content) {
            Some(Value::Object(m)) => m.get("quote").cloned(),
            _ => None,
        };
        if verbatim(quote.as_ref(), &c.text) {
            return Ok(Judged {
                verdict: Verdict::Contradicted,
                why: "repaired".into(),
                cited: cited.clone(),
                backing: None,
            });
        }
    }
    Ok(Judged {
        verdict,
        why: why.into(),
        backing: cited.clone().filter(|_| verdict == Verdict::Supported),
        cited: cited.filter(|_| verdict == Verdict::Contradicted),
    })
}

/// `<<name>>` placeholders filled in one pass, as Python's `str.format`
/// fills its fields.
fn fill(template: &str, fields: &[(&str, &str)]) -> String {
    let mut out = String::new();
    let mut rest = template;
    while let Some(at) = rest.find("<<") {
        out.push_str(&rest[..at]);
        let after = &rest[at + 2..];
        match fields
            .iter()
            .find(|(k, _)| after.starts_with(k) && after[k.len()..].starts_with(">>"))
        {
            Some((k, v)) => {
                out.push_str(v);
                rest = &after[k.len() + 2..];
            }
            None => {
                out.push_str("<<");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// `j5.parse`: the last brace group holding no brace that names
/// `"verdict"`, read as JSON.
pub fn parse(content: &str) -> Option<Map<String, Value>> {
    let b = content.as_bytes();
    let mut last = None;
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'{' {
            if let Some(len) = b[i + 1..].iter().position(|&c| c == b'{' || c == b'}') {
                let j = i + 1 + len;
                if b[j] == b'}' && content[i..=j].contains("\"verdict\"") {
                    last = Some(&content[i..=j]);
                    i = j + 1;
                    continue;
                }
            }
        }
        i += 1;
    }
    match serde_json::from_str(last?) {
        Ok(Value::Object(m)) => Some(m),
        _ => None,
    }
}

/// `calls.generate`'s reading of a reply: a code fence stripped, then the
/// JSON, else the widest brace group in it.
pub fn generated(raw: &str) -> Option<Value> {
    let mut s = raw.trim_matches(py::space);
    if let Some(r) = s.strip_prefix("```") {
        s = r
            .strip_prefix("json")
            .unwrap_or(r)
            .trim_start_matches(py::space);
    }
    if let Some(r) = s.strip_suffix("```") {
        s = r.trim_end_matches(py::space);
    }
    if let Ok(v) = serde_json::from_str(s) {
        return Some(v);
    }
    let (a, b) = (s.find('{')?, s.rfind('}')?);
    (a < b)
        .then(|| serde_json::from_str(&s[a..=b]).ok())
        .flatten()
}

/// `j5.plain`: NFKC, typographic quotes and dashes as plain ones, a
/// Gutenberg underscore dropped, white space collapsed, lower case.
pub fn plain(s: &str) -> String {
    let typo: String = s
        .nfkc()
        .filter_map(|c| match c {
            '\u{2018}' | '\u{2019}' => Some('\''),
            '\u{201c}' | '\u{201d}' => Some('"'),
            '\u{2014}' | '\u{2013}' => Some('-'),
            '_' => None,
            c => Some(c),
        })
        .collect();
    py::lower(&py::collapse(&typo))
}

/// `j5.verbatim`: the quote is the passage's words, typography aside,
/// an ellipsis joining pieces that stand in order.
pub fn verbatim(quote: Option<&Value>, text: &str) -> bool {
    let Some(q) = quote.filter(|q| truthy(q)) else {
        return false;
    };
    let t = plain(text);
    let q = plain(&py_str(q)).replace('\u{2026}', "...");
    let pieces: Vec<&str> = q
        .split("...")
        .flat_map(|p| p.split('\u{2026}'))
        .map(|p| p.trim_matches([' ', '\'', '"']))
        .filter(|p| !p.is_empty())
        .collect();
    let mut at = 0;
    for p in &pieces {
        match t[at..].find(p) {
            Some(k) => at += k + p.len(),
            None => return false,
        }
    }
    !pieces.is_empty()
}

/// Python's truth of a JSON value.
fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(m) => !m.is_empty(),
    }
}

/// `isinstance(n, int)`'s value: an integer, or a boolean as 1 or 0.
fn py_int(v: &Value) -> Option<i64> {
    match v {
        Value::Bool(b) => Some(i64::from(*b)),
        Value::Number(n) => n.as_i64(),
        _ => None,
    }
}

/// Python's `str()` of a JSON value.
fn py_str(v: &Value) -> String {
    match v {
        Value::Null => "None".into(),
        Value::Bool(true) => "True".into(),
        Value::Bool(false) => "False".into(),
        Value::String(s) => s.clone(),
        Value::Number(n) => match (n.as_i64(), n.as_f64()) {
            (Some(i), _) => i.to_string(),
            (None, Some(f)) if f.fract() == 0.0 && f.abs() < 1e16 => format!("{f:.1}"),
            _ => n.to_string(),
        },
        Value::Array(_) | Value::Object(_) => v.to_string(),
    }
}

#[cfg(test)]
#[path = "falsify_tests.rs"]
mod tests;
