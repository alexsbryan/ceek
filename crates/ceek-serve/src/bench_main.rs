// SPDX-License-Identifier: AGPL-3.0-or-later
//! `ceek-bench --data-dir DIR --embed-model MODEL --requests FILE --out FILE
//! --ledger FILE [--jobs N] swap STAGE=ADAPTER hold|rerun`: consult's bench
//! (`spec/CONSULT.md` §6; zoracite c12-stages-tune) run as a library over a
//! host's answer store. It serves nothing: no listener, no route.
//!
//! The host is composed as `ceek-serve` composes it: the corpus engine over
//! `--data-dir` ([`ceek_serve::compose::compose`]), and consult's endpoints,
//! stores, profile, adapters and knobs from the same environment
//! (`Consulting::from_env`, so `CEEK_CONSULT_BENCH` still refuses it). Each
//! line of `--requests` is `{"id": ..., "body": <a consult request>}`, and
//! each is answered by the route's own code ([`answer`]):
//!
//! - **`hold`**: the host's graph as it is, the other adapter read beside
//!   its stage on the same inputs, feeding nothing; only it is paid. Each
//!   reply's line carries what it read beside each consideration (`held`)
//!   and each disagreed one (`held_disagreed`).
//! - **`rerun`**: the host's graph with the other adapter in place, every
//!   stage downstream re-run on its output, and the host's own graph beside
//!   it (from the store) to count what moved. The line's reply is the
//!   rerun's.
//!
//! Each line also names the mode and the calls answered now by stage
//! (`fresh`). A line already in `--out` is not asked again, so a stopped
//! read resumes. At the end the read's counts ([`bench::Read`], its mode
//! named) are appended to `--ledger` and printed; nothing else is printed
//! but counts.

use std::collections::{BTreeMap, HashSet};
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

use axum::extract::{Extension, State};
use futures::stream::{self, StreamExt};
use oicp_types::consult::{Consideration, ConsultRequest, Facts};
use serde_json::{json, Value};
use sovereign_contracts::principal::{AttachedPrincipal, Principal};

use ceek_serve::compose::compose;
use ceek_serve::consult::bench::{self, Ledger, Mode};
use ceek_serve::consult::facts::{Held, Swap};
use ceek_serve::consult::host::Graph;
use ceek_serve::routes_oicp_identity::Layers;
use ceek_serve::routes_oicp_verify::consult_route::{answer, Answered, Consulting};
use ceek_serve::served;
use ceek_serve::state::{node, AppState, Manifest, ModelClient};

struct Args {
    data_dir: PathBuf,
    embed_model: String,
    requests: PathBuf,
    out: PathBuf,
    ledger: PathBuf,
    jobs: usize,
    swap: Swap,
    mode: Mode,
}

fn args() -> Result<Args, String> {
    let mut it = std::env::args().skip(1);
    let mut flags: BTreeMap<String, String> = BTreeMap::new();
    let mut rest = Vec::new();
    while let Some(a) = it.next() {
        if let Some(flag) = a.strip_prefix("--") {
            let v = it.next().ok_or_else(|| format!("--{flag} needs a value"))?;
            flags.insert(flag.to_string(), v);
        } else {
            rest.push(a);
        }
    }
    let flag = |k: &str| {
        flags
            .get(k)
            .cloned()
            .ok_or_else(|| format!("--{k} is required"))
    };
    let [verb, choice, mode] = rest.as_slice() else {
        return Err(
            "usage: ceek-bench --data-dir DIR --embed-model MODEL --requests FILE \
                    --out FILE --ledger FILE [--jobs N] swap STAGE=ADAPTER hold|rerun"
                .into(),
        );
    };
    if verb != "swap" {
        return Err(format!("ceek-bench: no read {verb:?} (it reads swap)"));
    }
    let (stage, adapter) = choice
        .split_once('=')
        .ok_or_else(|| format!("{choice:?} is not stage=adapter"))?;
    let mode = match mode.as_str() {
        "hold" => Mode::Hold,
        "rerun" => Mode::Rerun,
        other => return Err(format!("no mode {other:?} (hold or rerun)")),
    };
    Ok(Args {
        data_dir: flag("data-dir")?.into(),
        embed_model: flag("embed-model")?,
        requests: flag("requests")?.into(),
        out: flag("out")?.into(),
        ledger: flag("ledger")?.into(),
        jobs: flags
            .get("jobs")
            .map_or(Ok(2), |n| n.parse().map_err(|_| format!("--jobs {n}")))?,
        swap: bench::swap_of(stage.trim(), adapter.trim())?,
        mode,
    })
}

