// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/understanding-atlas/src/atlas_traversal/typed.rs@4b029d3d0
//! Typed query — the ONE decider for "which atoms of a declared type".
//!
//! The keyword classifier mints two declared-type plans, `Enumerate` ("which
//! coins are in this catalogue") and `Aggregate` ("how many coins by metal").
//! Both construct a [`TypedQuery`] and run through [`execute`], so a listing
//! and a tally cannot answer "is this atom a coin" two different ways. A query
//! handed in whole (`svrn enrich atlas-query --typed`) is the general form:
//!
//! ```json
//! {"target_type": "hoard",
//!  "filters":   [{"attribute": "findspot", "op": "contains", "value": "Egypt", "negate": false}],
//!  "relations": [{"relation": "holds_coins_of", "other_type": "mint", "other_name": "Abydus",
//!                 "negate": true, "where": null}],
//!  "aggregate": "none", "aggregate_over": null}
//! ```
//!
//! A filter compares one declared attribute (or `name`) by `eq`, `lt`, `gt` or
//! `contains` with a literal, or by `eq`, `lt` or `gt` with another attribute
//! of its kind: `{"attribute": "reorder_level"}`, of the same atom, or, inside
//! a `where`, `{"target": "invoiced_amount"}`, of the query's target. A relation constraint asks for a far-end atom of `other_type`
//! joined by a declared relation type or a ref attribute spelled
//! `<type>.<attribute>`, optionally NAMED and optionally meeting a `where` of
//! its own filters and relations, which may carry a `where` of their own, to
//! [`MAX_DEPTH`] levels of relations (the probe's depth was 2, by the types;
//! see [`Where`] for why the port went past it). `aggregate` is `none`, `count`, `argmax` /
//! `argmin` over a time or quantity attribute or a related type (the count of
//! distinct linked atoms meeting that relation's `where`), `tally` by an
//! attribute, or `sum` of a quantity attribute, per value of an optional
//! `group_by` attribute (a ref groups by the record it holds). The shape is the one the feature-fidelity query-layer probe
//! validated (`research/ontology-retrieval/ontology-proof/ans/k2_query.py`).
//!
//! Every query is checked against the declared vocabulary before it runs, and
//! a name the vocabulary does not hold is refused, never skipped. The per-atom
//! judgements — names, intervals, links, absence — are in [`super::typed_match`],
//! the vocabulary check in [`super::typed_check`], the grouping a tally and a
//! sum share in [`super::typed_group`].

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::enrichment::ontology::TypeIndex;

use super::engine::{AtlasView, TraversalResult};
use super::typed_check::{check, Checked, Operand, Over, Shape, ValueKind};
use super::typed_group::{sum_headline, tally_headline};
use super::typed_match::{Atom, Judge, Via};
pub use super::typed_match::{ExclusiveConflict, Joining, NameMatch};

/// A question over the atoms of one declared type.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "TypedQueryWire", into = "TypedQueryWire")]
pub struct TypedQuery {
    /// The author's declared type; its `specializes` descendants count as it.
    pub target_type: String,
    /// Every filter must hold.
    pub filters: Vec<AttrFilter>,
    /// Every relation constraint must hold (or, negated, must not).
    pub relations: Vec<RelationConstraint>,
    /// What to answer about the atoms that qualify.
    pub aggregate: AnswerShape,
    /// The parts of the question this query does not express, in the
    /// question's words, as its writer reports them: a condition the schema
    /// has no attribute or relation for, or one the writer could not place.
    /// The executor ignores it; the answer is then not `stated` or `searched,
    /// not found`, since the rows answer a weaker question than was asked.
    /// Why: the query writer dropped what it could not express and the answer
    /// came back stated (wessex-hoard-doc dev set, 2026-12-05: "struck for the
    /// king of the East Angles" ran as any ruler's coins, four rows;
    /// "attributions graded metallurgical" ran as every attribution).
    pub not_expressed: Vec<String>,
}

/// One comparison on an attribute of the atom (or on its `name`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AttrFilter {
    /// A declared attribute of the type, or `name` (canonical name or alias).
    pub attribute: String,
    pub op: FilterOp,
    pub value: Scalar,
    #[serde(default)]
    pub negate: bool,
    /// The question's own words that ask for the exclusion ("not", "never",
    /// "without", "other than"), when `negate` is set; see
    /// [`TypedQuery::unasked_negation`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asked_by: Option<String>,
}

/// How a filter compares. `lt`/`gt` apply to time and quantity attributes,
/// `contains` to text and `name`, `eq` to all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FilterOp {
    Eq,
    Lt,
    Gt,
    Contains,
}

/// A filter's operand, as JSON spells it: a literal, or another attribute.
/// A time is a signed year (B.C. negative), as a number or as text
/// ("318 B.C."), or a date.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Scalar {
    Number(serde_json::Number),
    Text(String),
    Attr(AttrOperand),
}

/// Another attribute as a filter's operand, compared value with value: an
/// object with exactly one key, which says whose attribute it is. `attribute`
/// is the atom the filter is on ("counted below its own reorder_level");
/// `target` is the query's target, so inside a relation's `where` the far end
/// is compared with the near one ("an order total unlike the invoice's
/// amount"). At the top level the two are the same atom.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttrOperand {
    Attribute(String),
    Target(String),
}

/// A far-end atom the target must (or, negated, must not) be joined to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelationConstraint {
    /// A declared relation type, or a ref attribute spelled `<type>.<attr>`.
    pub relation: String,
    pub other_type: String,
    /// The far end's canonical name or alias; `None` = any.
    #[serde(default)]
    pub other_name: Option<String>,
    #[serde(default)]
    pub negate: bool,
    /// The question's words that ask for the exclusion, when `negate` is set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asked_by: Option<String>,
    /// Conditions on the far end itself.
    #[serde(default, rename = "where")]
    pub within: Option<Where>,
}

/// The far end's own filters and relations. A relation here may carry a
/// `where` of its own, to [`MAX_DEPTH`] levels of relations in all, which the
/// check refuses past.
///
/// The probe stopped at depth 2 by this type's shape (a `where`'s relations
/// had no `where`). That held while relations joined entities directly. Once
/// claim kinds became queryable (2026-11-16), two records are joined THROUGH a
/// statement (a case and a justice through a `vote` claim), so each hop between
/// records is two levels and depth 2 reached one hop. "The dissents in the cases
/// whose majority opinion Justice Black wrote" is vote -> case -> vote ->
/// person: on the whole-game dev questions (2026-11-17) the model wrote that
/// nesting, the parse refused the inner `where`, and it fell back to a query per
/// case. Depth 4 is two record hops through statements.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Where {
    #[serde(default)]
    pub filters: Vec<AttrFilter>,
    #[serde(default)]
    pub relations: Vec<Hop>,
}

/// A relation constraint inside a `where`. Its own `where` is absent from the
/// wire when unset, so a depth-2 query serialises as the probe wrote it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hop {
    pub relation: String,
    pub other_type: String,
    #[serde(default)]
    pub other_name: Option<String>,
    #[serde(default)]
    pub negate: bool,
    /// The question's words that ask for the exclusion, when `negate` is set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asked_by: Option<String>,
    #[serde(default, rename = "where", skip_serializing_if = "Option::is_none")]
    pub within: Option<Where>,
    /// The far end is the very record the query asks about (its target), not
    /// any of its type: "members who spoke about a company *they* traded"
    /// reaches from a member to a company and back through a trade to the same
    /// member. Its type is the target's; it names no other record.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub same_as_target: bool,
}

