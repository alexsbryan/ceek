// SPDX-License-Identifier: AGPL-3.0-or-later
//! consult as a stage graph (zoracite c12-stages-graph; c11-fundamentals,
//! `ARCHITECTURE.md` §2 and §6 step 1): each stage of a step's reading is a
//! port with one responsibility, a typed input and output, abstention a
//! value; each port's adapters are a closed set, and a [`Profile`] picks
//! one adapter per port.
//!
//! [`Profile::Legacy`] is consult's pipeline as it was, its stages
//! composite ports at their own granularity, in its own order; its ports
//! are this module's. [`Profile::Facts`] is every stage of zoracite's
//! `spec/CONSULT.md` §4 in graph order, its ports [`super::facts`]'s,
//! [`Retrieve`] and [`Screen`] among them. Which profile, and which
//! adapter at each port, is the host's ([`super::host`]).
//!
//! | Port | Legacy: what it does | Kind |
//! |---|---|---|
//! | [`Retrieve`] | searches the map's queries and the step's own sentences, fuses the hits in turns by rank, widens each to its window, reads overlapping windows once, caps | search, then pure ([`fuse`], [`windows`]) |
//! | [`Screen`] | asks the reader whether each passage bears on the step, [`super::SCREEN`] to a call | model |
//! | [`Relate`] | finds the screen's quotation in its window, cuts it on whole sentences, and asks the first reading its relation and stance, in one call (S5-S7 together) | model |
//! | [`Evidence`] | finds a pushback's words, the passage's and the step's, verbatim | pure |
//! | [`Keep`] | keeps the strongest of each group for the second reading | pure |
//! | [`Second`] | asks the second reading, blind to the first, on its own endpoint | model |
//! | [`Agree`] | the two readings' outcome: agreed, disagreed or withheld | pure |
//! | [`Words`] | asks the words check and keeps its verbatim pieces | model, then pure |
//!
//! [`read_step`](super::read_step) composes them; [`mark`] says how far
//! each passage got and why it stopped.
//!
//! Each adapter has a rev ([`Port::rev`]): the sha256 of its stage and
//! adapter names, its prompt's bytes and the knobs it reads, at the host's
//! values ([`Knobs`]). A profile's
//! rev ([`Profile::rev`]) is the sha256 of its stages' revs in graph order,
//! the section stages (the map and the queries, still read in
//! [`consult`](super::consult)) first. The legacy profile's consulter rev
//! ([`Profile::consulter_rev`]) is the rev consult named before it was a
//! graph, so a reply's `consulter` is unchanged.

use std::collections::HashMap;

use futures::stream::{self, StreamExt};
use oicp_types::consult::{KeepTrace, Reading, Relation, ScreenTrace, Stage, Why};
use serde_json::Value;

use super::host::{tokens, Host, Knobs};
use super::{
    fill, locate, pushes_back, relation, revision, screen_trace, stance, str_of, title_of,
    verbatim_pieces, Asker, Role, Step, PROMPTS, RELATIONS,
};
use crate::falsify::{Candidate, Library, Text};

/// A half-open range of code points.
pub type At = (usize, usize);

/// What every stage of a step reads beside its own input: the endpoints,
/// the knobs, the library, the works' titles and the steps read.
pub(super) struct Cx<'a> {
    pub(super) asker: &'a Asker<'a>,
    pub(super) knobs: &'a Knobs,
    /// The bench's held stage, never a product host's.
    pub(super) hold: Option<super::facts::Swap>,
    pub(super) library: &'a dyn Library,
    pub(super) titles: &'a HashMap<String, String>,
    pub(super) steps: &'a [Step],
}

/// What a port's adapter reads beyond its input: its prompt and its
/// knobs, by name, at their values. Its rev covers both.
#[derive(Debug, Clone)]
pub struct Reads {
    pub prompt: &'static str,
    pub constants: Vec<(&'static str, usize)>,
}

/// A port: one responsibility, and the closed set of its adapters.
pub trait Port: Copy {
    /// The stage it is, by name.
    const STAGE: &'static str;
    /// Its adapter, by name.
    fn adapter(self) -> &'static str;
    /// What its adapter reads, at `knobs`.
    fn reads(self, knobs: &Knobs) -> Reads;
    /// Its adapter's rev at `knobs` ([`stage_rev`]).
    fn rev(self, knobs: &Knobs) -> String {
        let reads = self.reads(knobs);
        stage_rev(Self::STAGE, self.adapter(), reads.prompt, &reads.constants)
    }
}

/// A stage adapter's rev: [`revision`] of `stage/adapter`, a newline and its
/// prompt's bytes, and `constants`.
pub fn stage_rev(stage: &str, adapter: &str, prompt: &str, constants: &[(&str, usize)]) -> String {
    let mut bytes = format!("{stage}/{adapter}\n").into_bytes();
    bytes.extend(prompt.as_bytes());
    revision(&bytes, constants)
}

/// One stage of a profile, its adapter and its rev.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageRev {
    pub stage: &'static str,
    pub adapter: &'static str,
    pub rev: String,
}

