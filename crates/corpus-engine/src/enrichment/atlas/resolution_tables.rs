// SPDX-License-Identifier: AGPL-3.0-or-later
//! Records from a table the recipe names, no model call
//! (`source = { file = …, from, to, attributes }`, [`TableSourceDecl`]).
//!
//! A table is a source no model wrote: a registry, a roster, a database's
//! rows. Each row of an entity type's table fills the record with that
//! identity value, or makes it; each row of a relation type's table is one
//! relation whose `from` and `to` columns hold its endpoints' identity values,
//! landed on the records RESOLVE holds of the declared endpoint types by
//! value, exactly (`exact_identity_value`: a key's punctuation and case are
//! part of it; a model's reading is matched folded elsewhere). A row whose
//! endpoint names no record, or several, makes no relation: the absence is
//! recorded (`UnresolvedRelationParticipant`) and counted, never filled,
//! unless the table declares that end in `makes` (`spec/ONTOLOGY.md` 4.9):
//! then a row naming no record makes it, named by the table only
//! ([`TABLE_NAMED_ATTRIBUTE`]), and counted apart.
//!
//! Every record a row makes or fills cites the row: the file as declared,
//! the SHA-256 of its bytes when read, and the row's number
//! ([`TABLE_SOURCE_ATTRIBUTE`]). A table that cannot be read refuses the
//! step, naming it, as a metadata source that cannot project does.
//!
//! Failing input, named: court-graph-all (2026-11-10). The recipe declared
//! SCDB's votes as `sat` (person → case, with `stance`), and `validate` said
//! "declares a table source, which no stage reads yet": the database stood
//! beside the graph only in a script's join (`view_atlas.py --scdb`).

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use tracing::{debug, info};

use super::atoms::{
    AtomId, ChunkRef, Entity, Relation, SectionRange, SignalKind, SignalProvenance,
};
use super::edges::{Edge, EdgeId, EdgeProvenance, EdgeType};
use super::resolution::fold;
use super::resolution::trajectories::next_edge_index;
use super::resolution_documents::failure;
use super::resolution_sources::key_name;
use crate::enrichment::ontology::{
    OntologyPolicies, SourceDecl, TableSourceDecl, TypeIndex, TypeKind, DOCUMENT_COUNT_ATTR,
};
use crate::enrichment::pipeline::atlas::{EnrichmentDepth, EntityType, RelationType};
use crate::enrichment::pipeline::types::{PhaseFailure, PhaseFailureKind};
use crate::enrichment::reconciliation::identity_signals::exact_identity_value;

/// The attribute every record a table row made or filled carries:
/// `{ "file", "sha256", "rows": [n, …] }` (rows counted from 1, the header
/// not counted). A relation is one row; an entity, every row that named it.
pub const TABLE_SOURCE_ATTRIBUTE: &str = "__table_source";

/// The attribute a record made by a relation table's `makes` end carries:
/// the pin of the first row that named it (`table`, `path`, `table_sha256`,
/// `row`, `row_sha256`, as a table relation's pin). Such a record is named by
/// the table only: no document holds it, so no text claim is about it
/// (`spec/ONTOLOGY.md` 4.9).
pub const TABLE_NAMED_ATTRIBUTE: &str = "__table_named";

/// Whether a table relation's pin (`{table, path, table_sha256, row}`) still
/// holds: the file at `path` hashes to `table_sha256` and has that row. `Err`
/// says which part does not, in words a reader can check. A pin that is not a
/// table pin is `Err` too.
pub fn table_pin_holds(pin: &Value) -> Result<(), String> {
    let path = pin_path(pin)?;
    table_pin_holds_in(pin, &TableNow::read(path)?)
}

