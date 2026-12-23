//! Typed claim and entity records read from documents by recipe rules.
//!
//! A recipe may declare `types` alongside its existing fact rules. Claim types
//! read fixed forms from document text with named capture groups; entity types
//! project document metadata lists. Every record is deterministic, carries its
//! type, rule id, typed attributes and exact source citations, and is persisted
//! with the sealed revision. A document no claim rule admits (or a deferred
//! document) is reported unread by name rather than treated as an empty read.
use crate::Recipe;
use crate::layers::{digest, hash};
use crate::recipe::{AttributeDecl, AttributeType, ClaimRule, FieldReader, TypeDecl, TypeKind};
use anyhow::{Context, Result, anyhow, ensure};
use corpus_protocol::{Citation, CorpusRef, Document};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const DEFAULT_SPLIT: &str = r"\s*(?:,\s*(?:and\s+)?|\s+and\s+)\s*";

/// A typed attribute value: exact text or a parsed JSON number for quantities.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ClaimValue {
    Text(String),
    Number(serde_json::Number),
}

impl ClaimValue {
    pub fn as_text(&self) -> Option<&str> {
        match self {
            Self::Text(value) => Some(value),
            Self::Number(_) => None,
        }
    }
    pub fn as_number(&self) -> Option<&serde_json::Number> {
        match self {
            Self::Number(value) => Some(value),
            Self::Text(_) => None,
        }
    }
    pub fn as_f64(&self) -> Option<f64> {
        self.as_number().and_then(serde_json::Number::as_f64)
    }
}

impl From<String> for ClaimValue {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}
impl From<&str> for ClaimValue {
    fn from(value: &str) -> Self {
        Self::Text(value.to_string())
    }
}
impl From<i64> for ClaimValue {
    fn from(value: i64) -> Self {
        Self::Number(serde_json::Number::from(value))
    }
}

/// One claim or metadata entity record bound to an opened revision.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClaimRecord {
    pub id: String,
    #[serde(rename = "type")]
    pub r#type: String,
    pub rule_id: String,
    pub attributes: BTreeMap<String, ClaimValue>,
    pub citations: Vec<Citation>,
    pub entity: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<String>,
}

/// All records derived at one revision and the documents left unread by name.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ClaimsLayer {
    pub records: Vec<ClaimRecord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unread: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct ClaimLocator {
    document: String,
    record_hash: String,
    start: usize,
    end: usize,
    quote_hash: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct StoredClaim {
    id: String,
    #[serde(rename = "type")]
    kind: String,
    rule_id: String,
    attributes: BTreeMap<String, ClaimValue>,
    citations: Vec<ClaimLocator>,
    entity: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    identity: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct StoredClaims {
    pub records: Vec<StoredClaim>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unread: Vec<String>,
}

struct CompiledRule<'a> {
    rule: &'a ClaimRule,
    pattern: Regex,
    split: Option<Regex>,
    item: Option<Regex>,
}

struct CompiledType<'a> {
    decl: &'a TypeDecl,
    attrs: BTreeMap<&'a str, &'a AttributeDecl>,
    rules: Vec<CompiledRule<'a>>,
}

pub(crate) struct CompiledClaims<'a> {
    types: Vec<CompiledType<'a>>,
    has_claim_rules: bool,
}