/// The most levels of relations a query nests: a top-level relation is level
/// 1, a relation inside its `where` level 2, and so on.
pub const MAX_DEPTH: usize = 4;

/// The answer's shape over the qualifying atoms. The `String` is the wire's
/// `aggregate_over`, carried only by the shapes that need one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnswerShape {
    /// The atoms themselves.
    None,
    /// How many atoms qualify (the rows still list them, cited).
    Count,
    /// The atoms with the highest value: a time or quantity attribute (an
    /// interval's END), or a related type (how many linked atoms).
    Argmax(String),
    /// The lowest: an interval's START, or the fewest linked atoms.
    Argmin(String),
    /// A count of the atoms per value of one declared attribute.
    Tally(String),
    /// The total of a quantity attribute (`aggregate_over`) over the atoms,
    /// per value of `by` (the wire's `group_by`; `None` = one total).
    Sum { over: String, by: Option<String> },
}

/// `aggregate` + `aggregate_over` as JSON spells them.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct TypedQueryWire {
    target_type: String,
    #[serde(default)]
    filters: Vec<AttrFilter>,
    #[serde(default)]
    relations: Vec<RelationConstraint>,
    #[serde(default)]
    aggregate: AggregateWord,
    #[serde(default)]
    aggregate_over: Option<String>,
    /// Only `sum` takes one; absent from the wire when unset, so a query
    /// without it serialises as it was written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    group_by: Option<String>,
    /// Absent from the wire when empty, so a query that expresses all of its
    /// question serialises as it was written.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    not_expressed: Vec<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum AggregateWord {
    #[default]
    None,
    Count,
    Argmax,
    Argmin,
    Tally,
    Sum,
}

impl TryFrom<TypedQueryWire> for TypedQuery {
    type Error = String;

    /// An `aggregate_over` or `group_by` the shape does not use, or a missing
    /// `aggregate_over` it needs, is refused here rather than ignored or
    /// defaulted.
    fn try_from(w: TypedQueryWire) -> Result<Self, String> {
        use AggregateWord as A;
        if let (word, Some(by)) = (w.aggregate, &w.group_by) {
            if word != A::Sum {
                return Err(format!(
                    "aggregate {word:?} takes no group_by (got '{by}'); only sum groups"
                ));
            }
        }
        let aggregate = match (w.aggregate, w.aggregate_over) {
            (A::None, None) => AnswerShape::None,
            (A::Count, None) => AnswerShape::Count,
            (A::Argmax, Some(o)) => AnswerShape::Argmax(o),
            (A::Argmin, Some(o)) => AnswerShape::Argmin(o),
            (A::Tally, Some(o)) => AnswerShape::Tally(o),
            (A::Sum, Some(o)) => AnswerShape::Sum {
                over: o,
                by: w.group_by,
            },
            (word @ (A::None | A::Count), Some(o)) => {
                return Err(format!(
                    "aggregate {word:?} takes no aggregate_over (got '{o}')"
                ))
            }
            (word, None) => return Err(format!("aggregate {word:?} needs an aggregate_over")),
        };
        Ok(TypedQuery {
            target_type: w.target_type,
            filters: w.filters,
            relations: w.relations,
            aggregate,
            not_expressed: w.not_expressed,
        })
    }
}

impl From<TypedQuery> for TypedQueryWire {
    fn from(q: TypedQuery) -> Self {
        let (aggregate, aggregate_over, group_by) = match q.aggregate {
            AnswerShape::None => (AggregateWord::None, None, None),
            AnswerShape::Count => (AggregateWord::Count, None, None),
            AnswerShape::Argmax(o) => (AggregateWord::Argmax, Some(o), None),
            AnswerShape::Argmin(o) => (AggregateWord::Argmin, Some(o), None),
            AnswerShape::Tally(o) => (AggregateWord::Tally, Some(o), None),
            AnswerShape::Sum { over, by } => (AggregateWord::Sum, Some(over), by),
        };
        TypedQueryWire {
            target_type: q.target_type,
            filters: q.filters,
            relations: q.relations,
            aggregate,
            aggregate_over,
            group_by,
            not_expressed: q.not_expressed,
        }
    }
}

impl TypedQuery {
    /// Every atom of `target_type` — the `Enumerate` plan.
    pub fn listing(target_type: &str) -> Self {
        Self {
            target_type: target_type.to_string(),
            filters: Vec::new(),
            relations: Vec::new(),
            aggregate: AnswerShape::None,
            not_expressed: Vec::new(),
        }
    }

    /// The atoms of `target_type` tallied by `over` — the `Aggregate` plan.
    pub fn tally(target_type: &str, over: &str) -> Self {
        Self {
            aggregate: AnswerShape::Tally(over.to_string()),
            ..Self::listing(target_type)
        }
    }

    /// Does the query constrain the set at all? An unconstrained listing is
    /// the catalogue ("coin: 7 in this atlas"); a constrained one is an answer.
    fn constrained(&self) -> bool {
        !self.filters.is_empty() || !self.relations.is_empty()
    }

    /// The query with every negated filter and relation taken out, at every
    /// level: what it asks for before it excludes anything. `None` when it
    /// negates nothing. For an empty answer, whether the emptiness is the
    /// record's or the query's own (`ontology_query`'s absence check).
    pub fn without_negations(&self) -> Option<TypedQuery> {
        fn strip_where(w: &Where) -> Where {
            Where {
                filters: w.filters.iter().filter(|f| !f.negate).cloned().collect(),
                relations: w
                    .relations
                    .iter()
                    .filter(|h| !h.negate)
                    .map(|h| Hop {
                        within: h.within.as_ref().map(strip_where),
                        ..h.clone()
                    })
                    .collect(),
            }
        }
        fn negates(w: &Where) -> bool {
            w.filters.iter().any(|f| f.negate)
                || w.relations
                    .iter()
                    .any(|h| h.negate || h.within.as_ref().is_some_and(negates))
        }
        let any = self.filters.iter().any(|f| f.negate)
            || self
                .relations
                .iter()
                .any(|r| r.negate || r.within.as_ref().is_some_and(negates));
        if !any {
            return None;
        }
        Some(TypedQuery {
            filters: self.filters.iter().filter(|f| !f.negate).cloned().collect(),
            relations: self
                .relations
                .iter()
                .filter(|r| !r.negate)
                .map(|r| RelationConstraint {
                    within: r.within.as_ref().map(strip_where),
                    ..r.clone()
                })
                .collect(),
            ..self.clone()
        })
    }

