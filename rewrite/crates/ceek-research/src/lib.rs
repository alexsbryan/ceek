//! A research controller can inspect a pinned corpus, but cannot build one.
//! ```compile_fail,E0432
//! use ceek_corpus::Store;
//! ```
//! ```compile_fail,E0308
//! let _:ceek_research::Verdict = corpus_protocol::CitationCheck::Reopened;
//! ```
#![forbid(unsafe_code)]
#![no_std]
extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::{format, string::String, vec, vec::Vec};
use corpus_protocol::{
    Answer, Citation, CitationCheck, CorpusRef, Custody, Fact, Passage, Query, Read, Refusal, Row,
    SemanticSupport, Status, Verification,
};
use serde::{Deserialize, Serialize};

mod estate;
mod gaps;
mod questions;
mod replay;
mod report;

pub use estate::{
    Acquisition, ChildPlan, CorpusSurvey, Estate, EstateOutcome, EstateSurvey, Parent,
};
pub use gaps::{
    Budget, CommittedSearch, FollowUp, NextAction, PlannedSearch, StopReason, next_action,
};
pub use questions::{
    AuditedClaim, Cardinality, DraftClaim, EvidenceRow, JudgeDecision, Ontology,
    ProposedSubquestion, QuestionAudit, QuestionPlan, QuestionProposal, RejectedDraft,
    RejectedTarget, SearchIntent, SubquestionPlan, audit_drafts, plan_question,
};

