// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/corpus-engine/src/enrichment/ontology/validate_layer.rs@4b029d3d0
//! `recipe validate`'s warnings about the ontology layer's default path
//! (campaign ontology-layer, order 2): a type RESOLVE decides with no claim
//! kind about it, which `enrich extract` refuses, what the document reader
//! leaves inert, and the retired reader keys. Split from `validate.rs` to keep
//! it under arch-gate's 800-line band.

use super::{OntologyPolicies, ReaderOverride, SourceDecl, TypeIndex, TypeKind};
use crate::enrichment::atlas::resolution_records::decides;
use crate::recipe::OntologyBlock;
use understanding_vocab::ontology::decl::PatternDecl;

pub(super) fn layer_warnings(
    block: &OntologyBlock,
    policies: &OntologyPolicies,
    errors: &mut Vec<String>,
    warnings: &mut Vec<String>,
) {
    let orphans = crate::enrichment::atlas::resolution_records::types_without_statements(policies);
    if !orphans.is_empty() {
        warnings.push(format!(
            "RESOLVE decides {} by its identity_criterion, but no claim kind names it as its \
             `subject`: `enrich extract` refuses to build this, since no statement of it would be \
             read. Declare a claim kind about it.",
            orphans
                .iter()
                .map(|t| format!("`{t}`"))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    let unread: Vec<String> = crate::enrichment::pipeline::document_read::unread_types(policies)
        .into_iter()
        .filter(|t| !orphans.contains(&t.name))
        .map(|t| format!("`{}` ({})", t.name, super::validate::kind_key(t.kind)))
        .collect();
    if !unread.is_empty() {
        warnings.push(format!(
            "the document reader reads statement kinds, the types they are about and every type \
             RESOLVE decides, so it makes no record of {}: no statement kind is about them, \
             RESOLVE decides none of them and no source supplies them.",
            unread.join(", ")
        ));
    }
    let inert = reader_inert(policies);
    if policies.reader.is_some() {
        errors.extend(inert.into_iter().map(|warning| {
            format!("the declared reader ignores a key this declaration sets: {warning}")
        }));
    } else {
        warnings.extend(inert);
    }
    for (key, instead) in crate::recipe_ontology::language::retired_keys(&block.body) {
        warnings.push(format!(
            "[enrichment.ontology] `{key}` is retired and ignored: {instead}. Remove the key."
        ));
    }
    for (t, key, instead) in crate::recipe_ontology::language::retired_type_keys(&block.body) {
        warnings.push(format!(
            "ontology type `{t}`: `{key}` is retired and ignored: {instead}. Remove the key."
        ));
    }
}

/// Which reader reads this declaration, as a note. The choice follows from
/// the declaration unless explicitly overridden (`OntologyPolicies::reads_documents`), and
/// which keys apply depends on it (`reader_inert`), so validate names it
/// before a build does. When the general extractor reads a declaration with
/// claim kinds, the note names the kinds that keep the document reader off.
/// Failing input, named: spike8's sep-debates recipe, whose author learned
/// which reader ran only from two warnings about keys it ignores (FRICTION
/// row 3).
pub(super) fn reader_note(policies: &OntologyPolicies) -> String {
    const SUBJECT: &str = "a source-free entity with an identity_criterion, or a metadata \
                           source with identity keys";
    if let Some(reader) = policies.reader {
        let name = match reader {
            ReaderOverride::Document => "document reader",
            ReaderOverride::General => "general extractor",
        };
        return format!(
            "reader: {name} (declared; overrides the derived choice) — {}",
            if policies.reads_documents() {
                format!("each document is read against the declared kinds ({SUBJECT})")
            } else {
                "sections are read by the general extractor".to_string()
            }
        );
    }
    if policies.reads_documents() {
        return format!(
            "reader: document reader — every claim kind has a force and a subject it can \
             resolve ({SUBJECT}), so each document is read against the declared kinds"
        );
    }
    let types = &policies.shape.types;
    let blocking: Vec<String> = types
        .iter()
        .filter(|t| t.kind == TypeKind::Claim && !t.is_document_reading_eligible(types))
        .map(|t| format!("`{}`", t.name))
        .collect();
    if blocking.is_empty() {
        return "reader: general extractor — no claim kind is declared".to_string();
    }
    format!(
        "reader: general extractor — claim kind(s) {} have no subject the document reader can \
         resolve ({SUBJECT})",
        blocking.join(", ")
    )
}

/// What a declaration the document reader reads also declares that the reader
/// leaves inert, one warning each, so a feature never drops out unsaid. Each
/// names its consumer's limit: argument reconstructions and attributing to a
/// voice are the general extractor's alone, a pattern walks relation atoms, which the reader
/// makes of a read relation statement only (`statement_atoms`), RESOLVE reads
/// a table source only of a type a row can name ([`table_unread`]), and RESOLVE
/// does not inherit a criterion through
/// `specializes` (`Criterion::of`). Failing input, named: the ten templates
/// against the reader (inventory 2026-10-15): research-notebook's arguments
/// and voices, due-diligence's pattern, product-support's `ticket`,
/// numismatics' `sceatta`.
///
/// A table source is read by RESOLVE (`resolution_tables`) for an entity type
/// whose identity attributes each name a column, and a relation type whose
/// `from` and `to` columns are named and whose endpoint types have an
/// identity; [`table_unread`] says why any other is not.
fn table_unread(
    t: &crate::enrichment::ontology::OntologyTypeDecl,
    src: &crate::enrichment::ontology::TableSourceDecl,
    index: &TypeIndex<'_>,
) -> Option<String> {
    match t.kind {
        TypeKind::Entity => {
            let keys = index.effective_identity(&t.name);
            if keys.is_empty() {
                return Some("the type declares no identity for a row to name".into());
            }
            if !src.makes.is_empty() {
                return Some(
                    "`makes` names a relation's ends; an entity table makes its records already"
                        .into(),
                );
            }
            let unmapped: Vec<&String> = keys
                .iter()
                .filter(|k| !src.attributes.contains_key(*k))
                .collect();
            (!unmapped.is_empty())
                .then(|| format!("its table maps no column to identity attribute(s) {unmapped:?}"))
        }
        TypeKind::Relation => {
            if src.from.is_none() || src.to.is_none() {
                return Some("its table names no `from` and `to` columns".into());
            }
            [t.from.as_deref(), t.to.as_deref()]
                .into_iter()
                .find_map(|end| match end {
                    None => Some("the relation declares no `from` and `to` types".to_string()),
                    Some(e) if index.effective_identity(e).is_empty() => Some(format!(
                        "its endpoint type `{e}` declares no identity for a row to name"
                    )),
                    Some(_) => None,
                })
                .or_else(|| {
                    src.makes.iter().find_map(|m| {
                        let end = match m.as_str() {
                            "from" => t.from.as_deref(),
                            "to" => t.to.as_deref(),
                            other => {
                                return Some(format!(
                                    "`makes` names {other:?}; a relation's ends are \"from\" and \"to\""
                                ))
                            }
                        }?;
                        (index.effective_identity(end).len() != 1).then(|| {
                            format!(
                                "`makes = [{m:?}]` needs its endpoint type `{end}` to have one \
                                 identity key"
                            )
                        })
                    })
                })
        }
        other => Some(format!(
            "a table gives records to entity and relation types only, not to a {other:?} type"
        )),
    }
}

fn reader_inert(policies: &OntologyPolicies) -> Vec<String> {
    if !policies.reads_documents() {
        return Vec::new();
    }
    let index = TypeIndex::from_policies(policies);
    let types = &policies.shape.types;
    let mut out = Vec::new();
    let derivation = &policies.derivation;
    if derivation.arguments {
        out.push(
            "`derive.arguments` reconstructs arguments from the general extractor's output only; \
             the document reader reads this declaration, so it gets none."
                .to_string(),
        );
    }
    for p in &derivation.patterns {
        let (name, edges) = pattern_edges(p);
        let unread: Vec<&str> = edges
            .into_iter()
            .filter(|e| {
                !types.iter().any(|t| {
                    t.name == *e && t.kind == TypeKind::Relation && t.is_read_statement(types)
                })
            })
            .collect();
        if !unread.is_empty() {
            out.push(format!(
                "pattern `{name}` walks {}, which the document reader makes no relation atom of: \
                 it makes one of a read relation statement only, so the pattern finds none there.",
                unread
                    .iter()
                    .map(|e| format!("`{e}`"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
    }
    let voices = &policies.assertion.voices;
    // `self` is not listed: the door reads it for any reader, to know the
    // text's own voice when a query writer names it as not expressed
    // (ceek-enrich `ontology_query::own_voice_expressed`). `attributed_to`
    // names the types a voice is a record of: the document reader attributes
    // a statement read in its document's own voice to the document's author
    // (`change.document.author`) among them (`resolution_voices`), and a
    // query asks who says a statement through `<kind>.said_by` when there is
    // one (`TypeIndex::voice_type`).
    if !voices.attributed_to.is_empty() {
        let entity = |n: &str| {
            types
                .iter()
                .any(|t| t.name == n && t.kind == TypeKind::Entity)
        };
        let undeclared: Vec<&str> = voices
            .attributed_to
            .iter()
            .map(String::as_str)
            .filter(|n| !entity(n))
            .collect();
        let declared = voices.attributed_to.len() - undeclared.len();
        if !undeclared.is_empty() {
            out.push(format!(
                "`voices` (attributed_to) names {}, no declared entity type: the document reader \
                 attributes a statement only to a record of a declared type.",
                undeclared
                    .iter()
                    .map(|n| format!("`{n}`"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        let author = policies
            .change
            .document
            .as_ref()
            .and_then(|d| d.author.as_deref())
            .is_some();
        if declared > 0 && !author {
            out.push(
                "`voices` (attributed_to) without `change.document.author`: the document reader \
                 attributes only the voices statements name (`said_by`), not a document's own."
                    .into(),
            );
        }
        if declared > 1 {
            out.push(format!(
                "`voices` (attributed_to) names {declared} declared types; `<kind>.said_by` needs \
                 one, so a query cannot ask who says a statement."
            ));
        }
    }
    for t in types {
        if let (Some(SourceDecl::Table(src)), false) = (&t.source, t.is_read_statement(types)) {
            if let Some(why) = table_unread(t, src, &index) {
                out.push(format!(
                    "ontology type `{}` declares a table source, but {why}; the document reader \
                     does not read it from text, so it gets no records.",
                    t.name
                ));
            }
        }
        let unsourced = matches!(t.kind, TypeKind::Entity | TypeKind::Event)
            && t.source.is_none()
            && t.identity_criterion.is_none();
        if let Some(parent) = types.iter().find(|p| {
            unsourced
                && p.name != t.name
                && index.is_a(&t.name, &p.name)
                && decides(&index, &p.name)
        }) {
            out.push(format!(
                "ontology type `{}` specializes `{}` but declares no identity_criterion of its \
                 own, and RESOLVE inherits none: the document reader reads its particulars as \
                 `{}` records and makes no `{}` record.",
                t.name, parent.name, parent.name, t.name
            ));
        }
    }
    out
}

/// A pattern's name and the edge types it walks. `custom_sql` walks none the
/// declaration names (`recipe validate` already says it does not run).
fn pattern_edges(p: &PatternDecl) -> (&str, Vec<&str>) {
    match p {
        PatternDecl::CircularFlow {
            name, edge_types, ..
        } => (name, edge_types.iter().map(String::as_str).collect()),
        PatternDecl::RoleOverlap {
            name, entity_roles, ..
        } => (
            name,
            entity_roles
                .values()
                .filter_map(|r| r.split('.').next())
                .collect(),
        ),
        PatternDecl::Threshold {
            name, edge_type, ..
        } => (name, vec![edge_type.as_str()]),
        PatternDecl::CustomSql { name, .. } => (name, Vec::new()),
    }
}

#[cfg(test)]
#[path = "validate_layer_tests.rs"]
mod tests;