/// A graph's rev: [`revision`] of its stages' `stage/adapter=rev` lines, in
/// graph order.
pub fn graph_rev(revs: &[StageRev]) -> String {
    let lines: String = revs
        .iter()
        .map(|s| format!("{}/{}={}\n", s.stage, s.adapter, s.rev))
        .collect();
    revision(lines.as_bytes(), &[])
}

fn retrieve_reads(k: &Knobs) -> Vec<(&'static str, usize)> {
    vec![
        ("TOP", k.top),
        ("PER_STEP", k.per_step),
        ("SENTENCE_WORDS", k.sentence_words),
        ("WINDOW_CAP", k.window_cap),
        ("HIT_CONTEXT", k.hit_context),
    ]
}
fn screen_reads(k: &Knobs) -> Vec<(&'static str, usize)> {
    vec![
        ("SCREEN", k.screen),
        ("READ_TOKENS", k.read_tokens),
        ("TRIES", k.tries),
    ]
}
fn relate_reads(k: &Knobs) -> Vec<(&'static str, usize)> {
    vec![
        ("CONTEXT", k.context),
        ("READ_TOKENS", k.read_tokens),
        ("TRIES", k.tries),
        ("RELATIONS", RELATIONS),
    ]
}
fn evidence_reads() -> Vec<(&'static str, usize)> {
    vec![("RELATIONS", RELATIONS)]
}
fn keep_reads(k: &Knobs) -> Vec<(&'static str, usize)> {
    vec![("KEEP_FACE", k.keep_face), ("KEEP_CITE", k.keep_cite)]
}
fn second_reads(k: &Knobs) -> Vec<(&'static str, usize)> {
    vec![
        ("CHECK_TOKENS", k.check_tokens),
        ("TRIES", k.tries),
        ("RELATIONS", RELATIONS),
    ]
}
fn agree_reads() -> Vec<(&'static str, usize)> {
    vec![("RELATIONS", RELATIONS)]
}
fn words_reads(k: &Knobs) -> Vec<(&'static str, usize)> {
    vec![("CHECK_TOKENS", k.check_tokens), ("TRIES", k.tries)]
}
pub(super) fn map_reads(k: &Knobs) -> Vec<(&'static str, usize)> {
    vec![("MAP_TOKENS", k.map_tokens), ("TRIES", k.tries)]
}
pub(super) fn queries_reads(k: &Knobs) -> Vec<(&'static str, usize)> {
    vec![("QUERY_TOKENS", k.query_tokens), ("TRIES", k.tries)]
}

/// A named composition: one adapter per port, in one graph order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    /// consult's pipeline as it was before it was a graph: frozen.
    Legacy,
    /// Every stage of `spec/CONSULT.md` §4 in graph order, facts on every
    /// consideration ([`super::facts`]).
    Facts,
}

/// The legacy profile's ports: one adapter per port, in graph order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ports {
    pub retrieve: Retrieve,
    pub screen: Screen,
    pub relate: Relate,
    pub evidence: Evidence,
    pub keep: Keep,
    pub second: Second,
    pub agree: Agree,
    pub words: Words,
}

pub(super) fn rev_of<P: Port>(port: P, knobs: &Knobs) -> StageRev {
    StageRev {
        stage: P::STAGE,
        adapter: port.adapter(),
        rev: port.rev(knobs),
    }
}

/// The section stages' revs, the map's and the queries', at `knobs`: read
/// in [`super::consult`] for both profiles, ahead of each step's ports.
pub(super) fn section_revs(knobs: &Knobs) -> [StageRev; 2] {
    let section = |stage: &'static str, prompt: &str, constants: &[(&str, usize)]| StageRev {
        stage,
        adapter: "legacy",
        rev: stage_rev(stage, "legacy", prompt, constants),
    };
    [
        section("map", &PROMPTS.map, &map_reads(knobs)),
        section("queries", &PROMPTS.queries, &queries_reads(knobs)),
    ]
}

/// The legacy graph's stages' revs in graph order, at `knobs`.
pub(super) fn legacy_revs(p: Ports, knobs: &Knobs) -> Vec<StageRev> {
    let mut revs = section_revs(knobs).to_vec();
    revs.extend([
        rev_of(p.retrieve, knobs),
        rev_of(p.screen, knobs),
        rev_of(p.relate, knobs),
        rev_of(p.evidence, knobs),
        rev_of(p.keep, knobs),
        rev_of(p.second, knobs),
        rev_of(p.agree, knobs),
        rev_of(p.words, knobs),
    ]);
    revs
}

impl Ports {
    /// The legacy profile's one adapter at every port.
    pub const LEGACY: Ports = Ports {
        retrieve: Retrieve::Legacy,
        screen: Screen::Legacy,
        relate: Relate::Legacy,
        evidence: Evidence::Legacy,
        keep: Keep::Legacy,
        second: Second::Legacy,
        agree: Agree::Legacy,
        words: Words::Legacy,
    };
}

