// SPDX-License-Identifier: AGPL-3.0-or-later
//! The composition root (zoracite c12-stages-skeleton; its
//! `spec/CONSULT.md` §2 and §8): the host's configuration picks a profile
//! and one adapter per port, and holds every knob as validated data. A
//! request never picks any of them: [`oicp_types::consult::ConsultRequest`]
//! has no member that could, and the route reads none.
//!
//! - [`Knobs`]: every number consult searches, reads, asks or keeps by.
//!   Its defaults are consult's constants ([`super::TOP`] and the rest), so
//!   a host that sets none reads as consult read before the knobs were
//!   data, and every legacy rev is the one it was.
//! - [`Graph`]: a profile's ports, each holding the adapter the host chose.
//!   [`Profile::Legacy`] is frozen: its ports have one adapter each, and a
//!   host that names another is refused. [`Profile::Facts`] starts from
//!   [`super::facts::Ports::FIRST`] (the first adapter of every port) and
//!   takes the host's choices over it.
//! - [`Host`]: the graph and the knobs, from the environment
//!   ([`PROFILE_ENV`], [`ADAPTERS_ENV`], [`KNOBS_ENV`]). Anything it cannot
//!   read whole is an error naming it: a host never starts on half a
//!   configuration.

use serde::Deserialize;

use super::stages::{self, graph_rev, Profile, StageRev};
use super::{facts, revision};

/// The profile: `legacy` (unset) or `facts`.
pub const PROFILE_ENV: &str = "CEEK_CONSULT_PROFILE";
/// The adapters chosen over the profile's first ones, as
/// `stage=adapter,stage=adapter`.
pub const ADAPTERS_ENV: &str = "CEEK_CONSULT_ADAPTERS";
/// The knobs, as one JSON object: each member a knob by its name, every
/// one left out at its default ([`Knobs::default`]).
pub const KNOBS_ENV: &str = "CEEK_CONSULT_KNOBS";
/// Set to anything: a host told to run the bench. A product host refuses
/// it ([`refuse_bench`]): the bench is run as a library, never served.
pub const BENCH_ENV: &str = "CEEK_CONSULT_BENCH";

/// `Err` when `bench` (the value of [`BENCH_ENV`]) asks a product host for
/// the bench: the bench's oracle reads labels and its swaps pay for reads
/// no writer asked for, so a host that serves consult never runs them.
pub fn refuse_bench(bench: Option<&str>) -> Result<(), String> {
    match bench.map(str::trim) {
        None | Some("") => Ok(()),
        Some(_) => Err(format!(
            "{BENCH_ENV}: a product host refuses the bench (run it as a library, \
             ceek-serve built with the `bench` feature)"
        )),
    }
}

