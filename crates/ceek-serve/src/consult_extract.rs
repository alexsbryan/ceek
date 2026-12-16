// SPDX-License-Identifier: AGPL-3.0-or-later
//! The passage reading (zoracite c11-fundamentals, `SYSTEM.md`'s "Extract
//! passage"): what a passage asserts, read once per library and apart from
//! any step. The prompt is zoracite's `explorations/fundamentals/compiled.py`
//! `PASSAGE`, verbatim, in `data/consult_stage_prompts.json`; the code is
//! its `located_passage`.
//!
//! - The reader is shown the passage's [`Frame`]: the window, marked between
//!   `>>>` and `<<<`, with up to [`CONTEXT`] code points of the book either
//!   side, as consult's first reading is shown it.
//! - It gives up to [`STATEMENTS`] statements, each with its anchor (the
//!   window's own words), up to [`CONDITIONS`] conditions (the frame's
//!   words), a [`Voice`], and a cue when the voice is not the author's.
//! - Code finds every one of those words verbatim, typography and white
//!   space aside ([`locate`]). A statement whose anchor is not inside the
//!   window is dropped; a condition or a cue not in the frame is dropped;
//!   each is counted ([`Dropped`]). A voice or a kind outside the closed
//!   sets is dropped and counted too: it is never read as one it is not.
//! - A reply that holds no JSON, or JSON not in the reading's shape, is
//!   [`Unread::Unparseable`], never an empty claim: a passage that asserts
//!   nothing is an answer, and one the reading could not give is not.
//!
//! The reading's request is the stage's prompt and the frame, so the answer
//! store, which keys a request by its body, answers a frame read before
//! with no call: a library is read once per prompt rev and model. The claim
//! names both ([`PassageClaim::frame`], [`PassageClaim::rev`]).
//!
//! The stage prompts join the consulter's `rev` ([`consulter_prompts`],
//! [`consulter_reading`]).

use std::sync::LazyLock;

use oicp_types::consult::Range;
use serde::{Deserialize, Serialize};

#[cfg(test)]
use super::host::tokens;
use super::host::Knobs;
use super::{
    fill, locate, range_of, Asker, Asking, Cost, Role, CONTEXT, PROMPTS_JSON, READING, READ_TOKENS,
};

/// Statements a passage reading keeps, its first ones.
pub const STATEMENTS: usize = 4;
/// Conditions a statement keeps, its first ones.
pub const CONDITIONS: usize = 3;
/// The passage reading's reply budget.
pub const EXTRACT_TOKENS: u32 = READ_TOKENS;
/// The same-point reading's reply budget.
pub const ALIGN_TOKENS: u32 = READ_TOKENS;

/// The stages' prompts, the bytes the crate loads.
pub const STAGE_PROMPTS_JSON: &str = include_str!("../data/consult_stage_prompts.json");

#[derive(Deserialize)]
pub(super) struct StagePrompts {
    pub(super) passage: String,
    pub(super) align: String,
}

pub(super) static STAGE_PROMPTS: LazyLock<StagePrompts> = LazyLock::new(|| {
    serde_json::from_str(STAGE_PROMPTS_JSON)
        .expect("data/consult_stage_prompts.json is the stages' prompts")
});

/// Every constant the stages read or keep by, by name: with a stage's
/// prompt, what its rev covers ([`stage_rev`]), and with the librarian's,
/// what the consulter's does ([`consulter_reading`]).
pub const STAGE_READING: &[(&str, usize)] = &[
    ("STATEMENTS", STATEMENTS),
    ("CONDITIONS", CONDITIONS),
    ("EXTRACT_TOKENS", EXTRACT_TOKENS as usize),
    ("ALIGN_TOKENS", ALIGN_TOKENS as usize),
];

/// The prompt bytes the consulter's `rev` covers: the librarian's
/// (`data/consult_prompts.json`), then the stages'.
pub fn consulter_prompts() -> Vec<u8> {
    let mut bytes = PROMPTS_JSON.as_bytes().to_vec();
    bytes.extend(STAGE_PROMPTS_JSON.as_bytes());
    bytes
}

