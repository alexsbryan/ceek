// SPDX-License-Identifier: AGPL-3.0-or-later
//! The fact graph (zoracite c12-stages-skeleton; its `spec/CONSULT.md`
//! §2, §4 and §8): every stage of a step's reading a port with one
//! responsibility, or a pure stage, and facts on every consideration. Each
//! port's adapters are a closed set with a rev and, for tests, a fake;
//! [`Ports::FIRST`] is the first adapter of each, every one safe under
//! invariant 1 (it abstains, or claims no more resolution than it has), and
//! the host may choose another ([`super::host`]).
//!
//! | Stage | Port | First adapter | Others |
//! |---|---|---|---|
//! | S1 Retrieve | [`stages::Retrieve`] | legacy | |
//! | S2 Screen | [`stages::Screen`] | by content: batches keyed by content | legacy, by position |
//! | S3 Read the step | [`StepReader`] | statements | the map's claim |
//! | S4 Read the passage | [`PassageReader`] | extract, lazy, cached by content; it owns the voice (S9) | |
//! | S5 Bearing | [`Bearing`] | binary: the same-point question over the step's statements | graded, its grade a score only; whole: the step's holding asked whole, the pairs its evidence |
//! | S6 Evidence | pure ([`Evidence`]) | the pair, verbatim, for every item | |
//! | S7 Compatibility | pure ([`Compatibility`]) | the table, version 3 ([`relation_of`]) | |
//! | S8 Source | [`Source`] | unknown | |
//! | S10 Calibrate | [`Calibrate`] | uncalibrated: no `p_right` | |
//! | S11 Keep | pure ([`Keep`]) | the policy's rows only: the items a row matches, by the policy, then `p_right`, then the content hash; the rest cut, not checked | every item, in that order |
//! | S12 Verify | [`Verify`] | the second reading on its own endpoint, agreeing on facts (L24) | the falsifier |
//!
//! **The graph is a DAG** (§2): S1 → S2 → {S3, S4}; S5 needs S3 and S4; S6
//! and S7 need S5; S8 needs S4 and the step; S10 needs S5, S6, S7 and S8;
//! S11 needs S10; S12 needs S11. S6, S7 and S8 read nothing of one another,
//! and run in stage order, as their provenance lists them.
//!
//! **The graph is offering-agnostic** (§3): no stage knows an offering or
//! reads the catalogue. S7's relation is the one place a relation name is
//! made, a fixed projection for clients that read no facts, and it never
//! withholds: every item past S6 flows to S12 and to the reply with its
//! facts. Only a client that reads no facts is denied what its relation or
//! its agreement cannot say ([`read_step`]).
//!
//! A passage stops only where a stage's contract stops it (a budget, a
//! failed call, a reading that covers nothing, an unevidenced pair), and its
//! provenance carries one entry per stage it reached, the stopping stage's
//! with a closed `why` ([`Why`]): the first-"no" walk (§5) is read from it.
//!
//! **Three revisions** (§2, [`Ports::revs3`]): the truth rev over the
//! truth-relevant stages, the compatibility table, the models that read and
//! the code's own source; the volume rev over what only moves how much is
//! read.
//!
//! Every model call goes through the one Reader port ([`super::Asker`]), so
//! a reading is asked once per request and endpoint in a consult, and the
//! attempt number never enters the store's key.

use std::sync::LazyLock;

use futures::stream::{self, StreamExt};
use futures::FutureExt;
use oicp_types::consult::{
    self as wire, EvidencePair, Facts, PassageTrace, Prob, Provenance, Range, Reading, Relation,
    Revs, ScreenTrace, Stage, Stance, StepAnnotation, Verified, Why,
};
use serde::Deserialize;
use serde_json::Value;

use super::align::{self, Aligned, Grade, Holds};
use super::extract::{self, ConditionKind, Frame, PassageClaim, Unread, Voice, STAGE_PROMPTS};
#[cfg(test)]
use super::extract::{passage_rev, Statement};
use super::host::{tokens, Knobs};
use super::stages::{
    graph_rev, rev_of, section_revs, At, Passage, Port, Reads, Retrieve, Retrieved, Screen,
    Screened, StageRev, StepFrame,
};
use super::verify;
use super::{
    annotation_trace, fill, locate, range_of, title_of, Asking, Cost, Cx, Found, Role, Step,
    StepAsked, StepOut,
};

/// The facts profile's own prompts, the bytes the crate loads: zoracite's
/// `explorations/fundamentals/compiled.py` `STEP` and `ALIGN`, verbatim.
pub const FACTS_PROMPTS_JSON: &str = include_str!("../data/consult_facts_prompts.json");

#[derive(Deserialize)]
struct FactsPrompts {
    step: String,
    align: String,
}

static PROMPTS: LazyLock<FactsPrompts> = LazyLock::new(|| {
    serde_json::from_str(FACTS_PROMPTS_JSON)
        .expect("data/consult_facts_prompts.json is the facts profile's prompts")
});

/// [`Bearing::Whole`]'s own question, asked after the binary question has
/// paired the statements: the bytes the crate loads.
pub const WHOLE_PROMPT: &str = include_str!("../data/consult_bearing_whole.txt");

/// What [`Bearing::Whole`] reads, both its questions' bytes: the binary
/// question it pairs the statements by, then its own.
static WHOLE_READS: LazyLock<String> =
    LazyLock::new(|| format!("{}\n\0\n{WHOLE_PROMPT}", PROMPTS.align));

/// The step reading's reply budget.
pub const STEP_TOKENS: u32 = super::READ_TOKENS;

/// Who a reading is for: the stage its calls are counted for, and the
/// endpoint that answers. The first reading's are its own stage's, on the
/// reader; the second reading's are S12's, on the second endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct By {
    pub(super) stage: &'static str,
    pub(super) role: Role,
}

impl By {
    /// The first reading, for `stage`.
    fn first(stage: &'static str) -> By {
        By {
            stage,
            role: Role::Reader,
        }
    }

    /// The second reading, S12's.
    fn second() -> By {
        By {
            stage: Verify::STAGE,
            role: Role::Second,
        }
    }
}

/// The stages the bench's held readings are counted for, apart from the
/// graph's own: a held stage's other adapter, read beside it.
pub const BENCH_STAGES: &[&str] = &["bench/bearing", "bench/verify"];

/// A stage the bench holds, and the other adapter it reads beside it
/// (`spec/CONSULT.md` §6, `swap mode=hold`): read on the same inputs as the
/// stage's own, its output feeding nothing downstream, so only it is paid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Swap {
    Bearing(Bearing),
    Source(Source),
    Calibrate(Calibrate),
    Verify(Verify),
}

impl Swap {
    /// The stage it holds.
    pub fn stage(self) -> &'static str {
        match self {
            Swap::Bearing(_) => Bearing::STAGE,
            Swap::Source(_) => Source::STAGE,
            Swap::Calibrate(_) => Calibrate::STAGE,
            Swap::Verify(_) => Verify::STAGE,
        }
    }

    /// The adapter it reads.
    pub fn adapter(self) -> &'static str {
        match self {
            Swap::Bearing(a) => a.adapter(),
            Swap::Source(a) => a.adapter(),
            Swap::Calibrate(a) => a.adapter(),
            Swap::Verify(a) => a.adapter(),
        }
    }

    /// These ports with its adapter at its stage.
    pub fn into_ports(self, mut ports: Ports) -> Ports {
        match self {
            Swap::Bearing(a) => ports.bearing = a,
            Swap::Source(a) => ports.source = a,
            Swap::Calibrate(a) => ports.calibrate = a,
            Swap::Verify(a) => ports.verify = a,
        }
        ports
    }
}

/// Labels held, as facts per item (the bench's oracle, `spec/CONSULT.md` §6):
/// each row names its item as [`Item::label`] does, and gives the facts a
/// judge found. Read from a data file; its bytes are the gold adapters'
/// identity.
#[cfg(feature = "bench")]
#[derive(Debug, PartialEq, Eq)]
pub struct Gold {
    pub bytes: &'static str,
    pub rows: Vec<GoldRow>,
}

/// One item's facts as the labels give them.
#[cfg(feature = "bench")]
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GoldRow {
    pub step_start: usize,
    pub quote: String,
    pub bearing: wire::Bearing,
    #[serde(default)]
    pub holding: Option<wire::Holding>,
    pub voice: wire::Voice,
    #[serde(default)]
    pub source: Option<bool>,
}

#[cfg(feature = "bench")]
impl Gold {
    /// `json` (`{"rows": [...]}`, other members ignored) read as labels,
    /// kept for the process's life: an adapter names it by reference.
    pub fn leak(json: String) -> Result<&'static Gold, String> {
        #[derive(Deserialize)]
        struct File {
            rows: Vec<GoldRow>,
        }
        let file: File = serde_json::from_str(&json).map_err(|e| format!("gold facts: {e}"))?;
        let bytes: &'static str = Box::leak(json.into_boxed_str());
        Ok(Box::leak(Box::new(Gold {
            bytes,
            rows: file.rows,
        })))
    }

    /// The labels' facts for the item `label` names.
    pub fn facts(&self, label: &(usize, String)) -> Option<Facts> {
        let row = self
            .rows
            .iter()
            .find(|r| r.step_start == label.0 && r.quote == label.1)?;
        Some(Facts {
            bearing: row.bearing,
            holding: row.holding,
            evidence: None,
            limit: None,
            voice: row.voice,
            source: row.source,
            verified: None,
            p_right: None,
        })
    }
}

/// What a held stage's other adapter read for an item: the axes that stage
/// owns. `None` where it gave none (an abstention, or a failed call).
#[derive(Debug, Clone, PartialEq)]
pub enum Held {
    Bearing(Option<(wire::Bearing, Option<wire::Holding>)>),
    Source(Option<bool>),
    PRight(Option<Prob>),
    Verified(Option<Verified>, Option<Facts>),
}

/// The compatibility table's version ([`relation_of`]).
pub const TABLE: usize = 3;

/// The code the truth-relevant stages run, as its source's bytes: the
/// code's identity is its content, never a build. It is read whole, file
/// by file, so an edit to any of these files is a new truth rev.
const TRUTH_CODE: [&str; 5] = [
    include_str!("consult_facts.rs"),
    include_str!("consult_extract.rs"),
    include_str!("consult_align.rs"),
    include_str!("consult_verify.rs"),
    include_str!("consult.rs"),
];

/// The models that answer the fact graph's readings, by role.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelIds<'m> {
    /// The map's and the queries' model.
    pub cheap: &'m str,
    /// S2-S5's.
    pub reader: &'m str,
    /// S12's.
    pub second: &'m str,
}

/// One adapter per port, in graph order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ports {
    pub retrieve: Retrieve,
    pub screen: Screen,
    pub step: StepReader,
    pub passage: PassageReader,
    pub bearing: Bearing,
    pub evidence: Evidence,
    pub compatibility: Compatibility,
    pub source: Source,
    pub calibrate: Calibrate,
    pub keep: Keep,
    pub verify: Verify,
}

/// A port's adapters a host may name: every adapter but the fakes.
trait Named: Port + 'static {
    const NAMED: &'static [Self];

    /// The adapter named `name`, or `Err` naming those there are.
    fn named(name: &str) -> Result<Self, String> {
        Self::NAMED
            .iter()
            .copied()
            .find(|a| a.adapter() == name)
            .ok_or_else(|| {
                let there: Vec<&str> = Self::NAMED.iter().map(|a| a.adapter()).collect();
                format!(
                    "{}: {} has no adapter {name:?} (it has {})",
                    super::host::ADAPTERS_ENV,
                    Self::STAGE,
                    there.join(", ")
                )
            })
    }
}

impl Named for Retrieve {
    const NAMED: &'static [Self] = &[Retrieve::Legacy];
}
impl Named for Screen {
    const NAMED: &'static [Self] = &[Screen::ByContent, Screen::Legacy];
}

impl Ports {
    /// The first adapter of every port.
    pub const FIRST: Ports = Ports {
        retrieve: Retrieve::Legacy,
        screen: Screen::ByContent,
        step: StepReader::Statements,
        passage: PassageReader::Extract,
        bearing: Bearing::Binary,
        evidence: Evidence::Pair,
        compatibility: Compatibility::Table3,
        source: Source::Unknown,
        calibrate: Calibrate::Uncalibrated,
        keep: Keep::ByPolicyOnly,
        verify: Verify::SecondReading,
    };

