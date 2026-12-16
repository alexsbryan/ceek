// SPDX-License-Identifier: AGPL-3.0-or-later
//! The verifier (zoracite c11-fundamentals, `SYSTEM.md`'s Verify stage;
//! `B-relation.md` §7.3, G1 and G2): the second reading of a proposed
//! relation, on the second endpoint, which tries to falsify the proposal
//! rather than ask the first reading's question again. A second reading
//! that re-asks the same questions shares their errors, and shared errors
//! pass an agreement gate; this one asks two other questions, each blind to
//! the other's answer.
//!
//! - **The premise check** ([`premise_prompt`]) is shown the step, its
//!   claim, and the proposed evidence pair in its frame, and nothing of the
//!   proposal's class, relation or voice: its input type, [`Blind`], holds
//!   none of them. It answers, in closed terms, whether the passage's words
//!   say what they say when read alone, and whether the step's words and the
//!   passage's are about the very same thing (the same subject, and the same
//!   property, event or relation).
//! - **The falsifier** ([`falsifier_prompt`]) is shown the proposal whole
//!   and asked for the reason it does not hold, from a closed list
//!   ([`Reason`]), or that it cannot falsify it. A falsification counts only
//!   with the words that show it, found verbatim by code in the frame
//!   ([`super::locate`], typography aside). One code cannot find is read as
//!   "cannot falsify" and counted ([`Notes::unlocated`]); so is a "reported,
//!   not held" against a proposal that does not give the view as the
//!   author's, which it cannot falsify ([`Notes::moot`]).
//!
//! The [`Verdict`] is total: verified (both premises hold, and not
//! falsified), falsified with its reason and span, a premise refused, or
//! could not judge. A failed or unparseable call is never verified: a
//! refusal or a located falsification settles the verdict on its own, but
//! verified needs both answers.
//!
//! **L24.** zoracite's law shows a consideration "only with the agreement
//! an independent second reading gave it". [`agreement`] maps a verdict to
//! that agreement: [`Verdict::Verified`] is the second reading's agreement
//! on the proposed class, and every other verdict is none. The reading is
//! independent in two senses, one per question:
//! - the premise check has **information independence**: it is blind to the
//!   first reading's conclusion, as today's second reading is blind to the
//!   first reading's answer, and on the other endpoint;
//! - the falsifier has **incentive independence**: it sees the proposal,
//!   but it is asked to break it, not to agree with it, and its "no" counts
//!   only with located words.
//!
//! Neither alone is the blind re-reading today's L24 tests hold
//! (`consult::confirm`): the premise check agrees on premises rather than
//! on a relation, and the falsifier is not blind. Whether L24's wording
//! needs amending to read "agreement" as "premises a blind second reading
//! confirmed, not falsified with a located span" is the operator's
//! ratification, not this module's; it makes no claim on the law's text.
//! What it lends is the class only ([`Agreement::Class`]): the falsifier
//! tests the class the proposal claims, not its fine relation, and its voice
//! only as far as the author's own against a view not held.

use std::sync::LazyLock;

use oicp_types::consult::{Range, Relation, Stance, Usage};
use serde::Deserialize;
use serde_json::Value;

use super::host::{tokens, Knobs};
use super::{fill, locate, pushes_back, Asker, Models, Role};

/// The verifier's prompts, the bytes the crate loads.
pub const PROMPTS_JSON: &str = include_str!("../data/consult_verify_prompts.json");

/// Reply tokens the premise check may use.
pub(super) const PREMISE_TOKENS: u32 = 4000;
/// Reply tokens the falsifier may use.
pub(super) const FALSIFY_TOKENS: u32 = 8000;

/// Every constant the verifier's calls depend on, by name, beyond
/// consult's own ([`super::READING`]): with the prompts, what
/// [`revision`] covers.
pub const VERIFYING: &[(&str, usize)] = &[
    ("PREMISE_TOKENS", PREMISE_TOKENS as usize),
    ("FALSIFY_TOKENS", FALSIFY_TOKENS as usize),
    // The reasons a falsification is read as.
    ("REASONS", 4),
];

#[derive(Deserialize)]
struct Prompts {
    premise: String,
    falsifier: String,
    class: Classes,
    relation: Relations,
    stance: Stances,
}