/// [`table_pin_holds`] against a table already read: one read serves every
/// pin into it. Read per pin, a check over a graph's table relations reread
/// the whole file each time: 48,575 relations over a 3 MB table did not end
/// in 7 minutes (`invalidated`, llama.cpp, 2026-11-28).
pub fn table_pin_holds_in(pin: &Value, now: &TableNow) -> Result<(), String> {
    let (Some(path), Some(sha), Some(row)) = (
        pin["path"].as_str(),
        pin["table_sha256"].as_str(),
        pin["row"].as_u64(),
    ) else {
        return Err("not a table pin: it names no path, table_sha256 and row".into());
    };
    if now.sha256 != sha {
        return Err(format!(
            "the table at {path} changed: it hashes to {}, the pin to {sha}",
            now.sha256
        ));
    }
    if row == 0 || row as usize > now.rows.len() {
        return Err(format!(
            "{path} has {} row(s); the pin names row {row}",
            now.rows.len()
        ));
    }
    Ok(())
}

/// Whether the row a table relation was made from still stands in its table:
/// the pin holds ([`table_pin_holds_in`]), or the table changed and still holds
/// a row with the pinned row's content (`row_sha256`, [`row_sha256`]), at any
/// place. This is the table's counterpart of a claim whose quote still stands
/// in its changed document: a table that gained rows leaves the relations of
/// its other rows standing, and only a row edited or gone falls. A pin from
/// before `row_sha256` was recorded can only be judged by the table's bytes.
pub fn table_row_stands(pin: &Value, now: &TableNow) -> Result<(), String> {
    let strict = table_pin_holds_in(pin, now);
    if strict.is_ok() {
        return strict;
    }
    match pin["row_sha256"].as_str() {
        Some(row) if now.row_hashes.contains(row) => Ok(()),
        Some(_) => Err(format!(
            "{}: no row now holds the pinned row's content",
            now.path
        )),
        None => strict,
    }
}

fn pin_path(pin: &Value) -> Result<&str, String> {
    pin["path"]
        .as_str()
        .ok_or_else(|| "not a table pin: it names no path, table_sha256 and row".into())
}

/// A table as it is now: its bytes' sha256, its rows, and each row's
/// [`row_sha256`].
#[derive(Debug, Clone)]
pub struct TableNow {
    pub path: String,
    pub sha256: String,
    pub rows: Vec<crate::records::TextRow>,
    pub row_hashes: std::collections::HashSet<String>,
}

impl TableNow {
    pub fn read(path: &str) -> Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("the table is not at {path}: {e}"))?;
        let rows = crate::records::rows_of(Path::new(path)).map_err(|e| format!("{path}: {e}"))?;
        let row_hashes = rows.iter().map(row_sha256).collect();
        Ok(Self {
            path: path.to_string(),
            sha256: format!("{:x}", Sha256::digest(&bytes)),
            rows,
            row_hashes,
        })
    }
}

/// A cache of [`TableNow`] by path, for checks over many pins.
#[derive(Default)]
pub struct TablesNow(HashMap<String, Result<TableNow, String>>);

impl TablesNow {
    pub fn get(&mut self, pin: &Value) -> Result<&TableNow, String> {
        self.get_at(pin, None)
    }

    /// The table a pin names, read at `at` (where the corpus reads it now)
    /// when given, else at the pin's own path.
    pub fn get_at(&mut self, pin: &Value, at: Option<&str>) -> Result<&TableNow, String> {
        let path = match at {
            Some(p) => p.to_string(),
            None => pin_path(pin)?.to_string(),
        };
        self.0
            .entry(path.clone())
            .or_insert_with(|| TableNow::read(&path))
            .as_ref()
            .map_err(Clone::clone)
    }
}

/// A row's content digest: the sha256 of its columns and values as canonical
/// JSON (columns sorted, empty values left out, as `rows_of` reads them), so
/// the same row hashes the same wherever it stands in the file.
pub fn row_sha256(row: &crate::records::TextRow) -> String {
    let text = serde_json::to_string(row).expect("a map of strings serialises");
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

/// `SignalProvenance::extractor_id` of an entity a table made.
pub const TABLE_EXTRACTOR_ID: &str = "table_source";

/// What one table did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TableTypeReport {
    /// The file as declared, and where it was read.
    pub file: String,
    pub path: String,
    pub sha256: String,
    pub rows: usize,
    /// Entities made, or relations made.
    pub made: usize,
    /// Entities an earlier stage held that a row filled.
    pub filled: usize,
    /// Rows with no identity value (entity), or no value in an endpoint
    /// column (relation).
    pub incomplete: usize,
    /// Relation rows whose `from` / `to` value names no record of its type.
    pub unmatched_from: usize,
    pub unmatched_to: usize,
    /// Records a `makes` end made, named by the table only.
    pub named: usize,
    /// Relation rows whose endpoint value names several records.
    pub ambiguous: usize,
    /// Entity attribute values a row gave that differ from one already held;
    /// the held one stays (first wins), the other is counted.
    pub conflicts: usize,
    /// Read from documents' own fields (§4.13), not a table file.
    pub from_documents: bool,
}

