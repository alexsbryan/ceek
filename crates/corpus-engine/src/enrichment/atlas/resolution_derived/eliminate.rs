// SPDX-License-Identifier: AGPL-3.0-or-later
//! Closed-world elimination (`by = "eliminate"`, `EliminateFoldDecl`): a
//! subject's value decided exactly over one document's world. The world is
//! the document's declared records of the subjects' type and of the values'
//! type (the closure: what the document's metadata names, nothing else), and
//! the statements `from` reaches from them whose evidence is in that
//! document. Each statement is read only through fields its source supports
//! (`protocol_support::source_field_value`); an unknown field is no fact,
//! never a negative. The facts are judged by the search (`eliminate_solve`),
//! once per world, and each subject's outcome carries a minimal set of statements
//! it rests on, with their quotes: the receipt. No model is called and
//! nothing is dropped: a world no assignment satisfies is a conflict of every
//! subject in it, with a minimal set of statements that cannot all hold.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use serde_json::{json, Value};
use tracing::debug;

use super::eliminate_solve::{self as solve, Fact, Judged};
use super::outcome::{
    DerivedEliminateAudit, EliminatePremise, EliminateStatement, EliminateWorld, EliminatedValue,
    WorldRecord,
};
use super::protocol_support::source_field_value;
use super::{fold_identity_value, scalars, DerivedOutcome, Effects, Graph, Node};
use crate::enrichment::ontology::derived::{EliminateFoldDecl, FoldDecl};

/// One document's world, judged once and read for each of its subjects.
pub(super) struct World {
    document: String,
    /// Entity indices, by record id.
    subjects: Vec<usize>,
    values: Vec<usize>,
    /// Every statement of the fold's kinds about a record of the world.
    statements: Vec<Read>,
    /// Each fact and the statements (positions in `statements`) stating it.
    facts: Vec<(Fact, Vec<usize>)>,
    /// The judgement, or why there is none.
    judged: Result<Judged, String>,
}

/// One statement as the fold read it.
struct Read {
    claim: usize,
    /// The record it is about (an entity index).
    about: usize,
    /// A count statement (about a value), not a statement of the claim kind.
    count: bool,
    /// The supported words of each field read.
    words: BTreeMap<String, String>,
    /// The fact kind it states, or why it states none.
    disposition: Result<&'static str, String>,
}

