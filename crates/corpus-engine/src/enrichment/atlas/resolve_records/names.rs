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

/// The corpus-wide guard: each surname a several-word name carries, with the
/// given initials that carry it.
#[derive(Debug, Clone, Default)]
pub struct NameIndex {
    initials: BTreeMap<String, BTreeSet<char>>,
}

impl NameIndex {
    /// The guard over every statement of one type, before any is resolved.
    pub fn of<'a>(statements: impl IntoIterator<Item = &'a Statement>) -> Self {
        let mut initials: BTreeMap<String, BTreeSet<char>> = BTreeMap::new();
        for s in statements {
            for name in s.described.names.iter().filter(|n| !names_several(n)) {
                if let Some((surname, given)) = surname_parts(name) {
                    if let Some(c) = given.chars().next() {
                        initials.entry(surname).or_default().insert(c);
                    }
                }
            }
        }
        Self { initials }
    }

    /// Whether two given initials share this folded surname in the corpus.
    pub fn is_ambiguous(&self, surname: &str) -> bool {
        self.initials.get(surname).is_some_and(|i| i.len() > 1)
    }

    /// Whether the corpus holds this folded word as the surname of one given
    /// initial: the surname of a several-word name, and of no other initial.
    pub fn is_known_surname(&self, surname: &str) -> bool {
        self.initials.get(surname).is_some_and(|i| i.len() == 1)
    }

    /// A statement's name keys. A several-word name with a capitalised word is
    /// a key folded (`NAME_KEY`), and its surname (`SURNAME_KEY`) too when no
    /// two given initials share it. A one-word name is a key, both ways, only
    /// when it is a known surname.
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
                if self.is_known_surname(&surname) {
                    keys.insert((NAME_KEY.to_string(), folded));
                    keys.insert((SURNAME_KEY.to_string(), surname));
                }
            } else {
                keys.insert((NAME_KEY.to_string(), folded));
                if !self.is_ambiguous(&surname) {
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

#[cfg(test)]
#[path = "names_tests.rs"]
mod tests;
