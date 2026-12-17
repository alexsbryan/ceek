// SPDX-License-Identifier: AGPL-3.0-or-later
//! Relations stated by a document's own fields, no model call
//! (`source = { metadata = ["<field>"], from_field | to_field, ... }`,
//! [`FieldRelationDecl`]; `spec/ONTOLOGY.md` 4.13, an Addition approved
//! 2026-12-17).
//!
//! A pull request's record says which issues it closes, which files it
//! changes and who opened it. Each such statement is a relation whose
//! evidence is the record itself, so it is read from the document, not from a
//! table an adapter wrote from the same records. Each document the
//! `documents` filter keeps states one relation per value of its `metadata`
//! field; the document's `from_field` (or `to_field`) names the other end. The
//! relations land as a table's rows do ([`super::resolution_tables`]: exactly,
//! `makes` as there), and each cites its document with a pin of the claim
//! pin's form (its source id, text sha256 and record sha256) and the field and
//! value: a change to the record makes it "not the current source", as a
//! claim's is, and `verify` holds the field to the value.

use std::collections::BTreeMap;

use serde_json::{json, Map, Value};
use tracing::info;

use super::atoms::{Entity, Relation};
use super::edges::Edge;
use super::resolution_documents::{failure, SectionDocuments, SourceDocument};
use super::resolution_tables::{
    keys_of, land_relations, Ends, Stated, TableReport, TableTypeReport,
};
use crate::enrichment::ontology::{
    FieldRelationDecl, OntologyPolicies, SourceDecl, TypeIndex, TypeKind,
};
use crate::enrichment::pipeline::types::{PhaseFailure, PhaseFailureKind};

/// The attribute a field relation names its source by: the document and the
/// field (`{ "document", "field" }`).
pub const FIELD_SOURCE_ATTRIBUTE: &str = "__field_source";

/// A field's values as identity text: a list gives each member, a number its
/// digits, a string itself; an object or a null none.
fn values_of(v: &Value) -> Vec<String> {
    match v {
        Value::Array(items) => items.iter().flat_map(values_of).collect(),
        Value::String(s) if !s.trim().is_empty() => vec![s.clone()],
        Value::Number(n) => vec![n.to_string()],
        Value::Bool(b) => vec![b.to_string()],
        _ => Vec::new(),
    }
}

/// Whether `fields` holds one of each filter's values.
fn kept(filter: &BTreeMap<String, Vec<String>>, fields: &Map<String, Value>) -> bool {
    filter.iter().all(|(field, wanted)| {
        fields
            .get(field)
            .map(values_of)
            .is_some_and(|have| have.iter().any(|h| wanted.contains(h)))
    })
}

/// The pin of a relation `doc`'s `field` states with `value`: the claim pin's
/// binding (`super::resolution_rules::source_pin`), then the field and value.
fn field_pin(doc: &SourceDocument, field: &str, value: &str) -> Value {
    let record_sha256 = match doc.stored_record() {
        Some(record) => corpus_index::index::history::record_sha256_of(record),
        None => corpus_index::index::history::record_sha256(None),
    };
    let mut pin = Map::new();
    pin.insert(
        "document".into(),
        Value::String(doc.source_doc_id().unwrap_or(doc.key()).to_string()),
    );
    if let Some(ordinal) = doc.ordinal() {
        pin.insert("ordinal".into(), Value::from(ordinal));
    }
    if let Some(text) = doc.stored_text() {
        pin.insert(
            "text_sha256".into(),
            Value::String(kernel_types::Sha256Hash::of_str(text).to_hex()),
        );
    }
    pin.insert("record_sha256".into(), Value::String(record_sha256));
    pin.insert("field".into(), Value::String(field.to_string()));
    pin.insert("value".into(), Value::String(value.to_string()));
    Value::Object(pin)
}

/// The atoms a field source lands relations among.
pub struct FieldAtoms<'a> {
    pub entities: &'a mut Vec<Entity>,
    pub relations: &'a mut Vec<Relation>,
    pub edges: &'a mut Vec<Edge>,
    pub failures: &'a mut Vec<PhaseFailure>,
}