    /// The query with every filter `drop` picks taken out, at every level;
    /// `drop` is given the type the filter is on (the target, or a `where`'s
    /// far end). `None` when it picks none.
    pub fn without_filters(&self, drop: &dyn Fn(&str, &AttrFilter) -> bool) -> Option<TypedQuery> {
        fn strip_where(
            t: &str,
            w: &Where,
            drop: &dyn Fn(&str, &AttrFilter) -> bool,
            any: &mut bool,
        ) -> Where {
            let filters = w
                .filters
                .iter()
                .filter(|f| {
                    let d = drop(t, f);
                    *any |= d;
                    !d
                })
                .cloned()
                .collect();
            let relations = w
                .relations
                .iter()
                .map(|h| Hop {
                    within: h
                        .within
                        .as_ref()
                        .map(|w| strip_where(&h.other_type, w, drop, any)),
                    ..h.clone()
                })
                .collect();
            Where { filters, relations }
        }
        let mut any = false;
        let t = self.target_type.as_str();
        let filters = self
            .filters
            .iter()
            .filter(|f| {
                let d = drop(t, f);
                any |= d;
                !d
            })
            .cloned()
            .collect();
        let relations = self
            .relations
            .iter()
            .map(|r| RelationConstraint {
                within: r
                    .within
                    .as_ref()
                    .map(|w| strip_where(&r.other_type, w, drop, &mut any)),
                ..r.clone()
            })
            .collect();
        any.then(|| TypedQuery {
            filters,
            relations,
            ..self.clone()
        })
    }

    /// Every filter at every level, with the type it is on (the target, or a
    /// `where`'s far end), and the filter in the words `asked_as` uses.
    pub fn filters_on(&self) -> Vec<(String, AttrFilter, String)> {
        fn walk(
            t: &str,
            filters: &[AttrFilter],
            relations: &[Hop],
            out: &mut Vec<(String, AttrFilter, String)>,
        ) {
            for f in filters {
                out.push((t.to_string(), f.clone(), filter_in_words(t, f)));
            }
            for h in relations {
                if let Some(w) = &h.within {
                    walk(&h.other_type, &w.filters, &w.relations, out);
                }
            }
        }
        let hops: Vec<Hop> = self.relations.iter().map(hop_of).collect();
        let mut out = Vec::new();
        walk(&self.target_type, &self.filters, &hops, &mut out);
        out
    }

    /// Why the query can match nothing by its form alone, if it can: a
    /// condition and its exact negation at one level (the same filter, op and
    /// value; or the same relation to the same other type, name and `where`),
    /// at the top or inside any `where`. Such a query is refused, not run.
    /// Why: the engine's query writer padded queries with a negated twin of
    /// its own condition ("coins struck at London and not struck at London";
    /// wessex-hoard-doc and sep-consciousness-doc dev runs, 2026-12-06), and
    /// the empty answer came back "not searched" for questions the record
    /// answers. A refusal names the two conditions, so the writer can correct
    /// its own query; dropping one silently would run a query nobody wrote.
    pub fn negated_twin(&self) -> Option<String> {
        let t = self.target_type.as_str();
        let hops: Vec<Hop> = self.relations.iter().map(hop_of).collect();
        twin_at(t, t, &self.filters, &hops)
    }

    /// Why the query excludes what `question` never asked to exclude, if it
    /// does: every negated filter and relation, at every level, must carry in
    /// `asked_by` the question's own words that ask for the exclusion, and
    /// those words must be in the question (compared with case and
    /// punctuation folded, whole words). The first that fails is named.
    /// Why: an answer cites the source's words for each fact; a narrowing by
    /// exclusion cites the question's. The query writer added "not linked to
    /// any attribution" to "Which coins were struck at Eoforwic?", and the
    /// answer came back `stated` without the one coin that has attributions
    /// (wessex-hoard-doc, 2026-12-07). The check reads words, not meaning:
    /// words of the question that ask for no exclusion pass it.
    pub fn unasked_negation(&self, question: &str) -> Option<String> {
        let asked = fold(question);
        let refuse = |condition: String, words: &Option<String>| {
            let words = words.as_deref().map(str::trim).filter(|w| !w.is_empty());
            match words {
                None => Some(format!(
                    "the query excludes \"{condition}\", but its `asked_by` names no words of the question that ask for that exclusion. Quote them (\"not\", \"never\", \"without\", \"other than\"), or drop the condition if the question does not ask for it."
                )),
                Some(w) if !fold(w).trim().is_empty() && asked.contains(&fold(w)) => None,
                Some(w) => Some(format!(
                    "the query excludes \"{condition}\" as asked by \"{w}\", but the question does not say \"{w}\". Quote the question's own words that ask for the exclusion, or drop the condition if the question does not ask for it."
                )),
            }
        };
        fn walk(
            target: &str,
            filters: &[AttrFilter],
            relations: &[Hop],
            refuse: &dyn Fn(String, &Option<String>) -> Option<String>,
        ) -> Option<String> {
            filters
                .iter()
                .filter(|f| f.negate)
                .find_map(|f| refuse(filter_in_words(target, f), &f.asked_by))
                .or_else(|| {
                    relations.iter().find_map(|h| {
                        h.negate
                            .then(|| refuse(hop_in_words(target, h), &h.asked_by))
                            .flatten()
                            .or_else(|| {
                                h.within
                                    .as_ref()
                                    .and_then(|w| walk(target, &w.filters, &w.relations, refuse))
                            })
                    })
                })
        }
        let hops: Vec<Hop> = self.relations.iter().map(hop_of).collect();
        walk(&self.target_type, &self.filters, &hops, &refuse)
    }

    /// Why the query holds a value condition `question` does not ask for, if
    /// it does; `statements` are the declared statement (claim) kinds. The
    /// principle is [`Self::unasked_negation`]'s, carried to every value: a
    /// condition cites the question's words that ask for it. Read by form, at
    /// every level, the first that fails named:
    /// - a `name` filter or a relation's `other_name` whose name is not in the
    ///   question (case and punctuation folded, whole words);
    /// - a `name` filter on the target naming a record the query also joins
    ///   the target to (the question names it once, as the other end);
    /// - an `other_name` on a statement kind, which has no name;
    /// - any other filter whose `asked_by` names no words of the question.
    /// Why: the writer gave "Who are the sons of Fyodor Pavlovitch?" a target
    /// filter `name contains 'son'` or `name eq 'Fyodor Pavlovitch'` on 3, 1
    /// and 5 of 5 asks, and named him on a kinship statement on 2 of 5
    /// marriage asks (brothers-karamazov-book-1-doc, 2026-12-07); each
    /// emptied the answer, and the sons came back `searched, not found`, a
    /// wrong absence.
    pub fn unasked_value(&self, question: &str, statements: &[String]) -> Option<String> {
        let mut q = self.clone();
        q.strays(question, statements, false)
            .into_iter()
            .next()
            .map(|s| s.1)
    }

    /// The query without exactly the conditions [`Self::unasked_value`]
    /// refuses that are names (a `name` filter is taken out; a relation's
    /// `other_name` is set to any), each taken out in words; `None` when there
    /// is none. A filter on any other attribute is kept even uncited: taking
    /// out "tie 'son of'" would answer every kin as the sons, a wrong
    /// `stated`. Only the engine's own query writer uses this, after its
    /// retry, and the caller says what was dropped wherever the answer is
    /// shown.
    pub fn without_unasked_values(
        &self,
        question: &str,
        statements: &[String],
    ) -> Option<(TypedQuery, Vec<String>)> {
        let mut q = self.clone();
        let dropped: Vec<String> = q
            .strays(question, statements, true)
            .into_iter()
            .filter(|s| s.2)
            .map(|s| s.0)
            .collect();
        (!dropped.is_empty()).then_some((q, dropped))
    }