/// Validate every declared claim and entity type, refusing malformed rules,
/// unknown attributes and missing groups by name before any document is read.
pub(crate) fn compile(recipe: &Recipe) -> Result<CompiledClaims<'_>> {
    let mut names = BTreeSet::new();
    for decl in &recipe.types {
        ensure!(
            !decl.name.trim().is_empty(),
            "claim type name must not be empty"
        );
        ensure!(
            names.insert(decl.name.as_str()),
            "duplicate claim type {}",
            decl.name
        );
    }
    let mut types = Vec::new();
    let mut has_claim_rules = false;
    for decl in &recipe.types {
        let mut attrs = BTreeMap::new();
        for attr in &decl.attributes {
            ensure!(
                !attr.name.trim().is_empty(),
                "claim type {} has an attribute with no name",
                decl.name
            );
            ensure!(
                attrs.insert(attr.name.as_str(), attr).is_none(),
                "claim type {} declares attribute {} twice",
                decl.name,
                attr.name
            );
            if attr.kind == AttributeType::Ref {
                let target = attr.of.as_deref().ok_or_else(|| {
                    anyhow!(
                        "claim type {} ref attribute {} has no target type",
                        decl.name,
                        attr.name
                    )
                })?;
                ensure!(
                    names.contains(target),
                    "claim type {} ref attribute {} names unknown type {}",
                    decl.name,
                    attr.name,
                    target
                );
            }
        }
        let mut rules = Vec::new();
        match decl.kind {
            TypeKind::Entity => {
                ensure!(
                    decl.rules.is_empty(),
                    "entity type {} must not declare rules",
                    decl.name
                );
                ensure!(
                    !decl.identity.is_empty(),
                    "entity type {} declares no identity attributes",
                    decl.name
                );
                let source = decl
                    .source
                    .as_ref()
                    .ok_or_else(|| anyhow!("entity type {} has no metadata source", decl.name))?;
                ensure!(
                    !source.metadata.is_empty(),
                    "entity type {} has an empty metadata source",
                    decl.name
                );
                for attr in &decl.identity {
                    ensure!(
                        attrs.contains_key(attr.as_str()),
                        "entity type {}: identity attribute {} is not declared",
                        decl.name,
                        attr
                    );
                    ensure!(
                        source.attributes.contains_key(attr),
                        "entity type {}: identity attribute {} is not sourced",
                        decl.name,
                        attr
                    );
                }
                for key in source.attributes.keys() {
                    ensure!(
                        attrs.contains_key(key.as_str()),
                        "entity type {}: unknown attribute {}",
                        decl.name,
                        key
                    );
                }
            }
            TypeKind::Claim => {
                has_claim_rules |= !decl.rules.is_empty();
                let mut ids = BTreeSet::new();
                for rule in &decl.rules {
                    ensure!(
                        !rule.id.trim().is_empty(),
                        "claim type {} has a rule with no id",
                        decl.name
                    );
                    ensure!(
                        ids.insert(rule.id.as_str()),
                        "claim type {} repeats rule id {}",
                        decl.name,
                        rule.id
                    );
                    let at = format!("claim type {} rule {}", decl.name, rule.id);
                    let pattern = Regex::new(&rule.pattern)
                        .map_err(|e| anyhow!("{at}: pattern does not compile: {e}"))?;
                    let each_group = rule.each.as_ref().map(|e| e.group.as_str());
                    if let Some(each) = &rule.each {
                        ensure!(
                            pattern
                                .capture_names()
                                .flatten()
                                .any(|name| name == each.group),
                            "{at}: missing group {}",
                            each.group
                        );
                        ensure!(
                            attrs.contains_key(each.field.as_str()),
                            "{at}: unknown attribute {}",
                            each.field
                        );
                    }
                    for name in pattern.capture_names().flatten() {
                        if Some(name) == each_group {
                            continue;
                        }
                        ensure!(attrs.contains_key(name), "{at}: unknown attribute {name}");
                    }
                    for field in rule.fields.keys() {
                        ensure!(
                            attrs.contains_key(field.as_str()),
                            "{at}: unknown attribute {field}"
                        );
                    }
                    let split = match &rule.each {
                        None => None,
                        Some(each) => Some(
                            Regex::new(each.split.as_deref().unwrap_or(DEFAULT_SPLIT))
                                .map_err(|e| anyhow!("{at}: split does not compile: {e}"))?,
                        ),
                    };
                    let item = match rule.each.as_ref().and_then(|e| e.item.as_deref()) {
                        None => None,
                        Some(item) => Some(
                            Regex::new(&format!("^(?:{item})$"))
                                .map_err(|e| anyhow!("{at}: item does not compile: {e}"))?,
                        ),
                    };
                    rules.push(CompiledRule {
                        rule,
                        pattern,
                        split,
                        item,
                    });
                }
            }
        }
        types.push(CompiledType { decl, attrs, rules });
    }
    Ok(CompiledClaims {
        types,
        has_claim_rules,
    })
}

fn parse_quantity(text: &str) -> Option<serde_json::Number> {
    let text = text.trim();
    if let Ok(value) = text.parse::<i64>() {
        return Some(serde_json::Number::from(value));
    }
    text.parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
        .and_then(serde_json::Number::from_f64)
}

fn coerce(
    decl: &TypeDecl,
    attr: &AttributeDecl,
    raw: String,
    doc_id: &str,
    rule_id: &str,
) -> Result<ClaimValue> {
    if attr.kind == AttributeType::Quantity {
        let number = parse_quantity(&raw).ok_or_else(|| {
            anyhow!(
                "claim type {} rule {}: attribute {} in {} is not a number: {raw:?}",
                decl.name,
                rule_id,
                attr.name,
                doc_id
            )
        })?;
        return Ok(ClaimValue::Number(number));
    }
    Ok(ClaimValue::Text(raw))
}

