// SPDX-License-Identifier: AGPL-3.0-or-later
//! `consult` (zoracite order c7-interlocutor, I2): the librarian. A stretch
//! of a writer's document is read as an argument, and the writer's library
//! is asked what it holds for the question each step works on. The harness
//! is zoracite's `explorations/vault-heldout/harness.py` (variant `h2d`,
//! with the second reading that names its step), its prompts verbatim in
//! `data/consult_prompts.json` but the screen's, which asks whether a
//! passage bears on what the step says (zoracite c11-fundamentals, F5),
//! and the order of the readings' relation questions, which ask after a
//! limit before the source and after backing last (zoracite L27: a
//! relation never says a passage backs more than it does);
//! corpus-engine-core's own.
//!
//! - A cheap model maps each section's steps (the question each works on)
//!   and writes search queries for them.
//! - Per step, the sentence search is asked those queries and then the
//!   step's own sentences. Its hits, taken in turns by rank across the
//!   queries and widened to their paragraphs, are screened by the reader,
//!   [`SCREEN`] to a call: whether each bears on what the step says,
//!   leaning to pass, what it says, and its words.
//! - Code finds each quotation in its passage, typography aside, and cuts
//!   it on whole sentences; one it cannot find is dropped and counted.
//! - Each passage that spoke is related on its own, with the book around
//!   it, by questions asked in order. At most [`KEEP_CITE`] that would be
//!   cited and [`KEEP_FACE`] that face the step are kept, or what the
//!   client asked.
//! - An independent second reading, on the other endpoint, told the step
//!   and not the first reading's answer, gives its own relation and
//!   stance. Only an agreement is shown; anything else is withheld and
//!   counted ([`outcome`]). When the client asks, a disagreement both
//!   readings gave in terms this port knows is returned too, with the
//!   second reading, its words checked as an agreement's are.
//! - The words shown are checked statement by statement against the
//!   passage and the writer's text, and struck by deletion only: a kept
//!   piece that is not verbatim is refused.
//!
//! No step names a model: [`Models`] holds two endpoints, and which model
//! answers is the host's configuration (or, later, isaura's choice).

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

use futures::stream::{self, StreamExt};
use oicp_client::zai::Zai;
use oicp_types::consult::{
    Facts, PassageTrace, Provenance, Range, Reading, ReadingTrace, Relation, ScreenTrace,
    StageUsage, Stance, StepAnnotation, Usage, WordsTrace,
};
use serde::Deserialize;
use serde_json::{json, Value};
use unicode_normalization::UnicodeNormalization;

use crate::falsify::{generated, Library};

/// The same-point stage, and the relation derived from it.
#[path = "consult_align.rs"]
pub mod align;
/// The bench: swap, cold, oracle and the ledger, never a product host's.
#[cfg(feature = "bench")]
#[path = "consult_bench.rs"]
pub mod bench;
/// The passage reading: what a passage asserts, once per library.
#[path = "consult_extract.rs"]
pub mod extract;
/// The facts profile: every stage a port, facts on every consideration.
#[path = "consult_facts.rs"]
pub mod facts;
/// The composition root: the profile, its adapters and the knobs, the
/// host's.
#[path = "consult_host.rs"]
pub mod host;
/// consult as a stage graph: its ports, their adapters, and its profiles.
#[path = "consult_stages.rs"]
pub mod stages;

use host::{tokens, Graph, Host, Knobs};
#[cfg(test)]
use stages::outcome;
use stages::{
    mark, reading_of, Agreement, Cx, Mark, Marked, Outcome, Passage, Pointed, Ports, Related,
    RelatedPassage, Retrieved, Screened, StepFrame, Verdict, BEYOND, LISTED,
};

/// Sentence hits per query.
pub const TOP: usize = 16;
/// Passages a step's reader is shown. A step read through 8 saw a sixth of
/// what a frontier model with the same search reads for a paragraph
/// (zoracite c8-claim's pilot: about 50 in 9 searches), and a paragraph is
/// usually one step. Read through 16, the cap was what bound: of the
/// passages that bear on a step, the search found a third and the reader
/// read a quarter (zoracite c11-fundamentals, F2). On the judged pool, the
/// step's sentences as queries too, 16 hits each, taken in turns and read
/// through 48, lifted what was read 0.26 to 0.55 (dev) and 0.35 to 0.67
/// (dev2), the yield per passage read still about 0.40.
pub const PER_STEP: usize = 48;
/// Passages one screen call lists. Re-screening 8df3c3f's traced reads
/// against an Opus judge (zoracite c11-fundamentals, F5), asking whether a
/// passage bears on what the step says, leaning to pass, 8 to a call,
/// passed 0.79 (dev) and 0.45 (dev2) of the bearing passages read, where
/// the step's question at 16 to a call passed 0.48 and 0.21; precision
/// 0.72 to 0.69 and 0.80 to 0.68.
pub const SCREEN: usize = 8;
/// Words a step's own sentence needs to be searched as a query.
pub const SENTENCE_WORDS: usize = 6;
/// Considerations a step keeps for the second reading, strongest first, in
/// two groups: those that would be cited (supports, is the source) and those
/// that face the step. A second reading agrees on a facing one far less often
/// (zoracite c9-preference, 10 paragraphs: 2 of 14 against 12 of 20), and one
/// list kept by strength alone cut 28 facing candidates unread, so the facing
/// group is read wider.
pub const KEEP_CITE: usize = 2;
pub const KEEP_FACE: usize = 4;
/// A passage is its hit's paragraph, cut on whole sentences when longer.
pub const WINDOW_CAP: usize = 1400;
/// Code points of the book either side of a passage the second reading
/// and the words check see.
pub const CONTEXT: usize = 700;
/// Steps read at once, unless the host configures another number.
pub const IN_FLIGHT: usize = 8;
/// Asks of a legacy reading before a reply holding no JSON is given up.
const TRIES: usize = 3;
const MAP_TOKENS: u32 = 8000;
const QUERY_TOKENS: u32 = 4000;
const READ_TOKENS: u32 = 6000;
const CHECK_TOKENS: u32 = 8000;
/// The relations a reading is read as ([`relation`]).
const RELATIONS: usize = 5;

#[derive(Deserialize)]
struct Prompts {
    map: String,
    queries: String,
    screen: String,
    relate_one: String,
    second: String,
    words: String,
}

/// The readings' prompts, the bytes the crate loads.
pub const PROMPTS_JSON: &str = include_str!("../data/consult_prompts.json");

static PROMPTS: LazyLock<Prompts> = LazyLock::new(|| {
    serde_json::from_str(PROMPTS_JSON)
        .expect("data/consult_prompts.json is the librarian's prompts")
});