/// A field's reading: known, or why not.
#[derive(Clone, PartialEq, Eq)]
enum Known<T> {
    Is(T),
    Unknown,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Polarity {
    Is,
    IsNot,
    OneOf,
    /// A declared word the fold reads as no fact kind.
    Other,
}

/// The value `fold` gives `target`, a subject of its world, with the audit.
pub(super) fn derive(
    graph: &Graph<'_>,
    fold: &FoldDecl,
    target: &Node,
) -> Result<(DerivedOutcome, DerivedEliminateAudit), String> {
    let decl = fold
        .eliminate
        .as_ref()
        .ok_or_else(|| format!("eliminate fold `{}` has no eliminate declaration", fold.id))?;
    let Node::Entity(target_index) = target else {
        return Err(format!(
            "eliminate fold `{}` must start at a subject record",
            fold.id
        ));
    };
    let wire = serde_json::to_vec(fold).map_err(|e| {
        format!(
            "serializing eliminate fold `{}` for its audit: {e}",
            fold.id
        )
    })?;
    let rule_fingerprint = kernel_types::ContentHash::of(&wire).to_hex();
    let target_id = graph.entities[*target_index].id.as_str();
    let pending = |reason: String| {
        (
            DerivedOutcome::Pending {
                values: Vec::new(),
                reasons: vec![reason.clone()],
            },
            DerivedEliminateAudit {
                rule_fingerprint: rule_fingerprint.clone(),
                world: None,
                basis_claims: Vec::new(),
                support: Vec::new(),
                eliminated: Vec::new(),
                history: Vec::new(),
                reasons: vec![reason],
            },
        )
    };
    let declared_in: BTreeSet<&str> = graph
        .participants
        .iter()
        .filter(|(_, named)| named.iter().any(|p| p.id.as_str() == target_id))
        .map(|(doc, _)| doc.as_str())
        .collect();
    let document = match declared_in.iter().collect::<Vec<_>>().as_slice() {
        [one] => one.to_string(),
        [] => {
            return Ok(pending(
                "no document declares this subject: it is in no closed world".into(),
            ))
        }
        many => {
            return Ok(pending(format!(
                "{} documents declare this subject ({}): a closed world is one document",
                many.len(),
                many.iter()
                    .map(|d| d.to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            )))
        }
    };
    let world = graph.eliminate_world(fold, decl, &document)?;
    Ok(outcome(graph, &world, *target_index, rule_fingerprint))
}

impl Graph<'_> {
    /// `document`'s world under `fold`, judged once per build of the graph.
    fn eliminate_world(
        &self,
        fold: &FoldDecl,
        decl: &EliminateFoldDecl,
        document: &str,
    ) -> Result<Rc<World>, String> {
        let key = (fold.id.clone(), document.to_string());
        if let Some(world) = self.worlds.borrow().get(&key) {
            return Ok(Rc::clone(world));
        }
        let world = Rc::new(build(self, fold, decl, document)?);
        self.worlds.borrow_mut().insert(key, Rc::clone(&world));
        Ok(world)
    }
}

/// Read and judge `document`'s world.
fn build(
    graph: &Graph<'_>,
    fold: &FoldDecl,
    decl: &EliminateFoldDecl,
    document: &str,
) -> Result<World, String> {
    let target_type = graph
        .policies
        .shape
        .types
        .iter()
        .find(|t| {
            t.attributes
                .iter()
                .any(|a| a.derived.as_deref() == Some(fold.id.as_str()))
        })
        .map(|t| t.name.as_str())
        .ok_or_else(|| format!("eliminate fold `{}` derives no attribute", fold.id))?;
    let declared = |of: &str| -> Vec<usize> {
        let mut records: Vec<usize> = graph
            .participants
            .get(document)
            .into_iter()
            .flatten()
            .filter_map(|p| graph.entity_at.get(p.id.as_str()).copied())
            .filter(|&i| {
                let t = graph.entities[i].entity_type.as_str_repr();
                t == of || graph.index.is_a(t, of)
            })
            .collect();
        records.sort_by_key(|&i| graph.entities[i].id.as_str());
        records.dedup();
        records
    };
    let (subjects, values) = (declared(target_type), declared(&decl.values));
    let mut world = World {
        document: document.to_string(),
        subjects,
        values,
        statements: Vec::new(),
        facts: Vec::new(),
        judged: Err(String::new()),
    };
    if world.subjects.is_empty() || world.values.is_empty() {
        world.judged = Err(format!(
            "the document declares {} `{target_type}` and {} `{}` records: the world is not closed",
            world.subjects.len(),
            world.values.len(),
            decl.values
        ));
        return Ok(world);
    }
    if world.values.len() > solve::MAX_VALUES {
        world.judged = Err(format!(
            "the document declares {} values; elimination holds at most {}",
            world.values.len(),
            solve::MAX_VALUES
        ));
        return Ok(world);
    }
    let reached = reach(graph, fold, &world)?;
    world.statements = reached
        .into_iter()
        .filter_map(|(claim, about)| read(graph, decl, &world, claim, about))
        .collect();
    world.facts = facts(graph, decl, &mut world);
    let judged = solve::World {
        subjects: world.subjects.len(),
        values: world.values.len(),
        facts: &world
            .facts
            .iter()
            .map(|(f, _)| f.clone())
            .collect::<Vec<_>>(),
    }
    .judge();
    debug!(document, fold = %fold.id, subjects = world.subjects.len(), values = world.values.len(), statements = world.statements.len(), facts = world.facts.len(), judged = ?std::mem::discriminant(&judged), "atlas/derive: a closed world judged");
    world.judged = match judged {
        Judged::Unknown => Err(format!(
            "whether any assignment satisfies the world's {} facts is past the search budget ({} steps)",
            world.facts.len(),
            solve::STEPS
        )),
        j @ (Judged::Inconsistent { .. } | Judged::Consistent(_)) => Ok(j),
    };
    Ok(world)
}

/// Every claim `from` reaches from a record of the world, with the record it
/// is about, when its evidence is in the world's document; ascending by
/// claim id, so the reading does not depend on the build's order.
fn reach(graph: &Graph<'_>, fold: &FoldDecl, world: &World) -> Result<Vec<(usize, usize)>, String> {
    let exprs = graph
        .parsed
        .get(fold.id.as_str())
        .ok_or_else(|| format!("eliminate fold `{}` has no parsed input path", fold.id))?;
    let mut fx = Effects::default();
    let mut out: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    for &record in world.subjects.iter().chain(&world.values) {
        let start: super::Reached = [(Node::Entity(record), None)].into();
        for expr in exprs {
            for (node, _) in graph.walk(expr, start.clone(), &mut fx)? {
                let Node::Claim(j) = node else { continue };
                let claim = &graph.claims[j];
                if graph.claim_doc[j] != Some(world.document.as_str()) {
                    continue;
                }
                let Some(about) = claim
                    .subject
                    .as_ref()
                    .and_then(|s| graph.entity_at.get(s.as_str()).copied())
                else {
                    continue;
                };
                out.entry(claim.id.as_str()).or_insert((j, about));
            }
        }
    }
    Ok(out.into_values().collect())
}

/// One statement of the fold's kinds, read; `None` for any other claim.
fn read(
    graph: &Graph<'_>,
    decl: &EliminateFoldDecl,
    world: &World,
    claim: usize,
    about: usize,
) -> Option<Read> {
    let c = &graph.claims[claim];
    let kind = c.claim_kind.as_deref()?;
    let doc = graph.docs.get(world.document.as_str()).copied();
    let mut words = BTreeMap::new();
    let mut field = |name: &str| -> Result<String, String> {
        let got = source_field_value(c, doc, name).map_err(|why| format!("`{name}`: {why}"))?;
        words.insert(name.to_string(), got.clone());
        Ok(got)
    };
    let about_subject = world.subjects.contains(&about);
    let about_value = world.values.contains(&about);
    let disposition = if graph.index.is_a(kind, &decl.claim_kind) && about_subject {
        let polarity = field(&decl.polarity.field);
        let value = field(&decl.value);
        let group = decl.group.as_deref().map(&mut field);
        let fact = match polarity {
            Err(why) => Err(why),
            Ok(word) if word == decl.polarity.is => Ok("is"),
            Ok(word) if word == decl.polarity.is_not => Ok("is_not"),
            Ok(word) if decl.polarity.one_of.as_deref() == Some(word.as_str()) => Ok("one_of"),
            Ok(word) => Err(format!(
                "`{}` reads {word:?}, which is no fact kind's word",
                decl.polarity.field
            )),
        };
        match (fact, value, group) {
            (Err(why), _, _) | (_, Err(why), _) => Err(why),
            (Ok("one_of"), Ok(_), Some(Err(why))) => Err(why),
            (Ok(fact), Ok(words), _) => match value_of(graph, decl, world, claim) {
                Some(_) => Ok(fact),
                None => Err(format!(
                    "`{}` reads {words:?}, which names no `{}` this document declares",
                    decl.value, decl.values
                )),
            },
        }
    } else if let Some(count) = decl
        .count
        .as_ref()
        .filter(|count| graph.index.is_a(kind, &count.claim_kind) && about_value)
    {
        match (field(&count.n), field(&count.among)) {
            (Err(why), _) | (_, Err(why)) => Err(why),
            (Ok(n), Ok(_)) => match whole_number(&n) {
                Some(_) => Ok("count"),
                None => Err(format!(
                    "`{}` reads {n:?}, which is no whole number",
                    count.n
                )),
            },
        }
    } else {
        return None;
    };
    Some(Read {
        claim,
        about,
        count: !about_subject,
        words,
        disposition,
    })
}

/// The world-local value a statement's `value` field holds: the record
/// RESOLVE gave its reference (`statement_refs`), when the world declares it.
fn value_of(
    graph: &Graph<'_>,
    decl: &EliminateFoldDecl,
    world: &World,
    claim: usize,
) -> Option<usize> {
    let id = scalars(graph.claims[claim].attributes.get(&decl.value))
        .into_iter()
        .next()?;
    let record = graph.entity_at.get(id.as_str())?;
    world.values.iter().position(|v| v == record)
}

fn whole_number(words: &str) -> Option<usize> {
    let n: f64 = words.trim().parse().ok()?;
    (n.is_finite() && n >= 0.0 && n.fract() == 0.0 && n <= usize::MAX as f64).then_some(n as usize)
}

/// The world's facts, each with the statements stating it, ordered by their
/// first statement's claim id. A one-of group a statement may belong to but
/// was read only in part is no fact: a group missing a member says more than
/// its source did. A count among a part of the subjects whose part is not
/// known for every subject is no fact either. Each statement left out says
/// why.
fn facts(
    graph: &Graph<'_>,
    decl: &EliminateFoldDecl,
    world: &mut World,
) -> Vec<(Fact, Vec<usize>)> {
    let local = |about: usize| world.subjects.iter().position(|&s| s == about);
    let mut out: Vec<(Fact, Vec<usize>)> = Vec::new();
    let mut groups: BTreeMap<(String, usize), Vec<usize>> = BTreeMap::new();
    let mut set_aside: Vec<(usize, String)> = Vec::new();
    // What each statement of the claim kind says of polarity, value and group.
    let shape = |r: &Read| -> (Known<Polarity>, Known<usize>, Known<String>) {
        let polarity = match r.words.get(&decl.polarity.field) {
            None => Known::Unknown,
            Some(w) if *w == decl.polarity.is => Known::Is(Polarity::Is),
            Some(w) if *w == decl.polarity.is_not => Known::Is(Polarity::IsNot),
            Some(w) if decl.polarity.one_of.as_ref() == Some(w) => Known::Is(Polarity::OneOf),
            Some(_) => Known::Is(Polarity::Other),
        };
        // Known only when the source supports the reading, whatever the
        // statement's reference holds.
        let value = match r
            .words
            .get(&decl.value)
            .and(value_of(graph, decl, world, r.claim))
        {
            Some(v) => Known::Is(v),
            None => Known::Unknown,
        };
        let group = match decl.group.as_ref().and_then(|g| r.words.get(g)) {
            Some(g) => Known::Is(g.clone()),
            None => Known::Unknown,
        };
        (polarity, value, group)
    };
    let mut shapes = Vec::new();
    for (k, r) in world.statements.iter().enumerate() {
        shapes.push((!r.count).then(|| shape(r)));
        let Ok(fact) = r.disposition else { continue };
        match fact {
            "is" | "is_not" => {
                let (Some(subject), Some(value)) =
                    (local(r.about), value_of(graph, decl, world, r.claim))
                else {
                    continue;
                };
                let fact = if fact == "is" {
                    Fact::Is { subject, value }
                } else {
                    Fact::IsNot { subject, value }
                };
                out.push((fact, vec![k]));
            }
            "one_of" => {
                let (Some(value), Some(group)) = (
                    value_of(graph, decl, world, r.claim),
                    decl.group.as_ref().and_then(|g| r.words.get(g)),
                ) else {
                    continue;
                };
                groups.entry((group.clone(), value)).or_default().push(k);
            }
            "count" => match count_fact(graph, decl, world, r) {
                Ok(fact) => out.push((fact, vec![k])),
                Err(why) => set_aside.push((k, why)),
            },
            _ => {}
        }
    }
    for ((group, value), members) in groups {
        let partial: Vec<String> = shapes
            .iter()
            .enumerate()
            .filter(|(k, _)| !members.contains(k))
            .filter_map(|(k, s)| s.as_ref().map(|s| (k, s)))
            .filter(|(_, (p, v, g))| {
                matches!(p, Known::Unknown | Known::Is(Polarity::OneOf))
                    && (*v == Known::Unknown || *v == Known::Is(value))
                    && (*g == Known::Unknown || *g == Known::Is(group.clone()))
            })
            .map(|(k, _)| {
                graph.claims[world.statements[k].claim]
                    .id
                    .as_str()
                    .to_string()
            })
            .collect();
        if !partial.is_empty() {
            for &k in &members {
                set_aside.push((
                    k,
                    format!(
                        "its one-of group may hold a statement read only in part ({}): a group missing a member says more than its source",
                        partial.join(", ")
                    ),
                ));
            }
            continue;
        }
        let mut subjects: Vec<usize> = members
            .iter()
            .filter_map(|&k| local(world.statements[k].about))
            .collect();
        subjects.sort_unstable();
        subjects.dedup();
        out.push((Fact::OneOf { subjects, value }, members));
    }
    for (k, why) in set_aside {
        world.statements[k].disposition = Err(why);
    }
    let first = |(_, ks): &(Fact, Vec<usize>)| {
        ks.iter()
            .map(|&k| graph.claims[world.statements[k].claim].id.as_str())
            .min()
            .unwrap_or_default()
            .to_string()
    };
    out.sort_by_cached_key(first);
    out
}

/// A count statement's fact: exactly `n` of the subjects its `among` names.
fn count_fact(
    graph: &Graph<'_>,
    decl: &EliminateFoldDecl,
    world: &World,
    r: &Read,
) -> Result<Fact, String> {
    let count = decl.count.as_ref().ok_or("no count is declared")?;
    let value = world
        .values
        .iter()
        .position(|&v| v == r.about)
        .ok_or("its subject is no value of the world")?;
    let n = r
        .words
        .get(&count.n)
        .and_then(|n| whole_number(n))
        .ok_or("its count is no whole number")?;
    let among_words = r.words.get(&count.among).ok_or("its `among` is unread")?;
    let among = fold_identity_value(among_words);
    let whole = count.whole.as_deref().and_then(fold_identity_value);
    if among.is_some() && among == whole {
        return Ok(Fact::Count {
            value,
            n,
            among: (0..world.subjects.len()).collect(),
        });
    }
    let mut part = Vec::new();
    let mut unknown = Vec::new();
    for (s, &i) in world.subjects.iter().enumerate() {
        let e = &graph.entities[i];
        let held: Vec<String> = scalars(e.attributes.get(&count.subject_field))
            .iter()
            .filter_map(|v| fold_identity_value(v))
            .collect();
        if held.is_empty() {
            unknown.push(e.id.as_str().to_string());
        } else if among.as_ref().is_some_and(|a| held.contains(a)) {
            part.push(s);
        }
    }
    if !unknown.is_empty() {
        return Err(format!(
            "`{}` is unknown for {} subjects, so whom {among_words:?} counts is not known",
            count.subject_field,
            unknown.len()
        ));
    }
    if part.is_empty() {
        return Err(format!(
            "{among_words:?} names no subject by `{}`",
            count.subject_field
        ));
    }
    Ok(Fact::Count {
        value,
        n,
        among: part,
    })
}

/// `target`'s outcome in `world`, and its audit.
fn outcome(
    graph: &Graph<'_>,
    world: &World,
    target: usize,
    rule_fingerprint: String,
) -> (DerivedOutcome, DerivedEliminateAudit) {
    let id = |i: usize| graph.entities[i].id.as_str().to_string();
    let record = |i: usize| WorldRecord {
        id: id(i),
        name: graph.entities[i].canonical_name.clone(),
    };
    let claim_id = |k: usize| {
        graph.claims[world.statements[k].claim]
            .id
            .as_str()
            .to_string()
    };
    let mut audit = DerivedEliminateAudit {
        rule_fingerprint,
        world: Some(EliminateWorld {
            document: world.document.clone(),
            subjects: world.subjects.iter().map(|&i| record(i)).collect(),
            values: world.values.iter().map(|&i| record(i)).collect(),
        }),
        basis_claims: (0..world.statements.len()).map(claim_id).collect(),
        support: Vec::new(),
        eliminated: Vec::new(),
        history: world
            .statements
            .iter()
            .filter(|r| r.about == target)
            .map(|r| {
                let mut h = json!({
                    "claim": graph.claims[r.claim].id.as_str(),
                    "read": r.words,
                });
                match &r.disposition {
                    Ok(fact) => h["fact"] = json!(fact),
                    Err(why) => h["set_aside"] = json!(why),
                }
                h
            })
            .collect(),
        reasons: Vec::new(),
    };
    let premises = |facts: &[usize]| -> Vec<EliminatePremise> {
        facts
            .iter()
            .map(|&f| premise(graph, world, &world.facts[f]))
            .collect()
    };
    let judged = match &world.judged {
        Ok(judged) => judged,
        Err(reason) => {
            audit.reasons.push(reason.clone());
            return (
                DerivedOutcome::Pending {
                    values: Vec::new(),
                    reasons: audit.reasons.clone(),
                },
                audit,
            );
        }
    };
    match judged {
        Judged::Inconsistent { conflict, exact } => {
            audit.support = premises(conflict);
            audit.reasons.push(
                "no assignment satisfies the world's statements; the support is a set of them that cannot all hold, none dropped"
                    .into(),
            );
            if !exact {
                audit.reasons.push(past_budget());
            }
            let values: BTreeSet<String> = audit.support.iter().map(|p| p.value.clone()).collect();
            (
                DerivedOutcome::Conflict {
                    values: values.into_iter().collect(),
                },
                audit,
            )
        }
        Judged::Consistent(judgements) => {
            let Some(s) = world.subjects.iter().position(|&i| i == target) else {
                audit
                    .reasons
                    .push("the subject is not one of its world's records".into());
                return (
                    DerivedOutcome::Pending {
                        values: Vec::new(),
                        reasons: audit.reasons.clone(),
                    },
                    audit,
                );
            };
            let j = &judgements[s];
            audit.support = premises(&j.support);
            audit.eliminated = j
                .eliminated
                .iter()
                .map(|(v, support)| EliminatedValue {
                    value: id(world.values[*v]),
                    support: premises(support),
                })
                .collect();
            if !j.exact {
                audit.reasons.push(past_budget());
            }
            let possible: Vec<String> = j.possible.iter().map(|&v| id(world.values[v])).collect();
            let outcome = match possible.as_slice() {
                [one] => DerivedOutcome::Decided {
                    values: vec![one.clone()],
                    input: None,
                    documents: vec![world.document.clone()],
                    superseded: Vec::new(),
                },
                _ => DerivedOutcome::Ambiguous { values: possible },
            };
            (outcome, audit)
        }
        Judged::Unknown => unreachable!("an unanswered world is kept as its reason"),
    }
}

fn past_budget() -> String {
    format!(
        "a question was past the search budget ({} steps): a value it could not rule out stays possible, a statement it could not show unneeded stays in the support",
        solve::STEPS
    )
}

/// A fact as the receipt keeps it: its kind, the records it names and each
/// statement stating it, with the words it was read from and its quote.
fn premise(
    graph: &Graph<'_>,
    world: &World,
    (fact, statements): &(Fact, Vec<usize>),
) -> EliminatePremise {
    let id = |i: usize| graph.entities[i].id.as_str().to_string();
    let subject = |s: &usize| id(world.subjects[*s]);
    let (kind, subjects, value, n) = match fact {
        Fact::Is { subject: s, value } => ("is", vec![subject(s)], *value, None),
        Fact::IsNot { subject: s, value } => ("is_not", vec![subject(s)], *value, None),
        Fact::OneOf { subjects, value } => (
            "one_of",
            subjects.iter().map(subject).collect(),
            *value,
            None,
        ),
        Fact::Count { value, n, among } => (
            "count",
            among.iter().map(subject).collect(),
            *value,
            Some(*n),
        ),
    };
    EliminatePremise {
        fact: kind,
        subjects,
        value: id(world.values[value]),
        n,
        statements: statements
            .iter()
            .map(|&k| {
                let r = &world.statements[k];
                let c = &graph.claims[r.claim];
                EliminateStatement {
                    claim: c.id.as_str().to_string(),
                    quote: c
                        .evidence
                        .iter()
                        .find_map(|e| e.passage_preview.clone())
                        .unwrap_or_else(|| c.content.clone()),
                    read: r.words.clone(),
                }
            })
            .collect(),
    }
}

/// An elimination's readings as the record keeps them beside the attribute
/// (`write_fold`): each statement its outcome rests on, cited.
pub(super) fn readings(audit: &DerivedEliminateAudit) -> Vec<Value> {
    let document = audit.world.as_ref().map(|w| w.document.clone());
    audit
        .support
        .iter()
        .flat_map(|p| {
            p.statements.iter().map(|s| {
                json!({
                    "value": p.value,
                    "fact": p.fact,
                    "claim": s.claim,
                    "document": document,
                    "evidence": s.quote,
                })
            })
        })
        .collect()
}
