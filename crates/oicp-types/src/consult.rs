// SPDX-License-Identifier: AGPL-3.0-or-later
//! `consult` (`docs/oicp-v0.7.md` §2.20, corpus-engine-core's own; zoracite
//! order c7-interlocutor, I2): a stretch of a writer's document read as an
//! argument against the corpus they keep. The answer is the corpus's
//! considerations: passages that bear on the question a step of the
//! stretch works on, each with how it bears and whose view it gives.
//!
//! A consideration says how a passage bears, never that the writer is
//! wrong. Its relation and stance are attested: a reading gave them and an
//! independent second reading agreed. A consideration the second reading
//! disagreed with is withheld and counted. A client that asks for them gets
//! the disagreements too, each with what the second reading gave: what to
//! show from both readings is the client's to decide. A reading whose
//! relation or stance this crate does not know is never returned. Its words
//! (the "have you considered" and the why) are model text, checked statement
//! by statement against the passage and the writer's text, and struck by
//! deletion only.
//! Ranges are half-open code-point counts, as everywhere in the evidence
//! extension ([`crate::evidence`]).

use serde::{Deserialize, Serialize};

use crate::evidence::{DocumentUnavailable, Excluded, Span, Unavailable};

/// The route.
pub const CONSULT_ENDPOINT: &str = "/oicp/v1/consult";

/// The named refusals of the consult route, each as `{"error": "<reason>"}`.
pub mod reasons {
    /// The document is empty or whitespace.
    pub const EMPTY_TEXT: &str = "empty text";
    /// The stretch does not lie inside the document.
    pub const STRETCH_OUTSIDE: &str = "stretch outside the text";
    /// This host has no consult models configured.
    pub const NOT_CONFIGURED: &str = "consult not configured";
    /// Consult reads one corpus, the writer's library.
    pub const ONE_CORPUS: &str = "consult reads one corpus";
}

/// A half-open code-point range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Range {
    /// The first code point.
    pub start: u64,
    /// One past the last.
    pub end: u64,
}

/// `POST /oicp/v1/consult`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConsultRequest {
    /// The whole document: the context the host may read.
    pub text: String,
    /// The stretch consulted; the whole document when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stretch: Option<Range>,
    /// The corpus read, the writer's library: exactly one.
    pub corpora: Vec<String>,
    /// What a step keeps for the second reading; the host's own when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep: Option<Keep>,
    /// Return what the second reading read otherwise, in `disagreed`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub disagreed: bool,
    /// Return, for every step, every passage its reader saw and how far
    /// each got, in `trace`: a bench's aid, read by no client.
    #[serde(default, skip_serializing_if = "is_false")]
    pub trace: bool,
    /// The client reads `consult:facts` (zoracite c12-stages-skeleton):
    /// from a host that sends facts, it is given every consideration its
    /// facts were found for, whatever its relation, its verification, or
    /// whether it was checked; what to show is the client's. Unset, a host
    /// returns only what a client reading no facts can read: a
    /// consideration with a relation, and an agreement.
    #[serde(default, skip_serializing_if = "is_false")]
    pub facts: bool,
    /// v0.8 §2.22 (`evidence:scoped`): the text names every passage must be
    /// cut from ("in this paper"); the catalogue the readers see is theirs
    /// alone. Empty means any text of the corpus.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub documents: Vec<String>,
    /// v0.8 §2.22 (`evidence:scoped`): ranges no passage may overlap, and
    /// no reader is shown.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclude: Vec<Excluded>,
    /// v0.8 §2.23 (`evidence:served`): the privacy envelope. Absent, the
    /// consult is served as before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oicp: Option<crate::evidence::PrivacyEnvelope>,
}

fn is_false(b: &bool) -> bool {
    !*b
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

/// Considerations a step keeps for the second reading, strongest first, in
/// two groups.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Keep {
    /// Those whose relation faces the step: nuances, answers otherwise,
    /// tests its edge, contradicts.
    pub face: u32,
    /// Those that would be cited: supports, is the source.
    pub cite: u32,
}

/// How a passage bears on the question a step works on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Relation {
    /// The passage backs the step, in its author's own view.
    Supports,
    /// It accepts the step but adds a condition, an exception or a
    /// distinction, a limit on a qualifier the step depends on among them
    /// (`tests_edge`, folded in, still reads as one).
    #[serde(alias = "tests_edge")]
    Nuances,
    /// It gives a different answer to the step's question.
    AnswersOtherwise,
    /// It is the text the step names, quotes, summarises or adapts.
    IsSource,
    /// It is about the same thing, and the two cannot both be true.
    Contradicts,
}

