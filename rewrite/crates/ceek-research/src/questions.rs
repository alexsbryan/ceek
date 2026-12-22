//! Pure planning for arbitrary questions and the boundary between drafts and
//! final audited claims.
//!
//! A model may propose typed subquestions, targets and draft claims, but it
//! never supplies truth. [`plan_question`] intersects proposed targets with the
//! declared ontology, measures them against available evidence and committed
//! searches, and derives at most the remaining search budget in deterministic
//! [`SearchIntent`]s. Rejected targets and unresolved subquestions stay visible
//! in the plan instead of disappearing.
//!
//! [`audit_drafts`] validates every draft fact and witness against the ontology
//! and available evidence, then derives the final [`Claim`] verdicts from
//! explicit [`JudgeDecision`]s. A draft cannot award itself a pass: a missing
//! judge decision is [`Verdict::NeverRan`], one witness or an unknown support is
//! [`Verdict::CouldNotJudge`], contradictory evidence is [`Verdict::Failed`],
//! and only two independent origins and texts with supported decisions can
//! reach [`Verdict::Passed`]. Unsupported facts, irrelevant witnesses and
//! conflicting single-valued witnesses never become passed claims.
use crate::gaps::{Budget, scope};
use crate::{Claim, Verdict};
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use corpus_protocol::{Citation, Fact, Query, Refusal, Row, SemanticSupport};
use serde::{Deserialize, Serialize};

/// How many values one ontology field may carry for one subject.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cardinality {
    One,
    Many,
}

/// The fields and cardinalities a corpus makes available to a question.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ontology {
    pub fields: BTreeMap<String, Cardinality>,
}

/// One subquestion proposed by a model, with typed query targets.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProposedSubquestion {
    pub id: String,
    pub text: String,
    pub targets: Vec<Query>,
}

/// An untrusted model draft. It names a fact and the witnesses it proposes;
/// it carries no verdict.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DraftClaim {
    pub id: String,
    pub subquestion: String,
    pub fact: Fact,
    pub witnesses: Vec<Citation>,
}

/// A typed model proposal: its decomposition of the question and its drafts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuestionProposal {
    pub subquestions: Vec<ProposedSubquestion>,
    pub drafts: Vec<DraftClaim>,
}

/// One available evidence row with the origin and text identity needed to
/// check independent corroboration.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvidenceRow {
    pub row: Row,
    pub origin: String,
    pub text_hash: String,
}

impl EvidenceRow {
    pub fn new(row: Row, origin: impl Into<String>, text_hash: impl Into<String>) -> Self {
        Self {
            row,
            origin: origin.into(),
            text_hash: text_hash.into(),
        }
    }
}

/// An explicit local judge decision about one draft witness.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JudgeDecision {
    pub draft: String,
    pub witness: Citation,
    pub support: SemanticSupport,
}

/// A target refused before planning because it does not fit the ontology.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RejectedTarget {
    pub subquestion: String,
    pub query: Query,
    pub reason: String,
}

/// One proposed subquestion after ontology and evidence intersection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubquestionPlan {
    pub id: String,
    pub text: String,
    /// Accepted targets, in proposed order.
    pub targets: Vec<Query>,
    /// Whether every accepted target is answered by non-conflicting evidence
    /// and no proposed target was rejected.
    pub resolved: bool,
    /// Why the subquestion is still unresolved, if it is.
    pub gap: Option<String>,
}

/// One bounded search operation derived from an unresolved target.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchIntent {
    /// The subquestion whose gap justified this intent.
    pub subquestion: String,
    /// The gap text that triggered the intent.
    pub gap: String,
    /// The query to issue.
    pub query: Query,
    /// Remaining search budget that bounded this operation.
    pub limit: usize,
}