/// Context either side of a sentence hit the search gives (verify's
/// default).
pub const HIT_CONTEXT: usize = 64;

/// Every constant what consult searches, reads, asks or keeps depends on,
/// by name: with the prompts, what the consulter's `rev` covers
/// ([`revision`]). A new constant that changes what is read or kept must
/// join this list. [`IN_FLIGHT`] is not here: how many steps run at once
/// changes no call.
pub const READING: &[(&str, usize)] = &[
    ("TOP", TOP),
    ("PER_STEP", PER_STEP),
    ("SCREEN", SCREEN),
    ("SENTENCE_WORDS", SENTENCE_WORDS),
    ("WINDOW_CAP", WINDOW_CAP),
    ("CONTEXT", CONTEXT),
    ("KEEP_FACE", KEEP_FACE),
    ("KEEP_CITE", KEEP_CITE),
    ("HIT_CONTEXT", HIT_CONTEXT),
    ("TRIES", TRIES),
    ("MAP_TOKENS", MAP_TOKENS as usize),
    ("QUERY_TOKENS", QUERY_TOKENS as usize),
    ("READ_TOKENS", READ_TOKENS as usize),
    ("CHECK_TOKENS", CHECK_TOKENS as usize),
    // The relations a reading is read as: tests_edge folded into nuances
    // (zoracite c11) changes the replies with the prompts unchanged.
    ("RELATIONS", RELATIONS),
];

/// What the replies depend on beyond the models: the first 12 hex of the
/// sha256 of `prompts`, then each of `constants` as a line `name=value`.
pub fn revision(prompts: &[u8], constants: &[(&str, usize)]) -> String {
    let mut bytes = prompts.to_vec();
    for (name, value) in constants {
        bytes.extend(format!("\n{name}={value}").bytes());
    }
    let mut hex = kernel_types::Sha256Hash::of(&bytes).to_hex();
    hex.truncate(12);
    hex
}

/// The endpoints: the cheap one maps and writes queries, the reader screens,
/// relates and checks the words, and the second reading gets its own endpoint
/// when the host configures one (the cheap one otherwise).
pub struct Models<'a> {
    pub cheap: &'a Zai,
    pub reader: &'a Zai,
    pub second: &'a Zai,
    /// Steps read at once.
    pub in_flight: usize,
}

/// Which endpoint answers a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Role {
    Cheap,
    Reader,
    Second,
}

/// One step of the writer's stretch: a paragraph, or a list item apart.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    /// Where it stands in the document, in code points.
    pub range: (usize, usize),
    /// The heading over it.
    pub heading: String,
    /// Its text, white space either end left out.
    pub text: String,
    /// Where `text` begins in the document, in code points.
    pub at: usize,
}

/// A consideration as the harness found it, on its document's stored text.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    /// The step's index in the steps read.
    pub step: usize,
    pub doc: String,
    pub range: (usize, usize),
    /// The relation; under the facts profile, S7's, none where the facts
    /// define none.
    pub relation: Option<Relation>,
    /// The stance; under the facts profile, the voice's, none for
    /// paratext.
    pub stance: Option<Stance>,
    pub party: String,
    pub consider: String,
    pub why: String,
    /// The first reading's strength, when it gave one.
    pub strength: Option<u8>,
    /// The second reading, on a disagreement only.
    pub second: Option<Reading>,
    /// The facts its readings found; the facts profile's only.
    pub facts: Option<Facts>,
    /// The facts the second reading found, on a disagreement only.
    pub second_facts: Option<Facts>,
    /// One entry per stage it reached; the facts profile's only.
    pub provenance: Vec<Provenance>,
    /// What the bench's held stage read beside it, where one was held.
    pub held: Option<facts::Held>,
}

/// What a consult found, and what it cost.
#[derive(Debug, Default)]
pub struct Consulted {
    pub found: Vec<Found>,
    /// Withheld, the second reading reading otherwise; asked for only.
    pub disagreed: Vec<Found>,
    pub withheld: u64,
    pub unquoted: u64,
    /// First readings that pushed back without their evidence found.
    pub unevidenced: u64,
    /// First readings whose stance this port does not know.
    pub unknown_stance: u64,
    /// The steps, by index, a failed call left unread in full, and why.
    pub unread: Vec<(usize, String)>,
    pub usage: Usage,
    /// Every step, in order, with what its reader saw; asked for only.
    pub trace: Vec<StepRead>,
    /// What each stage's calls cost, in graph order, every stage the
    /// graph names among them.
    pub stages: Vec<StageUsage>,
    /// What every stage's calls cost, the bench's stages among them, by
    /// stage name.
    pub costs: BTreeMap<&'static str, Cost>,
}

/// One step as its reader read it: the queries searched and each passage
/// its hits gave, with how far it got.
#[derive(Debug, Default)]
pub struct StepRead {
    /// The step's index in the steps read.
    pub step: usize,
    /// The heading over it.
    pub heading: String,
    /// The section's thesis.
    pub thesis: String,
    /// What the map made of it.
    pub kind: String,
    /// What the map made of its question, claim, qualifiers and names.
    pub annotation: Option<StepAnnotation>,
    /// The note around it before.
    pub before: String,
    /// The note around it after.
    pub after: String,
    pub queries: Vec<String>,
    pub passages: Vec<PassageTrace>,
}

/// What the client asked beyond its stretch.
#[derive(Debug, Clone, Copy)]
pub struct Asked {
    /// Considerations a step keeps that face it.
    pub keep_face: usize,
    /// Considerations a step keeps that would be cited.
    pub keep_cite: usize,
    /// Return the disagreements.
    pub disagreed: bool,
    /// Return what each step's reader saw.
    pub trace: bool,
    /// The client reads `consult:facts`: the facts profile returns it every
    /// item its facts were found for.
    pub facts: bool,
}

impl Default for Asked {
    fn default() -> Self {
        Asked {
            keep_face: KEEP_FACE,
            keep_cite: KEEP_CITE,
            disagreed: false,
            trace: false,
            facts: false,
        }
    }
}

fn is_item(line: &str) -> bool {
    let t = line.trim_start();
    if t.starts_with("- ") || t.starts_with("* ") {
        return true;
    }
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    digits > 0 && t[digits..].starts_with(". ")
}

