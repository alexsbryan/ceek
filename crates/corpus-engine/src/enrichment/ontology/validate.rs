// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/corpus-engine/src/enrichment/ontology/validate.rs@4b029d3d0
//! `recipe validate` for the ontology block (`ONTOLOGY_PRIMITIVES.md` §4).
//!
//! Three outputs, three meanings. **Errors** are references that do not
//! resolve, per-kind rules broken, and caps exceeded — the recipe will not
//! extract what the author meant. **Warnings** are keys nothing reads and
//! redundant term sources. **Notes** are the derived facets — clock, tension
//! selector, identity default per type, question shapes — printed so an
//! author can see what the system inferred and override it (§6 "inference
//! that is wrong"). Every rule has a red input in `tests/main/ontology_recipe.rs`.
//!
//! One generic resolver (`ref_error`) over the declared names plus the base
//! entity kinds the atlas already emits (`EntityType::NAMED`) serves every
//! reference facet; nothing is checked twice in two spellings.

use std::collections::{BTreeMap, BTreeSet};

use super::{
    AttrFamily, DocumentFieldsDecl, DocumentStamp, Force, OntologyLanguageRegistry,
    OntologyPolicies, ReaderOverride, SourceDecl, SupersessionClock, TypeIndex, TypeKind,
    DOCUMENT_COUNT_ATTR, DOCUMENT_DATE_ATTR, THREAD_DOCUMENTS_ATTR,
};
use crate::enrichment::atlas::analysis::{TensionStrategy, SAME_FIELD_CLOCK, SAME_FIELD_SUBJECT};
use crate::enrichment::atlas::resolution_records::decides;
use crate::enrichment::pipeline::atlas::EntityType;
use crate::recipe::OntologyBlock;
use crate::recipe_ontology::resolve_defaults::SuppliedDefault;

/// Most declared types per atom kind. Bounds the extraction-schema enum the
/// P2 composer generates; the number is the prompt budget, not a taste.
pub const MAX_TYPES_PER_KIND: usize = 12;
/// Most attributes on one declared type (the per-kind `attributes` object).
pub const MAX_ATTRS_PER_TYPE: usize = 8;
/// Most `values` on a text attribute (a closed-set enum in the schema).
pub const MAX_ENUM_VALUES: usize = 12;

/// Claim kinds the pipeline already emits and reads by name — the
/// `Claim.claim_kind` vocabulary documented on `atlas::atoms::Claim`, plus
/// `same_as`, the reified merge (P3). A declared claim type may not take one
/// of these names: it would collide in the `claim_kind` column.
pub const RESERVED_CLAIM_KINDS: &[&str] = &[
    "property",
    "evidence",
    "concession",
    "observation",
    "realisation",
    "blocker",
    "status",
    "example",
    "same_as",
];

/// What `validate_block` found. Merged into the recipe-level
/// `testing::ValidationResult` by `validate_recipe_offline`.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct OntologyValidation {
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    /// Derived facets, one per line, in a fixed order (reader, clock,
    /// selector, identity per entity type, question shapes).
    pub notes: Vec<String>,
}