impl Profile {
    /// Its first adapter at every port, at today's constants.
    fn host(self) -> Host {
        Host {
            graph: super::host::Graph::of(self),
            knobs: Knobs::default(),
        }
    }

    /// Its stages' revs in graph order, its first adapters at today's
    /// constants: the section's map and queries, then each port of a step.
    pub fn revs(self) -> Vec<StageRev> {
        let host = self.host();
        host.graph.revs(&host.knobs)
    }

    /// The graph's rev ([`graph_rev`] of [`Profile::revs`]).
    pub fn rev(self) -> String {
        graph_rev(&self.revs())
    }

    /// The rev a reply's `consulter` names, its first adapters at today's
    /// constants ([`super::host::Graph::consulter_rev`]). The legacy
    /// profile names the rev consult named before it was a graph
    /// ([`revision`] of every prompt file's bytes and every constant,
    /// [`super::extract::consulter_prompts`] and
    /// [`super::extract::consulter_reading`]): its replies are the bytes
    /// they were, so it names what it named. It covers every prompt and
    /// constant [`Profile::rev`] covers (`consult::stages::tests`).
    pub fn consulter_rev(self) -> String {
        self.host().consulter_rev()
    }
}

// ---------------------------------------------------------------- Retrieve

/// A passage a step's reader may be shown: a window of a stored text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Passage {
    pub doc: String,
    pub window: At,
    pub text: String,
}

/// Retrieve: the passages of a step, from its queries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Retrieve {
    /// The map's queries, then the step's own sentences; [`fuse`], then
    /// [`windows`] through [`Knobs::per_step`].
    Legacy,
}

/// What retrieval gave a step: the queries searched, the passages its
/// reader is shown, and, traced only, those beyond the cap. No passage is
/// an answer: the library holds nothing for the step.
#[derive(Debug, Default)]
pub struct Retrieved {
    pub queries: Vec<String>,
    pub listed: Vec<Passage>,
    pub beyond: Vec<Passage>,
}

impl Port for Retrieve {
    const STAGE: &'static str = "retrieve";
    fn adapter(self) -> &'static str {
        match self {
            Retrieve::Legacy => "legacy",
        }
    }
    fn reads(self, k: &Knobs) -> Reads {
        match self {
            Retrieve::Legacy => Reads {
                prompt: "",
                constants: retrieve_reads(k),
            },
        }
    }
}

impl Retrieve {
    /// `step`'s passages for `queries`. `Err` when a search cannot run: no
    /// hits would read as a library with nothing to say.
    pub(super) async fn run(
        self,
        library: &dyn Library,
        knobs: &Knobs,
        step: &Step,
        queries: Vec<String>,
        trace: bool,
    ) -> Result<Retrieved, String> {
        match self {
            Retrieve::Legacy => {
                let queries = with_own_sentences(queries, &step.text, knobs.sentence_words);
                let mut found = Vec::new();
                for q in &queries {
                    found.push(
                        library
                            .search(q, knobs.top)
                            .await
                            .map_err(|why| format!("the sentence search did not run: {why}"))?,
                    );
                }
                let (listed, beyond) = windows(fuse(&found), |doc| library.text(doc), trace, knobs);
                Ok(Retrieved {
                    queries,
                    listed,
                    beyond,
                })
            }
        }
    }
}

/// `queries`, then each of `step`'s own sentences of at least `words` words
/// ([`super::SENTENCE_WORDS`] by default) that is not already among them,
/// its white space as one space. The sentences are cut as the library's
/// texts are.
pub fn with_own_sentences(mut queries: Vec<String>, step: &str, words: usize) -> Vec<String> {
    let chars: Vec<char> = step.chars().collect();
    for (a, b) in crate::falsify_split::indexed(&chars) {
        let sentence: String = chars[a..b].iter().collect();
        let said: Vec<&str> = sentence.split_whitespace().collect();
        if said.len() < words {
            continue;
        }
        let sentence = said.join(" ");
        let known = |q: &String| q.split_whitespace().collect::<Vec<_>>().join(" ") == sentence;
        if !queries.iter().any(known) {
            queries.push(sentence);
        }
    }
    queries
}

/// The hits of every search, taken in turns by rank: every search's best,
/// then every search's second, and so on.
pub fn fuse(found: &[Vec<Candidate>]) -> Vec<&Candidate> {
    let deepest = found.iter().map(Vec::len).max().unwrap_or(0);
    (0..deepest)
        .flat_map(|rank| found.iter().filter_map(move |f| f.get(rank)))
        .collect()
}

