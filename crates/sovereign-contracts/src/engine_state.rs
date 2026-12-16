// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai shared/crates/sovereign-contracts/src/engine_state.rs@4b029d3d0
//! The serve loopback's phase timer — where a loopback request's time
//! goes, at `debug`.
// CUT from 149 lines: the daemon's served-state wire (EngineState,
// ServedSelf, DeviceMemoryReading, EngineReloaded and their model-family /
// slot / edit-slot references) is not in the slice — nothing the build row
// reaches names it. `Lap` — the phase timer `oicp-client`'s embed and chat
// paths start — and its tracing target are the items the closure reaches,
// and they are self-contained (serde + std).
/// The one tracing target for per-request timing across the serve loopback,
/// both sides (serve's handlers and the daemon's loopback client), at `debug`:
/// `RUST_LOG=serve_latency=debug` shows where a loopback request's time goes
/// (phase-b-25, attributing the loopback's first-token cost).
pub const LATENCY_TARGET: &str = "serve_latency";

/// One request's stopwatch. `mark` emits a `debug` event under
/// [`LATENCY_TARGET`] with the microseconds since `start`; `first` does so
/// only the first time a phase is reached (a stream's first frame).
#[derive(Debug)]
pub struct Lap {
    side: &'static str,
    op: &'static str,
    started: std::time::Instant,
    seen: std::sync::Mutex<Vec<&'static str>>,
}

impl Lap {
    /// Start timing `op` (`chat`, `embed`) on `side` (`serve`, `client`).
    pub fn start(side: &'static str, op: &'static str) -> Self {
        Self {
            side,
            op,
            started: std::time::Instant::now(),
            seen: std::sync::Mutex::new(Vec::new()),
        }
    }

    /// Emit `phase` with the microseconds since start.
    pub fn mark(&self, phase: &'static str) {
        let us = self.started.elapsed().as_micros() as u64;
        tracing::debug!(target: LATENCY_TARGET, side = self.side, op = self.op, phase, us, "lap");
    }

    /// [`Lap::mark`], the first time `phase` is reached only.
    pub fn first(&self, phase: &'static str) {
        let mut seen = self.seen.lock().unwrap_or_else(|p| p.into_inner());
        if !seen.contains(&phase) {
            seen.push(phase);
            drop(seen);
            self.mark(phase);
        }
    }
}