/// Validate one `[enrichment.ontology]` block. Never panics; a block that
/// fails to parse reports the parse error as its single error.
pub fn validate_block(block: &OntologyBlock) -> OntologyValidation {
    let mut out = OntologyValidation::default();
    let policies = match block.policies() {
        Ok(p) => p,
        Err(e) => {
            out.errors.push(e.to_string());
            return out;
        }
    };

    // A key the block writes that the declaration does not read, anywhere in
    // it (a type, an attribute, the change, voices, tension or derive tables,
    // a path, set or fold): the block read back as parsed, a key absent there
    // whose value is not empty was dropped by the parse. Before `required`
    // existed it loaded and did nothing (2026-11-19); so would a misspelt key.
    // Named as an unknown block key is, below: a warning, not an error,
    // because the strict form (`deny_unknown_fields` on the declarations)
    // would also refuse an older atlas's recorded ontology.json on load, and
    // making it an error is a law, the operator's. Rules, `each`, the
    // document fields and the sources refuse unknown keys at parse already.
    if let Ok(parsed) = block
        .body
        .clone()
        .try_into::<crate::enrichment::ontology::OntologyV1>()
    {
        if let Ok(read) = serde_json::to_value(&parsed) {
            let mut dropped = Vec::new();
            dropped_keys(
                &toml::Value::Table(block.body.clone()),
                &read,
                "",
                &mut dropped,
            );
            if !dropped.is_empty() {
                out.warnings.push(format!(
                    "[enrichment.ontology] has key(s) the declaration does not read: {} — \
                     they are ignored.",
                    dropped.join(", ")
                ));
            }
        }
    }

    let registry = OntologyLanguageRegistry::builtin();
    let unknown = registry.unknown_keys(&block.body);
    if !unknown.is_empty() {
        let accepted = registry
            .get(block.version)
            .map(|l| l.keys().join(", "))
            .unwrap_or_default();
        out.warnings.push(format!(
            "[enrichment.ontology] has key(s) no ontology version defines: {} — they are \
             ignored. Version {} accepts: {accepted}.",
            unknown
                .iter()
                .map(|k| format!("`{k}`"))
                .collect::<Vec<_>>()
                .join(", "),
            block.version
        ));
    }

    // A declaration with claim kinds the document reader cannot resolve is read
    // by the general extractor, which reads no claims. The facets note says so
    // among the others; a warning says it where an author looks (AGENTS rule 8:
    // wiki-rev's first build, 2026-11-22, read no claim past that note).
    let claim_kinds = policies
        .shape
        .types
        .iter()
        .any(|t| t.kind == TypeKind::Claim);
    if policies.reader.is_none() && claim_kinds && !policies.declaration_reads_documents() {
        let blocking: Vec<String> = policies
            .shape
            .types
            .iter()
            .filter(|t| {
                t.kind == TypeKind::Claim && !t.is_document_reading_eligible(&policies.shape.types)
            })
            .map(|t| format!("`{}`", t.name))
            .collect();
        out.warnings.push(format!(
            "claim kind(s) {} have no subject the document reader can resolve, so the general \
             extractor reads this corpus and no claim is read. Give each claim's subject an \
             `identity_criterion` (a source-free entity or event) or a metadata source with \
             identity keys; or set `reader = \"general\"` to say so.",
            blocking.join(", ")
        ));
    }
    if policies.reader == Some(ReaderOverride::Document) && !policies.declaration_reads_documents()
    {
        let blocking: Vec<String> = policies
            .shape
            .types
            .iter()
            .filter(|t| {
                t.kind == TypeKind::Claim && !t.is_document_reading_eligible(&policies.shape.types)
            })
            .map(|t| format!("`{}`", t.name))
            .collect();
        let why = if blocking.is_empty() {
            "the declaration has no claim kind".to_string()
        } else {
            format!(
                "claim kind(s) {} have no subject the document reader can resolve",
                blocking.join(", ")
            )
        };
        out.errors.push(format!(
            "`reader = \"document\"` is declared, but {why}. Declare a `force` and a `subject` \
             naming a source-free entity or event with an `identity_criterion` (or a metadata \
             source with identity keys), or set `reader = \"general\"`."
        ));
    }
    super::validate_layer::layer_warnings(block, &policies, &mut out.errors, &mut out.warnings);

    let labels_set = policies.derivation.tension.label.is_some()
        || policies.shape.types.iter().any(|t| t.label.is_some());
    if block.body.contains_key("vocabulary") && labels_set {
        out.warnings.push(
            "[enrichment.ontology] sets both the version-0 `vocabulary` terms and \
             version-1 `label`s; a label wins where both name the same term. Drop \
             `vocabulary` once the labels cover what you need."
                .to_string(),
        );
    }

    // `change.document` stamps every claim, declared types or not, so it is
    // checked and reported outside the types-only block below.
    let document_note = policies.change.document.as_ref().map(|d| {
        check_document_fields(&policies, d, &mut out.errors);
        document_fields_note(d)
    });
    if policies.has_declarations() {
        check_declarations(&policies, &mut out.errors);
        check_sources(&policies, &mut out.errors);
        check_evidential(&policies, &mut out.errors);
        let supplied = block.supplied_defaults().unwrap_or_else(|e| {
            out.errors.push(e.to_string());
            Vec::new()
        });
        out.notes
            .push(super::validate_layer::reader_note(&policies));
        derived_facets(&policies, &supplied, &mut out.notes);
        super::validate_derived::check(&policies, &mut out.errors, &mut out.notes);
        super::validate_tenure::check(&policies, &mut out.errors);
    }
    if let Some(table) = &policies.derivation.party_bridges {
        let path = std::path::Path::new(&table.path);
        if table.path.is_empty()
            || !path
                .components()
                .all(|c| matches!(c, std::path::Component::Normal(_)))
        {
            out.errors
                .push("party_bridges.path must stay within the installed recipe directory".into());
        }
        if table.sha256.len() != 64
            || !table
                .sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            out.errors
                .push("party_bridges.sha256 must be 64 lowercase hex digits".into());
        }
    }
    out.notes.extend(document_note);
    out
}

/// `change.document`: at least one field, no blank name, and no declared
/// attribute under a key a stamp, or a thread's placing, would overwrite.
fn check_document_fields(p: &OntologyPolicies, d: &DocumentFieldsDecl, errors: &mut Vec<String>) {
    let keys = DocumentStamp::ALL.map(DocumentStamp::key).join(", ");
    if d.declared().next().is_none() && d.author.is_none() {
        errors.push(format!(
            "change.document names no field. Declare at least one of {keys}, author, or drop \
             the key."
        ));
    }
    if d.author.as_deref().is_some_and(|f| f.trim().is_empty()) {
        errors.push(
            "change.document.author is blank. Name the metadata field your documents carry."
                .to_string(),
        );
    }
    for (stamp, field) in d.declared() {
        if field.trim().is_empty() {
            errors.push(format!(
                "change.document.{} is blank. Name the metadata field your documents carry.",
                stamp.key()
            ));
        }
    }
    for t in &p.shape.types {
        for a in &t.attributes {
            if let Some(stamp) = d
                .declared()
                .map(|(s, _)| s)
                .find(|s| s.attr() == a.name.as_str())
            {
                errors.push(format!(
                    "ontology type `{}` declares attribute `{}`, which change.document.{} \
                     stamps on every claim from its document. Rename the attribute.",
                    t.name,
                    a.name,
                    stamp.key()
                ));
            }
        }
    }
    if d.thread.is_some() && d.id.is_some() {
        let index = TypeIndex::from_policies(p);
        for t in p.shape.types.iter().filter(|t| decides(&index, &t.name)) {
            if t.attributes.iter().any(|a| a.name == THREAD_DOCUMENTS_ATTR) {
                errors.push(format!(
                    "ontology type `{}` declares attribute `{THREAD_DOCUMENTS_ATTR}`, which holds \
                     the documents change.document.thread places on its records. Rename the \
                     attribute.",
                    t.name
                ));
            }
        }
    }
}

/// `identity_bar` in (0, 1]. `identity_necessary`: each a declared attribute
/// with `values`, the closed set READ chooses from.
fn check_evidential(p: &OntologyPolicies, errors: &mut Vec<String>) {
    for t in &p.shape.types {
        if let Some(b) = t.identity_bar.filter(|b| !(*b > 0.0 && *b <= 1.0)) {
            errors.push(format!(
                "ontology type `{}`: identity_bar {b} is not in (0, 1].",
                t.name
            ));
        }
        for n in &t.identity_necessary {
            let readable = t.attributes.iter().any(|a| {
                a.name == *n
                    && matches!(&a.family, AttrFamily::Text { values } if !values.is_empty())
            });
            if !readable {
                errors.push(format!(
                    "ontology type `{}` lists necessary attribute `{n}`, which is not one of its \
                     attributes with `values`. Only a closed set is READ as one forced choice.",
                    t.name
                ));
            }
        }
    }
}

