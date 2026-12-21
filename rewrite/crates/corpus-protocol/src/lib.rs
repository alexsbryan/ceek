//! The entire shared surface. There is no writable corpus handle here.
#![forbid(unsafe_code)]
#![no_std]
extern crate alloc;

use alloc::collections::BTreeMap;
use alloc::{string::String, vec::Vec};
use serde::{Deserialize, Serialize};

pub const VERSION: u32 = 1;
#[derive(Debug, thiserror::Error)]
pub enum Refusal {
    #[error("unknown field: {0}")]
    Unknown(String),
    #[error("cannot reopen citation: {0}")]
    Citation(String),
    #[error("snapshot mismatch")]
    Snapshot,
    #[error("{0}")]
    Invalid(String),
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CorpusRef {
    pub version: u32,
    pub corpus: String,
    pub revision: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Custody {
    Public,
    Personal,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Document {
    pub id: String,
    pub origin: String,
    pub custody: Custody,
    pub metadata: BTreeMap<String, String>,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Query {
    pub field: String,
    pub subject: Option<String>,
    pub value: Option<String>,
}
impl Query {
    pub fn field(name: &str) -> Self {
        Self {
            field: name.into(),
            subject: None,
            value: None,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fact {
    pub subject: String,
    pub field: String,
    pub value: String,
}

/// Half-open Unicode scalar offsets into one exact document revision.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Citation {
    pub at: CorpusRef,
    pub document: String,
    pub record_hash: String,
    pub start: usize,
    pub end: usize,
    pub quote_hash: String,
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Row {
    pub fact: Fact,
    pub cite: Citation,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Passage {
    pub quote: String,
    pub origin: String,
    pub text_hash: String,
    pub custody: Custody,
    /// A matching model proposal cannot independently establish support.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_reader: Option<String>,
    pub facts: Vec<Fact>,
    /// Different values contradict one another only for these fields.
    pub single_valued: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Coverage {
    pub reader: Option<String>,
    pub scope: String,
    pub examined: Vec<String>,
    pub missing: Vec<String>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Status {
    Stated,
    Disputed,
    SearchedNotFound,
    NotSearched,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answer {
    pub at: CorpusRef,
    pub status: Status,
    pub rows: Vec<Row>,
    pub coverage: Coverage,
}

/// Implemented by an already opened immutable snapshot.
pub trait Read {
    fn reference(&self) -> &CorpusRef;
    fn query(&self, q: &Query) -> Result<Answer, Refusal>;
    fn reopen(&self, pin: &Citation) -> Result<Passage, Refusal>;
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CitationCheck {
    Reopened,
    Invalid(String),
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SemanticSupport {
    Unassessed,
    Supported,
    Contradicted,
    Unknown,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Verification {
    pub citation: CitationCheck,
    pub support: SemanticSupport,
}
