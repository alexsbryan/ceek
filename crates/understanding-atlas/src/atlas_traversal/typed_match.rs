// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/understanding-atlas/src/atlas_traversal/typed_match.rs@4b029d3d0
//! The typed query's per-atom judgements, split from [`super::typed`] (the
//! query's shape and its answer) and [`super::typed_check`] (the query checked
//! against the vocabulary, and how values read). Four rules live here and
//! nowhere else:
//!
//! - **A named far end** is an atom whose canonical name or an alias equals
//!   the name under [`fold`] (case + diacritics) — never a substring, so the
//!   name "Sardes" does not land on a mint called "Sardes Serpent workshop",
//!   the defect `context/views.rs`'s generic-head guard has with "coins".
//! - **A time** reads as a signed-year interval (B.C. negative) and **a
//!   quantity** as a number interval; `lt` holds when the interval ends before
//!   the bound, `gt` when it starts after it, `eq` when it spans it.
//! - **A link** is a Relation atom of the declared relation type (or a
//!   subtype) naming both atoms as participants, in either order, or a ref
//!   attribute holding the far end's atom id.
//! - **An absence is not a no.** An atom that does not carry a filtered
//!   attribute, or carries it in a form that does not read, is set aside as
//!   UNJUDGED, counted per type and attribute, and reported in the answer's
//!   notes (ARCH §18.3) — under `negate` too, where "no value" would otherwise
//!   pass as "not before 300 B.C.".
//! - **Two attributes compare as their values do with a literal**: each side
//!   reads as its interval, `lt` holds when the filtered side ends before the
//!   other starts, `gt` the reverse, `eq` when they overlap; either side
//!   unset or unreadable is unjudged, on the atom and attribute that lacked it.
//! - **An exclusive attribute** (`exclusive = true` on a listed text
//!   attribute: one value per record) rules a record out of a pick of one
//!   value when the record states another, and a record stating none could
//!   hold it, so it is set aside and named; a record stated with two values
//!   is a conflict in the source, noted, never settled ([`ExclusiveConflict`]).
//!   The operator's frame act, 2026-12-06.

use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::{Map, Value};

use crate::enrichment::atlas::atoms::{AtomEnvelope, Claim, Entity, Event, Relation};
use crate::enrichment::atlas::fold;
use crate::enrichment::ontology::{AttrFamily, OntologyPolicies, TypeIndex, TypeKind};

use super::engine::AtlasView;
use super::typed::FilterOp;
use super::typed_check::{
    numbers, time_spans, Checked, CheckedFilter, CheckedRelation, Link, Operand, Side, ValueKind,
    SAID_BY, SUBJECT,
};

/// An atom a typed query can return: the two kinds that carry both a declared
/// subtype and an `attributes` map.
#[derive(Clone, Copy, Debug)]
pub(super) enum Atom<'a> {
    Entity(&'a Entity),
    /// A declared event type's record (a novel's incident, a filing's hearing).
    Event(&'a Event),
    Claim(&'a Claim),
}

impl<'a> Atom<'a> {
    pub(super) fn id(self) -> &'a str {
        match self {
            Atom::Entity(e) => e.id.as_str(),
            Atom::Event(e) => e.id.as_str(),
            Atom::Claim(c) => c.id.as_str(),
        }
    }

    /// What a row calls the atom: an entity's canonical name, an event's
    /// description, a claim's content.
    pub(super) fn name(self) -> &'a str {
        match self {
            Atom::Entity(e) => &e.canonical_name,
            Atom::Event(e) => &e.description,
            Atom::Claim(c) => &c.content,
        }
    }

    pub(super) fn attributes(self) -> &'a Map<String, Value> {
        match self {
            Atom::Entity(e) => &e.attributes,
            Atom::Event(e) => &e.attributes,
            Atom::Claim(c) => &c.attributes,
        }
    }

    /// The atom ids (or written names) this atom holds under `attr`: its ref
    /// attribute's values, else a claim's `subject`, the record it is about,
    /// or its `said_by`, the record its voice is attributed to.
    pub(super) fn held(self, attr: &str) -> Vec<&'a str> {
        if let Some(v) = self.attributes().get(attr) {
            return strings(v);
        }
        match self {
            Atom::Claim(c) if attr == SUBJECT => c.subject.iter().map(|s| s.as_str()).collect(),
            Atom::Claim(c) if attr == SAID_BY => {
                c.attributed_to.iter().map(|s| s.as_str()).collect()
            }
            _ => Vec::new(),
        }
    }

    /// The declared subtype; a claim with no `claim_kind` has none (`""`,
    /// which no declaration names, so it is no type's instance).
    fn subtype(self) -> &'a str {
        match self {
            Atom::Entity(e) => e.entity_type.as_str_repr(),
            Atom::Event(e) => e.event_type.as_str_repr(),
            Atom::Claim(c) => c.claim_kind.as_deref().unwrap_or(""),
        }
    }

    /// Row order: salience descending (claims carry none and sort after
    /// entities), then atom id, so the order is total and stable.
    pub(super) fn rank(a: Atom<'_>, b: Atom<'_>) -> Ordering {
        let s = |x: Atom<'_>| match x {
            Atom::Entity(e) => Some(e.salience),
            Atom::Event(_) | Atom::Claim(_) => None,
        };
        match (s(a), s(b)) {
            (Some(x), Some(y)) => y.partial_cmp(&x).unwrap_or(Ordering::Equal),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        }
        .then_with(|| a.id().cmp(b.id()))
    }

    /// Evidence chunk ids, through the one evidence accessor
    /// ([`AtomEnvelope::evidence`]), which knows the field each kind keeps
    /// them in (an Entity's is its first appearance), each as the reader
    /// cites it (`ChunkRef::cited_id`: the installed chunk when placed). The
    /// clone is the price of asking about a borrowed atom; it runs once per
    /// returned row.
    pub(super) fn chunk_ids(self) -> Vec<String> {
        let envelope = match self {
            Atom::Entity(e) => AtomEnvelope::Entity(e.clone()),
            Atom::Event(e) => AtomEnvelope::Event(e.clone()),
            Atom::Claim(c) => AtomEnvelope::Claim(c.clone()),
        };
        envelope
            .evidence()
            .into_iter()
            .map(|c| c.cited_id())
            .collect()
    }
}

/// What carried a satisfied link: the Relation atom, or the atom whose ref
/// attribute named the far end. Its evidence is the row's citation for it.
#[derive(Clone, Copy, Debug)]
pub(super) enum Via<'a> {
    Relation(&'a Relation),
    Ref(Atom<'a>),
}

impl Via<'_> {
    pub(super) fn chunk_ids(&self) -> Vec<String> {
        match self {
            Via::Relation(r) => AtomEnvelope::Relation((*r).clone())
                .evidence()
                .into_iter()
                .map(|c| c.cited_id())
                .collect(),
            Via::Ref(a) => a.chunk_ids(),
        }
    }

    /// The atom that carried the satisfied constraint: the Relation atom, or
    /// the atom holding the ref.
    pub(super) fn atom_id(&self) -> String {
        match self {
            Via::Relation(r) => r.id.as_str().to_string(),
            Via::Ref(a) => a.id().to_string(),
        }
    }
}

/// The query's target while its relations are judged: what a `{"target": ..}`
/// operand inside a `where` reads.
#[derive(Clone, Copy)]
pub(super) struct Near<'a, 'q> {
    atom: Atom<'a>,
    ty: &'q str,
}

/// The atom and attribute a filter could not read, and so could not judge.
struct Unread {
    ty: String,
    attr: String,
    atom: String,
}

impl Unread {
    fn of(ty: &str, attr: &str, atom: Atom<'_>) -> Self {
        Self {
            ty: ty.to_string(),
            attr: attr.to_string(),
            atom: atom.id().to_string(),
        }
    }
}

