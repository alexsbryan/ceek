//! Explicit entity and relation rulings scoped to one pinned corpus revision.
//!
//! A reading may leave names ambiguous (two people called John Anderson),
//! speakers distinct from claim holders, and typed links backed either by a
//! quoted span or by a document field. This module stores those rulings as
//! immutable, serializable values bound to one [`CorpusRef`]. It never asks a
//! model or touches storage.
//!
//! Distinct concepts stay in distinct fields: canonical subjects, aliases,
//! claim holders, statement speakers, typed edges, evidence locators,
//! disagreements and superseded decisions. Resolution refuses cycles and
//! stale pins, and a field-only locator has no quote to invent.
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::{format, string::String, vec::Vec};
use corpus_protocol::{CorpusRef, Refusal};
use serde::{Deserialize, Serialize};

/// Declared subject kinds, relation kinds and single-valued relation kinds.
///
/// An undeclared subject or relation kind is refused by name rather than
/// treated as an empty link. A relation kind in `single_valued` may have only
/// one target per `(kind, from)`; conflicting targets are kept and reported
/// as a [`Disagreement`].
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Kinds {
    #[serde(default)]
    pub subjects: BTreeSet<String>,
    #[serde(default)]
    pub relations: BTreeSet<String>,
    #[serde(default)]
    pub single_valued: BTreeSet<String>,
}

/// One canonical subject in a resolved identity set.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(deny_unknown_fields)]
pub struct Subject {
    pub id: String,
    pub kind: String,
    pub name: String,
}

/// An explicit subject declaration. `subject` is the canonical subject id.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct EntityDecision {
    pub at: CorpusRef,
    pub id: String,
    pub subject: String,
    pub kind: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supersedes: Option<String>,
}

/// An explicit alias naming one canonical subject.
///
/// Aliases are single-step rulings: no alias may name another alias, and a
/// cycle or chain is refused.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct AliasDecision {
    pub at: CorpusRef,
    pub id: String,
    pub subject: String,
    pub alias: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supersedes: Option<String>,
}

/// A quoted span in a pinned document. Offsets are Unicode scalar offsets.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(deny_unknown_fields)]
pub struct QuoteLocator {
    pub document: String,
    pub start: usize,
    pub end: usize,
    pub quote: String,
}

/// A document field that states a link without quoting a span.
///
/// This variant deliberately has no `quote`, `start` or `end` field, so a
/// field-only link can never manufacture a quotation.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(deny_unknown_fields)]
pub struct FieldLocator {
    pub document: String,
    pub field: String,
    pub value: String,
}

/// Where a decision's evidence lives in the pinned corpus.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceLocator {
    Quote(QuoteLocator),
    Field(FieldLocator),
}

impl EvidenceLocator {
    /// The verbatim quotation, or `None` for a field-only link.
    pub fn quote(&self) -> Option<&str> {
        match self {
            Self::Quote(q) => Some(&q.quote),
            Self::Field(_) => None,
        }
    }

    /// The pinned document id the evidence points into.
    pub fn document(&self) -> &str {
        match self {
            Self::Quote(q) => &q.document,
            Self::Field(f) => &f.document,
        }
    }

    /// Refuse an empty or inconsistent locator.
    pub fn validate(&self) -> Result<(), Refusal> {
        match self {
            Self::Quote(q) => {
                if q.document.trim().is_empty() || q.quote.is_empty() {
                    return Err(Refusal::Invalid(
                        "quote locator needs a document and a non-empty quote".into(),
                    ));
                }
                if q.end <= q.start || q.end - q.start != q.quote.chars().count() {
                    return Err(Refusal::Invalid(format!(
                        "quote locator {} has inconsistent span {}..{} for {} characters",
                        q.document,
                        q.start,
                        q.end,
                        q.quote.chars().count()
                    )));
                }
                Ok(())
            }
            Self::Field(f) => {
                if f.document.trim().is_empty() || f.field.trim().is_empty() || f.value.is_empty() {
                    return Err(Refusal::Invalid(
                        "field locator needs a document, field and non-empty value".into(),
                    ));
                }
                Ok(())
            }
        }
    }
}