/// Every table read, by type.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TableReport {
    pub types: BTreeMap<String, TableTypeReport>,
}

impl TableReport {
    /// One line per table for the resolve step's output.
    pub fn summary_lines(&self) -> Vec<String> {
        self.types
            .iter()
            .map(|(t, r)| {
                // A table file is named with its bytes' digest; documents'
                // fields have none, each relation pinning its own record.
                let (kind, digest, by) = if r.from_documents {
                    ("fields", String::new(), "the documents")
                } else {
                    (
                        "table",
                        format!(" (sha256 {})", &r.sha256[..r.sha256.len().min(12)]),
                        "the table",
                    )
                };
                let named = if r.named > 0 {
                    format!(", {} named by {by} only", r.named)
                } else {
                    String::new()
                };
                format!(
                    "{kind} {t} ← {}{digest}: {} row(s); {} made, {} filled; {} incomplete, \
                     {} unmatched from, {} unmatched to, {} ambiguous, {} conflicting value(s){named}",
                    r.file,
                    r.rows,
                    r.made,
                    r.filled,
                    r.incomplete,
                    r.unmatched_from,
                    r.unmatched_to,
                    r.ambiguous,
                    r.conflicts
                )
            })
            .collect()
    }
}

/// The atoms a table stage adds to.
pub struct TableAtoms<'a> {
    pub entities: &'a mut Vec<Entity>,
    pub relations: &'a mut Vec<Relation>,
    pub edges: &'a mut Vec<Edge>,
    pub failures: &'a mut Vec<PhaseFailure>,
}

/// Where a declared file is: `~/` is the home directory, an absolute path is
/// itself, and a relative one is under `base` (the corpus source's directory).
pub fn table_path(file: &str, base: Option<&Path>) -> Result<PathBuf, String> {
    let p = match (file.strip_prefix("~/"), std::env::var("HOME")) {
        (Some(rest), Ok(home)) => Path::new(&home).join(rest),
        _ => PathBuf::from(file),
    };
    if p.is_absolute() {
        return Ok(p);
    }
    base.map(|b| b.join(&p)).ok_or_else(|| {
        format!(
            "table `{file}` is a relative path and the corpus names no source directory to \
             read it under"
        )
    })
}