/// Whose view a passage gives, inside its source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stance {
    /// The author's own view.
    Author,
    /// A view the author reports.
    Reported,
    /// A view reported in order to reject it.
    Rebutted,
    /// A character or a speaker.
    Character,
}

/// What one reading made of a passage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reading {
    /// The relation it gave.
    pub relation: Relation,
    /// The stance it gave.
    pub stance: Stance,
}

/// What the map made of one step: the question it works on, the claim it
/// makes, the words that carve the claim's boundary, and the names it
/// carries. A bench's aid, in the trace.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepAnnotation {
    /// The question the step works on, in the note's own terms.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub question: String,
    /// The writer's answer or assertion, qualifiers kept.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub claim: String,
    /// Words that carve the claim's boundary.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub qualifiers: Vec<String>,
    /// Thinkers or works the step names.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub names: Vec<String>,
}

/// The screen's decision on one passage, as the model gave it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenTrace {
    /// Whether it said the passage bears on what the step says.
    pub speaks: bool,
    /// One sentence saying what the passage says, when it spoke.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub says: String,
    /// The whole sentences it copied, when it spoke.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub quote: String,
}

/// One reading as the model gave it, before the host parses it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadingTrace {
    /// Whether it said the passage speaks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speaks: Option<bool>,
    /// The relation it named, as written.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub relation: String,
    /// The stance it named, as written.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub stance: String,
    /// Whose view it named, when not the author's.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub party: String,
    /// The passage's words it said push back.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub limit: String,
    /// The step's words it said they push back on.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub limited: String,
    /// The words it wrote for the writer, before the check.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub consider: String,
    /// How it said the passage bears, before the check.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub why: String,
    /// How strongly it said the passage bears.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strength: Option<u8>,
}

/// Where a related passage stood in its step's keep.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeepTrace {
    /// `facing` (nuances, answers otherwise, contradicts) or `cited`
    /// (supports, is the source).
    pub group: String,
    /// Its place in the group, from 0, strongest first.
    pub rank: u32,
    /// Whether it was kept for the second reading.
    pub kept: bool,
}

/// The words check's result, as the model gave it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WordsTrace {
    /// The pieces kept from the consider sentence.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub consider: Vec<String>,
    /// The pieces kept from the why sentence.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub why: Vec<String>,
    /// How many statements were struck.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub struck: u64,
}

/// The words shown the writer: model text, checked against the passage and
/// the writer's text, struck by deletion only. Either may be empty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Words {
    /// One sentence beginning "Have you considered".
    pub consider: String,
    /// How the passage bears on the step's question.
    pub why: String,
}

/// One consideration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Consideration {
    /// The step of the document it bears on.
    pub step: Range,
    /// The passage, on its stored text, cut on whole sentences.
    pub span: Span,
    /// The relation, as both readings gave it; the first's in `disagreed`.
    /// Under `consult:facts`, the relation the facts define for a client
    /// that reads none, absent when they define none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relation: Option<Relation>,
    /// The stance, as both readings gave it; the first's in `disagreed`.
    /// Under `consult:facts`, the facts' voice where it is a stance, absent
    /// for paratext.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stance: Option<Stance>,
    /// Whose view it is, when not the author's.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub party: String,
    /// What the writer is shown.
    pub words: Words,
    /// How strongly the first reading said it bears, when it said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strength: Option<u8>,
    /// What the second reading gave, in `disagreed` only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second: Option<Reading>,
    /// `consult:facts`: what the readings found, axis by axis (the first's
    /// in `disagreed`); absent, the consideration reads as before the field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facts: Option<Facts>,
    /// `consult:facts`: the facts the second reading found, in `disagreed`
    /// only, so a client can say whether the readings agree on them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second_facts: Option<Facts>,
    /// One entry per stage the consideration's passage reached, in graph
    /// order (zoracite c12-stages-skeleton; its `spec/CONSULT.md` §2); a
    /// host whose profile keeps none sends none, and the consideration's
    /// bytes are what they were.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub provenance: Vec<Provenance>,
}

