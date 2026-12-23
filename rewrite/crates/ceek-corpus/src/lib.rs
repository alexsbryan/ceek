//! Immutable snapshots are the only way to read a corpus.
//! ```compile_fail,E0599
//! use corpus_protocol::{Read, Query};
//! "some-corpus".query(&Query::field("coin.material"));
//! ```
#![forbid(unsafe_code)]
pub mod claims;
pub mod graph;
mod layers;
pub mod portable;
mod recipe;
mod refresh;
pub mod retrieval;
mod store;
use anyhow::{Result, ensure};
use ceek_records::{Decisions, Identity, Kinds};
pub use claims::{ClaimRecord, ClaimValue, ClaimsLayer};
use corpus_protocol::{
    Answer, Citation, CorpusRef, Coverage, Document, Passage, Query, Read, Refusal, Row,
};
use layers::{Reading, digest, hash};
pub use recipe::{
    AttributeDecl, AttributeType, ClaimRule, EachDecl, FieldReader, MetadataSource, Recipe, Rule,
    TypeDecl, TypeKind,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
pub use store::{Step, Store, WriterLock};

fn validate(docs: &[Document], recipe: &Recipe) -> Result<()> {
    recipe.ontology.validate()?;
    crate::claims::compile(recipe)?;
    if let Some(stamp) = &recipe.model_reader {
        ensure!(
            !stamp.trim().is_empty() && recipe.rules.is_empty(),
            "a model reader needs a stamp and cannot use rules"
        );
        ensure!(
            recipe.descriptions.keys().eq(recipe.ontology.fields.keys())
                && recipe.descriptions.values().all(|s| !s.trim().is_empty()),
            "describe every declared field"
        );
    } else {
        ensure!(recipe.descriptions.is_empty(), "missing model reader");
    }
    ensure!(
        !recipe.corpus.trim().is_empty() && !recipe.scope.trim().is_empty(),
        "missing corpus or scope"
    );
    for name in &recipe.deferred {
        ensure!(
            docs.iter().any(|d| &d.id == name),
            "missing deferred source {name}"
        );
    }
    ensure!(
        !docs.is_empty() && docs.windows(2).all(|p| p[0].id < p[1].id),
        "missing, duplicate or unsorted documents"
    );
    for doc in docs {
        ensure!(
            !doc.id.is_empty() && !doc.origin.is_empty() && !doc.text.is_empty(),
            "missing document identity, origin or text"
        );
        ensure!(
            doc.custody == recipe.custody,
            "custody mismatch for {}",
            doc.id
        );
    }
    Ok(())
}

pub(crate) fn span(doc: &Document, start: usize, end: usize) -> Option<&str> {
    if end <= start {
        return None;
    }
    let offset = |n| {
        doc.text
            .char_indices()
            .map(|(i, _)| i)
            .chain(std::iter::once(doc.text.len()))
            .nth(n)
    };
    doc.text.get(offset(start)?..offset(end)?)
}

#[derive(Serialize, Deserialize, Default)]
pub(crate) struct Index(BTreeMap<String, Vec<(usize, usize)>>);
impl Index {
    fn derive(graph: &[Option<Reading>]) -> Self {
        let mut index = Self::default();
        for (d, r) in graph.iter().enumerate() {
            if let Some(r) = r {
                for (i, f) in r.findings.iter().enumerate() {
                    index
                        .0
                        .entry(f.fact.field.clone())
                        .or_default()
                        .push((d, i))
                }
            }
        }
        index
    }
}

pub struct Snapshot {
    at: CorpusRef,
    recipe: Recipe,
    docs: Vec<Document>,
    graph: Vec<Option<Reading>>,
    index: Index,
    identity: Identity,
    decisions: Decisions,
    kinds: Kinds,
    /// The verified per-document graph proposals, kept so `Store::subset`
    /// can carry them for the documents it copies.
    graph_layer: Option<graph::GraphLayer>,
    /// Embeddings restored from a portable package, stamped with this pin.
    embeddings: Option<retrieval::Embeddings>,
    /// Typed claim and entity records derived with this revision, and the
    /// documents no claim rule read.
    claims: ClaimsLayer,
}
impl Snapshot {
    pub fn documents(&self) -> &[Document] {
        &self.docs
    }
    pub fn recipe(&self) -> &Recipe {
        &self.recipe
    }
    pub fn claims(&self) -> &[ClaimRecord] {
        &self.claims.records
    }
    pub fn claims_layer(&self) -> &ClaimsLayer {
        &self.claims
    }
    fn position(&self, id: &str) -> Result<usize, Refusal> {
        self.docs
            .binary_search_by(|d| d.id.as_str().cmp(id))
            .map_err(|_| Refusal::Citation(format!("document {id} not held")))
    }
    pub fn original(&self, pin: &Citation) -> Result<&Document, Refusal> {
        self.reopen(pin)?;
        Ok(&self.docs[self.position(&pin.document)?])
    }
    fn row(&self, d: usize, i: usize) -> Row {
        let doc = &self.docs[d];
        let f = &self.graph[d].as_ref().expect("validated reading").findings[i];
        let quote = span(doc, f.start, f.end).expect("validated span");
        Row {
            fact: f.fact.clone(),
            cite: Citation {
                at: self.at.clone(),
                document: doc.id.clone(),
                record_hash: digest(doc),
                start: f.start,
                end: f.end,
                quote_hash: hash(quote.as_bytes()),
            },
        }
    }
}
impl ceek_records::Reader for Snapshot {
    fn read(&self, doc: &Document) -> Result<Vec<ceek_records::Finding>, Refusal> {
        let i = self.position(&doc.id)?;
        if self.docs[i] != *doc {
            return Err(Refusal::Snapshot);
        }
        self.graph[i]
            .as_ref()
            .map(|r| r.findings.clone())
            .ok_or_else(|| Refusal::Invalid(format!("missing reading for {}", doc.id)))
    }
}
impl Read for Snapshot {
    fn reference(&self) -> &CorpusRef {
        &self.at
    }
    fn query(&self, q: &Query) -> Result<Answer, Refusal> {
        let enabled = self.recipe.rules.iter().any(|r| r.field == q.field)
            || self.recipe.descriptions.contains_key(&q.field);
        let mut coverage = Coverage {
            scope: self.recipe.scope.clone(),
            reader: enabled.then(|| {
                self.recipe
                    .model_reader
                    .clone()
                    .unwrap_or_else(|| "declared-patterns/1".into())
            }),
            examined: vec![],
            missing: vec![],
        };
        for (doc, reading) in self.docs.iter().zip(&self.graph) {
            if enabled && reading.is_some() {
                coverage.examined.push(doc.id.clone())
            } else {
                coverage.missing.push(doc.id.clone())
            }
        }
        let rows = self
            .index
            .0
            .get(&q.field)
            .into_iter()
            .flatten()
            .map(|&(d, i)| self.row(d, i));
        self.recipe
            .ontology
            .answer(self.at.clone(), q, rows, coverage)
    }
    fn reopen(&self, pin: &Citation) -> Result<Passage, Refusal> {
        if pin.at != self.at {
            return Err(Refusal::Snapshot);
        }
        let d = self.position(&pin.document)?;
        let doc = &self.docs[d];
        let invalid = || Refusal::Citation("no such finding at that revision and span".into());
        let quote = span(doc, pin.start, pin.end).ok_or_else(invalid)?;
        if digest(doc) != pin.record_hash || hash(quote.as_bytes()) != pin.quote_hash {
            return Err(invalid());
        }
        let facts: Vec<_> = self.graph[d]
            .as_ref()
            .map(|reading| {
                reading
                    .findings
                    .iter()
                    .filter(|f| f.start == pin.start && f.end == pin.end)
                    .map(|f| f.fact.clone())
                    .collect()
            })
            .unwrap_or_default();
        let claimed = self.claims.records.iter().any(|record| {
            record.citations.iter().any(|cite| {
                cite.document == pin.document
                    && cite.start == pin.start
                    && cite.end == pin.end
                    && cite.record_hash == pin.record_hash
                    && cite.quote_hash == pin.quote_hash
            })
        });
        if facts.is_empty() && !claimed {
            return Err(invalid());
        }
        Ok(Passage {
            quote: quote.into(),
            model_reader: self.recipe.model_reader.clone(),
            text_hash: hash(doc.text.as_bytes()),
            origin: doc.origin.clone(),
            custody: doc.custody.clone(),
            single_valued: facts
                .iter()
                .filter(|f| self.recipe.ontology.fields[&f.field] == ceek_records::Cardinality::One)
                .map(|f| f.field.clone())
                .collect(),
            facts,
        })
    }
}
