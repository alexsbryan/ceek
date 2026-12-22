//! Assess a sequence of presented statements against pinned witnesses.
//!
//! Reopening, semantic support and corroboration are kept separate. Every
//! statement keeps its exact locators, the actual quote reopened at each
//! locator, any holder or relation ruling, conflicts, portions that could not
//! be verified and the documents missing from the reading. Correction and
//! falsification records are values beside the evidence; producing them never
//! mutates a statement or an assessment.

use crate::support;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use corpus_protocol::{
    Citation, CitationCheck, CorpusRef, Custody, Fact, Query, Read, Refusal, SemanticSupport,
};

/// A read-only view of the graph rulings and their coverage at one pin.
///
/// A bare list from a relation lookup cannot distinguish an undeclared kind,
/// an empty ruling and a snapshot with no graph layer. This view exposes the
/// declared kinds and the documents that were read, so [`check_holder`],
/// [`check_speaker`] and [`check_relation`] can report which case applies.
pub trait Rulings {
    /// Whether this pin carries a graph layer with recorded rulings.
    fn graph_recorded(&self) -> bool;
    /// Whether `kind` is a declared relation kind at this pin.
    fn declares_relation(&self, kind: &str) -> bool;
    /// Documents that were read for graph rulings, in deterministic order.
    fn read_documents(&self) -> Vec<String>;
    /// Documents with no reading at this pin, in deterministic order.
    fn missing_documents(&self) -> Vec<String>;
    /// Standing holder subjects for `claim`.
    fn holders_of(&self, claim: &str) -> Vec<String>;
    /// Standing speaker subjects for `statement`.
    fn speakers_of(&self, statement: &str) -> Vec<String>;
    /// Standing targets of relation `kind` from `from`.
    fn edges_from(&self, kind: &str, from: &str) -> Vec<String>;
}

/// A rulings view for a caller that only has [`Read`] and no graph layer.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoRulings;

impl Rulings for NoRulings {
    fn graph_recorded(&self) -> bool {
        false
    }
    fn declares_relation(&self, _: &str) -> bool {
        false
    }
    fn read_documents(&self) -> Vec<String> {
        Vec::new()
    }
    fn missing_documents(&self) -> Vec<String> {
        Vec::new()
    }
    fn holders_of(&self, _: &str) -> Vec<String> {
        Vec::new()
    }
    fn speakers_of(&self, _: &str) -> Vec<String> {
        Vec::new()
    }
    fn edges_from(&self, _: &str, _: &str) -> Vec<String> {
        Vec::new()
    }
}

/// The outcome of one holder, speaker or relation check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RulingVerdict {
    /// A standing ruling names the claimed holder, speaker or target.
    Confirmed,
    /// A standing ruling names a different value under full enough coverage.
    Swapped {
        claimed: String,
        actual: Vec<String>,
    },
    /// Full coverage records no ruling of this kind for the subject.
    Absent,
    /// Absence or agreement cannot be established.
    Unverifiable(String),
}

/// One ruling check with the documents it examined.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RulingCheck {
    pub verdict: RulingVerdict,
    /// Documents read for graph rulings at this pin.
    pub documents_read: Vec<String>,
    /// Documents not read at this pin, which may hold further rulings.
    pub missing_documents: Vec<String>,
}

pub type HolderCheck = RulingCheck;
pub type SpeakerCheck = RulingCheck;
pub type RelationCheck = RulingCheck;

fn judge(claimed: &str, actual: Vec<String>, rulings: &impl Rulings) -> RulingCheck {
    let documents_read = rulings.read_documents();
    let missing_documents = rulings.missing_documents();
    let verdict = if !rulings.graph_recorded() {
        RulingVerdict::Unverifiable("no graph layer at this pin".into())
    } else if actual.iter().any(|value| value == claimed) {
        RulingVerdict::Confirmed
    } else if !actual.is_empty() {
        RulingVerdict::Swapped {
            claimed: claimed.to_string(),
            actual,
        }
    } else if !missing_documents.is_empty() {
        RulingVerdict::Unverifiable(format!(
            "unread documents: {}",
            missing_documents.join(", ")
        ))
    } else if documents_read.is_empty() {
        RulingVerdict::Unverifiable("no documents read for graph rulings".into())
    } else {
        RulingVerdict::Absent
    };
    RulingCheck {
        verdict,
        documents_read,
        missing_documents,
    }
}

/// Check who holds `claim` against the standing holder rulings.
pub fn check_holder(rulings: &impl Rulings, claim: &str, claimed: &str) -> HolderCheck {
    judge(claimed, rulings.holders_of(claim), rulings)
}