/// What could not be judged on one (type, attribute): the atoms, and for a
/// statement kind the subject type they are records of.
struct Unknowns {
    about: Option<String>,
    ids: BTreeSet<String>,
    /// The (type, attribute) was an exclusive pick: its unknowns keep an
    /// empty answer from being an absence.
    exclusive: bool,
}

/// The atlas, indexed for judging, plus the running count of atoms set aside
/// as unjudged.
pub(super) struct Judge<'a> {
    pub(super) index: TypeIndex<'a>,
    pub(super) policies: &'a OntologyPolicies,
    all: Vec<Atom<'a>>,
    by_id: HashMap<&'a str, Atom<'a>>,
    /// Folded canonical name + aliases, per atom id.
    names: HashMap<&'a str, Vec<String>>,
    /// Relation atoms per participant id.
    relations_of: HashMap<&'a str, Vec<&'a Relation>>,
    /// (ref attribute, atom id it holds) -> the atoms holding it.
    referrers: HashMap<(&'a str, &'a str), Vec<Atom<'a>>>,
    /// Atom id -> the declared roles (`ruler role_of person`) it plays. A role
    /// lands on the rigid atom (a person), never as an atom of its own, so a
    /// person is a `ruler` only where the graph says so: a role State on it,
    /// or a ref attribute declared `of = "ruler"` holding it.
    roles: HashMap<&'a str, BTreeSet<&'a str>>,
    /// How a name the query gives is matched: exactly (folded), or, when
    /// nothing of its type is called that, by the fallback rules.
    matching: NameMatch,
    /// (type, folded name) -> its resolution, worked out once.
    resolved: RefCell<HashMap<(String, String), Resolution>>,
    /// (type, attribute) -> ids of atoms that could not be judged on it.
    unjudged: RefCell<BTreeMap<(String, String), BTreeSet<String>>>,
    /// The unjudged atoms that could have been rows: one holding the value
    /// in a form that does not read (it may say anything), or one with no
    /// value under a negated condition ("not gold" holds of an unknown
    /// metal as readily as not). An atom with no value under a condition
    /// that asks for one is not among them: the record does not state it
    /// matches, and with every document judged that is what `searched, not
    /// found` says (EVIDENCE_BARS.md bar 4: a deleted stated fact answers
    /// so, and deleting it leaves the value unset).
    blocking: RefCell<BTreeSet<String>>,
    /// (type, attribute) of every filter judged on an attribute declared
    /// `exclusive` (`AttrDecl::exclusive`): its conflicts go in the notes.
    touched: RefCell<BTreeSet<(String, String)>>,
    /// (type, attribute) of every exclusive pick judged ([`Self::exclusive_pick`]).
    picked: RefCell<BTreeSet<(String, String)>>,
    /// (statement kind, attribute) -> the records an exclusive pick inside a
    /// `<kind>.subject` relation was asked of: the records whose statements
    /// were searched for the value. A pick judged nowhere else is asked of
    /// every record of the kind's subject type.
    asked_of: RefCell<BTreeMap<(String, String), BTreeSet<String>>>,
    /// The claims, to regroup them ([`Self::joining`]).
    claims: &'a [Claim],
    /// Statement id -> the statements read with it ([`Joining`]).
    siblings: HashMap<&'a str, Vec<&'a Claim>>,
}

/// A record its statements give two or more values of an attribute declared
/// `exclusive`, one of which applies per record: a conflict in the source.
/// Reported (the answer's notes, `ceek-enrich disagreements`), never settled.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ExclusiveConflict {
    /// The record's id and name.
    pub record: String,
    pub record_name: String,
    /// The type declaring the attribute: the record's own, or the statement
    /// kind about it.
    pub declared_on: String,
    pub attribute: String,
    /// Each value read (folded), with the atoms holding it: the statements
    /// stating it, or the record itself.
    pub values: Vec<(String, Vec<String>)>,
}

impl ExclusiveConflict {
    /// The answer's note for it.
    pub fn note(&self) -> String {
        let values: Vec<String> = self
            .values
            .iter()
            .map(|(v, by)| format!("'{v}' ({})", by.join(", ")))
            .collect();
        format!(
            "'{}' ({}) has {} stated as {}: `{}` is declared exclusive on {}, so the source \
             disagrees with itself; both are kept and none is chosen.",
            self.record_name,
            self.record,
            self.attribute,
            values.join(" and "),
            self.attribute,
            self.declared_on
        )
    }
}

impl<'a> Judge<'a> {
    pub(super) fn new(
        atlas: AtlasView<'a>,
        policies: &'a OntologyPolicies,
        matching: NameMatch,
    ) -> Self {
        let all: Vec<Atom<'a>> = atlas
            .entities
            .iter()
            .map(Atom::Entity)
            .chain(atlas.events.iter().map(Atom::Event))
            .chain(atlas.claims.iter().map(Atom::Claim))
            .collect();
        let by_id = all.iter().map(|a| (a.id(), *a)).collect();
        let names = atlas
            .entities
            .iter()
            .map(|e| {
                let forms = std::iter::once(&e.canonical_name)
                    .chain(&e.aliases)
                    .map(|n| fold(n))
                    .collect();
                (e.id.as_str(), forms)
            })
            .collect();
        let mut relations_of: HashMap<&'a str, Vec<&'a Relation>> = HashMap::new();
        for r in atlas.relations {
            let mut seen = BTreeSet::new();
            for p in &r.participants {
                if seen.insert(p.as_str()) {
                    relations_of.entry(p.as_str()).or_default().push(r);
                }
            }
        }
        let mut referrers: HashMap<(&'a str, &'a str), Vec<Atom<'a>>> = HashMap::new();
        for a in &all {
            for (k, v) in a.attributes() {
                for held in strings(v) {
                    referrers.entry((k.as_str(), held)).or_default().push(*a);
                }
            }
            for link in [SUBJECT, SAID_BY] {
                if !a.attributes().contains_key(link) {
                    for held in a.held(link) {
                        referrers.entry((link, held)).or_default().push(*a);
                    }
                }
            }
        }
        let index = TypeIndex::from_policies(policies);
        let siblings = siblings(atlas.claims, &index, Joining::default());
        let mut roles: HashMap<&'a str, BTreeSet<&'a str>> = HashMap::new();
        let is_role = |t: &str| index.rigid_type_of(t).is_some();
        for s in atlas.states {
            if let Some(d) = index.get(&s.label).filter(|d| is_role(&d.name)) {
                roles
                    .entry(s.entity_id.as_str())
                    .or_default()
                    .insert(d.name.as_str());
            }
        }
        for a in &all {
            for d in index.effective_attributes(a.subtype()) {
                let AttrFamily::Ref { of } = &d.family else {
                    continue;
                };
                if !is_role(of) {
                    continue;
                }
                for held in a.held(&d.name) {
                    roles.entry(held).or_default().insert(of.as_str());
                }
            }
        }
        Self {
            index,
            policies,
            all,
            by_id,
            names,
            relations_of,
            referrers,
            roles,
            matching,
            resolved: RefCell::new(HashMap::new()),
            unjudged: RefCell::new(BTreeMap::new()),
            blocking: RefCell::new(BTreeSet::new()),
            touched: RefCell::new(BTreeSet::new()),
            picked: RefCell::new(BTreeSet::new()),
            asked_of: RefCell::new(BTreeMap::new()),
            claims: atlas.claims,
            siblings,
        }
    }

    /// The judge with statements read together as `joining` says (the
    /// default is [`Joining::Pinned`]).
    pub(super) fn joining(mut self, joining: Joining) -> Self {
        self.siblings = siblings(self.claims, &self.index, joining);
        self
    }