fn metadata_values(doc: &Document, field: &str) -> Vec<String> {
    let Some(raw) = doc.metadata.get(field) else {
        return Vec::new();
    };
    if raw.trim_start().starts_with('[')
        && let Ok(serde_json::Value::Array(items)) = serde_json::from_str::<serde_json::Value>(raw)
    {
        return items
            .into_iter()
            .filter_map(|item| match item {
                serde_json::Value::String(value) => Some(value),
                serde_json::Value::Number(value) => Some(value.to_string()),
                serde_json::Value::Bool(value) => Some(value.to_string()),
                _ => None,
            })
            .collect();
    }
    vec![raw.clone()]
}

fn admits(doc: &Document, filter: &BTreeMap<String, Vec<String>>) -> bool {
    filter.iter().all(|(field, accepted)| {
        metadata_values(doc, field)
            .iter()
            .any(|held| accepted.iter().any(|value| value == held))
    })
}

fn fold_identity(value: &str) -> String {
    value
        .chars()
        .flat_map(char::to_lowercase)
        .filter(|ch| ch.is_alphanumeric() || *ch == '_')
        .collect()
}

/// Derive every record and the unread document list for one sealed revision.
pub(crate) fn derive(recipe: &Recipe, docs: &[Document]) -> Result<StoredClaims> {
    let compiled = compile(recipe)?;
    if compiled.types.is_empty() {
        return Ok(StoredClaims::default());
    }
    let doc_hashes: Vec<String> = docs.iter().map(digest).collect();
    let mut records = Vec::new();
    let mut read_docs = BTreeSet::new();

    // Metadata entity records, deduplicated by type and folded identity.
    let mut seen_entities: BTreeSet<(String, String)> = BTreeSet::new();
    for ty in &compiled.types {
        if ty.decl.kind != TypeKind::Entity {
            continue;
        }
        let source = ty.decl.source.as_ref().expect("compiled source");
        for doc in docs {
            if recipe.deferred.contains(&doc.id) {
                continue;
            }
            for key in &source.metadata {
                for value in metadata_values(doc, key) {
                    let mut attributes = BTreeMap::new();
                    for (name, reader) in &source.attributes {
                        let attr = ty.attrs[name.as_str()];
                        let raw = match reader {
                            FieldReader::Value => value.clone(),
                            FieldReader::Field => key.clone(),
                        };
                        let context = format!("metadata:{key}");
                        let coerced = coerce(ty.decl, attr, raw, &doc.id, &context)?;
                        attributes.insert(name.clone(), coerced);
                    }
                    let identity = ty
                        .decl
                        .identity
                        .iter()
                        .map(|name| {
                            let value = attributes
                                .get(name)
                                .map(|value| match value {
                                    ClaimValue::Text(text) => text.clone(),
                                    ClaimValue::Number(number) => number.to_string(),
                                })
                                .unwrap_or_default();
                            fold_identity(&value)
                        })
                        .collect::<Vec<_>>()
                        .join("\x1f");
                    if !seen_entities.insert((ty.decl.name.clone(), identity.clone())) {
                        continue;
                    }
                    records.push(StoredClaim {
                        id: format!("entity:{}:{identity}", ty.decl.name),
                        kind: ty.decl.name.clone(),
                        rule_id: format!("metadata:{key}"),
                        attributes,
                        citations: Vec::new(),
                        entity: true,
                        identity: Some(identity),
                    });
                }
            }
        }
    }

    // Claim records read by rule, with same-type longer-span suppression.
    for ty in &compiled.types {
        if ty.decl.kind != TypeKind::Claim {
            continue;
        }
        let mut seen: Vec<BTreeSet<(String, usize, usize, String)>> =
            vec![BTreeSet::new(); ty.rules.len()];
        for (doc_index, doc) in docs.iter().enumerate() {
            if recipe.deferred.contains(&doc.id) {
                continue;
            }
            let admitted: Vec<usize> = ty
                .rules
                .iter()
                .enumerate()
                .filter(|(_, compiled_rule)| admits(doc, &compiled_rule.rule.documents))
                .map(|(index, _)| index)
                .collect();
            if admitted.is_empty() {
                continue;
            }
            read_docs.insert(doc.id.clone());
            let spans: Vec<Vec<(usize, usize)>> = admitted
                .iter()
                .map(|&index| {
                    ty.rules[index]
                        .pattern
                        .find_iter(&doc.text)
                        .map(|m| (m.start(), m.end()))
                        .collect()
                })
                .collect();
            for &rule_index in &admitted {
                let compiled_rule = &ty.rules[rule_index];
                let rule = compiled_rule.rule;
                for caps in compiled_rule.pattern.captures_iter(&doc.text) {
                    let m = caps.get(0).expect("group 0");
                    let start = m.start();
                    let end = m.end();
                    let contained = admitted
                        .iter()
                        .enumerate()
                        .any(|(other_pos, &other_index)| {
                            if other_index == rule_index {
                                return false;
                            }
                            spans[other_pos]
                                .iter()
                                .any(|&(s, e)| s <= start && end <= e && (e - s) > (end - start))
                        });
                    if contained {
                        continue;
                    }
                    let quote = m.as_str();
                    let items: Vec<Option<String>> = match &rule.each {
                        Some(each) => {
                            let group = caps.name(&each.group).ok_or_else(|| {
                                anyhow!(
                                    "claim type {} rule {}: missing group {} in {}",
                                    ty.decl.name,
                                    rule.id,
                                    each.group,
                                    doc.id
                                )
                            })?;
                            let split = compiled_rule.split.as_ref().expect("compiled split");
                            let mut items = Vec::new();
                            for segment in split.split(group.as_str()) {
                                let segment = segment.trim();
                                if segment.is_empty() {
                                    continue;
                                }
                                match &compiled_rule.item {
                                    None => items.push(Some(segment.to_string())),
                                    Some(item) => {
                                        if let Some(found) = item.captures(segment) {
                                            let value = found
                                                .name("value")
                                                .unwrap_or_else(|| found.get(0).expect("group 0"))
                                                .as_str()
                                                .trim()
                                                .to_string();
                                            items.push(Some(value));
                                        }
                                    }
                                }
                            }
                            if items.is_empty() {
                                continue;
                            }
                            items
                        }
                        None => vec![None],
                    };
                    for item in items {
                        let marker = (doc.id.clone(), start, end, item.clone().unwrap_or_default());
                        if !seen[rule_index].insert(marker) {
                            continue;
                        }
                        let mut attributes = BTreeMap::new();
                        for name in compiled_rule.pattern.capture_names().flatten() {
                            if rule.each.as_ref().is_some_and(|each| each.group == name) {
                                continue;
                            }
                            if let Some(value) = caps
                                .name(name)
                                .map(|m| m.as_str().trim())
                                .filter(|value| !value.is_empty())
                            {
                                let attr = ty.attrs[name];
                                attributes.insert(
                                    name.to_string(),
                                    coerce(ty.decl, attr, value.to_string(), &doc.id, &rule.id)?,
                                );
                            }
                        }
                        for (name, value) in &rule.fields {
                            let attr = ty.attrs[name.as_str()];
                            attributes.insert(
                                name.clone(),
                                coerce(ty.decl, attr, value.clone(), &doc.id, &rule.id)?,
                            );
                        }
                        if let (Some(each), Some(value)) = (&rule.each, &item) {
                            let attr = ty.attrs[each.field.as_str()];
                            attributes.insert(
                                each.field.clone(),
                                coerce(ty.decl, attr, value.clone(), &doc.id, &rule.id)?,
                            );
                        }
                        let char_start = doc.text[..start].chars().count();
                        let char_end = char_start + quote.chars().count();
                        let id = match &item {
                            Some(value) => format!(
                                "{}:{}:{}:{char_start}:{char_end}:{value}",
                                ty.decl.name, rule.id, doc.id
                            ),
                            None => format!(
                                "{}:{}:{}:{char_start}:{char_end}",
                                ty.decl.name, rule.id, doc.id
                            ),
                        };
                        records.push(StoredClaim {
                            id,
                            kind: ty.decl.name.clone(),
                            rule_id: rule.id.clone(),
                            attributes,
                            citations: vec![ClaimLocator {
                                document: doc.id.clone(),
                                record_hash: doc_hashes[doc_index].clone(),
                                start: char_start,
                                end: char_end,
                                quote_hash: hash(quote.as_bytes()),
                            }],
                            entity: false,
                            identity: None,
                        });
                    }
                }
            }
        }
    }

    records.sort_by(|a, b| a.kind.cmp(&b.kind).then_with(|| a.id.cmp(&b.id)));
    let mut unread: Vec<String> = docs
        .iter()
        .filter(|doc| {
            recipe.deferred.contains(&doc.id)
                || (compiled.has_claim_rules && !read_docs.contains(&doc.id))
        })
        .map(|doc| doc.id.clone())
        .collect();
    unread.sort();
    unread.dedup();
    Ok(StoredClaims { records, unread })
}