/// Deterministic result of planning an arbitrary question.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuestionPlan {
    pub question: String,
    pub subquestions: Vec<SubquestionPlan>,
    pub intents: Vec<SearchIntent>,
    pub rejected_targets: Vec<RejectedTarget>,
    /// One gap line for every unresolved subquestion.
    pub gaps: Vec<String>,
}

/// A draft refused by the boundary before any verdict is considered.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RejectedDraft {
    pub id: String,
    pub reason: String,
}

/// A final audited claim linked back to the draft and subquestion it came from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuditedClaim {
    pub draft: String,
    pub subquestion: String,
    pub claim: Claim,
}

/// Result of the draft boundary: audited claims, rejected drafts and every
/// still-unresolved subquestion.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuestionAudit {
    pub claims: Vec<AuditedClaim>,
    pub rejected: Vec<RejectedDraft>,
    pub subquestions: Vec<SubquestionPlan>,
    /// Evidence gaps plus subquestions without a passed claim.
    pub unresolved: Vec<String>,
}

fn validate_proposal(proposal: &QuestionProposal) -> Result<(), Refusal> {
    let mut ids = BTreeSet::new();
    for subquestion in &proposal.subquestions {
        if subquestion.id.trim().is_empty() || subquestion.text.trim().is_empty() {
            return Err(Refusal::Invalid(
                "a subquestion id and text are required".into(),
            ));
        }
        if !ids.insert(subquestion.id.as_str()) {
            return Err(Refusal::Invalid(format!(
                "duplicate subquestion id {}",
                subquestion.id
            )));
        }
    }
    let mut drafts = BTreeSet::new();
    for draft in &proposal.drafts {
        if draft.id.trim().is_empty() {
            return Err(Refusal::Invalid("a draft id is required".into()));
        }
        if !drafts.insert(draft.id.as_str()) {
            return Err(Refusal::Invalid(format!("duplicate draft id {}", draft.id)));
        }
    }
    Ok(())
}

fn validate_target(ontology: &Ontology, query: &Query) -> Result<(), String> {
    if query.field.trim().is_empty() {
        return Err("empty field".into());
    }
    if !ontology.fields.contains_key(&query.field) {
        return Err(format!("unknown ontology field {}", query.field));
    }
    if query
        .subject
        .as_ref()
        .is_some_and(|subject| subject.trim().is_empty())
    {
        return Err("empty subject constraint".into());
    }
    if query
        .value
        .as_ref()
        .is_some_and(|value| value.trim().is_empty())
    {
        return Err("empty value constraint".into());
    }
    Ok(())
}

fn matches(row: &Row, query: &Query) -> bool {
    row.fact.field == query.field
        && query
            .subject
            .as_ref()
            .is_none_or(|subject| &row.fact.subject == subject)
        && query
            .value
            .as_ref()
            .is_none_or(|value| &row.fact.value == value)
}

/// Values that conflict with one subject and field on a single-valued field.
fn conflicting_values(
    ontology: &Ontology,
    evidence: &[EvidenceRow],
    subject: &str,
    field: &str,
) -> Vec<String> {
    if ontology.fields.get(field) != Some(&Cardinality::One) {
        return Vec::new();
    }
    let values: BTreeSet<&str> = evidence
        .iter()
        .filter(|entry| entry.row.fact.subject == subject && entry.row.fact.field == field)
        .map(|entry| entry.row.fact.value.as_str())
        .collect();
    if values.len() > 1 {
        values.into_iter().map(ToString::to_string).collect()
    } else {
        Vec::new()
    }
}

