// SPDX-License-Identifier: AGPL-3.0-or-later
//! The person name fold across documents (ONTOLOGY_METHOD §Identity as
//! amended 2026-12-17, the operator's act): the names a reader gave a
//! `person` statement are sufficient keys, so a statement joins the record
//! that holds one of its names with no model call, in any document.
//!
//! The within-document fold (`cards::fold_names`, A1b) compares names inside
//! one document only. Across documents every statement went to the model:
//! on 30 SEP entries RESOLVE asked 1,309 `person` calls (about 90% of the
//! spend) and still split Chalmers over 6 records and Davidson over 6, and
//! joined people cited together (Armstrong with Lycan, Block with Harman).
//! Replayed offline on those reads, these keys settled 591 of 607 mapped
//! person statements with no wrong join seen.
//!
//! The guard is corpus-wide: it is built over every statement of the type
//! before any document is resolved. A surname two different given initials
//! share anywhere in the corpus ("Thomas Nagel", "Ernest Nagel") is no key,
//! and a bare name that is such a surname ("Nagel") has no key at all: it is
//! the model's question, with the records it could join as cards. Names with
//! no capitalised word ("some critics", "the author") give no key.
//!
//! A one-word name is a key only when the corpus also holds it as the surname
//! of a several-word name ("Chalmers" beside "David Chalmers"). A one-word name
//! never seen as a surname is most often a given name ("Ivan", "John"), and two
//! documents' "John" may be two people: it is the model's question. Replayed on
//! two unlike reads (2026-12-17): on 30 SEP entries this costs nothing (591 of
//! 607 person statements still settle), and on The Brothers Karamazov, book 1,
//! every join the keys make is one the model also made, where without the
//! condition bare "Ivan" and "Grigory" would join across documents by name alone.
//!
//! As amended 2026-12-18: a one-word name the corpus holds as no surname and
//! as no given name is a person's one name ("Aristotle", "Mencius"), and a key
//! too ([`NameIndex::is_one_name`]). The guard is the given names: "Ivan" and
//! "John" begin several-word names, so they stay the model's question. On 20
//! held-out SEP entries the one names were most of what still went to the
//! model ("Spinoza" six times, "Descartes" five), each call shown 65 or more
//! records. A corpus where people go by one nickname never written with a
//! surname ("Bob") joins its Bobs by name: that is the cost of this rule.
use std::collections::{BTreeMap, BTreeSet};

use super::cards::{fold, surname_parts};
use super::Statement;

/// A folded full name: one of the reader's names, folded as the
/// within-document fold folds it.
pub(super) const NAME_KEY: &str = "__name";
/// A folded surname no two given initials share in the corpus.
pub(super) const SURNAME_KEY: &str = "__surname";
/// Where the open groups of a person's first statements are numbered, so
/// they never meet an answerer's groups (small numbers, one per question).
pub(super) const FRESH_GROUP: usize = 1 << 40;

/// A surname one given initial carries in at least this share of its
/// several-word mentions is that bearer's key, though other initials carry it
/// too: on all of SEP "Kant" is "Immanuel Kant" 163 times in 166 (his parents
/// the rest) and "Descartes" 79 in 80, where "Lewis", 233 in 304, stays the
/// model's question (as amended 2026-12-19).
pub const DOMINANT_SHARE: f64 = 0.9;

/// The corpus-wide guard: each surname a several-word name carries, with how
/// many mentions each given initial carries it in.
#[derive(Debug, Clone, Default)]
pub struct NameIndex {
    initials: BTreeMap<String, BTreeMap<char, usize>>,
    /// Every folded given name of a several-word name in the corpus.
    given: BTreeSet<String>,
}