    /// `atom` and the statements read with it ([`Joining`]).
    fn members(&self, atom: Atom<'a>) -> Vec<Atom<'a>> {
        let mut out = vec![atom];
        if let Some(sib) = self.siblings.get(atom.id()) {
            out.extend(sib.iter().map(|c| Atom::Claim(c)));
        }
        out
    }

    /// What `atom` holds under `attr`, read with its siblings: each member's
    /// non-null value, all kept (one alone as it is, several as an array, so
    /// two values of one field are both there and neither is chosen).
    fn value(&self, atom: Atom<'a>, attr: &str) -> Option<std::borrow::Cow<'a, Value>> {
        use std::borrow::Cow;
        let held: Vec<&'a Value> = self
            .members(atom)
            .into_iter()
            .filter_map(|m| m.attributes().get(attr))
            .filter(|v| !v.is_null())
            .collect();
        match held.as_slice() {
            [] => None,
            [one] => Some(Cow::Borrowed(*one)),
            many => Some(Cow::Owned(Value::Array(
                many.iter().map(|v| (*v).clone()).collect(),
            ))),
        }
    }

    pub(super) fn of_type(&self, t: &str) -> Vec<Atom<'a>> {
        self.all
            .iter()
            .copied()
            .filter(|a| self.is_a(*a, t))
            .collect()
    }

    /// Is `atom` a `t`? By its own type, or, when `t` is a role, by playing
    /// it: the atom is of the role's rigid type (`person` need not be
    /// declared) and the graph records it in that role or a narrower one.
    fn is_a(&self, atom: Atom<'_>, t: &str) -> bool {
        let sub = atom.subtype();
        if self.index.is_a(sub, t) {
            return true;
        }
        let Some(rigid) = self.index.rigid_type_of(t) else {
            return false;
        };
        (sub == rigid || self.index.is_a(sub, rigid))
            && self
                .roles
                .get(atom.id())
                .is_some_and(|played| played.iter().any(|r| self.index.is_a(r, t)))
    }

    /// Is `atom` called `folded` — canonical name or alias, both folded? A
    /// claim is named by its content.
    fn named(&self, atom: Atom<'_>, folded: &str) -> bool {
        match self.names.get(atom.id()) {
            Some(forms) => forms.iter().any(|f| f == folded),
            None => fold(atom.name()) == folded,
        }
    }

    /// Does `atom` meet every filter and relation constraint? `Some(via)` with
    /// what carried each satisfied link; `None` when any fails or cannot be
    /// judged.
    pub(super) fn qualifies(&self, atom: Atom<'a>, c: &Checked<'_>) -> Option<Vec<Via<'a>>> {
        let near = Near { atom, ty: c.target };
        self.meets(atom, c.target, &c.filters, &c.relations, near)
    }

    fn meets(
        &self,
        atom: Atom<'a>,
        t: &str,
        filters: &[CheckedFilter<'_>],
        relations: &[CheckedRelation<'_>],
        near: Near<'a, '_>,
    ) -> Option<Vec<Via<'a>>> {
        for f in filters {
            if self.exclusive(t, f.attribute) {
                let key = (t.to_string(), f.attribute.to_string());
                if self.exclusive_pick(t, f) {
                    self.picked.borrow_mut().insert(key.clone());
                }
                self.touched.borrow_mut().insert(key);
            }
            let judged = match f.operand {
                Operand::Attr { side, attribute } => {
                    self.compare_holds(atom, t, f, side, attribute, near)
                }
                _ => self
                    .filter_holds(atom, t, f)
                    .ok_or_else(|| Unread::of(t, f.attribute, atom)),
            };
            match judged {
                Ok(true) => {}
                Ok(false) => {
                    tracing::debug!(
                        atom = atom.id(),
                        attribute = f.attribute,
                        "atlas traversal: typed filter fails"
                    );
                    return None;
                }
                Err(u) => {
                    tracing::debug!(
                        atom = u.atom.as_str(),
                        attribute = u.attr.as_str(),
                        filtered = atom.id(),
                        "atlas traversal: typed filter cannot judge an unset or unreadable value"
                    );
                    let held = self
                        .by_id
                        .get(u.atom.as_str())
                        .is_some_and(|a| self.value(*a, &u.attr).is_some());
                    if f.negate || held {
                        self.blocking.borrow_mut().insert(u.atom.clone());
                    }
                    self.unjudged
                        .borrow_mut()
                        .entry((u.ty, u.attr))
                        .or_default()
                        .insert(u.atom);
                    return None;
                }
            }
        }
        let mut via = Vec::new();
        for r in relations {
            let found = self.witnesses(atom, r, near);
            if found.is_empty() != r.negate {
                tracing::debug!(
                    atom = atom.id(),
                    relation = r.relation,
                    other_type = r.other_type,
                    other_name = r.other_name,
                    negate = r.negate,
                    "atlas traversal: typed relation constraint fails"
                );
                return None;
            }
            via.extend(found.into_iter().flatten());
        }
        Some(via)
    }

    /// `Some(holds)` after `negate`, or `None` when the atom carries no
    /// readable value — which `negate` does not turn into a yes.
    fn filter_holds(&self, atom: Atom<'a>, t: &str, f: &CheckedFilter<'_>) -> Option<bool> {
        let raw = match (&f.kind, &f.operand) {
            (ValueKind::Name, Operand::Text(needle)) => match f.op {
                FilterOp::Eq => self.named(atom, &self.resolve(t, needle).name),
                _ => self.names_of(atom).iter().any(|n| word_start(n, needle)),
            },
            (ValueKind::Text, Operand::Text(needle)) => {
                let held: Vec<String> = texts(self.value(atom, f.attribute)?.as_ref());
                if held.is_empty() {
                    return None;
                }
                held.iter().any(|h| match f.op {
                    FilterOp::Eq => fold(h) == *needle,
                    _ => word_start(&fold(h), needle),
                })
            }
            // Spans: `lt` wholly before the bound, `gt` wholly after it, `eq` overlapping it.
            (ValueKind::Time, Operand::Span(start, end)) => {
                let (lo, hi) = self.interval(atom, f.attribute, ValueKind::Time)?;
                match f.op {
                    FilterOp::Lt => hi <= *start,
                    FilterOp::Gt => lo >= *end,
                    _ => lo < *end && *start < hi,
                }
            }
            (ValueKind::Quantity, Operand::Num(v)) => {
                let (lo, hi) = self.interval(atom, f.attribute, ValueKind::Quantity)?;
                match f.op {
                    FilterOp::Lt => hi < *v,
                    FilterOp::Gt => lo > *v,
                    _ => lo <= *v && *v <= hi,
                }
            }
            _ => unreachable!("check pairs each value kind with its operand ({t})"),
        };
        Some(raw != f.negate)
    }

    /// A filter whose operand is another attribute, after `negate`; `Err`
    /// names the side that held no readable value, which `negate` does not
    /// turn into a yes. Text compares folded, by `eq` only (check refuses
    /// `contains`); times and quantities as intervals, as with a literal.
    fn compare_holds(
        &self,
        atom: Atom<'a>,
        t: &str,
        f: &CheckedFilter<'_>,
        side: Side,
        other_attr: &str,
        near: Near<'a, '_>,
    ) -> Result<bool, Unread> {
        let (other, other_t) = match side {
            Side::Same => (atom, t),
            Side::Target => (near.atom, near.ty),
        };
        let mine = || Unread::of(t, f.attribute, atom);
        let theirs = || Unread::of(other_t, other_attr, other);
        let raw = match f.kind {
            ValueKind::Text => {
                let folded = |a: Atom<'a>, attr: &str| {
                    let held: Vec<String> = texts(self.value(a, attr)?.as_ref())
                        .iter()
                        .map(|h| fold(h))
                        .collect();
                    (!held.is_empty()).then_some(held)
                };
                let left = folded(atom, f.attribute).ok_or_else(mine)?;
                let right = folded(other, other_attr).ok_or_else(theirs)?;
                left.iter().any(|l| right.contains(l))
            }
            ValueKind::Time | ValueKind::Quantity => {
                let (lo, hi) = self.interval(atom, f.attribute, f.kind).ok_or_else(mine)?;
                let (olo, ohi) = self
                    .interval(other, other_attr, f.kind)
                    .ok_or_else(theirs)?;
                // Half-open time spans touch without overlapping; quantity
                // intervals are closed.
                match (f.kind, f.op) {
                    (ValueKind::Time, FilterOp::Lt) => hi <= olo,
                    (ValueKind::Time, FilterOp::Gt) => lo >= ohi,
                    (ValueKind::Time, _) => lo < ohi && olo < hi,
                    (_, FilterOp::Lt) => hi < olo,
                    (_, FilterOp::Gt) => lo > ohi,
                    _ => lo <= ohi && olo <= hi,
                }
            }
            ValueKind::Name => unreachable!("check refuses an attribute operand on `name` ({t})"),
        };
        tracing::trace!(
            atom = atom.id(),
            attribute = f.attribute,
            compared_with = other_attr,
            other = other.id(),
            holds = raw,
            "atlas traversal: typed filter compared two attributes"
        );
        Ok(raw != f.negate)
    }

