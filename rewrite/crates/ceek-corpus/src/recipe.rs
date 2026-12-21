use anyhow::{Context, Result, ensure};
use ceek_records::{Finding, Ontology, Reader};
use corpus_protocol::{Custody, Document, Fact, Refusal};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, path::Path};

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

impl Recipe {
    pub fn load(path: &Path) -> Result<Self> {
        Ok(serde_json::from_slice(
            &fs::read(path).with_context(|| format!("recipe {}", path.display()))?,
        )?)
    }
    pub fn sources(&self, dir: &Path) -> Result<Vec<Document>> {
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
        Ok(Patterns {
            ontology: &self.ontology,
            rules,
        })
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
