//! Typed relations and identity rulings admitted through a reader and
//! persisted with their exact sources, reader and ontology version.
//!
//! The reader emits pin-free proposals for one document. Admission checks
//! every evidence locator against that pinned document, binds the proposals to
//! the sealed revision and resolves them again on every reopen, so a stored
//! ruling or an edited decision can never bypass the identity rules. Older v1
//! packages carry no graph layer and reopen with an empty identity set.
use crate::{Recipe, Snapshot, Store, layers};
use anyhow::{Context, Result, ensure};
use ceek_records::{
    AliasDecision, Decisions, EntityDecision, EvidenceLocator, Finding, HolderDecision, Identity,
    Kinds, RelationDecision, SpeakerDecision, TypedEdge,
};
use corpus_protocol::{CorpusRef, Document, Refusal, VERSION};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs::{self, File},
};

pub const GRAPH_VERSION: u32 = 1;

/// A pin-free entity proposal from one document reader.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ProposedEntity {
    pub id: String,
    pub subject: String,
    pub kind: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supersedes: Option<String>,
}

/// A pin-free alias proposal from one document reader.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ProposedAlias {
    pub id: String,
    pub subject: String,
    pub alias: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supersedes: Option<String>,
}

/// A pin-free holder proposal from one document reader.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ProposedHolder {
    pub id: String,
    pub subject: String,
    pub claim: String,
    pub evidence: EvidenceLocator,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supersedes: Option<String>,
}

/// A pin-free speaker proposal from one document reader.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ProposedSpeaker {
    pub id: String,
    pub subject: String,
    pub statement: String,
    pub evidence: EvidenceLocator,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supersedes: Option<String>,
}

/// A pin-free typed relation proposal from one document reader.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ProposedRelation {
    pub id: String,
    pub edge: TypedEdge,
    pub evidence: EvidenceLocator,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supersedes: Option<String>,
}

/// Pin-free identity and relation proposals for one document.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ProposedDecisions {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entities: Vec<ProposedEntity>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<ProposedAlias>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub holders: Vec<ProposedHolder>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub speakers: Vec<ProposedSpeaker>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub relations: Vec<ProposedRelation>,
}

impl ProposedDecisions {
    pub fn is_empty(&self) -> bool {
        self.entities.is_empty()
            && self.aliases.is_empty()
            && self.holders.is_empty()
            && self.speakers.is_empty()
            && self.relations.is_empty()
    }

    /// Bind every proposal to one pinned revision without altering its source.
    pub fn bind(&self, at: &CorpusRef) -> Decisions {
        Decisions {
            entities: self
                .entities
                .iter()
                .map(|e| EntityDecision {
                    at: at.clone(),
                    id: e.id.clone(),
                    subject: e.subject.clone(),
                    kind: e.kind.clone(),
                    name: e.name.clone(),
                    supersedes: e.supersedes.clone(),
                })
                .collect(),
            aliases: self
                .aliases
                .iter()
                .map(|a| AliasDecision {
                    at: at.clone(),
                    id: a.id.clone(),
                    subject: a.subject.clone(),
                    alias: a.alias.clone(),
                    supersedes: a.supersedes.clone(),
                })
                .collect(),
            holders: self
                .holders
                .iter()
                .map(|h| HolderDecision {
                    at: at.clone(),
                    id: h.id.clone(),
                    subject: h.subject.clone(),
                    claim: h.claim.clone(),
                    evidence: h.evidence.clone(),
                    supersedes: h.supersedes.clone(),
                })
                .collect(),
            speakers: self
                .speakers
                .iter()
                .map(|s| SpeakerDecision {
                    at: at.clone(),
                    id: s.id.clone(),
                    subject: s.subject.clone(),
                    statement: s.statement.clone(),
                    evidence: s.evidence.clone(),
                    supersedes: s.supersedes.clone(),
                })
                .collect(),
            relations: self
                .relations
                .iter()
                .map(|r| RelationDecision {
                    at: at.clone(),
                    id: r.id.clone(),
                    edge: r.edge.clone(),
                    evidence: r.evidence.clone(),
                    supersedes: r.supersedes.clone(),
                })
                .collect(),
        }
    }

    pub(crate) fn extend(&mut self, other: &Self) {
        self.entities.extend(other.entities.iter().cloned());
        self.aliases.extend(other.aliases.iter().cloned());
        self.holders.extend(other.holders.iter().cloned());
        self.speakers.extend(other.speakers.iter().cloned());
        self.relations.extend(other.relations.iter().cloned());
    }
}