/// Read every type that declares a table source into `atoms`: entity types
/// first, so a relation's endpoint may be a record a table made. Inert when
/// no type declares one. Refuses a table it cannot read, and a type a table
/// cannot give records to (a claim, an event, a relation whose endpoint type
/// declares no identity).
pub fn project_table_sources(
    policies: &OntologyPolicies,
    base: Option<&Path>,
    corpus_id: &str,
    atoms: TableAtoms<'_>,
) -> Result<TableReport, String> {
    let index = TypeIndex::from_policies(policies);
    let mut report = TableReport::default();
    let tables: Vec<(&str, TypeKind, &TableSourceDecl)> = policies
        .shape
        .types
        .iter()
        .filter_map(|t| match &t.source {
            Some(SourceDecl::Table(src)) => Some((t.name.as_str(), t.kind, src)),
            _ => None,
        })
        .collect();
    if tables.is_empty() {
        return Ok(report);
    }
    let TableAtoms {
        entities,
        relations,
        edges,
        failures,
    } = atoms;
    let mut ordered = tables.clone();
    ordered.sort_by_key(|(_, kind, _)| !matches!(kind, TypeKind::Entity));
    for (name, kind, src) in ordered {
        let path = table_path(&src.file, base)?;
        let bytes = std::fs::read(&path)
            .map_err(|e| format!("ontology type `{name}`: table {}: {e}", path.display()))?;
        let rows = crate::records::rows_of(&path)
            .map_err(|e| format!("ontology type `{name}`: table: {e}"))?;
        let sha256 = format!("{:x}", Sha256::digest(&bytes));
        let mut r = TableTypeReport {
            file: src.file.clone(),
            path: path.display().to_string(),
            sha256: sha256.clone(),
            rows: rows.len(),
            ..Default::default()
        };
        let cite = |rows: Vec<usize>| json!({ "file": src.file, "sha256": sha256, "rows": rows });
        match kind {
            TypeKind::Entity => {
                entity_rows(name, src, &rows, &index, corpus_id, &cite, entities, &mut r)?
            }
            TypeKind::Relation => relation_rows(
                name, src, &rows, &index, corpus_id, &cite, entities, relations, edges, failures,
                &mut r,
            )?,
            other => {
                return Err(format!(
                    "ontology type `{name}` declares a table source, which gives records to \
                     entity and relation types only, not to a {other:?}"
                ))
            }
        }
        info!(ty = name, file = %r.path, rows = r.rows, made = r.made, filled = r.filled,
            unmatched_from = r.unmatched_from, unmatched_to = r.unmatched_to,
            "atlas/resolution tables: read");
        report.types.insert(name.to_string(), r);
    }
    Ok(report)
}

/// The identity keys of `ty`, refusing a type that has none.
pub(super) fn keys_of(index: &TypeIndex<'_>, ty: &str, why: &str) -> Result<Vec<String>, String> {
    let keys = index.effective_identity(ty).to_vec();
    if keys.is_empty() {
        return Err(format!(
            "ontology type `{ty}` declares no identity, so {why} cannot name a record of it"
        ));
    }
    Ok(keys)
}