/// The document cut into steps (`librarian.py`'s `blocks`): each
/// paragraph, and each list item apart, with the heading over it. Only the
/// steps overlapping `stretch` are kept.
pub fn steps(text: &str, stretch: (usize, usize)) -> Vec<Step> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut heading = String::new();
    let (mut start, mut open) = (0usize, false);
    let push = |a: usize, b: usize, heading: &str, out: &mut Vec<Step>| {
        let t: String = chars[a..b].iter().collect();
        let lead = chars[a..b].iter().take_while(|c| c.is_whitespace()).count();
        let t = t.trim();
        if !t.is_empty() && a < stretch.1 && stretch.0 < b {
            out.push(Step {
                range: (a, b),
                heading: heading.to_string(),
                text: t.to_string(),
                at: a + lead,
            });
        }
    };
    let mut at = 0usize;
    for line in text.split('\n') {
        let n = line.chars().count();
        if line.starts_with('#') {
            if open {
                push(start, at.saturating_sub(1), &heading, &mut out);
            }
            heading = line.trim_start_matches('#').trim().to_string();
            open = false;
        } else if line.trim().is_empty() {
            if open {
                push(start, at.saturating_sub(1), &heading, &mut out);
            }
            open = false;
        } else if is_item(line) && open {
            push(start, at.saturating_sub(1), &heading, &mut out);
            start = at;
        } else if !open {
            start = at;
            open = true;
        }
        at += n + 1;
    }
    if open {
        push(start, chars.len(), &heading, &mut out);
    }
    out
}

/// What a call, or a stage's calls, cost.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Cost {
    pub calls: u64,
    /// Of those, the calls an endpoint answered now (not its store).
    pub fresh: u64,
    pub tokens_in: u64,
    pub tokens_out: u64,
    /// Seconds, as recorded with each answer.
    pub latency_s: f64,
}

impl Cost {
    fn add(&mut self, other: Cost) {
        self.calls += other.calls;
        self.fresh += other.fresh;
        self.tokens_in += other.tokens_in;
        self.tokens_out += other.tokens_out;
        self.latency_s += other.latency_s;
    }
}

/// The one Reader port (zoracite c12-stages-skeleton; its
/// `spec/CONSULT.md` §2): every model call of every profile is asked
/// through it, naming its stage. It holds the middleware, and only it
/// does:
/// - the answer store and replay, the endpoints' ([`Zai`]): a call is keyed
///   by its request body alone, so the attempt number never enters the
///   key; an endpoint's own retries (a rate limit, a transport failure) are
///   below it;
/// - the budget ([`Knobs::budget_calls`]): a call past it fails, by name;
/// - cost and latency, summed per stage ([`Asker::stages`]) and in all;
/// - a reply holding no JSON: a legacy reading asks again
///   ([`Asker::ask`], its frozen identity); a facts reading asks once and
///   reads it as a value ([`Asker::read`]);
/// - a reading cached by its content ([`Asker::read`]): the same request of
///   the same endpoint for the same stage in one consult is asked once,
///   whoever asks it and however many ask it together (a single flight),
///   and counted once in its stage's cost. Every item that rests on it
///   names what it cost in its provenance, whichever item asked first, so
///   the same events give the same provenance (rc1-bench's defect: the
///   reading was charged to whichever asker came first, and that moved
///   between runs);
/// - the bench's cold endpoints: a call for a bench stage
///   ([`facts::BENCH_STAGES`]) goes to [`Asker::cold`] when it is set, so a
///   stage's noise floor is read off stores that hold nothing.
struct Asker<'a> {
    models: &'a Models<'a>,
    cold: Option<&'a Models<'a>>,
    knobs: Knobs,
    calls: AtomicU64,
    tokens_in: AtomicU64,
    tokens_out: AtomicU64,
    stages: Mutex<BTreeMap<&'static str, Cost>>,
    read: Mutex<HashMap<Request, Arc<tokio::sync::OnceCell<Got>>>>,
    /// The dry run's plan: every request a replaying store refused.
    plan: Option<&'a Plan>,
}

/// What a facts reading gave, once asked: its JSON (none when its reply
/// held none), and what its call cost.
type Got = (Option<Value>, Cost);

/// A facts reading's request, as the Reader keeps what it answered: the
/// endpoint, the stage, how it was asked, and the prompt.
type Request = (Role, &'static str, Asking, String);

/// How a facts reading is asked: with thinking or without, and its reply
/// budget. Both are its adapter's identity (`spec/CONSULT.md` §2), named in
/// its rev.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Asking {
    pub think: bool,
    pub max_tokens: u32,
}

impl Asking {
    /// As the measured readings were asked (zoracite `compiled.py` `ask`):
    /// thinking enabled, at temperature 0, 16000 reply tokens.
    pub const MEASURED: Asking = Asking {
        think: true,
        max_tokens: 16000,
    };

    /// Its constants for a rev.
    pub fn reads(self) -> [(&'static str, usize); 2] {
        [
            ("THINKING", usize::from(self.think)),
            ("MAX_TOKENS", self.max_tokens as usize),
        ]
    }
}

/// The JSON a reply holds as the measured readings read it: from the
/// content's first `{` to its last `}`, parsed.
pub fn braces(content: &str) -> Option<Value> {
    let (a, b) = (content.find('{')?, content.rfind('}')?);
    (a < b)
        .then(|| serde_json::from_str(&content[a..=b]).ok())
        .flatten()
}

/// A dry run's plan (`CEEK_CONSULT_PLAN`): every request a replaying store
/// refused, one JSON line each (its stage, phase, model, thinking, reply
/// budget, store key and prompt), so what a run would ask, and what it
/// would cost, is known before any call. The prompts carry the writer's
/// text and the library's: the plan is kept where they are.
pub struct Plan {
    out: Mutex<std::fs::File>,
}

impl Plan {
    /// A plan appended to `path`.
    pub fn at(path: &std::path::Path) -> Result<Plan, String> {
        let out = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .map_err(|e| format!("the plan {}: {e}", path.display()))?;
        Ok(Plan {
            out: Mutex::new(out),
        })
    }

    /// `line` appended. A plan that cannot be written is said, never
    /// silent: the run it plans is a dry run, and its count would be short.
    fn record(&self, line: &Value) {
        use std::io::Write;
        let mut out = self.out.lock().expect("the plan is never poisoned");
        if let Err(e) = writeln!(out, "{line}") {
            tracing::warn!(error = %e, "consult: a planned request could not be written");
        }
    }
}

impl<'a> Asker<'a> {
    fn new(models: &'a Models<'a>, knobs: Knobs) -> Self {
        Asker {
            models,
            cold: None,
            knobs,
            calls: AtomicU64::new(0),
            tokens_in: AtomicU64::new(0),
            tokens_out: AtomicU64::new(0),
            stages: Mutex::new(BTreeMap::new()),
            read: Mutex::new(HashMap::new()),
            plan: None,
        }
    }