/// Values that conflict for any subject selected by a target query. A value
/// constraint selects subjects that carry that value, but a subject with
/// another value still makes the single-valued answer disputed.
fn target_conflict(ontology: &Ontology, evidence: &[EvidenceRow], query: &Query) -> Vec<String> {
    if ontology.fields.get(&query.field) != Some(&Cardinality::One) {
        return Vec::new();
    }
    let mut by_subject: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for entry in evidence {
        if entry.row.fact.field != query.field
            || query
                .subject
                .as_ref()
                .is_some_and(|subject| &entry.row.fact.subject != subject)
        {
            continue;
        }
        by_subject
            .entry(&entry.row.fact.subject)
            .or_default()
            .insert(&entry.row.fact.value);
    }
    let mut conflicts = BTreeSet::new();
    for values in by_subject.values() {
        let selected = query
            .value
            .as_ref()
            .is_none_or(|value| values.contains(value.as_str()));
        if selected && values.len() > 1 {
            conflicts.extend(values.iter().copied());
        }
    }
    conflicts.into_iter().map(ToString::to_string).collect()
}

fn assess_subquestions(
    proposal: &QuestionProposal,
    ontology: &Ontology,
    evidence: &[EvidenceRow],
    committed: &[Query],
    remaining: Option<&Budget>,
) -> (
    Vec<SubquestionPlan>,
    Vec<RejectedTarget>,
    Vec<SearchIntent>,
    Vec<String>,
) {
    let mut rejected_targets = Vec::new();
    let mut intents: Vec<SearchIntent> = Vec::new();
    let mut issued: Vec<Query> = Vec::new();
    let mut planned = Vec::new();
    let mut gaps = Vec::new();
    for subquestion in &proposal.subquestions {
        let mut accepted = Vec::new();
        let mut reasons = Vec::new();
        let mut resolved = true;
        for query in &subquestion.targets {
            if let Err(reason) = validate_target(ontology, query) {
                rejected_targets.push(RejectedTarget {
                    subquestion: subquestion.id.clone(),
                    query: query.clone(),
                    reason: reason.clone(),
                });
                resolved = false;
                reasons.push(format!("{}: rejected: {reason}", scope(query)));
                continue;
            }
            accepted.push(query.clone());
            let conflict = target_conflict(ontology, evidence, query);
            if !conflict.is_empty() {
                resolved = false;
                reasons.push(format!(
                    "{}: conflicting values: {}",
                    scope(query),
                    conflict.join(", ")
                ));
                continue;
            }
            if evidence.iter().any(|entry| matches(&entry.row, query)) {
                continue;
            }
            resolved = false;
            if committed.iter().any(|prior| prior == query) {
                reasons.push(format!("{}: searched, no matching evidence", scope(query)));
                continue;
            }
            let Some(budget) = remaining else {
                reasons.push(format!("{}: unsearched target", scope(query)));
                continue;
            };
            let exhausted = if budget.searches == 0 {
                Some("search budget exhausted")
            } else if budget.fetches == 0 {
                Some("fetch budget exhausted")
            } else if budget.rounds == 0 {
                Some("round budget exhausted")
            } else {
                None
            };
            if let Some(why) = exhausted {
                reasons.push(format!("{}: {why}", scope(query)));
                continue;
            }
            if intents.len() >= budget.searches {
                reasons.push(format!("{}: search budget exhausted", scope(query)));
                continue;
            }
            if issued.iter().any(|prior| prior == query) {
                reasons.push(format!(
                    "{}: unsearched target; already planned",
                    scope(query)
                ));
                continue;
            }
            let limit = budget.searches - intents.len();
            let gap = format!("{}: unsearched target", scope(query));
            intents.push(SearchIntent {
                subquestion: subquestion.id.clone(),
                gap: gap.clone(),
                query: query.clone(),
                limit,
            });
            issued.push(query.clone());
            reasons.push(gap);
        }
        let gap = if resolved {
            None
        } else if reasons.is_empty() {
            Some(format!("{}: no valid targets", subquestion.id))
        } else {
            Some(format!("{}: {}", subquestion.id, reasons.join("; ")))
        };
        if let Some(line) = &gap {
            gaps.push(line.clone());
        }
        planned.push(SubquestionPlan {
            id: subquestion.id.clone(),
            text: subquestion.text.clone(),
            targets: accepted,
            resolved,
            gap,
        });
    }
    (planned, rejected_targets, intents, gaps)
}