/// Folded identity value → the entities of `ty` (or a specialization) that
/// hold it.
fn identity_index(
    entities: &[Entity],
    index: &TypeIndex<'_>,
    ty: &str,
    keys: &[String],
) -> HashMap<String, Vec<usize>> {
    let mut out: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, e) in entities.iter().enumerate() {
        let t = e.entity_type.as_str_repr();
        if t != ty && !index.is_a(t, ty) {
            continue;
        }
        if let Some(k) =
            exact_identity_value(&key_name(&e.attributes, keys.iter().map(String::as_str)))
        {
            out.entry(k).or_default().push(i);
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn entity_rows(
    name: &str,
    src: &TableSourceDecl,
    rows: &[crate::records::TextRow],
    index: &TypeIndex<'_>,
    corpus_id: &str,
    cite: &dyn Fn(Vec<usize>) -> Value,
    entities: &mut Vec<Entity>,
    r: &mut TableTypeReport,
) -> Result<(), String> {
    let keys = keys_of(index, name, "a table row")?;
    let unmapped: Vec<&String> = keys
        .iter()
        .filter(|k| !src.attributes.contains_key(*k))
        .collect();
    if !unmapped.is_empty() {
        return Err(format!(
            "ontology type `{name}`: its table maps no column to identity attribute(s) {unmapped:?}"
        ));
    }
    let mut held = identity_index(entities, index, name, &keys);
    let ty = EntityType::from_str_repr(name);
    let mut cited: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (n, row) in rows.iter().enumerate() {
        let values: Map<String, Value> = src
            .attributes
            .iter()
            .filter_map(|(attr, col)| {
                row.get(col)
                    .map(|v| (attr.clone(), Value::String(v.clone())))
            })
            .collect();
        let raw = key_name(&values, keys.iter().map(String::as_str));
        let Some(key) =
            exact_identity_value(&raw).filter(|_| keys.iter().all(|k| values.contains_key(k)))
        else {
            r.incomplete += 1;
            continue;
        };
        let i = match held.get(&key).map(Vec::as_slice) {
            Some([i]) => {
                if !cited.contains_key(i) {
                    r.filled += 1;
                }
                *i
            }
            Some(_) => {
                debug!(ty = name, row = n + 1, %key, "atlas/resolution tables: a row's identity is held by several records; it fills none");
                r.incomplete += 1;
                continue;
            }
            None => {
                entities.push(Entity {
                    id: AtomId::exact_entity_content_hash(&key, &ty, corpus_id),
                    canonical_name: raw.clone(),
                    aliases: Vec::new(),
                    entity_type: ty.clone(),
                    first_appearance: ChunkRef::new(format!("table:{}", src.file), None),
                    description: String::new(),
                    defining_quote: None,
                    salience: 0.0,
                    enrichment_depth: EnrichmentDepth::Structural,
                    affiliation: None,
                    role: None,
                    participants: Vec::new(),
                    provenance: SignalProvenance::new(
                        TABLE_EXTRACTOR_ID,
                        src.file.clone(),
                        SignalKind::Other(TABLE_EXTRACTOR_ID.into()),
                    ),
                    attributes: Map::from_iter([(DOCUMENT_COUNT_ATTR.to_string(), json!(0))]),
                    concept_kind: None,
                });
                r.made += 1;
                let i = entities.len() - 1;
                held.insert(key, vec![i]);
                i
            }
        };
        let e = &mut entities[i];
        for (attr, v) in values {
            match e.attributes.get(&attr) {
                None => {
                    e.attributes.insert(attr, v);
                }
                Some(have) if fold(&have.to_string()) != fold(&v.to_string()) => r.conflicts += 1,
                Some(_) => {}
            }
        }
        cited.entry(i).or_default().push(n + 1);
    }
    for (i, rows) in cited {
        entities[i]
            .attributes
            .insert(TABLE_SOURCE_ATTRIBUTE.into(), cite(rows));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn relation_rows(
    name: &str,
    src: &TableSourceDecl,
    rows: &[crate::records::TextRow],
    index: &TypeIndex<'_>,
    corpus_id: &str,
    cite: &dyn Fn(Vec<usize>) -> Value,
    entities: &mut Vec<Entity>,
    relations: &mut Vec<Relation>,
    edges: &mut Vec<Edge>,
    failures: &mut Vec<PhaseFailure>,
    r: &mut TableTypeReport,
) -> Result<(), String> {
    let decl = index
        .get(name)
        .ok_or_else(|| format!("ontology type `{name}` is not declared"))?;
    let (Some(from_ty), Some(to_ty)) = (decl.from.as_deref(), decl.to.as_deref()) else {
        return Err(format!(
            "relation `{name}` declares no `from` and `to` types"
        ));
    };
    let (Some(from_col), Some(to_col)) = (src.from.as_deref(), src.to.as_deref()) else {
        return Err(format!(
            "relation `{name}`: its table names no `from` and `to` columns"
        ));
    };
    let why = format!("relation `{name}`'s table");
    let from_keys = keys_of(index, from_ty, &why)?;
    let to_keys = keys_of(index, to_ty, &why)?;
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
                 key, so the column's value is the whole identity; it has {keys:?}"
            ));
        }
    }
    let mut stated = Vec::with_capacity(rows.len());
    for (n, row) in rows.iter().enumerate() {
        let subject = format!("table:{}#{}", src.file, n + 1);
        let (Some(fv), Some(tv)) = (row.get(from_col), row.get(to_col)) else {
            // Kept in its place, so the failures read in row order.
            r.incomplete += 1;
            stated.push(Err(failure(
                subject,
                PhaseFailureKind::UnresolvedRelationParticipant,
                format!(
                    "`{name}` row {}: no value in `{from_col}` or `{to_col}`",
                    n + 1
                ),
            )));
            continue;
        };
        let mut attributes: Map<String, Value> = src
            .attributes
            .iter()
            .filter_map(|(attr, col)| {
                row.get(col)
                    .map(|v| (attr.clone(), Value::String(v.clone())))
            })
            .collect();
        attributes.insert(TABLE_SOURCE_ATTRIBUTE.into(), cite(vec![n + 1]));
        // The relation's pin, as a claim's pin addresses its words: the table
        // as declared and as read, its bytes' sha256 and the row
        // ([`table_pin_holds`] reopens it). The operator's act of 2026-11-24,
        // EVIDENCE_BARS.md section 9, "a pin on a table relation".
        let pin = json!({ "table": src.file, "path": r.path, "table_sha256": r.sha256,
                          "row": n + 1, "row_sha256": row_sha256(row) });
        attributes.insert(super::resolution_rules::PIN_ATTRIBUTE.into(), pin.clone());
        stated.push(Ok(Stated {
            subject,
            what: format!("`{name}` row {}", n + 1),
            from: fv.clone(),
            to: tv.clone(),
            attributes,
            pin,
            at: format!("table:{}", src.file),
        }));
    }
    let ends = Ends {
        index,
        name,
        from_ty,
        to_ty,
        from_keys: &from_keys,
        to_keys: &to_keys,
        makes: &src.makes,
    };
    land_relations(
        &ends, stated, corpus_id, entities, relations, edges, failures, r,
    );
    Ok(())
}