/// The constants the consulter's `rev` covers: consult's [`READING`], then
/// [`STAGE_READING`].
pub fn consulter_reading() -> Vec<(&'static str, usize)> {
    READING.iter().chain(STAGE_READING).copied().collect()
}

/// [`consulter_reading`]'s names at `knobs`' values: at the defaults, the
/// same list.
pub fn consulter_reading_at(knobs: &Knobs) -> Vec<(&'static str, usize)> {
    let mut reading = knobs.reading();
    reading.extend(knobs.stage_reading());
    reading
}

/// One stage's rev: [`super::revision`] of its prompt and [`STAGE_READING`].
pub fn stage_rev(prompt: &str) -> String {
    super::revision(prompt.as_bytes(), STAGE_READING)
}

/// A passage as a reading is shown it: its window, and up to [`CONTEXT`]
/// code points of the book either side.
#[derive(Debug, Clone, Copy)]
pub struct Frame<'t> {
    book: &'t [char],
    window: (usize, usize),
    around: (usize, usize),
}

impl<'t> Frame<'t> {
    /// `window` of `book` (code points, clipped to it), with [`CONTEXT`] of
    /// the book around it.
    pub fn new(book: &'t [char], window: (usize, usize)) -> Self {
        Frame::with_context(book, window, CONTEXT)
    }

    /// `window` of `book` (code points, clipped to it), with `context` code
    /// points of the book either side.
    pub fn with_context(book: &'t [char], window: (usize, usize), context: usize) -> Self {
        let n = book.len();
        let (a, b) = (window.0.min(n), window.1.min(n));
        let a = a.min(b);
        Frame {
            book,
            window: (a, b),
            around: (a.saturating_sub(context), (b + context).min(n)),
        }
    }

    /// The window, in the book's code points.
    pub fn window(&self) -> (usize, usize) {
        self.window
    }

    /// The frame, in the book's code points.
    pub fn around(&self) -> (usize, usize) {
        self.around
    }

    /// The book's code points.
    pub fn book(&self) -> &'t [char] {
        self.book
    }

    /// The frame as the reading is shown it, as the measured window
    /// readings were shown theirs (zoracite `compiled.py` `wide_cases`):
    /// the book before, ` >>> `, the window, ` <<< `, the book after.
    pub fn shown(&self) -> String {
        let cut = |a: usize, b: usize| self.book[a..b].iter().collect::<String>();
        format!(
            "{} >>> {} <<< {}",
            cut(self.around.0, self.window.0),
            cut(self.window.0, self.window.1),
            cut(self.window.1, self.around.1)
        )
    }

    /// The sha256 of [`Frame::shown`], in hex: what the claim is the
    /// reading of.
    pub fn key(&self) -> String {
        kernel_types::Sha256Hash::of(self.shown().as_bytes()).to_hex()
    }

    /// The book's words in `at`.
    pub fn words(&self, at: Range) -> String {
        let n = self.book.len();
        let (a, b) = ((at.start as usize).min(n), (at.end as usize).min(n));
        self.book[a.min(b)..b].iter().collect()
    }
}

/// Whose statement a passage gives, as the passage presents it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Voice {
    /// The author asserts it.
    Author,
    /// The author reports someone else's view and leaves it standing.
    Reported,
    /// The author reports it in order to reject it.
    Rebutted,
    /// A character or a speaker in a story or a dialogue says it.
    Character,
    /// Front matter, an editor's note, a caption.
    Paratext,
}

impl Voice {
    /// The prompt's term.
    pub fn term(self) -> &'static str {
        match self {
            Voice::Author => "author",
            Voice::Reported => "reported",
            Voice::Rebutted => "rebutted",
            Voice::Character => "character",
            Voice::Paratext => "paratext",
        }
    }

    fn of(term: &str) -> Option<Voice> {
        [
            Voice::Author,
            Voice::Reported,
            Voice::Rebutted,
            Voice::Character,
            Voice::Paratext,
        ]
        .into_iter()
        .find(|v| v.term() == term)
    }
}