/// Plan an arbitrary question from an untrusted typed proposal.
///
/// Proposed targets must use declared ontology fields and nonblank constraints;
/// rejected targets are listed, never silently dropped. A target is resolved
/// only when available evidence answers it without a single-valued conflict.
/// Unresolved targets that were not already committed become deterministic
/// [`SearchIntent`]s, in proposal order, bounded by `remaining`. Every
/// unresolved subquestion stays visible in `gaps`.
pub fn plan_question(
    question: &str,
    proposal: &QuestionProposal,
    ontology: &Ontology,
    evidence: &[EvidenceRow],
    committed: &[Query],
    remaining: &Budget,
) -> Result<QuestionPlan, Refusal> {
    if question.trim().is_empty() {
        return Err(Refusal::Invalid("question is required".into()));
    }
    validate_proposal(proposal)?;
    let (subquestions, rejected_targets, intents, gaps) =
        assess_subquestions(proposal, ontology, evidence, committed, Some(remaining));
    Ok(QuestionPlan {
        question: question.into(),
        subquestions,
        intents,
        rejected_targets,
        gaps,
    })
}

fn independent(supported: &[&EvidenceRow]) -> bool {
    supported.iter().any(|left| {
        supported.iter().any(|right| {
            left.row.cite != right.row.cite
                && left.origin != right.origin
                && left.text_hash != right.text_hash
        })
    })
}