/// A subject holding a claim. This is not a speaker attribution.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct HolderDecision {
    pub at: CorpusRef,
    pub id: String,
    pub subject: String,
    pub claim: String,
    pub evidence: EvidenceLocator,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supersedes: Option<String>,
}

/// A subject speaking a statement. This is not a claim holder.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SpeakerDecision {
    pub at: CorpusRef,
    pub id: String,
    pub subject: String,
    pub statement: String,
    pub evidence: EvidenceLocator,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supersedes: Option<String>,
}

/// A typed edge between two canonical subjects.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(deny_unknown_fields)]
pub struct TypedEdge {
    pub kind: String,
    pub from: String,
    pub to: String,
}

/// A typed edge with its evidence locator, pin and supersession link.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct RelationDecision {
    pub at: CorpusRef,
    pub id: String,
    pub edge: TypedEdge,
    pub evidence: EvidenceLocator,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supersedes: Option<String>,
}

impl RelationDecision {
    /// The verbatim quotation, or `None` for a field-only link.
    pub fn quote(&self) -> Option<&str> {
        self.evidence.quote()
    }
}

/// A conflict retained beside the decisions that disagree.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(deny_unknown_fields)]
pub struct Disagreement {
    pub at: CorpusRef,
    pub about: String,
    pub decisions: Vec<String>,
    pub subjects: Vec<String>,
    pub detail: String,
}

/// Any explicit decision, used to retain superseded rulings intact.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Entity(EntityDecision),
    Alias(AliasDecision),
    Holder(HolderDecision),
    Speaker(SpeakerDecision),
    Relation(RelationDecision),
}

impl Decision {
    pub fn id(&self) -> &str {
        match self {
            Self::Entity(d) => &d.id,
            Self::Alias(d) => &d.id,
            Self::Holder(d) => &d.id,
            Self::Speaker(d) => &d.id,
            Self::Relation(d) => &d.id,
        }
    }

    pub fn at(&self) -> &CorpusRef {
        match self {
            Self::Entity(d) => &d.at,
            Self::Alias(d) => &d.at,
            Self::Holder(d) => &d.at,
            Self::Speaker(d) => &d.at,
            Self::Relation(d) => &d.at,
        }
    }

    pub fn supersedes(&self) -> Option<&str> {
        match self {
            Self::Entity(d) => d.supersedes.as_deref(),
            Self::Alias(d) => d.supersedes.as_deref(),
            Self::Holder(d) => d.supersedes.as_deref(),
            Self::Speaker(d) => d.supersedes.as_deref(),
            Self::Relation(d) => d.supersedes.as_deref(),
        }
    }
}

/// A decision that is no longer standing, kept with the decision that replaced it.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SupersededDecision {
    pub at: CorpusRef,
    pub id: String,
    pub by: String,
    pub decision: Decision,
}

/// All explicit subject and relation decisions supplied to [`Identity::resolve`].
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Decisions {
    #[serde(default)]
    pub entities: Vec<EntityDecision>,
    #[serde(default)]
    pub aliases: Vec<AliasDecision>,
    #[serde(default)]
    pub holders: Vec<HolderDecision>,
    #[serde(default)]
    pub speakers: Vec<SpeakerDecision>,
    #[serde(default)]
    pub relations: Vec<RelationDecision>,
}

/// What an exact name lookup found.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum NameResolution {
    Unique(String),
    Ambiguous(Vec<String>),
    Unknown,
}

/// Immutable, serializable identity and relation decisions for one pin.
///
/// `subjects` holds canonical subjects; `aliases`, `holders`, `speakers` and
/// `edges` hold standing decisions; `disagreements` retain conflicts; and
/// `superseded` retains replaced decisions separately from standing ones.
/// Every field is ordered deterministically, so replay from reordered input
/// produces the same value.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Identity {
    pub at: CorpusRef,
    pub subjects: BTreeMap<String, Subject>,
    pub aliases: Vec<AliasDecision>,
    pub holders: Vec<HolderDecision>,
    pub speakers: Vec<SpeakerDecision>,
    pub edges: Vec<RelationDecision>,
    pub disagreements: Vec<Disagreement>,
    pub superseded: Vec<SupersededDecision>,
}

