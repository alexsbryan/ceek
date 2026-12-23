use anyhow::{Context, Result, ensure};
use ceek_records::{Finding, Ontology, Reader};
use corpus_protocol::{Custody, Document, Fact, Refusal};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    pub corpus: String,
    pub scope: String,
    pub custody: Custody,
    pub split_headings: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) parent: Option<corpus_protocol::CorpusRef>,
    /// Known inputs awaiting a read. They remain in the coverage denominator.
    #[serde(default)]
    pub deferred: std::collections::BTreeSet<String>,
    pub ontology: Ontology,
    #[serde(default)]
    pub rules: Vec<Rule>,
    /// Typed claim and metadata entity declarations, additive to the fact
    /// rules above. Omitted from serialization when empty so existing recipes
    /// and their revisions stay unchanged.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub types: Vec<TypeDecl>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub descriptions: BTreeMap<String, String>,
    /// Bound by the host before reading. No endpoint or credential in the package.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) model_reader: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub field: String,
    pub pattern: String,
    pub subject: String,
}

/// One typed declaration: a claim read from text by rules, or an entity
/// projected from document metadata lists.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TypeDecl {
    pub name: String,
    pub kind: TypeKind,
    #[serde(default)]
    pub attributes: Vec<AttributeDecl>,
    /// Attribute names that identify an entity; folded and deduplicated.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub identity: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<MetadataSource>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<ClaimRule>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TypeKind {
    Claim,
    Entity,
}

/// A named typed attribute on a claim or entity type.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct AttributeDecl {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: AttributeType,
    /// Target type of a `ref` attribute.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<String>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AttributeType {
    Text,
    Quantity,
    Ref,
}

/// Entity records come from one or more document metadata lists.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct MetadataSource {
    pub metadata: Vec<String>,
    /// Declared attribute -> reader over each metadata value.
    #[serde(default)]
    pub attributes: BTreeMap<String, FieldReader>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FieldReader {
    Value,
    Field,
}

/// One fixed form a claim type is read from. Named groups fill the declared
/// attributes of the same name; `each` expands one group into one record per
/// matching item.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ClaimRule {
    pub id: String,
    pub pattern: String,
    /// Attribute -> fixed value every record this rule reads takes.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub fields: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub each: Option<EachDecl>,
    /// Document metadata field -> accepted values. Every listed field must
    /// hold one accepted value; absent or empty admits every document.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub documents: BTreeMap<String, Vec<String>>,
}

/// List expansion for one named capture group of a claim rule.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct EachDecl {
    pub group: String,
    pub field: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub split: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
}

impl Recipe {
    pub fn load(path: &Path) -> Result<Self> {
        Ok(serde_json::from_slice(
            &fs::read(path).with_context(|| format!("recipe {}", path.display()))?,
        )?)
    }
    /// Read a directory of Markdown files, or one explicit `.jsonl` file whose
    /// records carry `id`, `content` and `url`. Other string, bool and integer
    /// fields become metadata, kept as written. Missing or blank required fields,
    /// nested fields, repeated keys, numbers that are not exact integers and
    /// duplicate IDs are refused with the record's line number.
    pub fn sources(&self, dir: &Path) -> Result<Vec<Document>> {
        let meta = fs::metadata(dir).with_context(|| format!("source {}", dir.display()))?;
        if meta.is_file() {
            ensure!(
                dir.extension().is_some_and(|e| e == "jsonl"),
                "unsupported source {}",
                dir.display()
            );
            return self.jsonl_sources(dir);
        }
        ensure!(meta.is_dir(), "unsupported source {}", dir.display());
        let mut docs = Vec::new();
        for entry in fs::read_dir(dir).with_context(|| format!("source {}", dir.display()))? {
            let file = entry?;
            let name = file
                .file_name()
                .into_string()
                .map_err(|_| anyhow::anyhow!("non-UTF8 source name"))?;
            ensure!(
                file.file_type()?.is_file() && name.ends_with(".md"),
                "unsupported source {name}"
            );
            let text = fs::read_to_string(file.path())?;
            let mut add = |id: String, text: &str| {
                docs.push(Document {
                    origin: format!("{}/{}", self.corpus, name),
                    id,
                    metadata: BTreeMap::new(),
                    custody: self.custody.clone(),
                    text: text.to_string(),
                });
            };
            if self.split_headings {
                ensure!(text.starts_with("# "), "missing initial heading in {name}");
                let mut starts = std::iter::once(0)
                    .chain(text.match_indices("\n# ").map(|(i, _)| i + 1))
                    .peekable();
                let mut section = 0;
                while let Some(start) = starts.next() {
                    section += 1;
                    add(
                        format!("{name}#{section:04}"),
                        &text[start..*starts.peek().unwrap_or(&text.len())],
                    );
                }
            } else {
                add(name.clone(), &text)
            }
        }
        docs.sort_by(|a, b| a.id.cmp(&b.id));
        ensure!(!docs.is_empty(), "no documents in {}", dir.display());
        Ok(docs)
    }

