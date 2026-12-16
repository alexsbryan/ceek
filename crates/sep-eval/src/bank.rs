// SPDX-License-Identifier: AGPL-3.0-or-later
//! The bank: its questions, expected facts and expected sources, and the
//! hash of the file it was read from. The bank's identity goes into every run
//! record, so a run names the exact questions it was scored against.

use std::collections::BTreeSet;
use std::path::Path;

use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub struct Bank {
    pub bank: BankMeta,
    #[serde(default)]
    pub questions: Vec<Question>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BankMeta {
    pub name: String,
    pub corpus: String,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Question {
    pub id: String,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub subject: Option<String>,
    pub question: String,
    #[serde(default)]
    pub expected_facts: Vec<String>,
    #[serde(default)]
    pub expected_sources: Vec<String>,
    #[serde(default)]
    pub notes: Option<String>,
}

/// A bank as read from disk, with the hash of the exact file bytes it came from.
#[derive(Debug, Clone)]
pub struct LoadedBank {
    pub bank: Bank,
    pub sha: String,
}

/// Read and check a bank. A question id may appear once, and every question
/// needs at least one expected fact: a question with none could never be scored.
pub fn load(path: &Path) -> Result<LoadedBank, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let bank: Bank = toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut seen = BTreeSet::new();
    for q in &bank.questions {
        if !seen.insert(q.id.as_str()) {
            return Err(format!("duplicate question id `{}`", q.id));
        }
        if q.expected_facts.is_empty() {
            return Err(format!("question `{}` has no expected facts", q.id));
        }
    }
    Ok(LoadedBank {
        bank,
        sha: kernel_types::ContentHash::of_str(&text).to_hex(),
    })
}
