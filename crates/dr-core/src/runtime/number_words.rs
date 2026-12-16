// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai svrn/crates/sovereign-core/src/runtime/number_words.rs@4b029d3d0
//! Numbers written in words, read to their values: the one reader the deep
//! research figure tokens (`deep_research::normalize_word_figures`) and the
//! verify specifics finder (`grounding::specifics`) share.
//!
//! A word is a cardinal ("forty", "thousand") or an ordinal ("fortieth"),
//! matched case-insensitively and whole-word; a hyphen compound counts only
//! when every part is one ("forty-eight", "twenty-first"). A phrase is a run
//! of them with an "and" between two ("eight hundred and fifty thousand"),
//! composed the standard way: a word under a hundred adds, "hundred"
//! multiplies what precedes it, and "thousand", "million", "billion" close a
//! group. A scale word with nothing before it counts one of itself
//! ("hundred" is 100). Deterministic, no model.

/// One word's value, and what kind of number word it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct NumberWord {
    pub value: u64,
    /// Hundred, thousand, million, billion: multiplicative.
    pub scale: bool,
    /// "first", "twentieth": an order, not a count.
    pub ordinal: bool,
}

/// The value of one number word. The vocabulary is closed over the
/// adversarial generator's NUMBER_WORDS/ORDINAL_WORDS
/// (`sovereign-eval/src/flywheel/generators/adversarial.rs`) with the
/// units/teens/tens ranges they imply, plus the scale words to a billion.
/// Ordinals carry their cardinal's value ("twentieth" is 20).
pub(crate) fn number_word_value(w: &str) -> Option<NumberWord> {
    let lower = w.to_ascii_lowercase();
    let (value, scale, ordinal) = match lower.as_str() {
        "one" => (1, false, false),
        "first" => (1, false, true),
        "two" => (2, false, false),
        "second" => (2, false, true),
        "three" => (3, false, false),
        "third" => (3, false, true),
        "four" => (4, false, false),
        "fourth" => (4, false, true),
        "five" => (5, false, false),
        "fifth" => (5, false, true),
        "six" => (6, false, false),
        "seven" => (7, false, false),
        "eight" => (8, false, false),
        "eighth" => (8, false, true),
        "nine" => (9, false, false),
        "ninth" => (9, false, true),
        "ten" => (10, false, false),
        "eleven" => (11, false, false),
        "twelve" => (12, false, false),
        "twelfth" => (12, false, true),
        "thirteen" => (13, false, false),
        "fourteen" => (14, false, false),
        "fifteen" => (15, false, false),
        "sixteen" => (16, false, false),
        "seventeen" => (17, false, false),
        "eighteen" => (18, false, false),
        "nineteen" => (19, false, false),
        "twenty" => (20, false, false),
        "thirty" => (30, false, false),
        "forty" => (40, false, false),
        "fifty" => (50, false, false),
        "sixty" => (60, false, false),
        "seventy" => (70, false, false),
        "eighty" => (80, false, false),
        "ninety" => (90, false, false),
        "hundred" => (100, true, false),
        "thousand" => (1_000, true, false),
        "million" => (1_000_000, true, false),
        "billion" => (1_000_000_000, true, false),
        other => return regular_ordinal(other),
    };
    Some(NumberWord {
        value,
        scale,
        ordinal,
    })
}

/// "sixth", "tenth", "fourteenth", "twentieth": a cardinal plus "th", or a
/// tens word with its "y" become "ieth".
fn regular_ordinal(lower: &str) -> Option<NumberWord> {
    let cardinal = match lower.strip_suffix("ieth") {
        Some(stem) => format!("{stem}y"),
        None => lower.strip_suffix("th")?.to_string(),
    };
    let w = number_word_value(&cardinal).filter(|w| !w.ordinal && !w.scale)?;
    Some(NumberWord { ordinal: true, ..w })
}