    /// Whether `atom` is a joint record for the name of `words`
    /// ([`joint_record`]), and each part of its name is also a record of its
    /// own: every word of the part is in the name of another atom of its type.
    /// Why: "Causholli, Monika", a mail header's family-comma-given name, was
    /// split at its comma into "Causholli" and "Monika" and set apart as a
    /// joint record, so "Monika" was read as another record that carried the
    /// word (work-mail miniature, 2026-12-09). "Karl Marx and Friedrich
    /// Engels" stays joint: Marx and Engels are records of their own.
    fn joint(&self, atom: Atom<'_>, words: &[&str]) -> bool {
        let names = self.names_of(atom);
        if !joint_record(&names, words) {
            return false;
        }
        let others: Vec<Vec<String>> = self
            .all
            .iter()
            .filter(|a| a.id() != atom.id() && a.subtype() == atom.subtype())
            .map(|a| self.names_of(*a))
            .collect();
        let held_elsewhere = |part: &[&str]| {
            others.iter().any(|ns| {
                ns.iter().any(|n| {
                    let held = name_words(n);
                    part.iter().all(|w| held.contains(w))
                })
            })
        };
        // One other record holding every part is the same name in another
        // order ("Monika Causholli" beside "Causholli, Monika"), not the
        // parts' own records.
        let held_together = |parts: &[Vec<&str>]| {
            others.iter().any(|ns| {
                ns.iter().any(|n| {
                    let held = name_words(n);
                    parts.iter().flatten().all(|w| held.contains(w))
                })
            })
        };
        names.iter().any(|n| {
            let parts: Vec<Vec<&str>> = n
                .split(['&', ','])
                .flat_map(|p| p.split(" and "))
                .map(name_words)
                .filter(|p| !p.is_empty())
                .collect();
            parts.len() > 1 && parts.iter().all(|p| held_elsewhere(p)) && !held_together(&parts)
        })
    }

    /// The other atoms of `atom`'s type whose names hold exactly the words of
    /// `folded` in another order ("Causholli, Monika" for "Monika
    /// Causholli"): the same name, so an exact match on one of them does not
    /// settle which record is meant (work-mail miniature, 2026-12-09: the
    /// owner's work and personal addresses, two records, one name).
    fn reordered_namesakes(&self, atom: Atom<'_>, folded: &str) -> Vec<Atom<'a>> {
        let mut want: Vec<&str> = name_words(folded);
        want.sort_unstable();
        if want.len() < 2 {
            return Vec::new();
        }
        self.all
            .iter()
            .copied()
            .filter(|a| a.id() != atom.id() && a.subtype() == atom.subtype())
            .filter(|a| {
                self.names_of(*a).iter().any(|n| {
                    let mut got: Vec<&str> = name_words(n);
                    got.sort_unstable();
                    got == want
                })
            })
            .collect()
    }

    fn names_of(&self, atom: Atom<'_>) -> Vec<String> {
        self.names
            .get(atom.id())
            .cloned()
            .unwrap_or_else(|| vec![fold(atom.name())])
    }

    /// A time or quantity attribute as an interval, or `None` when unset or
    /// unreadable: a time's from its earliest span's start to its latest span's
    /// end (`time_spans`, half-open), a quantity's from its least to its greatest
    /// number.
    pub(super) fn interval(
        &self,
        atom: Atom<'a>,
        attr: &str,
        kind: ValueKind,
    ) -> Option<(f64, f64)> {
        let spans = spans_of(self.value(atom, attr)?.as_ref(), kind);
        let lo = spans.iter().map(|s| s.0).reduce(f64::min)?;
        let hi = spans.iter().map(|s| s.1).reduce(f64::max)?;
        Some((lo, hi))
    }

    /// A quantity attribute as the ONE number a sum adds, read by the one
    /// quantity reader ([`numbers`]); anything else is why it cannot be added.
    /// A minus before the number is refused rather than read: [`numbers`]
    /// reads `-50` as 50 (it reads `8.5-8.6` as a span), so summing it as
    /// -50 would be a second reading of the value the filters judge.
    pub(super) fn one_number(&self, atom: Atom<'_>, attr: &str) -> Result<f64, Unsummed> {
        let held: Vec<f64> = match atom.attributes().get(attr) {
            None | Some(Value::Null) => return Err(Unsummed::Unset),
            Some(Value::Number(n)) => n.as_f64().into_iter().collect(),
            Some(Value::String(s)) if s.trim_start().starts_with(['-', '\u{2212}']) => {
                return Err(Unsummed::Signed)
            }
            Some(Value::String(s)) => numbers(s),
            Some(other) => texts(other).iter().flat_map(|t| numbers(t)).collect(),
        };
        match held.as_slice() {
            [x] => Ok(*x),
            [] => Err(Unsummed::NoNumber),
            _ => Err(Unsummed::MoreThanOne),
        }
    }

    /// The canonical name (or description, or content) of the atom `id`
    /// names, when it names one.
    pub(super) fn record_name(&self, id: &str) -> Option<&'a str> {
        self.by_id.get(id).map(|a| a.name())
    }