/// One relation a source states: its endpoints' identity values, the
/// attributes it carries (its pin among them), the pin a record it makes is
/// named by, and how a failure names it.
pub(super) struct Stated {
    pub subject: String,
    pub what: String,
    pub from: String,
    pub to: String,
    pub attributes: Map<String, Value>,
    pub pin: Value,
    /// Where the relation stands (`table:<file>`, `document:<id>`).
    pub at: String,
}

/// A relation type's ends as a source lands them.
pub(super) struct Ends<'a> {
    pub index: &'a TypeIndex<'a>,
    pub name: &'a str,
    pub from_ty: &'a str,
    pub to_ty: &'a str,
    pub from_keys: &'a [String],
    pub to_keys: &'a [String],
    pub makes: &'a [String],
}

/// Land each stated relation on the records RESOLVE holds of its endpoint
/// types, exactly, making a record a `makes` end names (§4.9); a value that
/// names no record, or several, makes no relation and is recorded. An `Err`
/// is a statement the source could not make (a row missing an end), recorded
/// in its place so failures read in the source's order.
#[allow(clippy::too_many_arguments)]
pub(super) fn land_relations(
    ends: &Ends<'_>,
    stated: Vec<Result<Stated, PhaseFailure>>,
    corpus_id: &str,
    entities: &mut Vec<Entity>,
    relations: &mut Vec<Relation>,
    edges: &mut Vec<Edge>,
    failures: &mut Vec<PhaseFailure>,
    r: &mut TableTypeReport,
) {
    let Ends {
        index: _,
        name,
        from_ty,
        to_ty,
        from_keys,
        to_keys,
        makes: made,
    } = *ends;
    let mut from_ids = identity_index(entities, ends.index, from_ty, from_keys);
    let mut to_ids = identity_index(entities, ends.index, to_ty, to_keys);
    let makes = |end: &str| made.iter().any(|m| m == end);
    let mut next_rel = next_relation_index(relations);
    let mut next_edge = next_edge_index(edges);
    for st in stated {
        let st = match st {
            Ok(st) => st,
            Err(f) => {
                failures.push(f);
                continue;
            }
        };
        let Stated {
            subject,
            what,
            from: fv,
            to: tv,
            attributes,
            pin,
            at,
        } = st;
        let (fv, tv) = (fv.as_str(), tv.as_str());
        let land = |ids: &HashMap<String, Vec<usize>>, v: &str| -> Result<usize, usize> {
            match exact_identity_value(v)
                .and_then(|k| ids.get(&k))
                .map(Vec::as_slice)
            {
                Some([i]) => Ok(*i),
                Some(many) => Err(many.len()),
                None => Err(0),
            }
        };
        let (mut f, mut t) = (land(&from_ids, fv), land(&to_ids, tv));
        // A `makes` end names a record no stage holds: made here, named by
        // the table only, when the row's other end lands or is made too, so
        // a record is never made for a row that makes no relation.
        let missing = |got: &Result<usize, usize>, end: &str| *got == Err(0) && makes(end);
        let lands = |got: &Result<usize, usize>, end: &str| got.is_ok() || missing(got, end);
        if (missing(&f, "from") || missing(&t, "to")) && lands(&f, "from") && lands(&t, "to") {
            for (end, ty, keys, v) in [("from", from_ty, from_keys, fv), ("to", to_ty, to_keys, tv)]
            {
                let (got, ids) = if end == "from" {
                    (&mut f, &mut from_ids)
                } else {
                    (&mut t, &mut to_ids)
                };
                if *got != Err(0) {
                    continue;
                }
                let Some(key) = exact_identity_value(v) else {
                    continue;
                };
                let ety = EntityType::from_str_repr(ty);
                entities.push(Entity {
                    id: AtomId::exact_entity_content_hash(&key, &ety, corpus_id),
                    canonical_name: v.to_string(),
                    aliases: Vec::new(),
                    entity_type: ety,
                    first_appearance: ChunkRef::new(at.clone(), None),
                    description: String::new(),
                    defining_quote: None,
                    salience: 0.0,
                    enrichment_depth: EnrichmentDepth::Structural,
                    affiliation: None,
                    role: None,
                    participants: Vec::new(),
                    provenance: SignalProvenance::new(
                        TABLE_EXTRACTOR_ID,
                        at.clone(),
                        SignalKind::Other(TABLE_EXTRACTOR_ID.into()),
                    ),
                    attributes: Map::from_iter([
                        (keys[0].clone(), Value::String(v.to_string())),
                        (DOCUMENT_COUNT_ATTR.to_string(), json!(0)),
                        (TABLE_NAMED_ATTRIBUTE.to_string(), pin.clone()),
                    ]),
                    concept_kind: None,
                });
                let i = entities.len() - 1;
                ids.insert(key, vec![i]);
                *got = Ok(i);
                r.named += 1;
            }
        }
        let (from, to) = match (f, t) {
            (Ok(f), Ok(t)) => (f, t),
            (f, t) => {
                let mut why = Vec::new();
                for (end, ty, v, got) in [("from", from_ty, fv, f), ("to", to_ty, tv, t)] {
                    match got {
                        Ok(_) => {}
                        Err(0) => {
                            if end == "from" {
                                r.unmatched_from += 1
                            } else {
                                r.unmatched_to += 1
                            }
                            why.push(format!("no `{ty}` is {v:?}"));
                        }
                        Err(k) => {
                            r.ambiguous += 1;
                            why.push(format!("{k} `{ty}` records are {v:?}"));
                        }
                    }
                }
                failures.push(failure(
                    subject,
                    PhaseFailureKind::UnresolvedRelationParticipant,
                    format!("{what}: {}; no relation made", why.join("; ")),
                ));
                continue;
            }
        };
        let id = AtomId::relation(next_rel);
        next_rel += 1;
        let participants = vec![entities[from].id.clone(), entities[to].id.clone()];
        relations.push(Relation {
            id: id.clone(),
            label: format!(
                "{} {name} {}",
                entities[from].canonical_name, entities[to].canonical_name
            ),
            participants: participants.clone(),
            relation_type: RelationType::Other(name.to_string()),
            evidence: Vec::new(),
            section_range: SectionRange::point(at.clone()),
            attributes,
            enrichment_depth: EnrichmentDepth::Structural,
        });
        for target in participants {
            edges.push(Edge {
                id: EdgeId::new(next_edge),
                edge_type: EdgeType::Involves,
                source: id.clone(),
                target,
                evidence: Vec::new(),
                trigger_event: None,
                sub_question: None,
                confidence: 1.0,
                provenance: EdgeProvenance::Derived,
            });
            next_edge += 1;
        }
        r.made += 1;
    }
}

/// One past the highest `relation-N` held.
fn next_relation_index(relations: &[Relation]) -> usize {
    relations
        .iter()
        .filter_map(|r| r.id.as_str().strip_prefix("relation-"))
        .filter_map(|n| n.parse::<usize>().ok())
        .max()
        .unwrap_or(0)
        + 1
}

#[cfg(test)]
#[path = "resolution_tables_tests.rs"]
mod tests;