/// Each hit widened to its window ([`Knobs::window_cap`]), a window
/// overlapping one of the same text already taken read once, a hit whose
/// text `text` does not hold skipped: the first [`Knobs::per_step`] listed,
/// and those beyond only when `trace` (they are never shown a model).
pub fn windows<'t>(
    hits: Vec<&Candidate>,
    text: impl Fn(&str) -> Option<&'t Text>,
    trace: bool,
    knobs: &Knobs,
) -> (Vec<Passage>, Vec<Passage>) {
    let per_step = knobs.per_step;
    let mut listed: Vec<Passage> = Vec::new();
    let mut beyond: Vec<Passage> = Vec::new();
    for h in hits {
        if listed.len() >= per_step && !trace {
            break;
        }
        let Some(t) = text(&h.doc) else {
            continue;
        };
        let w = t.window(h.range, knobs.window_cap);
        let overlaps = |p: &Passage| p.doc == h.doc && p.window.0 < w.1 && w.0 < p.window.1;
        if listed.iter().chain(&beyond).any(overlaps) {
            continue;
        }
        let passage = Passage {
            doc: h.doc.clone(),
            window: w,
            text: t.slice(w),
        };
        if listed.len() >= per_step {
            beyond.push(passage);
        } else {
            listed.push(passage);
        }
    }
    (listed, beyond)
}

// ------------------------------------------------------------- the frame

/// A step as the readings are shown it: the step, and the steps of its
/// section before (two) and after (one).
#[derive(Debug, Clone)]
pub struct StepFrame<'s> {
    /// The step's index in the steps read.
    pub i: usize,
    pub step: &'s Step,
    pub before: String,
    pub after: String,
}

impl<'s> StepFrame<'s> {
    pub fn of(steps: &'s [Step], i: usize) -> Self {
        let step = &steps[i];
        let around = |from: usize, to: usize| -> String {
            (from..to)
                .filter(|&j| j != i && steps[j].heading == step.heading)
                .map(|j| steps[j].text.clone())
                .collect::<Vec<_>>()
                .join("\n\n")
        };
        StepFrame {
            i,
            step,
            before: around(i.saturating_sub(2), i),
            after: around(i + 1, (i + 2).min(steps.len())),
        }
    }

    /// The values the readings fill their prompts with, `step_key` naming
    /// the step's own.
    fn values<'v>(&'v self, step_key: &'v str) -> [(&'v str, &'v str); 4] {
        [
            ("heading", self.step.heading.as_str()),
            ("before", self.before.as_str()),
            (step_key, self.step.text.as_str()),
            ("after", self.after.as_str()),
        ]
    }
}

// ------------------------------------------------------------------ Screen

/// Screen: which passages bear on what the step says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    /// [`Knobs::screen`] passages to a call, in the step's listing order,
    /// each listed as P1, P2, ..., the calls together, asked whether each
    /// bears on what the step says. Its batches are keyed by position: the
    /// legacy profile's, frozen.
    Legacy,
    /// The same question and prompt, its batches keyed by content
    /// (`spec/CONSULT.md` S2, fixed): the passages ordered by the sha256 of
    /// their text (then their text's hash and window), then cut
    /// [`Knobs::screen`] to a call, so a passage is listed beside the same
    /// passages, in the same place, however retrieval ordered them. The
    /// facts profile's.
    ByContent,
}

/// One screen call's answer.
#[derive(Debug, Clone, PartialEq)]
pub enum Screened {
    /// The passages it named, by their number in the step's listing (from
    /// 1), in the reply's order, each as often as it was named.
    Answered(Vec<(usize, ScreenTrace)>),
    /// Its call failed: the passages it listed, by their number in the
    /// step's listing, were never screened.
    Failed { listed: Vec<usize>, why: String },
}

impl Port for Screen {
    const STAGE: &'static str = "screen";
    fn adapter(self) -> &'static str {
        match self {
            Screen::Legacy => "legacy",
            Screen::ByContent => "by_content",
        }
    }
    fn reads(self, k: &Knobs) -> Reads {
        match self {
            Screen::Legacy | Screen::ByContent => Reads {
                prompt: &PROMPTS.screen,
                constants: screen_reads(k),
            },
        }
    }
}

/// The batches a screen asks, each the passages' places in the listing
/// (from 0) in the order a call lists them: `screen` to a call, in
/// `order`.
pub fn batches(order: &[usize], screen: usize) -> Vec<Vec<usize>> {
    order.chunks(screen.max(1)).map(<[usize]>::to_vec).collect()
}

/// The listing's places ordered by content: the sha256 of each passage's
/// text, then its stored text's hash and its window.
pub fn by_content(passages: &[Passage]) -> Vec<usize> {
    let key = |p: &Passage| {
        (
            kernel_types::Sha256Hash::of(p.text.as_bytes()).to_hex(),
            p.doc.clone(),
            p.window,
        )
    };
    let mut order: Vec<usize> = (0..passages.len()).collect();
    order.sort_by_key(|&k| key(&passages[k]));
    order
}