fn check_pin(decision_at: &CorpusRef, at: &CorpusRef, id: &str, what: &str) -> Result<(), Refusal> {
    if decision_at != at {
        return Err(Refusal::Invalid(format!(
            "stale {what} decision {id}: pinned to {}@{} but resolving at {}@{}",
            decision_at.corpus, decision_at.revision, at.corpus, at.revision
        )));
    }
    Ok(())
}

fn require_id(id: &str, what: &str) -> Result<(), Refusal> {
    if id.trim().is_empty() {
        return Err(Refusal::Invalid(format!("{what} decision has an empty id")));
    }
    Ok(())
}

impl Identity {
    /// Validate and resolve explicit decisions for exactly `at`.
    ///
    /// Every decision must carry `at`; one stale decision refuses the whole
    /// set. Duplicate decision ids, unknown subject or relation kinds, unbound
    /// subject references, alias chains or cycles, supersession cycles and
    /// malformed evidence locators are refused. Conflicts are not dropped:
    /// both sides stay in the standing lists and are also recorded in
    /// `disagreements`.
    pub fn resolve(at: &CorpusRef, decisions: &Decisions, kinds: &Kinds) -> Result<Self, Refusal> {
        let mut all: BTreeMap<String, Decision> = BTreeMap::new();
        let mut add = |decision: Decision| -> Result<(), Refusal> {
            let id = String::from(decision.id());
            if all.insert(id.clone(), decision).is_some() {
                return Err(Refusal::Invalid(format!("duplicate decision id {id}")));
            }
            Ok(())
        };

        for d in &decisions.entities {
            check_pin(&d.at, at, &d.id, "entity")?;
            require_id(&d.id, "entity")?;
            if d.subject.trim().is_empty() || d.name.trim().is_empty() {
                return Err(Refusal::Invalid(format!(
                    "entity decision {} needs a subject and a name",
                    d.id
                )));
            }
            if !kinds.subjects.contains(&d.kind) {
                return Err(Refusal::Unknown(d.kind.clone()));
            }
            add(Decision::Entity(d.clone()))?;
        }
        for d in &decisions.aliases {
            check_pin(&d.at, at, &d.id, "alias")?;
            require_id(&d.id, "alias")?;
            if d.subject.trim().is_empty() || d.alias.trim().is_empty() {
                return Err(Refusal::Invalid(format!(
                    "alias decision {} needs a subject and an alias",
                    d.id
                )));
            }
            add(Decision::Alias(d.clone()))?;
        }
        for d in &decisions.holders {
            check_pin(&d.at, at, &d.id, "holder")?;
            require_id(&d.id, "holder")?;
            if d.subject.trim().is_empty() || d.claim.trim().is_empty() {
                return Err(Refusal::Invalid(format!(
                    "holder decision {} needs a subject and a claim",
                    d.id
                )));
            }
            d.evidence.validate()?;
            add(Decision::Holder(d.clone()))?;
        }
        for d in &decisions.speakers {
            check_pin(&d.at, at, &d.id, "speaker")?;
            require_id(&d.id, "speaker")?;
            if d.subject.trim().is_empty() || d.statement.trim().is_empty() {
                return Err(Refusal::Invalid(format!(
                    "speaker decision {} needs a subject and a statement",
                    d.id
                )));
            }
            d.evidence.validate()?;
            add(Decision::Speaker(d.clone()))?;
        }
        for d in &decisions.relations {
            check_pin(&d.at, at, &d.id, "relation")?;
            require_id(&d.id, "relation")?;
            if d.edge.from.trim().is_empty() || d.edge.to.trim().is_empty() {
                return Err(Refusal::Invalid(format!(
                    "relation decision {} needs both endpoints",
                    d.id
                )));
            }
            if !kinds.relations.contains(&d.edge.kind) {
                return Err(Refusal::Unknown(d.edge.kind.clone()));
            }
            d.evidence.validate()?;
            add(Decision::Relation(d.clone()))?;
        }

        // Supersession: one superseder per target, existing target, no cycles.
        let mut superseded_by: BTreeMap<String, String> = BTreeMap::new();
        for (id, decision) in &all {
            let Some(target) = decision.supersedes() else {
                continue;
            };
            if target.trim().is_empty() {
                return Err(Refusal::Invalid(format!(
                    "decision {id} supersedes an empty id"
                )));
            }
            if !all.contains_key(target) {
                return Err(Refusal::Invalid(format!(
                    "decision {id} supersedes unknown decision {target}"
                )));
            }
            if target == id {
                return Err(Refusal::Invalid(format!(
                    "supersession cycle at decision {id}"
                )));
            }
            if let Some(existing) = superseded_by.insert(String::from(target), id.clone()) {
                return Err(Refusal::Invalid(format!(
                    "decision {target} is superseded by both {existing} and {id}"
                )));
            }
        }
        for start in all.keys() {
            let mut seen = BTreeSet::new();
            let mut cursor = start.as_str();
            while let Some(next) = all[cursor].supersedes() {
                if !seen.insert(cursor) {
                    return Err(Refusal::Invalid(format!(
                        "supersession cycle at decision {cursor}"
                    )));
                }
                cursor = next;
            }
            if !seen.insert(cursor) {
                return Err(Refusal::Invalid(format!(
                    "supersession cycle at decision {cursor}"
                )));
            }
        }

        let standing: BTreeSet<String> = all
            .keys()
            .filter(|id| !superseded_by.contains_key(*id))
            .cloned()
            .collect();
        let superseded = superseded_by
            .into_iter()
            .map(|(id, by)| SupersededDecision {
                at: at.clone(),
                id: id.clone(),
                by,
                decision: all[&id].clone(),
            })
            .collect::<Vec<_>>();

        // Canonical subjects come from standing entity decisions.
        let mut subjects: BTreeMap<String, Subject> = BTreeMap::new();
        for id in &standing {
            if let Decision::Entity(e) = &all[id] {
                let subject = Subject {
                    id: e.subject.clone(),
                    kind: e.kind.clone(),
                    name: e.name.clone(),
                };
                if subjects.insert(e.subject.clone(), subject).is_some() {
                    return Err(Refusal::Invalid(format!("duplicate subject {}", e.subject)));
                }
            }
        }

        let mut aliases = Vec::new();
        let mut holders = Vec::new();
        let mut speakers = Vec::new();
        let mut edges = Vec::new();
        for id in &standing {
            match &all[id] {
                Decision::Entity(_) => {}
                Decision::Alias(a) => {
                    if !subjects.contains_key(&a.subject) {
                        return Err(Refusal::Invalid(format!(
                            "alias decision {} names unknown subject {}",
                            a.id, a.subject
                        )));
                    }
                    aliases.push(a.clone());
                }
                Decision::Holder(h) => {
                    if !subjects.contains_key(&h.subject) {
                        return Err(Refusal::Invalid(format!(
                            "holder decision {} names unknown subject {}",
                            h.id, h.subject
                        )));
                    }
                    holders.push(h.clone());
                }
                Decision::Speaker(s) => {
                    if !subjects.contains_key(&s.subject) {
                        return Err(Refusal::Invalid(format!(
                            "speaker decision {} names unknown subject {}",
                            s.id, s.subject
                        )));
                    }
                    speakers.push(s.clone());
                }
                Decision::Relation(r) => {
                    if !subjects.contains_key(&r.edge.from) {
                        return Err(Refusal::Invalid(format!(
                            "relation decision {} names unknown subject {}",
                            r.id, r.edge.from
                        )));
                    }
                    if !subjects.contains_key(&r.edge.to) {
                        return Err(Refusal::Invalid(format!(
                            "relation decision {} names unknown subject {}",
                            r.id, r.edge.to
                        )));
                    }
                    edges.push(r.clone());
                }
            }
        }

        // Aliases are single-step: an alias may not name another alias key.
        let alias_keys: BTreeSet<&str> = aliases.iter().map(|a| a.alias.as_str()).collect();
        for a in &aliases {
            if alias_keys.contains(a.subject.as_str()) {
                return Err(Refusal::Invalid(format!(
                    "alias cycle or chain at {} (names {})",
                    a.alias, a.subject
                )));
            }
        }

        aliases.sort_by(|a, b| (&a.alias, &a.subject, &a.id).cmp(&(&b.alias, &b.subject, &b.id)));
        holders.sort_by(|a, b| (&a.claim, &a.subject, &a.id).cmp(&(&b.claim, &b.subject, &b.id)));
        speakers.sort_by(|a, b| {
            (&a.statement, &a.subject, &a.id).cmp(&(&b.statement, &b.subject, &b.id))
        });
        edges.sort_by(|a, b| {
            (&a.edge.kind, &a.edge.from, &a.edge.to, &a.id).cmp(&(
                &b.edge.kind,
                &b.edge.from,
                &b.edge.to,
                &b.id,
            ))
        });

        let mut disagreements = Vec::new();

        // Conflicting aliases name the same alias with different subjects.
        let mut alias_targets: BTreeMap<&str, BTreeMap<&str, Vec<&str>>> = BTreeMap::new();
        for a in &aliases {
            alias_targets
                .entry(a.alias.as_str())
                .or_default()
                .entry(a.subject.as_str())
                .or_default()
                .push(a.id.as_str());
        }
        for (alias, targets) in alias_targets {
            if targets.len() > 1 {
                let subjects: Vec<String> = targets.keys().map(|s| String::from(*s)).collect();
                let mut decisions: Vec<String> = targets
                    .values()
                    .flat_map(|ids| ids.iter().map(|id| String::from(*id)))
                    .collect();
                decisions.sort();
                disagreements.push(Disagreement {
                    at: at.clone(),
                    about: format!("alias:{alias}"),
                    decisions,
                    subjects,
                    detail: String::from("alias names more than one subject"),
                });
            }
        }

        let mut claim_holders: BTreeMap<&str, BTreeMap<&str, Vec<&str>>> = BTreeMap::new();
        for h in &holders {
            claim_holders
                .entry(h.claim.as_str())
                .or_default()
                .entry(h.subject.as_str())
                .or_default()
                .push(h.id.as_str());
        }
        for (claim, holders) in claim_holders {
            if holders.len() > 1 {
                let subjects: Vec<String> = holders.keys().map(|s| String::from(*s)).collect();
                let mut decisions: Vec<String> = holders
                    .values()
                    .flat_map(|ids| ids.iter().map(|id| String::from(*id)))
                    .collect();
                decisions.sort();
                disagreements.push(Disagreement {
                    at: at.clone(),
                    about: format!("holder:{claim}"),
                    decisions,
                    subjects,
                    detail: String::from("claim has more than one holder"),
                });
            }
        }

        let mut statement_speakers: BTreeMap<&str, BTreeMap<&str, Vec<&str>>> = BTreeMap::new();
        for s in &speakers {
            statement_speakers
                .entry(s.statement.as_str())
                .or_default()
                .entry(s.subject.as_str())
                .or_default()
                .push(s.id.as_str());
        }
        for (statement, speakers) in statement_speakers {
            if speakers.len() > 1 {
                let subjects: Vec<String> = speakers.keys().map(|s| String::from(*s)).collect();
                let mut decisions: Vec<String> = speakers
                    .values()
                    .flat_map(|ids| ids.iter().map(|id| String::from(*id)))
                    .collect();
                decisions.sort();
                disagreements.push(Disagreement {
                    at: at.clone(),
                    about: format!("speaker:{statement}"),
                    decisions,
                    subjects,
                    detail: String::from("statement has more than one speaker"),
                });
            }
        }

        // Disputed single-valued links keep both targets and reveal the conflict.
        let mut single: BTreeMap<(&str, &str), BTreeMap<&str, Vec<&str>>> = BTreeMap::new();
        for r in &edges {
            if kinds.single_valued.contains(&r.edge.kind) {
                single
                    .entry((r.edge.kind.as_str(), r.edge.from.as_str()))
                    .or_default()
                    .entry(r.edge.to.as_str())
                    .or_default()
                    .push(r.id.as_str());
            }
        }
        for ((kind, from), targets) in single {
            if targets.len() > 1 {
                let subjects: Vec<String> = targets.keys().map(|s| String::from(*s)).collect();
                let mut decisions: Vec<String> = targets
                    .values()
                    .flat_map(|ids| ids.iter().map(|id| String::from(*id)))
                    .collect();
                decisions.sort();
                disagreements.push(Disagreement {
                    at: at.clone(),
                    about: format!("edge:{kind}:{from}"),
                    decisions,
                    subjects,
                    detail: String::from("single-valued relation has more than one target"),
                });
            }
        }

        disagreements.sort();
        Ok(Self {
            at: at.clone(),
            subjects,
            aliases,
            holders,
            speakers,
            edges,
            disagreements,
            superseded,
        })
    }