/// Every number consult reads by. Each defaults to the constant of the
/// same name, upper-cased.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Knobs {
    /// Sentence hits per query ([`super::TOP`]).
    pub top: usize,
    /// Passages a step's reader is shown ([`super::PER_STEP`]).
    pub per_step: usize,
    /// Passages one screen call lists ([`super::SCREEN`]).
    pub screen: usize,
    /// Words a step's own sentence needs to be searched
    /// ([`super::SENTENCE_WORDS`]).
    pub sentence_words: usize,
    /// A passage's longest window, in code points ([`super::WINDOW_CAP`]).
    pub window_cap: usize,
    /// The book either side of a passage a reading is shown
    /// ([`super::CONTEXT`]).
    pub context: usize,
    /// Considerations a step keeps that face it ([`super::KEEP_FACE`]).
    pub keep_face: usize,
    /// Considerations a step keeps that would be cited
    /// ([`super::KEEP_CITE`]).
    pub keep_cite: usize,
    /// The facts profile's verification budget: items a step keeps for
    /// the second reading, whatever their facts ([`super::KEEP_FACE`] and
    /// [`super::KEEP_CITE`] together). The legacy profile's keep is by its
    /// two groups, and reads `keep_face` and `keep_cite` instead.
    pub keep: usize,
    /// The verification policy (`spec/CONSULT.md` S11): a global,
    /// pre-registered table of fact patterns over what is known before S11
    /// (axes A to E and `p_right`). The facts profile's keep orders first
    /// the items that match a row, the first row first, and those no row
    /// matches last. Data over facts, naming no relation and reading no
    /// catalogue. By default [`default_policy`], T8's held default.
    pub verification_policy: Vec<FactPattern>,
    /// Context either side of a sentence hit ([`super::HIT_CONTEXT`]).
    pub hit_context: usize,
    /// Asks of a legacy reading before a reply holding no JSON is given up.
    pub tries: usize,
    pub map_tokens: usize,
    pub query_tokens: usize,
    pub read_tokens: usize,
    pub check_tokens: usize,
    /// Statements a reading keeps ([`super::extract::STATEMENTS`]).
    pub statements: usize,
    /// Conditions, or qualifiers, a statement keeps
    /// ([`super::extract::CONDITIONS`]).
    pub conditions: usize,
    pub extract_tokens: usize,
    pub align_tokens: usize,
    /// The step reading's reply budget ([`super::facts::STEP_TOKENS`]).
    pub step_tokens: usize,
    /// The verifier's premise check's reply budget.
    pub premise_tokens: usize,
    /// The verifier's falsifier's reply budget.
    pub falsify_tokens: usize,
    /// Model calls one consult may make; none, no cap. A call past it
    /// fails as any failed call does: the step that needed it is unread.
    pub budget_calls: Option<u64>,
}

impl Default for Knobs {
    fn default() -> Self {
        Knobs {
            top: super::TOP,
            per_step: super::PER_STEP,
            screen: super::SCREEN,
            sentence_words: super::SENTENCE_WORDS,
            window_cap: super::WINDOW_CAP,
            context: super::CONTEXT,
            keep_face: super::KEEP_FACE,
            keep_cite: super::KEEP_CITE,
            keep: super::KEEP_FACE + super::KEEP_CITE,
            verification_policy: default_policy(),
            hit_context: super::HIT_CONTEXT,
            tries: super::TRIES,
            map_tokens: super::MAP_TOKENS as usize,
            query_tokens: super::QUERY_TOKENS as usize,
            read_tokens: super::READ_TOKENS as usize,
            check_tokens: super::CHECK_TOKENS as usize,
            statements: super::extract::STATEMENTS,
            conditions: super::extract::CONDITIONS,
            extract_tokens: super::extract::EXTRACT_TOKENS as usize,
            align_tokens: super::extract::ALIGN_TOKENS as usize,
            step_tokens: facts::STEP_TOKENS as usize,
            premise_tokens: super::verify::PREMISE_TOKENS as usize,
            falsify_tokens: super::verify::FALSIFY_TOKENS as usize,
            budget_calls: None,
        }
    }
}

/// T8's held default verification policy, the pre-registered table (not a
/// tuning result): an item on the step's point first, whatever it holds,
/// then one on another side of its question; one unrelated, on the same
/// subject only, or not on the point, matches no row and is kept last, so
/// the budget reaches it only once every bearing item is kept.
pub fn default_policy() -> Vec<FactPattern> {
    use oicp_types::consult::Bearing;
    [Bearing::SamePoint, Bearing::AnotherSide]
        .into_iter()
        .map(|b| FactPattern {
            bearing: Some(b),
            ..FactPattern::default()
        })
        .collect()
}

/// What a pattern asks of the source axis (E).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceIs {
    Yes,
    No,
    Unknown,
}

/// A row of the verification policy: a pattern over the facts known
/// before S11. Each member it names must hold; one it leaves out matches
/// any.
#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FactPattern {
    /// Axis A.
    #[serde(default)]
    pub bearing: Option<oicp_types::consult::Bearing>,
    /// Axis B.
    #[serde(default)]
    pub holding: Option<oicp_types::consult::Holding>,
    /// Axis C: whether a limit is located.
    #[serde(default)]
    pub limit: Option<bool>,
    /// Axis D.
    #[serde(default)]
    pub voice: Option<oicp_types::consult::Voice>,
    /// Axis E.
    #[serde(default)]
    pub source: Option<SourceIs>,
    /// `p_right` at least this; an item without one does not match.
    #[serde(default)]
    pub p_right_at_least: Option<f64>,
}

