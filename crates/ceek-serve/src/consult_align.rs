// SPDX-License-Identifier: AGPL-3.0-or-later
//! The same-point stage (zoracite c11-fundamentals, `SYSTEM.md`'s "Align",
//! and the derivation inside "Relate"). The prompt is zoracite's
//! `explorations/fundamentals/compiled.py` `GRADED`, asked of the step's
//! claim as the map gave it rather than of statements read from the step,
//! and asked for the words the two meet on; in
//! `data/consult_stage_prompts.json`.
//!
//! A same-point decision over statements read once per side was right 0.99
//! when it said yes, where no relation prompt asked of the pair was
//! (`CONVERGENCE.md` §1). So the stage asks one question: which passage
//! statement comes nearest to what the step claims, how near (a [`Grade`]),
//! and, when it meets the step's point or another side of it, whether it
//! [`Holds`] what the step says, part of it or its opposite, and on which
//! words of each. Code finds both words verbatim, or the stage abstains.
//!
//! Every way the stage gives no alignment is an [`Abstain`] with its
//! reason, an answer in its own right; only a failed call is an `Err`.
//!
//! [`derive`] then gives the relation from the alignment and the voice
//! alone, by a table. It never reads the passage's conditions: a rule
//! "a condition the step leaves out is a nuance" turned 58 backs into
//! nuance (`CONVERGENCE.md` §1, the dead end), and nuance is left to be
//! decided ([`Holds::Limits`]).

use oicp_types::consult::{Range, Relation, Stance, StepAnnotation};
use serde::{Deserialize, Serialize};

use serde_json::Value;

use super::extract::{Frame, PassageClaim, Unread, Voice, STAGE_PROMPTS};
#[cfg(test)]
use super::host::{tokens, Knobs};
use super::{fill, locate, range_of, str_of, Asker, Asking, Cost, Role, Step};

/// How near the nearest passage statement comes to what the step claims.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "grade", rename_all = "snake_case")]
pub enum Grade {
    /// A statement about the very thing the step's claim asserts: the same
    /// subject, and the same property, event or relation.
    SamePoint(Meets),
    /// The same subject and the same question, another side or part of it.
    AnotherSide(Meets),
    /// Only the same subject in general.
    SameSubject,
    /// None of these.
    Unrelated,
}

/// How a passage statement that meets the step holds what the step claims,
/// and the words the two meet on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Meets {
    pub holds: Holds,
    /// The step's words, in the writer's document's code points.
    pub step_words: Range,
    /// The window's words, in the book's code points.
    pub passage_words: Range,
}

/// What a passage statement that meets the step holds of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Holds {
    /// It asserts what the step says, or more.
    Same,
    /// It asserts it only in part, saying less than it.
    Part,
    /// The two cannot both be true.
    Opposite,
    /// NUANCE, UNDECIDED. Reserved for the nuance the operator's ruling
    /// names (`CONVERGENCE.md` §6, ruling 1): the passage states a
    /// condition, a scope or an exception on the same point. No prompt asks
    /// it and the reading never gives it, and [`derive`] shows nothing for
    /// it until the operator decides how it is read.
    Limits,
}

/// The nearest passage statement, and how near it comes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Alignment {
    /// Its index in [`PassageClaim::statements`]. A passage with no
    /// statement on the step's subject is [`Abstain::NoStatementNear`].
    pub nearest: usize,
    #[serde(flatten)]
    pub grade: Grade,
}

/// Why the stage gives no alignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Abstain {
    /// The step claims nothing, or the passage asserts nothing: no call.
    NothingAsserted,
    /// The passage makes no statement on the step's subject.
    NoStatementNear,
    /// A meeting whose step's words or passage's words were not found.
    UnlocatedEvidence,
    /// The reply held no JSON, or JSON not in the stage's shape.
    Unparseable,
}

/// What the stage gave.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Aligned {
    Alignment(Alignment),
    Abstain(Abstain),
}

/// The same-point stage at today's constants, on the reader
/// ([`align_as`]).
#[cfg(test)]
pub(super) async fn align(
    asker: &Asker<'_>,
    annotation: &StepAnnotation,
    step: &Step,
    frame: &Frame<'_>,
    claim: &PassageClaim,
) -> Result<Aligned, String> {
    let asked = Asked {
        stage: "bearing",
        role: Role::Reader,
        asking: Asking {
            think: false,
            max_tokens: tokens(Knobs::default().align_tokens),
        },
    };
    align_as(asker, asked, annotation, step, frame, claim)
        .await
        .map(|(aligned, _)| aligned)
}

/// Who asks the same-point question: for which stage, of which endpoint,
/// at which knobs.
#[derive(Clone, Copy)]
pub(super) struct Asked {
    pub(super) stage: &'static str,
    pub(super) role: Role,
    pub(super) asking: Asking,
}

