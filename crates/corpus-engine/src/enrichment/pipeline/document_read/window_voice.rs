// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/corpus-engine/src/enrichment/pipeline/document_read/window_voice.rs@4b029d3d0
//! Who asserts a statement and how its kind grades it, as a window read's
//! claim gives them (`said_by`, `grade`; `window_prompt.md`). Who says a
//! statement is a fact the reader reports, never a condition of writing it: a
//! voice its document does not hold is dropped and the claim kept, and the
//! document's own voice (a narrator, a report) names no speaker.

use serde_json::{Map, Value};
use tracing::debug;

use super::super::validation::speaker_in_body;
use super::particulars::names_of;
use super::text;
use crate::enrichment::atlas::SourceDocument;
use crate::enrichment::ontology::OntologyTypeDecl;
use crate::enrichment::pipeline::pipelines::parse_policy::{validated_choice, ATTR_GRADE};

/// The answer's `said_by` for a statement its document makes in its own voice.
pub(super) const OWN_VOICE: &str = "the document";

/// What became of a claim's `said_by`, counted per window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Voice {
    /// A particular's name or the document's words for who says it, kept.
    Named,
    /// The document says it in its own voice.
    Own,
    /// The answer gave none.
    Unstated,
    /// Words, or every name of a particular, this document does not hold.
    Dropped,
}

/// The speaker a claim keeps for `said_by` in `document`, and which voice it
/// was. The answer offers no particular to cite (offered one, a mail reader
/// minted a person per sender, note 2dde9c77), but a label written anyway
/// reads as the first of its names the document holds; other words are kept
/// as written when it holds them: the check
/// validation makes of every speaker (`speaker_in_body`).
///
/// A role the recipe declares never an entity (`voices.not_entities`: "the
/// narrator", "the poster", "Mr. Speaker") names no one apart from the
/// document: it is the document's own voice. A floor turn opens "Mr.
/// Speaker, I rise", and 443 statements were said by "Mr. Speaker" despite
/// the recipe's guidance, so no member said them (congress-trades-119,
/// 2026-12-08).
pub(super) fn said_by(
    said_by: &Value,
    document: &SourceDocument,
    particulars: &[Value],
    roles: &[String],
) -> (Option<String>, Voice) {
    let words = text(said_by);
    if words.is_empty() {
        return (None, Voice::Unstated);
    }
    let role = |w: &str| {
        roles
            .iter()
            .any(|r| r.trim().eq_ignore_ascii_case(w.trim()))
    };
    if words.eq_ignore_ascii_case(OWN_VOICE) || role(&words) {
        return (None, Voice::Own);
    }
    let names = particulars
        .iter()
        .find(|p| text(&p["ref"]) == words)
        .map_or_else(|| vec![words.clone()], names_of);
    if names.iter().any(|n| role(n)) {
        return (None, Voice::Own);
    }
    match names.into_iter().find(|n| speaker_in_body(document, n)) {
        Some(name) => (Some(name), Voice::Named),
        None => {
            debug!(document = %document.key(), said_by = %words, "document_read/window: a voice this document does not hold is dropped; its claim is kept");
            (None, Voice::Dropped)
        }
    }
}

/// The grade a claim keeps: one of its kind's declared grades, as declared,
/// by the general extractor's rule (`validated_choice`); none when the
/// answer gives none or one the kind does not declare.
pub(super) fn grade(claim: &Value, kind: &OntologyTypeDecl) -> Option<String> {
    let given = claim.get(ATTR_GRADE).filter(|v| !v.is_null())?;
    let mut raw = Map::from_iter([(ATTR_GRADE.to_string(), given.clone())]);
    let mut kept = Map::new();
    validated_choice(&mut raw, &mut kept, ATTR_GRADE, &kind.grades, &kind.name);
    kept.remove(ATTR_GRADE)
        .and_then(|v| v.as_str().map(str::to_string))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::enrichment::atlas::resolution_documents::SectionDocuments;
    use crate::index::EnrichmentChunkRow;
    use serde_json::json;

    /// A declared role (`voices.not_entities`) said by is the document's own
    /// voice, as a name or as a particular named so; other voices are as
    /// before (congress-trades-119, 2026-12-08: "Mr. Speaker, I rise").
    #[test]
    fn a_declared_role_is_the_documents_own_voice() {
        let rows = [EnrichmentChunkRow {
            id: 1,
            content: "Mr. Speaker, I rise in support. As Mara Vell said, it works.".into(),
            title: None,
            url: None,
            metadata_raw: Some("{}".into()),
            source_doc_id: Some("d1".into()),
        }];
        let docs = SectionDocuments::from_chunk_rows([("sec_1", &[1u64][..])], &rows);
        let doc = &docs.documents_for_section("sec_1")[0];
        let roles = vec!["Mr. Speaker".to_string()];
        let particulars = [json!({"ref": "p9", "name": "Mr. Speaker"})];
        assert_eq!(
            said_by(&json!("Mr. Speaker"), doc, &[], &roles),
            (None, Voice::Own)
        );
        assert_eq!(
            said_by(&json!("p9"), doc, &particulars, &roles),
            (None, Voice::Own)
        );
        assert_eq!(
            said_by(&json!("Mr. Speaker"), doc, &[], &[]),
            (Some("Mr. Speaker".into()), Voice::Named)
        );
        assert_eq!(
            said_by(&json!("Mara Vell"), doc, &[], &roles),
            (Some("Mara Vell".into()), Voice::Named)
        );
    }
}