/// Every relation type with a field source, read from `documents` into the
/// atoms. Run after the table sources, so an endpoint may be a record a table
/// made. Inert when no type declares one. Refuses a declaration it cannot
/// land: a type that is not a relation, an endpoint type with no identity, a
/// source naming other than one field, or both ends or neither.
pub fn project_field_relations(
    policies: &OntologyPolicies,
    documents: Option<&SectionDocuments>,
    corpus_id: &str,
    atoms: FieldAtoms<'_>,
) -> Result<TableReport, String> {
    let mut report = TableReport::default();
    let declared: Vec<(&str, TypeKind, &FieldRelationDecl)> = policies
        .shape
        .types
        .iter()
        .filter_map(|t| match &t.source {
            Some(SourceDecl::Fields(src)) => Some((t.name.as_str(), t.kind, src)),
            _ => None,
        })
        .collect();
    if declared.is_empty() {
        return Ok(report);
    }
    let Some(documents) = documents else {
        return Err(
            "a relation is read from document fields, and the build loaded no documents".into(),
        );
    };
    let FieldAtoms {
        entities,
        relations,
        edges,
        failures,
    } = atoms;
    // Each document once, in manifest order.
    let mut seen = std::collections::HashSet::new();
    let docs: Vec<&SourceDocument> = documents
        .sections()
        .iter()
        .flat_map(|s| documents.documents_for_section(s))
        .filter(|d| seen.insert(d.key().to_string()))
        .collect();
    let index = TypeIndex::from_policies(policies);
    for (name, kind, src) in declared {
        if kind != TypeKind::Relation {
            return Err(format!(
                "ontology type `{name}` reads a relation from document fields (from_field or \
                 to_field), and is a {kind:?}, not a relation"
            ));
        }
        let decl = index
            .get(name)
            .ok_or_else(|| format!("ontology type `{name}` is not declared"))?;
        let (Some(from_ty), Some(to_ty)) = (decl.from.as_deref(), decl.to.as_deref()) else {
            return Err(format!(
                "relation `{name}` declares no `from` and `to` types"
            ));
        };
        let [far] = src.metadata.as_slice() else {
            return Err(format!(
                "relation `{name}`: its field source names {} fields in `metadata`; it reads one",
                src.metadata.len()
            ));
        };
        let (own, own_is_from) = match (src.from_field.as_deref(), src.to_field.as_deref()) {
            (Some(f), None) => (f, true),
            (None, Some(t)) => (t, false),
            _ => {
                return Err(format!(
                    "relation `{name}`: its field source names one of `from_field` and \
                     `to_field`, the end the document itself names"
                ))
            }
        };
        let why = format!("relation `{name}`'s fields");
        let from_keys = keys_of(&index, from_ty, &why)?;
        let to_keys = keys_of(&index, to_ty, &why)?;
        for m in &src.makes {
            let keys = match m.as_str() {
                "from" => &from_keys,
                "to" => &to_keys,
                other => {
                    return Err(format!(
                    "relation `{name}`: `makes` names {other:?}; its ends are \"from\" and \"to\""
                ))
                }
            };
            if keys.len() != 1 {
                return Err(format!(
                    "relation `{name}`: `makes = [{m:?}]` needs an endpoint type with one identity \
                     key; it has {keys:?}"
                ));
            }
        }
        let mut r = TableTypeReport {
            file: format!("the documents' `{far}` (by `{own}`)"),
            from_documents: true,
            ..Default::default()
        };
        let mut stated = Vec::new();
        for d in &docs {
            if !kept(&src.documents, &d.fields) {
                continue;
            }
            let theirs = d
                .fields
                .get(far.as_str())
                .map(values_of)
                .unwrap_or_default();
            if theirs.is_empty() {
                continue;
            }
            let id = d.source_doc_id().unwrap_or(d.key()).to_string();
            let mine = d.fields.get(own).map(values_of).unwrap_or_default();
            let [me] = mine.as_slice() else {
                r.incomplete += theirs.len();
                failures.push(failure(
                    format!("document:{id}"),
                    PhaseFailureKind::UnresolvedRelationParticipant,
                    format!(
                        "`{name}` in document {id}: its `{own}` holds {} values, not one; no \
                         relation made",
                        mine.len()
                    ),
                ));
                continue;
            };
            for v in theirs {
                r.rows += 1;
                let (from, to) = if own_is_from {
                    (me.clone(), v.clone())
                } else {
                    (v.clone(), me.clone())
                };
                let pin = field_pin(d, far, &v);
                let mut attributes: Map<String, Value> = src
                    .attributes
                    .iter()
                    .filter_map(|(attr, field)| {
                        let vals = values_of(d.fields.get(field)?);
                        (vals.len() == 1).then(|| (attr.clone(), Value::String(vals[0].clone())))
                    })
                    .collect();
                attributes.insert(
                    FIELD_SOURCE_ATTRIBUTE.into(),
                    json!({ "document": id, "field": far }),
                );
                attributes.insert(super::resolution_rules::PIN_ATTRIBUTE.into(), pin.clone());
                stated.push(Ok(Stated {
                    subject: format!("document:{id}"),
                    what: format!("`{name}` in document {id} (`{far}` = {v:?})"),
                    from,
                    to,
                    attributes,
                    pin,
                    at: format!("document:{id}"),
                }));
            }
        }
        let ends = Ends {
            index: &index,
            name,
            from_ty,
            to_ty,
            from_keys: &from_keys,
            to_keys: &to_keys,
            makes: &src.makes,
        };
        land_relations(
            &ends, stated, corpus_id, entities, relations, edges, failures, &mut r,
        );
        info!(
            ty = name,
            rows = r.rows,
            made = r.made,
            unmatched_from = r.unmatched_from,
            unmatched_to = r.unmatched_to,
            "atlas/resolution fields: read"
        );
        report.types.insert(name.to_string(), r);
    }
    Ok(report)
}