/// Whether `w` is a number word or a hyphen compound of them
/// ("fifty-eight", "twenty-first"); "state-of-the-art" is not.
pub(crate) fn is_number_word(w: &str) -> bool {
    w.split('-').all(|part| number_word_value(part).is_some())
}

/// A number phrase read from the front of a run of words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct NumberPhrase {
    /// How many of the words it took, its "and"s included.
    pub words: usize,
    pub value: u64,
    /// Whether any word of it is an ordinal ("twenty-first").
    pub ordinal: bool,
    /// Whether any word of it is a scale word ("a hundred" reads only then).
    pub scaled: bool,
}

/// The longest number phrase opening `words` (each a bare word, its
/// punctuation already cut), or `None` when the first is no number word or
/// the value overflows. An "and" belongs to the phrase only between two
/// number words: "twenty and more" is "twenty".
pub(crate) fn number_phrase<S: AsRef<str>>(words: &[S]) -> Option<NumberPhrase> {
    let mut parts: Vec<NumberWord> = Vec::new();
    let mut taken = 0;
    let mut i = 0;
    while i < words.len() {
        let w = words[i].as_ref();
        if is_number_word(w) {
            parts.extend(w.split('-').filter_map(number_word_value));
            i += 1;
            taken = i;
        } else if w.eq_ignore_ascii_case("and")
            && !parts.is_empty()
            && words.get(i + 1).is_some_and(|n| is_number_word(n.as_ref()))
        {
            i += 1;
        } else {
            break;
        }
    }
    if parts.is_empty() {
        return None;
    }
    let (mut total, mut group) = (0u64, 0u64);
    for p in &parts {
        if !p.scale {
            group = group.checked_add(p.value)?;
        } else if p.value == 100 {
            group = group.max(1).checked_mul(100)?;
        } else {
            total = total.checked_add(group.max(1).checked_mul(p.value)?)?;
            group = 0;
        }
    }
    Some(NumberPhrase {
        words: taken,
        value: total.checked_add(group)?,
        ordinal: parts.iter().any(|p| p.ordinal),
        scaled: parts.iter().any(|p| p.scale),
    })
}

/// Whether a phrase opening with `first` right after the word `prev` is
/// the magnitude of the digits before it ("$32 billion", "4.5 million"),
/// not a number of its own.
pub(crate) fn magnitude_of_digits(prev: Option<&str>, first: &str) -> bool {
    prev.is_some_and(|p| p.chars().any(|c| c.is_ascii_digit()))
        && first
            .split('-')
            .next()
            .and_then(number_word_value)
            .is_some_and(|w| w.scale)
}