impl Screen {
    /// `passages` screened for `frame`, one answer per call, in the order
    /// asked.
    pub(super) async fn run(
        self,
        cx: &Cx<'_>,
        frame: &StepFrame<'_>,
        passages: &[Passage],
    ) -> Vec<Screened> {
        let order: Vec<usize> = match self {
            Screen::Legacy => (0..passages.len()).collect(),
            Screen::ByContent => by_content(passages),
        };
        let batches = batches(&order, cx.knobs.screen);
        let prompts: Vec<String> = batches
            .iter()
            .map(|batch| {
                let listing = batch
                    .iter()
                    .enumerate()
                    .map(|(n, &k)| {
                        let p = &passages[k];
                        format!("P{} [{}]\n{}", n + 1, title_of(cx.titles, &p.doc), p.text)
                    })
                    .collect::<Vec<_>>()
                    .join("\n\n");
                let mut values = frame.values("block").to_vec();
                values.push(("passages", &listing));
                fill(&PROMPTS.screen, &values)
            })
            .collect();
        let chunks = prompts.len().max(1);
        let screened: Vec<Result<Value, String>> = stream::iter(prompts)
            .map(|prompt| {
                cx.asker.ask(
                    Self::STAGE,
                    Role::Reader,
                    "consult-screen",
                    prompt,
                    tokens(cx.knobs.read_tokens),
                )
            })
            .buffered(chunks)
            .collect()
            .await;
        screened
            .into_iter()
            .zip(&batches)
            .map(|(screened, batch)| match screened {
                Ok(v) => Screened::Answered(
                    named(&v, 0, batch.len())
                        .into_iter()
                        .map(|(p, x)| (batch[p - 1] + 1, x))
                        .collect(),
                ),
                Err(why) => Screened::Failed {
                    listed: batch.iter().map(|k| k + 1).collect(),
                    why,
                },
            })
            .collect()
    }
}

/// The passages a screen reply names among the `listed` it was shown, by
/// their number in the step's listing (`first` before its own first).
pub fn named(reply: &Value, first: usize, listed: usize) -> Vec<(usize, ScreenTrace)> {
    reply
        .get("passages")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|x| {
            let p = x.get("p").and_then(Value::as_u64)?;
            (1..=listed as u64)
                .contains(&p)
                .then(|| (first + p as usize, screen_trace(x)))
        })
        .collect()
}

// ------------------------------------------------------------------ Relate

/// Relate: the first reading of a passage the screen passed (S5-S7 in one).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Relate {
    /// Finds the screen's quotation in the passage's window, typography
    /// aside, cuts it on whole sentences, and asks the reader, with
    /// [`Knobs::context`] of the book either side, whether it speaks, its
    /// relation, stance, evidence, words and strength, in one call.
    Legacy,
}

/// What relating a passage gave.
#[derive(Debug, Clone, PartialEq)]
pub enum Related {
    /// No passage, or no text, to read it in: nothing read.
    Unplaced,
    /// Its quotation is not in its window: nothing read.
    Unquoted,
    /// Read.
    Read(FirstReading),
}

/// A first reading.
#[derive(Debug, Clone, PartialEq)]
pub struct FirstReading {
    /// Where the quotation stands.
    pub quote: At,
    /// The quotation cut on whole sentences.
    pub range: At,
    /// The passage as the reader was shown it.
    pub shown: String,
    /// The reading as the model gave it.
    pub raw: Value,
    pub verdict: Verdict,
}

/// What a first reading says of the passage, read in the host's terms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// It does not speak, or not in a relation the host knows.
    Silent,
    /// It speaks in a stance the host does not know: could not judge.
    UnknownStance,
    /// It pushes back: it stands only with its evidence ([`Evidence`]).
    PushesBack,
    /// It backs the step.
    Backs,
}

impl Port for Relate {
    const STAGE: &'static str = "relate";
    fn adapter(self) -> &'static str {
        match self {
            Relate::Legacy => "legacy",
        }
    }
    fn reads(self, k: &Knobs) -> Reads {
        match self {
            Relate::Legacy => Reads {
                prompt: &PROMPTS.relate_one,
                constants: relate_reads(k),
            },
        }
    }
}

impl Relate {
    /// `passage` read for `frame`, at the screen's `quote`. `Err` when the
    /// call failed, so whether it relates is unknown.
    pub(super) async fn run(
        self,
        cx: &Cx<'_>,
        frame: &StepFrame<'_>,
        passage: Option<&Passage>,
        quote: &str,
    ) -> Result<Related, String> {
        match self {
            Relate::Legacy => {
                let Some(passage) = passage else {
                    return Ok(Related::Unplaced);
                };
                let Some(t) = cx.library.text(&passage.doc) else {
                    return Ok(Related::Unplaced);
                };
                let Some(at) = locate(t.chars(), passage.window, quote) else {
                    return Ok(Related::Unquoted);
                };
                let (a, b) = t.whole_sentences(at);
                let context = cx.knobs.context;
                let shown = format!(
                    "{}>>>{}<<<{}",
                    t.slice((a.saturating_sub(context), a)),
                    t.slice((a, b)),
                    t.slice((b, b + context))
                );
                let title = title_of(cx.titles, &passage.doc);
                let mut values = frame.values("step").to_vec();
                values.extend([("title", title.as_str()), ("passage", shown.as_str())]);
                let raw = cx
                    .asker
                    .ask(
                        Self::STAGE,
                        Role::Reader,
                        "consult-relate",
                        fill(&PROMPTS.relate_one, &values),
                        tokens(cx.knobs.read_tokens),
                    )
                    .await?;
                Ok(Related::Read(FirstReading {
                    quote: at,
                    range: (a, b),
                    shown,
                    verdict: verdict(&raw),
                    raw,
                }))
            }
        }
    }
}