    /// One request of `role`'s endpoint for `stage`, asked as `asking`
    /// says, its cost counted in all and for the stage. `Err` when the call
    /// failed or the budget is spent; a request a replaying store holds no
    /// answer for is written to the plan, when there is one ([`Plan`]).
    async fn once(
        &self,
        stage: &'static str,
        role: Role,
        phase: &str,
        asked: &str,
        asking: Asking,
    ) -> Result<(String, Cost), String> {
        let max_tokens = asking.max_tokens;
        if let Some(cap) = self.knobs.budget_calls {
            if self.calls.load(Ordering::Relaxed) >= cap {
                return Err(format!(
                    "the {phase} call failed: the consult's budget of {cap} calls is spent"
                ));
            }
        }
        let models = match self.cold {
            Some(cold) if facts::BENCH_STAGES.contains(&stage) => cold,
            Some(_) | None => self.models,
        };
        let (zai, slot) = match role {
            Role::Cheap => (models.cheap, crate::served::CONSULT_CHEAP),
            Role::Reader => (models.reader, crate::served::CONSULT_READER),
            Role::Second => (models.second, crate::served::CONSULT_SECOND),
        };
        crate::served::called(slot);
        let reply = match zai
            .generate(phase, "", asked, asking.think, max_tokens)
            .await
        {
            Ok(reply) => reply,
            Err(why) => {
                if let Some(plan) = self.plan.filter(|_| zai.replays()) {
                    plan.record(&json!({
                        "stage": stage,
                        "phase": phase,
                        "model": zai.model(),
                        "think": asking.think,
                        "max_tokens": max_tokens,
                        "key": zai.key_for("", asked, asking.think, max_tokens),
                        "prompt": asked,
                    }));
                }
                return Err(format!("the {phase} call failed: {why}"));
            }
        };
        let cost = Cost {
            calls: 1,
            fresh: u64::from(reply.fresh),
            tokens_in: reply.tokens_in.unwrap_or(0),
            tokens_out: reply.tokens_out.unwrap_or(0),
            latency_s: reply.latency_s,
        };
        self.calls.fetch_add(1, Ordering::Relaxed);
        self.tokens_in.fetch_add(cost.tokens_in, Ordering::Relaxed);
        self.tokens_out
            .fetch_add(cost.tokens_out, Ordering::Relaxed);
        self.stages
            .lock()
            .expect("the stage costs are never poisoned")
            .entry(stage)
            .or_default()
            .add(cost);
        Ok((reply.content, cost))
    }

    /// A legacy reading: up to [`Knobs::tries`] asks, as the harness asked:
    /// a reply holding no JSON is asked again with the prompt one newline
    /// longer, so the store never hands back the reply that failed. The
    /// newlines are the legacy adapters' recorded identity, and stay theirs.
    async fn ask(
        &self,
        stage: &'static str,
        role: Role,
        phase: &str,
        prompt: String,
        max_tokens: u32,
    ) -> Result<Value, String> {
        let tries = self.knobs.tries;
        let asking = Asking {
            think: false,
            max_tokens,
        };
        for k in 0..tries {
            let asked = format!("{prompt}{}", "\n".repeat(k));
            let (content, _) = self.once(stage, role, phase, &asked, asking).await?;
            if let Some(v) = generated(&content) {
                return Ok(v);
            }
        }
        Err(format!("the {phase} reply held no JSON in {tries} asks"))
    }

    /// A facts reading: one ask, its prompt as given and its thinking and
    /// reply budget as `asking` says, and what it cost. The same request of
    /// the same endpoint for the same stage is asked once in a consult:
    /// an asker that comes while it is in flight waits for it, and one that
    /// comes after is answered from what it gave; each is given its cost,
    /// counted in the stage's once ([`Asker`]). Its reply is read as the
    /// measured readings were (zoracite `compiled.py` `ask`): the JSON
    /// between the content's first `{` and its last `}` ([`braces`]); the
    /// reasoning a thinking model gives apart is never read, nor stored. A
    /// reply holding no JSON so is [`extract::Unread::Unparseable`], a
    /// value: asked again under the same key it could only be answered the
    /// same. Its cost is the call's whether or not the reply could be read.
    /// A failed call is kept by no one: the next asker asks again.
    async fn read(
        &self,
        stage: &'static str,
        role: Role,
        phase: &str,
        prompt: String,
        asking: Asking,
    ) -> (Result<Value, extract::Unread>, Cost) {
        let key = (role, stage, asking, prompt);
        let cell = self
            .read
            .lock()
            .expect("the readings are never poisoned")
            .entry(key.clone())
            .or_default()
            .clone();
        let got = cell
            .get_or_try_init(|| async {
                let (content, cost) = self.once(stage, role, phase, &key.3, asking).await?;
                Ok::<Got, String>((braces(&content), cost))
            })
            .await;
        match got {
            Ok((Some(v), cost)) => (Ok(v.clone()), *cost),
            Ok((None, cost)) => (Err(extract::Unread::Unparseable), *cost),
            Err(why) => (Err(extract::Unread::Failed(why)), Cost::default()),
        }
    }

    /// Every stage of `revs`, in their order, with what its calls cost.
    fn stage_usage(&self, revs: &[stages::StageRev]) -> Vec<StageUsage> {
        let costs = self
            .stages
            .lock()
            .expect("the stage costs are never poisoned");
        revs.iter()
            .map(|r| {
                let c = costs.get(r.stage).copied().unwrap_or_default();
                StageUsage {
                    stage: r.stage.to_string(),
                    calls: c.calls,
                    tokens_in: c.tokens_in,
                    tokens_out: c.tokens_out,
                    latency_s: (c.latency_s * 100.0).round() / 100.0,
                }
            })
            .collect()
    }

    fn usage(&self) -> Usage {
        Usage {
            calls: self.calls.load(Ordering::Relaxed),
            tokens_in: self.tokens_in.load(Ordering::Relaxed),
            tokens_out: self.tokens_out.load(Ordering::Relaxed),
        }
    }
}

fn fill(template: &str, values: &[(&str, &str)]) -> String {
    values.iter().fold(template.to_string(), |t, (k, v)| {
        t.replace(&format!("<<{k}>>"), v)
    })
}

fn relation(s: &str) -> Option<Relation> {
    Some(match s {
        "supports" => Relation::Supports,
        "nuances" | "tests_edge" => Relation::Nuances,
        "answers_otherwise" => Relation::AnswersOtherwise,
        "is_source" => Relation::IsSource,
        "contradicts" => Relation::Contradicts,
        _ => return None,
    })
}

fn stance(s: &str) -> Option<Stance> {
    Some(match s {
        "author" => Stance::Author,
        "reported" => Stance::Reported,
        "rebutted" => Stance::Rebutted,
        "character" => Stance::Character,
        _ => return None,
    })
}

fn str_of<'v>(v: &'v Value, k: &str) -> &'v str {
    v.get(k).and_then(Value::as_str).unwrap_or_default()
}