/// How the falsifier is told each class, each relation and each voice.
#[derive(Deserialize)]
struct Classes {
    backs: String,
    pushes_back: String,
}

#[derive(Deserialize)]
struct Relations {
    supports: String,
    is_source: String,
    nuances: String,
    answers_otherwise: String,
    contradicts: String,
}

#[derive(Deserialize)]
struct Stances {
    author: String,
    reported: String,
    rebutted: String,
    character: String,
}

static PROMPTS: LazyLock<Prompts> = LazyLock::new(|| {
    serde_json::from_str(PROMPTS_JSON)
        .expect("data/consult_verify_prompts.json is the verifier's prompts")
});

/// The consulter's `rev` with the verifier joined: consult's prompts and
/// `prompts`, then [`super::READING`] and `constants`, as
/// [`super::revision`] reads them. The two files are joined on a NUL,
/// which no JSON text holds, so no byte can move from one to the other
/// unseen.
pub fn revision_joined(prompts: &[u8], constants: &[(&str, usize)]) -> String {
    let mut bytes = super::PROMPTS_JSON.as_bytes().to_vec();
    bytes.push(0);
    bytes.extend_from_slice(prompts);
    let joined: Vec<(&str, usize)> = super::READING.iter().chain(constants).copied().collect();
    super::revision(&bytes, &joined)
}

/// The consulter's `rev` once the verifier runs: [`revision_joined`] of
/// this module's prompts and [`VERIFYING`].
pub fn revision() -> String {
    revision_joined(PROMPTS_JSON.as_bytes(), VERIFYING)
}

/// Whether a relation backs the step or pushes back on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    /// It backs the step, or is its source.
    Backs,
    /// It nuances the step, answers its question otherwise, or contradicts
    /// it.
    PushesBack,
}

impl Class {
    /// The class `relation` belongs to.
    pub fn of(relation: Relation) -> Class {
        if pushes_back(relation) {
            Class::PushesBack
        } else {
            Class::Backs
        }
    }
}

/// The step's claim, as the map gave it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Claim {
    /// The question the step works on.
    pub question: String,
    /// The writer's answer or assertion, qualifiers kept.
    pub claim: String,
    /// The words that carve the claim's boundary.
    pub qualifiers: Vec<String>,
}

/// The passage and the book around it, as the readings saw it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    /// The book's text, the passage and its context.
    pub text: String,
    /// Where `text` begins in the book, in code points.
    pub at: u64,
    /// The passage inside it, in the book's code points.
    pub window: Range,
}

/// The proposed evidence pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Evidence {
    /// The step's words, in the writer's document's code points.
    pub step: Range,
    /// The passage's words, in the book's code points.
    pub passage: Range,
}

/// A relation a first reading proposed, with what it rests on: the
/// verifier's whole input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposal {
    /// The step's text.
    pub step: String,
    /// Where `step` begins in the writer's document, in code points.
    pub step_at: u64,
    pub claim: Claim,
    pub frame: Frame,
    /// The proposed class.
    pub class: Class,
    /// The proposed fine relation.
    pub relation: Relation,
    pub evidence: Evidence,
    /// The proposed voice.
    pub stance: Stance,
}

/// Why a proposal could not be put to the verifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// Its class is not its relation's.
    Class,
    /// Its step words are empty, or not inside the step.
    StepWords,
    /// Its window is empty, or not inside the frame.
    Window,
    /// Its passage words are empty, or not inside the frame.
    PassageWords,
}

/// What the premise check is shown: the proposal without its class, its
/// relation or its voice, its evidence cut from their texts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Blind<'a> {
    step: &'a str,
    claim: &'a Claim,
    step_words: String,
    /// The frame, its window between `>>>` and `<<<`.
    passage: String,
    passage_words: String,
}

/// The code points of `chars` that `range` names, where `chars` begins at
/// `at`; `None` when `range` is empty or not inside.
fn cut(chars: &[char], at: u64, range: Range) -> Option<(usize, usize)> {
    let a = usize::try_from(range.start.checked_sub(at)?).ok()?;
    let b = usize::try_from(range.end.checked_sub(at)?).ok()?;
    (a < b && b <= chars.len()).then_some((a, b))
}