/// What a first reading says, in the host's terms. A stance the host does
/// not know is never read as one it knows.
pub fn verdict(raw: &Value) -> Verdict {
    let speaks = raw.get("speaks").and_then(Value::as_bool) == Some(true);
    let Some(related) = relation(str_of(raw, "relation")).filter(|_| speaks) else {
        return Verdict::Silent;
    };
    if stance(str_of(raw, "stance")).is_none() {
        tracing::info!(
            stance = str_of(raw, "stance"),
            "consult: a first reading's stance unknown; could not judge"
        );
        return Verdict::UnknownStance;
    }
    if pushes_back(related) {
        Verdict::PushesBack
    } else {
        Verdict::Backs
    }
}

// ---------------------------------------------------------------- Evidence

/// Evidence: the words a pushback points to, found verbatim.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Evidence {
    /// A reading's `limit` in its window of the stored text, its `limited`
    /// in the step, typography and white space aside, as a quotation is.
    Legacy,
}

/// Where a reading's evidence stands, each `None` when not given or not
/// found.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Pointed {
    /// The passage's words that push back, in the stored text.
    pub limit: Option<At>,
    /// The step's words they push back on, in the writer's document.
    pub limited: Option<At>,
}

impl Pointed {
    /// Both found.
    pub fn found(&self) -> bool {
        self.limit.is_some() && self.limited.is_some()
    }
}

impl Port for Evidence {
    const STAGE: &'static str = "evidence";
    fn adapter(self) -> &'static str {
        match self {
            Evidence::Legacy => "legacy",
        }
    }
    fn reads(self, _: &Knobs) -> Reads {
        match self {
            Evidence::Legacy => Reads {
                prompt: "",
                constants: evidence_reads(),
            },
        }
    }
}

impl Evidence {
    /// Where `reading`'s evidence stands: its `limit` in `window` of
    /// `text`, its `limited` in `step`.
    pub fn point(self, reading: &Value, text: Option<&Text>, window: At, step: &Step) -> Pointed {
        match self {
            Evidence::Legacy => {
                let limit = text.and_then(|t| locate(t.chars(), window, str_of(reading, "limit")));
                let chars: Vec<char> = step.text.chars().collect();
                let limited = locate(&chars, (0, chars.len()), str_of(reading, "limited"))
                    .map(|(a, b)| (step.at + a, step.at + b));
                Pointed { limit, limited }
            }
        }
    }

    /// Whether `reading` stands on its evidence: one that pushes back must
    /// point to both its words and the step's.
    pub fn stands(self, reading: &Value, text: Option<&Text>, window: At, step: &Step) -> bool {
        match relation(str_of(reading, "relation")) {
            Some(r) if pushes_back(r) => self.point(reading, text, window, step).found(),
            Some(_) | None => true,
        }
    }
}

// -------------------------------------------------------------------- Keep

/// A passage its first reading related, in terms the host knows, with its
/// evidence when it pushes back.
#[derive(Debug, Clone, PartialEq)]
pub struct RelatedPassage {
    /// Its number in the reader's listing, from 1.
    pub p: usize,
    pub doc: String,
    /// Its window, where a reading's `limit` must stand.
    pub window: At,
    pub range: At,
    pub shown: String,
    pub reading: Value,
}

/// Keep: which related passages take a second reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keep {
    /// Two groups, those that face the step and those that would be cited
    /// (supports, is the source), each by its first reading's strength
    /// (none read as 0), strongest first, ties in the order related; the
    /// first of each group kept.
    Legacy,
}

/// What the keep kept and cut.
#[derive(Debug, Default)]
pub struct Kept {
    /// Kept, the facing group first.
    pub kept: Vec<RelatedPassage>,
    /// Cut, the facing group first.
    pub cut: Vec<RelatedPassage>,
    /// Each passage's group and rank, in the order ranked.
    pub ranks: Vec<(usize, KeepTrace)>,
}

impl Port for Keep {
    const STAGE: &'static str = "keep";
    fn adapter(self) -> &'static str {
        match self {
            Keep::Legacy => "legacy",
        }
    }
    fn reads(self, k: &Knobs) -> Reads {
        match self {
            Keep::Legacy => Reads {
                prompt: "",
                constants: keep_reads(k),
            },
        }
    }
}