    /// Its stages' revs in canonical order, at `knobs`: the section's map
    /// and queries, then each port of a step by its stage number.
    pub fn revs(&self, knobs: &Knobs) -> Vec<StageRev> {
        let mut revs = section_revs(knobs).to_vec();
        revs.extend([
            rev_of(self.retrieve, knobs),
            rev_of(self.screen, knobs),
            rev_of(self.step, knobs),
            rev_of(self.passage, knobs),
            rev_of(self.bearing, knobs),
            rev_of(self.evidence, knobs),
            rev_of(self.compatibility, knobs),
            rev_of(self.source, knobs),
            rev_of(self.calibrate, knobs),
            rev_of(self.keep, knobs),
            rev_of(self.verify, knobs),
        ]);
        revs
    }

    /// The truth rev and the volume rev (`spec/CONSULT.md` §2), at `knobs`
    /// and with `models` reading.
    ///
    /// - **Truth:** S3, S4, S5, S6, S7's table, S8, S10's `Calibrate` and
    ///   S12, each its adapter's rev (its prompt and the constants its
    ///   reading depends on: S4's frame and counts are truth), in stage
    ///   order; the map's rev where an adapter reads the map (S3's map
    ///   claim, S5's graded question); the models that answer them; and
    ///   [`TRUTH_CODE`]'s bytes.
    /// - **Volume:** the map and the queries (they only choose what is
    ///   searched), S1 and S2 at their knobs, S4's reading (lazy: read when
    ///   retrieved), S11 at its budget and policy, and the call budget; and
    ///   the models that answer them.
    pub fn revs3(&self, knobs: &Knobs, models: ModelIds<'_>) -> Revs {
        let line = |r: &StageRev| format!("{}/{}={}\n", r.stage, r.adapter, r.rev);
        let [map, queries] = section_revs(knobs);
        let reads_map =
            matches!(self.step, StepReader::MapClaim) || matches!(self.bearing, Bearing::Graded);
        let mut truth = String::new();
        if reads_map {
            truth.push_str(&line(&map));
            truth.push_str(&format!("model/cheap={}\n", models.cheap));
        }
        for r in [
            rev_of(self.step, knobs),
            rev_of(self.passage, knobs),
            rev_of(self.bearing, knobs),
            rev_of(self.evidence, knobs),
            rev_of(self.compatibility, knobs),
            rev_of(self.source, knobs),
            rev_of(self.calibrate, knobs),
            rev_of(self.verify, knobs),
        ] {
            truth.push_str(&line(&r));
        }
        truth.push_str(&format!(
            "model/reader={}\nmodel/second={}\n",
            models.reader, models.second
        ));
        let mut bytes = truth.into_bytes();
        for code in TRUTH_CODE {
            bytes.push(0);
            bytes.extend(code.as_bytes());
        }
        let mut volume = String::new();
        for r in [
            map,
            queries,
            rev_of(self.retrieve, knobs),
            rev_of(self.screen, knobs),
            rev_of(self.keep, knobs),
        ] {
            volume.push_str(&line(&r));
        }
        volume.push_str(&format!(
            "passage/reading=lazy\nbudget_calls={}\nmodel/cheap={}\nmodel/reader={}\n",
            knobs.budget_calls.map_or(0, |n| n),
            models.cheap,
            models.reader
        ));
        Revs {
            truth: super::revision(&bytes, &[]),
            volume: super::revision(volume.as_bytes(), &[]),
        }
    }

    /// These ports with `stage`'s adapter the one named `adapter`. `Err`
    /// names a stage this profile has no port for, or an adapter its port
    /// does not have.
    pub fn choose(mut self, stage: &str, adapter: &str) -> Result<Ports, String> {
        match stage {
            Retrieve::STAGE => self.retrieve = Retrieve::named(adapter)?,
            Screen::STAGE => self.screen = Screen::named(adapter)?,
            StepReader::STAGE => self.step = StepReader::named(adapter)?,
            PassageReader::STAGE => self.passage = PassageReader::named(adapter)?,
            Bearing::STAGE => self.bearing = Bearing::named(adapter)?,
            Evidence::STAGE => self.evidence = Evidence::named(adapter)?,
            Source::STAGE => self.source = Source::named(adapter)?,
            Compatibility::STAGE => self.compatibility = Compatibility::named(adapter)?,
            Calibrate::STAGE => self.calibrate = Calibrate::named(adapter)?,
            Keep::STAGE => self.keep = Keep::named(adapter)?,
            Verify::STAGE => self.verify = Verify::named(adapter)?,
            other => {
                return Err(format!(
                    "{}: the facts profile has no stage {other:?}",
                    super::host::ADAPTERS_ENV
                ))
            }
        }
        Ok(self)
    }
}

// ------------------------------------------------------------ S3 the step

/// A limit a step statement carries, its words in the writer's document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Qualifier {
    /// Its words, in the document's code points.
    pub at: At,
    /// Its kind, when the reading gave one in the closed set.
    pub kind: Option<ConditionKind>,
    /// Its words as the reading gave them, which code found at `at`.
    pub words: String,
}

/// One statement a step makes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepStatement {
    /// The statement in one sentence, the model's.
    pub says: String,
    /// The step's words that make it, in the document's code points.
    pub anchor: At,
    pub qualifiers: Vec<Qualifier>,
}

/// What a step asserts, every word of it found in the step.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StepReading {
    /// The question the step works on, the model's words.
    pub question: String,
    /// The step's answer to it, the model's words.
    pub answer: String,
    /// None when the step asserts nothing.
    pub statements: Vec<StepStatement>,
    /// Statements and qualifiers given and not kept: not found in the
    /// step, or beyond the knobs' counts.
    pub dropped: u32,
}

/// S3, read the step: what it asserts, as statements to compare.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepReader {
    /// zoracite's `compiled.py` `STEP`, asked as it was measured
    /// ([`Asking::MEASURED`]: thinking enabled, 16000 reply tokens): the
    /// reader lists up to [`Knobs::statements`] statements, each with its
    /// anchor (the step's own words) and up to [`Knobs::conditions`]
    /// qualifiers, and the step's question and answer. Code finds every
    /// word in the step, or drops it and counts it.
    Statements,
    /// The same question without thinking, at [`Knobs::step_tokens`]:
    /// never measured.
    StatementsNoThinking,
    /// The map's annotation, read already: its claim one statement over the
    /// whole step, its qualifiers found in the step. No call.
    MapClaim,
    /// One statement, the whole step. No call.
    #[cfg(test)]
    Fake,
}

impl Port for StepReader {
    const STAGE: &'static str = "step";
    fn adapter(self) -> &'static str {
        match self {
            StepReader::Statements => "statements",
            StepReader::StatementsNoThinking => "statements_no_thinking",
            StepReader::MapClaim => "map_claim",
            #[cfg(test)]
            StepReader::Fake => "fake",
        }
    }
    fn reads(self, k: &Knobs) -> Reads {
        match self {
            StepReader::Statements | StepReader::StatementsNoThinking => {
                let mut constants =
                    vec![("STATEMENTS", k.statements), ("CONDITIONS", k.conditions)];
                constants.extend(self.asking(k).into_iter().flat_map(Asking::reads));
                Reads {
                    prompt: &PROMPTS.step,
                    constants,
                }
            }
            StepReader::MapClaim => Reads {
                prompt: "",
                constants: vec![],
            },
            #[cfg(test)]
            StepReader::Fake => Reads {
                prompt: "",
                constants: vec![],
            },
        }
    }
}

impl Named for StepReader {
    const NAMED: &'static [Self] = &[
        StepReader::Statements,
        StepReader::StatementsNoThinking,
        StepReader::MapClaim,
    ];
}

/// The step reading's reply, as the prompt's last lines shape it.
#[derive(Deserialize)]
struct StepReply {
    question: Option<String>,
    answer: Option<String>,
    statements: Vec<StepSaid>,
}

#[derive(Deserialize)]
struct StepSaid {
    says: Option<String>,
    anchor: Option<String>,
    qualifiers: Option<Vec<SaidWords>>,
}

#[derive(Deserialize)]
struct SaidWords {
    words: Option<String>,
    kind: Option<String>,
}

/// Where `words` stand in `step`, in the document's code points.
fn in_step(step: &Step, words: &str) -> Option<At> {
    let chars: Vec<char> = step.text.chars().collect();
    locate(&chars, (0, chars.len()), words).map(|(a, b)| (step.at + a, step.at + b))
}

/// The whole step, in the document's code points.
fn whole(step: &Step) -> At {
    (step.at, step.at + step.text.chars().count())
}

/// A value as `compiled.py` fills it: an empty one is `(none)`.
fn or_none(s: &str) -> &str {
    if s.is_empty() {
        "(none)"
    } else {
        s
    }
}

impl StepReader {
    /// How it asks its reader, when it asks one.
    pub fn asking(self, k: &Knobs) -> Option<Asking> {
        match self {
            StepReader::Statements => Some(Asking::MEASURED),
            StepReader::StatementsNoThinking => Some(Asking {
                think: false,
                max_tokens: tokens(k.step_tokens),
            }),
            StepReader::MapClaim => None,
            #[cfg(test)]
            StepReader::Fake => None,
        }
    }

    /// `frame`'s step read `by` (the map's `annotation` beside it), and
    /// what the reading cost.
    pub(super) async fn run(
        self,
        cx: &Cx<'_>,
        frame: &StepFrame<'_>,
        annotation: Option<&StepAnnotation>,
        by: By,
    ) -> (Result<StepReading, Unread>, Cost) {
        let step = frame.step;
        match self {
            StepReader::Statements | StepReader::StatementsNoThinking => {
                let asking = self.asking(cx.knobs).unwrap_or(Asking::MEASURED);
                let prompt = fill(
                    &PROMPTS.step,
                    &[
                        ("before", or_none(&frame.before)),
                        ("step", &step.text),
                        ("after", or_none(&frame.after)),
                    ],
                );
                let phase = match by.role {
                    Role::Second => "consult-verify-step",
                    Role::Cheap | Role::Reader => "consult-step",
                };
                let (reply, cost) = cx
                    .asker
                    .read(by.stage, by.role, phase, prompt, asking)
                    .await;
                let reading = reply.and_then(|v| {
                    let reply: StepReply =
                        serde_json::from_value(v).map_err(|_| Unread::Unparseable)?;
                    Ok(step_located(step, reply, cx.knobs))
                });
                (reading, cost)
            }
            StepReader::MapClaim => {
                let reading = annotation
                    .filter(|a| !a.claim.trim().is_empty())
                    .map(|a| StepReading {
                        question: a.question.clone(),
                        answer: a.claim.clone(),
                        statements: vec![StepStatement {
                            says: a.claim.clone(),
                            anchor: whole(step),
                            qualifiers: a
                                .qualifiers
                                .iter()
                                .filter_map(|q| in_step(step, q).map(|at| (at, q)))
                                .map(|(at, q)| Qualifier {
                                    at,
                                    kind: None,
                                    words: q.clone(),
                                })
                                .collect(),
                        }],
                        dropped: 0,
                    })
                    .unwrap_or_default();
                (Ok(reading), Cost::default())
            }
            #[cfg(test)]
            StepReader::Fake => (
                Ok(StepReading {
                    question: String::new(),
                    answer: step.text.clone(),
                    statements: vec![StepStatement {
                        says: step.text.clone(),
                        anchor: whole(step),
                        qualifiers: Vec::new(),
                    }],
                    dropped: 0,
                }),
                Cost::default(),
            ),
        }
    }
}

