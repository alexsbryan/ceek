use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use corpus_engine::enrichment::atlas::resolution_attest::{
    reader_verdicts, stamp_read_coverage, ReadDocuments, ReadScope,
};
use corpus_engine::enrichment::atlas::{
    project_source_atoms, DocumentIdentity, DocumentMetadata, SectionDocuments,
};
use corpus_engine::enrichment::ontology::{OntologyPolicies, SourceDecl};
use corpus_engine::enrichment::pipeline::atlas::{EnrichmentDepth, SectionExtraction};
use corpus_engine::enrichment::pipeline::document_read::{DocumentRead, DocumentReadStatus};
use corpus_engine::enrichment::pipeline::ChapterManifest;
use corpus_engine::{CorpusEngine, EmbedFn};
use corpus_index::index::EnrichmentChunkRow;
use serde_json::{json, Value};

use super::{eligible, has_manifest_at, Sections};

#[test]
fn absent_or_empty_manifest_selects_full_empty_document_semantics() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("chapters.json");
    assert!(!has_manifest_at(&path).unwrap());
    let empty: ChapterManifest = serde_json::from_value(json!({
        "corpus_id": "c", "schema_version": 1, "chapters": []
    }))
    .unwrap();
    std::fs::write(&path, serde_json::to_vec(&empty).unwrap()).unwrap();
    assert!(!has_manifest_at(&path).unwrap());
    // A Phase 1 reader can have judged sections, but without source
    // documents the existing ReadScope names no record in either case.
    let read = ReadDocuments::whole_sections(["phase-1-section".to_string()].into());
    let participants = Default::default();
    let documents = SectionDocuments::default();
    let scope = ReadScope::new(Some(&documents), &participants, &read);
    assert!(scope.documents_of("case:absent").is_empty());
    std::fs::write(&path, serde_json::to_vec(&manifest()).unwrap()).unwrap();
    assert!(has_manifest_at(&path).unwrap());
}

fn policies() -> OntologyPolicies {
    serde_json::from_value(json!({
        "shape": { "types": [
            {
                "name": "case", "kind": "entity",
                "attributes": [{ "name": "case_id", "type": "text" }],
                "identity": ["case_id"],
                "source": { "metadata": ["case_id"],
                    "attributes": { "case_id": "value" }, "names": ["case_name"] }
            },
            {
                "name": "person", "kind": "entity",
                "attributes": [
                    { "name": "handle", "type": "text" },
                    { "name": "name", "type": "text" }
                ],
                "identity": ["handle"],
                "source": { "metadata": ["people"],
                    "attributes": { "handle": "address", "name": "display_name" } }
            }
        ] }
    }))
    .unwrap()
}

fn manifest() -> ChapterManifest {
    serde_json::from_value(json!({
        "corpus_id": "c", "schema_version": 1,
        "chapters": [
            { "id": "first", "title": "First", "first_line": "", "word_count": 0,
              "chunk_ids": [2, 1, 1, 999, 4] },
            { "id": "second", "title": "Second", "first_line": "", "word_count": 0,
              "chunk_ids": [3, 5] }
        ]
    }))
    .unwrap()
}

fn row(id: u64, source: Option<&str>, metadata: Option<Value>) -> EnrichmentChunkRow {
    EnrichmentChunkRow {
        id,
        content: format!("Text of chunk {id}."),
        title: None,
        url: None,
        source_doc_id: source.map(str::to_string),
        metadata_raw: metadata.map(|v| v.to_string()),
    }
}

