// SPDX-License-Identifier: AGPL-3.0-or-later
//! The filter pipeline's tally: how many documents it saw, kept and dropped,
//! and which filter rejected them, so a recipe's scope says what it cost
//! (recipe hardening, 2026-11-07: "it must count and report what it
//! dropped"). Atomic, because `accept` is `&self` and the pipeline is shared
//! with the iterator that wraps the extractor.

use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};

use super::ComposeMode;

#[derive(Debug, Default)]
pub(super) struct Counts {
    seen: AtomicU64,
    kept: AtomicU64,
    rejected: Vec<AtomicU64>,
}

impl Counts {
    pub(super) fn new(children: usize) -> Self {
        Self {
            seen: AtomicU64::new(0),
            kept: AtomicU64::new(0),
            rejected: (0..children).map(|_| AtomicU64::new(0)).collect(),
        }
    }

    pub(super) fn rejected_by(&self, child: usize) {
        if let Some(c) = self.rejected.get(child) {
            c.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub(super) fn saw(&self, kept: bool) {
        self.seen.fetch_add(1, Ordering::Relaxed);
        if kept {
            self.kept.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub(super) fn report(&self, descriptions: &[String], mode: ComposeMode) -> FilterReport {
        FilterReport {
            seen: self.seen.load(Ordering::Relaxed),
            kept: self.kept.load(Ordering::Relaxed),
            mode,
            by_filter: descriptions
                .iter()
                .zip(&self.rejected)
                .map(|(d, c)| (d.clone(), c.load(Ordering::Relaxed)))
                .collect(),
        }
    }
}

/// What a filter pipeline saw and kept. `by_filter` counts, per filter, the
/// documents it rejected when it was asked: under `mode = "all"` a document
/// is asked of the filters in order until one rejects it, under `"any"`
/// until one accepts it, so a later filter is not asked about every one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilterReport {
    pub seen: u64,
    pub kept: u64,
    pub mode: ComposeMode,
    pub by_filter: Vec<(String, u64)>,
}

impl FilterReport {
    pub fn dropped(&self) -> u64 {
        self.seen - self.kept
    }
}

impl fmt::Display for FilterReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "filter kept {} and dropped {} of {} documents (mode {})",
            self.kept,
            self.dropped(),
            self.seen,
            match self.mode {
                ComposeMode::Any => "any",
                ComposeMode::All => "all",
            }
        )?;
        for (description, rejected) in &self.by_filter {
            write!(f, "; {description}: rejected {rejected}")?;
        }
        Ok(())
    }
}
