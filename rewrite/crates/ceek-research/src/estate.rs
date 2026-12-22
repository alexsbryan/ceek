//! Survey several explicitly pinned read ports before any acquisition.
//!
//! An [`Estate`] composes local read ports and records each one's pin at
//! composition. A survey asks every named source and keeps per-corpus failures
//! instead of collapsing them into an empty answer. Every reopen routes by the
//! citation's own [`CorpusRef`] and refuses a port whose pin has moved.
//! [`Estate::claims`] deduplicates shared origins and copied text before
//! crediting independent corroboration. [`Parent`] child plans carry their
//! parent's question and pins, debit one shared budget, and run locally before
//! an [`Acquisition`] hook is consulted, so reuse stays offline when evidence
//! already suffices.
use crate::gaps::{Budget, scope};
use crate::{Admission, Claim, Plan, ResearchPort, Verdict};
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use corpus_protocol::{
    Answer, Citation, CitationCheck, CorpusRef, Fact, Passage, Query, Refusal, Row,
    SemanticSupport, Status, Verification,
};
use serde::{Deserialize, Serialize};

struct Source<'a> {
    pin: CorpusRef,
    port: &'a dyn ResearchPort,
}

/// Explicitly pinned local read ports composed into one estate.
pub struct Estate<'a> {
    sources: Vec<Source<'a>>,
}

/// One corpus's contribution to a survey: either its answer or the failure.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CorpusSurvey {
    pub corpus: String,
    pub pin: Option<CorpusRef>,
    pub answer: Option<Answer>,
    pub failure: Option<String>,
}

/// One query surveyed across named local corpora, in requested order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EstateSurvey {
    pub query: Query,
    pub corpora: Vec<CorpusSurvey>,
}

impl EstateSurvey {
    /// All rows from the corpora that answered, leaving failures out.
    pub fn rows(&self) -> Vec<Row> {
        self.corpora
            .iter()
            .filter_map(|corpus| corpus.answer.as_ref())
            .flat_map(|answer| answer.rows.iter().cloned())
            .collect()
    }

    /// Every per-corpus failure, in survey order, as corpus and reason.
    pub fn failures(&self) -> Vec<(String, String)> {
        self.corpora
            .iter()
            .filter_map(|corpus| {
                corpus
                    .failure
                    .as_ref()
                    .map(|failure| (corpus.corpus.clone(), failure.clone()))
            })
            .collect()
    }
}

/// A parent question and the shared budget remaining for its child plans.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Parent {
    pub question: String,
    pub pins: Vec<CorpusRef>,
    pub budget: Budget,
}

/// A child plan bound to its parent question, estate pins and budget share.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChildPlan {
    pub parent: String,
    pub pins: Vec<CorpusRef>,
    pub plan: Plan,
}

/// External acquisition consulted only after local survey leaves gaps.
pub trait Acquisition {
    fn acquire(&mut self, child: &ChildPlan, gaps: &[String]) -> Result<Vec<Row>, Refusal>;
}

/// Result of one parent-bound follow-up, local surveys and any acquisition.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EstateOutcome {
    pub child: ChildPlan,
    pub surveys: Vec<EstateSurvey>,
    pub gaps: Vec<String>,
    pub acquisition_requested: bool,
    pub acquired: Vec<Row>,
}

impl<'a> Estate<'a> {
    /// Compose explicit pinned ports. Corpus names must be unique so every
    /// citation routes to one original pin.
    pub fn new(ports: Vec<&'a dyn ResearchPort>) -> Result<Self, Refusal> {
        let mut sources: Vec<Source<'a>> = Vec::new();
        for port in ports {
            let pin = port.reference().clone();
            if pin.corpus.trim().is_empty() {
                return Err(Refusal::Invalid("corpus has no name".into()));
            }
            if sources.iter().any(|source| source.pin.corpus == pin.corpus) {
                return Err(Refusal::Invalid(format!("duplicate corpus {}", pin.corpus)));
            }
            sources.push(Source { pin, port });
        }
        Ok(Self { sources })
    }

    /// The original pin recorded for each composed corpus, in order.
    pub fn pins(&self) -> Vec<CorpusRef> {
        self.sources
            .iter()
            .map(|source| source.pin.clone())
            .collect()
    }

    /// Survey every composed local source for one query.
    pub fn survey(&self, query: &Query) -> EstateSurvey {
        let names: Vec<String> = self
            .sources
            .iter()
            .map(|source| source.pin.corpus.clone())
            .collect();
        self.survey_corpora(&names, query)
    }

