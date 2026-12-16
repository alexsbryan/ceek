// SPDX-License-Identifier: AGPL-3.0-or-later
//! The owner's identity rulings: "same person?" answered, kept, and applied
//! where metadata sources project header records ([`super::project_type`]).
//!
//! A record's documents cannot always say whether two identity values are one
//! particular: a person's work and personal addresses, each a header record
//! with the same name in another order ("Causholli, Monika", "Monika
//! Causholli"; work-mail miniature, 2026-12-09). `same_as` takes its evidence
//! from the documents only, by design; this is the evidence the documents do
//! not hold, given by the one who can give it, and kept apart from them.
//!
//! The store is `<data root>/rulings/<corpus>/identity.jsonl`, append-only, one
//! JSON object a line:
//! `{"id","v","type","verdict","records","by","at","shown","supersedes","why"}`.
//! `records` are identity values (the type's one identity key), never atom
//! ids, so a ruling outlives a rebuild. `verdict` is `same`, `different` or
//! `unsure`; a later line naming `supersedes` replaces the ruling it names.
//! A line that does not read is refused with the whole file, named (rule 8):
//! a ruling silently dropped would be an answer silently changed.
//!
//! Applied: the identity values a standing `same` ruling joins (transitively)
//! are one record, keyed by the least of them; the record carries
//! [`RULED_BY_ATTRIBUTE`] (the ruling ids) and each value as an alias. A
//! standing `different` ruling folds nothing and is carried on each record as
//! [`RULED_DIFFERENT_ATTRIBUTE`]. A ruled value no record carries applies
//! nothing and is counted. No file: nothing changes.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::enrichment::reconciliation::identity_signals::exact_identity_value;

/// A ruled value as the store and the projection compare it: the value as
/// data (`exact_identity_value`, the record key's own form), case aside, so
/// an owner who writes `MC@home.test` names the record keyed `mc@home.test`.
fn ruled_value(raw: &str) -> Option<String> {
    exact_identity_value(raw).map(|v| v.to_lowercase())
}

/// The attribute naming the rulings a record was joined by.
pub const RULED_BY_ATTRIBUTE: &str = "ruled_by";
/// The attribute naming the identity values a record was ruled not to be.
pub const RULED_DIFFERENT_ATTRIBUTE: &str = "ruled_different";
/// The store's file name inside `<data root>/rulings/<corpus>/`.
pub const IDENTITY_RULINGS_FILE: &str = "identity.jsonl";

/// Where a corpus's identity rulings are kept under a data root.
pub fn identity_rulings_path(data_root: &Path, corpus_id: &str) -> PathBuf {
    data_root
        .join("rulings")
        .join(corpus_id)
        .join(IDENTITY_RULINGS_FILE)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Same,
    Different,
    Unsure,
    /// The record one identity value keys is also called by `names` (the
    /// owner says "Jim Nielsen" is nielsenj@x): a name the documents give
    /// the person that no header pairs with the address.
    Name,
}

/// One ruling as the store holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ruling {
    pub id: String,
    pub ty: String,
    pub verdict: Verdict,
    /// Identity values, as data, case aside ([`ruled_value`]).
    pub records: Vec<String>,
    /// A `name` ruling's names, as written; empty for the other verdicts.
    pub names: Vec<String>,
    pub supersedes: Option<String>,
}

/// The standing rulings of a store, by type.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IdentityRulings {
    standing: Vec<Ruling>,
}

impl IdentityRulings {
    /// No rulings: what a corpus with no store has.
    pub fn none() -> Self {
        Self::default()
    }

    /// The store at `path`; none when the file does not exist.
    pub fn load(path: &Path) -> Result<Self, String> {
        match std::fs::read_to_string(path) {
            Ok(text) => {
                Self::parse(&text).map_err(|e| format!("identity rulings {}: {e}", path.display()))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::none()),
            Err(e) => Err(format!("identity rulings {}: {e}", path.display())),
        }
    }