    /// Every far end that satisfies `r` for `atom` (ignoring `negate`), each
    /// with what carried its link — the link itself and, through a `where`,
    /// the links that qualified the far end.
    fn witnesses(
        &self,
        atom: Atom<'a>,
        r: &CheckedRelation<'_>,
        near: Near<'a, '_>,
    ) -> Vec<Vec<Via<'a>>> {
        // An exclusive pick on statements about `atom`: `atom` is a record
        // they were searched on, and a record none states the value for
        // keeps the answer from being an absence ([`Self::unknowns`]).
        if let (Link::RefIn(SUBJECT), Some(w)) = (r.link, &r.within) {
            let about = self.subject_of(r.other_type);
            if about.is_some_and(|s| self.is_a(atom, s)) {
                for f in w
                    .filters
                    .iter()
                    .filter(|f| self.exclusive_pick(r.other_type, f))
                {
                    self.asked_of
                        .borrow_mut()
                        .entry((r.other_type.to_string(), f.attribute.to_string()))
                        .or_default()
                        .insert(atom.id().to_string());
                }
            }
        }
        let folded = r.other_name.map(|n| self.resolve(r.other_type, n).name);
        let mut out = Vec::new();
        for (far, via) in self.reach(atom, r.link) {
            match far {
                Far::Atom(y) => {
                    if !self.is_a(y, r.other_type)
                        || folded.as_deref().is_some_and(|n| !self.named(y, n))
                        || (r.same_as_target && y.id() != near.atom.id())
                    {
                        continue;
                    }
                    let mut chain = vec![via];
                    if let Some(w) = &r.within {
                        match self.meets(y, r.other_type, &w.filters, &w.relations, near) {
                            Some(inner) => chain.extend(inner),
                            None => continue,
                        }
                    }
                    out.push(chain);
                }
                // A ref holding a name no atom carries: the record still says
                // it, so it answers an unnamed constraint or one naming that
                // same text — never one that needs the far end's own
                // attributes or relations.
                Far::Text(s) => {
                    if r.within.is_none()
                        && !r.same_as_target
                        && folded.as_deref().is_none_or(|n| fold(s) == n)
                    {
                        tracing::debug!(
                            atom = atom.id(),
                            relation = r.relation,
                            held = s,
                            "atlas traversal: ref holds an unresolved name"
                        );
                        out.push(vec![via]);
                    }
                }
            }
        }
        out
    }

    /// Everything `atom` reaches by `link`, with what carries each link.
    fn reach(&self, atom: Atom<'a>, link: Link<'_>) -> Vec<(Far<'a>, Via<'a>)> {
        let id = atom.id();
        match link {
            Link::Relation(rel) => self
                .relations_of
                .get(id)
                .into_iter()
                .flatten()
                .filter(|r| self.index.is_a(r.relation_type.as_str_repr(), rel))
                .flat_map(|r| {
                    r.participants
                        .iter()
                        .filter(|p| p.as_str() != id)
                        .filter_map(|p| self.by_id.get(p.as_str()))
                        .map(move |y| (Far::Atom(*y), Via::Relation(r)))
                })
                .collect(),
            // A statement's refs are read with its siblings' ([`Joining`]), each
            // cited by the statement holding it.
            Link::RefOut(attr) => self
                .members(atom)
                .into_iter()
                .flat_map(|m| {
                    m.held(attr)
                        .into_iter()
                        .map(move |held| match self.by_id.get(held) {
                            Some(y) => (Far::Atom(*y), Via::Ref(m)),
                            None => (Far::Text(held), Via::Ref(m)),
                        })
                })
                .collect(),
            Link::RefIn(attr) => self
                .referrers
                .get(&(attr, id))
                .into_iter()
                .flatten()
                .map(|y| (Far::Atom(*y), Via::Ref(*y)))
                .collect(),
        }
    }

    /// The distinct atoms of `other` linked to `atom` by any of `links` and
    /// inside every scope the query's relations put on `other` (a non-negated
    /// constraint on that type with a `where`, by its name and `where`), each
    /// with what carried the link.
    pub(super) fn linked_in_scope(
        &self,
        atom: Atom<'a>,
        other: &str,
        links: &[Link<'_>],
        c: &Checked<'_>,
    ) -> Vec<(Atom<'a>, Vec<Via<'a>>)> {
        let scopes: Vec<&CheckedRelation<'_>> = c
            .relations
            .iter()
            .filter(|r| r.other_type == other && r.within.is_some() && !r.negate)
            .collect();
        let near = Near { atom, ty: c.target };
        let mut out: Vec<(Atom<'a>, Vec<Via<'a>>)> = Vec::new();
        for link in links {
            for (far, via) in self.reach(atom, *link) {
                let Far::Atom(y) = far else { continue };
                if !self.is_a(y, other) || out.iter().any(|(z, _)| z.id() == y.id()) {
                    continue;
                }
                let mut chain = vec![via];
                let mut inside = true;
                for s in &scopes {
                    let named = s.other_name.map(|n| self.resolve(other, n).name);
                    let w = s.within.as_ref().expect("filtered on within");
                    match (
                        named.as_deref().is_none_or(|n| self.named(y, n)),
                        self.meets(y, other, &w.filters, &w.relations, near),
                    ) {
                        (true, Some(inner)) => chain.extend(inner),
                        _ => inside = false,
                    }
                }
                if inside {
                    out.push((y, chain));
                }
            }
        }
        out
    }

    /// A note for every named far end no atom of its type carries — the
    /// constraint then holds for nothing (or, negated, for everything), and
    /// the reader must be told that is why.
    pub(super) fn unresolved_names(&self, c: &Checked<'_>) -> Vec<String> {
        let mut asked: Vec<(&str, &str, bool)> = c
            .filters
            .iter()
            .filter_map(|f| match (&f.kind, f.op, &f.operand) {
                (ValueKind::Name, FilterOp::Eq, Operand::Text(n)) => {
                    Some((c.target, n.as_str(), f.negate))
                }
                _ => None,
            })
            .collect();
        for r in c.every_relation() {
            if let Some(name) = r.other_name {
                asked.push((r.other_type, name, r.negate));
            }
        }
        let mut notes = Vec::new();
        for (t, name, negate) in asked {
            let res = self.resolve(t, name);
            // A record the owner's identity ruling made of several: said, so
            // the answer's rows are not taken for the documents' own word.
            for a in self
                .of_type(t)
                .into_iter()
                .filter(|a| self.named(*a, &res.name))
            {
                if let Some(ids) = a.attributes().get("ruled_by").and_then(Value::as_array) {
                    let ids: Vec<&str> = ids.iter().filter_map(Value::as_str).collect();
                    if !ids.is_empty() {
                        notes.push(format!(
                            "'{}' is one {t} by the owner's ruling {}.",
                            a.name(),
                            ids.join(", ")
                        ));
                    }
                }
            }
            match res.how {
                How::Exact => {}
                How::Namesakes { candidates } => {
                    notes.push(format!(
                        "'{name}' names {} {t} records with the same name in another order: {}; no record is picked, so the constraint{} is judged on none. If they are one {t}, rule it so (identity rulings).",
                        candidates.len(),
                        candidates
                            .iter()
                            .map(|c| format!("'{c}'"))
                            .collect::<Vec<_>>()
                            .join(", "),
                        if negate { " (negated)" } else { "" }
                    ));
                }
                How::Read {
                    rule,
                    as_name,
                    joint,
                } => {
                    notes.push(format!(
                        "'{name}' names no {t} atom exactly; it is read as '{as_name}' ({rule})."
                    ));
                    for j in joint {
                        notes.push(format!(
                            "'{j}' is a joint record that also carries '{name}': its statements are not '{as_name}''s, so they are not among the rows; they are listed apart (`joint_records`)."
                        ));
                    }
                }
                How::Unresolved { candidates } => {
                    tracing::debug!(
                        name,
                        other_type = t,
                        "atlas traversal: name resolves to no atom"
                    );
                    let could = if candidates.is_empty() {
                        String::new()
                    } else {
                        format!(
                            " It could be any of {}; name one in full.",
                            candidates
                                .iter()
                                .map(|c| format!("'{c}'"))
                                .collect::<Vec<_>>()
                                .join(", ")
                        )
                    };
                    notes.push(format!(
                        "'{name}' names no {t} atom in this atlas; the constraint{} is judged on that.{could}",
                        if negate { " (negated)" } else { "" }
                    ));
                }
            }
        }
        notes
    }

    /// The name a query's `name` is matched as, for atoms of `t`. Exact first:
    /// the folded name, when some atom of `t` carries it. Otherwise, unless
    /// matching is exact only, the fallback rules in order, each taken only
    /// when exactly one atom of `t` meets it: every word of the name is a word
    /// of one of the atom's names ("Beonna", "Hume"), then the spelling is
    /// within one edit of one of them (two from nine letters). A rule that
    /// several atoms meet substitutes nothing and names them; the answer says
    /// which happened, so no substitution is silent.
    pub(super) fn resolve(&self, t: &str, name: &str) -> Resolution {
        let folded = fold(name);
        let key = (t.to_string(), folded.clone());
        if let Some(r) = self.resolved.borrow().get(&key) {
            return r.clone();
        }
        let atoms = self.of_type(t);
        let exact = Resolution {
            name: folded.clone(),
            how: How::Exact,
        };
        let exact_atoms: Vec<Atom<'_>> = atoms
            .iter()
            .copied()
            .filter(|a| self.named(*a, &folded))
            .collect();
        let namesakes: Vec<Atom<'_>> = match exact_atoms.as_slice() {
            [one] => self.reordered_namesakes(*one, &folded),
            _ => Vec::new(),
        };
        let r = if !namesakes.is_empty() {
            let mut candidates: Vec<String> = std::iter::once(exact_atoms[0])
                .chain(namesakes)
                .map(|a| a.name().to_string())
                .collect();
            candidates.sort();
            Resolution {
                // A name no atom carries: the constraint meets no record, as
                // an unresolved name's does (callers match by `name`).
                name: format!("\u{1f}{folded}"),
                how: How::Namesakes { candidates },
            }
        } else if !exact_atoms.is_empty() {
            exact
        } else if self.matching == NameMatch::Exact {
            Resolution {
                name: folded.clone(),
                how: How::Unresolved { candidates: vec![] },
            }
        } else {
            let words: Vec<&str> = name_words(&folded);
            let by_words = |a: &Atom<'_>| {
                !words.is_empty()
                    && self.names_of(*a).iter().any(|n| {
                        let held: Vec<&str> = name_words(n);
                        words.iter().all(|w| held.contains(w))
                    })
            };
            let limit = if folded.chars().count() >= 9 { 2 } else { 1 };
            let by_spelling = |a: &Atom<'_>| {
                folded.chars().count() >= 5
                    && self.names_of(*a).iter().any(|n| edits(n, &folded) <= limit)
            };
            let rules: [(&str, &dyn Fn(&Atom<'_>) -> bool); 2] = [
                (BY_WORDS, &by_words),
                (
                    "the spelling is within one or two letters of it",
                    &by_spelling,
                ),
            ];
            let mut out = Resolution {
                name: folded.clone(),
                how: How::Unresolved { candidates: vec![] },
            };
            for (rule, meets) in rules {
                let hits: Vec<Atom<'_>> = atoms.iter().copied().filter(|a| meets(a)).collect();
                match hits.as_slice() {
                    [] => continue,
                    [one] => {
                        out = Resolution {
                            name: fold(one.name()),
                            how: How::Read {
                                rule,
                                as_name: one.name().to_string(),
                                joint: vec![],
                            },
                        };
                    }
                    // Several, but one alone is not a joint record: the name
                    // is that record's, and the joint ones are listed apart.
                    many if rule == BY_WORDS
                        && many.iter().filter(|a| !self.joint(**a, &words)).count() == 1 =>
                    {
                        let (joint, one): (Vec<Atom<'_>>, Vec<Atom<'_>>) =
                            many.iter().partition(|a| self.joint(**a, &words));
                        let mut joint: Vec<String> =
                            joint.iter().map(|a| a.name().to_string()).collect();
                        joint.sort();
                        out = Resolution {
                            name: fold(one[0].name()),
                            how: How::Read {
                                rule: BY_WORDS_JOINT,
                                as_name: one[0].name().to_string(),
                                joint,
                            },
                        };
                    }
                    many => {
                        let mut candidates: Vec<String> =
                            many.iter().map(|a| a.name().to_string()).collect();
                        candidates.sort();
                        candidates.truncate(6);
                        // Every hit the first's name in another order: one
                        // name held by several records, not several names.
                        let first = fold(many[0].name());
                        let namesakes: BTreeSet<&str> = self
                            .reordered_namesakes(many[0], &first)
                            .iter()
                            .map(|a| a.id())
                            .collect();
                        out.how = if many[1..].iter().all(|a| namesakes.contains(a.id())) {
                            How::Namesakes { candidates }
                        } else {
                            How::Unresolved { candidates }
                        };
                    }
                }
                break;
            }
            out
        };
        self.resolved.borrow_mut().insert(key, r.clone());
        r
    }

    /// The joint records `name` was also found in when it was read as one
    /// record of `t` ([`joint_record`]), by name; empty when none.
    pub(super) fn joint_of(&self, t: &str, name: &str) -> Vec<String> {
        match self.resolve(t, name).how {
            How::Read { joint, .. } => joint,
            _ => Vec::new(),
        }
    }

    /// The atoms of `t` called `name` (canonical name or alias, folded), by id.
    pub(super) fn named_ids(&self, t: &str, name: &str) -> Vec<String> {
        let folded = self.resolve(t, name).name;
        self.of_type(t)
            .into_iter()
            .filter(|a| self.named(*a, &folded))
            .map(|a| a.id().to_string())
            .collect()
    }

    /// How many distinct unjudged atoms could have been rows
    /// ([`Self::blocking`]): what keeps an empty answer from being an absence.
    /// An exclusive pick's unknowns count too: a record with no value of an
    /// attribute whose values exclude each other may hold the one asked for,
    /// and nothing else rules it out, as another stated value would.
    pub(super) fn set_aside(&self) -> usize {
        let mut ids = self.blocking.borrow().clone();
        for u in self.unknowns().into_values().filter(|u| u.exclusive) {
            ids.extend(u.ids);
        }
        ids.len()
    }

    /// One note per (type, attribute) that set atoms aside as unjudged; an
    /// exclusive pick's note names the records. Then one per conflict on an
    /// exclusive attribute the query filtered on.
    pub(super) fn unjudged_notes(&self) -> Vec<String> {
        let mut notes: Vec<String> = self
            .unknowns()
            .iter()
            .filter(|(_, u)| !u.ids.is_empty())
            .map(|((t, a), u)| match (&u.about, u.exclusive) {
                (Some(s), false) => format!(
                    "{} {s} record(s) have no {a} stated by any {t}, so whether one would match is not judged.",
                    u.ids.len()
                ),
                (None, false) => format!(
                    "{} {t} atom(s) set aside: {a} unset or unreadable.",
                    u.ids.len()
                ),
                (Some(s), true) => format!(
                    "{} {s} record(s) have no {a} stated by any {t} that reads, and {a} is exclusive \
                     (one value per record), so whether one holds the value asked for is not judged: {}.",
                    u.ids.len(),
                    self.named_list(&u.ids)
                ),
                (None, true) => format!(
                    "{} {t} atom(s) have no {a} that reads, and {a} is exclusive (one value per \
                     record), so whether one holds the value asked for is not judged: {}.",
                    u.ids.len(),
                    self.named_list(&u.ids)
                ),
            })
            .collect();
        let touched = self.touched.borrow().clone();
        notes.extend(
            self.conflicts(Some(&touched))
                .iter()
                .map(ExclusiveConflict::note),
        );
        notes
    }

    /// Up to ten records as `'name' (id)`, and how many more.
    fn named_list(&self, ids: &BTreeSet<String>) -> String {
        let mut out: Vec<String> = ids
            .iter()
            .take(10)
            .map(|id| format!("'{}' ({id})", self.record_name(id).unwrap_or("?")))
            .collect();
        if ids.len() > 10 {
            out.push(format!("and {} more", ids.len() - 10));
        }
        out.join(", ")
    }

    /// Whether `attr` is declared `exclusive` on `t` (or a type it specializes).
    fn exclusive(&self, t: &str, attr: &str) -> bool {
        self.index
            .effective_attributes(t)
            .iter()
            .any(|a| a.name == attr && a.is_exclusive())
    }

    /// Whether `f` asks for one value of an exclusive attribute of `t`: an
    /// un-negated `eq` on text. The record may be rid of it by stating
    /// another value; a record stating none may hold it.
    fn exclusive_pick(&self, t: &str, f: &CheckedFilter<'_>) -> bool {
        f.op == FilterOp::Eq
            && !f.negate
            && f.kind == ValueKind::Text
            && matches!(f.operand, Operand::Text(_))
            && self.exclusive(t, f.attribute)
    }

    /// The subject type of a statement kind, when `t` is one.
    fn subject_of(&self, t: &str) -> Option<&'a str> {
        self.index
            .get(t)
            .filter(|d| d.kind == TypeKind::Claim)
            .and_then(|d| d.subject.as_deref())
    }

    /// Every record whose atoms give two or more values of an attribute
    /// declared exclusive, on the (type, attribute) pairs in `only` when
    /// given. A record's own attribute holding several values is one; for a
    /// statement kind, the statements about one record stating different
    /// values. Values compare folded.
    pub(super) fn conflicts(
        &self,
        only: Option<&BTreeSet<(String, String)>>,
    ) -> Vec<ExclusiveConflict> {
        let mut out = Vec::new();
        let mut seen: BTreeSet<(String, String)> = BTreeSet::new();
        for d in &self.policies.shape.types {
            for a in self.index.effective_attributes(&d.name) {
                if !a.is_exclusive()
                    || only.is_some_and(|o| !o.contains(&(d.name.clone(), a.name.clone())))
                {
                    continue;
                }
                // record id -> folded value -> the atoms holding it
                let mut by: BTreeMap<&str, BTreeMap<String, BTreeSet<String>>> = BTreeMap::new();
                let about = self.subject_of(&d.name);
                for x in self.of_type(&d.name) {
                    let Some(v) = x.attributes().get(&a.name) else {
                        continue;
                    };
                    let records = match about {
                        Some(_) => x.held(SUBJECT),
                        None => vec![x.id()],
                    };
                    for value in texts(v) {
                        for r in &records {
                            by.entry(r)
                                .or_default()
                                .entry(fold(&value))
                                .or_default()
                                .insert(x.id().to_string());
                        }
                    }
                }
                for (record, values) in by {
                    if values.len() < 2 || !seen.insert((record.to_string(), a.name.clone())) {
                        continue;
                    }
                    out.push(ExclusiveConflict {
                        record: record.to_string(),
                        record_name: self.record_name(record).unwrap_or("?").to_string(),
                        declared_on: d.name.clone(),
                        attribute: a.name.clone(),
                        values: values
                            .into_iter()
                            .map(|(v, ids)| (v, ids.into_iter().collect()))
                            .collect(),
                    });
                }
            }
        }
        out
    }

    /// What could not be judged, per (type, attribute). For an entity or
    /// event, the atoms that lack the attribute or hold it unreadably. For a
    /// statement kind (a claim kind about a declared subject type), a
    /// statement that does not state the attribute is no unknown: it says
    /// nothing of it, and another statement may. The unknowns are the
    /// subjects no statement of the kind states it for, readably, and any
    /// statement holding it unreadably.
    ///
    /// Why: on wessex-hoard-doc (2026-12-06) 24 `coin_fact` statements that
    /// state a coin's mint or weight but not its metal set "which coins are
    /// copper?" aside as not searched, though every coin's metal is stated by
    /// another `coin_fact`; while a coin with no metal stated anywhere was
    /// never counted, as no statement about it was filtered.
    ///
    /// An exclusive pick ([`Self::exclusive_pick`]) adds its (type,
    /// attribute) even when no atom failed to read, since a record with no
    /// statement of the kind at all was never filtered; its unknowns are
    /// scoped to the records the pick was asked of ([`Self::asked_of`]) when
    /// it was asked inside a `<kind>.subject` relation.
    fn unknowns(&self) -> BTreeMap<(String, String), Unknowns> {
        let unjudged = self.unjudged.borrow();
        let picked = self.picked.borrow();
        let asked_of = self.asked_of.borrow();
        let none = BTreeSet::new();
        let keys: BTreeSet<&(String, String)> = unjudged.keys().chain(picked.iter()).collect();
        keys.into_iter()
            .map(|key| {
                let (t, a) = key;
                let ids = unjudged.get(key).unwrap_or(&none);
                let exclusive = picked.contains(key);
                let unknown = match self.subject_of(t) {
                    None => Unknowns {
                        about: None,
                        ids: ids.clone(),
                        exclusive,
                    },
                    Some(s) => {
                        let mut u = self.subjects_without(t, a, s, ids);
                        u.exclusive = exclusive;
                        if let Some(scope) = asked_of.get(key).filter(|_| exclusive) {
                            // Keep the unreadable statements and the records asked of.
                            u.ids.retain(|id| {
                                scope.contains(id)
                                    || self
                                        .by_id
                                        .get(id.as_str())
                                        .is_some_and(|x| !self.is_a(*x, s))
                            });
                        }
                        u
                    }
                };
                (key.clone(), unknown)
            })
            .collect()
    }

    /// The `subject_type` atoms no `kind` statement states `attr` for, and
    /// the statements among `unjudged` that hold it unreadably.
    fn subjects_without(
        &self,
        kind: &str,
        attr: &str,
        subject_type: &str,
        unjudged: &BTreeSet<String>,
    ) -> Unknowns {
        let mut stated: BTreeSet<&str> = BTreeSet::new();
        let mut ids: BTreeSet<String> = BTreeSet::new();
        for c in self.of_type(kind) {
            let holds = c.attributes().get(attr).is_some_and(|v| !v.is_null());
            if !holds {
                continue;
            }
            if unjudged.contains(c.id()) {
                // Stated, but in a form that does not read.
                ids.insert(c.id().to_string());
            } else {
                stated.extend(c.held(SUBJECT));
            }
        }
        for s in self.of_type(subject_type) {
            if !stated.contains(s.id()) {
                ids.insert(s.id().to_string());
            }
        }
        Unknowns {
            about: Some(subject_type.to_string()),
            ids,
            exclusive: false,
        }
    }
}