impl Proposal {
    /// What the premise check may see. `Err` when an evidence range or the
    /// window does not lie inside its text.
    pub fn blind(&self) -> Result<Blind<'_>, Fault> {
        let step: Vec<char> = self.step.chars().collect();
        let frame: Vec<char> = self.frame.text.chars().collect();
        let (sa, sb) = cut(&step, self.step_at, self.evidence.step).ok_or(Fault::StepWords)?;
        let (wa, wb) = cut(&frame, self.frame.at, self.frame.window).ok_or(Fault::Window)?;
        let (pa, pb) =
            cut(&frame, self.frame.at, self.evidence.passage).ok_or(Fault::PassageWords)?;
        let text = |a: usize, b: usize| frame[a..b].iter().collect::<String>();
        Ok(Blind {
            step: &self.step,
            claim: &self.claim,
            step_words: step[sa..sb].iter().collect(),
            passage: format!(
                "{}>>>{}<<<{}",
                text(0, wa),
                text(wa, wb),
                text(wb, frame.len())
            ),
            passage_words: text(pa, pb),
        })
    }
}

/// The slots both prompts fill from the step, its claim and the passage,
/// filled after the falsifier's own, so no words the writer or the book
/// holds can fill a slot of the proposal's.
fn texts<'a>(blind: &'a Blind<'a>, qualifiers: &'a str) -> [(&'static str, &'a str); 7] {
    [
        ("qualifiers", qualifiers),
        ("question", blind.claim.question.as_str()),
        ("claim", blind.claim.claim.as_str()),
        ("step_words", blind.step_words.as_str()),
        ("passage_words", blind.passage_words.as_str()),
        ("step", blind.step),
        ("passage", blind.passage.as_str()),
    ]
}

/// The qualifiers as a JSON list.
fn qualifiers(claim: &Claim) -> String {
    serde_json::to_string(&claim.qualifiers).unwrap_or_default()
}

/// The premise check's prompt: it can be rendered only from what is blind
/// to the proposal's class, relation and voice.
pub fn premise_prompt(blind: &Blind<'_>) -> String {
    let qualifiers = qualifiers(blind.claim);
    fill(&PROMPTS.premise, &texts(blind, &qualifiers))
}

/// The falsifier's prompt: the proposal whole. `Err` as [`Proposal::blind`].
pub fn falsifier_prompt(proposal: &Proposal) -> Result<String, Fault> {
    let blind = proposal.blind()?;
    let class = match proposal.class {
        Class::Backs => &PROMPTS.class.backs,
        Class::PushesBack => &PROMPTS.class.pushes_back,
    };
    let relation = match proposal.relation {
        Relation::Supports => &PROMPTS.relation.supports,
        Relation::IsSource => &PROMPTS.relation.is_source,
        Relation::Nuances => &PROMPTS.relation.nuances,
        Relation::AnswersOtherwise => &PROMPTS.relation.answers_otherwise,
        Relation::Contradicts => &PROMPTS.relation.contradicts,
    };
    let stance = match proposal.stance {
        Stance::Author => &PROMPTS.stance.author,
        Stance::Reported => &PROMPTS.stance.reported,
        Stance::Rebutted => &PROMPTS.stance.rebutted,
        Stance::Character => &PROMPTS.stance.character,
    };
    let qualifiers = qualifiers(blind.claim);
    let mut values = vec![
        ("class", class.as_str()),
        ("relation", relation.as_str()),
        ("stance", stance.as_str()),
    ];
    values.extend(texts(&blind, &qualifiers));
    Ok(fill(&PROMPTS.falsifier, &values))
}

/// Which question a call asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Question {
    Premise,
    Falsifier,
}

/// Which premise the blind check refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Premise {
    /// The passage's words, read with the book around them, do not say what
    /// they say alone.
    Says,
    /// The step's words and the passage's are not about the very same
    /// thing.
    SameThing,
    /// Both.
    Both,
}

/// Why a proposal does not hold, as the falsifier found it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    /// The passage is on the step's subject but not its point.
    OffPoint,
    /// The view is reported, not held.
    Reported,
    /// It says less than the proposed class claims.
    SaysLess,
    /// It says the opposite.
    Opposite,
}