#[test]
fn field_only_scope_matches_full_projection_and_read_scope() {
    let manifest = manifest();
    let rows = vec![
        row(
            1,
            Some("shared"),
            Some(json!({
                "case_id": "later", "case_name": "Later name",
                "people": ["Jane <jane@example.org>"]
            })),
        ),
        row(
            2,
            Some("shared"),
            Some(json!({
                "case_id": "first", "people": ["Jane <jane@example.org>"]
            })),
        ),
        row(3, Some("shared"), Some(json!({ "case_id": "second" }))),
        row(4, None, Some(json!("not an object"))),
        row(5, Some("other"), Some(json!({ "case_id": "other" }))),
    ];
    let identity = DocumentIdentity::default();
    let stored: DocumentMetadata = [(
        "shared".to_string(),
        serde_json::from_value(json!({ "case_name": "Stored name", "extra": true })).unwrap(),
    )]
    .into();
    let full = SectionDocuments::from_chunk_rows_identified(
        manifest
            .chapters
            .iter()
            .map(|c| (c.id.as_str(), c.chunk_ids.as_slice())),
        &rows,
        &identity,
    )
    .with_metadata(&stored);
    // The index scan need not follow manifest order. Position-ranked fields
    // and first chunks must still agree with the full assembler.
    let mut compact = Sections::new(&manifest);
    for r in rows.iter().rev() {
        compact.accept(
            r.id,
            r.source_doc_id.as_deref(),
            r.metadata_raw.as_deref(),
            &identity,
        );
    }
    assert_eq!(compact.slots.len() - compact.seen.len(), 1);
    let lean = compact.finish(&stored);
    assert_eq!(full.sections(), lean.sections());
    for section in full.sections() {
        let full_docs = full.documents_for_section(section);
        let lean_docs = lean.documents_for_section(section);
        assert_eq!(full_docs.len(), lean_docs.len());
        for (a, b) in full_docs.iter().zip(lean_docs) {
            assert_eq!(a.key(), b.key());
            assert_eq!(a.metadata(), b.metadata());
        }
    }
    assert_eq!(
        full.documents_for_section("first")[0].first_chunk(),
        Some(2)
    );
    assert_eq!(
        lean.documents_for_section("first")[0].first_chunk(),
        Some(2)
    );
    assert_eq!(lean.documents_for_section("first")[1].key(), "chunk:4");
    let p = policies();
    assert!(eligible(&p));
    let full_projection = project_source_atoms(&full, &p, "c").unwrap();
    let lean_projection = project_source_atoms(&lean, &p, "c").unwrap();
    assert_eq!(full_projection.participants, lean_projection.participants);
    assert_eq!(
        serde_json::to_value(&full_projection.atoms).unwrap(),
        serde_json::to_value(&lean_projection.atoms).unwrap()
    );
    let read = ReadDocuments::whole_sections(["second".to_string()].into());
    let full_scope = ReadScope::new(Some(&full), &full_projection.participants, &read);
    let lean_scope = ReadScope::new(Some(&lean), &lean_projection.participants, &read);
    for participants in full_projection.participants.values() {
        for participant in participants {
            let id = participant.id.as_str();
            assert_eq!(full_scope.documents_of(id), lean_scope.documents_of(id));
        }
    }
    assert_eq!(full_scope.verdict("shared"), lean_scope.verdict("shared"));
    assert_eq!(full_scope.verdict("other"), lean_scope.verdict("other"));
}

#[test]
fn field_only_scope_keeps_distinct_ordinals_and_text_rules_fall_back() {
    let manifest = manifest();
    let rows = vec![
        row(1, Some("shared"), Some(json!({ "case_id": "one" }))),
        row(2, Some("shared"), Some(json!({ "case_id": "two" }))),
        row(3, Some("shared"), Some(json!({ "case_id": "three" }))),
    ];
    let identity = DocumentIdentity {
        several: HashSet::from(["shared".to_string()]),
        ordinals: HashMap::from([(1, 0), (2, 1), (3, 0)]),
    };
    let full = SectionDocuments::from_chunk_rows_identified(
        manifest
            .chapters
            .iter()
            .map(|c| (c.id.as_str(), c.chunk_ids.as_slice())),
        &rows,
        &identity,
    );
    let mut compact = Sections::new(&manifest);
    for r in &rows {
        compact.accept(
            r.id,
            r.source_doc_id.as_deref(),
            r.metadata_raw.as_deref(),
            &identity,
        );
    }
    let lean = compact.finish(&DocumentMetadata::new());
    let p = policies();
    assert_eq!(
        project_source_atoms(&full, &p, "c").unwrap().participants,
        project_source_atoms(&lean, &p, "c").unwrap().participants
    );
    let mut text_dependent = p;
    let Some(SourceDecl::Metadata(source)) = &mut text_dependent.shape.types[0].source else {
        panic!("fixture source is metadata");
    };
    source.same_as.push(Default::default());
    assert!(!eligible(&text_dependent));
    let mut no_source = OntologyPolicies::default();
    assert!(!eligible(&no_source));
    no_source.shape.types = text_dependent.shape.types;
    assert!(!eligible(&no_source));
}