/// The same-point stage: the step's claim (the map's annotation of
/// `step`) against `claim`, the reading of `frame`, and what the call
/// cost. Asked once ([`Asker::read`]). `Err` when the call failed, so
/// whether the passage meets the step is unknown.
pub(super) async fn align_as(
    asker: &Asker<'_>,
    asked: Asked,
    annotation: &StepAnnotation,
    step: &Step,
    frame: &Frame<'_>,
    claim: &PassageClaim,
) -> Result<(Aligned, Cost), String> {
    if annotation.claim.trim().is_empty() || claim.statements.is_empty() {
        return Ok((Aligned::Abstain(Abstain::NothingAsserted), Cost::default()));
    }
    let qualifiers = if annotation.qualifiers.is_empty() {
        "(none)".to_string()
    } else {
        annotation.qualifiers.join("; ")
    };
    let prompt = fill(
        &STAGE_PROMPTS.align,
        &[
            ("step", step.text.as_str()),
            ("question", annotation.question.as_str()),
            ("claim", annotation.claim.as_str()),
            ("qualifiers", &qualifiers),
            ("passage_statements", &listed(claim)),
            ("passage", &frame.shown()),
        ],
    );
    let phase = match asked.role {
        Role::Second => "consult-verify-align",
        Role::Cheap | Role::Reader => "consult-align",
    };
    let (reply, cost) = asker
        .read(asked.stage, asked.role, phase, prompt, asked.asking)
        .await;
    let reply = match reply {
        Ok(reply) => reply,
        Err(Unread::Failed(why)) => return Err(why),
        Err(Unread::Unparseable) => return Ok((Aligned::Abstain(Abstain::Unparseable), cost)),
    };
    let aligned = match alignment(&reply, step, frame, claim) {
        Ok(a) => Aligned::Alignment(a),
        Err(why) => Aligned::Abstain(why),
    };
    Ok((aligned, cost))
}

/// The passage's statements as the stage is shown them: `p1 (voice): says`,
/// each condition under it as `p1.c1 (kind): words`, its words as the
/// reading gave them (found in the frame), as the measured readings listed
/// them (zoracite `compiled.py` `listed_passage`).
pub(super) fn listed(claim: &PassageClaim) -> String {
    claim
        .statements
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let mut line = format!("p{} ({}): {}", i + 1, s.voice.term(), s.says);
            for (j, c) in s.conditions.iter().enumerate() {
                line.push_str(&format!(
                    "\n  p{}.c{} ({}): {}",
                    i + 1,
                    j + 1,
                    c.kind.term(),
                    c.words
                ));
            }
            line
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The alignment `reply` gives, its words found: the step's in `step`, the
/// passage's inside the window.
fn alignment(
    reply: &Value,
    step: &Step,
    frame: &Frame<'_>,
    claim: &PassageClaim,
) -> Result<Alignment, Abstain> {
    // `"none"` (or null) is the prompt's word for no statement on the
    // step's subject; any other id names one of the claim's statements.
    let id = match reply.get("nearest") {
        Some(Value::Null) => return Err(Abstain::NoStatementNear),
        Some(Value::String(s)) if s == "none" => return Err(Abstain::NoStatementNear),
        Some(Value::String(s)) => s.strip_prefix('p').and_then(|d| d.parse::<usize>().ok()),
        Some(Value::Number(n)) => n.as_u64().and_then(|n| usize::try_from(n).ok()),
        Some(Value::Bool(_) | Value::Array(_) | Value::Object(_)) | None => None,
    };
    let nearest = id
        .filter(|k| (1..=claim.statements.len()).contains(k))
        .map(|k| k - 1)
        .ok_or(Abstain::Unparseable)?;
    let grade = match str_of(reply, "grade") {
        "same point" => Grade::SamePoint(meets(reply, step, frame)?),
        "another side" => Grade::AnotherSide(meets(reply, step, frame)?),
        "same subject" => Grade::SameSubject,
        "unrelated" => Grade::Unrelated,
        _ => return Err(Abstain::Unparseable),
    };
    Ok(Alignment { nearest, grade })
}

/// A meeting's holds and its evidence pair, each word found.
fn meets(reply: &Value, step: &Step, frame: &Frame<'_>) -> Result<Meets, Abstain> {
    let holds = match str_of(reply, "holds") {
        "same" => Holds::Same,
        "part" => Holds::Part,
        "opposite" => Holds::Opposite,
        _ => return Err(Abstain::Unparseable),
    };
    let chars: Vec<char> = step.text.chars().collect();
    let step_words = locate(&chars, (0, chars.len()), str_of(reply, "step_words"))
        .map(|(a, b)| range_of((step.at + a, step.at + b)));
    let passage_words =
        locate(frame.book(), frame.window(), str_of(reply, "passage_words")).map(range_of);
    match (step_words, passage_words) {
        (Some(step_words), Some(passage_words)) => Ok(Meets {
            holds,
            step_words,
            passage_words,
        }),
        (None, _) | (_, None) => Err(Abstain::UnlocatedEvidence),
    }
}

/// Whether a relation backs the step or pushes back on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Class {
    Backs,
    PushesBack,
}