/// Why no verdict could be reached.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unjudged {
    /// A call failed, or its reply held no JSON.
    Failed { question: Question, error: String },
    /// A reply's JSON held no answer in the question's closed terms.
    Unparsed { question: Question },
    /// The proposal could not be put to the verifier.
    Proposal(Fault),
}

/// What the verifier made of a proposal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// Both premises hold, and the falsifier found no located reason.
    Verified,
    /// The falsifier's reason, with the words that show it, found verbatim
    /// in the frame, in the book's code points.
    Falsified { reason: Reason, span: Range },
    /// The blind check refused a premise.
    PremiseRefused { which: Premise },
    /// No verdict: never verified.
    CouldNotJudge { why: Unjudged },
}

/// What L24 shows a verified proposal as: the independent second reading's
/// agreement, at the depth it reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Agreement {
    /// The same class as the proposal's: both back the step or are its
    /// source, or both push back.
    Class,
}

/// The agreement `verdict` lends its proposal under L24: the class, when
/// verified; none otherwise.
pub fn agreement(verdict: &Verdict) -> Option<Agreement> {
    match verdict {
        Verdict::Verified => Some(Agreement::Class),
        Verdict::Falsified { .. }
        | Verdict::PremiseRefused { .. }
        | Verdict::CouldNotJudge { .. } => None,
    }
}

/// What the verifier read as "cannot falsify" that the falsifier gave as a
/// reason: counted, so a falsifier that names reasons it cannot show is
/// seen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Notes {
    /// A reason whose words code did not find in the frame.
    pub unlocated: u64,
    /// "Reported, not held", against a proposal that gives the view as
    /// someone other than the author's.
    pub moot: u64,
}

impl Notes {
    /// `other`'s counts added to these.
    pub fn add(&mut self, other: Notes) {
        self.unlocated += other.unlocated;
        self.moot += other.moot;
    }
}

/// A proposal's verification, for the reply and the trace.
#[derive(Debug, Clone, PartialEq)]
pub struct Verification {
    pub verdict: Verdict,
    pub notes: Notes,
    /// The premise check's reply, as the model gave it; `None` when its
    /// call failed or was not made.
    pub premise: Option<Value>,
    /// The falsifier's reply, likewise.
    pub falsifier: Option<Value>,
}

/// `proposal` verified on the second endpoint of `models`, and what its
/// calls cost.
pub async fn verify(models: &Models<'_>, proposal: &Proposal) -> (Verification, Usage) {
    let asker = Asker::new(models, Knobs::default());
    let verification = verify_with(&asker, proposal).await;
    (verification, asker.usage())
}

/// [`verify`] on consult's own asker, its usage counted there, for the
/// stage `verify`, at the asker's knobs. Both questions are asked at once,
/// neither told the other's answer.
pub(super) async fn verify_with(asker: &Asker<'_>, proposal: &Proposal) -> Verification {
    let unjudged = |fault| Verification {
        verdict: Verdict::CouldNotJudge {
            why: Unjudged::Proposal(fault),
        },
        notes: Notes::default(),
        premise: None,
        falsifier: None,
    };
    if Class::of(proposal.relation) != proposal.class {
        return unjudged(Fault::Class);
    }
    let (premise, falsifier) = match (proposal.blind(), falsifier_prompt(proposal)) {
        (Ok(blind), Ok(falsifier)) => (premise_prompt(&blind), falsifier),
        (Err(fault), Ok(_) | Err(_)) | (Ok(_), Err(fault)) => return unjudged(fault),
    };
    let knobs = &asker.knobs;
    let (premise, falsifier) = futures::join!(
        asker.ask(
            "verify",
            Role::Second,
            "consult-premise",
            premise,
            tokens(knobs.premise_tokens)
        ),
        asker.ask(
            "verify",
            Role::Second,
            "consult-falsify",
            falsifier,
            tokens(knobs.falsify_tokens)
        ),
    );
    let verification = judged(proposal, premise, falsifier);
    tracing::info!(
        verdict = ?verification.verdict,
        unlocated = verification.notes.unlocated,
        moot = verification.notes.moot,
        "consult: verified"
    );
    verification
}