/// The statements of `reply` whose words are found in `step`, the first
/// [`Knobs::statements`], each its first [`Knobs::conditions`] qualifiers.
fn step_located(step: &Step, reply: StepReply, knobs: &Knobs) -> StepReading {
    let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    let mut dropped = count(reply.statements.len().saturating_sub(knobs.statements));
    let mut statements = Vec::new();
    for said in reply.statements.into_iter().take(knobs.statements) {
        let Some(anchor) = said.anchor.as_deref().and_then(|a| in_step(step, a)) else {
            dropped += 1;
            continue;
        };
        let given = said.qualifiers.unwrap_or_default();
        dropped += count(given.len().saturating_sub(knobs.conditions));
        let mut qualifiers = Vec::new();
        for q in given.into_iter().take(knobs.conditions) {
            match q.words.as_deref().and_then(|w| in_step(step, w)) {
                Some(at) => qualifiers.push(Qualifier {
                    at,
                    kind: q.kind.as_deref().and_then(ConditionKind::of),
                    words: q.words.clone().unwrap_or_default(),
                }),
                None => dropped += 1,
            }
        }
        statements.push(StepStatement {
            says: said.says.unwrap_or_default(),
            anchor,
            qualifiers,
        });
    }
    StepReading {
        question: reply.question.unwrap_or_default(),
        answer: reply.answer.unwrap_or_default(),
        statements,
        dropped,
    }
}

// --------------------------------------------------------- S4 the passage

/// S4, read the passage: what it asserts, its conditions and whose view it
/// is, independent of any step. It is the voice's one owner (S9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PassageReader {
    /// [`extract::read_passage_as`]: zoracite's `compiled.py` `PASSAGE`
    /// over the window and [`Knobs::context`] of the book either side, as
    /// its window frames were measured ([`Frame::shown`]), asked as it was
    /// measured ([`Asking::MEASURED`]), cached by content (the reading's
    /// request is its frame).
    Extract,
    /// The same reading without thinking, at [`Knobs::extract_tokens`]:
    /// never measured.
    ExtractNoThinking,
    /// One statement, the whole window, in the voice it holds. No call.
    #[cfg(test)]
    Fake(Voice),
}

impl Port for PassageReader {
    const STAGE: &'static str = "passage";
    fn adapter(self) -> &'static str {
        match self {
            PassageReader::Extract => "extract",
            PassageReader::ExtractNoThinking => "extract_no_thinking",
            #[cfg(test)]
            PassageReader::Fake(_) => "fake",
        }
    }
    fn reads(self, k: &Knobs) -> Reads {
        match self {
            PassageReader::Extract | PassageReader::ExtractNoThinking => {
                let mut constants = vec![
                    ("STATEMENTS", k.statements),
                    ("CONDITIONS", k.conditions),
                    ("CONTEXT", k.context),
                ];
                constants.extend(self.asking(k).into_iter().flat_map(Asking::reads));
                Reads {
                    prompt: &STAGE_PROMPTS.passage,
                    constants,
                }
            }
            #[cfg(test)]
            PassageReader::Fake(_) => Reads {
                prompt: "",
                constants: vec![],
            },
        }
    }
}

impl Named for PassageReader {
    const NAMED: &'static [Self] = &[PassageReader::Extract, PassageReader::ExtractNoThinking];
}

impl PassageReader {
    /// How it asks its reader, when it asks one.
    pub fn asking(self, k: &Knobs) -> Option<Asking> {
        match self {
            PassageReader::Extract => Some(Asking::MEASURED),
            PassageReader::ExtractNoThinking => Some(Asking {
                think: false,
                max_tokens: tokens(k.extract_tokens),
            }),
            #[cfg(test)]
            PassageReader::Fake(_) => None,
        }
    }

    /// `frame`'s passage read `by`, and what it cost.
    pub(super) async fn run(
        self,
        cx: &Cx<'_>,
        frame: &Frame<'_>,
        by: By,
    ) -> (Result<PassageClaim, Unread>, Cost) {
        match self {
            PassageReader::Extract | PassageReader::ExtractNoThinking => {
                let asking = self.asking(cx.knobs).unwrap_or(Asking::MEASURED);
                extract::read_passage_as(cx.asker, by.stage, by.role, cx.knobs, asking, frame).await
            }
            #[cfg(test)]
            PassageReader::Fake(voice) => {
                let window = frame.window();
                let claim = PassageClaim {
                    frame: frame.key(),
                    rev: passage_rev(),
                    statements: vec![Statement {
                        says: frame.words(range_of(window)),
                        anchor: range_of(window),
                        conditions: Vec::new(),
                        voice,
                        cue: None,
                    }],
                    dropped: extract::Dropped::default(),
                };
                (Ok(claim), Cost::default())
            }
        }
    }
}

/// A passage statement's voice on the wire.
fn wire_voice(voice: Voice) -> wire::Voice {
    match voice {
        Voice::Author => wire::Voice::Author,
        Voice::Reported => wire::Voice::Reported,
        Voice::Rebutted => wire::Voice::Rebutted,
        Voice::Character => wire::Voice::Character,
        Voice::Paratext => wire::Voice::Paratext,
    }
}

/// Whose view a passage gives, as S4 read it: the paired statement's
/// voice. With none paired there is no one statement whose voice it is,
/// and the item's is the most cautious any of them gives (paratext, a
/// character, rebutted, reported, then the author): it claims no more than
/// every statement does. A claim with no statement is paratext.
pub fn voice_of(claim: &PassageClaim, bore: &Bore) -> wire::Voice {
    if let Some(s) = bore.paired.and_then(|p| claim.statements.get(p.statement)) {
        return wire_voice(s.voice);
    }
    let cautious = [
        Voice::Paratext,
        Voice::Character,
        Voice::Rebutted,
        Voice::Reported,
        Voice::Author,
    ];
    let given = |v: &Voice| claim.statements.iter().any(|s| s.voice == *v);
    wire_voice(cautious.into_iter().find(given).unwrap_or(Voice::Paratext))
}

// ---------------------------------------------------------- S5 bearing

/// The statements a bearing pairs, and their words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Paired {
    /// The passage statement, its index in [`PassageClaim::statements`].
    pub statement: usize,
    /// The step's words, in the document's code points.
    pub step: At,
    /// The passage's words, in the book's code points.
    pub passage: At,
}

/// How a passage bears on a step, as S5 read it. It never says whether
/// that is true: S10 does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bore {
    pub bearing: wire::Bearing,
    /// At [`wire::Bearing::AnotherSide`] and [`wire::Bearing::SamePoint`].
    pub holding: Option<wire::Holding>,
    /// The statements paired, when the reading paired any.
    pub paired: Option<Paired>,
    /// The adapter's score, when it gives one: a feature for S10, never a
    /// decision.
    pub score: Option<u8>,
}

/// Why S5 gave no bearing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unborne {
    /// The step or the passage asserts nothing: no call.
    NothingAsserted,
    /// The reply held no JSON, or JSON not in the stage's shape.
    Unparsed,
    /// A meeting whose words were not found (the graded adapter's own
    /// location).
    Unevidenced,
}

/// S5, bearing: whether and how the passage bears on the step (axes A and
/// B), and the statements paired.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bearing {
    /// zoracite's `compiled.py` `ALIGN`, the measured same-point question
    /// (right 0.99 when it said yes): for each step statement, the passage
    /// statement about the very thing it asserts, if any, and whether it
    /// holds it, in part, or its opposite; and whether the passage answers
    /// the step's question otherwise. Read by [`binary`]. Asked as it was
    /// measured ([`Asking::MEASURED`]).
    Binary,
    /// The same question without thinking, at [`Knobs::align_tokens`]:
    /// never measured.
    BinaryNoThinking,
    /// The binary question first, asked as [`Bearing::Binary`] asks it, so
    /// its reading is the same request and the same store key; where its
    /// rows pair any statements ([`pairs`]), a second question asks how the
    /// passage holds the step **as a whole**, the pairs given as its
    /// evidence, and its answer is the holding ([`whole_holding`]), never composed
    /// from the rows' own holdings. The bearing (axis A) is the binary
    /// rule's: a passage no row pairs is read as [`binary`] reads it, with
    /// no second call. zoracite c12-stages-tune, PREREG-holding's rule 1
    /// (S5 over-reads part). Asked as measured ([`Asking::MEASURED`]),
    /// never measured itself.
    Whole,
    /// [`align::align_as`], the graded question over the map's claim. Killed
    /// as a vote and never measured on this input: its grade is a score
    /// only, and the adapter is selectable for the bench, never the
    /// default. Asked as `compiled.py` `graded` asked it
    /// ([`Asking::MEASURED`]).
    Graded,
    /// The first statement of each side paired, at the bearing and holding
    /// it holds. No call.
    #[cfg(test)]
    Fake(wire::Bearing, Option<wire::Holding>),
}

impl Port for Bearing {
    const STAGE: &'static str = "bearing";
    fn adapter(self) -> &'static str {
        match self {
            Bearing::Binary => "binary",
            Bearing::BinaryNoThinking => "binary_no_thinking",
            Bearing::Graded => "graded",
            Bearing::Whole => "whole",
            #[cfg(test)]
            Bearing::Fake(..) => "fake",
        }
    }
    fn reads(self, k: &Knobs) -> Reads {
        match self {
            Bearing::Binary | Bearing::BinaryNoThinking => Reads {
                prompt: &PROMPTS.align,
                constants: self.asking(k).into_iter().flat_map(Asking::reads).collect(),
            },
            Bearing::Graded => Reads {
                prompt: &STAGE_PROMPTS.align,
                constants: self.asking(k).into_iter().flat_map(Asking::reads).collect(),
            },
            Bearing::Whole => Reads {
                prompt: &WHOLE_READS,
                constants: self.asking(k).into_iter().flat_map(Asking::reads).collect(),
            },
            #[cfg(test)]
            Bearing::Fake(..) => Reads {
                prompt: "",
                constants: vec![],
            },
        }
    }
}

impl Named for Bearing {
    const NAMED: &'static [Self] = &[
        Bearing::Binary,
        Bearing::BinaryNoThinking,
        Bearing::Graded,
        Bearing::Whole,
    ];
}

impl Bearing {
    /// How it asks its reader, when it asks one.
    pub fn asking(self, k: &Knobs) -> Option<Asking> {
        match self {
            Bearing::Binary | Bearing::Graded | Bearing::Whole => Some(Asking::MEASURED),
            Bearing::BinaryNoThinking => Some(Asking {
                think: false,
                max_tokens: tokens(k.align_tokens),
            }),
            #[cfg(test)]
            Bearing::Fake(..) => None,
        }
    }
}

/// What one bearing reads: the step, its reading and the map's
/// annotation, and the passage's frame and reading.
pub(super) struct Sides<'s> {
    pub(super) step: &'s Step,
    pub(super) reading: &'s StepReading,
    pub(super) annotation: Option<&'s StepAnnotation>,
    pub(super) frame: &'s Frame<'s>,
    pub(super) claim: &'s PassageClaim,
}

/// The step's statements as the binary question is shown them: `s1: says`,
/// each qualifier under it as `s1.q1 (kind): words`, its words as the
/// reading gave them (found in the step), as the measured readings listed
/// them (zoracite `compiled.py` `listed_step`).
fn listed_step(reading: &StepReading) -> String {
    let listed = reading
        .statements
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let mut line = format!("s{}: {}", i + 1, s.says);
            for (j, q) in s.qualifiers.iter().enumerate() {
                let kind = q.kind.map_or("", ConditionKind::term);
                line.push_str(&format!("\n  s{}.q{} ({kind}): {}", i + 1, j + 1, q.words));
            }
            line
        })
        .collect::<Vec<_>>()
        .join("\n");
    or_none(&listed).to_string()
}

/// `template` (the binary question's or the whole question's) filled with
/// `sides`, and with `pairs` where the whole question lists them (filled
/// first, so no side's text is read as a placeholder).
fn asked(template: &str, sides: &Sides<'_>, pairs: Option<&[Pair]>) -> String {
    let listed = pairs.map(listed_pairs);
    let mut values: Vec<(&str, &str)> = Vec::new();
    if let Some(listed) = &listed {
        values.push(("pairs", listed));
    }
    let (steps, frame, passages) = (
        listed_step(sides.reading),
        sides.frame.shown(),
        align::listed(sides.claim),
    );
    values.extend([
        ("step", sides.step.text.as_str()),
        ("question", sides.reading.question.as_str()),
        ("answer", sides.reading.answer.as_str()),
        ("step_statements", steps.as_str()),
        ("passage", frame.as_str()),
        ("passage_statements", passages.as_str()),
    ]);
    fill(template, &values)
}