    /// The store's text read; the first line that does not read refuses it.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut all: Vec<Ruling> = Vec::new();
        for (n, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let at = n + 1;
            let v: Value =
                serde_json::from_str(line).map_err(|e| format!("line {at} is not JSON ({e})"))?;
            let text_of = |k: &str| v.get(k).and_then(Value::as_str).map(str::trim);
            let id = text_of("id")
                .filter(|s| !s.is_empty())
                .ok_or_else(|| format!("line {at} has no `id`"))?
                .to_string();
            if all.iter().any(|r| r.id == id) {
                return Err(format!("line {at}: ruling `{id}` is given twice"));
            }
            let ty = text_of("type")
                .filter(|s| !s.is_empty())
                .ok_or_else(|| format!("line {at} (`{id}`) has no `type`"))?
                .to_string();
            let verdict = match text_of("verdict") {
                Some("same") => Verdict::Same,
                Some("different") => Verdict::Different,
                Some("unsure") => Verdict::Unsure,
                Some("name") => Verdict::Name,
                other => {
                    return Err(format!(
                    "line {at} (`{id}`): verdict {other:?} is not one of same, different, unsure, name"
                ))
                }
            };
            let records: Vec<String> = v
                .get("records")
                .and_then(Value::as_array)
                .ok_or_else(|| format!("line {at} (`{id}`) has no `records` list"))?
                .iter()
                .map(|r| {
                    r.as_str().and_then(ruled_value).ok_or_else(|| {
                        format!("line {at} (`{id}`): a record {r} is no identity value")
                    })
                })
                .collect::<Result<_, _>>()?;
            let names: Vec<String> = match v.get("names") {
                None | Some(Value::Null) => Vec::new(),
                Some(Value::Array(xs)) => xs
                    .iter()
                    .map(|x| {
                        x.as_str()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_string)
                            .ok_or_else(|| format!("line {at} (`{id}`): a name {x} is no name"))
                    })
                    .collect::<Result<_, _>>()?,
                Some(other) => {
                    return Err(format!("line {at} (`{id}`): `names` {other} is not a list"))
                }
            };
            if verdict == Verdict::Name && (records.len() != 1 || names.is_empty()) {
                return Err(format!(
                    "line {at} (`{id}`): a `name` ruling names one record and at least one name"
                ));
            }
            if verdict != Verdict::Name && !names.is_empty() {
                return Err(format!(
                    "line {at} (`{id}`): only a `name` ruling gives `names`"
                ));
            }
            if matches!(verdict, Verdict::Same | Verdict::Different) && records.len() < 2 {
                return Err(format!(
                    "line {at} (`{id}`): a `{}` ruling names at least two records",
                    if verdict == Verdict::Same {
                        "same"
                    } else {
                        "different"
                    }
                ));
            }
            let supersedes = text_of("supersedes")
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            if let Some(old) = &supersedes {
                if !all.iter().any(|r| &r.id == old) {
                    return Err(format!(
                        "line {at} (`{id}`) supersedes `{old}`, which no earlier line gives"
                    ));
                }
            }
            all.push(Ruling {
                id,
                ty,
                verdict,
                records,
                names,
                supersedes,
            });
        }
        let replaced: BTreeSet<String> = all.iter().filter_map(|r| r.supersedes.clone()).collect();
        Ok(Self {
            standing: all
                .into_iter()
                .filter(|r| !replaced.contains(&r.id))
                .collect(),
        })
    }

    /// The standing rulings of `ty`, as the projection applies them.
    pub fn of_type(&self, ty: &str) -> TypeRulings {
        let mut uf = UnionFind::default();
        let mut ids: HashMap<String, BTreeSet<String>> = HashMap::new();
        let mut named: BTreeSet<String> = BTreeSet::new();
        let mut different: Vec<(&Ruling, &Vec<String>)> = Vec::new();
        let mut name_rulings: Vec<&Ruling> = Vec::new();
        for r in self.standing.iter().filter(|r| r.ty == ty) {
            named.extend(r.records.iter().cloned());
            match r.verdict {
                Verdict::Same => {
                    for w in r.records.windows(2) {
                        uf.union(&w[0], &w[1]);
                    }
                    for v in &r.records {
                        ids.entry(v.clone()).or_default().insert(r.id.clone());
                    }
                }
                Verdict::Different => different.push((r, &r.records)),
                Verdict::Name => name_rulings.push(r),
                Verdict::Unsure => {}
            }
        }
        // Each value to the least value of its set; the set's ruling ids.
        let mut rep: HashMap<String, String> = HashMap::new();
        let mut ruled_by: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let values: Vec<String> = ids.keys().cloned().collect();
        for v in &values {
            let root = uf.find(v);
            let least = values
                .iter()
                .filter(|w| uf.find(w) == root)
                .min()
                .cloned()
                .unwrap_or_else(|| v.clone());
            rep.insert(v.clone(), least.clone());
            ruled_by
                .entry(least)
                .or_default()
                .extend(ids[v].iter().cloned());
        }
        let mut apart: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for (_, records) in different {
            for a in records {
                let ra = rep.get(a).cloned().unwrap_or_else(|| a.clone());
                for b in records.iter().filter(|b| *b != a) {
                    let rb = rep.get(b).cloned().unwrap_or_else(|| b.clone());
                    apart.entry(ra.clone()).or_default().insert(rb);
                }
            }
        }
        // A name ruling's names go to the record its value is read as.
        let mut called: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
        for r in name_rulings {
            let key = rep
                .get(&r.records[0])
                .cloned()
                .unwrap_or_else(|| r.records[0].clone());
            let list = called.entry(key).or_default();
            for n in &r.names {
                list.push((n.clone(), r.id.clone()));
            }
        }
        TypeRulings {
            rep,
            ruled_by,
            apart,
            named,
            called,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.standing.is_empty()
    }
}