/// The strings of a JSON array, in order; none when absent.
fn string_list(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect()
}

/// What the map made of a step, for the trace.
fn annotation_trace(v: &Value) -> StepAnnotation {
    StepAnnotation {
        question: str_of(v, "question").to_string(),
        claim: str_of(v, "claim").to_string(),
        qualifiers: string_list(v.get("qualifiers")),
        names: string_list(v.get("names")),
    }
}

/// The screen's decision, for the trace.
fn screen_trace(v: &Value) -> ScreenTrace {
    ScreenTrace {
        speaks: v.get("speaks").and_then(Value::as_bool).unwrap_or(false),
        says: str_of(v, "says").to_string(),
        quote: str_of(v, "quote").to_string(),
    }
}

/// One reading as the model gave it, for the trace.
fn reading_trace(v: &Value) -> ReadingTrace {
    ReadingTrace {
        speaks: v.get("speaks").and_then(Value::as_bool),
        relation: str_of(v, "relation").to_string(),
        stance: str_of(v, "stance").to_string(),
        party: str_of(v, "party").to_string(),
        limit: str_of(v, "limit").to_string(),
        limited: str_of(v, "limited").to_string(),
        consider: str_of(v, "consider").to_string(),
        why: str_of(v, "why").to_string(),
        strength: strength(v),
    }
}

/// The words check's result, for the trace.
fn words_trace(v: &Value) -> WordsTrace {
    WordsTrace {
        consider: string_list(v.get("consider")),
        why: string_list(v.get("why")),
        struck: v.get("struck").and_then(Value::as_u64).unwrap_or(0),
    }
}

/// One character as `falsify::plain` reads it: NFKC, typographic quotes
/// and dashes plain, a Gutenberg underscore dropped, lower case; white
/// space as one space.
fn plain_char(c: char, out: &mut Vec<char>) {
    if c.is_whitespace() {
        out.push(' ');
        return;
    }
    for d in c.to_string().nfkc() {
        match d {
            '\u{2018}' | '\u{2019}' => out.push('\''),
            '\u{201c}' | '\u{201d}' => out.push('"'),
            '\u{2014}' | '\u{2013}' => out.push('-'),
            '_' => {}
            d => out.extend(d.to_lowercase()),
        }
    }
}

/// Where `quote` stands in `chars[a..b]`, typography and white space
/// aside, as code points of the whole text.
pub fn locate(chars: &[char], (a, b): (usize, usize), quote: &str) -> Option<(usize, usize)> {
    let (mut flat, mut at) = (Vec::new(), Vec::new());
    for (i, &c) in chars[a..b.min(chars.len())].iter().enumerate() {
        let before = flat.len();
        plain_char(c, &mut flat);
        at.extend(std::iter::repeat_n(a + i, flat.len() - before));
    }
    let (mut flat2, mut at2) = (Vec::new(), Vec::new());
    for (k, &c) in flat.iter().enumerate() {
        if c == ' ' && flat2.last() == Some(&' ') {
            continue;
        }
        flat2.push(c);
        at2.push(at[k]);
    }
    let mut q = Vec::new();
    for c in quote.trim().chars() {
        plain_char(c, &mut q);
    }
    q.dedup_by(|x, y| *x == ' ' && *y == ' ');
    let s = q.iter().position(|&c| c != ' ')?;
    let e = q.iter().rposition(|&c| c != ' ')? + 1;
    let q = &q[s..e];
    if q.is_empty() || q.len() > flat2.len() {
        return None;
    }
    let k = flat2.windows(q.len()).position(|w| w == q)?;
    Some((at2[k], at2[k + q.len() - 1] + 1))
}

/// Pieces kept from `said` that stand in it verbatim, white space aside.
fn verbatim_pieces(said: &str, kept: Option<&Value>) -> String {
    let squash = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let whole = squash(said);
    kept.and_then(Value::as_array)
        .map(|pieces| {
            pieces
                .iter()
                .filter_map(Value::as_str)
                .map(squash)
                .filter(|p| !p.is_empty() && whole.contains(p.as_str()))
                .collect::<Vec<_>>()
                .join(" ")
        })
        .unwrap_or_default()
}

/// The consult: `steps` of the document read against `library`, through
/// the graph and at the knobs `host` composes. `catalogue` names the
/// library's works, one line each; `titles` names a stored text by its
/// hash.
pub async fn consult(
    host: &Host,
    models: &Models<'_>,
    library: &dyn Library,
    catalogue: &str,
    titles: &HashMap<String, String>,
    steps: &[Step],
    asked: Asked,
) -> Result<Consulted, String> {
    let hooks = Hooks::default();
    consult_with(
        host, models, &hooks, library, catalogue, titles, steps, asked,
    )
    .await
}

/// What the bench sets on a consult, and a product host never does: a
/// stage held ([`facts::Swap`]: its other adapter read beside it on the
/// same inputs, its output feeding nothing), and the cold endpoints that
/// bench stage's calls go to.
#[derive(Default)]
pub(crate) struct Hooks<'a> {
    pub(crate) hold: Option<facts::Swap>,
    pub(crate) cold: Option<&'a Models<'a>>,
    /// A dry run's plan: requests a replaying store refused are written to
    /// it, and S4 is read even where S3 could not be, so its requests are
    /// planned too.
    pub(crate) plan: Option<&'a Plan>,
}

