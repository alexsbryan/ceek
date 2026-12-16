// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/corpus-engine/src/enrichment/pipeline/document_read/cache_reuse_tests.rs@4b029d3d0
//! A cached document read is replayed only while author, body and READ
//! contract are unchanged.

use super::*;

#[tokio::test]
async fn resume_dispatches_only_the_changed_window_and_finalizes_both_reads() {
    use crate::enrichment::atlas::resolution::{
        resolve_entities_and_events_with, resolve_step_3b_with,
    };
    use crate::enrichment::atlas::resolution_ontology::ResolutionPolicy;
    use crate::enrichment::atlas::resolution_records::{resolve_declared_types, BuildAtoms};
    use crate::enrichment::atlas::resolution_rules::PIN_ATTRIBUTE;
    use crate::enrichment::atlas::resolve_records::{Answerer, DocumentResolution};
    use crate::enrichment::atlas::{DocumentMetadata, DocumentTexts};
    use crate::enrichment::pipeline::{collapse_phase1_checkpoint, ChapterSelection};
    use corpus_index::index::{CorpusIndex, DocSource, DocumentInput, TextWriter};

    let stable = "uv Issue 842 is tracked by the release team.";
    let old = "uv Issue 842 is waiting for review.";
    let updated = "uv Issue 842 has passed review.";
    let window = |id: &str, text: &str, revision: &str| {
        let metadata = json!({"revision":revision});
        let rows = [row(1, id, text, &metadata.to_string())];
        let docs = SectionDocuments::from_chunk_rows([("sec_1", &[1_u64][..])], &rows)
            .with_texts(&DocumentTexts::from([(id.into(), text.into())]))
            .with_metadata(&DocumentMetadata::from([(
                id.into(),
                metadata.as_object().unwrap().clone(),
            )]));
        let mut chapter = input_chapter(&rows);
        chapter.chapter_id = id.into();
        chapter.source_documents = docs.documents_for_section("sec_1").to_vec();
        chapter
    };
    let answer = |quote| {
        json!({
            "particulars": [{"ref":"p1", "type":"case", "name":"issue 842",
                "fields":{"number":{"value":"842", "quote":"Issue 842"},
                          "project":{"value":"uv", "quote":"uv Issue 842"}}}],
            "claims": [{"kind":"membership", "about":"p1", "document":"d1", "quote":quote,"fields":{}}],
        })
    };
    let stable_window = window("stable", stable, "s1");
    let before = [stable_window.clone(), window("changing", old, "a")];
    let after = [stable_window, window("changing", updated, "b")];
    let temp = tempfile::tempdir().unwrap();
    let policies = policies();
    let (asker, first_calls) = scripted(vec![answer(stable), answer(old)]);
    let original = reader_runner(temp.path(), &policies, asker, false)
        .phase_1_extract_questions(&before, &ChapterSelection::Full, |_| {})
        .await
        .unwrap();
    assert!(original.failures.is_empty(), "{:?}", original.failures);
    assert_eq!(calls(&first_calls), 2);
    let checkpoint = |extracted: crate::enrichment::pipeline::ExtractedQuestion| {
        Phase1CheckpointEntry::Success {
            chapter_id: extracted.chapter_id.clone(),
            extracted,
        }
    };
    let mut entries: Vec<_> = original
        .output
        .questions_by_chapter
        .into_iter()
        .map(checkpoint)
        .collect();
    let done = checkpoint_processed_ids(&entries, &after, &policies);
    assert_eq!(done, ["stable".to_string()].into_iter().collect());
    let remaining = after
        .iter()
        .filter(|w| !done.contains(&w.chapter_id))
        .map(|w| w.chapter_id.clone())
        .collect();
    let (asker, update_calls) = scripted(vec![answer(updated)]);
    let fresh = reader_runner(temp.path(), &policies, asker, false)
        .phase_1_extract_questions(&after, &ChapterSelection::Subset(remaining), |_| {})
        .await
        .unwrap();
    assert!(fresh.failures.is_empty(), "{:?}", fresh.failures);
    {
        let prompts = update_calls.lock().unwrap();
        assert_eq!(prompts.len(), 1);
        assert!(prompts[0].user.contains(updated));
        assert!(!prompts[0].user.contains(stable));
    }
    entries.extend(
        fresh
            .output
            .questions_by_chapter
            .into_iter()
            .map(checkpoint),
    );
    validate_checkpoint(&entries, &after, &policies).unwrap();
    let (promoted, failures) = collapse_phase1_checkpoint(entries);
    assert!(failures.is_empty());
    assert_eq!(promoted.len(), 2);
    let serialized = serde_json::to_string(&promoted).unwrap();
    assert!(serialized.contains(stable));
    assert!(serialized.contains(updated));
    assert!(!serialized.contains(old));

    let sections: Vec<_> = promoted
        .into_iter()
        .map(|x| x.section_extraction.unwrap())
        .collect();
    let policy = ResolutionPolicy::new(&policies);
    let embed: crate::types::EmbedFn = std::sync::Arc::new(|_| Box::pin(async { Ok(vec![1.0]) }));
    let mut entities = resolve_entities_and_events_with(&sections, &embed, &policy, Vec::new())
        .await
        .unwrap();
    let mut resolved =
        resolve_step_3b_with(&sections, &entities.entities, &entities.events, &policy).unwrap();
    let rows = [
        row(1, "stable", stable, r#"{"revision":"s1"}"#),
        row(2, "changing", updated, r#"{"revision":"b"}"#),
    ];
    let documents = SectionDocuments::from_chunk_rows(
        [("stable", &[1_u64][..]), ("changing", &[2_u64][..])],
        &rows,
    );
    // 3b leaves declared subjects for the identity pass, as in the build driver.
    let mut atoms = BuildAtoms {
        entities: &mut entities.entities,
        events: &mut entities.events,
        states: &mut resolved.states,
        relations: &mut resolved.relations,
        claims: &mut resolved.claims,
        argument_reconstructions: &mut resolved.argument_reconstructions,
        positions: &mut Vec::new(),
        oppositions: &mut Vec::new(),
        edges: &mut resolved.edges,
        trajectories: &mut resolved.trajectories,
    };
    let (_, identity_failures) = resolve_declared_types(
        &mut atoms,
        &documents,
        &Default::default(),
        &policies,
        "reuse-fixture",
        None,
        Answerer::Proposed,
        &mut |_: &str, _: &DocumentResolution| {},
    )
    .await;
    assert_eq!(resolved.claims.len(), 2, "{:?}", resolved.failures);
    let subject = resolved.claims[0]
        .subject
        .as_ref()
        .unwrap_or_else(|| panic!("unresolved subject: {identity_failures:?}"));
    assert_eq!(resolved.claims[1].subject.as_ref(), Some(subject));
    let index = CorpusIndex::create(
        &temp.path().join("current"),
        "reuse",
        "reuse",
        "mock",
        1,
        false,
        "CC0",
    )
    .await
    .unwrap();
    let cases = [("stable", stable, "s1"), ("changing", updated, "b")];
    let mut writer = TextWriter::open(&index, "fixture", true).await.unwrap();
    for (source_id, text, revision) in cases {
        writer
            .store_document(DocumentInput {
                text,
                source_id,
                ordinal: 0,
                source: &DocSource::Hashed {
                    sha256: kernel_types::Sha256Hash::of_str(text),
                    extractor: "fixture".into(),
                },
                metadata: Some(json!({"revision":revision}).to_string().into()),
                title: None,
                url: None,
            })
            .unwrap();
    }
    writer.flush(&index).await.unwrap();
    for (source, text, revision) in cases {
        let claim = resolved
            .claims
            .iter()
            .find(|claim| claim.quotable_excerpt.as_deref() == Some(text))
            .unwrap();
        let pin = &claim.attributes[PIN_ATTRIBUTE];
        assert_eq!(pin["document"], source);
        assert_eq!(pin["revision"], revision);
        assert_eq!(pin["start"], 0);
        assert_eq!(pin["end"], text.chars().count());
        assert_eq!(
            pin["text_sha256"],
            kernel_types::Sha256Hash::of_str(text).to_hex()
        );
        let digest =
            kernel_types::Sha256Hash::from_hex(pin["text_sha256"].as_str().unwrap()).unwrap();
        let record = index
            .exact_document_for(
                &digest,
                pin["document"].as_str().unwrap(),
                pin["ordinal"].as_u64().unwrap_or(0) as u32,
                pin["record_sha256"].as_str().unwrap(),
            )
            .await
            .unwrap()
            .unwrap()
            .expect("exact record exists");
        let metadata: Value = serde_json::from_str(record.metadata.as_deref().unwrap()).unwrap();
        assert_eq!(metadata["revision"], revision);
        let stored = index.text(&digest).await.unwrap().unwrap();
        let reopened: String = stored
            .text
            .chars()
            .skip(pin["start"].as_u64().unwrap() as usize)
            .take((pin["end"].as_u64().unwrap() - pin["start"].as_u64().unwrap()) as usize)
            .collect();
        assert_eq!(reopened, text);
    }
}

#[tokio::test]
async fn cached_document_read_replays_without_calling_inference() {
    use std::sync::Arc;

    let rows = [row(
        1,
        "doc-a",
        "Issue 842 was closed by pull request #1380.",
        r#"{"author":"Alice"}"#,
    )];
    let chapter = input_chapter(&rows);
    let policies = policies();
    let temp = tempfile::tempdir().unwrap();
    let (first_chat, prompts) = counted();
    reader_runner(temp.path(), &policies, first_chat, true)
        .phase_1_extract_questions(
            &[chapter.clone()],
            &crate::enrichment::pipeline::ChapterSelection::Full,
            |_| {},
        )
        .await
        .unwrap();
    assert_eq!(calls(&prompts), 1);

    let panic_chat: crate::types::InferenceFn =
        Arc::new(|_, _| panic!("identical accountable read must use the section cache"));
    let replay = reader_runner(temp.path(), &policies, panic_chat, true)
        .phase_1_extract_questions(
            &[chapter],
            &crate::enrichment::pipeline::ChapterSelection::Full,
            |_| {},
        )
        .await
        .unwrap();
    assert_eq!(replay.output.questions_by_chapter.len(), 1);
    assert_eq!(calls(&prompts), 1);

    let mut identity_policy = policies.clone();
    identity_policy
        .identity
        .identity
        .insert("case".into(), vec!["number".into(), "external_key".into()]);
    let panic_chat: crate::types::InferenceFn =
        Arc::new(|_, _| panic!("identity-policy changes must replay the retained read"));
    let replay = reader_runner(temp.path(), &identity_policy, panic_chat, true)
        .phase_1_extract_questions(
            &[input_chapter(&rows)],
            &crate::enrichment::pipeline::ChapterSelection::Full,
            |_| {},
        )
        .await
        .unwrap();
    assert_eq!(replay.output.questions_by_chapter.len(), 1);
    assert_eq!(calls(&prompts), 1);
}

#[tokio::test]
#[should_panic(expected = "changed author must reject cached accountable read")]
async fn changed_author_does_not_reuse_a_cached_document_read() {
    use std::sync::Arc;

    let body = "Issue 842 was closed by pull request #1380.";
    let original = [row(1, "doc-a", body, r#"{"author":"Alice"}"#)];
    let changed = [row(1, "doc-a", body, r#"{"author":"Bob"}"#)];
    let policies = policies();
    let temp = tempfile::tempdir().unwrap();
    let (first, _) = counted();
    reader_runner(temp.path(), &policies, first, true)
        .phase_1_extract_questions(
            &[input_chapter(&original)],
            &crate::enrichment::pipeline::ChapterSelection::Full,
            |_| {},
        )
        .await
        .unwrap();

    let panic_chat: crate::types::InferenceFn =
        Arc::new(|_, _| panic!("changed author must reject cached accountable read"));
    let _ = reader_runner(temp.path(), &policies, panic_chat, true)
        .phase_1_extract_questions(
            &[input_chapter(&changed)],
            &crate::enrichment::pipeline::ChapterSelection::Full,
            |_| {},
        )
        .await;
}

#[tokio::test]
#[should_panic(expected = "changed body must reject cached accountable read")]
async fn changed_body_does_not_reuse_a_cached_document_read() {
    use std::sync::Arc;

    let metadata = r#"{"author":"Alice"}"#;
    let original = [row(
        1,
        "doc-a",
        "Issue 842 was closed by pull request #1380.",
        metadata,
    )];
    let changed = [row(
        1,
        "doc-a",
        "Issue 842 was reopened by pull request #1380.",
        metadata,
    )];
    let policies = policies();
    let temp = tempfile::tempdir().unwrap();
    let (first, _) = counted();
    reader_runner(temp.path(), &policies, first, true)
        .phase_1_extract_questions(
            &[input_chapter(&original)],
            &crate::enrichment::pipeline::ChapterSelection::Full,
            |_| {},
        )
        .await
        .unwrap();

    let panic_chat: crate::types::InferenceFn =
        Arc::new(|_, _| panic!("changed body must reject cached accountable read"));
    let _ = reader_runner(temp.path(), &policies, panic_chat, true)
        .phase_1_extract_questions(
            &[input_chapter(&changed)],
            &crate::enrichment::pipeline::ChapterSelection::Full,
            |_| {},
        )
        .await;
}

#[tokio::test]
#[should_panic(expected = "changed READ contract must reject cached accountable read")]
async fn changed_read_contract_does_not_reuse_a_cached_document_read() {
    use std::sync::Arc;

    let rows = [row(
        1,
        "doc-a",
        "Issue 842 was closed by pull request #1380.",
        r#"{"author":"Alice"}"#,
    )];
    let chapter = input_chapter(&rows);
    let policies = policies();
    let temp = tempfile::tempdir().unwrap();
    let (first, _) = counted();
    reader_runner(temp.path(), &policies, first, true)
        .phase_1_extract_questions(
            &[chapter.clone()],
            &crate::enrichment::pipeline::ChapterSelection::Full,
            |_| {},
        )
        .await
        .unwrap();
    let mut changed = policies;
    changed
        .prose
        .guidance
        .push_str(" Read every membership carefully.");
    let panic_chat: crate::types::InferenceFn =
        Arc::new(|_, _| panic!("changed READ contract must reject cached accountable read"));
    let _ = reader_runner(temp.path(), &changed, panic_chat, true)
        .phase_1_extract_questions(
            &[chapter],
            &crate::enrichment::pipeline::ChapterSelection::Full,
            |_| {},
        )
        .await;
}