/// An id `prefix` then a number from 1 to `n`, as an index from 0.
fn id(v: Option<&Value>, prefix: char, n: usize) -> Option<usize> {
    let k = match v? {
        Value::String(s) => s.strip_prefix(prefix)?.parse::<usize>().ok()?,
        Value::Number(k) => usize::try_from(k.as_u64()?).ok()?,
        Value::Null | Value::Bool(_) | Value::Array(_) | Value::Object(_) => return None,
    };
    (1..=n).contains(&k).then(|| k - 1)
}

/// The bearing the binary question's `reply` gives over `sides`, by this
/// rule, each row a step statement and the passage statement it matches:
///
/// | The rows | Bearing | Holding | Paired |
/// |---|---|---|---|
/// | one holds the opposite | same point | negation | the first such row |
/// | one holds it, and none holds part or leaves a qualifier unsupported | same point | fully | the first such row |
/// | one holds part, or holds it with a qualifier unsupported | same point | part | the first such row |
/// | none matches, and the passage answers the question otherwise | another side | other answer | none |
/// | none matches | not the same point | | none |
///
/// The question asks only whether a statement is about the very thing a
/// step statement asserts: it tells no statement on the step's subject from
/// none at all, so a passage no row matched is the coarse "not the same
/// point", never a guessed "same subject" (§3: a fact never claims more
/// resolution than its adapter has). Its `answers` asks whether the passage
/// answers the step's question otherwise, so that one finer value it can
/// tell. A matched passage statement's conditions the step
/// leaves out (`left_out`) are never read: nuance is not composed from
/// extracted conditions (T6). `None`: no reply in the question's shape.
pub(super) fn binary(reply: &Value, sides: &Sides<'_>) -> Option<Bore> {
    let rows = reply.get("statements")?.as_array()?;
    let (steps, passages) = (&sides.reading.statements, &sides.claim.statements);
    let mut opposite = None;
    let mut fully = None;
    let mut part = None;
    for row in rows {
        let Some(i) = id(row.get("step"), 's', steps.len()) else {
            continue;
        };
        let Some(j) = id(row.get("match"), 'p', passages.len()) else {
            continue;
        };
        let unsupported = row
            .get("unsupported")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(|q| q.strip_prefix(&format!("s{}.q", i + 1)))
            .filter_map(|k| k.parse::<usize>().ok())
            .any(|k| (1..=steps[i].qualifiers.len()).contains(&k));
        let paired = Paired {
            statement: j,
            step: steps[i].anchor,
            passage: (
                passages[j].anchor.start as usize,
                passages[j].anchor.end as usize,
            ),
        };
        let slot = match row.get("holds").and_then(Value::as_str) {
            Some("opposite") => &mut opposite,
            Some("same") if !unsupported => &mut fully,
            Some("same" | "part") => &mut part,
            Some(_) | None => continue,
        };
        slot.get_or_insert(paired);
    }
    let point = |holding, paired| Bore {
        bearing: wire::Bearing::SamePoint,
        holding: Some(holding),
        paired: Some(paired),
        score: None,
    };
    Some(match (opposite, fully, part) {
        (Some(p), _, _) => point(wire::Holding::Negation, p),
        (None, Some(p), None) => point(wire::Holding::Fully, p),
        (None, _, Some(p)) => point(wire::Holding::Part, p),
        (None, None, None) => match reply.get("answers").and_then(Value::as_str) {
            Some("other") => Bore {
                bearing: wire::Bearing::AnotherSide,
                holding: Some(wire::Holding::OtherAnswer),
                paired: None,
                score: None,
            },
            Some(_) | None => Bore {
                bearing: wire::Bearing::NotSamePoint,
                holding: None,
                paired: None,
                score: None,
            },
        },
    })
}

/// A statement pair the binary question's rows give: a step statement and
/// the passage statement it matched, both indices from 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Pair {
    pub(super) step: usize,
    pub(super) passage: usize,
}

/// The pairs the binary question's `reply` gives over `sides`: every row
/// [`binary`] reads (a step statement, the passage statement it matches,
/// and a `holds` in the closed terms), each pair once, in the rows' order.
/// Each row's own `holds`, `left_out` and `unsupported` are not kept: the
/// whole question reads the holding afresh.
pub(super) fn pairs(reply: &Value, sides: &Sides<'_>) -> Vec<Pair> {
    let (steps, passages) = (&sides.reading.statements, &sides.claim.statements);
    let mut out: Vec<Pair> = Vec::new();
    for row in reply
        .get("statements")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let (Some(step), Some(passage)) = (
            id(row.get("step"), 's', steps.len()),
            id(row.get("match"), 'p', passages.len()),
        ) else {
            continue;
        };
        if !matches!(
            row.get("holds").and_then(Value::as_str),
            Some("same" | "part" | "opposite")
        ) {
            continue;
        }
        let pair = Pair { step, passage };
        if !out.contains(&pair) {
            out.push(pair);
        }
    }
    out
}

/// The pairs as the whole question is shown them: `e1: s1 and p2`, one a
/// line.
fn listed_pairs(pairs: &[Pair]) -> String {
    pairs
        .iter()
        .enumerate()
        .map(|(k, p)| format!("e{}: s{} and p{}", k + 1, p.step + 1, p.passage + 1))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The bearing the whole question's `reply` gives over `pairs` (never
/// empty), by this rule:
///
/// | `holds` | Holding |
/// |---|---|
/// | `whole` | fully |
/// | `part` | part |
/// | `opposite` | negation |
///
/// The bearing is the same point, as the pairs found it. The paired
/// statements are the pair its `pair` names, or the first pair where it
/// names none of them: the evidence S6 locates, never what decides the
/// holding. `None`: no `holds` in the closed terms.
pub(super) fn whole_holding(reply: &Value, pairs: &[Pair], sides: &Sides<'_>) -> Option<Bore> {
    let holding = match reply.get("holds").and_then(Value::as_str)? {
        "whole" => wire::Holding::Fully,
        "part" => wire::Holding::Part,
        "opposite" => wire::Holding::Negation,
        _ => return None,
    };
    let named = id(reply.get("pair"), 'e', pairs.len()).map(|k| pairs[k]);
    let pair = named.or_else(|| pairs.first().copied())?;
    let passage = sides.claim.statements[pair.passage].anchor;
    Some(Bore {
        bearing: wire::Bearing::SamePoint,
        holding: Some(holding),
        paired: Some(Paired {
            statement: pair.passage,
            step: sides.reading.statements[pair.step].anchor,
            passage: (passage.start as usize, passage.end as usize),
        }),
        score: None,
    })
}

/// A graded meeting's holds, as a holding.
fn holding_of(holds: Holds) -> wire::Holding {
    match holds {
        Holds::Same => wire::Holding::Fully,
        Holds::Opposite => wire::Holding::Negation,
        // Nuance is undecided and never given (`align::Holds::Limits`): read
        // as saying less than the step, never as backing it.
        Holds::Part | Holds::Limits => wire::Holding::Part,
    }
}

impl Bearing {
    /// How `sides`' passage bears on its step, read `by`, and what it
    /// cost. `Err` when the call failed.
    pub(super) async fn run(
        self,
        cx: &Cx<'_>,
        sides: &Sides<'_>,
        by: By,
    ) -> (Result<Result<Bore, Unborne>, String>, Cost) {
        if sides.reading.statements.is_empty() || sides.claim.statements.is_empty() {
            return (Ok(Err(Unborne::NothingAsserted)), Cost::default());
        }
        match self {
            Bearing::Binary | Bearing::BinaryNoThinking => {
                let asking = self.asking(cx.knobs).unwrap_or(Asking::MEASURED);
                let prompt = asked(&PROMPTS.align, sides, None);
                let phase = match by.role {
                    Role::Second => "consult-verify-bearing",
                    Role::Cheap | Role::Reader => "consult-bearing",
                };
                let (reply, cost) = cx
                    .asker
                    .read(by.stage, by.role, phase, prompt, asking)
                    .await;
                let bore = match reply {
                    Ok(v) => Ok(binary(&v, sides).ok_or(Unborne::Unparsed)),
                    Err(Unread::Failed(why)) => Err(why),
                    Err(Unread::Unparseable) => Ok(Err(Unborne::Unparsed)),
                };
                (bore, cost)
            }
            Bearing::Whole => {
                let asking = self.asking(cx.knobs).unwrap_or(Asking::MEASURED);
                // The binary question, as Binary asks it: the same request.
                let (phase, phase_whole) = match by.role {
                    Role::Second => ("consult-verify-bearing", "consult-verify-bearing-whole"),
                    Role::Cheap | Role::Reader => ("consult-bearing", "consult-bearing-whole"),
                };
                let (reply, mut cost) = cx
                    .asker
                    .read(
                        by.stage,
                        by.role,
                        phase,
                        asked(&PROMPTS.align, sides, None),
                        asking,
                    )
                    .await;
                let reply = match reply {
                    Ok(v) => v,
                    Err(Unread::Failed(why)) => return (Err(why), cost),
                    Err(Unread::Unparseable) => return (Ok(Err(Unborne::Unparsed)), cost),
                };
                let Some(bore) = binary(&reply, sides) else {
                    return (Ok(Err(Unborne::Unparsed)), cost);
                };
                let pairs = pairs(&reply, sides);
                if bore.bearing != wire::Bearing::SamePoint || pairs.is_empty() {
                    return (Ok(Ok(bore)), cost);
                }
                let prompt = asked(WHOLE_PROMPT, sides, Some(&pairs));
                let (reply, c) = cx
                    .asker
                    .read(by.stage, by.role, phase_whole, prompt, asking)
                    .await;
                cost.add(c);
                let bore = match reply {
                    Ok(v) => Ok(whole_holding(&v, &pairs, sides).ok_or(Unborne::Unparsed)),
                    Err(Unread::Failed(why)) => Err(why),
                    Err(Unread::Unparseable) => Ok(Err(Unborne::Unparsed)),
                };
                (bore, cost)
            }
            Bearing::Graded => {
                let Some(annotation) = sides.annotation else {
                    return (Ok(Err(Unborne::NothingAsserted)), Cost::default());
                };
                let asked = align::Asked {
                    stage: by.stage,
                    role: by.role,
                    asking: self.asking(cx.knobs).unwrap_or(Asking::MEASURED),
                };
                let aligned = align::align_as(
                    cx.asker,
                    asked,
                    annotation,
                    sides.step,
                    sides.frame,
                    sides.claim,
                )
                .await;
                let (aligned, cost) = match aligned {
                    Ok(got) => got,
                    Err(why) => return (Err(why), Cost::default()),
                };
                (Ok(graded(aligned)), cost)
            }
            #[cfg(test)]
            Bearing::Fake(bearing, holding) => {
                let paired = matches!(
                    bearing,
                    wire::Bearing::SamePoint | wire::Bearing::AnotherSide
                )
                .then(|| Paired {
                    statement: 0,
                    step: sides.reading.statements[0].anchor,
                    passage: (
                        sides.claim.statements[0].anchor.start as usize,
                        sides.claim.statements[0].anchor.end as usize,
                    ),
                });
                let bore = Bore {
                    bearing,
                    holding,
                    paired,
                    score: None,
                };
                (Ok(Ok(bore)), Cost::default())
            }
        }
    }
}

/// The graded alignment as a bearing, its grade the score (3 for the same
/// point down to 0 for unrelated).
fn graded(aligned: Aligned) -> Result<Bore, Unborne> {
    let alignment = match aligned {
        Aligned::Alignment(a) => a,
        Aligned::Abstain(align::Abstain::NothingAsserted) => return Err(Unborne::NothingAsserted),
        Aligned::Abstain(align::Abstain::NoStatementNear) => {
            return Ok(Bore {
                bearing: wire::Bearing::Unrelated,
                holding: None,
                paired: None,
                score: Some(0),
            })
        }
        Aligned::Abstain(align::Abstain::UnlocatedEvidence) => return Err(Unborne::Unevidenced),
        Aligned::Abstain(align::Abstain::Unparseable) => return Err(Unborne::Unparsed),
    };
    let met = |bearing, meets: align::Meets, score| Bore {
        bearing,
        holding: Some(holding_of(meets.holds)),
        paired: Some(Paired {
            statement: alignment.nearest,
            step: (
                meets.step_words.start as usize,
                meets.step_words.end as usize,
            ),
            passage: (
                meets.passage_words.start as usize,
                meets.passage_words.end as usize,
            ),
        }),
        score: Some(score),
    };
    let bare = |bearing, score| Bore {
        bearing,
        holding: None,
        paired: None,
        score: Some(score),
    };
    Ok(match alignment.grade {
        Grade::SamePoint(meets) => met(wire::Bearing::SamePoint, meets, 3),
        Grade::AnotherSide(meets) => met(wire::Bearing::AnotherSide, meets, 2),
        Grade::SameSubject => bare(wire::Bearing::SameSubject, 1),
        Grade::Unrelated => bare(wire::Bearing::Unrelated, 0),
    })
}

// --------------------------------------------------------- S6 evidence

/// S6, evidence: the words that show how the passage bears, the step's and
/// the passage's, located by code: it proves they exist, never that they
/// entail. A bearing item, one whose reading paired statements, has its
/// pair located or is stopped as unevidenced; an item with no pairing (not
/// the same point, unrelated, the same subject, a pairless other side)
/// passes with no evidence, and what it is offered as is the catalogue's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Evidence {
    /// The paired words: the step's inside the step, the passage's inside
    /// its window, each non-empty; words that do not stand are unevidenced.
    /// A bearing that pairs nothing has no words to locate. The passage's
    /// limit (axis C) is never composed from extracted conditions (T6): it
    /// is none.
    Pair,
}