/// A metadata `source`: on an entity type, naming its fields, filling only
/// declared attributes, and reading every identity key — the last through
/// `MetadataSourceDecl::identity_readers`, the check the projection runs.
fn check_sources(p: &OntologyPolicies, errors: &mut Vec<String>) {
    let index = TypeIndex::from_policies(p);
    for t in &p.shape.types {
        let Some(SourceDecl::Metadata(s)) = &t.source else {
            continue;
        };
        let at = |e: String| format!("ontology type `{}` (metadata source): {e}", t.name);
        if t.kind != TypeKind::Entity {
            errors.push(at(format!(
                "only an entity type is projected from document fields, and this is a `{}`",
                kind_key(t.kind)
            )));
        }
        if s.metadata.is_empty() || s.metadata.iter().any(|f| f.trim().is_empty()) {
            errors.push(at("`metadata` must name the fields read, none blank".into()));
        }
        let declared: BTreeSet<&str> = index
            .effective_attributes(&t.name)
            .iter()
            .map(|a| a.name.as_str())
            .collect();
        for a in s
            .attributes
            .keys()
            .filter(|a| !declared.contains(a.as_str()))
        {
            errors.push(at(format!(
                "`{a}` is not a declared attribute of `{}` (attributes: {})",
                t.name,
                join_or_none(declared.iter().copied())
            )));
        }
        if declared.contains(DOCUMENT_COUNT_ATTR) {
            errors.push(at(format!(
                "the source writes `{DOCUMENT_COUNT_ATTR}` on every atom; rename the attribute"
            )));
        }
        if let Err(e) = s.identity_readers(index.effective_identity(&t.name)) {
            errors.push(at(e));
        }
        for list in s.exclude.iter().filter_map(|e| e.strip_prefix("@bundled:")) {
            if crate::recipe_source::default_assets()
                .bundled_asset(list)
                .is_none()
            {
                errors.push(at(format!(
                    "`exclude` names `@bundled:{list}`, which is no bundled list"
                )));
            }
        }
        for (attr, r) in &s.refs {
            let family = index
                .effective_attributes(&t.name)
                .iter()
                .find(|a| a.name == *attr)
                .map(|a| a.family.clone());
            match family {
                Some(AttrFamily::Ref { of }) if of == r.of => {}
                Some(AttrFamily::Ref { of }) => errors.push(at(format!(
                    "ref `{attr}` links to `{}`, but the attribute is declared `ref` of `{of}`",
                    r.of
                ))),
                Some(_) => errors.push(at(format!(
                    "ref `{attr}` is not a declared `ref` attribute of `{}`",
                    t.name
                ))),
                None => errors.push(at(format!(
                    "ref `{attr}` is not a declared attribute of `{}`",
                    t.name
                ))),
            }
            let target = p.shape.types.iter().find(|x| x.name == r.of);
            match target.map(|x| (&x.source, index.effective_identity(&x.name).len())) {
                Some((Some(SourceDecl::Metadata(_)), 1)) => {}
                Some(_) => errors.push(at(format!(
                    "ref `{attr}` links to `{}`, which must declare a metadata source and exactly one identity key",
                    r.of
                ))),
                None => errors.push(at(format!("ref `{attr}` links to `{}`, which is not a declared type", r.of))),
            }
        }
        for e in crate::enrichment::atlas::same_as_errors(s, index.effective_identity(&t.name)) {
            errors.push(at(e));
        }
    }
}

/// The derived line for `change.document`: which field becomes which stamp.
fn document_fields_note(d: &DocumentFieldsDecl) -> String {
    let pairs: Vec<String> = d
        .declared()
        .map(|(stamp, field)| match stamp {
            DocumentStamp::Date => {
                format!(
                    "{} ← `{field}` (RFC 2822 or ISO 8601, written as ISO 8601)",
                    stamp.attr()
                )
            }
            DocumentStamp::Thread | DocumentStamp::Id => format!("{} ← `{field}`", stamp.attr()),
        })
        .collect();
    let author = d
        .author
        .as_deref()
        .map(|f| {
            format!(
                "; author ← `{f}`, shown to the reader among each document's \
                 declared facts, and the voice of a claim a rule reads from it"
            )
        })
        .unwrap_or_default();
    format!(
        "document fields: {} — stamped on each claim from the one document its evidence \
         lands in; a claim in none or several is left unstamped and counted{author}",
        join_or_none(pairs.iter().map(String::as_str))
    )
}

pub(super) fn kind_key(kind: TypeKind) -> &'static str {
    match kind {
        TypeKind::Entity => "entity",
        TypeKind::Relation => "relation",
        TypeKind::Claim => "claim",
        TypeKind::Event => "event",
        TypeKind::State => "state",
    }
}

/// The one message shape for "this facet names a type nobody declared".
fn ref_error(type_name: &str, field: &str, value: &str, declared: &str) -> String {
    format!(
        "ontology type `{type_name}`: `{field} = \"{value}\"` does not name a declared \
         type (declared: {declared}; base kinds: {})",
        EntityType::NAMED.join(", ")
    )
}

fn join_or_none<'a>(items: impl Iterator<Item = &'a str>) -> String {
    let v: Vec<&str> = items.collect();
    if v.is_empty() {
        "(none)".to_string()
    } else {
        v.join(", ")
    }
}