impl Keep {
    /// `related` kept, at most `face` facing and `cite` cited.
    pub fn run(self, related: Vec<RelatedPassage>, face: usize, cite: usize) -> Kept {
        match self {
            Keep::Legacy => {
                let (facing, cited): (Vec<_>, Vec<_>) = related.into_iter().partition(|r| {
                    !matches!(
                        relation(str_of(&r.reading, "relation")),
                        Some(Relation::Supports | Relation::IsSource)
                    )
                });
                let mut out = Kept::default();
                let mut kept_cited = Vec::new();
                for (name, mut group, keep) in [("facing", facing, face), ("cited", cited, cite)] {
                    group.sort_by_key(|r| {
                        std::cmp::Reverse(
                            r.reading
                                .get("strength")
                                .and_then(Value::as_u64)
                                .unwrap_or(0),
                        )
                    });
                    for (rank, r) in group.iter().enumerate() {
                        out.ranks.push((
                            r.p,
                            KeepTrace {
                                group: name.to_string(),
                                rank: rank as u32,
                                kept: rank < keep,
                            },
                        ));
                    }
                    let cut = group.split_off(keep.min(group.len()));
                    out.cut.extend(cut);
                    if name == "facing" {
                        out.kept.extend(group);
                    } else {
                        kept_cited = group;
                    }
                }
                out.kept.extend(kept_cited);
                out
            }
        }
    }
}

// ------------------------------------------------------------------ Second

/// Second: the independent second reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Second {
    /// The first reading's question asked again, of the passage as the
    /// first was shown it, on the second endpoint, blind to the first's
    /// answer: two models agreeing, not one repeating itself.
    Legacy,
}

impl Port for Second {
    const STAGE: &'static str = "second";
    fn adapter(self) -> &'static str {
        match self {
            Second::Legacy => "legacy",
        }
    }
    fn reads(self, k: &Knobs) -> Reads {
        match self {
            Second::Legacy => Reads {
                prompt: &PROMPTS.second,
                constants: second_reads(k),
            },
        }
    }
}

impl Second {
    /// The second reading of `shown`, from the work `title`, for `frame`.
    /// `Err` when its call failed, which is no disagreement.
    pub(super) async fn run(
        self,
        cx: &Cx<'_>,
        frame: &StepFrame<'_>,
        title: &str,
        shown: &str,
    ) -> Result<Value, String> {
        match self {
            Second::Legacy => {
                let mut values = frame.values("step").to_vec();
                values.extend([("title", title), ("passage", shown)]);
                cx.asker
                    .ask(
                        Self::STAGE,
                        Role::Second,
                        "consult-second",
                        fill(&PROMPTS.second, &values),
                        tokens(cx.knobs.check_tokens),
                    )
                    .await
            }
        }
    }
}

// ------------------------------------------------------------------- Agree

/// What the two readings made of a passage, together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The same relation and stance: shown.
    Agreed(Reading),
    /// Both in terms this port knows, not the same: withheld, and returned
    /// when asked.
    Disagreed { first: Reading, second: Reading },
    /// A relation or stance this port does not know, from either reading,
    /// or a second reading that did not speak: withheld, never returned.
    Withheld,
}

/// A reading's relation and stance, when it gave both in terms this port
/// knows.
pub fn reading_of(v: &Value) -> Option<Reading> {
    Some(Reading {
        relation: relation(str_of(v, "relation"))?,
        stance: stance(str_of(v, "stance"))?,
    })
}

/// The outcome of the first reading `first` and the second `second`. A
/// stance this port does not know is never read as the author's.
pub fn outcome(first: &Value, second: &Value) -> Outcome {
    let Some(first) = reading_of(first) else {
        return Outcome::Withheld;
    };
    if second.get("speaks").and_then(Value::as_bool) != Some(true) {
        return Outcome::Withheld;
    }
    match reading_of(second) {
        Some(second) if second == first => Outcome::Agreed(first),
        Some(second) => Outcome::Disagreed { first, second },
        None => Outcome::Withheld,
    }
}

/// Agree: L24, the two readings' agreement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Agree {
    /// The same relation and the same stance ([`outcome`]); a second
    /// reading that does not stand on its evidence is no reading to agree
    /// with.
    Legacy,
}

/// The agreement, and the second reading's relation and stance when it
/// spoke in known terms and stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Agreement {
    pub outcome: Outcome,
    pub taken: Option<Reading>,
}

impl Port for Agree {
    const STAGE: &'static str = "agree";
    fn adapter(self) -> &'static str {
        match self {
            Agree::Legacy => "legacy",
        }
    }
    fn reads(self, _: &Knobs) -> Reads {
        match self {
            Agree::Legacy => Reads {
                prompt: "",
                constants: agree_reads(),
            },
        }
    }
}

impl Agree {
    /// The first reading `first` and the second `second`, which stands on
    /// its evidence when `second_stands`.
    pub fn run(self, first: &Value, second: &Value, second_stands: bool) -> Agreement {
        match self {
            Agree::Legacy => {
                let outcome = if second_stands {
                    outcome(first, second)
                } else {
                    Outcome::Withheld
                };
                let speaks = second.get("speaks").and_then(Value::as_bool) == Some(true);
                let taken = if speaks && second_stands {
                    reading_of(second)
                } else {
                    None
                };
                Agreement { outcome, taken }
            }
        }
    }
}