#[test]
fn reader_verdicts_and_stamped_coverage_match_full_documents() {
    let manifest: ChapterManifest = serde_json::from_value(json!({
        "corpus_id": "c", "schema_version": 1,
        "chapters": [
            { "id": "by-document", "title": "By document", "first_line": "", "word_count": 0,
              "chunk_ids": [1, 2, 3, 4, 7] },
            { "id": "whole", "title": "Whole", "first_line": "", "word_count": 0,
              "chunk_ids": [5, 1] },
            { "id": "rules-only", "title": "Rules only", "first_line": "", "word_count": 0,
              "chunk_ids": [6] }
        ]
    }))
    .unwrap();
    let rows = (1..=7)
        .map(|id| {
            row(
                id,
                Some(&format!("doc-{id}")),
                Some(json!({ "case_id": format!("case-{id}") })),
            )
        })
        .collect::<Vec<_>>();
    let identity = DocumentIdentity::default();
    let full = SectionDocuments::from_chunk_rows_identified(
        manifest
            .chapters
            .iter()
            .map(|c| (c.id.as_str(), c.chunk_ids.as_slice())),
        &rows,
        &identity,
    );
    let mut compact = Sections::new(&manifest);
    for r in &rows {
        compact.accept(
            r.id,
            r.source_doc_id.as_deref(),
            r.metadata_raw.as_deref(),
            &identity,
        );
    }
    let lean = compact.finish(&DocumentMetadata::new());
    let outcomes = [
        ("doc-1", DocumentReadStatus::Read),
        ("doc-2", DocumentReadStatus::NothingApplicable),
        ("doc-3", DocumentReadStatus::CouldNotJudge),
        ("doc-4", DocumentReadStatus::NotRead),
    ];
    let read: DocumentRead = serde_json::from_value(json!({
        "contract_fingerprint": "c", "context_fingerprint": "x",
        "documents": outcomes.iter().map(|(id, status)| {
            json!({ "document_id": id, "status": status })
        }).collect::<Vec<_>>()
    }))
    .unwrap();
    let sections = vec![
        SectionExtraction {
            section_id: "by-document".into(),
            enrichment_depth: EnrichmentDepth::Extracted,
            document_read: Some(read),
            ..Default::default()
        },
        SectionExtraction {
            section_id: "whole".into(),
            enrichment_depth: EnrichmentDepth::Extracted,
            ..Default::default()
        },
        SectionExtraction {
            section_id: "rules-only".into(),
            enrichment_depth: EnrichmentDepth::Structural,
            ..Default::default()
        },
    ];
    let read = ReadDocuments::from_sections(&sections);
    let policies = policies();
    let full_projection = project_source_atoms(&full, &policies, "c").unwrap();
    let lean_projection = project_source_atoms(&lean, &policies, "c").unwrap();
    assert_eq!(reader_verdicts(&full, &read), reader_verdicts(&lean, &read));
    let full_scope = ReadScope::new(Some(&full), &full_projection.participants, &read);
    let lean_scope = ReadScope::new(Some(&lean), &lean_projection.participants, &read);
    for id in 1..=7 {
        let document = format!("doc-{id}");
        assert_eq!(full_scope.verdict(&document), lean_scope.verdict(&document));
    }
    for entity in &full_projection.atoms {
        assert_eq!(
            full_scope.documents_of(entity.id.as_str()),
            lean_scope.documents_of(entity.id.as_str())
        );
    }
    let mut full_atoms = full_projection.atoms;
    let mut lean_atoms = lean_projection.atoms;
    let full_counts = stamp_read_coverage(&mut full_atoms, &full_scope);
    let lean_counts = stamp_read_coverage(&mut lean_atoms, &lean_scope);
    assert_eq!(full_counts, lean_counts);
    assert_eq!(
        serde_json::to_value(&full_atoms).unwrap(),
        serde_json::to_value(&lean_atoms).unwrap()
    );
}

