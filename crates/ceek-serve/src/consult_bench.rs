// SPDX-License-Identifier: AGPL-3.0-or-later
//! consult's bench (zoracite c12-stages-bench; its `spec/CONSULT.md` §6 and
//! K5): every stage's evaluation over the answer store, at $0 where the
//! store holds the answers, behind the `bench` feature. A product host is
//! built without it; built with it, a product host still refuses it: its
//! adapters are not nameable in the host's configuration
//! ([`super::host::Graph::choose`]), and a host told to bench refuses to
//! start ([`super::host::refuse_bench`]).
//!
//! - **`swap stage=adapter mode=hold|rerun`** ([`Bench::swap`]). `hold`
//!   keeps the downstream stages' inputs: the graph runs as the host
//!   composes it, its calls answered by the store, and the other adapter is
//!   read beside the held stage on the same inputs, its output feeding
//!   nothing ([`super::facts::Swap`]), so only it is paid: the stage's
//!   ablation. `rerun` runs the graph again with the other adapter in
//!   place, every stage downstream reading its output: the end-to-end
//!   swap. The [`Read`] names its mode.
//! - **`cold stage`** ([`Bench::cold`]): the stage's own adapter read again
//!   beside it, its calls sent to endpoints whose stores hold nothing, so
//!   its agreement with what the store held is its noise floor.
//! - **`oracle stage`** ([`Bench::oracle`]): a `gold` adapter built from
//!   labels held ([`super::facts::Gold`], a data file), at S10 (1 where the
//!   labels agree with the facts, 0 where not) or S12 (confirmed or
//!   disagreed by the labels): that stage's headroom.
//! - **`ledger`** ([`Ledger`]): every read the bench hands out, each an H
//!   read, appended to a file and counted. Counts only, no text.
//!
//! Hold reads S5, S8, S10 and S12 (the stages whose output is an item's
//! own axes); rerun reads any port of the facts profile.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use oicp_types::consult::{Facts, Revs};
use serde::Serialize;

use super::facts::{self, Gold, Held, ModelIds, Swap};
use super::host::{Graph, Host};
use super::{consult_with, Asked, Consulted, Found, Hooks, Models, Step};
use crate::falsify::Library;

/// How a swap reads downstream of its stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// The downstream stages keep their inputs; only the swapped stage is
    /// paid.
    Hold,
    /// The downstream stages re-run on the swapped stage's output.
    Rerun,
}

/// What one bench read gave: counts only.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Read {
    /// `swap`, `cold` or `oracle`.
    pub kind: &'static str,
    pub stage: &'static str,
    pub adapter: &'static str,
    pub mode: Mode,
    /// The host's revs the read was made against.
    pub revs: Revs,
    /// Items the host's graph found.
    pub items: usize,
    /// Of those, the items the other adapter read the stage's axes of.
    pub read: usize,
    /// Of those, the items whose axes it read otherwise.
    pub changed: usize,
    /// Calls the endpoints answered now, by stage: what the read paid.
    pub fresh: BTreeMap<String, u64>,
}

/// One consult the bench reads, as the host composes it.
pub struct Bench<'a> {
    pub host: &'a Host,
    pub models: &'a Models<'a>,
    pub library: &'a dyn Library,
    pub catalogue: &'a str,
    pub titles: &'a HashMap<String, String>,
    pub steps: &'a [Step],
}

/// A stage's axes in `facts`, as one value to compare.
fn axes(stage: &str, f: &Facts) -> String {
    match stage {
        "bearing" => format!("{:?}/{:?}", f.bearing, f.holding),
        "source" => format!("{:?}", f.source),
        "calibrate" => format!("{:?}", f.p_right.as_ref().map(|p| p.p)),
        "verify" => format!("{:?}", f.verified),
        other => format!("{other}: no axes"),
    }
}

/// The axes a held reading gave, as [`axes`] writes them.
fn held_axes(held: &Held) -> String {
    match held {
        Held::Bearing(Some((b, h))) => format!("{b:?}/{h:?}"),
        Held::Bearing(None) => "none".into(),
        Held::Source(s) => format!("{s:?}"),
        Held::PRight(p) => format!("{:?}", p.as_ref().map(|p| p.p)),
        Held::Verified(v, _) => format!("{v:?}"),
    }
}