/// One stage a passage reached (zoracite c12-stages-skeleton; its
/// `spec/CONSULT.md` §2 and §5): the stage, the adapter its host chose and
/// that adapter's rev, what the stage's calls for this passage cost, and,
/// on the stage that stopped it, why. The first "no" a passage met is the
/// entry that carries a `why`, so it is read, never inferred.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Provenance {
    /// The stage, by the host's name for it.
    pub stage: String,
    /// The adapter the host chose at that stage's port.
    pub adapter: String,
    /// The adapter's rev.
    pub rev: String,
    /// Model calls the stage made for this passage; none when its answer
    /// was already read (a reading is cached by its content).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub calls: u64,
    /// Prompt tokens of those calls.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub tokens_in: u64,
    /// Reply tokens of those calls.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub tokens_out: u64,
    /// Why the passage stopped here; absent on every stage it passed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<Why>,
}

/// What one stage's calls cost over a whole consult (zoracite
/// c12-stages-skeleton): every model call names its stage, and the sums
/// are kept per stage.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StageUsage {
    /// The stage, by the host's name for it.
    pub stage: String,
    /// Model calls made or replayed.
    pub calls: u64,
    /// Prompt tokens, as the endpoints reported them.
    pub tokens_in: u64,
    /// Reply tokens, as the endpoints reported them.
    pub tokens_out: u64,
    /// Seconds the calls took when they were made, summed: a replayed
    /// call counts the latency recorded with its answer, so a replay sums
    /// what the recording took.
    pub latency_s: f64,
}

/// The facts a reading found about a passage and a step (zoracite
/// c12-stages-facts; its ARCHITECTURE §2a and §7): each axis one closed
/// question, independent of the others, every range located by code. The
/// host names no relation from them: what they are shown as is the
/// client's.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Facts {
    /// How far the passage bears on the step.
    pub bearing: Bearing,
    /// How it holds the step's point, at `another_side` or `same_point`
    /// only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holding: Option<Holding>,
    /// The words that show it: the step's, in the document, and the
    /// passage's, in its stored text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence: Option<EvidencePair>,
    /// The passage's words stating a limit, condition or exception on that
    /// point, in its stored text; absent when it states none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<Range>,
    /// Whose view the passage gives.
    pub voice: Voice,
    /// Whether the passage is of the work the step names, quotes or adapts;
    /// absent, unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<bool>,
    /// What the independent check of these facts found; absent, not
    /// checked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verified: Option<Verified>,
    /// The calibrated probability that the facts are right, with what it
    /// was calibrated on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p_right: Option<Prob>,
}

/// How far a passage bears on a step, nearest last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Bearing {
    /// Not on the step at all.
    Unrelated,
    /// On the step's subject, not its point.
    SameSubject,
    /// On another side of the step's question.
    AnotherSide,
    /// On the step's own point.
    SamePoint,
    /// Not on the step's own point, how far off not told: the coarse value
    /// of a reading that asks only whether it is the same point. A fact
    /// never claims more resolution than its reading has.
    NotSamePoint,
}

/// How a passage holds the point it bears on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Holding {
    /// It asserts the point fully.
    Fully,
    /// It asserts part of it.
    Part,
    /// It asserts its negation.
    Negation,
    /// It gives a different answer to the same question.
    OtherAnswer,
}

/// Whose view a passage gives: [`Stance`]'s values and paratext, which is
/// no view (front matter, an index, a note by an editor).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Voice {
    /// The author's own view.
    Author,
    /// A view the author reports.
    Reported,
    /// A view reported in order to reject it.
    Rebutted,
    /// A character or a speaker.
    Character,
    /// Not the work's text.
    Paratext,
}

/// What the independent check of a reading's facts found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verified {
    /// It found them right.
    Confirmed,
    /// It found them wrong, by the passage's words at `span`.
    Falsified {
        /// The words that falsify them, in the passage's stored text.
        span: Range,
    },
    /// It found other facts: the second reading's, carried in the
    /// consideration's `second_facts`. Never "could not judge".
    Disagreed,
    /// It could not say.
    CouldNotJudge,
}

/// The words that show how a passage bears: the step's, in the writer's
/// document, and the passage's, in its stored text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvidencePair {
    /// The step's words, code points of the document.
    pub step: Range,
    /// The passage's words, code points of its stored text.
    pub passage: Range,
}

/// A calibrated probability that a reading's facts are right.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Prob {
    /// The probability, in `[0, 1]`.
    pub p: f64,
    /// What it was calibrated on.
    pub calibration: CalibrationRef,
}

/// What a probability was calibrated on: the consulter's revision, the set
/// it was fitted on, and the judge whose labels it was fitted to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalibrationRef {
    /// The consulter's `rev`.
    pub consulter_rev: String,
    /// The truth rev the fit holds for ([`Revs::truth`]): a reply under
    /// another is uncalibrated. Absent in a reference written before it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truth_rev: Option<String>,
    /// The fit set's name.
    pub fit_set: String,
    /// The judge's name.
    pub judge: String,
}