impl Port for Evidence {
    const STAGE: &'static str = "evidence";
    fn adapter(self) -> &'static str {
        match self {
            Evidence::Pair => "pair",
        }
    }
    fn reads(self, _: &Knobs) -> Reads {
        match self {
            Evidence::Pair => Reads {
                prompt: "",
                constants: vec![],
            },
        }
    }
}

impl Named for Evidence {
    const NAMED: &'static [Self] = &[Evidence::Pair];
}

/// The words S6 located.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Located {
    /// None where the bearing paired nothing.
    pub evidence: Option<EvidencePair>,
    pub limit: Option<Range>,
}

impl Evidence {
    /// `bore`'s words, in `step` and in `frame`'s window. `None`:
    /// unevidenced.
    pub fn run(self, bore: &Bore, step: &Step, frame: &Frame<'_>) -> Option<Located> {
        match self {
            Evidence::Pair => {
                let inside = |(a, b): At, (lo, hi): At| a < b && lo <= a && b <= hi;
                let Some(p) = bore.paired else {
                    return Some(Located {
                        evidence: None,
                        limit: None,
                    });
                };
                (inside(p.step, whole(step)) && inside(p.passage, frame.window())).then(|| {
                    Located {
                        evidence: Some(EvidencePair {
                            step: range_of(p.step),
                            passage: range_of(p.passage),
                        }),
                        limit: None,
                    }
                })
            }
        }
    }
}

// ---------------------------------------------------- S7 compatibility

/// The relation the wire carries for a client that reads no facts, by the
/// compatibility table, version [`TABLE`] (`spec/CONSULT.md` S7): a fixed,
/// closed projection of the facts S7 reads, never the catalogue. S7 needs
/// S5 alone (§2), so it reads what S5 gave and what S5 read: the bearing,
/// the holding and whether a limit was identified, and S4's voice. It never
/// reads S6's words, S8's source or S12's check.
///
/// | Facts | Relation |
/// |---|---|
/// | the author's voice, the same point, held fully, no limit | supports |
/// | the author's voice, the same point, its negation | contradicts |
/// | anything else | none |
///
/// A negation on the same point is, by the relation's definition, "the two
/// cannot both be true"; a client that reads facts shows what it chooses.
/// None is no verdict: the item still flows with its facts, and only a
/// client that reads no facts is not given it. The shared fixture
/// `oicp-types/fixtures/consult_facts_labels.json` holds rows of it (T11).
///
/// **It is never `is_source`.** The DAG gives S7 only S5, and the source is
/// S8's: a client that reads no facts is given `supports` at most for a
/// passage of the work the step names. That says no more than the facts
/// (the source fact rides on the item for a client that reads facts), and
/// it is the path by which the wire's relation retires (T11).
pub fn relation_of(facts: &Facts) -> Option<Relation> {
    use wire::Holding::{Fully, Negation, OtherAnswer, Part};
    match facts.voice {
        wire::Voice::Author => {}
        wire::Voice::Reported
        | wire::Voice::Rebutted
        | wire::Voice::Character
        | wire::Voice::Paratext => return None,
    }
    match (facts.bearing, facts.holding, facts.limit) {
        (wire::Bearing::SamePoint, Some(Fully), None) => Some(Relation::Supports),
        (wire::Bearing::SamePoint, Some(Negation), _) => Some(Relation::Contradicts),
        (wire::Bearing::SamePoint, Some(Fully), Some(_))
        | (wire::Bearing::SamePoint, Some(Part | OtherAnswer) | None, _)
        | (
            wire::Bearing::Unrelated
            | wire::Bearing::SameSubject
            | wire::Bearing::AnotherSide
            | wire::Bearing::NotSamePoint,
            _,
            _,
        ) => None,
    }
}

/// S7, compatibility: the relation the wire still carries, from the facts.
/// It never withholds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compatibility {
    /// [`relation_of`], version [`TABLE`].
    Table3,
}

impl Port for Compatibility {
    const STAGE: &'static str = "compatibility";
    fn adapter(self) -> &'static str {
        match self {
            Compatibility::Table3 => "table_3",
        }
    }
    fn reads(self, _: &Knobs) -> Reads {
        match self {
            Compatibility::Table3 => Reads {
                prompt: "",
                constants: vec![("TABLE", TABLE)],
            },
        }
    }
}

impl Named for Compatibility {
    const NAMED: &'static [Self] = &[Compatibility::Table3];
}

impl Compatibility {
    /// The relation for `bore`, in `voice`: S5's output and S4's voice.
    pub fn run(self, bore: &Bore, voice: wire::Voice) -> Option<Relation> {
        match self {
            Compatibility::Table3 => relation_of(&Facts {
                bearing: bore.bearing,
                holding: bore.holding,
                evidence: None,
                limit: None,
                voice,
                source: None,
                verified: None,
                p_right: None,
            }),
        }
    }
}

// ----------------------------------------------------------- S8 source

/// S8, source: whether the passage is of the work the step names, quotes
/// or adapts. It needs S4 and the step (§2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// Not decided: unknown (T2).
    Unknown,
    /// The decision it holds.
    #[cfg(test)]
    Fake(bool),
}

impl Port for Source {
    const STAGE: &'static str = "source";
    fn adapter(self) -> &'static str {
        match self {
            Source::Unknown => "unknown",
            #[cfg(test)]
            Source::Fake(_) => "fake",
        }
    }
    fn reads(self, _: &Knobs) -> Reads {
        match self {
            Source::Unknown => Reads {
                prompt: "",
                constants: vec![],
            },
            #[cfg(test)]
            Source::Fake(_) => Reads {
                prompt: "",
                constants: vec![],
            },
        }
    }
}

impl Named for Source {
    const NAMED: &'static [Self] = &[Source::Unknown];
}

impl Source {
    /// Whether the passage `claim` reads is the source of `step`; none,
    /// unknown.
    pub fn run(self, step: &Step, claim: &PassageClaim) -> Option<bool> {
        let _ = (step, claim);
        match self {
            Source::Unknown => None,
            #[cfg(test)]
            Source::Fake(yes) => Some(yes),
        }
    }
}

// -------------------------------------------------------- S10 calibrate

/// The revisions a calibration is named against.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Against {
    /// The facts profile's consulter rev: its graph's rev.
    pub consulter: String,
    /// The truth rev ([`Ports::revs3`]).
    pub truth: String,
}

/// S10, calibrate: the probability that an item's facts are right, with
/// what it was fitted on and the truth rev it holds for. The floor is
/// zoracite's. It needs S5, S6, S7 and S8 (§2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Calibrate {
    /// No fit: no `p_right`, so the reply falls back to L24 alone (T4).
    Uncalibrated,
    /// The probability it holds, in hundredths, fitted on nothing.
    #[cfg(test)]
    Fake(u8),
    /// The bench's oracle: 1 where the labels' facts agree with the item's
    /// (L24's terms), 0 where they do not, none where no label names it.
    #[cfg(feature = "bench")]
    Gold(&'static Gold),
}

impl Port for Calibrate {
    const STAGE: &'static str = "calibrate";
    fn adapter(self) -> &'static str {
        match self {
            Calibrate::Uncalibrated => "uncalibrated",
            #[cfg(test)]
            Calibrate::Fake(_) => "fake",
            #[cfg(feature = "bench")]
            Calibrate::Gold(_) => "gold",
        }
    }
    fn reads(self, _: &Knobs) -> Reads {
        match self {
            Calibrate::Uncalibrated => Reads {
                prompt: "",
                constants: vec![],
            },
            #[cfg(test)]
            Calibrate::Fake(_) => Reads {
                prompt: "",
                constants: vec![],
            },
            #[cfg(feature = "bench")]
            Calibrate::Gold(gold) => Reads {
                prompt: gold.bytes,
                constants: vec![],
            },
        }
    }
}

impl Named for Calibrate {
    const NAMED: &'static [Self] = &[Calibrate::Uncalibrated];
}

impl Calibrate {
    /// `facts`' probability, named against `revs`, when calibrated; the
    /// item `label` names, for the labels' oracle.
    pub fn run(self, facts: &Facts, revs: &Against, label: &(usize, String)) -> Option<Prob> {
        let _ = (facts, revs, label);
        match self {
            Calibrate::Uncalibrated => None,
            #[cfg(feature = "bench")]
            Calibrate::Gold(gold) => gold.facts(label).map(|g| Prob {
                p: if agrees(facts, &g) { 1.0 } else { 0.0 },
                calibration: wire::CalibrationRef {
                    consulter_rev: revs.consulter.clone(),
                    truth_rev: Some(revs.truth.clone()),
                    fit_set: "gold".into(),
                    judge: "panel".into(),
                },
            }),
            #[cfg(test)]
            Calibrate::Fake(p) => Some(Prob {
                p: f64::from(p) / 100.0,
                calibration: wire::CalibrationRef {
                    consulter_rev: revs.consulter.clone(),
                    truth_rev: Some(revs.truth.clone()),
                    fit_set: "fake".into(),
                    judge: "fake".into(),
                },
            }),
        }
    }
}

// ------------------------------------------------------------- S11 keep

/// An item past S6, on its way to S12 and to the reply.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    /// Its passage's number in the reader's listing, from 1.
    pub p: usize,
    pub doc: String,
    pub window: At,
    /// Its passage's content hash: what S4 read ([`Frame::key`]).
    pub key: String,
    /// Where its step begins in the document, and the first 16 hex of the
    /// sha256 of its span's words: what labels held name it by.
    pub label: (usize, String),
    pub facts: Facts,
    /// S7's relation, for a client that reads no facts.
    pub relation: Option<Relation>,
    /// What the bench's held stage read beside it.
    pub held: Option<Held>,
}

/// S11, keep: which items take the second reading, a verification budget.
/// It decides no truth, reads facts only, names no relation and never reads
/// the catalogue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keep {
    /// By the verification policy ([`Knobs::verification_policy`]): the
    /// items a row matches first, by the first row they match (none by
    /// default); then by `p_right`, highest first, where there is one; then
    /// by the content hash, so the order is the content's, never the
    /// retrieval's (T8). The first [`Knobs::keep`] kept.
    ByPolicy,
    /// [`Keep::ByPolicy`]'s order and budget, keeping only the items a row
    /// matches (zoracite rc1-root-causes, rc1-cancel; RCA-latency remedy 2):
    /// an item no row matches is cut, "not checked", and never given the
    /// second reading. Under the default rows (`same_point`, then
    /// `another_side`) that is every `not_same_point` item, which no
    /// catalogue entry selects (CONSULT.md §3, "no entry"), so its second
    /// reading could not change what is shown: 68% of S12's items in Tier B.
    /// A volume adapter: what is kept and in what order, never a reading.
    /// **The first adapter** (cec-rc1-defaults; the operator, 2026-11-03,
    /// "Approve all"): E2 replayed Tier B's and f1's stores under both and
    /// the shown selections were byte-identical.
    ByPolicyOnly,
}