    /// Each value condition [`Self::unasked_value`] refuses: (the condition
    /// in words, why, whether it is a name the writer's fallback drops). With
    /// `drop`, the droppable ones are taken out of `self` as they are found.
    fn strays(
        &mut self,
        question: &str,
        statements: &[String],
        drop: bool,
    ) -> Vec<(String, String, bool)> {
        let asked = fold(question);
        let in_question = |v: &str| {
            let v = fold(v);
            !v.trim().is_empty() && asked.contains(&v)
        };
        fn names(relations: &[Hop], out: &mut Vec<String>) {
            for h in relations {
                if let (Some(n), false) = (&h.other_name, h.negate) {
                    out.push(fold(n));
                }
                if let Some(w) = &h.within {
                    names(&w.relations, out);
                }
            }
        }
        let target = self.target_type.clone();
        let mut hops: Vec<Hop> = self.relations.iter().map(hop_of).collect();
        let mut joined = Vec::new();
        names(&hops, &mut joined);
        let mut out = Vec::new();
        // The target's own name filters, against the records it is joined to
        // (one the question does not name is `walk`'s, below).
        let mut kept = Vec::new();
        for f in std::mem::take(&mut self.filters) {
            let stray = match (&f.value, f.attribute.as_str(), f.negate) {
                (Scalar::Text(v), "name", false) if in_question(v) && joined.contains(&fold(v)) => Some(format!(
                    "the query asks for each {target} {} and also joins the {target} to the record named '{v}'; the question names '{v}' once, as one of the two. Keep the name where the question puts it.",
                    filter_in_words(&target, &f)
                )),
                _ => None,
            };
            match stray {
                Some(why) => {
                    out.push((filter_in_words(&target, &f), why, true));
                    if !drop {
                        kept.push(f);
                    }
                }
                None => kept.push(f),
            }
        }
        self.filters = kept;
        fn walk(
            target: &str,
            on: &str,
            filters: &mut Vec<AttrFilter>,
            relations: &mut [Hop],
            ctx: &(&dyn Fn(&str) -> bool, &[String], bool),
            out: &mut Vec<(String, String, bool)>,
        ) {
            let (in_question, statements, drop) = (ctx.0, ctx.1, ctx.2);
            let mut kept = Vec::new();
            for f in std::mem::take(filters) {
                if f.negate {
                    kept.push(f);
                    continue;
                }
                let words = filter_in_words(target, &f);
                let name_stray = match (&f.value, f.attribute.as_str()) {
                    (Scalar::Text(v), "name") if !in_question(v) => Some(format!(
                        "the query asks for each {on} {words}, but the question does not name '{v}'. Name a record only as the question names it, or drop the condition."
                    )),
                    _ => None,
                };
                if let Some(why) = name_stray {
                    out.push((words, why, true));
                    if !drop {
                        kept.push(f);
                    }
                    continue;
                }
                if f.attribute != "name" {
                    let cited = f
                        .asked_by
                        .as_deref()
                        .map(str::trim)
                        .filter(|w| !w.is_empty());
                    let why = match cited {
                        None => Some(format!(
                            "the query asks for each {on} {words}, but its `asked_by` names no words of the question that ask for it. Quote them, or drop the condition if the question does not ask for it."
                        )),
                        Some(w) if !in_question(w) => Some(format!(
                            "the query asks for each {on} {words} as asked by \"{w}\", but the question does not say \"{w}\". Quote the question's own words that ask for it, or drop the condition if the question does not ask for it."
                        )),
                        Some(w) if numeric(&f.value) && !holds_number(w) => Some(format!(
                            "the query asks for each {on} {words} as asked by \"{w}\", but \"{w}\" holds no date, year or amount: it asks for the {} to be shown, not for one value of it. Leave the condition out; the rows show each {}.",
                            f.attribute, f.attribute
                        )),
                        Some(_) => None,
                    };
                    if let Some(why) = why {
                        out.push((words, why, false));
                    }
                }
                kept.push(f);
            }
            *filters = kept;
            for h in relations.iter_mut() {
                if !h.negate {
                    if let Some(n) = h.other_name.clone() {
                        let words = hop_in_words(
                            target,
                            &Hop {
                                within: None,
                                ..h.clone()
                            },
                        );
                        let why = if statements.iter().any(|s| *s == h.other_type) {
                            Some(format!(
                                "the query asks for each {on} {words}, but a {} is a statement, which has no name: '{n}' is a record the statement is about or names. Name it on the statement's own relation to that record.",
                                h.other_type
                            ))
                        } else if !in_question(&n) {
                            Some(format!(
                                "the query asks for each {on} {words}, but the question does not name '{n}'. Name a record only as the question names it, or ask for any {}.",
                                h.other_type
                            ))
                        } else {
                            None
                        };
                        if let Some(why) = why {
                            out.push((format!("the name '{n}' in \"{words}\""), why, true));
                            if drop {
                                h.other_name = None;
                            }
                        }
                    }
                }
                if let Some(w) = h.within.as_mut() {
                    let other = h.other_type.clone();
                    walk(target, &other, &mut w.filters, &mut w.relations, ctx, out);
                }
            }
        }
        // The target's other filters, then every relation, at every level.
        let mut top = std::mem::take(&mut self.filters);
        let ctx: (&dyn Fn(&str) -> bool, &[String], bool) = (&in_question, statements, drop);
        walk(&target, &target, &mut top, &mut hops, &ctx, &mut out);
        self.filters = top;
        self.relations = hops
            .into_iter()
            .map(|h| RelationConstraint {
                relation: h.relation,
                other_type: h.other_type,
                other_name: h.other_name,
                negate: h.negate,
                asked_by: h.asked_by,
                within: h.within,
            })
            .collect();
        out
    }

    /// The query without exactly the negated conditions
    /// [`Self::unasked_negation`] would refuse, at every level, and each one
    /// taken out in words; `None` when there is none. A negation whose
    /// citation fails is treated as a quote that does not align: marked, not
    /// trusted. The caller says what was dropped wherever the answer is shown;
    /// only the engine's own query writer uses this, after its retry.
    pub fn without_unasked_negations(&self, question: &str) -> Option<(TypedQuery, Vec<String>)> {
        let asked = fold(question);
        let unasked = |negate: bool, words: &Option<String>| {
            negate
                && !words
                    .as_deref()
                    .map(fold)
                    .is_some_and(|w| !w.trim().is_empty() && asked.contains(&w))
        };
        fn strip(
            target: &str,
            w: &Where,
            unasked: &dyn Fn(bool, &Option<String>) -> bool,
            dropped: &mut Vec<String>,
        ) -> Where {
            let filters = w
                .filters
                .iter()
                .filter(|f| {
                    let out = unasked(f.negate, &f.asked_by);
                    if out {
                        dropped.push(filter_in_words(target, f));
                    }
                    !out
                })
                .cloned()
                .collect();
            let mut relations = Vec::new();
            for h in &w.relations {
                if unasked(h.negate, &h.asked_by) {
                    dropped.push(hop_in_words(target, h));
                    continue;
                }
                let within = h
                    .within
                    .as_ref()
                    .map(|w| strip(target, w, unasked, dropped));
                relations.push(Hop {
                    within,
                    ..h.clone()
                });
            }
            Where { filters, relations }
        }
        let t = self.target_type.as_str();
        let mut dropped = Vec::new();
        let top = strip(
            t,
            &Where {
                filters: self.filters.clone(),
                relations: self.relations.iter().map(hop_of).collect(),
            },
            &unasked,
            &mut dropped,
        );
        if dropped.is_empty() {
            return None;
        }
        // Each kept top-level relation, back from its hop form.
        let relations = top
            .relations
            .into_iter()
            .map(|h| RelationConstraint {
                relation: h.relation,
                other_type: h.other_type,
                other_name: h.other_name,
                negate: h.negate,
                asked_by: h.asked_by,
                within: h.within,
            })
            .collect();
        Some((
            TypedQuery {
                filters: top.filters,
                relations,
                ..self.clone()
            },
            dropped,
        ))
    }

