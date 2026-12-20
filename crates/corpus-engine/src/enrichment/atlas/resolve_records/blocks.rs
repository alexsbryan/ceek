// SPDX-License-Identifier: AGPL-3.0-or-later
//! Blocking by name (ONTOLOGY_METHOD §Identity as amended 2026-12-18, the
//! operator's act), for every type whose readers name its particulars: a
//! statement is shown only the records whose names share a rare word with
//! one of its own names, and a statement no record shares a word with opens
//! a record with no model call.
//!
//! Before, the records shown came from retrieval by meaning (`propose.rs`:
//! the records nearest each statement's passage, and those of similar
//! documents). On 20 held-out SEP entries (2026-12-18) a document was shown
//! 65 to 96 records, mostly people written about in similar terms, and since
//! a call holds `cards::CARD_WINDOW` cards and records together, most calls
//! could ask about one statement: 322 calls for 982 statements, a section
//! naming 21 people took 18. Two mentions can be one particular only if
//! their names can be one name, so the names bound what is shown.
//!
//! A word is rare when few distinct names of the type carry it, counted over
//! every statement of the type before any document is resolved: given names
//! ("david"), and words like "university" or "inc", drop out of the blocks
//! by count, with no list of them, and what remains of a person's name is
//! mostly the surname. A name whose every word is common keeps its rarest.
//! A several-word name also carries its acronym, so "IBM" meets
//! "International Business Machines". Diacritics fold ("Kumārila",
//! "Kumarila").
//!
//! Blocking decides which records are shown, never a join: a join is still
//! a key's (`apart::key_plan`, the person names of `names.rs`) or the
//! model's. What it decides is the empty block: no record shares a word of
//! the statement's names, so no record can be it.
use std::collections::{BTreeSet, HashMap};

use unicode_normalization::UnicodeNormalization;

use super::Statement;

/// A word more distinct names of the type carry than this is no block of its
/// own. A cost knob for how many records are shown: a common word would
/// show records that share nothing else with the statement.
pub const COMMON_WORD: usize = 25;

/// A type other than the base kind person is blocked by name when at least
/// this share of its named statements meets another document's by a rare
/// word ([`BlockIndex::names_meet`]); below it, its names are descriptions,
/// and its records are offered by meaning as before blocking.
pub const NAMES_MEET: f64 = 0.5;

/// Words that never tell one particular from another: articles, joiners and
/// name particles.
const PLAIN: [&str; 14] = [
    "the", "an", "of", "and", "de", "da", "del", "der", "di", "du", "la", "le", "van", "von",
];

/// A name's words: diacritics, case and punctuation folded (so a possessive
/// leaves a one-letter word), one-letter words (initials) and [`PLAIN`]
/// words left out.
pub(crate) fn words(name: &str) -> Vec<String> {
    let folded: String = name
        .nfkd()
        .filter(|c| !unicode_normalization::char::is_combining_mark(*c))
        .collect::<String>()
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    folded
        .split_whitespace()
        .filter(|w| w.chars().count() > 1 && !PLAIN.contains(w))
        .map(str::to_string)
        .collect()
}

/// A name's block forms: its words, and its acronym (`~` before it) when it
/// has two or more; a one-word name is also an acronym's form, so "IBM" and
/// "International Business Machines" share `~ibm`.
pub(super) fn forms(name: &str) -> BTreeSet<String> {
    let w = words(name);
    let mut out: BTreeSet<String> = w.iter().cloned().collect();
    match w.as_slice() {
        [] => {}
        [one] => {
            out.insert(format!("~{one}"));
        }
        several => {
            let acronym: String = several.iter().filter_map(|x| x.chars().next()).collect();
            out.insert(format!("~{acronym}"));
        }
    }
    out
}

/// How many distinct names of one type carry each form, over every
/// statement of the type, before any document is resolved.
#[derive(Debug, Clone, Default)]
pub struct BlockIndex {
    names_with: HashMap<String, usize>,
}

impl BlockIndex {
    pub fn of<'a>(statements: impl IntoIterator<Item = &'a Statement>) -> Self {
        let mut seen: BTreeSet<String> = BTreeSet::new();
        let mut names_with: HashMap<String, usize> = HashMap::new();
        for s in statements {
            for name in &s.described.names {
                let key = words(name).join(" ");
                if key.is_empty() || !seen.insert(key) {
                    continue;
                }
                for f in forms(name) {
                    *names_with.entry(f).or_default() += 1;
                }
            }
        }
        Self { names_with }
    }

    fn count(&self, form: &str) -> usize {
        self.names_with.get(form).copied().unwrap_or(0)
    }

    /// The forms a statement looks records up by: each name's rare forms, or
    /// its rarest when every form is common. Empty for a statement whose
    /// reader gave no name with a word in it.
    pub fn blocks(&self, s: &Statement) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        for name in &s.described.names {
            let f = forms(name);
            let rare: Vec<&String> = f.iter().filter(|w| self.count(w) <= COMMON_WORD).collect();
            if rare.is_empty() {
                if let Some(w) = f.iter().min_by_key(|w| (self.count(w), (*w).clone())) {
                    out.insert(w.clone());
                }
            } else {
                out.extend(rare.into_iter().cloned());
            }
        }
        out
    }

    /// Of the statements with a name to block on, the share whose blocks
    /// meet a statement of another document: whether the type's names are
    /// names, written alike wherever its particulars recur. A person's
    /// surname is; a reader's description of an order ("The board approved
    /// it", "the six oak chairs") mostly is not, and blocked on, every
    /// message about one order opened a record of its own
    /// (layer_contract_tests, 2026-12-20). `None` when no statement is named.
    pub fn names_meet<'a>(
        &self,
        documents: impl IntoIterator<Item = &'a [Statement]>,
    ) -> Option<f64> {
        let per_doc: Vec<Vec<BTreeSet<String>>> = documents
            .into_iter()
            .map(|ss| ss.iter().map(|s| self.blocks(s)).collect())
            .collect();
        let mut docs_with: HashMap<&str, usize> = HashMap::new();
        for doc in &per_doc {
            let forms: BTreeSet<&str> = doc.iter().flatten().map(String::as_str).collect();
            for f in forms {
                *docs_with.entry(f).or_default() += 1;
            }
        }
        let (mut named, mut meet) = (0usize, 0usize);
        for b in per_doc.iter().flatten().filter(|b| !b.is_empty()) {
            named += 1;
            if b.iter()
                .any(|f| docs_with.get(f.as_str()).copied().unwrap_or(0) >= 2)
            {
                meet += 1;
            }
        }
        (named > 0).then(|| meet as f64 / named as f64)
    }

    /// The forms a record is found by: every form of the statement's names,
    /// common or rare, so a statement blocked on its rarest common word
    /// still meets it.
    pub fn filed_under(s: &Statement) -> BTreeSet<String> {
        s.described.names.iter().flat_map(|n| forms(n)).collect()
    }
}

#[cfg(test)]
#[path = "blocks_tests.rs"]
mod tests;