/// Why a sum could not add an atom's value: it is reported, never zeroed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Unsummed {
    Unset,
    NoNumber,
    MoreThanOne,
    Signed,
}

impl Unsummed {
    pub(super) fn reason(self) -> &'static str {
        match self {
            Unsummed::Unset => "unset",
            Unsummed::NoNumber => "no number",
            Unsummed::MoreThanOne => "more than one number",
            Unsummed::Signed => "a sign the quantity reader does not read",
        }
    }
}

/// A far end a link reaches: an atom, or the text of a ref that names no atom.
enum Far<'a> {
    Atom(Atom<'a>),
    Text(&'a str),
}

/// A time or quantity value as spans: a number as itself (a year as its
/// year), a string by the one reader of each ([`time_spans`], [`numbers`]),
/// an array as all its members' (statements read together, [`Joining`]).
fn spans_of(v: &Value, kind: ValueKind) -> Vec<(f64, f64)> {
    match (v, kind) {
        (Value::Number(n), ValueKind::Time) => {
            n.as_f64().map(|y| (y, y + 1.0)).into_iter().collect()
        }
        (Value::Number(n), _) => n.as_f64().map(|x| (x, x)).into_iter().collect(),
        (Value::String(s), ValueKind::Time) => time_spans(s),
        (Value::String(s), _) => numbers(s).into_iter().map(|x| (x, x)).collect(),
        (Value::Array(xs), _) => xs.iter().flat_map(|x| spans_of(x, kind)).collect(),
        _ => Vec::new(),
    }
}

/// The non-empty strings an attribute value holds (a string, or an array of
/// them).
fn strings(v: &Value) -> Vec<&str> {
    match v {
        Value::String(s) if !s.trim().is_empty() => vec![s.as_str()],
        Value::Array(xs) => xs.iter().flat_map(strings).collect(),
        _ => Vec::new(),
    }
}

/// An attribute value as text forms: strings as held, numbers and booleans
/// spelled out; empty when unset.
fn texts(v: &Value) -> Vec<String> {
    match v {
        Value::Number(n) => vec![n.to_string()],
        Value::Bool(b) => vec![b.to_string()],
        other => strings(other).into_iter().map(str::to_string).collect(),
    }
}

/// Does `needle` occur in `hay` starting at a word boundary? Both folded.
/// "Egypt" finds "Egypt (vicinity of Demanhur)" and "Egyptian", not "gypt".
fn word_start(hay: &str, needle: &str) -> bool {
    !needle.is_empty()
        && hay.match_indices(needle).any(|(i, _)| {
            hay[..i]
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_alphanumeric())
        })
}

