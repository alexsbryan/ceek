// SPDX-License-Identifier: AGPL-3.0-or-later
//! The lookups a resolution rests on beyond its own document, as a receipt
//! (promise 5, `ceek-enrich invalidated`).
//!
//! Why: a reference that resolved, or did not, is a conclusion about the
//! records a lookup saw, the absence of one included. A reading that names no
//! record its own document's fields name falls through to the records any
//! document's metadata projected (`read_fields::sourced_anywhere`), and a
//! title or a table's holder names a record by its identity value among all
//! records (`tenure::holder_record`). A document added later can then add a
//! candidate, or fill an absence, with no text the claim quotes changing.
//! Failing input, named: court/p5-chain update 1 (ledger row 11), where the
//! 2002 term's papers projected a person "Thomas" and Thomas's vote in
//! Jefferson v. City of Tarrant (1997-007), unresolved before, resolved to
//! him in place and in a rebuild, and nothing named the vote as changed.
//!
//! Each such lookup is written as a [`Lookup`]: the type looked up, how, the
//! folded key, and the ids of the records it matched (none for an absence).
//! A statement's reference keeps them under [`LOOKUPS_ATTRIBUTE`], by the
//! attribute resolved; a derived side keeps its bench's seat lookups in its
//! receipt (`lookups`). [`lookups_now`] judges them against the records a
//! [`World`] holds now. A lookup inside the reading's own document (its
//! fields, its statements' subjects) is not written: it changes only when the
//! document does, which the claim's pin judges.

use std::collections::{BTreeSet, HashMap};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::Participants;
use crate::enrichment::atlas::atoms::Entity;
use crate::enrichment::atlas::resolution_sources::{key_name, SOURCE_EXTRACTOR_ID};
use crate::enrichment::ontology::TypeIndex;
use crate::enrichment::reconciliation::identity_signals::fold_identity_value;

/// A statement's lookups, by the reference attribute they resolved.
pub const LOOKUPS_ATTRIBUTE: &str = "__resolve_lookups";

/// How a lookup matched records.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum By {
    /// Every record of the type whose identity value folds to the key.
    Identity,
    /// The records of the type some document's metadata projected whose
    /// identity value folds to the key.
    Sourced,
    /// The records of the type some document's metadata gives the key as a
    /// name.
    Name,
}

/// One lookup and what it matched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lookup {
    pub of: String,
    pub by: By,
    pub key: String,
    /// The matched records' ids, sorted; empty when none matched.
    pub matched: Vec<String>,
}

impl Lookup {
    fn new(of: &str, by: By, key: &str, matched: Vec<String>) -> Self {
        let mut matched = matched;
        matched.sort();
        matched.dedup();
        Self {
            of: of.to_string(),
            by,
            key: key.to_string(),
            matched,
        }
    }
}

fn is_of(index: &TypeIndex<'_>, e: &Entity, of: &str) -> bool {
    let t = e.entity_type.as_str_repr();
    t == of || index.is_a(t, of)
}

fn identity_is(index: &TypeIndex<'_>, e: &Entity, of: &str, key: &str) -> bool {
    let keys = index.effective_identity(of);
    fold_identity_value(&key_name(&e.attributes, keys.iter().map(String::as_str)))
        .is_some_and(|k| k == key)
}

/// The records of `of` among `entities` whose identity value folds to `key`.
pub(super) fn by_identity(
    entities: &[Entity],
    index: &TypeIndex<'_>,
    of: &str,
    key: &str,
) -> Vec<usize> {
    entities
        .iter()
        .enumerate()
        .filter(|(_, e)| is_of(index, e, of) && identity_is(index, e, of, key))
        .map(|(i, _)| i)
        .collect()
}

/// The records of `of` some document's metadata projected (`participants`)
/// whose identity value folds to `key`. The scan [`SourcedIndex`] replaces;
/// kept as the test's statement of what the index must give.
#[cfg(test)]
pub(super) fn by_sourced(
    entities: &[Entity],
    entity_at: &dyn Fn(&str) -> Option<usize>,
    participants: &Participants,
    index: &TypeIndex<'_>,
    of: &str,
    key: &str,
) -> BTreeSet<usize> {
    participants
        .values()
        .flatten()
        .filter_map(|p| entity_at(p.id.as_str()))
        .filter(|&i| is_of(index, &entities[i], of) && identity_is(index, &entities[i], of, key))
        .collect()
}