impl FactPattern {
    /// Whether `facts` match it.
    pub fn matches(&self, facts: &oicp_types::consult::Facts) -> bool {
        let source = match facts.source {
            Some(true) => SourceIs::Yes,
            Some(false) => SourceIs::No,
            None => SourceIs::Unknown,
        };
        self.bearing.is_none_or(|b| b == facts.bearing)
            && self.holding.is_none_or(|h| Some(h) == facts.holding)
            && self.limit.is_none_or(|l| l == facts.limit.is_some())
            && self.voice.is_none_or(|v| v == facts.voice)
            && self.source.is_none_or(|s| s == source)
            && self
                .p_right_at_least
                .is_none_or(|at| facts.p_right.as_ref().is_some_and(|p| p.p >= at))
    }

    /// The row as constants for a rev: each member's place in its order
    /// from 1, 0 for any; `p_right` in thousandths, 0 for any.
    pub fn reads(&self) -> [(&'static str, usize); 6] {
        use oicp_types::consult::{Bearing, Holding, Voice};
        let b = self.bearing.map_or(0, |b| match b {
            Bearing::Unrelated => 1,
            Bearing::SameSubject => 2,
            Bearing::AnotherSide => 3,
            Bearing::SamePoint => 4,
            Bearing::NotSamePoint => 5,
        });
        let h = self.holding.map_or(0, |h| match h {
            Holding::Fully => 1,
            Holding::Part => 2,
            Holding::Negation => 3,
            Holding::OtherAnswer => 4,
        });
        let l = self.limit.map_or(0, |l| if l { 1 } else { 2 });
        let v = self.voice.map_or(0, |v| match v {
            Voice::Author => 1,
            Voice::Reported => 2,
            Voice::Rebutted => 3,
            Voice::Character => 4,
            Voice::Paratext => 5,
        });
        let e = self.source.map_or(0, |e| match e {
            SourceIs::Yes => 1,
            SourceIs::No => 2,
            SourceIs::Unknown => 3,
        });
        let p = self
            .p_right_at_least
            .map_or(0, |p| (p.clamp(0.0, 1.0) * 1000.0).round() as usize + 1);
        [
            ("POLICY_BEARING", b),
            ("POLICY_HOLDING", h),
            ("POLICY_LIMIT", l),
            ("POLICY_VOICE", v),
            ("POLICY_SOURCE", e),
            ("POLICY_P_RIGHT", p),
        ]
    }
}

/// A reply budget as the endpoint is asked it.
pub fn tokens(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

impl Knobs {
    /// `Err` naming the first knob outside what consult can read by: a
    /// count, a width or a budget of nothing, or a reply budget past what
    /// a request can name.
    pub fn validate(&self) -> Result<(), String> {
        let positive = [
            ("top", self.top),
            ("per_step", self.per_step),
            ("screen", self.screen),
            ("window_cap", self.window_cap),
            ("tries", self.tries),
            ("map_tokens", self.map_tokens),
            ("query_tokens", self.query_tokens),
            ("read_tokens", self.read_tokens),
            ("check_tokens", self.check_tokens),
            ("statements", self.statements),
            ("extract_tokens", self.extract_tokens),
            ("align_tokens", self.align_tokens),
            ("step_tokens", self.step_tokens),
            ("premise_tokens", self.premise_tokens),
            ("falsify_tokens", self.falsify_tokens),
        ];
        if let Some((name, _)) = positive.iter().find(|(_, v)| *v == 0) {
            return Err(format!("{KNOBS_ENV}: {name} must be at least 1"));
        }
        let budgets = [
            ("map_tokens", self.map_tokens),
            ("query_tokens", self.query_tokens),
            ("read_tokens", self.read_tokens),
            ("check_tokens", self.check_tokens),
            ("extract_tokens", self.extract_tokens),
            ("align_tokens", self.align_tokens),
            ("step_tokens", self.step_tokens),
            ("premise_tokens", self.premise_tokens),
            ("falsify_tokens", self.falsify_tokens),
        ];
        if let Some((name, _)) = budgets.iter().find(|(_, v)| u32::try_from(*v).is_err()) {
            return Err(format!(
                "{KNOBS_ENV}: {name} is past a request's reply budget"
            ));
        }
        if self
            .verification_policy
            .iter()
            .filter_map(|r| r.p_right_at_least)
            .any(|p| !(0.0..=1.0).contains(&p))
        {
            return Err(format!(
                "{KNOBS_ENV}: verification_policy's p_right_at_least lies in [0, 1]"
            ));
        }
        if self.budget_calls == Some(0) {
            return Err(format!(
                "{KNOBS_ENV}: budget_calls must be at least 1, or absent"
            ));
        }
        Ok(())
    }

    /// `json` read as knobs, every member left out at its default, then
    /// validated. A member no knob is named is an error, never ignored.
    pub fn of_json(json: &str) -> Result<Knobs, String> {
        let knobs: Knobs = serde_json::from_str(json).map_err(|e| format!("{KNOBS_ENV}: {e}"))?;
        knobs.validate()?;
        Ok(knobs)
    }

    /// The knobs [`super::READING`] names, by its names, at these values.
    /// At the defaults it is [`super::READING`].
    pub fn reading(&self) -> Vec<(&'static str, usize)> {
        vec![
            ("TOP", self.top),
            ("PER_STEP", self.per_step),
            ("SCREEN", self.screen),
            ("SENTENCE_WORDS", self.sentence_words),
            ("WINDOW_CAP", self.window_cap),
            ("CONTEXT", self.context),
            ("KEEP_FACE", self.keep_face),
            ("KEEP_CITE", self.keep_cite),
            ("HIT_CONTEXT", self.hit_context),
            ("TRIES", self.tries),
            ("MAP_TOKENS", self.map_tokens),
            ("QUERY_TOKENS", self.query_tokens),
            ("READ_TOKENS", self.read_tokens),
            ("CHECK_TOKENS", self.check_tokens),
            ("RELATIONS", super::RELATIONS),
        ]
    }

    /// The knobs [`super::extract::STAGE_READING`] names, at these values.
    pub fn stage_reading(&self) -> Vec<(&'static str, usize)> {
        vec![
            ("STATEMENTS", self.statements),
            ("CONDITIONS", self.conditions),
            ("EXTRACT_TOKENS", self.extract_tokens),
            ("ALIGN_TOKENS", self.align_tokens),
        ]
    }
}

/// A profile's ports, each holding the adapter the host chose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Graph {
    Legacy(stages::Ports),
    Facts(facts::Ports),
}

impl Graph {
    /// `profile`'s first adapter at every port.
    pub fn of(profile: Profile) -> Graph {
        match profile {
            Profile::Legacy => Graph::Legacy(stages::Ports::LEGACY),
            Profile::Facts => Graph::Facts(facts::Ports::FIRST),
        }
    }