/// Whether a lone "one" (no number word after it) is the pronoun rather than
/// the count, read from the words beside it, each bare and in any case. The
/// count "one" stands before the singular noun it counts ("one mint") or
/// opens a partitive over a set ("one of the two mints", "one of 51"); the
/// pronoun stands as a noun phrase of its own, so:
/// - the next word is a modal, a form of be/have/do, or a verb in its third
///   person "-s" ("one must", "one is", "one gives"; a singular noun after
///   the count rarely ends in a bare "-s": "-ss", "-us" and "-is" are kept
///   as nouns);
/// - "one another";
/// - "one of" before a word that opens no set ("a difference of structure,
///   one of degree"): the partitive count is "one of" + a determiner, a
///   possessive or a number;
/// - a determiner before it that the count never takes ("no one", "any one",
///   "every one", "each one", "this one", "which one").
pub(crate) fn pronoun_one(
    prev: Option<&str>,
    next: Option<&str>,
    after_next: Option<&str>,
) -> bool {
    const MODALS: &[&str] = &[
        "can", "cannot", "can't", "could", "may", "might", "must", "shall", "should", "will",
        "would", "need", "ought", "is", "was", "has", "had", "does", "did", "isn't", "wasn't",
        "doesn't", "another",
    ];
    const SET_OPENERS: &[&str] = &[
        "the", "these", "those", "its", "their", "his", "her", "our", "my", "your", "them", "us",
        "all", "both", "many", "several", "few", "each", "every", "such",
    ];
    const NOT_COUNTING: &[&str] = &["no", "any", "every", "each", "this", "which"];
    let low = |w: Option<&str>| w.map(|w| w.to_ascii_lowercase());
    let (prev, next, after) = (low(prev), low(next), low(after_next));
    if prev.as_deref().is_some_and(|p| NOT_COUNTING.contains(&p)) {
        return true;
    }
    let Some(next) = next else { return false };
    if MODALS.contains(&next.as_str()) {
        return true;
    }
    let third_person = next.len() > 3
        && next.ends_with('s')
        && !next.ends_with("ss")
        && !next.ends_with("us")
        && !next.ends_with("is")
        && next.chars().all(|c| c.is_ascii_alphabetic());
    if third_person {
        return true;
    }
    if next == "of" {
        return !after.is_some_and(|a| {
            SET_OPENERS.contains(&a.as_str())
                || is_number_word(&a)
                || a.chars().next().is_some_and(|c| c.is_ascii_digit())
        });
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pronoun "one" is told from the count by the words beside it
    /// (the SEP run of 2026-12-07 read "the answers one gives", "what one
    /// says", "one cannot", "is one of structure" as the figure 1).
    #[test]
    fn the_pronoun_one_is_told_from_the_count() {
        let pronoun = |p: Option<&str>, n: Option<&str>, a: Option<&str>| pronoun_one(p, n, a);
        assert!(pronoun(Some("answers"), Some("gives"), Some("to")));
        assert!(pronoun(Some("what"), Some("says"), Some("about")));
        assert!(pronoun(None, Some("cannot"), Some("adequately")));
        assert!(pronoun(Some("that"), Some("is"), Some("now")));
        assert!(pronoun(Some("is"), Some("of"), Some("structure")));
        assert!(pronoun(Some("no"), Some("knows"), None));
        assert!(pronoun(Some("one"), Some("another"), None));
        assert!(
            !pronoun(None, Some("of"), Some("the")),
            "one of the two mints"
        );
        assert!(!pronoun(Some("only"), Some("of"), Some("two")));
        assert!(!pronoun(Some("struck"), Some("mint"), Some("at")));
        assert!(!pronoun(Some("in"), Some("class"), Some("only")));
        assert!(
            !pronoun(Some("than"), None, None),
            "a lone count at the end stays"
        );
    }

    fn read(s: &str) -> Option<(usize, u64, bool)> {
        let words: Vec<&str> = s.split_whitespace().collect();
        number_phrase(&words).map(|p| (p.words, p.value, p.ordinal))
    }

    #[test]
    fn phrases_compose_by_scale() {
        assert_eq!(read("forty-eight thousand pins"), Some((2, 48_000, false)));
        assert_eq!(read("hundred years"), Some((1, 100, false)));
        assert_eq!(
            read("eight hundred and fifty thousand people"),
            Some((5, 850_000, false))
        );
        assert_eq!(read("one hundred thousand"), Some((3, 100_000, false)));
        assert_eq!(read("two thousand five hundred"), Some((4, 2_500, false)));
        assert_eq!(
            read("one million two hundred thousand"),
            Some((5, 1_200_000, false))
        );
        assert_eq!(read("twenty and more"), Some((1, 20, false)));
        assert_eq!(read("twenty-first year"), Some((1, 21, true)));
        assert_eq!(read("tenth part"), Some((1, 10, true)));
        assert_eq!(read("fortieth"), Some((1, 40, true)));
        assert_eq!(read("state-of-the-art"), None);
        assert_eq!(read("and ten"), None);
        assert!(magnitude_of_digits(Some("$32"), "billion"));
        assert!(magnitude_of_digits(Some("4.5"), "thousand"));
        assert!(!magnitude_of_digits(Some("4.5"), "twenty"));
        assert!(!magnitude_of_digits(Some("about"), "thousand"));
    }
}
