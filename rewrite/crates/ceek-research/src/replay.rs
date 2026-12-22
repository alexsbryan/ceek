//! Rebuild a saved run from its pinned port and trusted plan.
use crate::{Plan, ResearchPort, Run};
use alloc::format;
use corpus_protocol::Refusal;

impl Run {
    /// Check a saved run against its expected plan and pinned snapshot.
    ///
    /// The run's charter must match `expected` and the port's pin. Every
    /// committed round is reconstructed from the port with [`Run::begin`] and
    /// [`Run::advance`], including each follow-up query's trigger, order, limit
    /// and committed result, then the whole value — rounds, claims, gaps,
    /// budgets and finished state — is compared. A paused run must be an exact
    /// prefix of that reconstruction; a finished run must reconstruct
    /// completely. Saved claims and gaps are compared, never used as evidence.
    ///
    /// ```compile_fail,E0432
    /// use ceek_corpus::Store;
    /// ```
    pub fn verify(&self, port: &impl ResearchPort, expected: &Plan) -> Result<(), Refusal> {
        if port.reference() != &self.charter.at {
            return Err(Refusal::Snapshot);
        }
        if &self.charter.plan != expected {
            return Err(Refusal::Invalid("plan mismatch".into()));
        }
        let mut rebuilt = Self::begin(port, expected.clone())?;
        if rebuilt.charter != self.charter {
            return Err(Refusal::Invalid("charter mismatch".into()));
        }
        for (index, saved) in self.rounds.iter().enumerate() {
            if rebuilt.finished {
                return Err(Refusal::Invalid(format!(
                    "run has extra round {}",
                    index + 1
                )));
            }
            rebuilt.advance(port)?;
            if rebuilt.rounds.last() != Some(saved) {
                return Err(Refusal::Invalid(format!(
                    "round {} does not match replay",
                    index + 1
                )));
            }
        }
        if rebuilt != *self {
            return Err(Refusal::Invalid("run state does not match replay".into()));
        }
        Ok(())
    }
}