fn check_declarations(p: &OntologyPolicies, errors: &mut Vec<String>) {
    let types = &p.shape.types;
    let names: BTreeSet<&str> = types.iter().map(|t| t.name.as_str()).collect();
    let declared = join_or_none(names.iter().copied());
    // A reference resolves to a declared name or to one of the base entity
    // kinds the atlas already emits: `role_of = "person"` needs no `person`
    // declaration (declaring one stays legal, to add attributes); a name
    // outside both sets (`mint`, `topic`) must be declared.
    let resolvable: BTreeSet<&str> = names
        .iter()
        .copied()
        .chain(EntityType::NAMED.iter().copied())
        .collect();
    let claim_names: BTreeSet<&str> = p.claim_types().map(|t| t.name.as_str()).collect();
    let claims = join_or_none(claim_names.iter().copied());

    let mut seen = BTreeSet::new();
    let mut per_kind: BTreeMap<&'static str, usize> = BTreeMap::new();
    for t in types {
        if !seen.insert(t.name.as_str()) {
            errors.push(format!(
                "ontology declares type `{}` more than once",
                t.name
            ));
        }
        *per_kind.entry(kind_key(t.kind)).or_default() += 1;
    }
    for (kind, n) in per_kind {
        if n > MAX_TYPES_PER_KIND {
            errors.push(format!(
                "ontology declares {n} types of kind `{kind}`; the extraction schema \
                 carries at most {MAX_TYPES_PER_KIND} per kind. Fold the rarest into \
                 `specializes` children or into attributes."
            ));
        }
    }

    for t in types {
        let refs = [
            ("specializes", t.specializes.as_deref()),
            ("role_of", t.role_of.as_deref()),
            ("from", t.from.as_deref()),
            ("to", t.to.as_deref()),
            ("of", t.of.as_deref()),
            ("subject", t.subject.as_deref()),
        ];
        for (field, value) in refs {
            if let Some(v) = value {
                if !resolvable.contains(v) {
                    errors.push(ref_error(&t.name, field, v, &declared));
                }
            }
        }
        for (role, v) in &t.participants {
            if !resolvable.contains(v.as_str()) {
                errors.push(ref_error(
                    &t.name,
                    &format!("participants.{role}"),
                    v,
                    &declared,
                ));
            }
        }

        // The cap is the reader's schema budget; a kind only rules read is
        // never in a reader's schema (spec/ONTOLOGY.md 4.4), so its fields are
        // bounded by its rules alone.
        if t.attributes.len() > MAX_ATTRS_PER_TYPE && !t.read_only_by_rules() {
            errors.push(format!(
                "ontology type `{}` declares {} attributes; at most {MAX_ATTRS_PER_TYPE} \
                 fit the per-kind schema. Move the rest to a `specializes` child or \
                 into the description.",
                t.name,
                t.attributes.len()
            ));
        }
        let mut attr_seen = BTreeSet::new();
        for a in &t.attributes {
            if !attr_seen.insert(a.name.as_str()) {
                errors.push(format!(
                    "ontology type `{}` declares attribute `{}` more than once",
                    t.name, a.name
                ));
            }
            match &a.family {
                AttrFamily::Ref { of } if !resolvable.contains(of.as_str()) => {
                    errors.push(ref_error(
                        &t.name,
                        &format!("attributes.{}.of", a.name),
                        of,
                        &declared,
                    ));
                }
                AttrFamily::Text { values } if values.len() > MAX_ENUM_VALUES => {
                    errors.push(format!(
                        "ontology type `{}`: attribute `{}` lists {} values; a closed set \
                         carries at most {MAX_ENUM_VALUES}. Drop `values` to make it free \
                         text, or split the attribute.",
                        t.name,
                        a.name,
                        values.len()
                    ));
                }
                _ => {}
            }
            if a.exclusive && !a.is_exclusive() {
                errors.push(format!(
                    "ontology type `{}`: attribute `{}` is declared `exclusive`, which says one of \
                     its listed values applies per record; it lists no `values`. List them \
                     (`type = \"text\"`, `values = [...]`) or drop `exclusive`.",
                    t.name, a.name
                ));
            }
            if !a.rests_on.is_empty() && !matches!(a.family, AttrFamily::Ref { .. }) {
                errors.push(format!(
                    "ontology type `{}`: attribute `{}` declares `rests_on`, which says where a \
                     reference's evidence may come from; it is no reference. Drop `rests_on` or \
                     make it `type = \"ref\"`.",
                    t.name, a.name
                ));
            }
            if a.rests_on.iter().any(|f| f.trim().is_empty()) {
                errors.push(format!(
                    "ontology type `{}`: attribute `{}` lists an empty name in `rests_on`; each \
                     entry is \"quote\" or a document field.",
                    t.name, a.name
                ));
            }
        }

        if t.kind == TypeKind::Claim {
            if RESERVED_CLAIM_KINDS.contains(&t.name.as_str()) {
                errors.push(format!(
                    "claim type name `{}` is reserved: the pipeline already emits claims \
                     of that kind ({}). Pick another name.",
                    t.name,
                    RESERVED_CLAIM_KINDS.join(", ")
                ));
            }
            if !t.deontic.is_empty() && t.force != Some(Force::Directive) {
                errors.push(format!(
                    "ontology type `{}` lists `deontic` but is not a directive claim \
                     (force = {}). Deontic modes — require, forbid, permit, request — \
                     are what a directive does; set force = \"directive\" or drop `deontic`.",
                    t.name,
                    t.force
                        .map(|f| super::language::wire_names(&[f]))
                        .unwrap_or_else(|| "(none)".to_string())
                ));
            }
        }

        if t.kind != TypeKind::Claim && (!t.documents.is_empty() || !t.rules.is_empty()) {
            errors.push(format!(
                "ontology type `{}` declares `{}`, which only a claim type takes: it \
                 says which documents a claim of that kind comes from, or the fixed forms \
                 that state one.",
                t.name,
                if t.documents.is_empty() {
                    "rules"
                } else {
                    "documents"
                }
            ));
        }

        // `read_by = "rules"` gives a kind to its rules alone (spec/ONTOLOGY.md
        // 4.4): on a type that is no claim, or a claim declaring no rule,
        // nothing would read it at all.
        if t.read_by.is_some() {
            if t.kind != TypeKind::Claim {
                errors.push(format!(
                    "ontology type `{}` declares `read_by`, which only a claim type takes: \
                     it says who reads statements of that kind.",
                    t.name
                ));
            // A party claim is written by its pinned table derivation, never
            // by a document reader. `read_by` prevents a caption-name read;
            // zero text rules are deliberate only with that table declared.
            } else if t.rules.is_empty()
                && !(t.name == "party_in_case" && p.derivation.party_bridges.is_some())
            {
                errors.push(format!(
                    "ontology type `{}` declares read_by = \"rules\" and no `rules`: \
                     nothing would read a statement of it. Declare the fixed forms it is \
                     stated in, or drop `read_by`.",
                    t.name
                ));
            }
        }

        // `sign` and `admit` read a claim's own fields at RESOLVE
        // (resolution_signs, spec/ONTOLOGY.md 4.8): each must name attributes
        // of the kind, and a polarity entry must name its terms.
        if (t.sign.is_some() || !t.admit.is_empty()) && t.kind != TypeKind::Claim {
            errors.push(format!(
                "ontology type `{}` declares `sign` or `admit`, which only a claim type takes.",
                t.name
            ));
        }
        let has_attr = |n: &str| t.attributes.iter().any(|a| a.name == n);
        if let Some(s) = &t.sign {
            for (key, name) in [("value", &s.value), ("by", &s.by)] {
                if !has_attr(name) {
                    errors.push(format!(
                        "ontology type `{}` declares sign.{key} = `{name}`, which is no attribute of it.",
                        t.name
                    ));
                }
            }
            if s.polarity.is_empty()
                || s.polarity.iter().any(|p| {
                    p.concepts.is_empty() || p.positive.is_empty() || p.negative.is_empty()
                })
            {
                errors.push(format!(
                    "ontology type `{}` declares a `sign` with no polarity entry, or one naming no \
                     concepts, positive terms or negative terms.",
                    t.name
                ));
            }
        }
        for (field, values) in &t.admit {
            if !has_attr(field) || values.is_empty() {
                errors.push(format!(
                    "ontology type `{}` declares admit.{field}, which is no attribute of it or \
                     admits no value.",
                    t.name
                ));
            }
        }
        // `heading`, `scales`, `cells`, `lines` (spec/ONTOLOGY.md 4.8): the
        // fields they name are the kind's, and every pattern compiles.
        let mut named: Vec<(&str, &str)> = Vec::new();
        let mut patterns: Vec<&str> = Vec::new();
        if let Some(h) = &t.heading {
            named.push(("heading.field", &h.field));
            patterns.push(&h.names);
            patterns.extend(h.aliases.as_deref());
            patterns.extend(h.others.iter().map(String::as_str));
        }
        if let Some(s) = &t.scales {
            named.extend([
                ("scales.field", s.field.as_str()),
                ("scales.value", &s.value),
                ("scales.by", &s.by),
            ]);
            patterns.extend(s.headers.iter().map(|h| h.pattern.as_str()));
        }
        if let Some(c) = &t.cells {
            named.extend([("cells.value", c.value.as_str()), ("cells.scale", &c.scale)]);
            named.extend(c.fields.iter().map(|f| ("cells.fields", f.as_str())));
            patterns.extend(c.prefer.values().map(String::as_str));
        }
        if let Some(tt) = &t.totals {
            named.extend([
                ("totals.by", tt.by.as_str()),
                ("totals.value", &tt.value),
                ("totals.unit", &tt.unit),
                ("totals.span", &tt.span),
                ("totals.end", &tt.end),
            ]);
            patterns.extend(tt.concepts.values().map(|c| c.page.as_str()));
            patterns.extend(tt.balances.values().map(|c| c.page.as_str()));
            patterns.extend(
                tt.concepts
                    .values()
                    .flat_map(|c| c.rows.iter().chain(c.opening.iter()))
                    .map(String::as_str),
            );
        }
        if let Some(l) = &t.lines {
            named.push(("lines.by", &l.by));
            patterns.extend(l.labels.values().flatten().map(String::as_str));
        }
        for (key, name) in named {
            if !has_attr(name) {
                errors.push(format!(
                    "ontology type `{}` declares {key} = `{name}`, which is no attribute of it.",
                    t.name
                ));
            }
        }
        for p in patterns {
            if let Err(e) = regex::Regex::new(p) {
                errors.push(format!(
                    "ontology type `{}` declares the pattern {p:?}, which does not compile: {e}",
                    t.name
                ));
            }
        }

        // `period` derives a claim's start at RESOLVE (resolution_periods,
        // spec/ONTOLOGY.md 4.7): `span` a text attribute whose every declared
        // value is a span, `end` and `start` attributes of the kind, `within`
        // a document field; else nothing could be derived from them.
        if let Some(p) = &t.period {
            let attr = |n: &str| t.attributes.iter().find(|a| a.name == n);
            if t.kind != TypeKind::Claim {
                errors.push(format!(
                    "ontology type `{}` declares `period`, which only a claim type takes.",
                    t.name
                ));
            }
            match attr(&p.span).map(|a| &a.family) {
                Some(AttrFamily::Text { values })
                    if !values.is_empty()
                        && values.iter().all(|v| {
                            crate::enrichment::atlas::resolution_periods::parse_span(v).is_some()
                        }) => {}
                _ => errors.push(format!(
                    "ontology type `{}` declares period.span = `{}`, which is no text attribute \
                     of it whose declared values are each `instant`, `<n> months` or `<n> weeks`.",
                    t.name, p.span
                )),
            }
            for (key, name) in [("end", &p.end), ("start", &p.start)] {
                if attr(name).is_none() {
                    errors.push(format!(
                        "ontology type `{}` declares period.{key} = `{name}`, which is no \
                         attribute of it.",
                        t.name
                    ));
                }
            }
            if p.end == p.start || p.within.trim().is_empty() {
                errors.push(format!(
                    "ontology type `{}` declares a `period` whose start is its end, or which \
                     names no `within` document field.",
                    t.name
                ));
            }
        }

        // `pairs` reads a claim kind pair by pair (resolution_pairs): its
        // `other` must be a `ref` attribute of the kind and its `answer` a text
        // attribute with declared values, or the reader's answer could fill
        // nothing. The kind needs a `subject` for the pair's first end.
        if let Some(p) = &t.pairs {
            let attr = |n: &str| t.attributes.iter().find(|a| a.name == n);
            if t.kind != TypeKind::Claim {
                errors.push(format!(
                    "ontology type `{}` declares `pairs`, which only a claim type takes: it \
                     says how a claim of that kind is read about one pair of records.",
                    t.name
                ));
            } else if t.subject.is_none() {
                errors.push(format!(
                    "ontology type `{}` declares `pairs` and no `subject`: a pair's first \
                     end is the claim's subject.",
                    t.name
                ));
            }
            match attr(&p.other).map(|a| &a.family) {
                Some(AttrFamily::Ref { .. }) => {}
                _ => errors.push(format!(
                    "ontology type `{}` declares pairs.other = `{}`, which is no `ref` \
                     attribute of it: the pair's other end is a record the claim names.",
                    t.name, p.other
                )),
            }
            for f in &p.forms {
                let ok =
                    f.contains("{name}") && regex::Regex::new(&f.replace("{name}", "NAME")).is_ok();
                if !ok {
                    errors.push(format!(
                        "ontology type `{}` declares pairs.forms entry {f:?}, which is no \
                         regular expression holding `{{name}}`: a form says how a sentence \
                         names the other record.",
                        t.name
                    ));
                }
            }
            match attr(&p.answer).map(|a| &a.family) {
                Some(AttrFamily::Text { values }) if !values.is_empty() => {
                    for v in p.states.iter().filter(|v| !values.contains(v)) {
                        errors.push(format!(
                            "ontology type `{}` declares pairs.states value `{v}`, which is not \
                             one of `{}`'s values ({}): only a value the reader can answer states \
                             the claim's content.",
                            t.name,
                            p.answer,
                            values.join(", ")
                        ));
                    }
                }
                _ => errors.push(format!(
                    "ontology type `{}` declares pairs.answer = `{}`, which is no text \
                     attribute of it with declared `values`: the reader answers one of \
                     those values, or none.",
                    t.name, p.answer
                )),
            }
        }

        // `required` names attributes a statement is not one without: a claim
        // kind's own, each once. Anywhere else it would be read by nothing.
        if !t.required.is_empty() {
            if t.kind != TypeKind::Claim {
                errors.push(format!(
                    "ontology type `{}` declares `required`, which only a claim type takes: \
                     it names the fields a statement of that kind is not one without.",
                    t.name
                ));
            }
            for (i, r) in t.required.iter().enumerate() {
                if !t.attributes.iter().any(|a| &a.name == r) {
                    errors.push(format!(
                        "ontology type `{}` lists `{r}` in `required`, but declares no \
                         attribute `{r}`: a required field must be one of its own attributes.",
                        t.name
                    ));
                } else if t.required[..i].contains(r) {
                    errors.push(format!(
                        "ontology type `{}` lists `{r}` in `required` twice.",
                        t.name
                    ));
                }
            }
        }

        // `offer_where_grounded` gates on the required references; with no
        // `required` it would gate on nothing, so it names no fields to read.
        if t.offer_where_grounded && t.required.is_empty() {
            errors.push(format!(
                "ontology type `{}` declares `offer_where_grounded` with no `required`: it offers \
                 a kind only where its required references can land, and there are none.",
                t.name
            ));
        }

        if t.kind == TypeKind::State {
            // A state is a condition OF something. `of` is what routes it to
            // a Phase-1 facet — an entity puts it on `entities_developed`, a
            // relation on `relations_developed` — and a state that names
            // neither cannot be extracted or attached to an atom. It used to
            // load and then do nothing at all.
            if t.of.is_none() {
                errors.push(format!(
                    "ontology type `{}` is a state and declares no `of`. A state is a \
                     condition of something: name the declared entity it belongs to, or \
                     the declared relation when the state is of the PAIR (`of = \"bond\"`).",
                    t.name
                ));
            }
            // The `State` atom has no attribute bag — unlike entity, relation
            // and claim atoms. Putting the keys in the extraction schema would
            // ask the model for values nothing can store, so refuse here
            // rather than drop them after the call (ARCH §6).
            if !t.attributes.is_empty() {
                errors.push(format!(
                    "ontology type `{}` is a state and declares attributes ({}). The \
                     `State` atom carries no attributes, so they would be extracted and \
                     dropped. Put them on the entity or relation the state is `of`, or \
                     fold the distinction into separate state types.",
                    t.name,
                    t.attributes
                        .iter()
                        .map(|a| a.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
        }
    }

    for (claim, clock) in &p.change.supersedes {
        if !claim_names.contains(claim.as_str()) {
            errors.push(format!(
                "change.supersedes names `{claim}`, which is not a declared claim type \
                 (claim types: {claims})"
            ));
            continue;
        }
        if clock == DOCUMENT_DATE_ATTR {
            continue;
        }
        let Some(t) = p.type_decl(claim) else {
            continue;
        };
        let time_attrs: Vec<&str> = t
            .attributes
            .iter()
            .filter(|a| matches!(a.family, AttrFamily::Time { .. }))
            .map(|a| a.name.as_str())
            .collect();
        if !time_attrs.contains(&clock.as_str()) {
            errors.push(format!(
                "change.supersedes = {{ {claim} = \"{clock}\" }}: `{clock}` is neither \
                 `document_date` nor a time-family attribute of `{claim}` (time attributes: {})",
                join_or_none(time_attrs.into_iter())
            ));
        }
    }

    // `seed.entity_types` is `Vec<EntityType>`, and `EntityType` carries an
    // `Other(String)` arm — so a misspelling deserialises happily into a type
    // no entity will ever have, and the row seeds NOTHING with no complaint.
    // Every other navigation field (`kinds`, `walk`) is a closed enum that
    // refuses an unknown spelling at load; this one could not, so it is
    // checked here against the same resolvable set the reference facets use.
    let entity_names: BTreeSet<&str> = types
        .iter()
        .filter(|t| t.kind == TypeKind::Entity)
        .map(|t| t.name.as_str())
        .chain(EntityType::NAMED.iter().copied())
        .collect();
    for (kind, walk) in p.navigation.rows() {
        for et in &walk.seed.entity_types {
            let spelling = et.as_str_repr();
            if !entity_names.contains(spelling) {
                errors.push(format!(
                    "navigation.{}: seed.entity_types names `{spelling}`, which is \
                     neither a base entity kind nor a declared entity type \
                     (entity types: {}). A name nothing carries seeds nothing.",
                    kind.as_str(),
                    join_or_none(entity_names.iter().copied())
                ));
            }
        }
    }

    let tension = &p.derivation.tension;
    for b in &tension.between {
        if !claim_names.contains(b.as_str()) {
            errors.push(format!(
                "tension.between names `{b}`, which is not a declared claim type \
                 (claim types: {claims})"
            ));
        }
    }
    // `same = []` waives the criterion and names no field, so there is
    // nothing here to resolve; it is legible on its own and the rules below
    // have no input to run on. Omitting the key entirely (`None`) takes the
    // default and is likewise nothing to check.
    if let Some(same) = tension.same.as_ref().filter(|s| !s.is_empty()) {
        if tension.between.is_empty() {
            errors.push(
                "tension.same is set but tension.between is empty; name the claim types \
                 tensions are sought between first"
                    .to_string(),
            );
        } else {
            let attrs: BTreeSet<&str> = tension
                .between
                .iter()
                .filter_map(|b| p.type_decl(b))
                .flat_map(|t| t.attributes.iter().map(|a| a.name.as_str()))
                .collect();
            for s in same {
                // The two reserved fields resolve off the claim itself rather
                // than off a declared attribute (`tension_fields::field_value`).
                // `clock` was missing here, so the documented default —
                // `DEFAULT_SAME_FIELDS`, subject plus clock — refused to
                // validate when an author wrote it out explicitly.
                if s != SAME_FIELD_SUBJECT && s != SAME_FIELD_CLOCK && !attrs.contains(s.as_str()) {
                    errors.push(format!(
                        "tension.same names `{s}`, which is neither `{SAME_FIELD_SUBJECT}`, \
                         `{SAME_FIELD_CLOCK}`, nor an attribute declared on {} \
                         (attributes: {})",
                        tension.between.join(", "),
                        join_or_none(attrs.iter().copied())
                    ));
                }
            }
        }
    }
}

/// Walk `specializes` upward (bounded) to the first ancestor carrying identity
/// keys. Returns `(primary, fallback, inherited_from)`.
fn resolve_identity<'a>(
    p: &'a OntologyPolicies,
    name: &'a str,
) -> (&'a [String], &'a [String], Option<&'a str>) {
    let mut current = name;
    for depth in 0..8 {
        let primary = p.identity.identity.get(current).map(Vec::as_slice);
        let fallback = p.identity.identity_fallback.get(current).map(Vec::as_slice);
        if primary.is_some() || fallback.is_some() {
            let inherited = (depth > 0).then_some(current);
            return (primary.unwrap_or(&[]), fallback.unwrap_or(&[]), inherited);
        }
        match p.type_decl(current).and_then(|t| t.specializes.as_deref()) {
            Some(parent) if parent != current => current = parent,
            _ => break,
        }
    }
    (&[], &[], None)
}

fn derived_facets(p: &OntologyPolicies, supplied: &[SuppliedDefault], notes: &mut Vec<String>) {
    for fold in &p.derivation.derived.folds {
        let (Some(protocol), Some([replaced, act])) = (
            &fold.protocol,
            crate::recipe_ontology::lifecycle::names(p, fold),
        ) else {
            continue;
        };
        if !crate::recipe_ontology::lifecycle::opted_in(protocol) {
            notes.push(format!(
                "lifecycle: off on fold `{}`; `lifecycle = true`, `replaced` or `acts_under` \
                 supply `{replaced}` and `{act}`",
                fold.id
            ));
            continue;
        }
        let moves = |state: &Option<String>, default: &str| match state {
            Some(state) => format!("moves it to {state}"),
            None => default.to_string(),
        };
        notes.push(format!(
            "lifecycle: `{replaced}` {}, `{act}` {} — the method's kinds, opted into on fold `{}`",
            moves(&protocol.replaced, "takes the state your rules give it"),
            moves(&protocol.acts_under, "moves nothing"),
            fold.id
        ));
    }
    notes.push(match p.change.clock {
        SupersessionClock::DocumentDate => "clock: document_date — supersession folds on document \
             dates (the default; set `change.clock = \"narrative\"` for order within a work)"
            .to_string(),
        SupersessionClock::Narrative => {
            "clock: narrative — supersession folds on order within the work".to_string()
        }
        SupersessionClock::None => "clock: none — nothing supersedes".to_string(),
    });

    if !p.derivation.tension.between.is_empty() {
        let selector =
            // Campaign seam (lift-reader): upstream read the const through
            // `pipelines::configurable_atlas`; the const re-homes onto the
            // `enrichment::pipeline` record (the file that carries that
            // module's landed slice).
            match super::super::pipeline::CUSTOM_TENSION_STRATEGY {
                TensionStrategy::EmbeddingTopK { k, floor } => {
                    format!("embedding top-k (k = {k}, floor = {floor})")
                }
                TensionStrategy::Graph => "graph (cluster + entity overlap)".to_string(),
            };
        notes.push(format!(
            "tension selector: {selector} over {} — cross-document declared corpora select \
             the embedding net; the classifier judges each pair",
            p.derivation.tension.between.join(", ")
        ));
    }

    for t in &p.shape.types {
        for a in t.attributes.iter().filter(|a| !a.rests_on.is_empty()) {
            let fields: Vec<&str> = a.rests_on_fields().collect();
            notes.push(format!(
                "reference: {}.{} rests on its quote, or, when the quote names no one, on the \
                 people the document's {} list (one listed, or the one the cited words name)",
                t.name,
                a.name,
                fields.join(", ")
            ));
        }
    }

    let decided = |name: &str| {
        crate::enrichment::atlas::resolution_records::decides(&TypeIndex::from_policies(p), name)
    };
    for t in p
        .shape
        .types
        .iter()
        .filter(|t| t.kind == TypeKind::Entity || decided(&t.name))
        .filter(|t| {
            !supplied.iter().any(
                |s| matches!(s, SuppliedDefault::ByName { type_name, .. } if *type_name == t.name),
            )
        })
    {
        if let Some(SourceDecl::Metadata(s)) = &t.source {
            let read: Vec<String> = s
                .attributes
                .iter()
                .map(|(a, r)| format!("{a}: {}", r.key()))
                .collect();
            notes.push(format!(
                "source: {} ← document fields {} ({}) — one atom per identity value, model \
                 atoms with that value merge into it; {} value(s) excluded",
                t.name,
                s.metadata.join(", "),
                read.join(", "),
                s.exclude.len()
            ));
        }
        let (primary, fallback, inherited) = resolve_identity(p, &t.name);
        let resolved = crate::enrichment::atlas::resolution_records::decides(
            &TypeIndex::from_policies(p),
            &t.name,
        );
        let mut line = if resolved {
            format!(
                "identity: {} → RESOLVE under its identity_criterion, over the claims declaring \
                 it their subject; atoms Phase 1 named are retired",
                t.name
            )
        } else if !primary.is_empty() {
            format!(
                "identity: {} → {} (external key, strict merge)",
                t.name,
                primary.join(" + ")
            )
        } else if !fallback.is_empty() {
            format!(
                "identity: {} → {} (descriptive keys, judged merge)",
                t.name,
                fallback.join(" + ")
            )
        } else {
            format!(
                "identity: {} → canonical name (default; declare `identity = [...]` for an \
                 external key)",
                t.name
            )
        };
        if let Some(from) = inherited {
            line.push_str(&format!(" — inherited from `{from}`"));
        }
        notes.push(line);
    }
    notes.extend(supplied.iter().map(SuppliedDefault::note));
    let by_kind = |k: TypeKind| {
        join_or_none(
            p.shape
                .types
                .iter()
                .filter(move |t| t.kind == k)
                .map(|t| t.name.as_str()),
        )
    };
    let aggregates: Vec<String> = p
        .claim_types()
        .flat_map(|c| {
            c.attributes.iter().filter_map(move |a| match &a.family {
                AttrFamily::Ref { .. } => Some(format!("{} by {}", c.name, a.name)),
                _ => None,
            })
        })
        .collect();
    notes.push(format!(
        "question shapes: enumerate [{}]; relations [{}]; events [{}]; aggregate [{}]",
        by_kind(TypeKind::Entity),
        by_kind(TypeKind::Relation),
        by_kind(TypeKind::Event),
        if aggregates.is_empty() {
            "(none — a claim type with a `ref` attribute can be counted by it)".to_string()
        } else {
            aggregates.join(", ")
        }
    ));
}

/// Keys of `written` (a recipe's TOML) that `read` (its declaration, parsed
/// and written back) does not hold, with a value that is not empty, each as
/// a path: a table's key by name, a list's table by its `name` when it has
/// one, else by place.
fn dropped_keys(written: &toml::Value, read: &serde_json::Value, at: &str, out: &mut Vec<String>) {
    let empty = |v: &toml::Value| match v {
        toml::Value::Array(a) => a.is_empty(),
        toml::Value::Table(t) => t.is_empty(),
        toml::Value::String(s) => s.is_empty(),
        toml::Value::Boolean(b) => !b,
        toml::Value::Integer(i) => *i == 0,
        _ => false,
    };
    match (written, read) {
        (toml::Value::Table(t), serde_json::Value::Object(o)) => {
            for (k, v) in t {
                let here = if at.is_empty() {
                    k.clone()
                } else {
                    format!("{at}.{k}")
                };
                match o.get(k) {
                    Some(r) => dropped_keys(v, r, &here, out),
                    // A block-level key is the language's to name
                    // (`unknown_keys`, below): named once, not twice.
                    None if at.is_empty() => {}
                    None if !empty(v) => out.push(format!("`{here}`")),
                    None => {}
                }
            }
        }
        (toml::Value::Array(a), serde_json::Value::Array(r)) => {
            for (i, (v, rv)) in a.iter().zip(r).enumerate() {
                let label = v
                    .get("name")
                    .and_then(|n| n.as_str())
                    .map(str::to_string)
                    .unwrap_or_else(|| i.to_string());
                dropped_keys(v, rv, &format!("{at}[{label}]"), out);
            }
        }
        _ => {}
    }
}