    /// Survey the named corpora in order. An uncomposed name, a changed pin or
    /// a query failure is retained on that corpus while the others continue.
    pub fn survey_corpora(&self, corpora: &[String], query: &Query) -> EstateSurvey {
        let mut results = Vec::new();
        for name in corpora {
            let Some(source) = self
                .sources
                .iter()
                .find(|source| &source.pin.corpus == name)
            else {
                results.push(CorpusSurvey {
                    corpus: name.clone(),
                    pin: None,
                    answer: None,
                    failure: Some("corpus not composed".into()),
                });
                continue;
            };
            let pin = Some(source.pin.clone());
            if source.port.reference() != &source.pin {
                results.push(CorpusSurvey {
                    corpus: name.clone(),
                    pin,
                    answer: None,
                    failure: Some("snapshot mismatch".into()),
                });
                continue;
            }
            match source.port.query(query) {
                Ok(answer) => {
                    if answer.at != source.pin
                        || answer.rows.iter().any(|row| row.cite.at != answer.at)
                    {
                        results.push(CorpusSurvey {
                            corpus: name.clone(),
                            pin,
                            answer: None,
                            failure: Some("snapshot mismatch".into()),
                        });
                    } else {
                        results.push(CorpusSurvey {
                            corpus: name.clone(),
                            pin,
                            answer: Some(answer),
                            failure: None,
                        });
                    }
                }
                Err(error) => results.push(CorpusSurvey {
                    corpus: name.clone(),
                    pin,
                    answer: None,
                    failure: Some(error.to_string()),
                }),
            }
        }
        EstateSurvey {
            query: query.clone(),
            corpora: results,
        }
    }

    fn source(&self, pin: &Citation) -> Result<&Source<'a>, Refusal> {
        let source = self
            .sources
            .iter()
            .find(|source| source.pin.corpus == pin.at.corpus)
            .ok_or_else(|| Refusal::Citation(format!("corpus {} not composed", pin.at.corpus)))?;
        if source.pin != pin.at || source.port.reference() != &source.pin {
            return Err(Refusal::Snapshot);
        }
        Ok(source)
    }

    /// Route a reopen to the corpus and revision named by the citation's own
    /// pin, refusing a changed pin.
    pub fn reopen(&self, pin: &Citation) -> Result<Passage, Refusal> {
        self.source(pin)?.port.reopen(pin)
    }

    /// Reopen a row at its original pin and assess its typed support.
    pub fn admit(&self, row: &Row) -> Result<Admission, Refusal> {
        let source = self.source(&row.cite)?;
        let passage = source.port.reopen(&row.cite)?;
        let support = source.port.support(&row.fact, &passage);
        Ok(Admission {
            row: row.clone(),
            quote: passage.quote,
            custody: passage.custody,
            origin: passage.origin,
            text_hash: passage.text_hash,
            check: Verification {
                citation: CitationCheck::Reopened,
                support,
            },
        })
    }

    /// Admit rows and audit claims after deduplicating shared origins and
    /// copied text. Two witnesses of one origin or one text never corroborate.
    pub fn claims(&self, rows: &[Row]) -> Result<Vec<Claim>, Refusal> {
        let mut admissions = Vec::new();
        for row in rows {
            admissions.push(self.admit(row)?);
        }
        Ok(audit(&admissions))
    }

    /// Run one parent-bound child plan locally first. Only unresolved gaps
    /// consult `acquisition`; local evidence alone makes zero acquisition calls.
    pub fn follow_up(
        &self,
        parent: &mut Parent,
        plan: Plan,
        acquisition: &mut impl Acquisition,
    ) -> Result<EstateOutcome, Refusal> {
        let child = parent.child(plan)?;
        if !parent.owns(&child) || child.pins != self.pins() {
            parent.refund(&child);
            return Err(Refusal::Invalid(
                "child plan is not bound to this parent and estate".into(),
            ));
        }
        let names: Vec<String> = child.pins.iter().map(|pin| pin.corpus.clone()).collect();
        let mut surveys = Vec::new();
        let mut gaps = Vec::new();
        for (index, target) in child.plan.targets.iter().enumerate() {
            if index >= child.plan.searches {
                gaps.push(format!("{}: search budget exhausted", scope(target)));
                continue;
            }
            let survey = self.survey_corpora(&names, target);
            let mut failures = Vec::new();
            let mut rows_found = 0usize;
            let mut missing = 0usize;
            let mut disputed = false;
            for corpus in &survey.corpora {
                match (&corpus.answer, &corpus.failure) {
                    (Some(answer), _) => {
                        rows_found += answer.rows.len();
                        missing += answer.coverage.missing.len();
                        if answer.status == Status::Disputed {
                            disputed = true;
                        }
                    }
                    (None, Some(failure)) => {
                        failures.push(format!("{}: {failure}", corpus.corpus));
                    }
                    (None, None) => failures.push(format!("{}: no answer", corpus.corpus)),
                }
            }
            if !failures.is_empty() {
                gaps.push(format!(
                    "{}: local source failed: {}",
                    scope(target),
                    failures.join("; ")
                ));
            } else if rows_found == 0 || disputed || missing > 0 {
                let status = if disputed {
                    Status::Disputed
                } else if rows_found == 0 {
                    Status::SearchedNotFound
                } else {
                    Status::Stated
                };
                gaps.push(format!("{}: {status:?}, {missing} unread", scope(target)));
            }
            surveys.push(survey);
        }
        let acquisition_requested = !gaps.is_empty();
        let mut acquired = Vec::new();
        if acquisition_requested {
            match acquisition.acquire(&child, &gaps) {
                Ok(rows) => acquired = rows,
                Err(error) => {
                    parent.refund(&child);
                    return Err(error);
                }
            }
        }
        Ok(EstateOutcome {
            child,
            surveys,
            gaps,
            acquisition_requested,
            acquired,
        })
    }
}