/// Validate a stored claims layer against its recipe and pinned documents, and
/// bind every locator to the revision that holds it.
pub(crate) fn load_stored(
    stored: &StoredClaims,
    recipe: &Recipe,
    docs: &[Document],
    at: &CorpusRef,
) -> Result<ClaimsLayer> {
    let compiled = compile(recipe)?;
    let types: BTreeMap<&str, &CompiledType<'_>> = compiled
        .types
        .iter()
        .map(|ty| (ty.decl.name.as_str(), ty))
        .collect();
    let doc_by_id: BTreeMap<&str, &Document> =
        docs.iter().map(|doc| (doc.id.as_str(), doc)).collect();
    let mut records = Vec::with_capacity(stored.records.len());
    for record in &stored.records {
        let ty = types
            .get(record.kind.as_str())
            .with_context(|| format!("unknown claim type {}", record.kind))?;
        if record.entity {
            ensure!(
                ty.decl.kind == TypeKind::Entity,
                "entity flag disagrees with type {}",
                record.kind
            );
            ensure!(
                record.citations.is_empty(),
                "entity {} must not carry text citations",
                record.id
            );
            let key = record
                .rule_id
                .strip_prefix("metadata:")
                .context("entity rule id is not a metadata source")?;
            ensure!(
                ty.decl
                    .source
                    .as_ref()
                    .is_some_and(|source| source.metadata.iter().any(|m| m == key)),
                "entity {} names an undeclared metadata source",
                record.id
            );
            ensure!(
                record.identity.is_some(),
                "entity {} has no identity",
                record.id
            );
        } else {
            ensure!(
                ty.decl.kind == TypeKind::Claim,
                "claim flag disagrees with type {}",
                record.kind
            );
            ensure!(
                ty.rules.iter().any(|rule| rule.rule.id == record.rule_id),
                "claim {} names unknown rule {}",
                record.id,
                record.rule_id
            );
            ensure!(
                !record.citations.is_empty(),
                "claim {} has no citation",
                record.id
            );
        }
        for (name, value) in &record.attributes {
            let attr = ty
                .attrs
                .get(name.as_str())
                .with_context(|| format!("record {} names unknown attribute {name}", record.id))?;
            match (attr.kind, value) {
                (AttributeType::Quantity, ClaimValue::Number(_)) => {}
                (AttributeType::Quantity, ClaimValue::Text(_)) => {
                    ensure!(
                        false,
                        "record {} attribute {name} is not a number",
                        record.id
                    )
                }
                (_, ClaimValue::Text(_)) => {}
                (_, ClaimValue::Number(_)) => {
                    ensure!(false, "record {} attribute {name} is not text", record.id)
                }
            }
        }
        let mut citations = Vec::with_capacity(record.citations.len());
        for locator in &record.citations {
            let doc = doc_by_id
                .get(locator.document.as_str())
                .with_context(|| format!("citation names unknown document {}", locator.document))?;
            ensure!(
                locator.record_hash == digest(doc),
                "citation record hash disagrees with {}",
                locator.document
            );
            let quote = crate::span(doc, locator.start, locator.end)
                .with_context(|| format!("citation span outside {}", locator.document))?;
            ensure!(
                hash(quote.as_bytes()) == locator.quote_hash,
                "citation quote hash disagrees with {}",
                locator.document
            );
            citations.push(Citation {
                at: at.clone(),
                document: locator.document.clone(),
                record_hash: locator.record_hash.clone(),
                start: locator.start,
                end: locator.end,
                quote_hash: locator.quote_hash.clone(),
            });
        }
        records.push(ClaimRecord {
            id: record.id.clone(),
            r#type: record.kind.clone(),
            rule_id: record.rule_id.clone(),
            attributes: record.attributes.clone(),
            citations,
            entity: record.entity,
            identity: record.identity.clone(),
        });
    }
    for id in &stored.unread {
        ensure!(
            doc_by_id.contains_key(id.as_str()),
            "unread document {id} is not held"
        );
    }
    Ok(ClaimsLayer {
        records,
        unread: stored.unread.clone(),
    })
}
