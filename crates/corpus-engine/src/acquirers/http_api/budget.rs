// SPDX-License-Identifier: AGPL-3.0-or-later
//! `[acquire] daily_request_budget`: the requests a pull may send in any 24
//! hours (operator Addition, 2026-11-07, third batch; RECIPES.md gap 7). A
//! CourtListener key allows 125 a day on a rolling window, so the full
//! Supreme Court pull takes weeks; without a budget each day's run spent its
//! allowance and failed on a 429 it could not wait out.
//!
//! Every request sent counts, retries and links included, and is kept with
//! its time in `_budget.json` beside the journal, so a later run knows what
//! the last 24 hours spent. When the budget is spent the pull stops before
//! the next request, naming when the window frees one; the pages and
//! related resources that landed are kept, so the next run resumes there.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

/// The window a budget counts over.
pub(super) const WINDOW_SECS: i64 = 24 * 60 * 60;

#[derive(Debug, Default, Serialize, Deserialize)]
struct Spent {
    /// Unix seconds of each request sent within the window.
    sent: Vec<i64>,
}

/// A request budget over a rolling 24 hours, kept on disk.
#[derive(Debug)]
pub(super) struct Budget {
    limit: u32,
    path: PathBuf,
    spent: Mutex<Spent>,
}

impl Budget {
    pub(super) fn load(limit: u32, out_dir: &Path) -> Self {
        let path = out_dir.join("_budget.json");
        let spent = std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Self {
            limit,
            path,
            spent: Mutex::new(spent),
        }
    }

    /// Take one request from the budget at `now` (unix seconds), or the
    /// refusal naming when the window frees one.
    pub(super) fn take(&self, now: i64) -> Result<()> {
        let mut spent = self
            .spent
            .lock()
            .map_err(|_| Error::Recipe("http_api: the request budget's lock is poisoned".into()))?;
        spent.sent.retain(|t| now - t < WINDOW_SECS);
        if spent.sent.len() as u64 >= u64::from(self.limit) {
            let oldest = spent.sent.iter().min().copied().unwrap_or(now);
            let free_at = chrono::DateTime::from_timestamp(oldest + WINDOW_SECS, 0)
                .map(|t| t.format("%Y-%m-%d %H:%M UTC").to_string())
                .unwrap_or_else(|| "a later run".into());
            return Err(Error::Recipe(format!(
                "http_api: the daily request budget is spent ({} requests in the last 24 hours, \
                 daily_request_budget = {}); the pull stops here, with every page and related \
                 resource that landed kept, and a run after {free_at} resumes at the next one",
                spent.sent.len(),
                self.limit
            )));
        }
        spent.sent.push(now);
        let bytes = serde_json::to_vec(&*spent).map_err(|e| Error::Serialization(e.to_string()))?;
        let part = self.path.with_extension("json.part");
        std::fs::write(&part, bytes)?;
        std::fs::rename(&part, &self.path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_budget_frees_a_request_a_day_after_it_was_sent() {
        let dir = tempfile::tempdir().unwrap();
        let b = Budget::load(2, dir.path());
        b.take(1_000).unwrap();
        b.take(2_000).unwrap();
        let err = b.take(3_000).unwrap_err().to_string();
        assert!(err.contains("budget is spent"), "{err}");
        // Kept on disk: a second run sees what the first spent.
        let again = Budget::load(2, dir.path());
        assert!(again.take(3_000).is_err());
        again.take(1_000 + WINDOW_SECS).unwrap();
    }
}