/// Check who speaks `statement` against the standing speaker rulings.
pub fn check_speaker(rulings: &impl Rulings, statement: &str, claimed: &str) -> SpeakerCheck {
    judge(claimed, rulings.speakers_of(statement), rulings)
}

/// Check a typed relation target. An undeclared kind is refused by name.
pub fn check_relation(
    rulings: &impl Rulings,
    kind: &str,
    from: &str,
    claimed_to: &str,
) -> Result<RelationCheck, Refusal> {
    if !rulings.declares_relation(kind) {
        return Err(Refusal::Unknown(kind.to_string()));
    }
    Ok(judge(claimed_to, rulings.edges_from(kind, from), rulings))
}

/// One presented statement and the exact citations it relies on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Statement {
    /// Presented text, kept verbatim for correction records.
    pub text: String,
    /// The value the statement asserts, when it asserts a typed value.
    pub claim: Option<Fact>,
    /// Claim identifier used in holder rulings, when a holder is named.
    pub claim_id: Option<String>,
    /// The holder the statement attributes the claim to.
    pub holder: Option<String>,
    /// Exact witness locators in presented order.
    pub witnesses: Vec<Citation>,
}

/// The reopening outcome across all witnesses of one statement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reopening {
    /// Every cited witness reopened at its exact pin and span.
    Reopened,
    /// Some but not all cited witnesses reopened.
    Partial { reopened: usize, total: usize },
    /// No cited witness reopened.
    Failed { total: usize },
    /// The statement cited no witness.
    NoWitnesses,
}

/// What happened to one witness, keeping citation, support and corroboration apart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WitnessResult {
    pub locator: Citation,
    pub citation: CitationCheck,
    /// The actual quote reopened at this locator, never a supplied quote.
    pub quote: Option<String>,
    pub origin: Option<String>,
    pub text_hash: Option<String>,
    pub custody: Option<Custody>,
    pub support: SemanticSupport,
    /// True when this witness is the first at its origin and text hash.
    pub independent: bool,
    /// The earlier witness this one repeats by origin or text hash.
    pub duplicate_of: Option<usize>,
}

/// A negative finding that flags one portion of a statement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Conflict {
    CitationInvalid {
        witness: usize,
        reason: String,
    },
    ValueContradicted {
        witness: usize,
        asserted: Fact,
        found: Vec<Fact>,
    },
    WitnessesDisagree {
        supporting: Vec<usize>,
        contradicting: Vec<usize>,
    },
    HolderMismatch {
        claimed: String,
        actual: Vec<String>,
    },
    HolderAbsent {
        claimed: String,
    },
}

/// Which part of a statement could not be verified.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Portion {
    Witness(usize),
    Support,
    Holder,
    Statement,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unverifiable {
    pub portion: Portion,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DuplicateWitness {
    pub witness: usize,
    pub of: usize,
    pub origin: String,
}

/// Independent origins credited for one statement.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Corroboration {
    pub independent: usize,
    pub origins: Vec<String>,
    pub duplicates: Vec<DuplicateWitness>,
}

/// The full check of one presented statement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatementResult {
    pub text: String,
    pub claim: Option<Fact>,
    pub holder_claimed: Option<String>,
    /// Exact locators in presented order.
    pub locators: Vec<Citation>,
    pub witnesses: Vec<WitnessResult>,
    pub reopening: Reopening,
    pub support: SemanticSupport,
    pub holder: Option<HolderCheck>,
    pub conflicts: Vec<Conflict>,
    pub unverifiable: Vec<Unverifiable>,
    pub missing_coverage: Vec<String>,
    pub corroboration: Corroboration,
}

/// The assessment of a sequence of statements at one pin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Assessment {
    pub at: CorpusRef,
    pub statements: Vec<StatementResult>,
    pub missing_coverage: Vec<String>,
}

/// Assess every statement through `snapshot` and the graph rulings in `rulings`.
pub fn assess(
    snapshot: &impl Read,
    rulings: &impl Rulings,
    statements: &[Statement],
) -> Assessment {
    let at = snapshot.reference().clone();
    let mut results = Vec::with_capacity(statements.len());
    let mut all_missing = Vec::new();
    let mut seen_missing = BTreeSet::new();
    for statement in statements {
        let result = assess_one(snapshot, rulings, statement);
        for document in &result.missing_coverage {
            if seen_missing.insert(document.clone()) {
                all_missing.push(document.clone());
            }
        }
        results.push(result);
    }
    Assessment {
        at,
        statements: results,
        missing_coverage: all_missing,
    }
}