/// The other adapter `adapter` at `stage`, as a held stage: S5, S8, S10 or
/// S12, each named as a host names it ([`facts::Ports::choose`]).
pub fn swap_of(stage: &str, adapter: &str) -> Result<Swap, String> {
    let ports = facts::Ports::FIRST.choose(stage, adapter)?;
    Ok(match stage {
        "bearing" => Swap::Bearing(ports.bearing),
        "source" => Swap::Source(ports.source),
        "calibrate" => Swap::Calibrate(ports.calibrate),
        "verify" => Swap::Verify(ports.verify),
        other => {
            return Err(format!(
                "swap {other}: a held swap reads S5, S8, S10 or S12"
            ))
        }
    })
}

/// A held read's counts over `items` (each item's facts and what the held
/// stage read beside it), `fresh` the calls it paid: what [`Bench::swap`]
/// in hold mode reports, for a driver that read the items itself.
pub fn held_read<'f>(
    kind: &'static str,
    swap: Swap,
    revs: Revs,
    items: impl IntoIterator<Item = (Option<&'f Facts>, Option<&'f Held>)>,
    fresh: BTreeMap<String, u64>,
) -> Read {
    let stage = swap.stage();
    let (mut n, mut read, mut changed) = (0, 0, 0);
    for (facts, held) in items {
        n += 1;
        let (Some(facts), Some(held)) = (facts, held) else {
            continue;
        };
        read += 1;
        changed += usize::from(axes(stage, facts) != held_axes(held));
    }
    Read {
        kind,
        stage,
        adapter: swap.adapter(),
        mode: Mode::Hold,
        revs,
        items: n,
        read,
        changed,
        fresh,
    }
}

/// A rerun's counts: each of the base's items (its place and facts) against
/// the facts the swapped graph found at that place, `None` where it found
/// no item there; `fresh` the calls the rerun paid.
pub fn rerun_read<'f>(
    swap: Swap,
    revs: Revs,
    items: impl IntoIterator<Item = (Option<&'f Facts>, Option<Option<&'f Facts>>)>,
    fresh: BTreeMap<String, u64>,
) -> Read {
    let stage = swap.stage();
    let (mut n, mut read, mut changed) = (0, 0, 0);
    for (facts, theirs) in items {
        n += 1;
        match (theirs, facts) {
            (Some(t), Some(facts)) => {
                read += 1;
                changed += usize::from(t.map(|t| axes(stage, t)) != Some(axes(stage, facts)));
            }
            (None, _) | (_, None) => changed += 1,
        }
    }
    Read {
        kind: "swap",
        stage,
        adapter: swap.adapter(),
        mode: Mode::Rerun,
        revs,
        items: n,
        read,
        changed,
        fresh,
    }
}

/// Calls answered now, by stage, where any were.
fn fresh(c: &Consulted) -> BTreeMap<String, u64> {
    c.costs
        .iter()
        .filter(|(_, cost)| cost.fresh > 0)
        .map(|(stage, cost)| (stage.to_string(), cost.fresh))
        .collect()
}

/// An item's place: its step, its stored text and its span.
fn place(f: &Found) -> (usize, String, (usize, usize)) {
    (f.step, f.doc.clone(), f.range)
}