/// How much of the step a relation is shown against.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// The step's claim as a whole.
    Step,
    /// Only what the evidence's step words state.
    StepWords,
}

/// A relation the alignment gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shown {
    pub class: Class,
    pub relation: Relation,
    pub scope: Scope,
    /// The statement's voice, as consult's stance.
    pub stance: Stance,
    /// The statement, its index in [`PassageClaim::statements`].
    pub statement: usize,
    /// The evidence: the step's words, in the document's code points.
    pub step_words: Range,
    /// The evidence: the window's words, in the book's code points.
    pub passage_words: Range,
}

/// Why an alignment gives no relation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unshown {
    /// Another side of the step's point: it bears, but backs and pushes
    /// back on nothing the step says.
    AnotherSide,
    /// Only the same subject.
    SameSubject,
    /// Unrelated.
    Unrelated,
    /// The statement is front matter, an editor's note or a caption: no
    /// view in the book a stance names.
    Paratext,
    /// The alignment names a statement the claim does not hold.
    NoSuchStatement,
    /// [`Holds::Limits`]: nuance, not yet decided.
    NuanceUndecided,
}

/// The relation an alignment gives, or why none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Derived {
    Shown(Shown),
    NotShown(Unshown),
}

/// The relation, from `alignment` and the voice of the statement it names
/// in `claim` alone, by this table:
///
/// | Grade | Holds | Derived |
/// |---|---|---|
/// | same point | same | backs: supports, the step as a whole |
/// | same point | part | backs: supports, only what `step_words` state |
/// | same point | opposite | pushes back: contradicts |
/// | same point | limits | not shown: nuance, undecided |
/// | another side | any | not shown |
/// | same subject | | not shown |
/// | unrelated | | not shown |
///
/// The statement's voice is the stance: author, reported, rebutted and
/// character as consult's [`Stance`] names them. The relation is the
/// statement's, and the stance says whose it is, as consult's readings
/// pair them: a rebutted statement that backs the step is shown as backing
/// in the rebutted voice, and what is shown of it is the policy's. A
/// paratext statement is no view in the book a stance names: not shown.
///
/// The statement's conditions are never read here. A condition the step
/// leaves out is not a nuance (`CONVERGENCE.md` §1, the dead end); nuance
/// is a passage that states a condition, scope or exception on the same
/// point (§6, ruling 1), and how the stage asks it is not yet decided.
pub fn derive(alignment: &Alignment, claim: &PassageClaim) -> Derived {
    let Some(statement) = claim.statements.get(alignment.nearest) else {
        return Derived::NotShown(Unshown::NoSuchStatement);
    };
    let meets = match alignment.grade {
        Grade::SamePoint(meets) => meets,
        Grade::AnotherSide(_) => return Derived::NotShown(Unshown::AnotherSide),
        Grade::SameSubject => return Derived::NotShown(Unshown::SameSubject),
        Grade::Unrelated => return Derived::NotShown(Unshown::Unrelated),
    };
    let stance = match statement.voice {
        Voice::Author => Stance::Author,
        Voice::Reported => Stance::Reported,
        Voice::Rebutted => Stance::Rebutted,
        Voice::Character => Stance::Character,
        Voice::Paratext => return Derived::NotShown(Unshown::Paratext),
    };
    let (class, relation, scope) = match meets.holds {
        Holds::Same => (Class::Backs, Relation::Supports, Scope::Step),
        Holds::Part => (Class::Backs, Relation::Supports, Scope::StepWords),
        Holds::Opposite => (Class::PushesBack, Relation::Contradicts, Scope::Step),
        // NUANCE, UNDECIDED (CONVERGENCE §6, ruling 1). Not implemented:
        // the operator decides how the stage asks a condition, scope or
        // exception the passage states on the same point, and what it is
        // shown as. Until then it is withheld, with its reason.
        Holds::Limits => return Derived::NotShown(Unshown::NuanceUndecided),
    };
    Derived::Shown(Shown {
        class,
        relation,
        scope,
        stance,
        statement: alignment.nearest,
        step_words: meets.step_words,
        passage_words: meets.passage_words,
    })
}

#[cfg(test)]
#[path = "consult_align_tests.rs"]
mod tests;