/// What a condition limits a statement by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConditionKind {
    Scope,
    Time,
    Degree,
    Condition,
    Exception,
    Cause,
    Comparison,
}

impl ConditionKind {
    /// The prompt's term.
    pub fn term(self) -> &'static str {
        match self {
            ConditionKind::Scope => "scope",
            ConditionKind::Time => "time",
            ConditionKind::Degree => "degree",
            ConditionKind::Condition => "condition",
            ConditionKind::Exception => "exception",
            ConditionKind::Cause => "cause",
            ConditionKind::Comparison => "comparison",
        }
    }

    pub(super) fn of(term: &str) -> Option<ConditionKind> {
        [
            ConditionKind::Scope,
            ConditionKind::Time,
            ConditionKind::Degree,
            ConditionKind::Condition,
            ConditionKind::Exception,
            ConditionKind::Cause,
            ConditionKind::Comparison,
        ]
        .into_iter()
        .find(|k| k.term() == term)
    }
}

/// A limit the passage itself states on where, when, for whom or how far a
/// statement holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Condition {
    /// Its words, in the book's code points, inside the frame.
    pub at: Range,
    pub kind: ConditionKind,
    /// Its words as the reading gave them, which code found at `at`.
    #[serde(default)]
    pub words: String,
}

/// One statement the passage makes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Statement {
    /// The statement in one sentence, the model's.
    pub says: String,
    /// The window's words that make it, in the book's code points.
    pub anchor: Range,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conditions: Vec<Condition>,
    pub voice: Voice,
    /// The frame's words that give the statement to someone other than the
    /// author; none for the author's, or when not found.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cue: Option<Range>,
}

/// What a reading gave that was not kept, by why.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dropped {
    /// Statements whose anchor is not inside the window.
    #[serde(default)]
    pub anchor: u32,
    /// Statements whose voice is none of [`Voice`]'s.
    #[serde(default)]
    pub voice: u32,
    /// Conditions not in the frame, or of a kind none of
    /// [`ConditionKind`]'s.
    #[serde(default)]
    pub condition: u32,
    /// Cues not in the frame.
    #[serde(default)]
    pub cue: u32,
    /// Statements beyond [`STATEMENTS`], and conditions beyond
    /// [`CONDITIONS`].
    #[serde(default)]
    pub over: u32,
}

/// What a passage asserts, every word of it found in its frame.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassageClaim {
    /// The frame read ([`Frame::key`]).
    pub frame: String,
    /// The reading's rev ([`passage_rev`]).
    pub rev: String,
    /// None when the passage asserts nothing.
    pub statements: Vec<Statement>,
    pub dropped: Dropped,
}

/// Why a reading gave no answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unread {
    /// The call failed: what the passage asserts is unknown.
    Failed(String),
    /// The reply held no JSON in its asks, or JSON not in the reading's
    /// shape.
    Unparseable,
}

/// The passage reading's rev: its prompt and [`STAGE_READING`].
pub fn passage_rev() -> String {
    stage_rev(&STAGE_PROMPTS.passage)
}

/// The reading's reply, as the prompt's last line shapes it. A member
/// absent or null is a word not given; one of another type is no reply in
/// this shape.
#[derive(Deserialize)]
struct Reply {
    statements: Vec<Said>,
}

#[derive(Deserialize)]
struct Said {
    says: Option<String>,
    anchor: Option<String>,
    conditions: Option<Vec<SaidCondition>>,
    voice: Option<String>,
    cue: Option<String>,
}

#[derive(Deserialize)]
struct SaidCondition {
    words: Option<String>,
    kind: Option<String>,
}