impl Parent {
    /// Start a parent question over an estate's original pins with one shared
    /// budget for all its child plans.
    pub fn new(estate: &Estate<'_>, question: &str, budget: Budget) -> Result<Self, Refusal> {
        if question.trim().is_empty() {
            return Err(Refusal::Invalid("parent question is required".into()));
        }
        Ok(Self {
            question: question.into(),
            pins: estate.pins(),
            budget,
        })
    }

    /// Bind a child plan to this parent and debit its limits from the shared
    /// budget. Exhausted budgets refuse without debiting.
    pub fn child(&mut self, plan: Plan) -> Result<ChildPlan, Refusal> {
        if plan.question.trim().is_empty() || plan.targets.is_empty() || plan.rounds == 0 {
            return Err(Refusal::Invalid(
                "a question, targets and rounds are required".into(),
            ));
        }
        if plan.searches > self.budget.searches {
            return Err(Refusal::Invalid(format!(
                "child plan exceeds parent search budget: {} > {}",
                plan.searches, self.budget.searches
            )));
        }
        if plan.fetches > self.budget.fetches {
            return Err(Refusal::Invalid(format!(
                "child plan exceeds parent fetch budget: {} > {}",
                plan.fetches, self.budget.fetches
            )));
        }
        if plan.rounds > self.budget.rounds {
            return Err(Refusal::Invalid(format!(
                "child plan exceeds parent round budget: {} > {}",
                plan.rounds, self.budget.rounds
            )));
        }
        self.budget.searches -= plan.searches;
        self.budget.fetches -= plan.fetches;
        self.budget.rounds -= plan.rounds;
        Ok(ChildPlan {
            parent: self.question.clone(),
            pins: self.pins.clone(),
            plan,
        })
    }

    /// Whether a child plan names this parent's question and estate pins.
    pub fn owns(&self, child: &ChildPlan) -> bool {
        child.parent == self.question && child.pins == self.pins
    }

    fn refund(&mut self, child: &ChildPlan) {
        self.budget.searches += child.plan.searches;
        self.budget.fetches += child.plan.fetches;
        self.budget.rounds += child.plan.rounds;
    }
}

fn audit(admissions: &[Admission]) -> Vec<Claim> {
    let mut grouped: BTreeMap<&Fact, Vec<&Admission>> = BTreeMap::new();
    for admission in admissions {
        grouped
            .entry(&admission.row.fact)
            .or_default()
            .push(admission);
    }
    let mut claims = Vec::new();
    for group in grouped.values() {
        let mut unique: Vec<&Admission> = Vec::new();
        for admission in group {
            if unique.iter().any(|kept| {
                kept.origin == admission.origin || kept.text_hash == admission.text_hash
            }) {
                continue;
            }
            unique.push(admission);
        }
        let contradicted = group.iter().any(|admission| {
            admission.check.citation != CitationCheck::Reopened
                || admission.check.support == SemanticSupport::Contradicted
        });
        let supported: Vec<&Admission> = unique
            .iter()
            .copied()
            .filter(|admission| admission.check.support == SemanticSupport::Supported)
            .collect();
        // `unique` already holds distinct origins and distinct text hashes.
        let independent = supported.len() >= 2;
        let (verdict, reason) = if contradicted {
            (
                Verdict::Failed,
                "invalid citation or contradictory evidence",
            )
        } else if group
            .iter()
            .all(|admission| admission.check.support == SemanticSupport::Unassessed)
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
        let row = unique
            .first()
            .map_or_else(|| group[0].row.clone(), |admission| admission.row.clone());
        claims.push(Claim {
            row,
            witnesses: unique
                .iter()
                .map(|admission| admission.row.cite.clone())
                .collect(),
            verdict,
            reason: reason.into(),
        });
    }
    claims
}