/// [`consult`], with the bench's `hooks`.
#[allow(
    clippy::too_many_arguments,
    reason = "consult's arguments and the bench's hooks"
)]
pub(crate) async fn consult_with(
    host: &Host,
    models: &Models<'_>,
    hooks: &Hooks<'_>,
    library: &dyn Library,
    catalogue: &str,
    titles: &HashMap<String, String>,
    steps: &[Step],
    asked: Asked,
) -> Result<Consulted, String> {
    let knobs = &host.knobs;
    let mut asker = Asker::new(models, knobs.clone());
    asker.cold = hooks.cold;
    asker.plan = hooks.plan;
    let mut sections: Vec<(String, Vec<usize>)> = Vec::new();
    for (i, s) in steps.iter().enumerate() {
        match sections.last_mut() {
            Some((h, v)) if *h == s.heading => v.push(i),
            _ => sections.push((s.heading.clone(), vec![i])),
        }
    }

    // The map and the queries, a section at a time, on the cheap model. A
    // section whose call failed leaves its steps unread in full.
    let mut failed = Failed::default();
    let mapped: Vec<Value> = stream::iter(sections.iter().cloned())
        .map(|(_, members)| {
            let blocks = members
                .iter()
                .map(|&i| format!("[{i}] ({}) {}", steps[i].heading, steps[i].text))
                .collect::<Vec<_>>()
                .join("\n\n");
            asker.ask(
                "map",
                Role::Cheap,
                "consult-map",
                fill(&PROMPTS.map, &[("blocks", &blocks)]),
                tokens(knobs.map_tokens),
            )
        })
        .buffered(models.in_flight)
        .collect::<Vec<_>>()
        .await
        .into_iter()
        .zip(&sections)
        .map(|(r, (_, members))| r.unwrap_or_else(|why| failed.mark(members, why)))
        .collect();
    let thesis: String = mapped
        .iter()
        .take(2)
        .map(|m| str_of(m, "thesis"))
        .collect::<Vec<_>>()
        .join(" ");
    let mut ann: HashMap<usize, Value> = HashMap::new();
    for m in &mapped {
        for b in m
            .get("blocks")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(id) = b.get("id").and_then(Value::as_u64) {
                ann.insert(id as usize, b.clone());
            }
        }
    }
    let annotated = |i: usize| -> String {
        let a = ann.get(&i).cloned().unwrap_or(Value::Null);
        format!(
            "[{i}] {}\n   (question: {}; claim: {}; qualifiers: {})",
            steps[i].text,
            str_of(&a, "question"),
            str_of(&a, "claim"),
            a.get("qualifiers")
                .map(Value::to_string)
                .unwrap_or_else(|| "[]".into())
        )
    };
    let queried: Vec<Value> = stream::iter(sections.iter().cloned())
        .map(|(heading, members)| {
            let section = members
                .iter()
                .map(|&i| annotated(i))
                .collect::<Vec<_>>()
                .join("\n\n");
            let prompt = fill(
                &PROMPTS.queries,
                &[
                    ("catalogue", catalogue),
                    ("thesis", &thesis),
                    ("heading", &heading),
                    ("section", &section),
                ],
            );
            asker.ask(
                "queries",
                Role::Cheap,
                "consult-queries",
                prompt,
                tokens(knobs.query_tokens),
            )
        })
        .buffered(models.in_flight)
        .collect::<Vec<_>>()
        .await
        .into_iter()
        .zip(&sections)
        .map(|(r, (_, members))| r.unwrap_or_else(|why| failed.mark(members, why)))
        .collect();
    let mut queries: HashMap<usize, Vec<String>> = HashMap::new();
    for q in &queried {
        for row in q
            .get("queries")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let ids: Vec<u64> = match row.get("block") {
                Some(Value::Array(v)) => v.iter().filter_map(Value::as_u64).collect(),
                Some(v) => v.as_u64().into_iter().collect(),
                None => Vec::new(),
            };
            let qs: Vec<String> = row
                .get("q")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .take(3)
                .map(str::to_string)
                .collect();
            for id in ids {
                queries
                    .entry(id as usize)
                    .or_default()
                    .extend(qs.iter().cloned());
            }
        }
    }

    // The section's thesis, for every step in it: what the map gave, and
    // what the queries prompt was given.
    let mut theses: HashMap<usize, String> = HashMap::new();
    for (m, (_, members)) in mapped.iter().zip(&sections) {
        let thesis = str_of(m, "thesis").to_string();
        for &i in members {
            theses.insert(i, thesis.clone());
        }
    }
    // Each step, read by the reader.
    let cx = Cx {
        asker: &asker,
        knobs,
        hold: hooks.hold,
        library,
        titles,
        steps,
    };
    let read: Vec<Result<StepOut, String>> = stream::iter(0..steps.len())
        .map(|i| {
            let kind = ann
                .get(&i)
                .map(|a| str_of(a, "kind").to_string())
                .unwrap_or_default();
            let qs = queries.get(&i).cloned().unwrap_or_default();
            let thesis = theses.get(&i).cloned().unwrap_or_default();
            let annotation = ann.get(&i).cloned();
            let read = StepAsked {
                i,
                thesis,
                annotation,
                kind,
                queries: qs,
                asked,
            };
            let graph = host.graph;
            let cx = &cx;
            async move {
                match graph {
                    Graph::Legacy(ports) => read_step(cx, ports, read).await,
                    Graph::Facts(ports) => facts::read_step(cx, ports, read).await,
                }
            }
        })
        .buffered(models.in_flight)
        .collect()
        .await;
    let mut out = Consulted::default();
    for (i, r) in read.into_iter().enumerate() {
        let r = r?;
        out.found.extend(r.found);
        out.disagreed.extend(r.disagreed);
        out.withheld += r.withheld;
        out.unquoted += r.unquoted;
        out.unevidenced += r.unevidenced;
        out.unknown_stance += r.unknown_stance;
        if let Some(why) = failed.0.remove(&i).or(r.unread) {
            out.unread.push((i, why));
        }
        if asked.trace {
            out.trace.push(StepRead {
                step: i,
                heading: r.heading,
                thesis: r.thesis,
                kind: r.kind,
                annotation: r.annotation,
                before: r.before,
                after: r.after,
                queries: r.queries,
                passages: r.passages,
            });
        }
    }
    out.usage = asker.usage();
    out.stages = asker.stage_usage(&host.graph.revs(knobs));
    out.costs = asker
        .stages
        .lock()
        .expect("the stage costs are never poisoned")
        .clone();
    Ok(out)
}

/// What a step's reading is given: its index, and the section stages'
/// answers for it (its section's thesis, the map's annotation and kind, its
/// queries), and what the client asked.
pub(crate) struct StepAsked {
    pub(crate) i: usize,
    pub(crate) thesis: String,
    pub(crate) annotation: Option<Value>,
    pub(crate) kind: String,
    pub(crate) queries: Vec<String>,
    pub(crate) asked: Asked,
}

#[derive(Default)]
pub(crate) struct StepOut {
    found: Vec<Found>,
    disagreed: Vec<Found>,
    withheld: u64,
    unquoted: u64,
    unevidenced: u64,
    unknown_stance: u64,
    /// The heading over the step, for the trace.
    heading: String,
    /// The section's thesis, for the trace.
    thesis: String,
    /// What the map made of the step, for the trace.
    kind: String,
    /// What the map made of its question, claim, qualifiers and names.
    annotation: Option<StepAnnotation>,
    /// The note around it before, for the trace.
    before: String,
    /// The note around it after, for the trace.
    after: String,
    /// Why a call this step's reading needed failed, the first one.
    unread: Option<String>,
    /// The queries searched.
    queries: Vec<String>,
    /// Each passage the hits gave, by its index in the reader's listing
    /// first, then those beyond the cap.
    passages: Vec<PassageTrace>,
}

