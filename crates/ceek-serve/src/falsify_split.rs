// SPDX-License-Identifier: AGPL-3.0-or-later
//! The splitter the falsifier line cuts its shown passages with: zoracite's
//! `explorations/support-judgment/pipeline/splitter.py`, its `ranges_v3`
//! (the platform's `sentence_ranges/2` walk with stage 0b's fixes, a blank
//! line ending a sentence), `indexed`, `resegment` and `paragraph`, moved
//! unchanged in behaviour. Offsets are code points, as there; character
//! classes are Python's `str` predicates ([`py`]).

/// Python's `str` predicates on one character, where Rust's differ.
pub(crate) mod py {
    /// `str.isspace`: Unicode white space and the four separators
    /// U+001C-U+001F, which Rust's `char::is_whitespace` leaves out.
    pub fn space(c: char) -> bool {
        c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
    }

    /// `str.isalpha`.
    pub fn alpha(c: char) -> bool {
        c.is_alphabetic()
    }

    /// `str.isupper` on one character.
    pub fn upper(c: char) -> bool {
        c.is_uppercase()
    }

    /// `str.isdigit`: numerals, without the vulgar fractions and the
    /// number forms (Roman numeral letters), which Python counts numeric
    /// only.
    pub fn digit(c: char) -> bool {
        c.is_numeric()
            && !('\u{bc}'..='\u{be}').contains(&c)
            && !('\u{2150}'..='\u{218f}').contains(&c)
    }

    /// `str.isalnum` on one character.
    pub fn alnum(c: char) -> bool {
        c.is_alphabetic() || c.is_numeric()
    }

    /// `str.lower`.
    pub fn lower(s: &str) -> String {
        s.to_lowercase()
    }