#[tokio::test]
async fn installed_chunk_projection_matches_full_scope_for_present_and_absent_records() {
    let scratch = tempfile::tempdir().unwrap();
    let source = scratch.path().join("source.jsonl");
    std::fs::write(
        &source,
        concat!(
            "{\"id\":\"a\",\"title\":\"First\",\"text\":\"Case one.\",\"case_id\":\"one\"}\n",
            "{\"id\":\"b\",\"title\":\"Second\",\"text\":\"Case two.\",\"case_id\":\"two\"}\n",
            "{\"id\":\"outside\",\"title\":\"Outside\",\"text\":\"Outside case.\",\"case_id\":\"outside\"}\n"
        ),
    )
    .unwrap();
    let recipe = corpus_engine::Recipe::from_toml(&format!(
        r#"[corpus]
id = "scope-fixture"
name = "Scope fixture"
custody = "public-web"
[acquire]
type = "local_file"
path = "{}"
[extract]
type = "jsonl"
content_field = "text"
title_field = "title"
[chunk]
type = "passthrough"
[index]
vector = false
fts = false
embedding_dimensions = 1
store_texts = true
"#,
        source.display()
    ))
    .unwrap();
    let embed: EmbedFn = Arc::new(|_| Box::pin(async { Ok(vec![1.0]) }));
    let engine = CorpusEngine::new(
        scratch.path().join("recipes"),
        scratch.path().join("indexes"),
        embed,
    )
    .with_embedding_model("fixture");
    engine
        .ingest(&corpus_engine::CorpusSpec::Inline(Box::new(recipe)), None)
        .await
        .unwrap();
    let index = engine.open_index_for_corpus("scope-fixture").await.unwrap();
    let all = index.all_chunks_full().await.unwrap();
    let a = all
        .iter()
        .find(|r| r.source_doc_id.as_deref() == Some("a"))
        .unwrap()
        .id;
    let b = all
        .iter()
        .find(|r| r.source_doc_id.as_deref() == Some("b"))
        .unwrap()
        .id;
    let manifest: ChapterManifest = serde_json::from_value(json!({
        "corpus_id": "scope-fixture", "schema_version": 1,
        "chapters": [{
            "id": "selected", "title": "Selected", "first_line": "", "word_count": 0,
            "chunk_ids": [b, a]
        }]
    }))
    .unwrap();
    let Ok((_, records)) = index.documents().await.unwrap() else {
        panic!("installed fixture documents must be present");
    };
    let stored = super::super::corpus_io::metadata_from_records("scope-fixture", &records);
    let full = SectionDocuments::from_chunk_rows_identified(
        manifest
            .chapters
            .iter()
            .map(|c| (c.id.as_str(), c.chunk_ids.as_slice())),
        &all,
        &DocumentIdentity::default(),
    )
    .with_metadata(&stored);
    let mut compact = Sections::new(&manifest);
    let mut selected_sources = HashSet::new();
    index
        .for_each_chunk_source_row(false, |id, source, metadata| {
            assert!(metadata.is_none());
            if compact.wants(id) {
                if let Some(source) = source {
                    selected_sources.insert(source.to_string());
                }
            }
        })
        .await
        .unwrap();
    assert_eq!(selected_sources, HashSet::from(["a".into(), "b".into()]));
    index
        .for_each_chunk_source_row(true, |id, source, metadata| {
            compact.accept(id, source, metadata, &DocumentIdentity::default());
        })
        .await
        .unwrap();
    let lean = compact.finish(&stored);
    let policies = policies();
    let full_projection = project_source_atoms(&full, &policies, "scope-fixture").unwrap();
    let lean_projection = project_source_atoms(&lean, &policies, "scope-fixture").unwrap();
    assert_eq!(full_projection.participants, lean_projection.participants);
    let read = ReadDocuments::whole_sections(["selected".to_string()].into());
    let full_scope = ReadScope::new(Some(&full), &full_projection.participants, &read);
    let lean_scope = ReadScope::new(Some(&lean), &lean_projection.participants, &read);
    let ids: Vec<_> = full_projection
        .atoms
        .iter()
        .map(|e| e.id.as_str().to_string())
        .chain(std::iter::once("absent-record".to_string()))
        .collect();
    let full_rows: Vec<_> = ids.iter().map(|id| full_scope.documents_of(id)).collect();
    let lean_rows: Vec<_> = ids.iter().map(|id| lean_scope.documents_of(id)).collect();
    assert_eq!(
        serde_json::to_vec(&full_rows).unwrap(),
        serde_json::to_vec(&lean_rows).unwrap()
    );
    assert!(full_rows.last().unwrap().is_empty());
}