/// One type's standing rulings, as the projection reads them.
#[derive(Debug, Clone, Default)]
pub struct TypeRulings {
    /// A ruled value → the key of the record it is (the least of its set).
    rep: HashMap<String, String>,
    /// A record key → the ids of the rulings that joined it.
    ruled_by: BTreeMap<String, BTreeSet<String>>,
    /// A record key → the record keys it was ruled not to be.
    apart: BTreeMap<String, BTreeSet<String>>,
    /// Every value a standing ruling of the type names.
    named: BTreeSet<String>,
    /// A record key → the names `name` rulings give it, each with its ruling id.
    called: BTreeMap<String, Vec<(String, String)>>,
}

impl TypeRulings {
    /// The record key a sighting's identity value is read as.
    pub fn key_of(&self, key: &str) -> String {
        self.rep
            .get(&key.to_lowercase())
            .cloned()
            .unwrap_or_else(|| key.to_string())
    }

    pub fn ruled_by(&self, key: &str) -> Option<&BTreeSet<String>> {
        self.ruled_by.get(&key.to_lowercase())
    }

    pub fn apart(&self, key: &str) -> Option<&BTreeSet<String>> {
        self.apart.get(&key.to_lowercase())
    }

    /// The names `name` rulings give the record keyed `key`, with their ids.
    pub fn called(&self, key: &str) -> &[(String, String)] {
        self.called
            .get(&key.to_lowercase())
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    /// The values a standing ruling names that no sighting read.
    pub fn unmatched<'a>(&'a self, seen: &'a BTreeSet<String>) -> impl Iterator<Item = &'a String> {
        self.named.iter().filter(move |v| !seen.contains(*v))
    }

    pub fn is_empty(&self) -> bool {
        self.named.is_empty()
    }
}

#[derive(Default)]
struct UnionFind {
    parent: HashMap<String, String>,
}

impl UnionFind {
    fn find(&mut self, x: &str) -> String {
        let p = self
            .parent
            .entry(x.to_string())
            .or_insert_with(|| x.to_string())
            .clone();
        if p == x {
            return p;
        }
        let root = self.find(&p);
        self.parent.insert(x.to_string(), root.clone());
        root
    }

    fn union(&mut self, a: &str, b: &str) {
        let (ra, rb) = (self.find(a), self.find(b));
        if ra != rb {
            self.parent.insert(ra, rb);
        }
    }
}

#[cfg(test)]
#[path = "rulings_tests.rs"]
mod tests;