    /// `" ".join(s.split())`: white space runs as one space, the ends
    /// trimmed.
    pub fn collapse(s: &str) -> String {
        s.split(space)
            .filter(|w| !w.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// `s.rstrip()`.
    pub fn rstrip(s: &str) -> &str {
        s.trim_end_matches(space)
    }
}

const CITING_ABBREVIATIONS: &[&str] = &[
    "p", "pp", "ch", "chap", "vol", "fig", "sec", "no", "art", "para", "al", "ed", "eds", "cf",
];
const TITLES: &[&str] = &[
    "mr", "mrs", "messrs", "dr", "st", "sr", "jr", "rev", "hon", "capt", "col", "gen", "lieut",
    "esq", "prof", "mt", "ft", "viz", "vs", "ibid", "esp", "etc",
];
const MONEY: &[&str] = &[
    "s", "d", "l", "lb", "lbs", "oz", "cwt", "qr", "qrs", "dwt", "gr",
];
const SOFT: &[&str] = &["etc", "cent", "viz", "esp"];
const OPENER_WORDS: &str = "the a an it this that these those there then thus but and or so yet if when while as in \
on at by for from to of with without since after before though although however hence therefore he she they \
we i you his her their its our my one no not nor all every each some any such what which who whom whose why how \
where let do does did is was were are be being have has had can could will would shall should may might must \
upon among besides moreover nay whether either neither both several many most much few";
const COMMON_SHORT_MORE: &str = "it him them us me her men man time land work works part all good done same \
use means way end life law laws war god said place case cause power right rights state ages years year \
day days sea gold coin";

fn closer(c: char) -> bool {
    "\"')]”’".contains(c)
}

fn opener(c: char) -> bool {
    "\"“([".contains(c)
}

fn opens(word: &str) -> bool {
    OPENER_WORDS.split_whitespace().any(|w| w == word)
}

fn common_short(word: &str) -> bool {
    opens(word) || COMMON_SHORT_MORE.split_whitespace().any(|w| w == word)
}

/// `^[IVXLC]+$`.
fn roman(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| "IVXLC".contains(c))
}

/// `^\d+(st|nd|rd|th|d)$`, any case.
fn ordinal(tok: &str) -> bool {
    let digits = tok.chars().take_while(|&c| py::digit(c)).count();
    let rest: String = tok.chars().skip(digits).collect::<String>().to_lowercase();
    digits > 0 && ["st", "nd", "rd", "th", "d"].contains(&rest.as_str())
}

/// `^\d+([a-z]+)$`'s letters, on a lowered token.
fn money_suffix(low: &str) -> Option<String> {
    let digits = low.chars().take_while(|&c| py::digit(c)).count();
    let rest: String = low.chars().skip(digits).collect();
    (digits > 0 && !rest.is_empty() && rest.chars().all(|c| c.is_ascii_lowercase())).then_some(rest)
}

fn word_before(chars: &[char], i: usize) -> String {
    let mut a = i;
    while a > 0 && py::alpha(chars[a - 1]) {
        a -= 1;
    }
    chars[a..i].iter().collect()
}

fn push_trimmed(chars: &[char], mut a: usize, mut b: usize, out: &mut Vec<(usize, usize)>) {
    while a < b && py::space(chars[a]) {
        a += 1;
    }
    while b > a && py::space(chars[b - 1]) {
        b -= 1;
    }
    if a < b {
        out.push((a, b));
    }
}

fn ends_v2(chars: &[char], i: usize) -> bool {
    let n = chars.len();
    let lone_capital = i >= 1
        && py::upper(chars[i - 1])
        && (i == 1 || !py::alnum(chars[i - 2]))
        && chars[i] == '.';
    if lone_capital {
        return false;
    }
    let mut j = i + 1;
    while j < n && closer(chars[j]) {
        j += 1;
    }
    if j == n {
        return true;
    }
    if !py::space(chars[j]) {
        return false;
    }
    while j < n && py::space(chars[j]) {
        j += 1;
    }
    if j < n
        && chars[j].is_ascii_digit()
        && CITING_ABBREVIATIONS.contains(&py::lower(&word_before(chars, i)).as_str())
    {
        return false;
    }
    j == n || py::upper(chars[j]) || chars[j].is_ascii_digit() || opener(chars[j])
}

fn token_before(chars: &[char], i: usize) -> (String, usize) {
    let mut a = i;
    while a > 0 && py::alnum(chars[a - 1]) {
        a -= 1;
    }
    (chars[a..i].iter().collect(), a)
}

fn next_word(chars: &[char], j: usize) -> String {
    let mut b = j;
    while b < chars.len() && py::alpha(chars[b]) {
        b += 1;
    }
    chars[j..b].iter().collect()
}

fn ends_v3(chars: &[char], i: usize) -> bool {
    if !ends_v2(chars, i) {
        return false;
    }
    if chars[i] != '.' {
        return true;
    }
    let n = chars.len();
    let mut j = i + 1;
    while j < n && closer(chars[j]) {
        j += 1;
    }
    if j == n {
        return true;
    }
    let mut k = j;
    while k < n && py::space(chars[k]) {
        k += 1;
    }
    if k == n {
        return true;
    }
    let (tok, a) = token_before(chars, i);
    let low = py::lower(&tok);
    let nxt = next_word(chars, k);
    let opens = opens(&py::lower(&nxt));
    let Some(first) = tok.chars().next() else {
        return true;
    };
    let all = |f: fn(char) -> bool| tok.chars().all(f);
    // Initials: "H. H. Asquith", "W.H.", "Th. Hobbes", "Wm. Petty".
    if py::upper(first) && tok.chars().count() <= 2 && !all(py::digit) && !roman(&tok) && !opens {
        return false;
    }
    if TITLES.contains(&low.as_str()) && !(SOFT.contains(&low.as_str()) && opens) {
        return false;
    }
    // A short abbreviation before a number: "Sect. 1.", "Exod. 20", "lib. i.".
    if all(py::alpha)
        && tok.chars().count() <= 6
        && !common_short(&low)
        && (py::digit(chars[k])
            || (["lib", "sect", "chap", "ch"].contains(&low.as_str()) && py::alpha(chars[k])))
    {
        return false;
    }
    // A reference inside brackets: "(Gen. 3. 5.)".
    if all(py::digit) && py::digit(chars[k]) && open_bracket(chars, a) {
        return false;
    }
    // "No. 5", "No. V", "Nos. 3".
    if (low == "no" || low == "nos") && py::upper(first) && (py::digit(chars[k]) || roman(&nxt)) {
        return false;
    }
    // Old money and weights: a stop only before a sentence opener.
    if money_suffix(&low).is_some_and(|m| MONEY.contains(&m.as_str())) {
        return opens;
    }
    if MONEY.contains(&low.as_str()) && digit_before(chars, a) {
        return opens;
    }
    if low == "cent"
        && (py::lower(&word_before(chars, a.saturating_sub(1))) == "per" || per_before(chars, a))
    {
        return opens;
    }
    // Ordinals and regnal years: "the 25th of Edward III. was".
    if ordinal(&tok) && !opens {
        return false;
    }
    if roman(&tok) && name_before(chars, a) && !opens {
        return false;
    }
    true
}

fn open_bracket(chars: &[char], a: usize) -> bool {
    let mut depth = 0;
    for &c in chars[a.saturating_sub(60)..a].iter().rev() {
        if c == ')' {
            depth += 1;
        } else if c == '(' {
            if depth == 0 {
                return true;
            }
            depth -= 1;
        }
    }
    false
}

fn digit_before(chars: &[char], a: usize) -> bool {
    let mut b = a;
    while b > 0 && (chars[b - 1] == ' ' || chars[b - 1] == ':') {
        b -= 1;
    }
    b > 0 && py::digit(chars[b - 1])
}

fn per_before(chars: &[char], a: usize) -> bool {
    let mut b = a;
    while b > 0 && py::space(chars[b - 1]) {
        b -= 1;
    }
    py::lower(&chars[b.saturating_sub(3)..b].iter().collect::<String>()) == "per"
}

fn name_before(chars: &[char], a: usize) -> bool {
    let mut b = a;
    while b > 0 && py::space(chars[b - 1]) {
        b -= 1;
    }
    word_before(chars, b).chars().next().is_some_and(py::upper)
}

fn blank_line_at(chars: &[char], i: usize) -> bool {
    let mut j = i + 1;
    while j < chars.len() && " \t\r".contains(chars[j]) {
        j += 1;
    }
    j < chars.len() && chars[j] == '\n'
}

/// `ranges_v3`: the walk, a blank line ending a sentence whatever precedes
/// it.
pub fn ranges_v3(chars: &[char]) -> Vec<(usize, usize)> {
    let (mut out, mut start, mut i, n) = (Vec::new(), 0, 0, chars.len());
    while i < n {
        let c = chars[i];
        if c == '\n' && blank_line_at(chars, i) {
            push_trimmed(chars, start, i, &mut out);
            while i < n && py::space(chars[i]) {
                i += 1;
            }
            start = i;
            continue;
        }
        if ".!?".contains(c) && ends_v3(chars, i) {
            let mut end = i + 1;
            while end < n && closer(chars[end]) {
                end += 1;
            }
            push_trimmed(chars, start, end, &mut out);
            start = end;
            i = end;
            continue;
        }
        i += 1;
    }
    push_trimmed(chars, start, n, &mut out);
    out
}

/// `str.splitlines(keepends=True)`'s line ends.
fn line_end(chars: &[char], i: usize) -> Option<usize> {
    match chars[i] {
        '\r' if chars.get(i + 1) == Some(&'\n') => Some(i + 2),
        '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{1c}' | '\u{1d}' | '\u{1e}' | '\u{85}'
        | '\u{2028}' | '\u{2029}' => Some(i + 1),
        _ => None,
    }
}

fn marks(line: &[char], kind: &str) -> bool {
    let line: String = line.iter().collect();
    let t = line.trim_start_matches(py::space);
    t.starts_with("***")
        && t.trim_start_matches('*')
            .trim_start_matches(py::space)
            .starts_with(kind)
        && t.to_uppercase().contains("GUTENBERG")
}

/// `body`: the code points of the work, a Gutenberg wrapper left out, as
/// the index does ([`crate::sentence_index::wrapper::body`], in bytes).
pub fn body(chars: &[char]) -> (usize, usize) {
    let (mut start, end, mut at) = (0, chars.len(), 0);
    while at < chars.len() {
        let mut j = at;
        let next = loop {
            if j == chars.len() {
                break j;
            }
            if let Some(e) = line_end(chars, j) {
                break e;
            }
            j += 1;
        };
        let line = &chars[at..next];
        if start == 0 && marks(line, "START OF") {
            start = next;
        } else if marks(line, "END OF") && at >= start {
            return (start, at);
        }
        at = next;
    }
    (start, end)
}

/// `indexed(text, ranges_v3(text))`: the sentences clipped to the work.
pub fn indexed(chars: &[char]) -> Vec<(usize, usize)> {
    let (a0, b0) = body(chars);
    let mut out = Vec::new();
    for (a, b) in ranges_v3(chars) {
        if a0 <= a && b <= b0 {
            out.push((a, b));
            continue;
        }
        push_trimmed(chars, a.max(a0), b.min(b0), &mut out);
    }
    out
}

fn has_blank(chars: &[char]) -> bool {
    let s: Vec<char> = chars.iter().copied().filter(|&c| c != '\r').collect();
    s.windows(2).any(|w| w == ['\n', '\n'])
}

/// `whole_paragraph`: `chars[a..b]` stands as a paragraph by itself.
fn whole_paragraph(chars: &[char], a: usize, b: usize) -> bool {
    let n = chars.len();
    let before = a == 0
        || has_blank(&chars[a.saturating_sub(4)..a])
        || chars[..a].iter().all(|&c| py::space(c));
    let after =
        b == n || has_blank(&chars[b..(b + 4).min(n)]) || chars[b..].iter().all(|&c| py::space(c));
    before && after
}

/// `bisect_right(starts, x) - 1`, at least 0.
fn at_or_before(rs: &[(usize, usize)], x: usize) -> usize {
    rs.partition_point(|r| r.0 <= x).saturating_sub(1)
}

/// `resegment`: the hit `a..b` re-cut, the union of the sentences that
/// overlap it; a sentence standing as a whole paragraph is dropped when
/// another remains.
pub fn resegment(chars: &[char], rs: &[(usize, usize)], a: usize, b: usize) -> (usize, usize) {
    let mut over = Vec::new();
    let mut k = at_or_before(rs, a);
    while k < rs.len() && rs[k].0 < b {
        if rs[k].1 > a {
            over.push(rs[k]);
        }
        k += 1;
    }
    if over.is_empty() {
        return (a, b);
    }
    let kept: Vec<_> = over
        .iter()
        .copied()
        .filter(|&(x, y)| !whole_paragraph(chars, x, y))
        .collect();
    let kept = if kept.is_empty() { over } else { kept };
    (kept[0].0, kept[kept.len() - 1].1)
}

fn rfind_blank(chars: &[char], end: usize) -> Option<usize> {
    (0..end.saturating_sub(1))
        .rev()
        .find(|&i| chars[i] == '\n' && chars[i + 1] == '\n')
}

fn find_blank(chars: &[char], from: usize) -> Option<usize> {
    (from..chars.len().saturating_sub(1)).find(|&i| chars[i] == '\n' && chars[i + 1] == '\n')
}

/// `paragraph`: the paragraph holding `a..b` (blank lines bound it),
/// widened by whole sentences around the hit up to `cap` when longer.
pub fn paragraph(
    chars: &[char],
    rs: &[(usize, usize)],
    a: usize,
    b: usize,
    cap: usize,
) -> (usize, usize) {
    let s = rfind_blank(chars, a).map_or(0, |i| i + 2);
    let e = find_blank(chars, b).unwrap_or(chars.len());
    if e.saturating_sub(s) <= cap {
        return (s, e);
    }
    let (mut i, mut j) = (at_or_before(rs, a), at_or_before(rs, b.saturating_sub(1)));
    loop {
        let mut grew = false;
        if i > 0 && rs[i - 1].0 >= s && rs[j].1 - rs[i - 1].0 <= cap {
            i -= 1;
            grew = true;
        }
        if j + 1 < rs.len() && rs[j + 1].1 <= e && rs[j + 1].1 - rs[i].0 <= cap {
            j += 1;
            grew = true;
        }
        if !grew {
            break;
        }
    }
    (rs[i].0.min(a), rs[j].1.max(b))
}