    /// Each reading of the query with the two sides of one two-party
    /// statement swapped, and in words what was swapped. A side is a
    /// statement kind's ref attribute or its `subject`; a top-level relation
    /// `<kind>.<a>` whose `where` reaches a record of the target's own type
    /// through `<kind>.<b>` (`a` != `b`, neither negated) is such a statement,
    /// read as "the target is the `a` of a `<kind>` whose `b` is X". The
    /// swapped reading has the target as `b` and X as `a`. Only the form is
    /// read here; whether either reading matches is the store's.
    /// Why: both sides join one type to one type, so the schema admits both
    /// and nothing in the form says which the question means. The query
    /// writer put Fyodor Pavlovitch on the `subject` side of "Whom did Fyodor
    /// Pavlovitch marry?" (tie 'wife of', so "Fyodor Pavlovitch is wife of
    /// the one asked for") on 3 of 3 asks, and Dmitri on the `subject` side
    /// of "guardian of" on 1 of 3 (brothers-karamazov-book-1-doc,
    /// 2026-12-07); each came back `not searched`.
    pub fn sides_swapped(&self) -> Vec<(TypedQuery, String)> {
        let t = &self.target_type;
        self.two_party()
            .into_iter()
            .map(|s| {
                let mut q = self.clone();
                q.relations[s.at].relation = format!("{}.{}", s.kind, s.b);
                if let Some(qw) = q.relations[s.at].within.as_mut() {
                    qw.relations[s.inner].relation = format!("{}.{}", s.kind, s.a);
                }
                let words = format!(
                    "it asks for each {t} that is {}; swapped, each {t} would be the `{}` and {} the `{}`",
                    s.reads, s.b, s.other, s.a
                );
                (q, words)
            })
            .collect()
    }

    /// Each reading of the query with one of two statements it asks for at
    /// once dropped, when the two read one tie both ways round: one top-level
    /// two-party statement ([`Self::sides_swapped`]) has the target as `a`
    /// and X as `b`, another of the same kind has the target as `b` and the
    /// same X as `a`. Both must then be in the record. Why: the query writer
    /// wrote "Whom did Fyodor Pavlovitch marry?" as each character that is
    /// 'wife of' him AND whom he is 'husband of' (brothers-karamazov-book-1-doc,
    /// 2026-12-07); the record states the first only, so the answer was empty.
    pub fn both_ways(&self) -> Vec<(TypedQuery, String)> {
        let t = &self.target_type;
        let sides = self.two_party();
        let mut out = Vec::new();
        for (n, s) in sides.iter().enumerate() {
            for o in &sides[n + 1..] {
                if o.at == s.at
                    || o.kind != s.kind
                    || o.other != s.other
                    || o.a != s.b
                    || o.b != s.a
                {
                    continue;
                }
                let asked = format!(
                    "it asks for each {t} both as {} and as {}, so the record must state both",
                    s.reads, o.reads
                );
                for (keep, drop) in [(s, o), (o, s)] {
                    let mut q = self.clone();
                    q.relations.remove(drop.at);
                    out.push((q, format!("{asked}; with only the {t} as {}", keep.reads)));
                }
            }
        }
        out
    }

    /// The query's top-level two-party statements, as [`Self::sides_swapped`]
    /// reads them.
    fn two_party(&self) -> Vec<TwoParty> {
        let t = &self.target_type;
        let mut out = Vec::new();
        for (at, r) in self.relations.iter().enumerate() {
            let kind = r.other_type.as_str();
            let Some(a) = r
                .relation
                .strip_prefix(kind)
                .and_then(|s| s.strip_prefix('.'))
            else {
                continue;
            };
            let Some(w) = r.within.as_ref().filter(|_| !r.negate) else {
                continue;
            };
            for (inner, h) in w.relations.iter().enumerate() {
                let Some(b) = h
                    .relation
                    .strip_prefix(kind)
                    .and_then(|s| s.strip_prefix('.'))
                else {
                    continue;
                };
                if h.negate || a == b || h.other_type != *t {
                    continue;
                }
                let other = match &h.other_name {
                    Some(n) => format!("the {} named '{n}'", h.other_type),
                    None => format!("a {}", h.other_type),
                };
                let mut on_kind = conditions_in_words(t, &w.filters, std::iter::empty());
                if !on_kind.is_empty() {
                    on_kind = format!(" ({on_kind})");
                }
                out.push(TwoParty {
                    at,
                    inner,
                    kind: kind.to_string(),
                    a: a.to_string(),
                    b: b.to_string(),
                    reads: format!("the `{a}` of a {kind}{on_kind} whose `{b}` is {other}"),
                    other,
                });
            }
        }
        out
    }

    /// The query in plain words, made from its parts by fixed rules and no
    /// model, so a person sees what was run beside what they asked: a
    /// condition the writer dropped is missing from it, and one it added
    /// (a stray negated relation) is in it. Why: on the wessex-hoard-doc dev
    /// set (2026-12-05) both happened, and nothing in the answer showed it.
    pub fn in_words(&self) -> String {
        let t = &self.target_type;
        let head = match &self.aggregate {
            AnswerShape::None => format!("every {t}"),
            AnswerShape::Count => format!("how many of every {t}"),
            AnswerShape::Argmax(o) => format!("the {t} with the most {o}, of every {t}"),
            AnswerShape::Argmin(o) => format!("the {t} with the least {o}, of every {t}"),
            AnswerShape::Tally(o) => format!("a count per {o}, of every {t}"),
            AnswerShape::Sum { over, by: None } => format!("the total {over}, of every {t}"),
            AnswerShape::Sum { over, by: Some(b) } => {
                format!("the total {over} per {b}, of every {t}")
            }
        };
        let mut s = head;
        let conditions = conditions_in_words(t, &self.filters, self.relations.iter().map(hop_of));
        if !conditions.is_empty() {
            s.push_str(": ");
            s.push_str(&conditions);
        }
        s
    }
}

/// One top-level two-party statement of a query: relation `at` reaches a
/// `kind` statement as its `a`, whose `where` relation `inner` reaches X as
/// its `b`; `reads` is that in words, `other` is X in words.
struct TwoParty {
    at: usize,
    inner: usize,
    kind: String,
    a: String,
    b: String,
    reads: String,
    other: String,
}

/// A top-level relation as the `where` hop it reads the same as.
fn hop_of(r: &RelationConstraint) -> Hop {
    Hop {
        relation: r.relation.clone(),
        other_type: r.other_type.clone(),
        other_name: r.other_name.clone(),
        negate: r.negate,
        asked_by: r.asked_by.clone(),
        within: r.within.clone(),
        same_as_target: false,
    }
}

/// "with X 'Y'; linked by R to any Z (...)": the filters, then the
/// relations, each in words.
fn conditions_in_words(
    target: &str,
    filters: &[AttrFilter],
    relations: impl Iterator<Item = Hop>,
) -> String {
    let mut parts: Vec<String> = filters.iter().map(|f| filter_in_words(target, f)).collect();
    parts.extend(relations.map(|h| hop_in_words(target, &h)));
    if parts.is_empty() {
        return String::new();
    }
    parts.join("; ")
}

