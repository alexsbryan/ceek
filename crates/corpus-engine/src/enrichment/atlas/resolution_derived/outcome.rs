// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/corpus-engine/src/enrichment/atlas/resolution_derived/outcome.rs@4b029d3d0
//! One atom's derivation as the build keeps it beside the atlas
//! (`atlas/derived_decisions.jsonl`), and what one stage did per attribute.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::{json, Map, Value};

/// The record attribute that keeps, per folded attribute, how it was folded
/// (`write_fold`). Reserved: the query grammar offers declared attributes
/// only, so no query reads or filters it.
pub const FOLDS_ATTRIBUTE: &str = "__folds";

/// Keep `outcome` on the record beside `attr`, decided or not, with the
/// readings it folded, each cited by its statement, document and words: a
/// decided value a reader can trace to what was said, and a tie, conflict,
/// ambiguous or pending outcome as itself while the attribute stays unset, so
/// no filter matches a value nobody decided. `readings` is `None` for a fold
/// that does not track them (a path fold over fields): the record then holds
/// no `readings` at all, never an empty list that would say nothing was read.
pub fn write_fold(
    attributes: &mut Map<String, Value>,
    attr: &str,
    outcome: &DerivedOutcome,
    readings: Option<Vec<Value>>,
    unresolved: &[UnresolvedReading],
) {
    let mut fold = serde_json::to_value(outcome).expect("a derived outcome is plain data");
    if let Some(readings) = readings {
        fold["readings"] = Value::Array(readings);
    }
    if !unresolved.is_empty() {
        fold["unresolved"] =
            serde_json::to_value(unresolved).expect("an unresolved reading is plain data");
    }
    if let Value::Object(folds) = attributes
        .entry(FOLDS_ATTRIBUTE)
        .or_insert_with(|| Value::Object(Map::new()))
    {
        folds.insert(attr.to_string(), fold);
    }
}

/// A protocol fold's readings: each claim its history reached, with the
/// state it read, its report time, what became of it, and the passage the
/// claim cites.
pub fn protocol_readings(audit: &DerivedProtocolAudit) -> Vec<Value> {
    audit
        .history
        .iter()
        .map(|h| {
            json!({
                "value": h["state"],
                "claim": h["claim"],
                "document": h["document"],
                "date": h["report_time"],
                "disposition": h["disposition"],
                "evidence": h["citation"][0]["passage_preview"],
            })
        })
        .collect()
}

/// Which side of RESOLVE a derivation runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DeriveStage {
    BeforeResolve,
    AfterResolve,
}

/// What a derivation gave one atom. Closed: an absence says which kind.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum DerivedOutcome {
    Decided {
        values: Vec<String>,
        /// The `from` entry that decided, for a fold whose order matters.
        #[serde(skip_serializing_if = "Option::is_none")]
        input: Option<usize>,
        /// The documents the decided values came through.
        documents: Vec<String>,
        /// Other values later inputs reached, which the decision outranked.
        #[serde(skip_serializing_if = "Vec::is_empty")]
        superseded: Vec<String>,
    },
    /// No input reached a value.
    Nothing,
    /// Every input that reached anything reached several values.
    Ambiguous { values: Vec<String> },
    /// `agree`: the inputs reached different values.
    Conflict { values: Vec<String> },
    /// `most`, `earliest`, `latest`: several values share the top place.
    Tie { values: Vec<String> },
    /// `earliest`, `latest`: values were reached, none through a dated document.
    Unordered,
    /// A declared protocol could apply, but a requested qualification or a
    /// total report-time order is unavailable.
    Pending {
        values: Vec<String>,
        reasons: Vec<String>,
    },
}

impl DerivedOutcome {
    pub fn label(&self) -> &'static str {
        match self {
            DerivedOutcome::Decided { .. } => "decided",
            DerivedOutcome::Nothing => "nothing",
            DerivedOutcome::Ambiguous { .. } => "ambiguous",
            DerivedOutcome::Conflict { .. } => "conflict",
            DerivedOutcome::Tie { .. } => "tie",
            DerivedOutcome::Unordered => "unordered",
            DerivedOutcome::Pending { .. } => "pending",
        }
    }
}

