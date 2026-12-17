// SPDX-License-Identifier: AGPL-3.0-or-later
//! One record's evidence, as the graph holds it: the bundle an answer about
//! the record is a view over.
//!
//! Given a subject record, [`bundle`] gathers, with no model call:
//! - every claim whose `subject` is the record, by declared kind, each a
//!   numbered item (`E1`, `E2`, …) with its quote, its document, its voice
//!   (the person it is attributed to, else the words read as its speaker),
//!   which reader read it (the model, or `rule:<id>`), and its own fields, a
//!   reference shown with the name of the record it holds;
//! - the claim kinds declared about the record's type that no claim states
//!   (`absent`): an absence the reader can name;
//! - each relation a table made that names the record (`__table_source`), with
//!   what the read says of it (`__attestation`): the items that state it, the
//!   items that give another value, the items naming an end no table row
//!   pairs the subject with, or the documents searched and found without it
//!   (`coverage`);
//! - each tension edge with a claim about the record at one end, the other
//!   claim an item too, marked with what it is about when that is another
//!   record (`tensions`);
//! - each other relation naming the record (`relations`).
//!
//! The record is named by its id, its name or an alias, or one of its identity
//! values ([`find_subject`]); words that name several records are refused with
//! the candidates, never guessed between.
//!
//! Failing input, named: court-graph-all (2026-11-11). The one answer path over
//! the atlas was a study script (`quality/evidence-studies/court-graph/answer.py`)
//! that built its bundle with a court's own rules (who the Chief Justice was in
//! a term, SCDB read from a CSV); the engine's walks gathered a record's claims
//! by voice, not subject, and read no attestation or record-scoped tension.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;
use std::path::Path;

use serde::Serialize;
use serde_json::{Map, Value};
use understanding_atlas::enrichment::ontology::type_index::TypeIndex;
use understanding_vocab::atoms::{AtomEnvelope, ChunkRef, Claim, Entity, Relation};
use understanding_vocab::edges::{Edge, EdgeType};
use understanding_vocab::ontology::decl::{AttrFamily, TypeKind};
use understanding_vocab::ontology::OntologyPolicies;

