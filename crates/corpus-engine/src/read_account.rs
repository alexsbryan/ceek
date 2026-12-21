// SPDX-License-Identifier: AGPL-3.0-or-later
//! The reader's account of each document, as published layers carry it
//! (docs/OPEN_LAYERS.md section 9, "The reader's account").
//!
//! An answer says what was searched: which documents a reader judged, so a
//! question no claim answers is `searched, not found` and not `not searched`.
//! That is derived from the reader's verdict on each document, which a build
//! keeps in its Phase 1 cache and published layers did not carry: a record
//! installed from layers counted 0 documents searched and answered `not
//! searched` where the store it was published from said `searched, not
//! found` (wessex-hoard-read, 2026-12-20).
//!
//! The cache cannot be published as it is. It holds every claim the reader
//! wrote, the ones that were refused and each refusal's reason: text the
//! claims layer does not publish. The account is the part the coverage
//! derivation reads (`resolution_attest::ReadDocuments::from_sections`) and
//! nothing else: each section's id and depth and, for a section read
//! document by document, each document's id and one of four verdict words.
//! Every type here refuses a field it does not name, so a claim cannot ride
//! in.

use std::path::Path;

use serde::{Deserialize, Serialize};
use understanding_vocab::taxonomy::EnrichmentDepth;

use crate::enrichment::pipeline::document_read::{
    DocumentRead, DocumentReadOutcome, DocumentReadStatus,
};
use crate::enrichment::pipeline::phase_cache::PhaseCache;
use crate::enrichment::pipeline::{Phase1Output, PipelinePhase, SectionExtraction};
use crate::error::{Error, Result};

/// The manifest layer the account is published under.
pub const LAYER: &str = "account";

/// Where a package keeps the account: beside the families, not one.
pub const ACCOUNT_DIR: &str = "ontology/account";

/// The account's file, in a package and in an installed record's `atlas/`.
pub const ACCOUNT_FILE: &str = "read-account.json";

/// The reader's verdict on each document it was given, with none of its
/// words.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ReadAccount {
    pub layout: u32,
    /// The model the read was stamped with, when it was stamped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reader_model: Option<String>,
    pub sections: Vec<AccountSection>,
}

/// One section the reader was given.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct AccountSection {
    pub section_id: String,
    pub enrichment_depth: EnrichmentDepth,
    /// The verdict on each document, for a section read document by
    /// document; absent for a section read whole or not read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub documents: Option<Vec<AccountDocument>>,
}

/// One document's verdict.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct AccountDocument {
    pub document_id: String,
    pub status: DocumentReadStatus,
}

impl ReadAccount {
    pub const LAYOUT: u32 = 1;

    /// The account of `sections`, as a resolve was given them.
    pub fn of_sections(sections: &[SectionExtraction], reader_model: Option<String>) -> Self {
        Self {
            layout: Self::LAYOUT,
            reader_model,
            sections: sections
                .iter()
                .map(|s| AccountSection {
                    section_id: s.section_id.clone(),
                    enrichment_depth: s.enrichment_depth,
                    documents: s.document_read.as_ref().map(|read| {
                        read.documents
                            .iter()
                            .map(|d| AccountDocument {
                                document_id: d.document_id.clone(),
                                status: d.status,
                            })
                            .collect()
                    }),
                })
                .collect(),
        }
    }

    /// The account of the read a build's Phase 1 cache holds (`cache_dir`
    /// is the corpus's `enrichment/<corpus>/cache`). `None` when there is no
    /// cache: the record was built with no reader, or the cache is gone.
    pub fn of_cache(cache_dir: &Path) -> Result<Option<Self>> {
        let cache = PhaseCache::new(cache_dir);
        let read: Option<Phase1Output> = cache
            .read(PipelinePhase::Questions)
            .map_err(|e| Error::InvalidInput(format!("reading the Phase 1 cache: {e}")))?;
        Ok(read.map(|p| {
            let sections: Vec<SectionExtraction> = p
                .questions_by_chapter
                .iter()
                .filter_map(|c| c.section_extraction.clone())
                .collect();
            Self::of_sections(&sections, cache.stamped_model(PipelinePhase::Questions))
        }))
    }