    /// The profile it composes.
    pub fn profile(&self) -> Profile {
        match self {
            Graph::Legacy(_) => Profile::Legacy,
            Graph::Facts(_) => Profile::Facts,
        }
    }

    /// `choices` (`stage=adapter`, comma separated, white space aside)
    /// taken over these ports. `Err` names a stage the profile has no port
    /// for, an adapter its port does not have, a stage named twice, or any
    /// choice at all of the frozen legacy profile.
    pub fn choose(self, choices: &str) -> Result<Graph, String> {
        let pairs: Vec<(&str, &str)> = choices
            .split(',')
            .map(str::trim)
            .filter(|c| !c.is_empty())
            .map(|c| {
                c.split_once('=')
                    .map(|(s, a)| (s.trim(), a.trim()))
                    .ok_or_else(|| format!("{ADAPTERS_ENV}: {c:?} is not stage=adapter"))
            })
            .collect::<Result<_, _>>()?;
        for (k, (stage, _)) in pairs.iter().enumerate() {
            if pairs[..k].iter().any(|(s, _)| s == stage) {
                return Err(format!("{ADAPTERS_ENV}: {stage} is named twice"));
            }
        }
        match self {
            Graph::Legacy(_) if pairs.is_empty() => Ok(self),
            Graph::Legacy(_) => Err(format!(
                "{ADAPTERS_ENV}: the legacy profile is frozen; its ports have one adapter each"
            )),
            Graph::Facts(mut ports) => {
                for (stage, adapter) in pairs {
                    ports = ports.choose(stage, adapter)?;
                }
                Ok(Graph::Facts(ports))
            }
        }
    }