/// What a consult cost.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    /// Model calls made or replayed.
    pub calls: u64,
    /// Prompt tokens, as the endpoints reported them.
    pub tokens_in: u64,
    /// Reply tokens, as the endpoints reported them.
    pub tokens_out: u64,
}

/// A step not read in full: a call its reading needed failed, so what the
/// library holds for it is unknown, not nothing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnreadStep {
    /// The step of the document.
    pub step: Range,
    /// Why, as the failed call said it.
    pub reason: String,
}

/// The reply.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConsultResponse {
    /// The considerations, in the document's order.
    pub considerations: Vec<Consideration>,
    /// Considerations a second reading did not agree with, not shown.
    pub withheld: u64,
    /// When asked: the withheld whose second reading spoke and gave another
    /// relation or stance it knows, in the document's order. Each is still
    /// counted in `withheld`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disagreed: Vec<Consideration>,
    /// Quotations not found in their passage, dropped.
    pub unquoted: u64,
    /// First readings that pushed back without pointing to it, the
    /// passage's words that push back and the step's words they push back
    /// on, each found verbatim: not related, dropped.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub unevidenced: u64,
    /// First readings whose stance the host does not know: could not
    /// judge, dropped before the keep.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub unknown_stance: u64,
    /// The steps not read in full, in the document's order, and why.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unread: Vec<UnreadStep>,
    /// The corpus asked for and not read, and why.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub corpora_unavailable: Vec<Unavailable>,
    /// Who answered: the models' identities.
    pub consulter: String,
    /// What it cost.
    pub usage: Usage,
    /// When asked: every step read, in the document's order, with what its
    /// reader saw.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trace: Vec<StepTrace>,
    /// When a trace is asked: what each stage's calls cost, in graph
    /// order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stages: Vec<StageUsage>,
    /// `consult:facts`: the revisions the facts were found under; absent
    /// from a host whose profile names only its `consulter`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revs: Option<Revs>,
    /// v0.8 §2.21 (`evidence:identity`): the report this reply was served
    /// under. Absent, the reply encodes as before v0.8.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<crate::evidence::ReplyIdentity>,
    /// v0.8 §2.22 (`evidence:scoped`): each text `documents` named that the
    /// corpus does not hold, and why.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub documents_unavailable: Vec<DocumentUnavailable>,
    /// v0.8 §2.23 (`evidence:served`): each model slot the consult's calls
    /// went to; `[]` when it made none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub served: Option<Vec<crate::evidence::ServedSlot>>,
}

/// The revisions a fact graph's reply was found under (zoracite
/// `spec/CONSULT.md` §2): what its facts depend on, and apart from it, what
/// only moves how much was read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Revs {
    /// The hash of the truth-relevant stages (S3-S6, S8, `Calibrate`, S12)
    /// and the compatibility table, in stage order: their adapters' code,
    /// prompts, models and the constants their readings depend on.
    pub truth: String,
    /// The hash of what only moves volume: S1, S2, S4's eager or lazy
    /// reading, S11 and their knobs.
    pub volume: String,
}

/// One step, as its reader read it: the trace's row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StepTrace {
    /// The step of the document.
    pub step: Range,
    /// The heading over it, as the reader was shown it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub heading: String,
    /// The section's thesis, as the map gave it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub thesis: String,
    /// What the map made of it (`framing`, `heading-or-transition`, ...);
    /// absent when it gave nothing.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub kind: String,
    /// What the map made of its question, claim, qualifiers and names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub annotation: Option<StepAnnotation>,
    /// The note around it before, as the reader was shown it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub before: String,
    /// The note around it after, as the reader was shown it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub after: String,
    /// The queries searched for it: the map's, then its own sentences;
    /// none for a heading or a transition.
    pub queries: Vec<String>,
    /// Each passage its hits gave, those read first in the order the reader
    /// was shown them, then those beyond the cap.
    pub passages: Vec<PassageTrace>,
}

