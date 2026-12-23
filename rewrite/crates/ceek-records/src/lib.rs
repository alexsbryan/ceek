//! A pass declares its fields, identity rulings and scope. No storage or model access.
#![forbid(unsafe_code)]
#![no_std]
extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::{borrow::ToOwned, format, string::String, vec::Vec};
use corpus_protocol::{Answer, CorpusRef, Coverage, Document, Fact, Query, Refusal, Row, Status};
use serde::{Deserialize, Serialize};

pub mod align;
pub mod groups;
pub mod identity;
pub mod links;
pub mod query;
pub mod select;
pub use align::{
    AlignSpec, Alignment, Candidate, Classification, Difference, FieldPair, Number, Provenance,
    Record, Retained, TextAnchor, Value, align,
};
pub use groups::{Groups, groups};
pub use identity::*;
pub use links::{Link, Links, links};
pub use query::{
    AttributeKind, ClaimQuery, Filter, FilterTarget, FilterValue, Quantity, QueryRecord,
    QueryResult, QueryRow, QuerySchema, QueryType, QueryValue, Relation, WhereClause,
    evaluate as evaluate_query,
};
pub use select::{Selection, select};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Ontology {
    pub fields: BTreeMap<String, Cardinality>,
    #[serde(default)]
    pub aliases: BTreeMap<String, String>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Cardinality {
    One,
    Many,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Finding {
    pub fact: Fact,
    pub start: usize,
    pub end: usize,
}
pub trait Reader {
    fn read(&self, doc: &Document) -> Result<Vec<Finding>, Refusal>;
}

impl Ontology {
    pub fn validate(&self) -> Result<(), Refusal> {
        if self.fields.is_empty()
            || self.fields.keys().any(|k| {
                k.split_once('.')
                    .is_none_or(|(kind, name)| kind.is_empty() || name.is_empty())
            })
        {
            return Err(Refusal::Invalid("declare fields as kind.property".into()));
        }
        // Rulings are a single, auditable step. No cycles or order-dependent chains.
        for (alias, canonical) in &self.aliases {
            if alias.trim().is_empty()
                || canonical.trim().is_empty()
                || self.aliases.contains_key(canonical)
            {
                return Err(Refusal::Invalid(format!(
                    "ambiguous identity ruling for {alias}"
                )));
            }
        }
        Ok(())
    }
    pub fn resolve(&self, name: &str) -> String {
        self.aliases
            .get(name)
            .cloned()
            .unwrap_or_else(|| name.to_owned())
    }

    pub fn answer(
        &self,
        at: CorpusRef,
        q: &Query,
        rows: impl Iterator<Item = Row>,
        coverage: Coverage,
    ) -> Result<Answer, Refusal> {
        let cardinality = self
            .fields
            .get(&q.field)
            .ok_or_else(|| Refusal::Unknown(q.field.clone()))?;
        let subject = q.subject.as_deref().map(|s| self.resolve(s));
        let mut values: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut hits = Vec::new();
        for row in rows {
            let fact = &row.fact;
            if fact.field != q.field || subject.as_ref().is_some_and(|s| s != &fact.subject) {
                continue;
            }
            values
                .entry(fact.subject.clone())
                .or_default()
                .insert(fact.value.clone());
            hits.push(row);
        }
        // A value filter must not conceal contrary evidence about the same subject.
        let matching: BTreeSet<_> = values
            .iter()
            .filter(|(_, vs)| q.value.as_ref().is_none_or(|v| vs.contains(v)))
            .map(|(k, _)| k)
            .collect();
        let conflict =
            *cardinality == Cardinality::One && matching.iter().any(|s| values[*s].len() > 1);
        hits.retain(|r| {
            matching.contains(&r.fact.subject)
                && (*cardinality == Cardinality::One
                    || q.value.as_ref().is_none_or(|v| v == &r.fact.value))
        });
        hits.sort_by(|a, b| a.fact.cmp(&b.fact));
        let status = if conflict {
            Status::Disputed
        } else if !hits.is_empty() {
            Status::Stated
        } else if coverage.reader.is_none()
            || coverage.examined.is_empty()
            || !coverage.missing.is_empty()
        {
            Status::NotSearched
        } else {
            Status::SearchedNotFound
        };
        Ok(Answer {
            at,
            status,
            coverage,
            rows: hits,
        })
    }
}

/// Untrusted proposal. The reader never supplies offsets or coverage.
#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Proposal {
    pub subject: String,
    pub verbatim: String,
    pub paragraph: usize,
}

pub type Proposals = BTreeMap<String, Vec<Proposal>>;

impl Ontology {
    /// Project a model reply into the same source-backed findings as any pass.
    /// Reject the entire document on a bad row. Dropping it could invent absence.
    pub fn admit(&self, doc: &Document, proposals: Proposals) -> Result<Vec<Finding>, Refusal> {
        let mut findings = Vec::new();
        if !self.fields.keys().eq(proposals.keys()) {
            return Err(Refusal::Invalid(format!(
                "{}: reply must cover exactly the declared fields",
                doc.id
            )));
        }
        for (field, rows) in proposals {
            let invalid = |why: &str| Refusal::Invalid(format!("{} [{field}]: {why}", doc.id));
            for p in rows {
                let (start, quote) = paragraphs(&doc.text)
                    .nth(
                        p.paragraph
                            .checked_sub(1)
                            .ok_or_else(|| invalid("invalid paragraph"))?,
                    )
                    .ok_or_else(|| invalid("missing paragraph"))?;
                if p.subject.trim().is_empty()
                    || p.verbatim.trim().is_empty()
                    || !quote.contains(&p.verbatim)
                {
                    return Err(invalid(
                        "empty subject or verbatim value missing from cited paragraph",
                    ));
                }
                let end = start + quote.chars().count();
                let fact = Fact {
                    subject: self.resolve(p.subject.trim()),
                    field: field.clone(),
                    value: p.verbatim,
                };
                let finding = Finding { fact, start, end };
                if !findings.contains(&finding) {
                    findings.push(finding)
                }
            }
        }
        Ok(findings)
    }
}

/// One segmentation for both the prompt and the original Unicode offsets.
pub fn paragraphs(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.split("\n\n").scan(0, |offset, part| {
        let start = *offset;
        *offset += part.chars().count() + 2;
        Some((start, part))
    })
}