/// What one reader returns for one document: source-backed findings and
/// pin-free identity or relation proposals.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct GraphOutput {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub findings: Vec<Finding>,
    #[serde(default, skip_serializing_if = "ProposedDecisions::is_empty")]
    pub decisions: ProposedDecisions,
}

/// A reader that proposes both typed findings and graph rulings.
pub trait GraphReader {
    fn read(&self, doc: &Document) -> Result<GraphOutput, Refusal>;
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DocumentGraph {
    pub document: String,
    pub record: String,
    pub decisions: ProposedDecisions,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GraphLayer {
    pub version: u32,
    pub reader: String,
    pub ontology: String,
    pub kinds: Kinds,
    pub documents: Vec<DocumentGraph>,
}

pub(crate) fn reader_stamp(recipe: &Recipe) -> String {
    recipe
        .model_reader
        .clone()
        .unwrap_or_else(|| "declared-patterns/1".into())
}

pub(crate) fn ontology_version(recipe: &Recipe) -> String {
    layers::digest(&recipe.ontology)
}

/// Check one locator against the exact document it names. A quote must equal
/// the pinned scalar span; a field-only link must equal the document metadata.
fn validate_evidence(doc: &Document, evidence: &EvidenceLocator) -> Result<(), Refusal> {
    evidence.validate()?;
    if evidence.document() != doc.id {
        return Err(Refusal::Invalid(format!(
            "evidence names document {} instead of {}",
            evidence.document(),
            doc.id
        )));
    }
    match evidence {
        EvidenceLocator::Quote(q) => {
            let text = crate::span(doc, q.start, q.end).ok_or_else(|| {
                Refusal::Invalid(format!(
                    "quote locator {} has no span {}..{}",
                    q.document, q.start, q.end
                ))
            })?;
            if text != q.quote {
                return Err(Refusal::Invalid(format!(
                    "quote locator {} does not match the pinned text at {}..{}",
                    q.document, q.start, q.end
                )));
            }
        }
        EvidenceLocator::Field(f) => match doc.metadata.get(&f.field) {
            Some(value) if value == &f.value => {}
            Some(_) => {
                return Err(Refusal::Invalid(format!(
                    "field locator {}:{}.{} does not match the pinned value",
                    f.document, f.field, f.value
                )));
            }
            None => {
                return Err(Refusal::Invalid(format!(
                    "field locator {} names missing metadata field {}",
                    f.document, f.field
                )));
            }
        },
    }
    Ok(())
}

fn validate_proposals(doc: &Document, proposals: &ProposedDecisions) -> Result<(), Refusal> {
    for h in &proposals.holders {
        validate_evidence(doc, &h.evidence)?;
    }
    for s in &proposals.speakers {
        validate_evidence(doc, &s.evidence)?;
    }
    for r in &proposals.relations {
        validate_evidence(doc, &r.evidence)?;
    }
    Ok(())
}

/// Validate pinned decisions against the exact sources in `docs` and resolve
/// them for `at`. Stale pins, unbound subjects, unknown kinds and mismatched
/// locators refuse the whole set; disagreements stay visible in the result.
pub fn admit_decisions(
    at: &CorpusRef,
    docs: &[Document],
    read: &BTreeSet<String>,
    decisions: &Decisions,
    kinds: &Kinds,
) -> Result<Identity, Refusal> {
    let identity = Identity::resolve(at, decisions, kinds)?;
    let check = |id: &str, evidence: &EvidenceLocator| -> Result<(), Refusal> {
        let doc = docs
            .iter()
            .find(|d| d.id == evidence.document())
            .ok_or_else(|| {
                Refusal::Invalid(format!(
                    "decision {id} cites missing document {}",
                    evidence.document()
                ))
            })?;
        if !read.contains(&doc.id) {
            return Err(Refusal::Invalid(format!(
                "decision {id} cites unread document {}",
                doc.id
            )));
        }
        validate_evidence(doc, evidence).map_err(|e| match e {
            Refusal::Invalid(message) => Refusal::Invalid(format!("decision {id}: {message}")),
            other => other,
        })
    };
    for h in &decisions.holders {
        check(&h.id, &h.evidence)?;
    }
    for s in &decisions.speakers {
        check(&s.id, &s.evidence)?;
    }
    for r in &decisions.relations {
        check(&r.id, &r.evidence)?;
    }
    Ok(identity)
}

/// Rebuild the persisted identity state at `at`, rejecting stale reader or
/// ontology versions, stale document records and unsupported coverage.
pub(crate) fn load_state(
    at: &CorpusRef,
    docs: &[Document],
    recipe: &Recipe,
    readings: &[Option<layers::Reading>],
    layer: Option<GraphLayer>,
) -> Result<(Identity, Decisions, Kinds)> {
    let Some(layer) = layer else {
        let decisions = Decisions::default();
        let kinds = Kinds::default();
        let identity =
            Identity::resolve(at, &decisions, &kinds).map_err(|e| anyhow::anyhow!("{e}"))?;
        return Ok((identity, decisions, kinds));
    };
    ensure!(
        layer.version == GRAPH_VERSION,
        "unsupported graph version {}",
        layer.version
    );
    let expected_reader = reader_stamp(recipe);
    ensure!(
        layer.reader == expected_reader,
        "stale graph reader: stored {} but recipe binds {}",
        layer.reader,
        expected_reader
    );
    let expected_ontology = ontology_version(recipe);
    ensure!(
        layer.ontology == expected_ontology,
        "stale graph ontology: stored {} but recipe declares {}",
        layer.ontology,
        expected_ontology
    );
    let expected_docs: Vec<(&Document, &layers::Reading)> = docs
        .iter()
        .zip(readings)
        .filter_map(|(d, r)| r.as_ref().map(|r| (d, r)))
        .collect();
    ensure!(
        layer.documents.len() == expected_docs.len(),
        "graph coverage mismatch: {} entries for {} read documents",
        layer.documents.len(),
        expected_docs.len()
    );
    let read: BTreeSet<String> = expected_docs.iter().map(|(d, _)| d.id.clone()).collect();
    let mut proposals = ProposedDecisions::default();
    for (entry, (doc, reading)) in layer.documents.iter().zip(&expected_docs) {
        ensure!(
            entry.document == doc.id,
            "graph coverage mismatch: entry {} where {} is read",
            entry.document,
            doc.id
        );
        let record = layers::digest(doc);
        ensure!(
            entry.record == record && reading.record == record,
            "stale graph reading for {}",
            doc.id
        );
        validate_proposals(doc, &entry.decisions)
            .map_err(|e| anyhow::anyhow!("graph {}: {e}", doc.id))?;
        proposals.extend(&entry.decisions);
    }
    let decisions = proposals.bind(at);
    let identity = admit_decisions(at, docs, &read, &decisions, &layer.kinds)
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok((identity, decisions, layer.kinds))
}

impl Snapshot {
    /// The resolved identity and relation rulings at this snapshot's pin.
    pub fn identity(&self) -> &Identity {
        &self.identity
    }

    /// The standing decisions bound to this snapshot's pin.
    pub fn decisions(&self) -> &Decisions {
        &self.decisions
    }

    /// The declared subject, relation and single-valued relation kinds.
    pub fn kinds(&self) -> &Kinds {
        &self.kinds
    }

    /// Resolve an explicit decision set against this snapshot's pin and exact
    /// sources. A decision from another pin is stale and refused.
    pub fn admit_decisions(
        &self,
        decisions: &Decisions,
        kinds: &Kinds,
    ) -> Result<Identity, Refusal> {
        let read: BTreeSet<String> = self
            .docs
            .iter()
            .zip(&self.graph)
            .filter_map(|(d, r)| r.as_ref().map(|_| d.id.clone()))
            .collect();
        admit_decisions(&self.at, &self.docs, &read, decisions, kinds)
    }

    /// Reopen one evidence locator at this pin. A quote returns its exact
    /// span; a field-only link returns the exact metadata value it names.
    pub fn reopen_evidence(&self, evidence: &EvidenceLocator) -> Result<String, Refusal> {
        let doc = self
            .docs
            .iter()
            .find(|d| d.id == evidence.document())
            .ok_or_else(|| {
                Refusal::Citation(format!("document {} not held", evidence.document()))
            })?;
        let index = self.position(&doc.id)?;
        if self.graph[index].is_none() {
            return Err(Refusal::Invalid(format!(
                "document {} has no reading at this pin",
                doc.id
            )));
        }
        validate_evidence(doc, evidence)?;
        Ok(match evidence {
            EvidenceLocator::Quote(q) => q.quote.clone(),
            EvidenceLocator::Field(f) => self.docs[index].metadata[&f.field].clone(),
        })
    }
}

impl Store {
    /// Build with a reader that admits findings, typed relations and identity
    /// decisions. Reading checkpoints keep their v1 layout and reuse; graph
    /// proposals are checkpointed beside them and persisted in `graph.json`.
    pub fn build_with_graph_reader(
        &self,
        recipe: &Recipe,
        mut docs: Vec<Document>,
        reader: &impl GraphReader,
        stamp: String,
        kinds: Kinds,
    ) -> Result<Snapshot> {
        let mut bound = recipe.clone();
        bound.model_reader = Some(stamp);
        docs.sort_by(|a, b| a.id.cmp(&b.id));
        crate::validate(&docs, &bound)?;
        let root = self.root_path();
        fs::create_dir_all(root)?;
        let lock = File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(root.join("writer.lock"))?;
        lock.try_lock().context("corpus writer is busy")?;

        let cache = root.join("checkpoints");
        fs::create_dir_all(&cache)?;
        let signature = layers::digest(&bound);
        let mut readings: Vec<Option<layers::Reading>> = Vec::new();
        let mut documents = Vec::new();
        let mut all = ProposedDecisions::default();
        for doc in &docs {
            if (bound.model_reader.is_none() && bound.rules.is_empty())
                || bound.deferred.contains(&doc.id)
            {
                readings.push(None);
                continue;
            }
            let record = layers::digest(doc);
            let reading_path = cache.join(layers::digest(&(&signature, &record)));
            let graph_path = cache.join(layers::digest(&(&"graph/1", &signature, &record, &kinds)));
            let (reading, decisions) = if reading_path.try_exists()? && graph_path.try_exists()? {
                let (sum, reading): (String, layers::Reading) = layers::read(&reading_path)?;
                ensure!(
                    layers::digest(&reading) == sum
                        && reading.recipe == signature
                        && reading.record == record,
                    "invalid reader checkpoint {}",
                    doc.id
                );
                let (sum, proposals): (String, ProposedDecisions) = layers::read(&graph_path)?;
                ensure!(
                    layers::digest(&proposals) == sum,
                    "invalid graph checkpoint {}",
                    doc.id
                );
                (reading, proposals)
            } else {
                let output = reader.read(doc)?;
                let reading = if reading_path.try_exists()? {
                    let (sum, reading): (String, layers::Reading) = layers::read(&reading_path)?;
                    ensure!(
                        layers::digest(&reading) == sum
                            && reading.recipe == signature
                            && reading.record == record,
                        "invalid reader checkpoint {}",
                        doc.id
                    );
                    ensure!(
                        reading.findings == output.findings,
                        "reader checkpoint disagrees with reader for {}",
                        doc.id
                    );
                    reading
                } else {
                    let reading = layers::Reading {
                        recipe: signature.clone(),
                        record: record.clone(),
                        findings: output.findings,
                    };
                    layers::atomic(&reading_path, &(layers::digest(&reading), &reading))?;
                    reading
                };
                validate_proposals(doc, &output.decisions)
                    .map_err(|e| anyhow::anyhow!("{}: {e}", doc.id))?;
                layers::atomic(
                    &graph_path,
                    &(layers::digest(&output.decisions), &output.decisions),
                )?;
                (reading, output.decisions)
            };
            validate_proposals(doc, &decisions).map_err(|e| anyhow::anyhow!("{}: {e}", doc.id))?;
            all.extend(&decisions);
            readings.push(Some(reading));
            documents.push(DocumentGraph {
                document: doc.id.clone(),
                record,
                decisions,
            });
        }
        let provisional = CorpusRef {
            version: VERSION,
            corpus: bound.corpus.clone(),
            revision: String::new(),
        };
        let pinned = all.bind(&provisional);
        Identity::resolve(&provisional, &pinned, &kinds).map_err(|e| anyhow::anyhow!("{e}"))?;

        let layer = GraphLayer {
            version: GRAPH_VERSION,
            reader: reader_stamp(&bound),
            ontology: ontology_version(&bound),
            kinds,
            documents,
        };
        let stage = tempfile::tempdir_in(root)?;
        let at = layers::seal_graph(stage.path(), &bound, &docs, &readings, &layer)?;
        let dest = self.version(&at)?;
        let current = root.join("CURRENT");
        if current.try_exists()? {
            ensure!(
                layers::read::<CorpusRef>(&current)?.corpus == at.corpus,
                "wrong corpus root"
            );
        }
        layers::load(stage.path(), &at, None)?;
        if !dest.try_exists()? {
            fs::rename(stage.path(), &dest)?;
            File::open(root)?.sync_all()?;
        }
        let snapshot = layers::load(&dest, &at, None)?;
        layers::atomic(
            &root.join(format!("{}.index.json", at.revision)),
            snapshot.index(),
        )?;
        layers::atomic(&current, &at)?;
        Ok(snapshot)
    }
}