/// Text as whole lowercase words, each with a space either side, so one
/// folded phrase is in another only at word boundaries ("not" is not in
/// "cannot"; "didn't" folds to "didn t" in both).
fn fold(text: &str) -> String {
    let words: Vec<String> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    format!(" {} ", words.join(" "))
}

fn hop_in_words(target: &str, h: &Hop) -> String {
    let other = match &h.other_name {
        _ if h.same_as_target => format!("that same {target}"),
        Some(n) => format!("the {} named '{n}'", h.other_type),
        None => format!("any {}", h.other_type),
    };
    let mut p = format!(
        "{} by {} to {other}",
        if h.negate { "not linked" } else { "linked" },
        h.relation
    );
    if let Some(w) = &h.within {
        // `target` stays the query's: a `target` operand inside a
        // `where` names the query's target, not the far end.
        let inner = conditions_in_words(target, &w.filters, w.relations.iter().cloned());
        if !inner.is_empty() {
            p.push_str(&format!(" ({inner})"));
        }
    }
    p
}

/// [`TypedQuery::negated_twin`] at one level (`on` is the type its
/// conditions are on), then inside each relation's `where`. Twins are
/// compared as written: two spellings of one name are not caught here, and a
/// query they empty still meets the absence check.
fn twin_at(target: &str, on: &str, filters: &[AttrFilter], relations: &[Hop]) -> Option<String> {
    let refuse = |yes: String, no: String| {
        format!(
            "the query asks for each {on} \"{yes}\" and also \"{no}\": a condition beside its own negation matches nothing, whatever the record says. Keep the one the question asks for."
        )
    };
    for (i, a) in filters.iter().enumerate() {
        let twin = filters[i + 1..].iter().find(|b| {
            b.negate != a.negate && b.attribute == a.attribute && b.op == a.op && b.value == a.value
        });
        if let Some(b) = twin {
            let (yes, no) = if a.negate { (b, a) } else { (a, b) };
            return Some(refuse(
                filter_in_words(target, yes),
                filter_in_words(target, no),
            ));
        }
    }
    for (i, a) in relations.iter().enumerate() {
        let twin = relations[i + 1..].iter().find(|b| {
            b.negate != a.negate
                && b.relation == a.relation
                && b.other_type == a.other_type
                && b.other_name == a.other_name
                && b.within == a.within
        });
        if let Some(b) = twin {
            let (yes, no) = if a.negate { (b, a) } else { (a, b) };
            return Some(refuse(hop_in_words(target, yes), hop_in_words(target, no)));
        }
    }
    relations.iter().find_map(|h| {
        h.within
            .as_ref()
            .and_then(|w| twin_at(target, &h.other_type, &w.filters, &w.relations))
    })
}

fn filter_in_words(target: &str, f: &AttrFilter) -> String {
    let value = match &f.value {
        Scalar::Number(n) => n.to_string(),
        Scalar::Text(t) => format!("'{t}'"),
        Scalar::Attr(AttrOperand::Attribute(a)) => format!("its own {a}"),
        Scalar::Attr(AttrOperand::Target(a)) => format!("the {target}'s {a}"),
    };
    let not = if f.negate { " not" } else { "" };
    match (f.attribute.as_str(), f.op) {
        ("name", FilterOp::Eq) => format!("{}named {value}", if f.negate { "not " } else { "" }),
        ("name", FilterOp::Contains) if f.negate => format!("whose name does not contain {value}"),
        ("name", FilterOp::Contains) => format!("whose name contains {value}"),
        (a, FilterOp::Eq) => format!("with {a}{not} {value}"),
        (a, FilterOp::Lt) => format!("with {a}{not} before or below {value}"),
        (a, FilterOp::Gt) => format!("with {a}{not} after or above {value}"),
        (a, FilterOp::Contains) if f.negate => format!("whose {a} does not mention {value}"),
        (a, FilterOp::Contains) => format!("whose {a} mentions {value}"),
    }
}

/// The answer as a table: one row per answer atom, each cited.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TypedTable {
    /// Atoms of the type that met every filter and relation constraint. For
    /// `count` this IS the answer; for `argmax`/`argmin` it is the field the
    /// winners were picked from.
    pub matched: usize,
    /// The answer atoms (every match, or the winners): all of them from
    /// [`execute_reached`], capped at [`ENUMERATE_MAX`] from [`execute`] — a
    /// note says so when the cap bites.
    pub rows: Vec<TypedRow>,
    /// What the answer could not judge or had to leave out, in words: an
    /// unresolved name, atoms set aside for an unset attribute, the cap.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

/// One answer atom.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TypedRow {
    pub name: String,
    pub atom_id: String,
    /// The atom's own attributes, plus every attribute the query names that
    /// the atom does not carry, as `null` — absence shown, never filled in.
    pub attributes: serde_json::Map<String, Value>,
    /// Chunk ids: the atom's own evidence, then that of every atom that
    /// carried a satisfied relation constraint (the Relation atom, or the
    /// atom holding the ref) — so each row cites why it is in the answer.
    pub evidence: Vec<String>,
    /// The atoms that carried the satisfied relation constraints, in order and
    /// once each: a caller cites these statements rather than bare chunks
    /// (the claim that says the justice dissented, not a chunk number).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub via: Vec<String>,
}

/// What a typed query's answer stands on, for the caller's coverage record
/// (docs/EVIDENCE_GOALS.md, promise 4): whether the vocabulary lets it be asked
/// at all, how many atoms of the target type it judged, the records it names,
/// and how many atoms it set aside unjudged. The caller reads the coverage of
/// the records named here; this crate holds no notion of documents read.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Reach {
    /// The vocabulary's refusal, in words: this query cannot be asked of this
    /// atlas (an undeclared type, attribute or relation, or no ontology).
    /// Distinct from an empty answer, which was asked and found nothing.
    pub refused: Option<String>,
    pub target_type: String,
    /// The target's declared kind (`entity`, `claim`, ...), when declared.
    pub target_kind: Option<String>,
    /// The declared type a claim kind is about, when the target is one.
    pub subject_type: Option<String>,
    /// Atoms of the target type (or a subtype) the constraints were judged on.
    pub candidates: usize,
    /// The relation constraints the query joins, outermost first.
    pub relations: Vec<String>,
    /// Each record the query names, resolved: a relation's `other_name`, or
    /// an `eq` filter on the target's `name`.
    pub named: Vec<NamedRecord>,
    /// Distinct atoms set aside that could have been rows: an attribute the
    /// query filters on held in a form that does not read, or unset under a
    /// negated filter. An atom with no value under a filter that asks for
    /// one is noted, not counted: the record does not state it matches;
    /// except under a pick of one value of an attribute declared `exclusive`,
    /// where a record no statement gives a readable value counts (it may hold
    /// the value asked for, and no other stated value rules it out).
    pub set_aside: usize,
}