/// A held stage's reading, as a line carries it.
fn held_json(held: &Option<Held>) -> Value {
    match held {
        None => Value::Null,
        Some(Held::Bearing(None)) => json!({"bearing": null}),
        Some(Held::Bearing(Some((b, h)))) => json!({"bearing": b, "holding": h}),
        Some(Held::Source(s)) => json!({"source": s}),
        Some(Held::PRight(p)) => json!({"p_right": p}),
        Some(Held::Verified(v, f)) => json!({"verified": v, "facts": f}),
    }
}

/// Where an item stands: its step and its span.
fn place(c: &Consideration) -> (u64, u64, u64, u64, String) {
    (
        c.step.start,
        c.step.end,
        c.span.start,
        c.span.end,
        c.span.exact.clone(),
    )
}

fn every(a: &Answered) -> impl Iterator<Item = &Consideration> {
    a.response
        .considerations
        .iter()
        .chain(a.response.disagreed.iter())
}

fn add(to: &mut BTreeMap<String, u64>, from: &BTreeMap<String, u64>) {
    for (k, n) in from {
        *to.entry(k.clone()).or_default() += n;
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .init();
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("ceek-bench: {why}");
            ExitCode::from(1)
        }
    }
}

async fn run() -> Result<(), String> {
    let a = args()?;
    let models = ModelClient::resolve()?;
    ceek_serve::routes_oicp_verify::consult_route::declared_loci()?;
    let manifest = Manifest::this_host(ceek_serve::MOUNTS);
    let base = models
        .base
        .clone()
        .map_err(|why| format!("--data-dir needs the model service: {why}"))?;
    let (engine, seed) = compose(
        a.data_dir.clone(),
        &base,
        a.embed_model.clone(),
        &manifest.name,
        models.locus,
    )
    .await?;
    let state = AppState::assemble(
        engine,
        models,
        manifest,
        seed,
        node::NodeSeed {
            client_token: None,
            corpus_principal: None,
            record_fetch: None,
        },
    );
    let consulting = Consulting::from_env()?;
    let Graph::Facts(ports) = consulting.host.graph else {
        return Err("the bench reads the facts profile".into());
    };
    let mut swapped = consulting.clone();
    swapped.host.graph = Graph::Facts(a.swap.into_ports(ports));
    let revs = consulting
        .revs()
        .ok_or("the bench reads the facts profile")?;

    let done: HashSet<String> = std::fs::read_to_string(&a.out)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter_map(|v| v["id"].as_str().map(str::to_string))
        .collect();
    let text = std::fs::read_to_string(&a.requests)
        .map_err(|e| format!("--requests {}: {e}", a.requests.display()))?;
    let mut todo: Vec<(String, ConsultRequest)> = Vec::new();
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let v: Value = serde_json::from_str(line).map_err(|e| format!("--requests: {e}"))?;
        let id = v["id"].as_str().ok_or("--requests: a line with no id")?;
        if done.contains(id) {
            continue;
        }
        let body: ConsultRequest =
            serde_json::from_value(v["body"].clone()).map_err(|e| format!("--requests: {e}"))?;
        todo.push((id.to_string(), body));
    }

    let ask = |c: &Consulting, req: ConsultRequest, hold: Option<Swap>| {
        let layers = Layers {
            consulting: Some(c.clone()),
            ..Layers::default()
        };
        // The caller a loopback process presenting nothing is to the served
        // host (`auth::local_token_layer`): the owner's own tool.
        served::scoped(answer(
            State(state.clone()),
            Some(Extension(AttachedPrincipal(Principal::Anonymous))),
            Some(Extension(c.clone())),
            layers,
            req,
            hold,
        ))
    };
    let (mode, swap) = (a.mode, a.swap);
    let lines = stream::iter(todo)
        .map(|(id, req)| {
            let (consulting, swapped, ask) = (&consulting, &swapped, &ask);
            async move {
                let line = match mode {
                    Mode::Hold => {
                        let got = ask(consulting, req, Some(swap)).await;
                        got.map(|got| {
                            let items: Vec<(Option<Facts>, Option<Held>)> = got
                                .response
                                .considerations
                                .iter()
                                .zip(&got.held)
                                .chain(got.response.disagreed.iter().zip(&got.held_disagreed))
                                .map(|(c, h)| (c.facts.clone(), h.clone()))
                                .collect();
                            let line = json!({"id": id, "mode": "hold",
                                "reply": got.response,
                                "held": got.held.iter().map(held_json).collect::<Vec<_>>(),
                                "held_disagreed": got.held_disagreed.iter().map(held_json).collect::<Vec<_>>(),
                                "fresh": got.fresh});
                            (line, items, None)
                        })
                    }
                    Mode::Rerun => {
                        let base = ask(consulting, req.clone(), None).await;
                        let theirs = ask(swapped, req, None).await;
                        match (base, theirs) {
                            (Ok(base), Ok(theirs)) => {
                                let at: std::collections::HashMap<_, _> =
                                    every(&theirs).map(|c| (place(c), c.facts.clone())).collect();
                                let pairs: Vec<(Option<Facts>, Option<Option<Facts>>)> = every(&base)
                                    .map(|c| (c.facts.clone(), at.get(&place(c)).cloned()))
                                    .collect();
                                let mut fresh = base.fresh.clone();
                                add(&mut fresh, &theirs.fresh);
                                Ok((
                                    json!({"id": id, "mode": "rerun", "reply": theirs.response,
                                        "fresh": theirs.fresh, "base_fresh": base.fresh}),
                                    Vec::new(),
                                    Some(pairs),
                                ))
                            }
                            (Err(r), _) | (_, Err(r)) => Err(r),
                        }
                    }
                };
                (line, id)
            }
        })
        .buffer_unordered(a.jobs.max(1));
    futures::pin_mut!(lines);
    let mut out = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&a.out)
        .map_err(|e| format!("--out {}: {e}", a.out.display()))?;
    let mut held_items: Vec<(Option<Facts>, Option<Held>)> = Vec::new();
    let mut rerun_items: Vec<(Option<Facts>, Option<Option<Facts>>)> = Vec::new();
    let mut fresh: BTreeMap<String, u64> = BTreeMap::new();
    let (mut answered, mut refused) = (0usize, 0usize);
    while let Some((got, id)) = lines.next().await {
        match got {
            Ok((line, items, pairs)) => {
                if let Some(f) = line
                    .get("fresh")
                    .and_then(|f| serde_json::from_value::<BTreeMap<String, u64>>(f.clone()).ok())
                {
                    add(&mut fresh, &f);
                }
                if let Some(f) = line
                    .get("base_fresh")
                    .and_then(|f| serde_json::from_value::<BTreeMap<String, u64>>(f.clone()).ok())
                {
                    add(&mut fresh, &f);
                }
                writeln!(out, "{line}").map_err(|e| format!("--out: {e}"))?;
                held_items.extend(items);
                rerun_items.extend(pairs.into_iter().flatten());
                answered += 1;
            }
            Err(refusal) => {
                refused += 1;
                eprintln!("ceek-bench: {id}: refused ({})", refusal.status());
            }
        }
        eprintln!("ceek-bench: answered {answered}, refused {refused}");
    }
    let read = match a.mode {
        Mode::Hold => bench::held_read(
            "swap",
            a.swap,
            revs,
            held_items.iter().map(|(f, h)| (f.as_ref(), h.as_ref())),
            fresh,
        ),
        Mode::Rerun => bench::rerun_read(
            a.swap,
            revs,
            rerun_items
                .iter()
                .map(|(f, t)| (f.as_ref(), t.as_ref().map(Option::as_ref))),
            fresh,
        ),
    };
    let n = Ledger::at(&a.ledger).record(&read)?;
    println!(
        "{}",
        json!({"read": n, "answered": answered, "refused": refused, "counts": read})
    );
    Ok(())
}