/// The records of one type that documents' metadata projected, by folded
/// identity value and by each folded name a document gives them: what
/// [`by_sourced`] and [`by_name`] find for a key, read off one pass over the
/// participants instead of a scan per key.
///
/// Failing input, named: llama-cpp-findings (2026-11-28). With 83,560 words
/// projected from 1,536 source files (304,057 participants), every rule
/// claim's reference scanned all participants, twice when it named no record:
/// RESOLVE ran single-threaded past ten minutes in `by_sourced`.
#[derive(Debug, Default)]
pub(super) struct SourcedIndex {
    identity: HashMap<String, BTreeSet<usize>>,
    name: HashMap<String, BTreeSet<usize>>,
}

impl SourcedIndex {
    pub(super) fn build(
        entities: &[Entity],
        entity_at: &dyn Fn(&str) -> Option<usize>,
        participants: &Participants,
        index: &TypeIndex<'_>,
        of: &str,
    ) -> Self {
        let keys = index.effective_identity(of);
        let mut out = Self::default();
        for p in participants.values().flatten() {
            let Some(i) = entity_at(p.id.as_str()) else {
                continue;
            };
            if !is_of(index, &entities[i], of) {
                continue;
            }
            if let Some(k) = fold_identity_value(&key_name(
                &entities[i].attributes,
                keys.iter().map(String::as_str),
            )) {
                out.identity.entry(k).or_default().insert(i);
            }
            for n in p.names.iter().filter_map(|n| fold_identity_value(n)) {
                out.name.entry(n).or_default().insert(i);
            }
        }
        out
    }

    /// [`by_sourced`]'s records for `key`.
    pub(super) fn sourced(&self, key: &str) -> BTreeSet<usize> {
        self.identity.get(key).cloned().unwrap_or_default()
    }

    /// [`by_name`]'s records for `key`.
    pub(super) fn named(&self, key: &str) -> BTreeSet<usize> {
        self.name.get(key).cloned().unwrap_or_default()
    }
}

/// The records of `of` some document's metadata gives `key` as a name (as
/// [`by_sourced`], kept for the test).
#[cfg(test)]
pub(super) fn by_name(
    entities: &[Entity],
    entity_at: &dyn Fn(&str) -> Option<usize>,
    participants: &Participants,
    index: &TypeIndex<'_>,
    of: &str,
    key: &str,
) -> BTreeSet<usize> {
    participants
        .values()
        .flatten()
        .filter(|p| {
            p.names
                .iter()
                .any(|n| fold_identity_value(n).is_some_and(|n| n == key))
        })
        .filter_map(|p| entity_at(p.id.as_str()))
        .filter(|&i| is_of(index, &entities[i], of))
        .collect()
}

/// The receipt of a lookup that matched `found` among `entities`.
pub(super) fn receipt(
    entities: &[Entity],
    of: &str,
    by: By,
    key: &str,
    found: impl IntoIterator<Item = usize>,
) -> Lookup {
    Lookup::new(
        of,
        by,
        key,
        found
            .into_iter()
            .map(|i| entities[i].id.as_str().to_string())
            .collect(),
    )
}

/// The records a lookup can see now: those the documents' metadata projects
/// now (`project_source_atoms` over the current documents), and every record
/// held that no metadata projected (a reader's), taken as it was held, since
/// its reads are not redone here.
///
/// Each type a lookup names is indexed once, on its first lookup (by identity
/// value, and by the participants' identity values and names, as
/// [`SourcedIndex`] serves RESOLVE): `invalidated` asks one lookup per
/// reference of every held claim, and a scan of every participant per lookup
/// ran past 20 minutes on llama.cpp's code (7,590 claims; 83,560 projected
/// words; rung 12, 2026-11-29).
pub struct World<'a> {
    entities: Vec<Entity>,
    at: HashMap<String, usize>,
    participants: &'a Participants,
    index: &'a TypeIndex<'a>,
    by_type: std::cell::RefCell<HashMap<String, std::rc::Rc<TypeLookups>>>,
}

/// One type's records by folded identity value, and the [`SourcedIndex`].
struct TypeLookups {
    identity: HashMap<String, Vec<usize>>,
    sourced: SourcedIndex,
}