/// Judge untrusted drafts against available evidence and explicit decisions.
///
/// Structural proposal errors (duplicate ids, empty ids) are refused. A draft
/// is rejected when its subquestion is unknown, its field is outside the
/// ontology, its fact is not present in available evidence, it cites no
/// witnesses, or any witness is not an available evidence row for that exact
/// fact. Judge decisions must name a proposed draft and one of its witnesses;
/// conflicting duplicate decisions are refused.
///
/// Final verdicts are derived, never proposed: contradictory decisions fail;
/// any missing decision leaves the claim `NeverRan`; conflicting single-valued
/// evidence or insufficient independent support is `CouldNotJudge`; an
/// all-unassessed draft is `NeverRan`; only two supported witnesses with
/// distinct origins and text hashes pass. Subquestions without a passed claim
/// remain listed in `unresolved`.
pub fn audit_drafts(
    proposal: &QuestionProposal,
    ontology: &Ontology,
    evidence: &[EvidenceRow],
    decisions: &[JudgeDecision],
) -> Result<QuestionAudit, Refusal> {
    validate_proposal(proposal)?;
    let (subquestions, _rejected_targets, _intents, _gaps) =
        assess_subquestions(proposal, ontology, evidence, &[], None);

    let mut decided: BTreeMap<(String, Citation), SemanticSupport> = BTreeMap::new();
    for decision in decisions {
        let Some(draft) = proposal
            .drafts
            .iter()
            .find(|draft| draft.id == decision.draft)
        else {
            return Err(Refusal::Invalid(format!(
                "judge decision names unknown draft {}",
                decision.draft
            )));
        };
        if !draft
            .witnesses
            .iter()
            .any(|witness| witness == &decision.witness)
        {
            return Err(Refusal::Invalid(format!(
                "judge decision cites a witness not proposed by draft {}",
                decision.draft
            )));
        }
        let key = (decision.draft.clone(), decision.witness.clone());
        if let Some(previous) = decided.get(&key) {
            if previous != &decision.support {
                return Err(Refusal::Invalid(format!(
                    "conflicting judge decisions for draft {}",
                    decision.draft
                )));
            }
        } else {
            decided.insert(key, decision.support.clone());
        }
    }

    let mut claims = Vec::new();
    let mut rejected = Vec::new();
    for draft in &proposal.drafts {
        if !proposal
            .subquestions
            .iter()
            .any(|subquestion| subquestion.id == draft.subquestion)
        {
            rejected.push(RejectedDraft {
                id: draft.id.clone(),
                reason: format!("unknown subquestion {}", draft.subquestion),
            });
            continue;
        }
        if !ontology.fields.contains_key(&draft.fact.field) {
            rejected.push(RejectedDraft {
                id: draft.id.clone(),
                reason: format!("unsupported field {}", draft.fact.field),
            });
            continue;
        }
        if !evidence.iter().any(|entry| entry.row.fact == draft.fact) {
            rejected.push(RejectedDraft {
                id: draft.id.clone(),
                reason: format!(
                    "unsupported fact {} / {} = {}",
                    draft.fact.subject, draft.fact.field, draft.fact.value
                ),
            });
            continue;
        }
        if draft.witnesses.is_empty() {
            rejected.push(RejectedDraft {
                id: draft.id.clone(),
                reason: "draft has no witnesses".into(),
            });
            continue;
        }
        let mut witness_rows: Vec<&EvidenceRow> = Vec::new();
        let mut invalid_witness = None;
        for witness in &draft.witnesses {
            let Some(row) = evidence
                .iter()
                .find(|entry| &entry.row.cite == witness && entry.row.fact == draft.fact)
            else {
                invalid_witness = Some(format!(
                    "witness is not available evidence for this fact: {}",
                    witness.document
                ));
                break;
            };
            if !witness_rows
                .iter()
                .any(|existing| existing.row.cite == row.row.cite)
            {
                witness_rows.push(row);
            }
        }
        if let Some(reason) = invalid_witness {
            rejected.push(RejectedDraft {
                id: draft.id.clone(),
                reason,
            });
            continue;
        }

        let mut missing = 0usize;
        let mut unassessed = 0usize;
        let mut contradicted = false;
        let mut supported: Vec<&EvidenceRow> = Vec::new();
        for row in &witness_rows {
            match decided.get(&(draft.id.clone(), row.row.cite.clone())) {
                None => missing += 1,
                Some(SemanticSupport::Contradicted) => contradicted = true,
                Some(SemanticSupport::Unassessed) => unassessed += 1,
                Some(SemanticSupport::Supported) => supported.push(*row),
                Some(SemanticSupport::Unknown) => {}
            }
        }
        let conflict =
            conflicting_values(ontology, evidence, &draft.fact.subject, &draft.fact.field);
        let (verdict, reason) = if contradicted {
            (Verdict::Failed, "contradictory evidence".to_string())
        } else if missing > 0 {
            (Verdict::NeverRan, "missing judge decision".to_string())
        } else if !conflict.is_empty() {
            (
                Verdict::CouldNotJudge,
                format!("conflicting values: {}", conflict.join(", ")),
            )
        } else if unassessed == witness_rows.len() {
            (Verdict::NeverRan, "no assessment".to_string())
        } else if independent(&supported) {
            (
                Verdict::Passed,
                "two distinct origins and texts support this typed fact".to_string(),
            )
        } else {
            (
                Verdict::CouldNotJudge,
                "insufficient independent support".to_string(),
            )
        };
        let row = witness_rows[0].row.clone();
        let witnesses = witness_rows
            .iter()
            .map(|entry| entry.row.cite.clone())
            .collect();
        claims.push(AuditedClaim {
            draft: draft.id.clone(),
            subquestion: draft.subquestion.clone(),
            claim: Claim {
                row,
                witnesses,
                verdict,
                reason,
            },
        });
    }

    let mut unresolved = Vec::new();
    for subquestion in &subquestions {
        if let Some(gap) = &subquestion.gap {
            unresolved.push(gap.clone());
        } else if !claims.iter().any(|entry| {
            entry.subquestion == subquestion.id && entry.claim.verdict == Verdict::Passed
        }) {
            unresolved.push(format!("{}: no passed claim", subquestion.id));
        }
    }
    Ok(QuestionAudit {
        claims,
        rejected,
        subquestions,
        unresolved,
    })
}