impl NameIndex {
    /// The guard over every statement of one type, before any is resolved.
    pub fn of<'a>(statements: impl IntoIterator<Item = &'a Statement>) -> Self {
        let mut initials: BTreeMap<String, BTreeMap<char, usize>> = BTreeMap::new();
        let mut given_names: BTreeSet<String> = BTreeSet::new();
        for s in statements {
            for name in s.described.names.iter().filter(|n| !names_several(n)) {
                if let Some((surname, given)) = surname_parts(name) {
                    if let Some(c) = given.chars().next() {
                        *initials.entry(surname).or_default().entry(c).or_default() += 1;
                        given_names.insert(given);
                    }
                }
            }
        }
        Self {
            initials,
            given: given_names,
        }
    }

    /// The given initial that bears this folded surname: its only one, or one
    /// carrying it in [`DOMINANT_SHARE`] of its several-word mentions.
    pub fn bearer(&self, surname: &str) -> Option<char> {
        let counts = self.initials.get(surname)?;
        let total: usize = counts.values().sum();
        let (&c, &top) = counts
            .iter()
            .max_by_key(|(c, n)| (**n, std::cmp::Reverse(**c)))?;
        (counts.len() == 1 || top as f64 >= DOMINANT_SHARE * total as f64).then_some(c)
    }

    /// Whether two given initials share this folded surname in the corpus and
    /// neither bears it.
    pub fn is_ambiguous(&self, surname: &str) -> bool {
        self.initials.contains_key(surname) && self.bearer(surname).is_none()
    }

    /// Whether the corpus holds this folded word as the surname of a
    /// several-word name, with a bearer.
    pub fn is_known_surname(&self, surname: &str) -> bool {
        self.bearer(surname).is_some()
    }

    /// Whether a one-word name is a person's one name ("Aristotle",
    /// "Mencius", "Spinoza" where the corpus never writes "Baruch"): the
    /// corpus holds it as no surname and as no given name. A word some
    /// several-word name begins with ("Ivan", "John") may be any of the people
    /// who bear it, and stays the model's question (as amended 2026-12-18).
    pub fn is_one_name(&self, word: &str) -> bool {
        !self.initials.contains_key(word) && !self.given.contains(word)
    }

    /// A statement's name keys. A several-word name with a capitalised word is
    /// a key folded (`NAME_KEY`), and its surname (`SURNAME_KEY`) too when no
    /// two given initials share it. A one-word name is a key, both ways, only
    /// when it is a known surname or a person's one name.
    pub fn keys(&self, s: &Statement) -> Vec<(String, String)> {
        let mut keys: BTreeSet<(String, String)> = BTreeSet::new();
        for name in s.described.names.iter().filter(|n| !names_several(n)) {
            let Some((surname, given)) = surname_parts(name) else {
                continue;
            };
            let folded = fold(name);
            if folded.is_empty() {
                continue;
            }
            if given.is_empty() {
                if self.is_known_surname(&surname) || self.is_one_name(&surname) {
                    keys.insert((NAME_KEY.to_string(), folded));
                    keys.insert((SURNAME_KEY.to_string(), surname));
                }
            } else {
                keys.insert((NAME_KEY.to_string(), folded));
                // The surname is a key only of its bearer: "Anna Kant" is no
                // Kant a bare "Kant" names.
                if self.bearer(&surname) == given.chars().next() {
                    keys.insert((SURNAME_KEY.to_string(), surname));
                }
            }
        }
        keys.into_iter().collect()
    }
}

/// Whether a name joins several people ("Hyslop and Jackson", "Fodor &
/// Pylyshyn", "Fodor et al."): a group, which is no one person's name. Read as
/// one, it gave "Jackson" the given name Hyslop beside Frank Jackson and made
/// the surname ambiguous corpus-wide (30 SEP entries, 2026-12-17: Jackson in 5
/// records, Levine in 3, from "Antony and Levine", Fodor in 2).
fn names_several(name: &str) -> bool {
    let n = format!(" {} ", name.to_lowercase());
    n.contains(" and ") || n.contains(" & ") || n.contains(" et al")
}

/// Each surname of a person's names, with the first initials written with
/// it: "David Lewis" and "D. K. Lewis" give lewis → {d}; a bare "Lewis"
/// gives none. Names joining several people are left out.
pub(super) fn first_initials(names: &BTreeSet<String>) -> BTreeMap<String, BTreeSet<char>> {
    let mut out: BTreeMap<String, BTreeSet<char>> = BTreeMap::new();
    for name in names.iter().filter(|n| !names_several(n)) {
        if let Some((surname, given)) = surname_parts(name) {
            if let Some(c) = given.chars().next() {
                out.entry(surname).or_default().insert(c);
            }
        }
    }
    out
}

#[cfg(test)]
#[path = "names_tests.rs"]
mod tests;