impl Port for Keep {
    const STAGE: &'static str = "keep";
    fn adapter(self) -> &'static str {
        match self {
            Keep::ByPolicy => "by_policy",
            Keep::ByPolicyOnly => "by_policy_only",
        }
    }
    fn reads(self, k: &Knobs) -> Reads {
        match self {
            Keep::ByPolicy | Keep::ByPolicyOnly => {
                let mut constants = vec![("KEEP", k.keep)];
                constants.extend(k.verification_policy.iter().flat_map(|r| r.reads()));
                Reads {
                    prompt: "",
                    constants,
                }
            }
        }
    }
}

impl Named for Keep {
    const NAMED: &'static [Self] = &[Keep::ByPolicyOnly, Keep::ByPolicy];
}

impl Keep {
    /// `items` kept at `knobs`: (kept, cut), each in the order kept.
    pub fn run(self, mut items: Vec<Item>, knobs: &Knobs) -> (Vec<Item>, Vec<Item>) {
        let policy = &knobs.verification_policy;
        let row = |x: &Item| {
            policy
                .iter()
                .position(|r| r.matches(&x.facts))
                .unwrap_or(policy.len())
        };
        let p = |x: &Item| x.facts.p_right.as_ref().map(|p| p.p);
        items.sort_by(|a, b| {
            row(a)
                .cmp(&row(b))
                .then_with(|| match (p(a), p(b)) {
                    (Some(a), Some(b)) => b.total_cmp(&a),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => std::cmp::Ordering::Equal,
                })
                .then_with(|| a.key.cmp(&b.key))
        });
        let budget = match self {
            Keep::ByPolicy => knobs.keep,
            // The items a row matches sort first, so they are a prefix.
            Keep::ByPolicyOnly => knobs
                .keep
                .min(items.iter().take_while(|x| row(x) < policy.len()).count()),
        };
        let cut = items.split_off(budget.min(items.len()));
        (items, cut)
    }
}

// ----------------------------------------------------------- S12 verify

/// What a fake second reading answers.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answers {
    Confirms,
    Falsifies,
    Disagrees,
    Fails,
}

/// What the second reading made of an item: S12's contract, total.
#[derive(Debug, Clone, PartialEq)]
pub enum Checked {
    Confirmed,
    /// It read other facts, these. Never "could not judge".
    Disagreed(Facts),
    /// The passage's words that falsify it.
    Falsified(Range),
    CouldNotJudge,
}

impl Checked {
    /// The wire's value, and the second reading's facts where it disagreed.
    pub fn wire(&self) -> (Verified, Option<Facts>) {
        match self {
            Checked::Confirmed => (Verified::Confirmed, None),
            Checked::Disagreed(f) => (Verified::Disagreed, Some(f.clone())),
            Checked::Falsified(span) => (Verified::Falsified { span: *span }, None),
            Checked::CouldNotJudge => (Verified::CouldNotJudge, None),
        }
    }
}

/// S12, verify: the independent second reading (L24). A failed call is
/// never confirmed: it is an `Err`, and the step is unread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verify {
    /// The profile's own step, passage and bearing adapters asked again on
    /// the second endpoint, blind to the first reading, its voice its own;
    /// confirmed when the two readings find the same bearing, the same
    /// holding and the same voice ([`agrees`]), disagreed, with its facts,
    /// when they do not, and could not judge only when the second reading
    /// gives no facts at all.
    SecondReading,
    /// [`verify::verify_with`]: the premise check, blind to the proposal,
    /// and the falsifier, on the second endpoint. Killed as L24's default
    /// (PREREG-verify), kept selectable for the bench, **never the
    /// default** ([`Ports::FIRST`] holds the second reading). Its prompt is
    /// built over a proposed class and relation, so it reads S7's relation,
    /// a name the graph should not read: that, and that the second reading
    /// re-asks S5's questions rather than what S5 did not, are T5's state,
    /// held, not built. An item without a relation could not judge; a
    /// refused premise, which locates no words that falsify, could not
    /// judge too.
    Falsifier,
    /// The answer it holds. No call.
    #[cfg(test)]
    Fake(Answers),
    /// The bench's oracle: confirmed where the labels' facts agree with
    /// the item's, disagreed with the labels' facts where they do not,
    /// could not judge where no label names it.
    #[cfg(feature = "bench")]
    Gold(&'static Gold),
}

impl Port for Verify {
    const STAGE: &'static str = "verify";
    fn adapter(self) -> &'static str {
        match self {
            Verify::SecondReading => "second_reading",
            Verify::Falsifier => "falsifier",
            #[cfg(test)]
            Verify::Fake(_) => "fake",
            #[cfg(feature = "bench")]
            Verify::Gold(_) => "gold",
        }
    }
    fn reads(self, k: &Knobs) -> Reads {
        match self {
            // What it reads is the step, passage and bearing adapters'
            // reads, each in the truth rev already.
            Verify::SecondReading => Reads {
                prompt: "",
                constants: vec![],
            },
            Verify::Falsifier => Reads {
                prompt: verify::PROMPTS_JSON,
                constants: vec![
                    ("PREMISE_TOKENS", k.premise_tokens),
                    ("FALSIFY_TOKENS", k.falsify_tokens),
                    ("REASONS", 4),
                ],
            },
            #[cfg(test)]
            Verify::Fake(_) => Reads {
                prompt: "",
                constants: vec![],
            },
            #[cfg(feature = "bench")]
            Verify::Gold(gold) => Reads {
                prompt: gold.bytes,
                constants: vec![],
            },
        }
    }
}

impl Named for Verify {
    const NAMED: &'static [Self] = &[Verify::SecondReading, Verify::Falsifier];
}

/// L24 on facts: two readings agree when they found the same bearing, the
/// same holding and the same voice.
pub fn agrees(first: &Facts, second: &Facts) -> bool {
    (first.bearing, first.holding, first.voice) == (second.bearing, second.holding, second.voice)
}

/// What the second reading of an item reads beside it: the step, its frame
/// and the map's annotation, the first reading of the step, and the
/// passage's book.
pub(super) struct Second<'s> {
    pub(super) frame: &'s StepFrame<'s>,
    pub(super) annotation: Option<&'s StepAnnotation>,
    pub(super) reading: &'s StepReading,
    pub(super) book: &'s [char],
}

impl Verify {
    /// `item` read again `by` (S12's, or the bench's held reading), and
    /// what the reading cost. `Err` when a call failed.
    pub(super) async fn run(
        self,
        cx: &Cx<'_>,
        ports: &Ports,
        item: &Item,
        second: &Second<'_>,
        by: By,
    ) -> (Result<Checked, String>, Cost) {
        let frame = Frame::with_context(second.book, item.window, cx.knobs.context);
        match self {
            Verify::SecondReading => {
                // The step reading beside the passage reading: only the
                // bearing needs both (RCA-latency remedy 4). The step's is
                // the same request for every item of the step, so it is
                // often answered at once (a store, or the Reader's reading
                // in hand); then the passage is read after it, as before,
                // and only where the step's reading stands.
                let mut cost = Cost::default();
                let mut step_read =
                    std::pin::pin!(ports.step.run(cx, second.frame, second.annotation, by));
                let mut passage_read = Some(ports.passage.run(cx, &frame, by));
                let (step_got, passage_got) = match step_read.as_mut().now_or_never() {
                    Some(got) => (got, None),
                    None => {
                        let passage = passage_read.take().expect("not yet read");
                        let (step_got, passage_got) = futures::join!(step_read, passage);
                        (step_got, Some(passage_got))
                    }
                };
                let (reading, c) = step_got;
                cost.add(c);
                if let Some((_, c)) = &passage_got {
                    cost.add(*c);
                }
                let reading = match reading {
                    Ok(r) => r,
                    Err(Unread::Failed(why)) => return (Err(why), cost),
                    Err(Unread::Unparseable) => return (Ok(Checked::CouldNotJudge), cost),
                };
                let (claim, c) = match (passage_got, passage_read) {
                    (Some((claim, _)), _) => (claim, Cost::default()),
                    (None, Some(passage)) => passage.await,
                    (None, None) => (
                        Err(Unread::Failed("the passage was never read".into())),
                        Cost::default(),
                    ),
                };
                cost.add(c);
                let claim = match claim {
                    Ok(c) => c,
                    Err(Unread::Failed(why)) => return (Err(why), cost),
                    Err(Unread::Unparseable) => return (Ok(Checked::CouldNotJudge), cost),
                };
                let sides = Sides {
                    step: second.frame.step,
                    reading: &reading,
                    annotation: second.annotation,
                    frame: &frame,
                    claim: &claim,
                };
                let (bore, c) = ports.bearing.run(cx, &sides, by).await;
                cost.add(c);
                let bore = match bore {
                    Ok(Ok(b)) => b,
                    Ok(Err(_)) => return (Ok(Checked::CouldNotJudge), cost),
                    Err(why) => return (Err(why), cost),
                };
                let located = ports.evidence.run(&bore, second.frame.step, &frame);
                let theirs = Facts {
                    bearing: bore.bearing,
                    holding: bore.holding,
                    evidence: located.and_then(|l| l.evidence),
                    limit: located.and_then(|l| l.limit),
                    voice: voice_of(&claim, &bore),
                    source: None,
                    verified: None,
                    p_right: None,
                };
                let checked = if agrees(&item.facts, &theirs) {
                    Checked::Confirmed
                } else {
                    Checked::Disagreed(theirs)
                };
                (Ok(checked), cost)
            }
            Verify::Falsifier => {
                let Some(proposal) = proposal(item, second, &frame) else {
                    return (Ok(Checked::CouldNotJudge), Cost::default());
                };
                // Its calls are counted for the stage in the Reader; the
                // falsifier does not hand back an item's own share.
                let v = verify::verify_with(cx.asker, &proposal).await;
                let checked = match v.verdict {
                    verify::Verdict::Verified => Ok(Checked::Confirmed),
                    verify::Verdict::Falsified { span, .. } => Ok(Checked::Falsified(span)),
                    verify::Verdict::PremiseRefused { .. } => Ok(Checked::CouldNotJudge),
                    verify::Verdict::CouldNotJudge {
                        why: verify::Unjudged::Failed { error, .. },
                    } => Err(error),
                    verify::Verdict::CouldNotJudge {
                        why: verify::Unjudged::Unparsed { .. } | verify::Unjudged::Proposal(_),
                    } => Ok(Checked::CouldNotJudge),
                };
                (checked, Cost::default())
            }
            #[cfg(test)]
            Verify::Fake(answers) => {
                let checked = match answers {
                    Answers::Confirms => Ok(Checked::Confirmed),
                    Answers::Falsifies => Ok(Checked::Falsified(range_of(item.window))),
                    Answers::Disagrees => Ok(Checked::Disagreed(Facts {
                        bearing: wire::Bearing::NotSamePoint,
                        holding: None,
                        ..item.facts.clone()
                    })),
                    Answers::Fails => Err("the fake second reading failed".to_string()),
                };
                (checked, Cost::default())
            }
            #[cfg(feature = "bench")]
            Verify::Gold(gold) => {
                let checked = match gold.facts(&item.label) {
                    Some(g) if agrees(&item.facts, &g) => Checked::Confirmed,
                    Some(g) => Checked::Disagreed(g),
                    None => Checked::CouldNotJudge,
                };
                (Ok(checked), Cost::default())
            }
        }
    }
}

/// The falsifier's proposal for `item`: S7's relation and its class, its
/// evidence, the author's voice, the step's question and answer as S3 read
/// them. `None` without a relation or its evidence.
fn proposal(item: &Item, second: &Second<'_>, frame: &Frame<'_>) -> Option<verify::Proposal> {
    let relation = item.relation?;
    let evidence = item.facts.evidence?;
    let step = second.frame.step;
    let chars: Vec<char> = step.text.chars().collect();
    let words = |(a, b): At| -> String {
        let (a, b) = (a.saturating_sub(step.at), b.saturating_sub(step.at));
        chars[a.min(chars.len())..b.min(chars.len())]
            .iter()
            .collect()
    };
    let around = frame.around();
    Some(verify::Proposal {
        step: step.text.clone(),
        step_at: step.at as u64,
        claim: verify::Claim {
            question: second.reading.question.clone(),
            claim: second.reading.answer.clone(),
            qualifiers: second
                .reading
                .statements
                .iter()
                .flat_map(|s| &s.qualifiers)
                .map(|q| words(q.at))
                .collect(),
        },
        frame: verify::Frame {
            text: frame.book()[around.0..around.1].iter().collect(),
            at: around.0 as u64,
            window: range_of(frame.window()),
        },
        class: verify::Class::of(relation),
        relation,
        evidence: verify::Evidence {
            step: evidence.step,
            passage: evidence.passage,
        },
        stance: Stance::Author,
    })
}