/// Which statements of one kind a condition on one statement reads together
/// ([`Judge::value`]).
///
/// - `Pinned` (the default): statements of one kind about the same record
///   pinned to overlapping words of one document text. A reader may split one
///   sentence into several statements, each holding some of its fields
///   (wessex-hoard-doc, install-proof read, 2026-12-06: "A silver penny of
///   Beonna, ... struck at the Gipeswic mint" as three `coin_fact`s holding
///   the metal, the ruler and the mint apart); they are still one statement
///   of the source, so their fields are read joined. Two values of one field
///   are both kept.
/// - `Subject`: every statement of one kind about the same record, wherever
///   it is pinned. A looser reading than the source's: the answer uses it
///   only to test whether an empty answer is the record's silence.
/// - `None`: each statement alone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Joining {
    None,
    #[default]
    Pinned,
    Subject,
}

/// The pin a document read puts on a claim (`resolution_rules::PIN_ATTRIBUTE`
/// in corpus-engine, which this crate does not link).
const PIN: &str = "__document_read_pin";

/// Statement id -> its siblings (the other statements read with it), by
/// `joining`. Only claims of a kind with a subject take part.
fn siblings<'a>(
    claims: &'a [Claim],
    index: &TypeIndex<'_>,
    joining: Joining,
) -> HashMap<&'a str, Vec<&'a Claim>> {
    // (kind, subject, document, text) -> the claims and their spans
    let mut keyed: BTreeMap<(&str, &str, String, String), Vec<(&'a Claim, f64, f64)>> =
        BTreeMap::new();
    for c in claims {
        let (Some(kind), Some(subject)) = (c.claim_kind.as_deref(), c.subject.as_ref()) else {
            continue;
        };
        if index.get(kind).is_none_or(|d| d.subject.is_none()) {
            continue;
        }
        let pin = c.attributes.get(PIN);
        let (doc, text, start, end) = match (joining, pin) {
            (Joining::None, _) => return HashMap::new(),
            (Joining::Subject, _) => (String::new(), String::new(), 0.0, 1.0),
            (Joining::Pinned, Some(p)) => match (p["start"].as_f64(), p["end"].as_f64()) {
                (Some(s), Some(e)) if e > s => (
                    p["document"].as_str().unwrap_or("").to_string(),
                    p["text_sha256"].as_str().unwrap_or("").to_string(),
                    s,
                    e,
                ),
                _ => continue,
            },
            (Joining::Pinned, None) => continue,
        };
        keyed
            .entry((kind, subject.as_str(), doc, text))
            .or_default()
            .push((c, start, end));
    }
    let mut out: HashMap<&'a str, Vec<&'a Claim>> = HashMap::new();
    for (_, mut spans) in keyed {
        // Overlapping spans, chained, are one group.
        spans.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.2.total_cmp(&b.2)));
        let mut groups: Vec<(f64, Vec<&'a Claim>)> = Vec::new();
        for (c, s, e) in spans {
            match groups.last_mut() {
                Some((end, members)) if s < *end => {
                    *end = end.max(e);
                    members.push(c);
                }
                _ => groups.push((e, vec![c])),
            }
        }
        for (_, members) in groups.into_iter().filter(|(_, m)| m.len() > 1) {
            for c in &members {
                out.insert(
                    c.id.as_str(),
                    members.iter().filter(|o| o.id != c.id).copied().collect(),
                );
            }
        }
    }
    out
}