impl Bench<'_> {
    fn ports(&self) -> Result<facts::Ports, String> {
        match self.host.graph {
            Graph::Facts(ports) => Ok(ports),
            Graph::Legacy(_) => Err("the bench reads the facts profile".into()),
        }
    }

    fn revs(&self) -> Result<Revs, String> {
        Ok(self.ports()?.revs3(
            &self.host.knobs,
            ModelIds {
                cheap: self.models.cheap.model(),
                reader: self.models.reader.model(),
                second: self.models.second.model(),
            },
        ))
    }

    /// The consult `host` composes, with `hooks`, every item returned.
    async fn run(&self, host: &Host, hooks: &Hooks<'_>) -> Result<Consulted, String> {
        let asked = Asked {
            facts: true,
            ..Asked::default()
        };
        consult_with(
            host,
            self.models,
            hooks,
            self.library,
            self.catalogue,
            self.titles,
            self.steps,
            asked,
        )
        .await
    }

    /// The held read of `swap`, its calls on `cold` where given.
    async fn held(
        &self,
        kind: &'static str,
        swap: Swap,
        cold: Option<&Models<'_>>,
    ) -> Result<Read, String> {
        let hooks = Hooks {
            hold: Some(swap),
            cold,
            plan: None,
        };
        let got = self.run(self.host, &hooks).await?;
        Ok(held_read(
            kind,
            swap,
            self.revs()?,
            got.found
                .iter()
                .map(|f| (f.facts.as_ref(), f.held.as_ref())),
            fresh(&got),
        ))
    }

    /// `swap stage=adapter mode=…`: the other adapter at its stage, read
    /// as `mode` says.
    pub async fn swap(&self, swap: Swap, mode: Mode) -> Result<Read, String> {
        let ports = self.ports()?;
        match mode {
            Mode::Hold => self.held("swap", swap, None).await,
            Mode::Rerun => {
                let base = self.run(self.host, &Hooks::default()).await?;
                let host = Host {
                    graph: Graph::Facts(swap.into_ports(ports)),
                    knobs: self.host.knobs.clone(),
                };
                let got = self.run(&host, &Hooks::default()).await?;
                let theirs: HashMap<_, _> = got.found.iter().map(|f| (place(f), f)).collect();
                Ok(rerun_read(
                    swap,
                    self.revs()?,
                    base.found.iter().map(|f| {
                        let t = theirs.get(&place(f)).map(|t| t.facts.as_ref());
                        (f.facts.as_ref(), t)
                    }),
                    fresh(&got),
                ))
            }
        }
    }

    /// `cold stage`: the host's own adapter at `stage` read again beside
    /// it, its calls on `cold`, endpoints whose stores hold nothing. Only
    /// a stage that calls a model has a noise floor: S5 and S12.
    pub async fn cold(&self, stage: &str, cold: &Models<'_>) -> Result<Read, String> {
        let ports = self.ports()?;
        let swap = match stage {
            "bearing" => Swap::Bearing(ports.bearing),
            "verify" => Swap::Verify(ports.verify),
            other => return Err(format!("cold {other}: a stage that calls no model")),
        };
        self.held("cold", swap, Some(cold)).await
    }

    /// `oracle stage`: the `gold` adapter over `gold` at S10 or S12, read as
    /// `mode` says.
    pub async fn oracle(
        &self,
        stage: &str,
        gold: &'static Gold,
        mode: Mode,
    ) -> Result<Read, String> {
        let swap = match stage {
            "calibrate" => Swap::Calibrate(facts::Calibrate::Gold(gold)),
            "verify" => Swap::Verify(facts::Verify::Gold(gold)),
            other => return Err(format!("oracle {other}: no gold adapter there")),
        };
        let mut read = match mode {
            Mode::Hold => self.held("oracle", swap, None).await?,
            Mode::Rerun => self.swap(swap, mode).await?,
        };
        read.kind = "oracle";
        Ok(read)
    }
}

/// The ledger: every bench read, an H read, appended to a file as one JSON
/// line with its number, and counted. It holds counts and revs only.
pub struct Ledger {
    path: PathBuf,
}

impl Ledger {
    pub fn at(path: impl Into<PathBuf>) -> Ledger {
        Ledger { path: path.into() }
    }

    /// The reads it holds.
    pub fn count(&self) -> Result<u64, String> {
        match std::fs::read_to_string(&self.path) {
            Ok(text) => Ok(text.lines().filter(|l| !l.trim().is_empty()).count() as u64),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(0),
            Err(e) => Err(format!("the ledger: {e}")),
        }
    }

    /// `read` counted: its number in the ledger, from 1.
    pub fn record(&self, read: &Read) -> Result<u64, String> {
        use std::io::Write;
        let n = self.count()? + 1;
        let mut line = serde_json::to_value(read).map_err(|e| e.to_string())?;
        line["read"] = n.into();
        let mut out = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .map_err(|e| format!("the ledger: {e}"))?;
        writeln!(out, "{line}").map_err(|e| format!("the ledger: {e}"))?;
        Ok(n)
    }
}