fn assess_one(
    snapshot: &impl Read,
    rulings: &impl Rulings,
    statement: &Statement,
) -> StatementResult {
    let mut witnesses = Vec::with_capacity(statement.witnesses.len());
    let mut conflicts = Vec::new();
    let mut unverifiable = Vec::new();
    let mut missing_coverage = Vec::new();
    let mut missing_seen = BTreeSet::new();
    let mut reopened_count = 0usize;
    let mut supporting_indices = Vec::new();
    let mut contradicting_indices = Vec::new();
    let mut unknown_count = 0usize;

    for (index, citation) in statement.witnesses.iter().enumerate() {
        match snapshot.reopen(citation) {
            Ok(passage) => {
                reopened_count += 1;
                let support = match &statement.claim {
                    Some(claim) => support(&passage, claim),
                    None => SemanticSupport::Unassessed,
                };
                match support {
                    SemanticSupport::Supported => supporting_indices.push(index),
                    SemanticSupport::Contradicted => {
                        contradicting_indices.push(index);
                        if let Some(claim) = &statement.claim {
                            let found = passage
                                .facts
                                .iter()
                                .filter(|fact| {
                                    fact.field == claim.field
                                        && fact.subject == claim.subject
                                        && fact.value != claim.value
                                })
                                .cloned()
                                .collect();
                            conflicts.push(Conflict::ValueContradicted {
                                witness: index,
                                asserted: claim.clone(),
                                found,
                            });
                        }
                    }
                    SemanticSupport::Unknown => {
                        unknown_count += 1;
                        unverifiable.push(Unverifiable {
                            portion: Portion::Witness(index),
                            reason: "semantic support is unknown".into(),
                        });
                    }
                    SemanticSupport::Unassessed => {}
                }
                witnesses.push(WitnessResult {
                    locator: citation.clone(),
                    citation: CitationCheck::Reopened,
                    quote: Some(passage.quote),
                    origin: Some(passage.origin),
                    text_hash: Some(passage.text_hash),
                    custody: Some(passage.custody),
                    support,
                    independent: false,
                    duplicate_of: None,
                });
            }
            Err(error) => {
                let reason = error.to_string();
                conflicts.push(Conflict::CitationInvalid {
                    witness: index,
                    reason: reason.clone(),
                });
                unverifiable.push(Unverifiable {
                    portion: Portion::Witness(index),
                    reason: reason.clone(),
                });
                witnesses.push(WitnessResult {
                    locator: citation.clone(),
                    citation: CitationCheck::Invalid(reason),
                    quote: None,
                    origin: None,
                    text_hash: None,
                    custody: None,
                    support: SemanticSupport::Unassessed,
                    independent: false,
                    duplicate_of: None,
                });
            }
        }
    }

    let total = statement.witnesses.len();
    let reopening = if total == 0 {
        Reopening::NoWitnesses
    } else if reopened_count == total {
        Reopening::Reopened
    } else if reopened_count == 0 {
        Reopening::Failed { total }
    } else {
        Reopening::Partial {
            reopened: reopened_count,
            total,
        }
    };

    let support = match &statement.claim {
        None => SemanticSupport::Unassessed,
        Some(_) if reopened_count == 0 => {
            unverifiable.push(Unverifiable {
                portion: Portion::Support,
                reason: "no reopened witness for the asserted claim".into(),
            });
            SemanticSupport::Unassessed
        }
        Some(_) => {
            if !supporting_indices.is_empty() && !contradicting_indices.is_empty() {
                conflicts.push(Conflict::WitnessesDisagree {
                    supporting: supporting_indices.clone(),
                    contradicting: contradicting_indices.clone(),
                });
            }
            if !contradicting_indices.is_empty() {
                SemanticSupport::Contradicted
            } else if unknown_count > 0 {
                SemanticSupport::Unknown
            } else if !supporting_indices.is_empty() {
                SemanticSupport::Supported
            } else {
                SemanticSupport::Unassessed
            }
        }
    };

    if statement.claim.is_none() && statement.holder.is_none() && total == 0 {
        unverifiable.push(Unverifiable {
            portion: Portion::Statement,
            reason: "no claim, holder or witness to check".into(),
        });
    }

    let mut holder = None;
    if let Some(claimed) = &statement.holder {
        let check = match &statement.claim_id {
            Some(claim_id) => check_holder(rulings, claim_id, claimed),
            None => RulingCheck {
                verdict: RulingVerdict::Unverifiable("no claim id for holder check".into()),
                documents_read: rulings.read_documents(),
                missing_documents: rulings.missing_documents(),
            },
        };
        for document in &check.missing_documents {
            if missing_seen.insert(document.clone()) {
                missing_coverage.push(document.clone());
            }
        }
        match &check.verdict {
            RulingVerdict::Confirmed => {}
            RulingVerdict::Swapped { actual, .. } => conflicts.push(Conflict::HolderMismatch {
                claimed: claimed.clone(),
                actual: actual.clone(),
            }),
            RulingVerdict::Absent => conflicts.push(Conflict::HolderAbsent {
                claimed: claimed.clone(),
            }),
            RulingVerdict::Unverifiable(reason) => unverifiable.push(Unverifiable {
                portion: Portion::Holder,
                reason: reason.clone(),
            }),
        }
        holder = Some(check);
    }

    if let Some(claim) = &statement.claim {
        match snapshot.query(&Query::field(&claim.field)) {
            Ok(answer) => {
                for document in answer.coverage.missing {
                    if missing_seen.insert(document.clone()) {
                        missing_coverage.push(document);
                    }
                }
            }
            Err(error) => unverifiable.push(Unverifiable {
                portion: Portion::Support,
                reason: format!("coverage unavailable: {error}"),
            }),
        }
    }

    let mut origins_seen: BTreeMap<String, usize> = BTreeMap::new();
    let mut hashes_seen: BTreeMap<String, usize> = BTreeMap::new();
    let mut credited_origins = Vec::new();
    let mut duplicates = Vec::new();
    let mut independent = 0usize;
    for (index, witness) in witnesses.iter_mut().enumerate() {
        let eligible = witness.citation == CitationCheck::Reopened
            && match &statement.claim {
                Some(_) => witness.support == SemanticSupport::Supported,
                None => true,
            };
        if !eligible {
            continue;
        }
        let origin = witness.origin.clone().unwrap_or_default();
        let text_hash = witness.text_hash.clone().unwrap_or_default();
        let duplicate_origin = origins_seen.get(&origin).copied();
        let duplicate_hash = hashes_seen.get(&text_hash).copied();
        let duplicate_of = match (duplicate_origin, duplicate_hash) {
            (Some(by_origin), Some(by_hash)) => Some(by_origin.min(by_hash)),
            (Some(by_origin), None) => Some(by_origin),
            (None, Some(by_hash)) => Some(by_hash),
            (None, None) => None,
        };
        if let Some(first) = duplicate_of {
            witness.duplicate_of = Some(first);
            duplicates.push(DuplicateWitness {
                witness: index,
                of: first,
                origin: origin.clone(),
            });
        } else {
            witness.independent = true;
            independent += 1;
            credited_origins.push(origin.clone());
        }
        origins_seen.entry(origin).or_insert(index);
        hashes_seen.entry(text_hash).or_insert(index);
    }

    StatementResult {
        text: statement.text.clone(),
        claim: statement.claim.clone(),
        holder_claimed: statement.holder.clone(),
        locators: statement.witnesses.clone(),
        witnesses,
        reopening,
        support,
        holder,
        conflicts,
        unverifiable,
        missing_coverage,
        corroboration: Corroboration {
            independent,
            origins: credited_origins,
            duplicates,
        },
    }
}