// ------------------------------------------------------------------- Words

/// Words: the words shown, checked against the passage and the writer's
/// text, struck by deletion only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Words {
    /// The reader checks the first reading's `consider` and `why`
    /// statement by statement, the note's steps i-2..i+2 shown; only the
    /// pieces it keeps that stand verbatim in the words are kept
    /// ([`verbatim_pieces`]). A failed check keeps none.
    Legacy,
}

/// The words kept, and the check as the model gave it, when it ran and
/// was not `null`.
#[derive(Debug, Clone, PartialEq)]
pub struct Worded {
    pub consider: String,
    pub why: String,
    pub checked: Option<Value>,
}

impl Port for Words {
    const STAGE: &'static str = "words";
    fn adapter(self) -> &'static str {
        match self {
            Words::Legacy => "legacy",
        }
    }
    fn reads(self, k: &Knobs) -> Reads {
        match self {
            Words::Legacy => Reads {
                prompt: &PROMPTS.words,
                constants: words_reads(k),
            },
        }
    }
}

impl Words {
    /// The words `consider` and `why` of a reading of `shown`, from the
    /// work `title`, checked for step `i`.
    pub(super) async fn run(
        self,
        cx: &Cx<'_>,
        i: usize,
        title: &str,
        shown: &str,
        consider: &str,
        why: &str,
    ) -> Worded {
        match self {
            Words::Legacy => {
                let steps = cx.steps;
                let near = (i.saturating_sub(2)..(i + 3).min(steps.len()))
                    .map(|j| format!("[{j}] {}", steps[j].text))
                    .collect::<Vec<_>>()
                    .join("\n\n");
                let checked = cx
                    .asker
                    .ask(
                        Self::STAGE,
                        Role::Reader,
                        "consult-words",
                        fill(
                            &PROMPTS.words,
                            &[
                                ("block", &i.to_string()),
                                ("near", &near),
                                ("title", title),
                                ("passage", shown),
                                ("consider", consider),
                                ("why", why),
                            ],
                        ),
                        tokens(cx.knobs.check_tokens),
                    )
                    .await
                    .unwrap_or(Value::Null);
                Worded {
                    consider: verbatim_pieces(consider, checked.get("consider")),
                    why: verbatim_pieces(why, checked.get("why")),
                    checked: (!checked.is_null()).then_some(checked),
                }
            }
        }
    }
}

// -------------------------------------------------------------------- mark

/// How far a passage has got, and why it is not shown (`None`: shown).
pub type Marked = (Stage, Option<Why>);

/// Where a passage listed for the screen starts: read, and the screen said
/// no until it says otherwise.
pub const LISTED: Marked = (Stage::Read, Some(Why::ScreenSaidNo));
/// Where a passage beyond the cap stays.
pub const BEYOND: Marked = (Stage::OverCap, Some(Why::OverCap));

/// What a stage decided of a passage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// Its screen call failed.
    ScreenFailed,
    /// The screen said it speaks.
    Spoke,
    /// Its relate call failed.
    RelateFailed,
    /// Its quotation was not found.
    Unquoted,
    /// It pushed back without its evidence.
    Unevidenced,
    /// Its stance is one the host does not know.
    UnknownStance,
    /// Related in known terms, with its evidence.
    Related,
    /// Cut by the keep.
    Cut,
    /// Its second reading's call failed.
    SecondFailed,
    /// Withheld after its second reading.
    Withheld,
    /// Shown.
    Shown,
}

/// A passage at `at` after `mark`: the stage the furthest it has got (the
/// trace is a high-water mark), and why it is not shown the latest stage
/// that decided it.
pub fn mark((stage, why): Marked, mark: Mark) -> Marked {
    let (reached, why) = match mark {
        Mark::ScreenFailed => (None, Some(Why::ScreenFailed)),
        Mark::Spoke => (Some(Stage::Spoke), Some(Why::NoRelation)),
        Mark::RelateFailed => (None, Some(Why::RelateFailed)),
        Mark::Unquoted => (Some(Stage::Unquoted), Some(Why::Unquoted)),
        Mark::Unevidenced => (Some(Stage::Unevidenced), Some(Why::Unevidenced)),
        Mark::UnknownStance => (Some(Stage::UnknownStance), Some(Why::UnknownStance)),
        Mark::Related => return (stage.max(Stage::Related), why),
        Mark::Cut => (Some(Stage::Cut), Some(Why::Cut)),
        Mark::SecondFailed => (None, Some(Why::SecondFailed)),
        Mark::Withheld => (Some(Stage::Withheld), Some(Why::SecondDisagreed)),
        Mark::Shown => (Some(Stage::Shown), None),
    };
    (reached.map_or(stage, |r| stage.max(r)), why)
}

#[cfg(test)]
#[path = "consult_stages_tests.rs"]
mod tests;