/// The statements of `reply` whose words are found in `frame`: the anchor
/// inside the window, a condition or a cue anywhere in the frame, the
/// first `statements`, each its first `conditions`. What is not found, or
/// not in the closed sets, is dropped and counted.
fn located(
    frame: &Frame<'_>,
    reply: Reply,
    statements: usize,
    conditions: usize,
) -> (Vec<Statement>, Dropped) {
    let mut dropped = Dropped::default();
    let found = |words: Option<&str>, span: (usize, usize)| {
        words
            .and_then(|w| locate(frame.book, span, w))
            .map(range_of)
    };
    let beyond = |n: usize, cap: usize| u32::try_from(n.saturating_sub(cap)).unwrap_or(u32::MAX);
    dropped.over += beyond(reply.statements.len(), statements);
    let mut out = Vec::new();
    for said in reply.statements.into_iter().take(statements) {
        let Some(anchor) = found(said.anchor.as_deref(), frame.window) else {
            dropped.anchor += 1;
            continue;
        };
        let Some(voice) = said.voice.as_deref().and_then(Voice::of) else {
            dropped.voice += 1;
            continue;
        };
        let given = said.conditions.unwrap_or_default();
        dropped.over += beyond(given.len(), conditions);
        let mut kept = Vec::new();
        for c in given.into_iter().take(conditions) {
            let kind = c.kind.as_deref().and_then(ConditionKind::of);
            if let (Some(at), Some(kind)) = (found(c.words.as_deref(), frame.around), kind) {
                kept.push(Condition {
                    at,
                    kind,
                    words: c.words.unwrap_or_default(),
                });
            } else {
                dropped.condition += 1;
            }
        }
        let cue = match voice {
            Voice::Author => None,
            Voice::Reported | Voice::Rebutted | Voice::Character | Voice::Paratext => {
                let cue = found(said.cue.as_deref(), frame.around);
                if cue.is_none() {
                    dropped.cue += 1;
                }
                cue
            }
        };
        out.push(Statement {
            says: said.says.unwrap_or_default(),
            anchor,
            conditions: kept,
            voice,
            cue,
        });
    }
    (out, dropped)
}

/// The passage in `frame`, read by `role`'s endpoint at `knobs` for
/// `stage`: its statements, each word found in the frame, and what the
/// reading cost. Asked once ([`Asker::read`]): a reply holding no JSON is
/// [`Unread::Unparseable`].
pub(super) async fn read_passage_as(
    asker: &Asker<'_>,
    stage: &'static str,
    role: Role,
    knobs: &Knobs,
    asking: Asking,
    frame: &Frame<'_>,
) -> (Result<PassageClaim, Unread>, Cost) {
    let prompt = fill(&STAGE_PROMPTS.passage, &[("passage", &frame.shown())]);
    let phase = match role {
        Role::Second => "consult-verify-passage",
        Role::Cheap | Role::Reader => "consult-passage",
    };
    let (reply, cost) = asker.read(stage, role, phase, prompt, asking).await;
    let claim = reply.and_then(|reply| {
        let reply: Reply = serde_json::from_value(reply).map_err(|_| Unread::Unparseable)?;
        let (statements, dropped) = located(frame, reply, knobs.statements, knobs.conditions);
        Ok(PassageClaim {
            frame: frame.key(),
            rev: passage_rev(),
            statements,
            dropped,
        })
    });
    (claim, cost)
}

/// The passage in `frame`, read by the reader at today's constants: its
/// statements, each word found in the frame.
#[cfg(test)]
pub(super) async fn read_passage(
    asker: &Asker<'_>,
    frame: &Frame<'_>,
) -> Result<PassageClaim, Unread> {
    let knobs = Knobs::default();
    let asking = Asking {
        think: false,
        max_tokens: tokens(knobs.extract_tokens),
    };
    read_passage_as(asker, "passage", Role::Reader, &knobs, asking, frame)
        .await
        .0
}

#[cfg(test)]
#[path = "consult_extract_tests.rs"]
pub(super) mod tests;