/// How a query's names are matched to atoms: `Loose` (the default) adds the
/// fallback rules of [`Judge::resolve`] when the exact name matches nothing;
/// `Exact` matches the folded name only.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NameMatch {
    Exact,
    #[default]
    Loose,
}

/// A query name as the matcher reads it: the folded name to match, and how.
#[derive(Clone, Debug)]
pub(super) struct Resolution {
    pub(super) name: String,
    pub(super) how: How,
}

#[derive(Clone, Debug)]
pub(super) enum How {
    Exact,
    /// Read as the one atom `as_name` by `rule`. `joint` names the joint
    /// records the rule also met ([`joint_record`]): not this record, listed
    /// apart, never substituted.
    Read {
        rule: &'static str,
        as_name: String,
        joint: Vec<String>,
    },
    Unresolved {
        candidates: Vec<String>,
    },
    /// Matched, exactly or by its words, by several records that hold one
    /// name in different orders (a person's two addresses): none is picked,
    /// and the owner's identity ruling, not the engine, says whether they
    /// are one.
    Namesakes {
        candidates: Vec<String>,
    },
}

/// The by-words rule's name, as the answer's notes give it.
const BY_WORDS: &str = "every word of the name is in that name";
/// The by-words rule when it met one record and joint records beside it.
const BY_WORDS_JOINT: &str =
    "every word of the name is in that name; the other records it is in are joint records";

/// Is an atom with these (folded) names a joint record of the one `words`
/// names: one of its names joins two or more names with "and" or "&", and
/// every word of the query name is in one of the joined parts. "Karl Marx and
/// Friedrich Engels" is a joint record for "Marx"; "Karl Marx" is not.
/// Why: "Marx" met both, and the name rule picked neither, so "What positions
/// do Marx and Engels take on private property?" named no record
/// (communist-manifesto-doc, 2026-12-07). A question about Marx asks about
/// the person; what the two said together is theirs jointly, not his alone,
/// so it is listed apart, never merged into his rows nor dropped.
fn joint_record(names: &[String], words: &[&str]) -> bool {
    names.iter().any(|n| {
        let parts: Vec<Vec<&str>> = n
            .split(['&', ','])
            .flat_map(|p| p.split(" and "))
            .map(|p| p.split_whitespace().collect::<Vec<&str>>())
            .filter(|p| !p.is_empty())
            .collect();
        parts.len() > 1 && parts.iter().any(|p| words.iter().all(|w| p.contains(w)))
    })
}

/// The words of a name for the every-word rule: split at spaces and commas,
/// each word stripped of the punctuation around it, words with no letter or
/// digit dropped. Why: a mail header writes a person "Causholli, Monika", and
/// split at spaces alone its first word was "causholli," with the comma, so
/// "Monika Causholli" met no record while "Monika" did (work-mail miniature,
/// 2026-12-09: "Pete Davis" against "Davis, Pete", "Eugenio Perez" against
/// "Perez, Eugenio").
fn name_words(name: &str) -> Vec<&str> {
    name.split(|c: char| c.is_whitespace() || c == ',')
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()))
        .filter(|w| !w.is_empty())
        .collect()
}

/// Levenshtein distance over chars.
fn edits(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let cur = row[j + 1];
            row[j + 1] = (prev + usize::from(ca != *cb)).min(row[j] + 1).min(cur + 1);
            prev = cur;
        }
    }
    row[b.len()]
}