    /// Refuse an identity set that is not pinned to `at`, including a
    /// deserialized set whose nested decision pins were altered.
    pub fn check_pin(&self, at: &CorpusRef) -> Result<(), Refusal> {
        if &self.at != at {
            return Err(Refusal::Invalid(format!(
                "stale identity set: pinned to {}@{} but checking {}@{}",
                self.at.corpus, self.at.revision, at.corpus, at.revision
            )));
        }
        for a in &self.aliases {
            check_pin(&a.at, at, &a.id, "alias")?;
        }
        for h in &self.holders {
            check_pin(&h.at, at, &h.id, "holder")?;
        }
        for s in &self.speakers {
            check_pin(&s.at, at, &s.id, "speaker")?;
        }
        for r in &self.edges {
            check_pin(&r.at, at, &r.id, "relation")?;
        }
        for d in &self.disagreements {
            if &d.at != at {
                return Err(Refusal::Invalid(format!(
                    "stale disagreement {}: pinned to {}@{} but checking {}@{}",
                    d.about, d.at.corpus, d.at.revision, at.corpus, at.revision
                )));
            }
        }
        for s in &self.superseded {
            check_pin(&s.at, at, &s.id, "superseded")?;
            check_pin(s.decision.at(), at, s.decision.id(), "superseded")?;
        }
        Ok(())
    }