    fn jsonl_sources(&self, path: &Path) -> Result<Vec<Document>> {
        ensure!(
            !self.split_headings,
            "split_headings is incompatible with jsonl source {}",
            path.display()
        );
        let raw = fs::read_to_string(path).with_context(|| format!("source {}", path.display()))?;
        let list_fields: BTreeSet<&str> = self
            .types
            .iter()
            .filter(|decl| decl.kind == TypeKind::Entity)
            .filter_map(|decl| decl.source.as_ref())
            .flat_map(|source| source.metadata.iter().map(String::as_str))
            .collect();
        let mut docs = Vec::new();
        let mut seen = BTreeMap::new();
        for (index, line) in raw.lines().enumerate() {
            let number = index + 1;
            let bad = |why: String| anyhow::anyhow!("{} line {number}: {why}", path.display());
            if line.trim().is_empty() {
                return Err(bad("empty record".into()));
            }
            let value: serde_json::Value =
                serde_json::from_str(line).map_err(|e| bad(format!("invalid JSON: {e}")))?;
            let record = value
                .as_object()
                .ok_or_else(|| bad("record is not an object".into()))?;
            // `serde_json::Map` keeps only the last of a repeated key, so the
            // line is read again for its keys in source order.
            let Keys(keys) =
                serde_json::from_str(line).map_err(|e| bad(format!("invalid JSON: {e}")))?;
            let mut names = std::collections::BTreeSet::new();
            if let Some(key) = keys.iter().find(|k| !names.insert(k.as_str())) {
                return Err(bad(format!("duplicate key {key}")));
            }
            let required = |key: &str| -> Result<&str> {
                match record.get(key) {
                    Some(serde_json::Value::String(s)) if !s.trim().is_empty() => Ok(s),
                    Some(serde_json::Value::String(_)) => Err(bad(format!("empty {key}"))),
                    Some(_) => Err(bad(format!("{key} is not a string"))),
                    None => Err(bad(format!("missing {key}"))),
                }
            };
            let id = required("id")?.to_string();
            let text = required("content")?.to_string();
            let origin = required("url")?.to_string();
            let mut metadata = BTreeMap::new();
            for (key, value) in record {
                if matches!(key.as_str(), "id" | "content" | "url") {
                    continue;
                }
                let scalar = match value {
                    serde_json::Value::String(s) => s.clone(),
                    // serde_json reads a token with a fraction or exponent, and
                    // an integer outside i64/u64, as f64, whose rendering is not
                    // the source text (`1e2` -> `100.0`). An integer it keeps
                    // as i64/u64 renders back to the same digits.
                    serde_json::Value::Number(n) if n.is_i64() || n.is_u64() => n.to_string(),
                    serde_json::Value::Number(_) => {
                        return Err(bad(format!(
                            "number field {key} is not an exact integer; quote it as a string"
                        )));
                    }
                    serde_json::Value::Bool(b) => b.to_string(),
                    serde_json::Value::Null => {
                        return Err(bad(format!("field {key} has no scalar value")));
                    }
                    serde_json::Value::Array(items) => {
                        if !list_fields.contains(key.as_str()) {
                            return Err(bad(format!("nested field {key}")));
                        }
                        let mut values = Vec::with_capacity(items.len());
                        for item in items {
                            let value = match item {
                                serde_json::Value::String(s) => s.clone(),
                                serde_json::Value::Number(n) if n.is_i64() || n.is_u64() => {
                                    n.to_string()
                                }
                                serde_json::Value::Bool(b) => b.to_string(),
                                serde_json::Value::Number(_) => {
                                    return Err(bad(format!(
                                        "number field {key} is not an exact integer; quote it as a string"
                                    )));
                                }
                                serde_json::Value::Null => {
                                    return Err(bad(format!("field {key} has no scalar value")));
                                }
                                serde_json::Value::Array(_) | serde_json::Value::Object(_) => {
                                    return Err(bad(format!("nested field {key}")));
                                }
                            };
                            values.push(value);
                        }
                        serde_json::to_string(&values)
                            .map_err(|e| bad(format!("invalid list field {key}: {e}")))?
                    }
                    serde_json::Value::Object(_) => {
                        return Err(bad(format!("nested field {key}")));
                    }
                };
                metadata.insert(key.clone(), scalar);
            }
            if let Some(first) = seen.insert(id.clone(), number) {
                return Err(bad(format!("duplicate id {id} (first on line {first})")));
            }
            docs.push(Document {
                origin,
                id,
                metadata,
                custody: self.custody.clone(),
                text,
            });
        }
        docs.sort_by(|a, b| a.id.cmp(&b.id));
        ensure!(!docs.is_empty(), "no documents in {}", path.display());
        Ok(docs)
    }
    pub(crate) fn compile(&self) -> Result<Patterns<'_>> {
        let mut rules = Vec::new();
        for rule in &self.rules {
            ensure!(
                self.ontology.fields.contains_key(&rule.field),
                "unknown rule field {}",
                rule.field
            );
            let re = Regex::new(&rule.pattern)?;
            ensure!(
                re.capture_names().flatten().any(|s| s == "value"),
                "rule {} has no value capture",
                rule.field
            );
            for part in rule.subject.split('$').skip(1) {
                let (name, _) = part
                    .strip_prefix('{')
                    .and_then(|p| p.split_once('}'))
                    .context("use braced subject captures")?;
                ensure!(
                    re.capture_names().flatten().any(|n| n == name),
                    "unknown subject capture {name}"
                );
            }
            rules.push((rule, re));
        }
        crate::claims::compile(self)?;
        Ok(Patterns {
            ontology: &self.ontology,
            rules,
        })
    }
}
/// The keys of one JSON object, repeats included, in source order.
struct Keys(Vec<String>);
impl<'de> Deserialize<'de> for Keys {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Visit;
        impl<'de> serde::de::Visitor<'de> for Visit {
            type Value = Keys;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a JSON object")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Keys, A::Error> {
                let mut keys = Vec::new();
                while let Some((key, serde::de::IgnoredAny)) = map.next_entry::<String, _>()? {
                    keys.push(key);
                }
                Ok(Keys(keys))
            }
        }
        d.deserialize_map(Visit)
    }
}
pub(crate) struct Patterns<'a> {
    ontology: &'a Ontology,
    rules: Vec<(&'a Rule, Regex)>,
}
impl Reader for Patterns<'_> {
    fn read(&self, doc: &Document) -> Result<Vec<Finding>, Refusal> {
        let mut found = Vec::new();
        for (rule, re) in &self.rules {
            for caps in re.captures_iter(&doc.text) {
                let m = caps.get(0).unwrap();
                for part in rule.subject.split('$').skip(1) {
                    let key = part[1..].split_once('}').expect("compiled capture").0;
                    if caps.name(key).is_none() {
                        return Err(Refusal::Invalid(format!("missing {key} in {}", doc.id)));
                    }
                }
                let mut name = String::new();
                caps.expand(&rule.subject, &mut name);
                let value = caps
                    .name("value")
                    .ok_or_else(|| Refusal::Invalid(format!("missing value in {}", doc.id)))?
                    .as_str();
                if name.trim().is_empty() || value.trim().is_empty() {
                    return Err(Refusal::Invalid(format!("empty fact in {}", doc.id)));
                }
                let start = doc.text[..m.start()].chars().count();
                let fact = Fact {
                    field: rule.field.clone(),
                    subject: self.ontology.resolve(&name),
                    value: value.to_string(),
                };
                found.push(Finding {
                    fact,
                    start,
                    end: start + m.as_str().chars().count(),
                });
            }
        }
        Ok(found)
    }
}