pub trait ResearchPort: Read {
    fn support(&self, claim: &Fact, passage: &Passage) -> SemanticSupport;
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub question: String,
    pub targets: Vec<Query>,
    pub searches: usize,
    pub fetches: usize,
    pub rounds: usize,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Charter {
    pub at: CorpusRef,
    pub plan: Plan,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Verdict {
    Passed,
    Failed,
    CouldNotJudge,
    NeverRan,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Claim {
    pub row: Row,
    pub witnesses: Vec<Citation>,
    pub verdict: Verdict,
    pub reason: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Admission {
    pub row: Row,
    pub quote: String,
    pub custody: Custody,
    pub origin: String,
    pub text_hash: String,
    pub check: Verification,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Round {
    pub number: usize,
    pub searches: Vec<Answer>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub followups: Vec<FollowUp>,
    pub fetches: Vec<Admission>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Run {
    pub charter: Charter,
    pub rounds: Vec<Round>,
    pub claims: Vec<Claim>,
    pub gaps: Vec<String>,
    pub finished: bool,
}
impl Run {
    pub fn begin(port: &impl ResearchPort, plan: Plan) -> Result<Self, Refusal> {
        if plan.targets.is_empty() || plan.question.trim().is_empty() || plan.rounds == 0 {
            return Err(Refusal::Invalid(
                "a question, targets and rounds are required".into(),
            ));
        }
        Ok(Self {
            charter: Charter {
                at: port.reference().clone(),
                plan,
            },
            rounds: vec![],
            claims: vec![],
            gaps: vec![],
            finished: false,
        })
    }
    pub fn spent(&self) -> (usize, usize) {
        self.rounds.iter().fold((0, 0), |(s, f), r| {
            (
                s + r.searches.len() + r.followups.len(),
                f + r.fetches.len(),
            )
        })
    }
    /// The first survey produces candidate locators. Each round works through
    /// still-unopened locators and may issue one follow-up query derived from
    /// an unresolved target. Only a committed round consumes local read budget.
    pub fn advance(&mut self, port: &impl ResearchPort) -> Result<(), Refusal> {
        if port.reference() != &self.charter.at {
            return Err(Refusal::Snapshot);
        }
        let plan = &self.charter.plan;
        let (spent_s, spent_f) = self.spent();
        if self.finished
            || self.rounds.len() >= plan.rounds
            || spent_s > plan.searches
            || spent_f > plan.fetches
        {
            return Err(Refusal::Invalid("closed run or invalid budget".into()));
        }
        let mut round = Round {
            number: self.rounds.len() + 1,
            searches: vec![],
            followups: vec![],
            fetches: vec![],
        };
        if self.rounds.is_empty() {
            for q in plan.targets.iter().take(plan.searches) {
                let answer = port.query(q)?;
                if answer.at != self.charter.at
                    || answer.rows.iter().any(|r| r.cite.at != answer.at)
                {
                    return Err(Refusal::Snapshot);
                }
                round.searches.push(answer);
            }
        } else {
            let committed = committed_searches(plan, &self.rounds, None);
            let remaining = Budget {
                searches: plan.searches - spent_s,
                fetches: plan.fetches - spent_f,
                rounds: plan.rounds - self.rounds.len(),
            };
            if remaining.searches > 0
                && remaining.fetches > 0
                && remaining.rounds > 0
                && let NextAction::Search(planned) =
                    next_action(&committed, &plan.targets, &remaining)?
            {
                if planned.limit == 0 || planned.limit > remaining.searches {
                    return Err(Refusal::Invalid(
                        "follow-up exceeds remaining searches".into(),
                    ));
                }
                if planned.order == 0 || planned.order > plan.targets.len() {
                    return Err(Refusal::Invalid(
                        "follow-up order outside plan targets".into(),
                    ));
                }
                if committed.iter().any(|entry| entry.query == planned.query) {
                    return Err(Refusal::Invalid(
                        "follow-up repeats a committed search".into(),
                    ));
                }
                let answer = port.query(&planned.query)?;
                if answer.at != self.charter.at
                    || answer.rows.iter().any(|r| r.cite.at != answer.at)
                {
                    return Err(Refusal::Snapshot);
                }
                round.followups.push(FollowUp {
                    trigger: planned.trigger,
                    order: planned.order,
                    limit: planned.limit,
                    query: planned.query,
                    result: answer,
                });
            }
        }
        let mut gaps = Vec::new();
        let survey = self.rounds.first().unwrap_or(&round);
        let mut followups: Vec<&FollowUp> = self
            .rounds
            .iter()
            .flat_map(|round| &round.followups)
            .collect();
        followups.extend(round.followups.iter());
        // Give every unresolved fact a first witness before spending another
        // fetch on the same fact. Restore the order from the committed ledger.
        let mut seen = BTreeSet::new();
        let mut counts = BTreeMap::new();
        for admission in self.rounds.iter().flat_map(|r| &r.fetches) {
            seen.insert(&admission.row);
            *counts.entry(&admission.row.fact).or_insert(0usize) += 1;
        }
        let mut candidates = Vec::new();
        for (i, q) in plan.targets.iter().enumerate() {
            let Some(answer) = survey.searches.get(i) else {
                gaps.push(format!("{}: search budget exhausted", q.field));
                continue;
            };
            let mut latest = answer;
            let mut broadened = None;
            for followup in &followups {
                if followup.order == i + 1 {
                    latest = &followup.result;
                    broadened = Some(*followup);
                }
            }
            if latest.rows.is_empty()
                || latest.status == Status::Disputed
                || !latest.coverage.missing.is_empty()
            {
                gaps.push(gaps::gap_text(q, latest));
            } else if answer.rows.is_empty()
                && let Some(followup) = broadened
            {
                // A broader query's rows answer the broader query, not the
                // constrained target, so the target's own miss stays a gap.
                gaps.push(gaps::broadened_gap_text(q, answer, followup));
            }
            for row in &answer.rows {
                if seen.insert(row) {
                    let count = counts.entry(&row.fact).or_default();
                    candidates.push((*count, row));
                    *count += 1;
                }
            }
            for followup in followups.iter().filter(|f| f.order == i + 1) {
                for row in &followup.result.rows {
                    if seen.insert(row) {
                        let count = counts.entry(&row.fact).or_default();
                        candidates.push((*count, row));
                        *count += 1;
                    }
                }
            }
        }
        candidates.sort_by_key(|(count, _)| *count);
        let pending = candidates.len();
        let quota = pending
            .div_ceil(plan.rounds - self.rounds.len())
            .min(plan.fetches - spent_f);
        let batch: Vec<Row> = candidates
            .into_iter()
            .take(quota)
            .map(|(_, row)| row.clone())
            .collect();
        for row in batch {
            let p = port.reopen(&row.cite)?;
            let check = Verification {
                citation: CitationCheck::Reopened,
                support: port.support(&row.fact, &p),
            };
            round.fetches.push(Admission {
                row,
                quote: p.quote,
                custody: p.custody,
                origin: p.origin,
                text_hash: p.text_hash,
                check,
            });
        }
        let remaining = pending - quota;
        let mut finished =
            remaining == 0 || spent_f + quota == plan.fetches || round.number == plan.rounds;
        if remaining == 0 && spent_f + quota < plan.fetches && round.number < plan.rounds {
            let spent_searches = spent_s + round.searches.len() + round.followups.len();
            let next_budget = Budget {
                searches: plan.searches - spent_searches,
                fetches: plan.fetches - (spent_f + quota),
                rounds: plan.rounds - round.number,
            };
            if next_budget.searches > 0 && next_budget.fetches > 0 && next_budget.rounds > 0 {
                let committed = committed_searches(plan, &self.rounds, Some(&round));
                if matches!(
                    next_action(&committed, &plan.targets, &next_budget)?,
                    NextAction::Search(_)
                ) {
                    finished = false;
                }
            }
        }
        if remaining > 0 {
            gaps.push(format!(
                "{remaining} unopened findings{}",
                if finished { " (budget exhausted)" } else { "" }
            ))
        }
        self.rounds.push(round);
        self.finished = finished;
        self.claims = audit(&self.rounds);
        self.gaps = gaps;
        Ok(())
    }
}

fn committed_searches(
    plan: &Plan,
    rounds: &[Round],
    current: Option<&Round>,
) -> Vec<CommittedSearch> {
    let mut out = Vec::new();
    if let Some(first) = rounds.first().or(current) {
        for (index, answer) in first.searches.iter().enumerate() {
            if let Some(query) = plan.targets.get(index) {
                out.push(CommittedSearch {
                    query: query.clone(),
                    answer: answer.clone(),
                });
            }
        }
    }
    for round in rounds.iter().chain(current) {
        for followup in &round.followups {
            out.push(CommittedSearch {
                query: followup.query.clone(),
                answer: followup.result.clone(),
            });
        }
    }
    out
}

fn audit(rounds: &[Round]) -> Vec<Claim> {
    let mut grouped: BTreeMap<&Fact, Vec<&Admission>> = BTreeMap::new();
    for a in rounds.iter().flat_map(|r| &r.fetches) {
        grouped.entry(&a.row.fact).or_default().push(a);
    }
    let mut claims = Vec::new();
    for (fact, group) in grouped {
        let disputed = rounds[0]
            .searches
            .iter()
            .any(|s| s.status == Status::Disputed && s.rows.iter().any(|r| &r.fact == fact));
        let contradicted = group.iter().any(|a| {
            a.check.citation != CitationCheck::Reopened
                || a.check.support == SemanticSupport::Contradicted
        });
        let supported: Vec<_> = group
            .iter()
            .filter(|a| a.check.support == SemanticSupport::Supported)
            .collect();
        let independent = supported.iter().any(|a| {
            supported
                .iter()
                .any(|b| a.origin != b.origin && a.text_hash != b.text_hash)
        });
        let (verdict, reason) = if contradicted {
            (
                Verdict::Failed,
                "invalid citation or contradictory evidence",
            )
        } else if disputed {
            (Verdict::CouldNotJudge, "conflicting values")
        } else if group
            .iter()
            .all(|a| a.check.support == SemanticSupport::Unassessed)
        {
            (Verdict::NeverRan, "no assessment")
        } else if independent {
            (
                Verdict::Passed,
                "two distinct origins and texts support this typed fact",
            )
        } else {
            (Verdict::CouldNotJudge, "insufficient independent support")
        };
        claims.push(Claim {
            row: group[0].row.clone(),
            witnesses: group.iter().map(|a| a.row.cite.clone()).collect(),
            verdict,
            reason: reason.into(),
        });
    }
    claims
}
