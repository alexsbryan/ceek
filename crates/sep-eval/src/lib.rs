// SPDX-License-Identifier: AGPL-3.0-or-later
//! The bench core (docs/SEP_EVAL_PLAN.md). A bank of questions with expected
//! facts and sources, the strict scorers, and the replay that scores a saved
//! run's answers with no model. The SEP eval is the first bank loaded here;
//! another bank with the same shape runs on the same code.

pub mod answer;
pub mod bank;
pub mod judge;
pub mod replay;
pub mod retrieval;
pub mod score;