/// The premise check's closed answer.
#[derive(Deserialize)]
struct PremiseAnswer {
    says: Says,
    same: About,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Says {
    Yes,
    No,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum About {
    Same,
    SameSubject,
    Other,
}

/// The falsifier's closed answer.
#[derive(Deserialize)]
struct FalsifierAnswer {
    reason: Answered,
    #[serde(default)]
    words: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Answered {
    OffPoint,
    Reported,
    SaysLess,
    Opposite,
    Cannot,
}

/// The premise refused, if any.
fn refused(answer: &PremiseAnswer) -> Option<Premise> {
    let says = match answer.says {
        Says::Yes => true,
        Says::No => false,
    };
    let same = match answer.same {
        About::Same => true,
        About::SameSubject | About::Other => false,
    };
    match (says, same) {
        (true, true) => None,
        (false, true) => Some(Premise::Says),
        (true, false) => Some(Premise::SameThing),
        (false, false) => Some(Premise::Both),
    }
}

/// The falsification that stands, if any, and what was read as cannot
/// falsify.
fn falsification(
    proposal: &Proposal,
    answer: &FalsifierAnswer,
) -> (Option<(Reason, Range)>, Notes) {
    let mut notes = Notes::default();
    let reason = match answer.reason {
        Answered::Cannot => return (None, notes),
        Answered::OffPoint => Reason::OffPoint,
        Answered::Reported => Reason::Reported,
        Answered::SaysLess => Reason::SaysLess,
        Answered::Opposite => Reason::Opposite,
    };
    // A view not held falsifies only a proposal that gives it as held.
    let held = match proposal.stance {
        Stance::Author => true,
        Stance::Reported | Stance::Rebutted | Stance::Character => false,
    };
    if reason == Reason::Reported && !held {
        notes.moot = 1;
        return (None, notes);
    }
    let chars: Vec<char> = proposal.frame.text.chars().collect();
    let Some((a, b)) = locate(&chars, (0, chars.len()), &answer.words) else {
        notes.unlocated = 1;
        return (None, notes);
    };
    let span = Range {
        start: proposal.frame.at + a as u64,
        end: proposal.frame.at + b as u64,
    };
    (Some((reason, span)), notes)
}

/// A reply read in its question's closed terms.
fn answer<T: serde::de::DeserializeOwned>(
    reply: &Result<Value, String>,
    question: Question,
) -> Result<T, Unjudged> {
    match reply {
        Ok(v) => serde_json::from_value(v.clone()).map_err(|_| Unjudged::Unparsed { question }),
        Err(error) => Err(Unjudged::Failed {
            question,
            error: error.clone(),
        }),
    }
}

/// The verdict on the two replies. A refused premise settles it, then a
/// falsification that stands; a call that failed or a reply in no closed
/// term leaves it unjudged; only then is it verified.
fn judged(
    proposal: &Proposal,
    premise: Result<Value, String>,
    falsifier: Result<Value, String>,
) -> Verification {
    let premise_answer = answer::<PremiseAnswer>(&premise, Question::Premise);
    let falsifier_answer = answer::<FalsifierAnswer>(&falsifier, Question::Falsifier);
    let (falsified, notes) = match &falsifier_answer {
        Ok(answer) => falsification(proposal, answer),
        Err(_) => (None, Notes::default()),
    };
    let refusal = premise_answer.as_ref().ok().and_then(refused);
    let verdict = match (refusal, falsified, &premise_answer, &falsifier_answer) {
        (Some(which), _, _, _) => Verdict::PremiseRefused { which },
        (None, Some((reason, span)), _, _) => Verdict::Falsified { reason, span },
        (None, None, Err(why), _) | (None, None, Ok(_), Err(why)) => {
            Verdict::CouldNotJudge { why: why.clone() }
        }
        (None, None, Ok(_), Ok(_)) => Verdict::Verified,
    };
    Verification {
        verdict,
        notes,
        premise: premise.ok(),
        falsifier: falsifier.ok(),
    }
}

#[cfg(test)]
#[path = "consult_verify_tests.rs"]
mod tests;