    /// Its stages' revs in graph order, read at `knobs`: the section's map
    /// and queries, then each port of a step.
    pub fn revs(&self, knobs: &Knobs) -> Vec<StageRev> {
        match self {
            Graph::Legacy(ports) => stages::legacy_revs(*ports, knobs),
            Graph::Facts(ports) => ports.revs(knobs),
        }
    }

    /// The rev a reply's `consulter` names. The legacy profile names the rev
    /// consult named before it was a graph ([`Profile::consulter_rev`], read
    /// at `knobs`), so its replies are the bytes they were; the facts
    /// profile names its graph's rev ([`graph_rev`] of [`Graph::revs`]).
    pub fn consulter_rev(&self, knobs: &Knobs) -> String {
        match self {
            Graph::Legacy(_) => revision(
                &super::extract::consulter_prompts(),
                &super::extract::consulter_reading_at(knobs),
            ),
            Graph::Facts(_) => graph_rev(&self.revs(knobs)),
        }
    }
}

/// The host's composition: its graph and its knobs.
#[derive(Debug, Clone, PartialEq)]
pub struct Host {
    pub graph: Graph,
    pub knobs: Knobs,
}

impl Default for Host {
    /// The legacy profile at today's constants.
    fn default() -> Self {
        Host {
            graph: Graph::of(Profile::Legacy),
            knobs: Knobs::default(),
        }
    }
}

impl Host {
    /// `profile` (`legacy` or `facts`; empty is `legacy`), the adapters
    /// `choices` names over its first ones ([`Graph::choose`]), and the
    /// knobs `knobs` (JSON, [`Knobs::of_json`]; empty, the defaults).
    pub fn of(profile: &str, choices: &str, knobs: &str) -> Result<Host, String> {
        let profile = match profile.trim() {
            "" | "legacy" => Profile::Legacy,
            "facts" => Profile::Facts,
            other => return Err(format!("{PROFILE_ENV}: no profile {other:?}")),
        };
        let knobs = if knobs.trim().is_empty() {
            Knobs::default()
        } else {
            Knobs::of_json(knobs)?
        };
        Ok(Host {
            graph: Graph::of(profile).choose(choices)?,
            knobs,
        })
    }

    /// [`Host::of`] the environment's [`PROFILE_ENV`], [`ADAPTERS_ENV`] and
    /// [`KNOBS_ENV`], each unset read as empty; refused when [`BENCH_ENV`]
    /// is set.
    pub fn from_env() -> Result<Host, String> {
        refuse_bench(std::env::var(BENCH_ENV).ok().as_deref())?;
        let var = |k: &str| std::env::var(k).unwrap_or_default();
        Host::of(&var(PROFILE_ENV), &var(ADAPTERS_ENV), &var(KNOBS_ENV))
    }

    /// The rev a reply's `consulter` names ([`Graph::consulter_rev`]).
    pub fn consulter_rev(&self) -> String {
        self.graph.consulter_rev(&self.knobs)
    }
}

#[cfg(test)]
#[path = "consult_host_tests.rs"]
mod tests;