// ------------------------------------------------------------ the walk

/// One passage's way through the stages: an entry per stage reached, the
/// stage the furthest it got (the wire's high-water mark), why it is not in
/// the reply, and its facts once S5 gave them.
#[derive(Debug, Clone)]
struct Walk {
    provenance: Vec<Provenance>,
    stage: Stage,
    why: Option<Why>,
    facts: Option<Facts>,
    screen: Option<ScreenTrace>,
}

impl Walk {
    fn at(stage: Stage) -> Walk {
        Walk {
            provenance: Vec::new(),
            stage,
            why: None,
            facts: None,
            screen: None,
        }
    }

    /// Reached `rev`'s stage at `cost`, high-water `stage`.
    fn reached(&mut self, rev: &StageRev, cost: Cost, stage: Stage) {
        self.provenance.push(Provenance {
            stage: rev.stage.to_string(),
            adapter: rev.adapter.to_string(),
            rev: rev.rev.clone(),
            calls: cost.calls,
            tokens_in: cost.tokens_in,
            tokens_out: cost.tokens_out,
            why: None,
        });
        self.stage = self.stage.max(stage);
    }

    /// Stopped at `rev`'s stage for `why`, high-water `stage`.
    fn stopped(&mut self, rev: &StageRev, cost: Cost, stage: Stage, why: Why) {
        self.reached(rev, cost, stage);
        if let Some(last) = self.provenance.last_mut() {
            last.why = Some(why);
        }
        self.why = Some(why);
    }
}

/// The revs of a profile's stages, by stage, and what a calibration names.
struct StepRevs {
    revs: Vec<StageRev>,
    named: Against,
}

impl StepRevs {
    fn of(ports: &Ports, knobs: &Knobs, models: ModelIds<'_>) -> StepRevs {
        let revs = ports.revs(knobs);
        let named = Against {
            consulter: graph_rev(&revs),
            truth: ports.revs3(knobs, models).truth,
        };
        StepRevs { revs, named }
    }

    fn of_stage(&self, stage: &str) -> &StageRev {
        self.revs
            .iter()
            .find(|r| r.stage == stage)
            .expect("every stage the walk names is in the graph")
    }
}

/// What one passage's stages S4-S10 gave.
struct PassageOut {
    walk: Walk,
    item: Option<Item>,
    unread: Option<String>,
    unevidenced: bool,
}

/// What every passage of a step reads beside its own: the ports and their
/// revs, the step, its reading and the map's annotation.
struct Read<'s> {
    ports: &'s Ports,
    revs: &'s StepRevs,
    step: &'s Step,
    reading: &'s StepReading,
    annotation: Option<&'s StepAnnotation>,
}

/// S4's reading of `passage` and what it cost; none when its text is not
/// in the library. It reads nothing of the step, so it is read beside S3
/// ([`read_step`]).
async fn read_claim(
    cx: &Cx<'_>,
    ports: &Ports,
    passage: &Passage,
) -> Option<(Result<PassageClaim, Unread>, Cost)> {
    let text = cx.library.text(&passage.doc)?;
    let frame = Frame::with_context(text.chars(), passage.window, cx.knobs.context);
    Some(
        ports
            .passage
            .run(cx, &frame, By::first(PassageReader::STAGE))
            .await,
    )
}

/// `passage`, through S4 to S10, its walk so far `walk` and its S4 reading
/// `read` ([`read_claim`]). S6, S7 and S8 read nothing of one another, and
/// run in stage order.
async fn read_passage(
    cx: &Cx<'_>,
    r: &Read<'_>,
    passage: &Passage,
    read: Option<(Result<PassageClaim, Unread>, Cost)>,
    mut walk: Walk,
) -> PassageOut {
    let (ports, revs, step, reading, annotation) =
        (r.ports, r.revs, r.step, r.reading, r.annotation);
    let out = |walk: Walk| PassageOut {
        walk,
        item: None,
        unread: None,
        unevidenced: false,
    };
    let unread = |mut o: PassageOut, why: String| {
        o.unread = Some(why);
        o
    };
    let rev = |stage: &str| revs.of_stage(stage);
    let (Some(text), Some((claim, cost))) = (cx.library.text(&passage.doc), read) else {
        walk.stopped(
            rev("passage"),
            Cost::default(),
            Stage::Spoke,
            Why::PassageFailed,
        );
        return unread(out(walk), "a passage's text is not in the library".into());
    };
    let frame = Frame::with_context(text.chars(), passage.window, cx.knobs.context);
    let at = rev("passage");
    let claim = match claim {
        Ok(c) if c.statements.is_empty() => {
            walk.stopped(at, cost, Stage::Spoke, Why::PassageAssertsNothing);
            return out(walk);
        }
        Ok(c) => c,
        Err(Unread::Failed(why)) => {
            walk.stopped(at, cost, Stage::Spoke, Why::PassageFailed);
            return unread(out(walk), why);
        }
        Err(Unread::Unparseable) => {
            walk.stopped(at, cost, Stage::Spoke, Why::PassageUnparsed);
            return unread(
                out(walk),
                "the consult-passage reply held no reading".into(),
            );
        }
    };
    walk.reached(at, cost, Stage::Spoke);

    let sides = Sides {
        step,
        reading,
        annotation,
        frame: &frame,
        claim: &claim,
    };
    let (bore, cost) = ports
        .bearing
        .run(cx, &sides, By::first(Bearing::STAGE))
        .await;
    let at = rev("bearing");
    let bore = match bore {
        Ok(Ok(b)) => b,
        Ok(Err(Unborne::NothingAsserted)) => {
            walk.stopped(at, cost, Stage::Spoke, Why::PassageAssertsNothing);
            return out(walk);
        }
        Ok(Err(Unborne::Unparsed)) => {
            walk.stopped(at, cost, Stage::Spoke, Why::BearingUnparsed);
            return unread(
                out(walk),
                "the consult-bearing reply held no reading".into(),
            );
        }
        Ok(Err(Unborne::Unevidenced)) => {
            walk.stopped(at, cost, Stage::Unevidenced, Why::Unevidenced);
            let mut o = out(walk);
            o.unevidenced = true;
            return o;
        }
        Err(why) => {
            walk.stopped(at, cost, Stage::Spoke, Why::BearingFailed);
            return unread(out(walk), why);
        }
    };
    walk.reached(at, cost, Stage::Spoke);
    // The bench's held S5: its other adapter on the same sides, feeding
    // nothing.
    let mut held = None;
    if let Some(Swap::Bearing(other)) = cx.hold {
        let by = By {
            stage: "bench/bearing",
            role: Role::Reader,
        };
        let (got, _) = other.run(cx, &sides, by).await;
        held = Some(Held::Bearing(match got {
            Ok(Ok(b)) => Some((b.bearing, b.holding)),
            Ok(Err(_)) | Err(_) => None,
        }));
    }
    let voice = voice_of(&claim, &bore);
    let mut facts = Facts {
        bearing: bore.bearing,
        holding: bore.holding,
        evidence: None,
        limit: None,
        voice,
        source: None,
        verified: None,
        p_right: None,
    };

    // S6, S7 and S8, each from S5 (and S8 from S4 and the step).
    let at = rev("evidence");
    let Some(located) = ports.evidence.run(&bore, step, &frame) else {
        walk.stopped(at, Cost::default(), Stage::Unevidenced, Why::Unevidenced);
        walk.facts = Some(facts);
        let mut o = out(walk);
        o.unevidenced = true;
        return o;
    };
    walk.reached(at, Cost::default(), Stage::Spoke);
    let relation = ports.compatibility.run(&bore, voice);
    walk.reached(rev("compatibility"), Cost::default(), Stage::Related);
    let source = ports.source.run(step, &claim);
    walk.reached(rev("source"), Cost::default(), Stage::Related);
    if let Some(Swap::Source(other)) = cx.hold {
        held = Some(Held::Source(other.run(step, &claim)));
    }
    facts.evidence = located.evidence;
    facts.limit = located.limit;
    facts.source = source;
    // What labels held name the item by: its step's start, and its span's
    // words, as the reply cuts them ([`found`]).
    let at = located.evidence.map_or(passage.window, |e| {
        (e.passage.start as usize, e.passage.end as usize)
    });
    let mut quote =
        kernel_types::Sha256Hash::of(text.slice(text.whole_sentences(at)).as_bytes()).to_hex();
    quote.truncate(16);
    let label = (step.range.0, quote);

    // S10, from S5-S8.
    facts.p_right = ports.calibrate.run(&facts, &revs.named, &label);
    walk.reached(rev("calibrate"), Cost::default(), Stage::Related);
    if let Some(Swap::Calibrate(other)) = cx.hold {
        held = Some(Held::PRight(other.run(&facts, &revs.named, &label)));
    }
    walk.facts = Some(facts.clone());
    PassageOut {
        walk,
        item: Some(Item {
            p: 0,
            doc: passage.doc.clone(),
            window: passage.window,
            key: frame.key(),
            label,
            facts,
            relation,
            held,
        }),
        unread: None,
        unevidenced: false,
    }
}

/// The facts' voice as a stance; none for paratext, which is no view.
fn stance_of(voice: wire::Voice) -> Option<Stance> {
    match voice {
        wire::Voice::Author => Some(Stance::Author),
        wire::Voice::Reported => Some(Stance::Reported),
        wire::Voice::Rebutted => Some(Stance::Rebutted),
        wire::Voice::Character => Some(Stance::Character),
        wire::Voice::Paratext => None,
    }
}

/// A consideration of the facts profile: its facts, S7's relation for
/// them, on the passage's words cut on whole sentences. Words are not the
/// platform's: `consider` and `why` are empty. `second` is the second
/// reading's facts where it disagreed.
fn found(cx: &Cx<'_>, i: usize, item: &Item, walk: &Walk, second: Option<&Facts>) -> Found {
    let at = item.facts.evidence.map_or(item.window, |e| {
        (e.passage.start as usize, e.passage.end as usize)
    });
    let range = cx
        .library
        .text(&item.doc)
        .map_or(at, |t| t.whole_sentences(at));
    let reading = |f: &Facts| {
        Some(Reading {
            relation: relation_of(f)?,
            stance: stance_of(f.voice)?,
        })
    };
    Found {
        step: i,
        doc: item.doc.clone(),
        range,
        relation: item.relation,
        stance: stance_of(item.facts.voice),
        party: String::new(),
        consider: String::new(),
        why: String::new(),
        strength: None,
        second: second.and_then(reading),
        facts: Some(item.facts.clone()),
        second_facts: second.cloned(),
        provenance: walk.provenance.clone(),
        held: item.held.clone(),
    }
}

/// How an item left the graph: cut by S11, its second reading failed, or
/// checked.
enum Outcome {
    Cut,
    Failed,
    Checked(Checked),
}