/// A correction recorded beside the original statement, never over it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Correction {
    /// Zero-based index in the assessed statement sequence.
    pub statement: usize,
    /// The original presented text, preserved unchanged.
    pub previous: String,
    /// Replacement text.
    pub corrected: String,
    pub reason: String,
    /// Exact witness locators supporting the correction.
    pub witnesses: Vec<Citation>,
}

/// A statement value contradicted by a reopened witness, kept apart from the
/// evidence it contradicts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Falsification {
    pub statement: usize,
    pub text: String,
    pub witness: Citation,
    pub quote: String,
    pub asserted: Fact,
    pub found: Vec<Fact>,
    pub reason: String,
}

/// Build a correction record without changing the statement or its witnesses.
pub fn correction(
    statement: usize,
    original: &Statement,
    corrected: impl Into<String>,
    reason: impl Into<String>,
    witnesses: Vec<Citation>,
) -> Correction {
    Correction {
        statement,
        previous: original.text.clone(),
        corrected: corrected.into(),
        reason: reason.into(),
        witnesses,
    }
}

/// Collect falsification records for contradicted values without mutating
/// the assessment or its evidence.
pub fn falsifications(assessment: &Assessment) -> Vec<Falsification> {
    let mut records = Vec::new();
    for (statement, result) in assessment.statements.iter().enumerate() {
        for conflict in &result.conflicts {
            let Conflict::ValueContradicted {
                witness,
                asserted,
                found,
            } = conflict
            else {
                continue;
            };
            let Some(reopened) = result.witnesses.get(*witness) else {
                continue;
            };
            let Some(quote) = reopened.quote.clone() else {
                continue;
            };
            records.push(Falsification {
                statement,
                text: result.text.clone(),
                witness: reopened.locator.clone(),
                quote,
                asserted: asserted.clone(),
                found: found.clone(),
                reason: format!(
                    "witness {witness} reopens to facts that contradict {} = {}",
                    asserted.field, asserted.value
                ),
            });
        }
    }
    records
}