/// A record a query names, and the atoms that carry that name.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct NamedRecord {
    pub name: String,
    pub record_type: String,
    /// Named under a negated constraint ("no link to X").
    pub negate: bool,
    /// The relation that names it, when a top-level relation of the target
    /// does (`fix_statement.subject`); `None` for a `name` filter on the
    /// target or a relation nested in a `where`.
    pub relation: Option<String>,
    /// The atoms of `record_type` called `name`; empty when none is.
    pub ids: Vec<String>,
    /// Joint records the name is also in ("Karl Marx and Friedrich Engels"
    /// for "Marx"), by name: not this record, so not among the rows; the
    /// door runs the query again with each and lists its rows apart.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub joint: Vec<String>,
}

/// Run a typed query. Refuses (a miss) when the atlas declared no vocabulary:
/// "is this a coin" has no answer without the author's declaration, and
/// answering on bare `entity_type` equality would be a second, weaker one.
///
/// The rows are capped at [`ENUMERATE_MAX`], with a note when the cap bites:
/// this is the keyword plans' and the brief's path, read by a model or a
/// person scanning. `matched` keeps the full count.
pub fn execute(query: &TypedQuery, atlas: AtlasView<'_>) -> TraversalResult {
    run_typed(
        query,
        atlas,
        Some(ENUMERATE_MAX),
        NameMatch::default(),
        Joining::default(),
    )
    .0
}

/// [`execute`] uncapped, and what the answer stands on ([`Reach`]): every
/// match is a row. The path of `ontology query`, whose grammar says `none`
/// lists every target that matches; an exhaustive question ("every issue a
/// change to this file fixed") cut at 64 is a wrong answer, not a shorter one.
pub fn execute_reached(query: &TypedQuery, atlas: AtlasView<'_>) -> (TraversalResult, Reach) {
    run_typed(query, atlas, None, NameMatch::default(), Joining::default())
}

/// [`execute_reached`], with the query's names matched as `matching` says.
pub fn execute_matched(
    query: &TypedQuery,
    atlas: AtlasView<'_>,
    matching: NameMatch,
) -> (TraversalResult, Reach) {
    run_typed(query, atlas, None, matching, Joining::default())
}

/// [`execute_matched`], with a condition on one statement read over the
/// statements `joining` joins to it ([`Joining`]): `Subject` is the looser
/// reading an answer is tested against before it is called an absence.
pub fn execute_joined(
    query: &TypedQuery,
    atlas: AtlasView<'_>,
    matching: NameMatch,
    joining: Joining,
) -> (TraversalResult, Reach) {
    run_typed(query, atlas, None, matching, joining)
}

/// Every record the atlas gives two or more values of an attribute declared
/// `exclusive` (one value per record): conflicts in the source, listed for
/// `ceek-enrich disagreements`, never settled. Empty with no vocabulary.
pub fn exclusive_conflicts(atlas: AtlasView<'_>) -> Vec<ExclusiveConflict> {
    let Some(policies) = atlas.vocab else {
        return Vec::new();
    };
    Judge::new(atlas, policies, NameMatch::default()).conflicts(None)
}

fn run_typed(
    query: &TypedQuery,
    atlas: AtlasView<'_>,
    cap: Option<usize>,
    matching: NameMatch,
    joining: Joining,
) -> (TraversalResult, Reach) {
    let mut reach = Reach {
        target_type: query.target_type.clone(),
        ..Reach::default()
    };
    let kind = match query.aggregate {
        AnswerShape::Tally(_) | AnswerShape::Sum { .. } => "aggregate",
        _ => "enumerate",
    };
    let target = query.target_type.as_str();
    let Some(policies) = atlas.vocab else {
        // Unreachable via `classify_query_with` (the plan is only minted when
        // a vocabulary exists), but a hand-built plan must refuse rather than
        // silently enumerate on equality alone.
        let why = format!("No declared ontology in this atlas, so '{target}' names no type.");
        reach.refused = Some(why.clone());
        return (TraversalResult::miss(kind, why), reach);
    };
    let judge = Judge::new(atlas, policies, matching).joining(joining);
    let checked = match check(query, &judge) {
        Ok(c) => c,
        Err(why) => {
            tracing::debug!(target_type = target, %why, "atlas traversal: typed query refused");
            reach.refused = Some(why.clone());
            return (TraversalResult::miss(kind, why), reach);
        }
    };

    let candidates = judge.of_type(target);
    let decl = judge.index.get(target);
    reach.target_kind = decl.map(|d| format!("{:?}", d.kind).to_lowercase());
    reach.subject_type = decl.and_then(|d| d.subject.clone());
    reach.candidates = candidates.len();
    reach.relations = checked
        .every_relation()
        .iter()
        .map(|r| r.relation.to_string())
        .collect();
    for f in &checked.filters {
        if let (ValueKind::Name, FilterOp::Eq, false, Operand::Text(name)) =
            (f.kind, f.op, f.negate, &f.operand)
        {
            reach.named.push(NamedRecord {
                name: name.clone(),
                record_type: target.to_string(),
                negate: false,
                relation: None,
                ids: judge.named_ids(target, name),
                joint: judge.joint_of(target, name),
            });
        }
    }
    // `every_relation` lists the top level first.
    let top = checked.relations.len();
    for (i, r) in checked.every_relation().into_iter().enumerate() {
        if let Some(name) = r.other_name {
            reach.named.push(NamedRecord {
                name: name.to_string(),
                record_type: r.other_type.to_string(),
                negate: r.negate,
                relation: (i < top).then(|| r.relation.to_string()),
                ids: judge.named_ids(r.other_type, name),
                joint: judge.joint_of(r.other_type, name),
            });
        }
    }
    if candidates.is_empty() {
        tracing::debug!(
            target_type = target,
            "atlas traversal: typed query has no atoms of its type"
        );
        let why = match &query.aggregate {
            AnswerShape::Tally(over) => {
                format!("No {target} atoms in this atlas to tally by {over}.")
            }
            AnswerShape::Sum { over, .. } => {
                format!("No {target} atoms in this atlas to sum {over} over.")
            }
            _ => format!("No {target} atoms in this atlas."),
        };
        return (TraversalResult::miss(kind, why), reach);
    }

    let mut notes = judge.unresolved_names(&checked);
    if checked.negates_a_link() {
        // Closed world, said out loud: "holds no Abydus coins" means no
        // RECORDED link, which is weaker than the text saying so.
        notes.push(
            "a negated relation is judged over the links this atlas records; an unrecorded link counts as absent."
                .to_string(),
        );
    }
    let mut matched: Vec<(Atom<'_>, Vec<Via<'_>>)> = candidates
        .iter()
        .filter_map(|&atom| judge.qualifies(atom, &checked).map(|v| (atom, v)))
        .collect();
    matched.sort_by(|a, b| Atom::rank(a.0, b.0));
    let total = matched.len();
    tracing::debug!(
        target_type = target,
        candidates = candidates.len(),
        matched = total,
        "atlas traversal: typed query matched"
    );

    let label = declared_label(&judge.index, target);
    let (headline, mut answer) = match &checked.shape {
        Shape::List | Shape::Count => {
            let headline = if query.constrained() {
                format!("{label}: {total} match")
            } else {
                format!("{label}: {total} in this atlas")
            };
            (headline, matched)
        }
        Shape::Tally(over) => (tally_headline(&judge, &matched, over, &label), matched),
        Shape::Sum { over, by } => {
            let (headline, unsummed) = sum_headline(&judge, &matched, over, by.as_ref(), &label);
            notes.extend(unsummed);
            (headline, matched)
        }
        Shape::Best { highest, over } => {
            let (winners, unscored) = best(&judge, &checked, matched, *highest, over);
            if unscored > 0 {
                notes.push(format!(
                    "{unscored} matching {target} atom(s) carry no readable {}, so were not ranked.",
                    over.name()
                ));
            }
            let word = match (over, highest) {
                (Over::Attr(..), true) => "highest",
                (Over::Attr(..), false) => "lowest",
                (Over::Related(..), true) => "most linked",
                (Over::Related(..), false) => "fewest linked",
            };
            let headline = format!(
                "{label}: {} with the {word} {} of {total} that match",
                winners.len(),
                over.name()
            );
            (headline, winners)
        }
    };

    if let Some(cap) = cap.filter(|cap| answer.len() > *cap) {
        notes.push(format!(
            "showing the first {cap} of {} by salience.",
            answer.len()
        ));
        answer.truncate(cap);
    }
    notes.extend(judge.unjudged_notes());
    reach.set_aside = judge.set_aside();

    let named = checked.named_attributes();
    let mut result = TraversalResult::hit(kind, headline);
    let rows = answer
        .iter()
        .map(|(atom, via)| row(*atom, via, &named))
        .collect();
    for (atom, _) in &answer {
        match atom {
            Atom::Entity(e) => result.entities.push((*e).clone()),
            Atom::Event(e) => result.events.push((*e).clone()),
            Atom::Claim(c) => result.claims.push((*c).clone()),
        }
    }
    result.table = Some(TypedTable {
        matched: total,
        rows,
        notes,
    });
    (result, reach)
}

