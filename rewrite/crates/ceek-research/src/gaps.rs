//! Pure next-action planning over committed searches, unresolved targets and
//! remaining budgets.
//!
//! A target query that misses can justify one broader query at a time. Each
//! planned follow-up carries the gap that triggered it, the target order, the
//! per-operation search limit and the query itself. Once the port returns its
//! answer, [`crate::Run::advance`] commits it as a [`FollowUp`] so replay sees
//! the same decision and result. No useful distinct query means stop. Rows from
//! a broader follow-up do not close the constrained target's gap: the run keeps
//! a gap naming the target's constraint and the broader query that answered.
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use corpus_protocol::{Answer, Query, Refusal, Status};
use serde::{Deserialize, Serialize};

/// A search already committed to a run, in issue order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommittedSearch {
    pub query: Query,
    pub answer: Answer,
}

/// Remaining per-operation budgets for one next-action decision.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Budget {
    pub searches: usize,
    pub fetches: usize,
    pub rounds: usize,
}

/// A follow-up search chosen from one unresolved target.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlannedSearch {
    /// The gap that justified this query.
    pub trigger: String,
    /// One-based position of the target in the plan.
    pub order: usize,
    /// Remaining search budget that bounded this operation.
    pub limit: usize,
    /// A query distinct from every committed search.
    pub query: Query,
}

/// Pure result of planning the next action.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NextAction {
    Search(PlannedSearch),
    Stop(StopReason),
}

/// Why no follow-up query was issued.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StopReason {
    NoUnresolvedTargets,
    NoDistinctFollowUp,
}

/// A follow-up query and its committed answer, kept for replay.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FollowUp {
    pub trigger: String,
    pub order: usize,
    pub limit: usize,
    pub query: Query,
    pub result: Answer,
}

/// The gap text shared by run gaps and follow-up triggers.
pub(crate) fn gap_text(query: &Query, answer: &Answer) -> String {
    format!(
        "{}: {:?}, {} unread",
        query.field,
        answer.status,
        answer.coverage.missing.len()
    )
}

/// The gap kept for a constrained target that missed when a broader follow-up
/// returned rows: it names the target's constraint and the broader query, so
/// the broader rows never stand in for the target's own answer.
pub(crate) fn broadened_gap_text(target: &Query, own: &Answer, followup: &FollowUp) -> String {
    format!(
        "{}: {:?}, {} unread; broadened {} returned {} row(s)",
        scope(target),
        own.status,
        own.coverage.missing.len(),
        scope(&followup.query),
        followup.result.rows.len()
    )
}

/// A query's field with any subject or value constraint it carries.
/// A target's field with its subject and value constraints, so two targets on
/// one field stay distinct in every gap that names them.
pub(crate) fn scope(query: &Query) -> String {
    let mut out = query.field.clone();
    if let Some(subject) = &query.subject {
        out.push_str(&format!(" subject {subject:?}"));
    }
    if let Some(value) = &query.value {
        out.push_str(&format!(" value {value:?}"));
    }
    out
}

/// Broader queries for a constrained target, most specific first.
fn broadenings(target: &Query) -> Vec<Query> {
    let mut out = Vec::new();
    if target.value.is_some() {
        out.push(Query {
            field: target.field.clone(),
            subject: target.subject.clone(),
            value: None,
        });
    }
    if target.subject.is_some() {
        out.push(Query {
            field: target.field.clone(),
            subject: None,
            value: target.value.clone(),
        });
    }
    if target.subject.is_some() && target.value.is_some() {
        out.push(Query {
            field: target.field.clone(),
            subject: None,
            value: None,
        });
    }
    out.retain(|candidate| candidate != target);
    out
}

/// Decide one next action from committed searches, unresolved targets and the
/// remaining budgets.
///
/// Committed searches must be distinct: a repeated query is a double debit and
/// is refused. Exhausted search, fetch or round budgets are refused. Resolved
/// targets are skipped. A target that missed and has an untried broader query
/// yields a [`NextAction::Search`] carrying the triggering gap, one-based target
/// order and remaining search limit. When no target can make progress, the
/// decision is [`NextAction::Stop`] and nothing is debited.
pub fn next_action(
    committed: &[CommittedSearch],
    unresolved: &[Query],
    remaining: &Budget,
) -> Result<NextAction, Refusal> {
    for (index, entry) in committed.iter().enumerate() {
        if committed[..index]
            .iter()
            .any(|earlier| earlier.query == entry.query)
        {
            return Err(Refusal::Invalid(format!(
                "search debited twice: {}",
                entry.query.field
            )));
        }
    }
    if remaining.searches == 0 {
        return Err(Refusal::Invalid("search budget exhausted".into()));
    }
    if remaining.fetches == 0 {
        return Err(Refusal::Invalid("fetch budget exhausted".into()));
    }
    if remaining.rounds == 0 {
        return Err(Refusal::Invalid("round budget exhausted".into()));
    }
    if unresolved.is_empty() {
        return Ok(NextAction::Stop(StopReason::NoUnresolvedTargets));
    }
    for (index, target) in unresolved.iter().enumerate() {
        let order = index + 1;
        let Some(initial) = committed.iter().find(|entry| &entry.query == target) else {
            return Ok(NextAction::Search(PlannedSearch {
                trigger: format!("{}: unsearched target", target.field),
                order,
                limit: remaining.searches,
                query: target.clone(),
            }));
        };
        if !initial.answer.rows.is_empty() || initial.answer.status == Status::Disputed {
            continue;
        }
        let candidates = broadenings(target);
        let mut latest = &initial.answer;
        for entry in committed {
            if &entry.query == target || candidates.contains(&entry.query) {
                latest = &entry.answer;
            }
        }
        let mut resolved = false;
        for candidate in &candidates {
            if let Some(prior) = committed.iter().find(|entry| &entry.query == candidate) {
                if !prior.answer.rows.is_empty() || prior.answer.status == Status::Disputed {
                    resolved = true;
                    break;
                }
                continue;
            }
            return Ok(NextAction::Search(PlannedSearch {
                trigger: gap_text(target, latest),
                order,
                limit: remaining.searches,
                query: candidate.clone(),
            }));
        }
        if resolved {
            continue;
        }
    }
    Ok(NextAction::Stop(StopReason::NoDistinctFollowUp))
}