/// One passage of a step, and how far it got.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PassageTrace {
    /// The stored text it is cut from, by its `text_sha256`.
    pub doc: String,
    /// The title of the stored text, as the reader was shown it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// The hit's paragraph, cut on whole sentences when longer: code points
    /// of the stored text.
    pub window: Range,
    /// The window's text, as the reader was shown it.
    pub text: String,
    /// The furthest it got.
    pub stage: Stage,
    /// The screen's decision, when it was screened.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen: Option<ScreenTrace>,
    /// The passage as the reader was shown it: the book around the quote,
    /// with the quote between `>>>` and `<<<`, when its quotation was found.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shown: Option<String>,
    /// The first reading, as the model gave it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relate: Option<ReadingTrace>,
    /// Where it stood in its step's keep, when it was related.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep: Option<KeepTrace>,
    /// The first reading's relation and stance, when it gave both in terms
    /// the host knows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first: Option<Reading>,
    /// The first reading's strength, when it gave one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strength: Option<u8>,
    /// Where the screen's quotation stands in the stored text, when found.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote: Option<Range>,
    /// A pushback first reading's `limit`: where the passage's words that
    /// push back stand in the stored text, when found in the window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<Range>,
    /// A pushback first reading's `limited`: where the step's words they
    /// push back on stand in the writer's document, when found in the step.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limited: Option<Range>,
    /// The second reading's relation and stance, when one was taken, spoke,
    /// and gave both in terms the host knows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second: Option<Reading>,
    /// The second reading, as the model gave it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second_reading: Option<ReadingTrace>,
    /// The words check's result, when it ran.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub words: Option<WordsTrace>,
    /// Why it was not shown, naming the stage that stopped it; absent when
    /// it was shown, and in a trace written before the field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<Why>,
    /// `consult:facts`: the facts its readings found, when it got as far
    /// as their derivation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facts: Option<Facts>,
    /// One entry per stage it reached, the stage that stopped it carrying
    /// the `why`; none from a host whose profile keeps none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub provenance: Vec<Provenance>,
}

/// Why a passage was not shown: one reason, naming the stage that stopped
/// it (zoracite c11-fundamentals, research/SYSTEM.md), so a passage that
/// failed can be pointed at the stage that failed it. A failed call is told
/// apart from an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    /// Retrieval: beyond the passages a step reads.
    OverCap,
    /// The screen read it and said it does not speak to the step.
    ScreenSaidNo,
    /// The screen's call failed: never screened.
    ScreenFailed,
    /// Relating it gave no relation the host knows; under `consult:facts`,
    /// not returned to a client that reads no facts, because its facts
    /// define no relation.
    NoRelation,
    /// Relating it failed: never related.
    RelateFailed,
    /// Its quotation was not found in it.
    Unquoted,
    /// It pushed back without its evidence found verbatim.
    Unevidenced,
    /// Its stance is one the host does not know.
    UnknownStance,
    /// Cut by the step's keep.
    Cut,
    /// The second reading disagreed, did not speak, or gave terms the host
    /// does not know.
    SecondDisagreed,
    /// The second reading's call, or its words check's, failed.
    SecondFailed,
    /// The step's reading failed: what it asserts is unknown.
    StepFailed,
    /// The step's reading gave no reply in its shape.
    StepUnparsed,
    /// The step's reading found nothing it asserts.
    StepAssertsNothing,
    /// The passage's reading failed: what it asserts is unknown.
    PassageFailed,
    /// The passage's reading gave no reply in its shape.
    PassageUnparsed,
    /// The passage's reading found nothing it asserts.
    PassageAssertsNothing,
    /// The bearing's call failed: whether it bears is unknown.
    BearingFailed,
    /// The bearing gave no reply in its shape.
    BearingUnparsed,
    /// Not returned to a client that reads no facts: the independent check
    /// found the facts wrong.
    Falsified,
    /// Not returned to a client that reads no facts: the independent check
    /// could not say.
    CouldNotJudge,
}

/// How far a passage got, in the order a passage goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// Beyond the passages a step's reader is shown: never read.
    OverCap,
    /// Shown the screen, which did not say it speaks (or whose call failed:
    /// the step is then `unread`).
    Read,
    /// The screen said it speaks; relating it gave no relation the host
    /// knows, or its call failed.
    Spoke,
    /// Relating it pushed back (contradicts, answers otherwise, tests the
    /// edge, nuances) without pointing to its evidence, the passage's words
    /// and the step's, each found verbatim: not related.
    Unevidenced,
    /// Relating it gave a stance the host does not know: could not judge,
    /// never kept.
    UnknownStance,
    /// Its quotation was not found in it: counted in `unquoted`.
    Unquoted,
    /// Related, and not cut; its second reading's call failed (the step is
    /// then `unread`).
    Related,
    /// Related, and cut by `keep`.
    Cut,
    /// Withheld: the second reading disagreed, or did not speak, or gave a
    /// relation or stance the host does not know.
    Withheld,
    /// Shown, among the considerations.
    Shown,
}

#[cfg(test)]
#[path = "consult_tests.rs"]
mod tests;
