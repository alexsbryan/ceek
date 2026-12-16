// SPDX-License-Identifier: AGPL-3.0-or-later
//! Membership over time (`spec/ONTOLOGY.md` §4.3, an Addition the operator
//! approved 2026-11-25): a table of terms, each row a holder, the seat or
//! title held and the dates it was held. Two uses of one table. A paper's
//! title ("THE CHIEF JUSTICE") names the one holder of that title on the
//! paper's own date (law T1). The holders sitting on a subject's date, less
//! each one a paper states took no part, are a closed world, the bench, and a
//! side the opinion of the Court gives is derived for each member no paper
//! states otherwise for, only when every paper of the subject was judged
//! (laws T2-T5). Every name is the recipe's: code knows a table, holders,
//! titles, dates, a bench and sides.

use serde::{Deserialize, Serialize};

/// `[[enrichment.ontology.tenures]]`: one table of terms and how it is read.
/// The column keys name the table's own headers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TenureDecl {
    /// The CSV of terms, beside the recipe, pinned by its sha256: a table
    /// that hashes otherwise refuses the build.
    pub table: TenureTableDecl,
    /// The declared entity type whose records hold the terms (`person`).
    pub holder: String,
    /// The table column holding the holder's identity value (a `handle`). A
    /// row whose cell is empty names no record: it counts as no row.
    pub holder_key: String,
    /// The column naming the seat or title the row's term is of.
    pub role: String,
    /// The column holding the first day of the term, `YYYY-MM-DD`.
    pub from: String,
    /// The column holding the day the term ended, `YYYY-MM-DD`, or `present`
    /// for an open term, the last day held. A term holds on a date `d` when
    /// `from <= d <= to`; on a day one term ends and another begins both hold,
    /// a title then held by both is refused and no bench is derived that day.
    pub to: String,
    /// The titles a paper names a holder by: each a role of the table and the
    /// forms that name its holder (`"THE CHIEF JUSTICE"`), compared as an
    /// identity value is (case and spacing folded).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub titles: Vec<TitleDecl>,
    /// The document field that dates a paper, RFC 2822 or ISO 8601.
    pub date: String,
    /// A fixed form in which a paper states its own date in its text, a
    /// regular expression whose group `date` holds it (`Decided (?P<date>…)`,
    /// `Month D, YYYY` or ISO 8601). A paper has every date its field and its
    /// text give it; a title or a bench that differs between them is refused,
    /// naming the dates, never chosen between. Absent: the field alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stated: Option<String>,
    /// The bench: the holders sitting on a subject's date as a closed world.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bench: Option<BenchDecl>,
}

/// Where the table is: `path` relative to the recipe's directory (or `~/`, or
/// absolute), and the sha256 of its bytes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TenureTableDecl {
    /// The file, relative to the recipe's directory, `~/`, or absolute.
    pub path: String,
    /// The sha256 of its bytes, hex.
    pub sha256: String,
    /// Where the build found `path`: under the installed recipe's directory.
    /// Never written by a recipe (`serde(skip)`); set by the build before it
    /// reads the table, so a receipt cites `path` as declared.
    #[serde(skip)]
    pub found: Option<String>,
}

/// A title: a role the table names, and the forms that name its holder.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TitleDecl {
    /// The role, as the table's `role` column spells it.
    pub role: String,
    /// The words that name the role's holder in a paper.
    pub forms: Vec<String>,
}

/// The bench of a subject (a case): who sat, and the side each took.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BenchDecl {
    /// The declared entity type a bench sits on (`case`); its papers are the
    /// documents whose fields name its record.
    pub subject: String,
    /// The claim kind stating one member's side (`vote`), about `subject`.
    pub claim_kind: String,
    /// Its `ref` field naming the member, a `ref` to the holders' type.
    pub member: String,
    /// Its closed text field holding the side.
    pub side: String,
    /// The claim kind stating the opinion of the Court (`court_opinion`),
    /// about `subject`: without a statement of it nothing is derived.
    pub court: String,
    /// The side, one of `side`'s values, that the opinion of the Court gives
    /// every member no paper notes otherwise (`majority`).
    pub gives: String,
    /// The statements that a holder took no part: off the bench.
    pub absent: BenchAbsentDecl,
}

/// The claim kind stating that a holder took no part in a subject.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BenchAbsentDecl {
    /// The claim kind (`took_no_part`), about `subject`.
    pub claim_kind: String,
    /// Its `ref` field naming the holder.
    pub member: String,
}

/// The derivation kind a bench line carries on `derived_decisions.jsonl`
/// (`derived`), and the reserved attribute a derived side carries its receipt
/// in. Closed-set members of §4.3.
pub const BENCH: &str = "bench";
pub const BENCH_DERIVED_ATTRIBUTE: &str = "__derived_by_bench";