/// The steps a failed section call left unread, and why.
#[derive(Default)]
struct Failed(HashMap<usize, String>);

impl Failed {
    /// Each of `members` unread for `why`, the first reason kept; the
    /// call's answer read as none.
    fn mark(&mut self, members: &[usize], why: String) -> Value {
        for &i in members {
            self.0.entry(i).or_insert_with(|| why.clone());
        }
        Value::Null
    }
}

fn title_of(titles: &HashMap<String, String>, doc: &str) -> String {
    titles.get(doc).cloned().unwrap_or_else(|| doc.to_string())
}

/// Whether `relation` pushes back on the step, rather than backing it.
fn pushes_back(relation: Relation) -> bool {
    match relation {
        Relation::Contradicts | Relation::AnswersOtherwise | Relation::Nuances => true,
        Relation::Supports | Relation::IsSource => false,
    }
}

/// A kept passage after its second reading.
enum Confirmed {
    Shown(Found),
    /// Withheld; the disagreement when the client asked for it.
    Withheld(Option<Found>),
}

/// What a kept passage's second reading and words check gave, for the
/// reply and the trace.
struct Confirmation {
    confirmed: Confirmed,
    /// The second reading's relation and stance, when it spoke in terms the
    /// host knows.
    taken: Option<Reading>,
    /// The second reading as the model gave it.
    second: Option<Value>,
    /// The words check's result, when it ran.
    words: Option<Value>,
}

/// A kept passage corroborated, through `ports`: its second reading
/// ([`stages::Second`]), whether that stands on its evidence
/// ([`stages::Evidence`]), their agreement ([`stages::Agree`]), and, when
/// they agree or when they disagree and `disagreed` asks for it, its words
/// ([`stages::Words`]). `Err` when the second reading's call failed, which
/// is no disagreement.
async fn confirm(
    cx: &Cx<'_>,
    ports: Ports,
    frame: &StepFrame<'_>,
    r: RelatedPassage,
    disagreed: bool,
) -> Result<Confirmation, String> {
    let i = frame.i;
    let x = &r.reading;
    let title = title_of(cx.titles, &r.doc);
    let second_raw = ports.second.run(cx, frame, &title, &r.shown).await?;
    // A second reading that pushes back without pointing to it is no
    // reading to agree with.
    let second_evidenced =
        ports
            .evidence
            .stands(&second_raw, cx.library.text(&r.doc), r.window, frame.step);
    let Agreement { outcome, taken } = ports.agree.run(x, &second_raw, second_evidenced);
    let agreed = matches!(outcome, Outcome::Agreed(_));
    // Each second reading's outcome with both readings' relation and stance, so what the
    // agreement withholds can be counted by relation (zoracite c9-preference).
    tracing::info!(
        step = i,
        agreed,
        first_relation = str_of(x, "relation"),
        first_stance = str_of(x, "stance"),
        second_relation = str_of(&second_raw, "relation"),
        second_stance = str_of(&second_raw, "stance"),
        second_speaks = ?second_raw.get("speaks"),
        second_evidenced,
        "consult: second reading"
    );
    let (first, second) = match outcome {
        Outcome::Agreed(first) => (first, None),
        Outcome::Disagreed { first, second } if disagreed => (first, Some(second)),
        Outcome::Disagreed { .. } | Outcome::Withheld => {
            return Ok(Confirmation {
                confirmed: Confirmed::Withheld(None),
                taken,
                second: Some(second_raw),
                words: None,
            })
        }
    };
    let worded = ports
        .words
        .run(
            cx,
            i,
            &title,
            &r.shown,
            str_of(x, "consider"),
            str_of(x, "why"),
        )
        .await;
    let found = Found {
        step: i,
        doc: r.doc,
        range: r.range,
        relation: Some(first.relation),
        stance: Some(first.stance),
        party: str_of(x, "party").to_string(),
        consider: worded.consider,
        why: worded.why,
        strength: strength(x),
        second,
        facts: None,
        second_facts: None,
        provenance: Vec::new(),
        held: None,
    };
    let confirmed = match found.second {
        None => Confirmed::Shown(found),
        Some(_) => Confirmed::Withheld(Some(found)),
    };
    Ok(Confirmation {
        confirmed,
        taken,
        second: Some(second_raw),
        words: worded.checked,
    })
}

/// A reading's strength, when it gave one that fits.
fn strength(x: &Value) -> Option<u8> {
    x.get("strength")
        .and_then(Value::as_u64)
        .and_then(|n| u8::try_from(n).ok())
}

/// A passage as the trace first holds it, at `at`.
fn traced(titles: &HashMap<String, String>, p: &Passage, (stage, why): Marked) -> PassageTrace {
    PassageTrace {
        doc: p.doc.clone(),
        title: title_of(titles, &p.doc),
        window: range_of(p.window),
        text: p.text.clone(),
        stage,
        screen: None,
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
        why,
        facts: None,
        provenance: Vec::new(),
    }
}