    /// The account an installed record holds, restored from its layers into
    /// `atlas_dir`. `None` when the layers carried none.
    pub fn restored(atlas_dir: &Path) -> Result<Option<Self>> {
        let path = atlas_dir.join(ACCOUNT_FILE);
        if !path.is_file() {
            return Ok(None);
        }
        let account: Self = serde_json::from_slice(&std::fs::read(&path)?)
            .map_err(|e| Error::InvalidInput(format!("{}: {e}", path.display())))?;
        if account.layout != Self::LAYOUT {
            return Err(Error::InvalidInput(format!(
                "{}: layout {} is not one this build reads ({})",
                path.display(),
                account.layout,
                Self::LAYOUT
            )));
        }
        Ok(Some(account))
    }

    /// The sections with each document's verdict and no claim: what the
    /// coverage derivation is given in place of the Phase 1 cache's.
    pub fn sections(&self) -> Vec<SectionExtraction> {
        self.sections
            .iter()
            .map(|s| SectionExtraction {
                section_id: s.section_id.clone(),
                enrichment_depth: s.enrichment_depth,
                document_read: s.documents.as_ref().map(|documents| DocumentRead {
                    contract_fingerprint: String::new(),
                    context_fingerprint: String::new(),
                    documents: documents
                        .iter()
                        .map(|d| DocumentReadOutcome {
                            document_id: d.document_id.clone(),
                            status: d.status,
                            reason: None,
                            claims: Vec::new(),
                            refused: Vec::new(),
                            particulars: Vec::new(),
                        })
                        .collect(),
                    subjects: Default::default(),
                }),
                ..Default::default()
            })
            .collect()
    }

    /// How many documents the account gives a verdict on.
    pub fn documents(&self) -> usize {
        let mut ids: Vec<&str> = self
            .sections
            .iter()
            .flat_map(|s| s.documents.iter().flatten())
            .map(|d| d.document_id.as_str())
            .collect();
        ids.sort_unstable();
        ids.dedup();
        ids.len()
    }

    /// How many documents a reader judged (`read` or `nothing_applicable`).
    pub fn judged(&self) -> usize {
        let mut ids: Vec<&str> = self
            .sections
            .iter()
            .flat_map(|s| s.documents.iter().flatten())
            .filter(|d| {
                matches!(
                    d.status,
                    DocumentReadStatus::Read | DocumentReadStatus::NothingApplicable
                )
            })
            .map(|d| d.document_id.as_str())
            .collect();
        ids.sort_unstable();
        ids.dedup();
        ids.len()
    }