/// A table relation's provenance and its attestation, as RESOLVE writes them
/// (`resolution_tables`, `resolution_attest`).
const TABLE_SOURCE: &str = "__table_source";
/// A relation a document's field states (spec/ONTOLOGY.md 4.13): its source
/// is the document and the field, and it stands in coverage as a table's.
const FIELD_SOURCE: &str = "__field_source";
const ATTESTATION: &str = "__attestation";
const READ_BY_RULE: &str = "__read_by_rule";
/// The pair reader's record on a claim it read (`resolution_pairs::PAIR_ATTRIBUTE`):
/// its `reader` is the model that answered.
const READ_BY_PAIR: &str = "__read_by_pair";
const SAID_BY: &str = "__document_read_said_by";
const SOURCE_DOCUMENT: &str = "__document_read_source_document";
const READ_TIMES: &str = "__read_times";
/// Where the read could have found statements about a record, as RESOLVE
/// counts it (`resolution_attest::READ_COVERAGE_ATTRIBUTE`).
const READ_COVERAGE: &str = "__read_coverage";

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct BundleSubject {
    pub id: String,
    pub name: String,
    pub r#type: String,
    pub attributes: Map<String, Value>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct BundleItem {
    /// `E<n>`, as a citation names it.
    pub n: usize,
    pub claim: String,
    pub kind: Option<String>,
    pub content: String,
    pub quote: Option<String>,
    /// The graph's installed chunk pointers, retained beside the quotation.
    pub evidence: Vec<ChunkRef>,
    pub document: Option<String>,
    pub voice: Option<String>,
    /// `model`, or `rule:<id>`.
    pub read_by: String,
    pub fields: Map<String, Value>,
    /// The record the claim is about, when it is not the bundle's subject.
    pub about: Option<String>,
    /// Identity of that primary subject, when this view reached a statement
    /// through a reference rather than through its subject.
    pub about_record: Option<BundleSubject>,
    /// How many times its section's read stated it identically, when more
    /// than once (`__read_times`).
    pub read_times: Option<u64>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct CoverageLine {
    pub relation: String,
    pub relation_type: String,
    /// The relation's other end, by name.
    pub other: String,
    /// Stable records/identity values behind a display name, which may be an
    /// alias such as a commit SHA rather than a change's number.
    pub other_records: Vec<BundleSubject>,
    pub from_id: Option<String>,
    pub to_id: Option<String>,
    pub attributes: Map<String, Value>,
    /// The table and row it came from, or the document and field.
    pub source: Value,
    /// `stated`, `searched, not found`, `not searched`, or `not asked` (a
    /// relation type no claim kind can state).
    pub status: String,
    pub by: Vec<usize>,
    /// (item, attribute, the value the item gives).
    pub differ: Vec<(usize, String, String)>,
    /// (item, the other end it names, by name): statements about the subject
    /// naming an end no table row pairs it with (`also_read`).
    pub also_read: Vec<(usize, String)>,
    pub searched_documents: u64,
    pub searched_read: u64,
    /// The token that cites this relation, when its pin can be reopened (a
    /// table relation: its table and row). The atlas reader cannot mint it,
    /// since a token is bound to the records store's digest; the host sets it
    /// (`ceek-enrich` `bundle_cache`) and the view prints it under the line.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cite: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct TensionLine {
    pub a: usize,
    pub b: usize,
    pub sub_question: Option<String>,
    pub confidence: f32,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct RelationLine {
    pub relation: String,
    pub relation_type: String,
    pub label: String,
    pub others: Vec<String>,
    /// A read relation may be denied or proposed. Its declared attributes
    /// must survive the view just as a table relation's attributes do.
    pub attributes: Map<String, Value>,
    /// Participant order is the declared direction, not the queried record
    /// followed by its neighbour. Keep ids even when an endpoint is no entity.
    pub from_id: Option<String>,
    pub to_id: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
pub struct Searched {
    pub documents: u64,
    pub read: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Bundle {
    pub subject: BundleSubject,
    pub items: Vec<BundleItem>,
    pub absent: Vec<String>,
    /// The documents naming the record and how many the build read, when
    /// RESOLVE counted them: the search an `absent` stands on.
    pub searched: Option<Searched>,
    pub coverage: Vec<CoverageLine>,
    pub tensions: Vec<TensionLine>,
    pub relations: Vec<RelationLine>,
}

/// The atoms, edges and declared ontology of an atlas directory.
pub fn read_atlas(
    atlas_dir: &Path,
) -> Result<(Vec<AtomEnvelope>, Vec<Edge>, Option<OntologyPolicies>), String> {
    #[derive(serde::Deserialize)]
    struct AtomsFile {
        atoms: Vec<AtomEnvelope>,
    }
    #[derive(serde::Deserialize)]
    #[serde(untagged)]
    enum EdgesFile {
        Wrapped { edges: Vec<Edge> },
        Bare(Vec<Edge>),
    }
    let read = |name: &str| {
        std::fs::read(atlas_dir.join(name))
            .map_err(|e| format!("{}: {e}", atlas_dir.join(name).display()))
    };
    let atoms: AtomsFile =
        serde_json::from_slice(&read("atoms.json")?).map_err(|e| format!("atoms.json: {e}"))?;
    let edges = match serde_json::from_slice(&read("edges.json")?)
        .map_err(|e| format!("edges.json: {e}"))?
    {
        EdgesFile::Wrapped { edges } | EdgesFile::Bare(edges) => edges,
    };
    let policies = crate::raw::read_atlas_ontology(atlas_dir).map(|f| f.policies);
    Ok((atoms.atoms, edges, policies))
}

fn fold(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// A name's words, lowercased, punctuation dropped ("V. Ray," is `v`, `ray`).
fn name_words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// The one entity `words` name: its id, its name or an alias, or one of its
/// identity values (folded); failing all of those, the one whose name or
/// alias holds every word of `words` as a whole word. Several are refused
/// with their names.
pub fn find_subject<'a>(
    atoms: &'a [AtomEnvelope],
    policies: Option<&OntologyPolicies>,
    words: &str,
) -> Result<&'a Entity, String> {
    let want = fold(words);
    let index = policies.map(TypeIndex::from_policies);
    let entities = atoms.iter().filter_map(|a| match a {
        AtomEnvelope::Entity(e) => Some(e),
        _ => None,
    });
    let hits: Vec<&Entity> = entities
        .clone()
        .filter(|e| {
            e.id.as_str() == words
                || std::iter::once(&e.canonical_name)
                    .chain(&e.aliases)
                    .any(|n| fold(n) == want)
                || index.as_ref().is_some_and(|ix| {
                    ix.effective_identity(e.entity_type.as_str_repr())
                        .iter()
                        .filter_map(|k| e.attributes.get(k).and_then(Value::as_str))
                        .any(|v| fold(v) == want)
                })
        })
        .collect();
    // No record is named exactly that: one whose name or alias holds every
    // word asked, as whole words, is the one meant when it is the only one.
    // A case is asked for as "Herweg v. Ray" and named "Herweg Et Vir V. Ray,
    // Governor Of Iowa, Et Al." by its documents (court-graph-all
    // 2026-11-11); several such records are listed, never one chosen.
    let hits = if hits.is_empty() {
        let asked = name_words(words);
        entities
            .clone()
            .filter(|e| {
                !asked.is_empty()
                    && std::iter::once(&e.canonical_name)
                        .chain(&e.aliases)
                        .any(|n| {
                            let held = name_words(n);
                            asked.iter().all(|w| held.contains(w))
                        })
            })
            .collect()
    } else {
        hits
    };
    match hits.as_slice() {
        [one] => Ok(one),
        [] => Err(format!(
            "no record is named {words:?}, or has a name holding its words"
        )),
        many => Err(format!(
            "{} records are named {words:?}: {}",
            many.len(),
            many.iter()
                .map(|e| format!("{} ({})", e.canonical_name, e.id.as_str()))
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

/// The bundle about `subject` (an entity id).
pub fn bundle(
    atoms: &[AtomEnvelope],
    edges: &[Edge],
    policies: Option<&OntologyPolicies>,
    subject: &str,
) -> Result<Bundle, String> {
    let mut entities: HashMap<&str, &Entity> = HashMap::new();
    let mut claims: Vec<&Claim> = Vec::new();
    let mut relations: Vec<&Relation> = Vec::new();
    for a in atoms {
        match a {
            AtomEnvelope::Entity(e) => {
                entities.insert(e.id.as_str(), e);
            }
            AtomEnvelope::Claim(c) => claims.push(c),
            AtomEnvelope::Relation(r) => relations.push(r),
            _ => {}
        }
    }
    let me = *entities
        .get(subject)
        .ok_or_else(|| format!("no entity {subject:?} in the atlas"))?;
    let name_of = |id: &str| {
        entities
            .get(id)
            .map(|e| e.canonical_name.clone())
            .unwrap_or_else(|| id.to_string())
    };
    let claim_by_id: HashMap<&str, &Claim> = claims.iter().map(|c| (c.id.as_str(), *c)).collect();

    // Statements about the record or naming it by a declared reference. A
    // read relation is about its `from`, so the old subject-only walk hid it
    // from its `to` record (llama-natural-v3 read fixes only as relations).
    let index = policies.map(TypeIndex::from_policies);
    let order: Vec<String> = policies
        .map(|p| {
            p.shape
                .types
                .iter()
                .filter(|t| t.read_subject().is_some())
                .map(|t| t.name.clone())
                .collect()
        })
        .unwrap_or_default();
    let rank = |k: Option<&str>| {
        k.and_then(|k| order.iter().position(|o| o == k))
            .unwrap_or(order.len())
    };
    let mut about: Vec<&Claim> = claims
        .iter()
        .copied()
        .filter(|c| {
            if c.subject.as_ref().is_some_and(|s| s.as_str() == subject) {
                return true;
            }
            let (Some(p), Some(ix), Some(kind)) =
                (policies, index.as_ref(), c.claim_kind.as_deref())
            else {
                return false;
            };
            p.shape
                .types
                .iter()
                .filter(|t| t.name == kind || ix.is_a(kind, &t.name))
                .any(|t| {
                    t.attributes
                        .iter()
                        .cloned()
                        .chain(t.implied_fields())
                        .any(|a| {
                            matches!(a.family, AttrFamily::Ref { .. })
                                && c.attributes.get(&a.name).and_then(Value::as_str)
                                    == Some(subject)
                        })
                })
        })
        .collect();
    about.sort_by_key(|c| (rank(c.claim_kind.as_deref()), c.id.as_str().to_string()));

    // A claim's own fields: what its kind (or a kind it specializes)
    // declares. Without a declaration, every attribute but the engine's own
    // (`__…`) and the document stamp; with one, a field stamped from the
    // document's metadata (`change.document`) is the document's, not the
    // claim's, and is not shown as one.
    let identity_of = |e: &Entity| -> Map<String, Value> {
        index
            .as_ref()
            .map(|ix| {
                ix.effective_identity(e.entity_type.as_str_repr())
                    .iter()
                    .filter_map(|key| {
                        e.attributes
                            .get(key)
                            .map(|value| (key.clone(), value.clone()))
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    let declared = |kind: Option<&str>| -> Option<BTreeSet<String>> {
        let (p, ix, kind) = (policies?, index.as_ref()?, kind?);
        Some(
            p.shape
                .types
                .iter()
                .filter(|t| t.name == kind || ix.is_a(kind, &t.name))
                .flat_map(|t| {
                    t.attributes
                        .iter()
                        .map(|a| a.name.clone())
                        .chain(t.implied_fields().into_iter().map(|a| a.name))
                })
                .collect(),
        )
    };
    let mut items: Vec<BundleItem> = Vec::new();
    let mut number: HashMap<String, usize> = HashMap::new();
    let mut add = |c: &Claim, items: &mut Vec<BundleItem>| -> usize {
        if let Some(n) = number.get(c.id.as_str()) {
            return *n;
        }
        let n = items.len() + 1;
        number.insert(c.id.as_str().to_string(), n);
        let own = declared(c.claim_kind.as_deref());
        let fields: Map<String, Value> = c
            .attributes
            .iter()
            .filter(|(k, _)| !k.starts_with("__") && k.as_str() != "document_id")
            .filter(|(k, _)| own.as_ref().is_none_or(|o| o.contains(k.as_str())))
            .map(|(k, v)| {
                let shown = match v.as_str().and_then(|id| entities.get(id)) {
                    Some(e) => serde_json::json!({ "id": e.id.as_str(), "name": e.canonical_name,
                        "type": e.entity_type.as_str_repr(), "identity": identity_of(e) }),
                    None => v.clone(),
                };
                (k.clone(), shown)
            })
            .collect();
        let document = c
            .attributes
            .get("document_id")
            .or_else(|| c.attributes.get(SOURCE_DOCUMENT))
            .and_then(Value::as_str)
            .map(String::from)
            .or_else(|| c.evidence.iter().find_map(|e| e.source_doc_id.clone()));
        let voice = c
            .attributed_to
            .as_ref()
            .map(|id| name_of(id.as_str()))
            .or_else(|| {
                c.attributes
                    .get(SAID_BY)
                    .and_then(Value::as_str)
                    .map(|w| format!("[{w}]"))
            });
        items.push(BundleItem {
            n,
            claim: c.id.as_str().to_string(),
            kind: c.claim_kind.clone(),
            content: c.content.clone(),
            quote: c
                .quotable_excerpt
                .clone()
                .or_else(|| c.evidence.iter().find_map(|e| e.passage_preview.clone())),
            document,
            evidence: c.evidence.clone(),
            voice,
            read_by: c
                .attributes
                .get(READ_BY_RULE)
                .and_then(Value::as_str)
                .map(|r| format!("rule:{r}"))
                .or_else(|| {
                    c.attributes
                        .get(READ_BY_PAIR)
                        .and_then(|p| p.get("reader"))
                        .and_then(Value::as_str)
                        .map(|m| format!("pair:{m}"))
                })
                .unwrap_or_else(|| "model".into()),
            fields,
            about: c
                .subject
                .as_ref()
                .filter(|s| s.as_str() != subject)
                .map(|s| name_of(s.as_str())),
            about_record: c
                .subject
                .as_ref()
                .filter(|s| s.as_str() != subject)
                .and_then(|s| entities.get(s.as_str()))
                .map(|e| BundleSubject {
                    id: e.id.as_str().to_string(),
                    name: e.canonical_name.clone(),
                    r#type: e.entity_type.as_str_repr().to_string(),
                    attributes: identity_of(e),
                }),
            read_times: c.attributes.get(READ_TIMES).and_then(Value::as_u64),
        });
        n
    };
    for c in &about {
        add(c, &mut items);
    }

    // Kinds declared about the subject's type that no claim states.
    let mut absent = Vec::new();
    if let (Some(p), Some(index)) = (policies, index.as_ref()) {
        let ty = me.entity_type.as_str_repr();
        let stated: BTreeSet<&str> = about
            .iter()
            .filter_map(|c| c.claim_kind.as_deref())
            .collect();
        for t in p.shape.types.iter().filter(|t| t.kind == TypeKind::Claim) {
            let Some(s) = t.subject.as_deref() else {
                continue;
            };
            if (s == ty || index.is_a(ty, s)) && !stated.contains(t.name.as_str()) {
                absent.push(t.name.clone());
            }
        }
    }

    // Table and field relations naming the subject, with what the read says
    // of them.
    let mut coverage = Vec::new();
    let mut other_relations = Vec::new();
    for r in relations
        .iter()
        .filter(|r| r.participants.iter().any(|p| p.as_str() == subject))
    {
        let others: Vec<String> = r
            .participants
            .iter()
            .filter(|p| p.as_str() != subject)
            .map(|p| name_of(p.as_str()))
            .collect();
        let attributes: Map<String, Value> = r
            .attributes
            .iter()
            .filter(|(k, _)| !k.starts_with("__"))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let Some(source) = r
            .attributes
            .get(TABLE_SOURCE)
            .or_else(|| r.attributes.get(FIELD_SOURCE))
        else {
            other_relations.push(RelationLine {
                relation: r.id.as_str().to_string(),
                relation_type: r.relation_type.as_str_repr().to_string(),
                label: r.label.clone(),
                others,
                attributes,
                from_id: r.participants.first().map(|p| p.as_str().to_string()),
                to_id: r.participants.get(1).map(|p| p.as_str().to_string()),
            });
            continue;
        };
        let att = r.attributes.get(ATTESTATION);
        let mut by = Vec::new();
        for id in att
            .and_then(|a| a.get("by"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            if let Some(c) = claim_by_id.get(id) {
                by.push(add(c, &mut items));
            }
        }
        let mut differ = Vec::new();
        for (attr, list) in att
            .and_then(|a| a.get("differ"))
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
        {
            for d in list.as_array().into_iter().flatten() {
                if let (Some(c), Some(v)) = (
                    d.get("claim")
                        .and_then(Value::as_str)
                        .and_then(|id| claim_by_id.get(id)),
                    d.get("value").and_then(Value::as_str),
                ) {
                    differ.push((add(c, &mut items), attr.clone(), v.to_string()));
                }
            }
        }
        let mut also_read = Vec::new();
        for d in att
            .and_then(|a| a.get("also_read"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let (Some(c), Some(other)) = (
                d.get("claim")
                    .and_then(Value::as_str)
                    .and_then(|id| claim_by_id.get(id)),
                d.get("names").and_then(Value::as_str),
            ) {
                also_read.push((add(c, &mut items), name_of(other)));
            }
        }
        let searched = att.and_then(|a| a.get("searched"));
        let count = |k: &str| {
            searched
                .and_then(|s| s.get(k))
                .and_then(Value::as_u64)
                .unwrap_or(0)
        };
        let (documents, read) = (count("documents"), count("read"));
        let status = match att.and_then(|a| a.get("status")).and_then(Value::as_str) {
            None => "not asked".to_string(),
            Some("stated") => "stated".to_string(),
            Some(_) if documents > 0 && read == documents => "searched, not found".to_string(),
            Some(_) => "not searched".to_string(),
        };
        coverage.push(CoverageLine {
            relation: r.id.as_str().to_string(),
            relation_type: r.relation_type.as_str_repr().to_string(),
            other: others.join(", "),
            other_records: r
                .participants
                .iter()
                .filter(|p| p.as_str() != subject)
                .filter_map(|p| entities.get(p.as_str()))
                .map(|e| BundleSubject {
                    id: e.id.as_str().to_string(),
                    name: e.canonical_name.clone(),
                    r#type: e.entity_type.as_str_repr().to_string(),
                    attributes: identity_of(e),
                })
                .collect(),
            from_id: r.participants.first().map(|p| p.as_str().to_string()),
            to_id: r.participants.get(1).map(|p| p.as_str().to_string()),
            attributes,
            source: source.clone(),
            status,
            by,
            differ,
            also_read,
            searched_documents: documents,
            searched_read: read,
            cite: None,
        });
    }

    // Tensions with a claim about the subject at one end.
    let mut tensions = Vec::new();
    let mine: BTreeSet<&str> = about.iter().map(|c| c.id.as_str()).collect();
    for e in edges.iter().filter(|e| e.edge_type == EdgeType::Tension) {
        if !mine.contains(e.source.as_str()) && !mine.contains(e.target.as_str()) {
            continue;
        }
        let (Some(a), Some(b)) = (
            claim_by_id.get(e.source.as_str()),
            claim_by_id.get(e.target.as_str()),
        ) else {
            continue;
        };
        tensions.push(TensionLine {
            a: add(a, &mut items),
            b: add(b, &mut items),
            sub_question: e.sub_question.clone(),
            confidence: e.confidence,
        });
    }

    Ok(Bundle {
        subject: BundleSubject {
            id: me.id.as_str().to_string(),
            name: me.canonical_name.clone(),
            r#type: me.entity_type.as_str_repr().to_string(),
            attributes: me
                .attributes
                .iter()
                .filter(|(k, _)| !k.starts_with("__"))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        },
        items,
        absent,
        searched: me.attributes.get(READ_COVERAGE).and_then(|v| {
            Some(Searched {
                documents: v.get("documents")?.as_u64()?,
                read: v.get("read")?.as_u64()?,
            })
        }),
        coverage,
        tensions,
        relations: other_relations,
    })
}

impl Bundle {
    /// The items that reached this record through a reference (`about` another
    /// record), grouped by kind and by each text field's value, each group
    /// naming its records once with every item that gives it: "vote
    /// stance=dissent: 3 records: Nowak v. United States [E4][E9]; ...".
    ///
    /// Why: an aggregation question ("in which cases did Justice X dissent?")
    /// is a count over these items, and a reader shown 40 items one by one
    /// can leave out cases it was shown. The grouping is the graph's to do; it
    /// adds no fact, only the tally of the items above, each still cited.
    fn render_index(&self, out: &mut String) {
        // (kind, field, value) -> records in first-seen order, each with its items
        let mut groups: BTreeMap<(String, String, String), Vec<(&str, Vec<usize>)>> =
            BTreeMap::new();
        for it in &self.items {
            let Some(about) = it.about.as_deref() else {
                continue;
            };
            for (field, v) in &it.fields {
                let Some(value) = v.as_str() else { continue };
                let key = (
                    it.kind.clone().unwrap_or_else(|| "(no kind)".into()),
                    field.clone(),
                    value.to_string(),
                );
                let records = groups.entry(key).or_default();
                match records.iter_mut().find(|(r, _)| *r == about) {
                    Some((_, ns)) => ns.push(it.n),
                    None => records.push((about, vec![it.n])),
                }
            }
        }
        if groups.is_empty() {
            return;
        }
        let _ = writeln!(
            out,
            "\nIndex (the items above that are about other records, by kind and value):"
        );
        for ((kind, field, value), records) in &groups {
            let listed: Vec<String> = records
                .iter()
                .map(|(r, ns)| {
                    format!(
                        "{r} {}",
                        ns.iter().map(|n| format!("[E{n}]")).collect::<String>()
                    )
                })
                .collect();
            let _ = writeln!(
                out,
                "  {kind} {field}={value}: {} record{}: {}",
                records.len(),
                if records.len() == 1 { "" } else { "s" },
                listed.join("; ")
            );
        }
    }

    /// The bundle as text, each item cited `[E<n>]`: what a person reads, and
    /// what a model answering from the graph is shown.
    pub fn render(&self) -> String {
        let mut out = String::new();
        let s = &self.subject;
        let _ = writeln!(out, "Record: {} ({}, {})", s.name, s.r#type, s.id);
        let mut by_kind: BTreeMap<usize, Vec<&BundleItem>> = BTreeMap::new();
        let mut kinds: Vec<Option<&str>> = Vec::new();
        for it in &self.items {
            let k = it.kind.as_deref();
            let i = kinds.iter().position(|x| *x == k).unwrap_or_else(|| {
                kinds.push(k);
                kinds.len() - 1
            });
            by_kind.entry(i).or_default().push(it);
        }
        for (i, list) in by_kind {
            let _ = writeln!(out, "\n{}:", kinds[i].unwrap_or("(no kind)"));
            for it in list {
                let mut meta = Vec::new();
                if let Some(d) = &it.document {
                    meta.push(format!("in {d}"));
                }
                if let Some(v) = &it.voice {
                    meta.push(format!("voice {v}"));
                }
                meta.push(format!("read by {}", it.read_by));
                if let Some(t) = it.read_times {
                    meta.push(format!("stated {t} times in one read"));
                }
                if let Some(a) = &it.about {
                    meta.push(format!("about {a}"));
                }
                let fields: Vec<String> = it
                    .fields
                    .iter()
                    .map(|(k, v)| {
                        let v = v
                            .get("name")
                            .and_then(Value::as_str)
                            .map(String::from)
                            .or_else(|| v.as_str().map(String::from))
                            .unwrap_or_else(|| v.to_string());
                        format!("{k}={v}")
                    })
                    .collect();
                // A quote identical to the item's text is not printed twice:
                // on wg-base 3,226 of 3,228 items' quotes are exactly their
                // text, and the second copy was 25% of Key v. Doyle's view
                // (31,652 -> 23,640 bytes) and 8% of all records' views
                // (2026-11-17; a justice's view is mostly its read scope).
                // The line still says the quote is that text, and where it
                // was read; the JSON keeps both.
                let content = it.content.replace('\n', " ");
                let quote = it.quote.as_deref().unwrap_or("").replace('\n', " ");
                let quoted = if it.quote.is_some() && quote == content {
                    format!("(quote: the text above; {})", meta.join("; "))
                } else {
                    format!("\"{quote}\" ({})", meta.join("; "))
                };
                let _ = writeln!(
                    out,
                    "  [E{}] {}{}\n        {quoted}",
                    it.n,
                    content,
                    if fields.is_empty() {
                        String::new()
                    } else {
                        format!(" {{{}}}", fields.join(", "))
                    },
                );
            }
        }
        self.render_index(&mut out);
        if !self.absent.is_empty() {
            let _ = writeln!(
                out,
                "\nNo statement read of kind: {}",
                self.absent.join(", ")
            );
            let _ = writeln!(out, "  Schema-kind diagnostic only, not a fact-absence finding; related statements can use another kind.");
            if let Some(s) = self.searched {
                let _ = writeln!(
                    out,
                    "  Searched: {} document(s) name this record; a reader judged {} of them.",
                    s.documents, s.read
                );
            }
        }
        if !self.coverage.is_empty() {
            let mut tally: BTreeMap<(&str, &str), usize> = BTreeMap::new();
            for c in &self.coverage {
                *tally.entry((&c.relation_type, &c.status)).or_default() += 1;
            }
            let _ = writeln!(out, "\nRecords no model wrote, asked of the read:");
            for ((t, st), n) in &tally {
                let _ = writeln!(out, "  {t}: {n} {st}");
            }
            for c in &self.coverage {
                let attrs: Vec<String> = c
                    .attributes
                    .iter()
                    .map(|(k, v)| {
                        format!(
                            "{k}={}",
                            v.as_str()
                                .map(String::from)
                                .unwrap_or_else(|| v.to_string())
                        )
                    })
                    .collect();
                let mut line = format!(
                    "  {} {} ({}): {}",
                    c.relation_type,
                    c.other,
                    attrs.join(", "),
                    c.status
                );
                if !c.by.is_empty() {
                    let _ = write!(
                        line,
                        " by {}",
                        c.by.iter().map(|n| format!("[E{n}]")).collect::<String>()
                    );
                }
                for (n, a, v) in &c.differ {
                    let _ = write!(line, "; [E{n}] gives {a}={v}");
                }
                for (n, other) in &c.also_read {
                    let _ = write!(line, "; [E{n}] names {other} instead, in no table row");
                }
                if c.status != "stated" {
                    let _ = write!(
                        line,
                        " ({} document(s) name it, {} read)",
                        c.searched_documents, c.searched_read
                    );
                }
                let _ = writeln!(out, "{line}");
                if let Some(token) = &c.cite {
                    let at = match (c.source["file"].as_str(), c.source["rows"][0].as_u64()) {
                        (Some(file), Some(row)) => format!(" (table {file}, row {row})"),
                        _ => String::new(),
                    };
                    let _ = writeln!(out, "    cite {token}{at}");
                }
            }
        }
        if !self.tensions.is_empty() {
            let _ = writeln!(out, "\nTensions:");
            for t in &self.tensions {
                let _ = writeln!(
                    out,
                    "  [E{}] <-> [E{}]{}",
                    t.a,
                    t.b,
                    t.sub_question
                        .as_deref()
                        .map(|q| format!(": {q}"))
                        .unwrap_or_default()
                );
            }
        }
        if !self.relations.is_empty() {
            let _ = writeln!(out, "\nOther relations:");
            for r in &self.relations {
                let fields = r
                    .attributes
                    .iter()
                    .map(|(k, v)| format!("{k}={v}"))
                    .collect::<Vec<_>>();
                let _ = writeln!(
                    out,
                    "  {} ({}): {}{}",
                    r.label,
                    r.relation_type,
                    r.others.join(", "),
                    if fields.is_empty() {
                        String::new()
                    } else {
                        format!(" {{{}}}", fields.join(", "))
                    }
                );
            }
        }
        out
    }
}

#[cfg(test)]
#[path = "bundle_tests.rs"]
mod tests;