/// One step read: the stage graph of [`stages::Profile::Legacy`], its
/// `ports` composed in its order. The map's `kind` of the step, its `queries`, its section's
/// `thesis` and the map's `annotation` are the section stages' answers.
///
/// - A heading or a transition is not searched.
/// - [`stages::Retrieve`]: the step's passages. A search that cannot run
///   fails the consult.
/// - [`stages::Screen`]: which bear on what the step says. A call that
///   failed leaves its passages unscreened and the step unread; the other
///   calls' answers still count.
/// - [`stages::Relate`], then [`stages::Evidence`] for a pushback: each
///   passage that spoke, read on its own, the passages together.
/// - [`stages::Keep`]: which take a second reading.
/// - [`confirm`]: each kept passage's second reading, agreement and words,
///   the passages together.
///
/// Every passage's trace says how far it got and why it stopped
/// ([`stages::mark`]).
async fn read_step(cx: &Cx<'_>, ports: Ports, read: StepAsked) -> Result<StepOut, String> {
    let StepAsked {
        i,
        thesis,
        annotation,
        kind,
        queries,
        asked,
    } = read;
    let steps = cx.steps;
    let mut out = StepOut::default();
    if asked.trace {
        out.heading = steps[i].heading.clone();
        out.thesis = thesis;
        out.kind = kind.clone();
        out.annotation = annotation.as_ref().map(annotation_trace);
    }
    if kind == "heading-or-transition" {
        return Ok(out);
    }
    let Retrieved {
        queries,
        listed: passages,
        beyond,
    } = ports
        .retrieve
        .run(cx.library, cx.knobs, &steps[i], queries, asked.trace)
        .await?;
    if asked.trace {
        out.queries = queries;
        out.passages = passages
            .iter()
            .map(|p| traced(cx.titles, p, LISTED))
            .chain(beyond.iter().map(|p| traced(cx.titles, p, BEYOND)))
            .collect();
    }
    if passages.is_empty() {
        return Ok(out);
    }
    let frame = StepFrame::of(steps, i);
    if asked.trace {
        out.before = frame.before.clone();
        out.after = frame.after.clone();
    }

    let mut spoke: Vec<(usize, ScreenTrace)> = Vec::new();
    let mut screens: HashMap<usize, ScreenTrace> = HashMap::new();
    for screened in ports.screen.run(cx, &frame, &passages).await {
        match screened {
            Screened::Failed { listed, why } => {
                out.unread.get_or_insert(why);
                for p in listed {
                    pass(&mut out.passages, p, Mark::ScreenFailed);
                }
            }
            Screened::Answered(named) => {
                for (p, x) in named {
                    if x.speaks {
                        spoke.push((p, x.clone()));
                    }
                    screens.insert(p, x);
                }
            }
        }
    }
    if asked.trace {
        for (p, x) in screens {
            if let Some(t) = out.passages.get_mut(p - 1) {
                t.screen = Some(x);
            }
        }
    }
    for (p, _) in &spoke {
        pass(&mut out.passages, *p, Mark::Spoke);
    }
    if spoke.is_empty() {
        return Ok(out);
    }

    let frame_ref = &frame;
    let passages_ref = passages.as_slice();
    let read: Vec<(usize, Result<Related, String>)> = stream::iter(spoke)
        .map(|(p, x)| async move {
            let related = ports
                .relate
                .run(cx, frame_ref, passages_ref.get(p - 1), &x.quote)
                .await;
            (p, related)
        })
        .buffered(cx.knobs.per_step)
        .collect()
        .await;
    let mut related: Vec<RelatedPassage> = Vec::new();
    for (p, r) in read {
        let r = match r {
            Ok(r) => r,
            Err(why) => {
                out.unread.get_or_insert(why);
                pass(&mut out.passages, p, Mark::RelateFailed);
                continue;
            }
        };
        let first = match r {
            Related::Read(first) => first,
            Related::Unplaced | Related::Unquoted => {
                if let Some(t) = out.passages.get_mut(p - 1) {
                    (t.quote, t.shown, t.relate, t.first) = (None, None, None, None);
                    (t.strength, t.limit, t.limited) = (None, None, None);
                }
                if r == Related::Unquoted {
                    out.unquoted += 1;
                    pass(&mut out.passages, p, Mark::Unquoted);
                }
                continue;
            }
        };
        let passage = &passages[p - 1];
        let pointed = match first.verdict {
            Verdict::PushesBack => ports.evidence.point(
                &first.raw,
                cx.library.text(&passage.doc),
                passage.window,
                frame.step,
            ),
            Verdict::Silent | Verdict::UnknownStance | Verdict::Backs => Pointed::default(),
        };
        if let Some(t) = out.passages.get_mut(p - 1) {
            t.quote = Some(range_of(first.quote));
            t.shown = Some(first.shown.clone());
            t.relate = Some(reading_trace(&first.raw));
            t.first = reading_of(&first.raw);
            t.strength = strength(&first.raw);
            t.limit = pointed.limit.map(range_of);
            t.limited = pointed.limited.map(range_of);
        }
        let stands = match first.verdict {
            Verdict::Silent => false,
            Verdict::UnknownStance => {
                out.unknown_stance += 1;
                pass(&mut out.passages, p, Mark::UnknownStance);
                false
            }
            Verdict::PushesBack if !pointed.found() => {
                out.unevidenced += 1;
                pass(&mut out.passages, p, Mark::Unevidenced);
                false
            }
            Verdict::PushesBack | Verdict::Backs => true,
        };
        if stands {
            pass(&mut out.passages, p, Mark::Related);
            related.push(RelatedPassage {
                p,
                doc: passage.doc.clone(),
                window: passage.window,
                range: first.range,
                shown: first.shown,
                reading: first.raw,
            });
        }
    }

    let kept = ports.keep.run(related, asked.keep_face, asked.keep_cite);
    for r in &kept.cut {
        pass(&mut out.passages, r.p, Mark::Cut);
        tracing::info!(
            step = i,
            relation = str_of(&r.reading, "relation"),
            "consult: cut by keep"
        );
    }
    if asked.trace {
        for (p, k) in kept.ranks {
            if let Some(t) = out.passages.get_mut(p - 1) {
                t.keep = Some(k);
            }
        }
    }

    let confirmed: Vec<_> = stream::iter(kept.kept)
        .map(|r| async move {
            let p = r.p;
            (p, confirm(cx, ports, frame_ref, r, asked.disagreed).await)
        })
        .buffered((asked.keep_face + asked.keep_cite).max(1))
        .collect()
        .await;
    for (p, r) in confirmed {
        let second = match r {
            Ok(Confirmation {
                confirmed,
                taken,
                second,
                words,
            }) => {
                if asked.trace {
                    if let Some(t) = out.passages.get_mut(p - 1) {
                        t.second_reading = second.as_ref().map(reading_trace);
                        t.words = words.as_ref().map(words_trace);
                    }
                }
                match confirmed {
                    Confirmed::Shown(found) => {
                        out.found.push(found);
                        pass(&mut out.passages, p, Mark::Shown);
                    }
                    Confirmed::Withheld(disagreed) => {
                        out.withheld += 1;
                        out.disagreed.extend(disagreed);
                        pass(&mut out.passages, p, Mark::Withheld);
                    }
                }
                taken
            }
            Err(why) => {
                out.unread.get_or_insert(why);
                pass(&mut out.passages, p, Mark::SecondFailed);
                None
            }
        };
        if let Some(t) = out.passages.get_mut(p - 1) {
            t.second = second;
        }
    }
    Ok(out)
}

/// A half-open range of code points on the wire.
fn range_of((a, b): (usize, usize)) -> Range {
    Range {
        start: a as u64,
        end: b as u64,
    }
}

/// The trace's passage `p` (its number in the reader's listing, from 1)
/// after `m` ([`stages::mark`]). Without a trace there is none to mark.
fn pass(passages: &mut [PassageTrace], p: usize, m: Mark) {
    if let Some(t) = p.checked_sub(1).and_then(|i| passages.get_mut(i)) {
        (t.stage, t.why) = mark((t.stage, t.why), m);
    }
}

#[path = "consult_verify.rs"]
pub mod verify;

#[cfg(test)]
#[path = "consult_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "consult_graph_tests.rs"]
mod graph_tests;