    /// Resolve an exact name or alias without guessing among homonyms.
    ///
    /// An explicit alias takes precedence over canonical names. Multiple
    /// matching subjects are returned sorted as [`NameResolution::Ambiguous`].
    pub fn resolve_name(&self, name: &str) -> NameResolution {
        let mut aliased: BTreeSet<&str> = BTreeSet::new();
        for a in &self.aliases {
            if a.alias == name {
                aliased.insert(a.subject.as_str());
            }
        }
        if !aliased.is_empty() {
            return if aliased.len() == 1 {
                NameResolution::Unique(aliased.into_iter().next().unwrap().into())
            } else {
                NameResolution::Ambiguous(aliased.into_iter().map(String::from).collect())
            };
        }
        let named: BTreeSet<&str> = self
            .subjects
            .values()
            .filter(|s| s.name == name)
            .map(|s| s.id.as_str())
            .collect();
        match named.len() {
            0 => NameResolution::Unknown,
            1 => NameResolution::Unique(named.into_iter().next().unwrap().into()),
            _ => NameResolution::Ambiguous(named.into_iter().map(String::from).collect()),
        }
    }

    /// Standing subjects that hold `claim`, ordered and deduplicated.
    pub fn holders_of(&self, claim: &str) -> Vec<&str> {
        let ids: BTreeSet<&str> = self
            .holders
            .iter()
            .filter(|h| h.claim == claim)
            .map(|h| h.subject.as_str())
            .collect();
        ids.into_iter().collect()
    }

    /// Standing subjects that speak `statement`, ordered and deduplicated.
    pub fn speakers_of(&self, statement: &str) -> Vec<&str> {
        let ids: BTreeSet<&str> = self
            .speakers
            .iter()
            .filter(|s| s.statement == statement)
            .map(|s| s.subject.as_str())
            .collect();
        ids.into_iter().collect()
    }

    /// Standing typed edges of `kind` from `from`, in deterministic order.
    pub fn edges_from(&self, kind: &str, from: &str) -> Vec<&RelationDecision> {
        self.edges
            .iter()
            .filter(|r| r.edge.kind == kind && r.edge.from == from)
            .collect()
    }
}