    pub fn to_json(&self) -> Result<Vec<u8>> {
        let mut bytes = serde_json::to_vec_pretty(self)
            .map_err(|e| Error::InvalidInput(format!("the reader's account: {e}")))?;
        bytes.push(b'\n');
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::enrichment::atlas::resolution_attest::ReadDocuments;

    /// A Phase 1 cache as a document reader writes it, with words a reader
    /// adds: a chapter's questions and framing, a verdict's reason.
    fn cache(dir: &Path) {
        let read = serde_json::json!({
            "schema_version": 1,
            "pipeline_id": "atlas",
            "written_at": "2026-12-20T00:00:00Z",
            "questions_by_chapter": [{
                "chapter_id": "sec-1",
                "questions": ["QUESTION WORDS the reader raised?"],
                "reveals": "FRAMING WORDS",
                "section_extraction": {
                    "section_id": "sec-1",
                    "enrichment_depth": "extracted",
                    "document_read": {
                        "contract_fingerprint": "abc",
                        "context_fingerprint": "def",
                        "documents": [
                            {"document_id": "doc-a", "status": "read"},
                            {"document_id": "doc-b", "status": "nothing_applicable"},
                            {"document_id": "doc-c", "status": "could_not_judge",
                             "reason": "REASON WORDS the reader gave"},
                            {"document_id": "doc-d", "status": "not_read"}
                        ]
                    }
                }
            }]
        });
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("questions.json"), read.to_string()).unwrap();
        std::fs::write(dir.join("questions.model.json"), r#"{"model":"a-reader"}"#).unwrap();
    }

    #[test]
    fn the_account_holds_ids_and_verdict_words_and_none_of_the_readers_text() {
        let dir = tempfile::tempdir().unwrap();
        cache(dir.path());
        let account = ReadAccount::of_cache(dir.path()).unwrap().expect("a cache");
        assert_eq!(account.reader_model.as_deref(), Some("a-reader"));
        assert_eq!((account.documents(), account.judged()), (4, 2));
        let text = String::from_utf8(account.to_json().unwrap()).unwrap();
        for words in [
            "QUESTION WORDS",
            "FRAMING WORDS",
            "REASON WORDS",
            "abc",
            "def",
        ] {
            assert!(
                !text.contains(words),
                "the account carries {words:?}: {text}"
            );
        }
        // Every string in it is an id, a verdict word, a depth or the model.
        fn strings(v: &serde_json::Value, out: &mut Vec<String>) {
            match v {
                serde_json::Value::String(s) => out.push(s.clone()),
                serde_json::Value::Array(a) => a.iter().for_each(|x| strings(x, out)),
                serde_json::Value::Object(o) => o.values().for_each(|x| strings(x, out)),
                _ => {}
            }
        }
        let mut found = Vec::new();
        strings(&serde_json::from_str(&text).unwrap(), &mut found);
        found.sort();
        found.dedup();
        assert_eq!(
            found,
            [
                "a-reader",
                "could_not_judge",
                "doc-a",
                "doc-b",
                "doc-c",
                "doc-d",
                "extracted",
                "not_read",
                "nothing_applicable",
                "read",
                "sec-1"
            ]
        );
    }

    #[test]
    fn the_account_gives_the_coverage_derivation_what_the_cache_gave_it() {
        let dir = tempfile::tempdir().unwrap();
        cache(dir.path());
        let cached: Phase1Output = PhaseCache::new(dir.path())
            .read(PipelinePhase::Questions)
            .unwrap()
            .unwrap();
        let sections: Vec<SectionExtraction> = cached
            .questions_by_chapter
            .iter()
            .filter_map(|c| c.section_extraction.clone())
            .collect();
        let account = ReadAccount::of_cache(dir.path()).unwrap().unwrap();
        // Written and read back, as a publish and an install do.
        let atlas = dir.path().join("atlas");
        std::fs::create_dir_all(&atlas).unwrap();
        std::fs::write(atlas.join(ACCOUNT_FILE), account.to_json().unwrap()).unwrap();
        let restored = ReadAccount::restored(&atlas).unwrap().expect("restored");
        assert_eq!(restored, account);
        let (from_account, from_cache) = (
            ReadDocuments::from_sections(&restored.sections()),
            ReadDocuments::from_sections(&sections),
        );
        for doc in ["doc-a", "doc-b", "doc-c", "doc-d", "doc-never-given"] {
            assert_eq!(
                from_account.verdict("sec-1", doc),
                from_cache.verdict("sec-1", doc),
                "{doc}"
            );
        }
        assert_eq!(from_account.verdict("sec-1", "doc-a"), "read");
        assert_eq!(from_account.verdict("sec-1", "doc-c"), "could not judge");
        // A field the account does not name is refused, not carried.
        let with_text = String::from_utf8(account.to_json().unwrap())
            .unwrap()
            .replacen("\"status\"", "\"reason\": \"words\", \"status\"", 1);
        std::fs::write(atlas.join(ACCOUNT_FILE), with_text).unwrap();
        let refused = ReadAccount::restored(&atlas).unwrap_err().to_string();
        assert!(refused.contains("unknown field `reason`"), "{refused}");
        // No cache, no account.
        assert!(ReadAccount::of_cache(&dir.path().join("none"))
            .unwrap()
            .is_none());
        assert!(ReadAccount::restored(&dir.path().join("none"))
            .unwrap()
            .is_none());
    }
}