/// Replayable provenance for one recipe-declared scalar protocol projection.
#[derive(Debug, Clone, Serialize)]
pub struct DerivedProtocolAudit {
    /// Content identity of the fold, its paths, qualifications and rule data.
    pub rule_fingerprint: String,
    /// Report time that selected the current state; never the transition's effective time.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub as_of_report_time: Option<String>,
    /// Effective-time values on the selected reports, retained without ordering them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub effective_times: Vec<String>,
    /// Rules that matched or remained possible under missing qualifications.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rule_ids: Vec<String>,
    /// Every claim reached through the assigned-subject path, including excluded inputs.
    pub basis_claims: Vec<String>,
    /// The input claim → resolved record assignment used by this projection.
    pub assignment_dependencies: BTreeMap<String, String>,
    /// Supported states that remain possible when the fold is pending or conflicting.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub alternatives: Vec<String>,
    /// Every reached claim, its source document, citation, field evidence and disposition.
    pub history: Vec<Value>,
    /// Why no unique state was projected, if applicable.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub reasons: Vec<String>,
}

/// Replayable provenance for one subject of a closed-world elimination
/// (`by = "eliminate"`): its world, the statements read, and a minimal set of
/// them its outcome rests on, quoted: the receipt.
#[derive(Debug, Clone, Serialize)]
pub struct DerivedEliminateAudit {
    /// Content identity of the fold and its declaration.
    pub rule_fingerprint: String,
    /// The closed world: its document and the records it declares. None when
    /// the subject is in no one document's world.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub world: Option<EliminateWorld>,
    /// Every statement of the fold's kinds about a record of the world.
    pub basis_claims: Vec<String>,
    /// A minimal set of facts (by deletion) the outcome rests on: for a decided subject those
    /// forcing its value; for an ambiguous one every fact an elimination
    /// rests on; for a conflict a set of facts that cannot all hold.
    pub support: Vec<EliminatePremise>,
    /// Each value ruled out, with a minimal set of facts ruling it out.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub eliminated: Vec<EliminatedValue>,
    /// The subject's own statements: the fact each states, or why it states
    /// none (`set_aside`), with the words read.
    pub history: Vec<Value>,
    /// Why the outcome is pending, conflicting, or rests on an unanswered
    /// question.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub reasons: Vec<String>,
}

/// A closed world: one document and its declared records.
#[derive(Debug, Clone, Serialize)]
pub struct EliminateWorld {
    pub document: String,
    pub subjects: Vec<WorldRecord>,
    pub values: Vec<WorldRecord>,
}

/// A record of a world, by id and name.
#[derive(Debug, Clone, Serialize)]
pub struct WorldRecord {
    pub id: String,
    pub name: String,
}

/// One fact of a support: its kind (`is`, `is_not`, `one_of`, `count`), the
/// subjects and value it names, and the statements stating it.
#[derive(Debug, Clone, Serialize)]
pub struct EliminatePremise {
    pub fact: &'static str,
    pub subjects: Vec<String>,
    pub value: String,
    /// A count's number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub n: Option<usize>,
    pub statements: Vec<EliminateStatement>,
}

/// A statement a fact rests on: its claim, its quote, and the words of each
/// field the fold read.
#[derive(Debug, Clone, Serialize)]
pub struct EliminateStatement {
    pub claim: String,
    pub quote: String,
    pub read: BTreeMap<String, String>,
}

/// A value ruled out, with a minimal set of facts ruling it out.
#[derive(Debug, Clone, Serialize)]
pub struct EliminatedValue {
    pub value: String,
    pub support: Vec<EliminatePremise>,
}