impl<'a> World<'a> {
    pub fn new(
        projected: &[Entity],
        held: impl IntoIterator<Item = Entity>,
        participants: &'a Participants,
        index: &'a TypeIndex<'a>,
    ) -> Self {
        let mut entities: Vec<Entity> = projected.to_vec();
        entities.extend(
            held.into_iter()
                .filter(|e| e.provenance.extractor_id != SOURCE_EXTRACTOR_ID),
        );
        let at = entities
            .iter()
            .enumerate()
            .map(|(i, e)| (e.id.as_str().to_string(), i))
            .collect();
        Self {
            entities,
            at,
            participants,
            index,
            by_type: Default::default(),
        }
    }

    /// `of`'s lookups, built on the first lookup of that type.
    fn of(&self, of: &str) -> std::rc::Rc<TypeLookups> {
        if let Some(t) = self.by_type.borrow().get(of) {
            return t.clone();
        }
        let keys = self.index.effective_identity(of);
        let mut identity: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, e) in self.entities.iter().enumerate() {
            if !is_of(self.index, e, of) {
                continue;
            }
            if let Some(k) =
                fold_identity_value(&key_name(&e.attributes, keys.iter().map(String::as_str)))
            {
                identity.entry(k).or_default().push(i);
            }
        }
        let at = |id: &str| self.at.get(id).copied();
        let sourced = SourcedIndex::build(&self.entities, &at, self.participants, self.index, of);
        let t = std::rc::Rc::new(TypeLookups { identity, sourced });
        self.by_type.borrow_mut().insert(of.to_string(), t.clone());
        t
    }

    /// The ids the same lookup matches now, sorted: what [`by_identity`],
    /// [`by_sourced`] and [`by_name`] find, read off the type's index.
    pub fn now(&self, l: &Lookup) -> Vec<String> {
        let t = self.of(&l.of);
        let found: Vec<usize> = match l.by {
            By::Identity => t.identity.get(&l.key).cloned().unwrap_or_default(),
            By::Sourced => t.sourced.sourced(&l.key).into_iter().collect(),
            By::Name => t.sourced.named(&l.key).into_iter().collect(),
        };
        receipt(&self.entities, &l.of, l.by, &l.key, found).matched
    }
}

/// Every lookup a record's receipt names: a statement's
/// [`LOOKUPS_ATTRIBUTE`] (attribute → lookups) or a derived side's
/// `lookups` list, each with the attribute it resolved when there is one.
pub fn lookups_of(attributes: &Value, derived: &Value) -> Vec<(Option<String>, Lookup)> {
    let mut out = Vec::new();
    if let Some(by_attr) = attributes.get(LOOKUPS_ATTRIBUTE).and_then(Value::as_object) {
        for (attr, list) in by_attr {
            for l in list.as_array().into_iter().flatten() {
                if let Ok(l) = serde_json::from_value::<Lookup>(l.clone()) {
                    out.push((Some(attr.clone()), l));
                }
            }
        }
    }
    for l in derived
        .get("lookups")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if let Ok(l) = serde_json::from_value::<Lookup>(l.clone()) {
            out.push((None, l));
        }
    }
    out
}

fn named(ids: &[String]) -> String {
    if ids.is_empty() {
        "none".to_string()
    } else {
        ids.join(", ")
    }
}

/// Judge a record's lookups against the records now (`now` gives the ids a
/// lookup matches now): `None` when every one matches what it matched, else
/// why not, naming each lookup's key and records then and now.
pub fn lookups_now(
    lookups: &[(Option<String>, Lookup)],
    now: &dyn Fn(&Lookup) -> Vec<String>,
) -> Option<String> {
    let why: Vec<String> = lookups
        .iter()
        .filter_map(|(attr, l)| {
            let found = now(l);
            (found != l.matched).then(|| {
                format!(
                    "{}the `{}` lookup by {} for {:?} matched {} and now matches {}",
                    attr.as_ref()
                        .map(|a| format!("its `{a}` rests on a lookup: "))
                        .unwrap_or_default(),
                    l.of,
                    match l.by {
                        By::Identity => "identity value",
                        By::Sourced => "a projected identity value",
                        By::Name => "a name documents give",
                    },
                    l.key,
                    named(&l.matched),
                    named(&found),
                )
            })
        })
        .collect();
    (!why.is_empty()).then(|| why.join("; "))
}