/// One step read through the facts profile's `ports`: S1 and S2 as the
/// legacy profile has them; S3 once for the step; S4-S10 for each passage
/// the screen passed, the passages together; S11; S12 for each kept item,
/// the items together. A passage stops only where a stage's contract stops
/// it; one whose call failed leaves the step unread, with the first reason.
///
/// Every item past S6 reaches the reply with its facts, `verified` absent
/// only where the keep cut it, and could not judge where its second
/// reading's call failed. A client
/// that reads no facts (`asked.facts` unset) is given only an item S7 gave
/// a relation and the second reading confirmed; the rest are withheld and
/// counted, a disagreement with a relation returned in `disagreed` when
/// asked, and a cut or failed item as the legacy profile has it.
pub(super) async fn read_step(
    cx: &Cx<'_>,
    ports: Ports,
    read: StepAsked,
) -> Result<StepOut, String> {
    let StepAsked {
        i,
        thesis,
        annotation,
        kind,
        queries,
        asked,
    } = read;
    let steps = cx.steps;
    let knobs = cx.knobs;
    let models = ModelIds {
        cheap: cx.asker.models.cheap.model(),
        reader: cx.asker.models.reader.model(),
        second: cx.asker.models.second.model(),
    };
    let revs = StepRevs::of(&ports, knobs, models);
    let rev = |stage: &str| revs.of_stage(stage);
    let annotation = annotation.as_ref().map(annotation_trace);
    let mut out = StepOut::default();
    if asked.trace {
        out.heading = steps[i].heading.clone();
        out.thesis = thesis;
        out.kind = kind.clone();
        out.annotation = annotation.clone();
    }
    if kind == "heading-or-transition" {
        return Ok(out);
    }
    let Retrieved {
        queries,
        listed,
        beyond,
    } = ports
        .retrieve
        .run(cx.library, knobs, &steps[i], queries, asked.trace)
        .await?;
    let mut walks: Vec<Walk> = listed.iter().map(|_| Walk::at(Stage::Read)).collect();
    for w in &mut walks {
        w.reached(rev("retrieve"), Cost::default(), Stage::Read);
    }
    let mut over: Vec<Walk> = beyond.iter().map(|_| Walk::at(Stage::OverCap)).collect();
    for w in &mut over {
        w.stopped(
            rev("retrieve"),
            Cost::default(),
            Stage::OverCap,
            Why::OverCap,
        );
    }
    let frame = StepFrame::of(steps, i);
    if asked.trace {
        out.queries = queries;
        out.before = frame.before.clone();
        out.after = frame.after.clone();
    }
    let finish = |mut out: StepOut, walks: Vec<Walk>, over: Vec<Walk>| {
        if asked.trace {
            out.passages = listed
                .iter()
                .zip(walks)
                .chain(beyond.iter().zip(over))
                .map(|(p, w)| traced(cx, p, w))
                .collect();
        }
        Ok(out)
    };
    if listed.is_empty() {
        return finish(out, walks, over);
    }

    // S2: which passages bear on what the step says.
    let mut spoke: Vec<usize> = Vec::new();
    let mut screened = vec![false; listed.len()];
    for answer in ports.screen.run(cx, &frame, &listed).await {
        match answer {
            Screened::Failed {
                listed: failed,
                why,
            } => {
                out.unread.get_or_insert(why);
                for p in failed {
                    screened[p - 1] = true;
                    walks[p - 1].stopped(
                        rev("screen"),
                        Cost::default(),
                        Stage::Read,
                        Why::ScreenFailed,
                    );
                }
            }
            Screened::Answered(named) => {
                for (p, x) in named {
                    let w = &mut walks[p - 1];
                    if x.speaks && !spoke.contains(&p) {
                        spoke.push(p);
                    }
                    w.screen.get_or_insert(x);
                }
            }
        }
    }
    for (k, w) in walks.iter_mut().enumerate() {
        if screened[k] {
            continue;
        }
        if spoke.contains(&(k + 1)) {
            w.reached(rev("screen"), Cost::default(), Stage::Spoke);
        } else {
            w.stopped(
                rev("screen"),
                Cost::default(),
                Stage::Read,
                Why::ScreenSaidNo,
            );
        }
    }
    if spoke.is_empty() {
        return finish(out, walks, over);
    }

    // S3 beside S4 (the DAG: S2 -> {S3, S4}; S5 needs both; RCA-latency
    // remedy 4): the step is read once while each passage the screen passed
    // is read, and each passage goes on to S5 once the step's reading and
    // its own are in. A step reading answered at once (a store holds it) is
    // known before any passage is read, so where it gives S5 nothing to
    // read against no passage is read, as before; a dry run still plans S4
    // where S3 failed, which needs nothing of S3.
    let step_read = ports
        .step
        .run(
            cx,
            &frame,
            annotation.as_ref(),
            By::first(StepReader::STAGE),
        )
        .shared();
    let usable = |r: &Result<StepReading, Unread>| matches!(r, Ok(r) if !r.statements.is_empty());
    let skip_s4 = match step_read.clone().now_or_never() {
        Some((Err(Unread::Failed(_)), _)) => cx.asker.plan.is_none(),
        Some((r, _)) => !usable(&r),
        None => false,
    };
    let first_spoke = spoke[0];
    let (ports_ref, revs_ref, listed_ref) = (&ports, &revs, listed.as_slice());
    let (annotation_ref, step_ref) = (annotation.as_ref(), &steps[i]);
    let walked = stream::iter(spoke.clone())
        .map(|p| {
            let step_read = step_read.clone();
            let mut walk = walks[p - 1].clone();
            async move {
                let passage = &listed_ref[p - 1];
                let read = if skip_s4 {
                    None
                } else {
                    read_claim(cx, ports_ref, passage).await
                };
                let (reading, cost) = step_read.await;
                let reading = match reading {
                    Ok(r) if !r.statements.is_empty() => r,
                    Ok(_) | Err(_) => return (p, None),
                };
                let cost = if p == first_spoke {
                    cost
                } else {
                    Cost::default()
                };
                walk.reached(revs_ref.of_stage("step"), cost, Stage::Spoke);
                let each = Read {
                    ports: ports_ref,
                    revs: revs_ref,
                    step: step_ref,
                    reading: &reading,
                    annotation: annotation_ref,
                };
                (p, Some(read_passage(cx, &each, passage, read, walk).await))
            }
        })
        .buffered(knobs.per_step)
        .collect::<Vec<(usize, Option<PassageOut>)>>();
    let ((reading, cost), walked) = futures::join!(step_read.clone(), walked);
    let stop_all = |walks: &mut [Walk], why: Why| {
        for (n, &p) in spoke.iter().enumerate() {
            let cost = if n == 0 { cost } else { Cost::default() };
            walks[p - 1].stopped(rev("step"), cost, Stage::Spoke, why);
        }
    };
    let reading = match reading {
        Ok(r) if r.statements.is_empty() => {
            stop_all(&mut walks, Why::StepAssertsNothing);
            return finish(out, walks, over);
        }
        Ok(r) => r,
        Err(Unread::Failed(why)) => {
            out.unread.get_or_insert(why);
            stop_all(&mut walks, Why::StepFailed);
            return finish(out, walks, over);
        }
        Err(Unread::Unparseable) => {
            out.unread
                .get_or_insert("the consult-step reply held no reading".into());
            stop_all(&mut walks, Why::StepUnparsed);
            return finish(out, walks, over);
        }
    };

    // S4-S10's outcomes, each passage's.
    let reading_ref = &reading;
    let mut items = Vec::new();
    for (p, got) in walked {
        let Some(got) = got else { continue };
        if let Some(why) = got.unread {
            out.unread.get_or_insert(why);
        }
        out.unevidenced += u64::from(got.unevidenced);
        walks[p - 1] = got.walk;
        if let Some(mut item) = got.item {
            item.p = p;
            items.push(item);
        }
    }

    // S11: which items take the second reading.
    let (kept, cut) = ports.keep.run(items, knobs);
    let mut outcomes: Vec<(Item, Outcome)> = Vec::new();
    for item in cut {
        walks[item.p - 1].stopped(rev("keep"), Cost::default(), Stage::Cut, Why::Cut);
        outcomes.push((item, Outcome::Cut));
    }
    for item in &kept {
        walks[item.p - 1].reached(rev("keep"), Cost::default(), Stage::Related);
    }

    // S12: each kept item read again, the items together.
    let book: Vec<(String, Vec<char>)> = kept
        .iter()
        .filter_map(|x| {
            cx.library
                .text(&x.doc)
                .map(|t| (x.doc.clone(), t.chars().to_vec()))
        })
        .collect();
    let (frame_ref, book_ref) = (&frame, &book);
    let checked: Vec<(Item, Rechecked)> = stream::iter(kept)
        .map(|item| async move {
            let chars = book_ref
                .iter()
                .find(|(d, _)| *d == item.doc)
                .map_or(&[][..], |(_, c)| c.as_slice());
            let second = Second {
                frame: frame_ref,
                annotation: annotation_ref,
                reading: reading_ref,
                book: chars,
            };
            let got = ports_ref
                .verify
                .run(cx, ports_ref, &item, &second, By::second())
                .await;
            // The bench's held S12: its other adapter on the same item,
            // feeding nothing.
            let mut item = item;
            if let Some(Swap::Verify(other)) = cx.hold {
                let by = By {
                    stage: "bench/verify",
                    role: Role::Second,
                };
                let (theirs, _) = other.run(cx, ports_ref, &item, &second, by).await;
                item.held = Some(match theirs {
                    Ok(c) => {
                        let (v, f) = c.wire();
                        Held::Verified(Some(v), f)
                    }
                    Err(_) => Held::Verified(Some(Verified::CouldNotJudge), None),
                });
            }
            (item, got)
        })
        .buffered(knobs.keep.max(1))
        .collect()
        .await;
    for (item, (checked, cost)) in checked {
        let walk = &mut walks[item.p - 1];
        let at = rev("verify");
        match checked {
            Err(why) => {
                out.unread.get_or_insert(why);
                walk.stopped(at, cost, Stage::Related, Why::SecondFailed);
                outcomes.push((item, Outcome::Failed));
            }
            Ok(c) => {
                walk.reached(at, cost, Stage::Related);
                outcomes.push((item, Outcome::Checked(c)));
            }
        }
    }

    // The reply: every item to a client that reads facts; to one that reads
    // none, what its relation and its agreement can say.
    outcomes.sort_by_key(|(x, _)| x.p);
    for (mut item, outcome) in outcomes {
        let walk = &mut walks[item.p - 1];
        let second = match &outcome {
            Outcome::Checked(c) => {
                let (verified, second) = c.wire();
                item.facts.verified = Some(verified);
                second
            }
            // A failure is said (invariant 1): a second reading whose call
            // failed could not judge. Not checked is the keep's cut alone.
            Outcome::Failed => {
                item.facts.verified = Some(Verified::CouldNotJudge);
                None
            }
            Outcome::Cut => None,
        };
        walk.facts = Some(item.facts.clone());
        if asked.facts {
            out.found.push(found(cx, i, &item, walk, second.as_ref()));
            walk.stage = Stage::Shown;
            walk.why = None;
            continue;
        }
        let why = match (&outcome, item.relation) {
            (Outcome::Cut, _) | (Outcome::Failed, _) => continue,
            (Outcome::Checked(_), None) => Why::NoRelation,
            (Outcome::Checked(Checked::Confirmed), Some(_)) => {
                out.found.push(found(cx, i, &item, walk, None));
                walk.stage = Stage::Shown;
                continue;
            }
            (Outcome::Checked(Checked::Disagreed(theirs)), Some(_)) => {
                if asked.disagreed {
                    out.disagreed.push(found(cx, i, &item, walk, Some(theirs)));
                }
                Why::SecondDisagreed
            }
            (Outcome::Checked(Checked::Falsified(_)), Some(_)) => Why::Falsified,
            (Outcome::Checked(Checked::CouldNotJudge), Some(_)) => Why::CouldNotJudge,
        };
        out.withheld += 1;
        walk.stage = Stage::Withheld;
        walk.why = Some(why);
    }
    finish(out, walks, over)
}

/// What an item's second reading gave, and what it cost.
type Rechecked = (Result<Checked, String>, Cost);

/// A passage's trace: where it is, how far it got and why it is not in the
/// reply, the screen's decision, its facts and its provenance.
fn traced(cx: &Cx<'_>, p: &Passage, w: Walk) -> PassageTrace {
    PassageTrace {
        doc: p.doc.clone(),
        title: title_of(cx.titles, &p.doc),
        window: range_of(p.window),
        text: p.text.clone(),
        stage: w.stage,
        screen: w.screen,
        shown: None,
        relate: None,
        keep: None,
        first: None,
        strength: None,
        quote: None,
        limit: None,
        limited: None,
        second: None,
        second_reading: None,
        words: None,
        why: w.why,
        facts: w.facts,
        provenance: w.provenance,
    }
}

#[cfg(test)]
#[path = "consult_facts_tests.rs"]
pub(super) mod tests;