/// The receipt of one subject's bench (`derived = "bench"`): the table and
/// the dates it was read on, who sat, the side each took and what it rests
/// on, and the subject's coverage. Laws T2-T4.
#[derive(Debug, Clone, Serialize)]
pub struct DerivedBenchAudit {
    /// The table as declared, and the sha256 of the bytes read.
    pub table: Value,
    /// Every date the subject's papers give, each with its paper and source.
    pub dates: Vec<Value>,
    /// Each holder sitting on the date and not noted absent.
    pub members: Vec<BenchMember>,
    /// Each holder sitting on the date that a paper states took no part.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub absent: Vec<BenchMember>,
    /// The statements of the opinion of the Court, each quoted.
    pub court: Vec<Value>,
    /// The subject's coverage: every document naming it and whether a reader
    /// judged it, with the counts `__read_coverage` stamps.
    pub coverage: Value,
    /// Statements of the subject that bear on no member as read: a member
    /// field naming no record, or a member off the bench. Each says why.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub set_aside: Vec<Value>,
    /// Why no side was derived, or a member has none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub reasons: Vec<String>,
}

/// One member of a bench: the record, its tenure row, and its side.
#[derive(Debug, Clone, Serialize)]
pub struct BenchMember {
    pub record: String,
    pub name: String,
    /// The tenure row it sits by (`{file, sha256, row}`).
    pub tenure_row: Value,
    /// `stated`, `derived` or `none`; `absent` on an absent holder.
    pub how: &'static str,
    /// The sides stated or derived, empty for `none`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub sides: Vec<String>,
    /// The statements a stated side or an absence rests on, each quoted.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub statements: Vec<Value>,
    /// The claim written for a derived side.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub claim: Option<String>,
}

/// One atom's derivation, as the build keeps it beside the atlas.
#[derive(Debug, Clone, Serialize)]
pub struct DerivedValue {
    pub stage: DeriveStage,
    #[serde(rename = "type")]
    pub type_name: String,
    pub attribute: String,
    pub atom: String,
    pub derived: String,
    #[serde(flatten)]
    pub outcome: DerivedOutcome,
    /// Atoms a `[!set]` filter dropped on the way.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub excluded: Vec<String>,
    /// Readings of a reference that name no record: kept here, never held.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unresolved: Vec<UnresolvedReading>,
    /// Records a reference names that the atom holds though their membership
    /// in an exclusion set over the type is unjudged (a condition's attribute
    /// absent, `conditions_hold` is `None`): served, and said so here.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unjudged: Vec<String>,
    /// The value the atom held before, when the derivation changed it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replaced: Option<Value>,
    /// Rule, source, and assignment lineage for a protocol fold.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protocol: Option<DerivedProtocolAudit>,
    /// World, statements and supports for an elimination fold.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub eliminate: Option<DerivedEliminateAudit>,
    /// The bench of a subject and each member's side (`bench`, spec/ONTOLOGY.md
    /// §4.3): its rows, statements and coverage, the receipt.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bench: Option<DerivedBenchAudit>,
    /// The derivation as the value's source (C3). Code computes it from the
    /// declared path and fold, over inputs whose own precisions they carry;
    /// no precision of the fold's output is declared or estimated yet.
    pub by: crate::enrichment::atlas::precision::SourcePrecision,
}

/// A statement's reading of a reference that names no record of its type:
/// a proposal the build never mints into a record, cited where it was read.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct UnresolvedReading {
    /// The statement that read it.
    pub claim: String,
    /// The statement's document, when it is in one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub document: Option<String>,
    /// What the statement read.
    pub words: Value,
    /// Where the document holds them.
    pub evidence: String,
    /// Why they name no record.
    pub why: String,
}

/// Per attribute, what one stage did.
#[derive(Debug, Clone, Default, Serialize)]
pub struct DerivedTally {
    pub atoms: usize,
    pub outcomes: BTreeMap<&'static str, usize>,
    /// Atoms a `[!set]` filter dropped, over every derivation of the attribute.
    pub excluded: usize,
    /// Atoms of a set's type lacking an attribute it reads: in no set, out of no set.
    pub unjudged: usize,
    /// Readings of a reference that named no record (`UnresolvedReading`).
    pub unresolved: usize,
    /// Per document read, how it came to be held or not (`membership`).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub documents: BTreeMap<&'static str, usize>,
}

/// `(type.attribute, tally)` for each attribute one stage derived.
pub type DerivedReport = BTreeMap<String, DerivedTally>;