/// Cap on how many atoms [`execute`] returns (the keyword plans and the
/// brief; [`execute_reached`], the query verb's path, returns every match). Matches the
/// brief's scannability budget; `traverse_corpus_overview` uses 8 for a
/// sample, but an enumeration's whole point is completeness, so this is the
/// larger "a catalogue, not a sample" bound. `TypedTable::matched` keeps the
/// full count, and a note names the cap whenever it bites.
pub const ENUMERATE_MAX: usize = 64;

/// What a headline calls instances of a declared type: the author's `label`
/// when they declared one, else the type name. One accessor, so the
/// enumeration and the tally cannot call the same type two different things.
///
/// `label` is SINGULAR by its own contract ("what the UI calls instances of
/// this type"), and an author's noun cannot be pluralised by a rule we own —
/// so the enumeration headline names the type and then counts
/// (`coin: 7 in this atlas`) rather than trying to agree in number. Until
/// 2026-09-03 it read `7 coin in this atlas` for every shipped template; the
/// only test that covered it declared a plural `label` no template carries.
fn declared_label(index: &TypeIndex, entity_type: &str) -> String {
    index
        .get(entity_type)
        .and_then(|d| d.label.clone())
        .unwrap_or_else(|| entity_type.to_string())
}

/// The winners of an `argmax`/`argmin`, every tie kept, and how many matching
/// atoms had no score at all (an unset or unreadable attribute) — those are
/// set aside and counted, never scored as zero.
///
/// An interval scores by its END for argmax and its START for argmin, so the
/// latest burial is the one that could have closed last and the earliest the
/// one that could have closed first. A related type scores by how many
/// distinct linked atoms of it meet every `where` the query put on that type;
/// an argmax of zero links names nothing, so zero counts drop out of argmax.
fn best<'a>(
    judge: &Judge<'a>,
    checked: &Checked<'_>,
    matched: Vec<(Atom<'a>, Vec<Via<'a>>)>,
    highest: bool,
    over: &Over<'_>,
) -> (Vec<(Atom<'a>, Vec<Via<'a>>)>, usize) {
    let mut scored: Vec<(f64, Atom<'a>, Vec<Via<'a>>)> = Vec::new();
    let mut unscored = 0usize;
    for (atom, mut via) in matched {
        let score = match over {
            Over::Attr(name, kind) => {
                judge
                    .interval(atom, name, *kind)
                    .map(|(lo, hi)| if highest { hi } else { lo })
            }
            Over::Related(other, links) => {
                let linked = judge.linked_in_scope(atom, other, links, checked);
                let n = linked.len();
                via.extend(linked.into_iter().flat_map(|(_, v)| v));
                Some(n as f64)
            }
        };
        match score {
            Some(s) if highest && s == 0.0 && matches!(over, Over::Related(..)) => {
                tracing::debug!(
                    atom = atom.id(),
                    "atlas traversal: argmax drops an atom with no linked atom"
                );
            }
            Some(s) => scored.push((s, atom, via)),
            None => {
                tracing::debug!(
                    atom = atom.id(),
                    over = over.name(),
                    "atlas traversal: argmax/argmin cannot score atom"
                );
                unscored += 1;
            }
        }
    }
    let scores = scored.iter().map(|(s, _, _)| *s);
    let pick = if highest {
        scores.reduce(f64::max)
    } else {
        scores.reduce(f64::min)
    };
    let winners: Vec<_> = match pick {
        Some(p) => scored
            .into_iter()
            .filter(|(s, _, _)| *s == p)
            .map(|(_, a, v)| (a, v))
            .collect(),
        None => Vec::new(),
    };
    tracing::debug!(
        over = over.name(),
        highest,
        winners = winners.len(),
        unscored,
        "atlas traversal: argmax/argmin selected"
    );
    (winners, unscored)
}

/// One cited row. Every attribute the query names that the atom lacks is
/// added as `null`, so the row shows the absence rather than hiding it.
fn row(atom: Atom<'_>, via: &[Via<'_>], named: &[&str]) -> TypedRow {
    let mut attributes = atom.attributes().clone();
    for a in named {
        attributes.entry(a.to_string()).or_insert(Value::Null);
    }
    let mut evidence: Vec<String> = Vec::new();
    for id in atom
        .chunk_ids()
        .into_iter()
        .chain(via.iter().flat_map(|v| v.chunk_ids()))
    {
        if !evidence.contains(&id) {
            evidence.push(id);
        }
    }
    let mut carriers: Vec<String> = Vec::new();
    for v in via {
        let id = v.atom_id();
        if !carriers.contains(&id) {
            carriers.push(id);
        }
    }
    TypedRow {
        name: atom.name().to_string(),
        atom_id: atom.id().to_string(),
        attributes,
        evidence,
        via: carriers,
    }
}

#[cfg(test)]
#[path = "tests/typed.rs"]
mod tests;

#[cfg(test)]
#[path = "tests/typed_ledger.rs"]
mod ledger_tests;

/// A literal value with a digit in it: a date, a year, an amount.
fn numeric(v: &Scalar) -> bool {
    match v {
        Scalar::Number(_) => true,
        Scalar::Text(t) => t.chars().any(|c| c.is_ascii_digit()),
        Scalar::Attr(_) => false,
    }
}

/// Whether words give a number: a digit, or a number word ("one million").
/// "when" and "how much" ask for a value to be shown and give none: the
/// writer filtered "Who traded Alphabet stock, and when?" by `traded
/// '2024-01-01'` cited by "when" on 3 of 3 asks (congress-trades-mini,
/// 2026-12-08), and the trades came back `searched, not found`.
fn holds_number(words: &str) -> bool {
    const WORDS: [&str; 16] = [
        "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "twenty",
        "hundred", "thousand", "million", "billion", "dozen",
    ];
    words.chars().any(|c| c.is_ascii_digit())
        || fold(words).split_whitespace().any(|w| WORDS.contains(&w))
}
