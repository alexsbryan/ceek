// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/sovereign-enrichment-build/src/atlas_resolve_tests.rs@4b029d3d0
use super::*;
use sovereign_contracts::traits::Tool;

#[test]
fn parse_args_defaults_to_the_whole_layer() {
    let p = parse_args(&["brothers_karamazov".into()]).unwrap();
    assert_eq!(p.corpus_id, "brothers_karamazov");
    assert_eq!(p.phase, ResolvePhase::All);
}

#[test]
fn parse_args_accepts_explicit_phase_3a() {
    let p = parse_args(&["bk".into(), "--phase".into(), "3a".into()]).unwrap();
    assert_eq!(p.phase, ResolvePhase::P3a);
}

#[test]
fn parse_args_accepts_all_and_refuses_the_removed_3b_by_name() {
    let p = parse_args(&["bk".into(), "--phase".into(), "all".into()]).unwrap();
    assert_eq!(p.phase, ResolvePhase::All);
    let err = parse_args(&["bk".into(), "--phase".into(), "3b".into()]).unwrap_err();
    assert!(err.contains("`3b` was removed"), "got: {err}");
}

#[test]
fn parse_args_rejects_unknown_phase() {
    let err = parse_args(&["bk".into(), "--phase".into(), "42".into()]).unwrap_err();
    assert!(err.contains("unknown phase"), "got: {err}");
}

#[test]
fn parse_args_requires_corpus_id() {
    let err = parse_args(&[]).unwrap_err();
    assert!(err.contains("corpus-id"), "got: {err}");
}

/// The `atlas_resolve` workflow leaf validates its params before any IO: a
/// missing `corpus`, a bogus `phase`, and an unknown corpus all fail loudly.
/// (The happy path needs the daemon + a resolved Phase-1 cache — exercised by
/// the integration run, not a unit test.)
#[tokio::test]
async fn atlas_resolve_leaf_validates_params() {
    let ctx = ToolContext {
        conversation_id: Default::default(),
        task_id: None,
        working_directory: None,
        in_reasoning_loop: false,
        agent_session_token: None,
        turn_index: 0,
        ..Default::default()
    };
    assert!(AtlasResolveTool
        .declared()
        .execute(&serde_json::json!({}), &ctx)
        .await
        .is_err());
    assert!(AtlasResolveTool
        .declared()
        .execute(
            &serde_json::json!({ "corpus": "x", "phase": "bogus" }),
            &ctx
        )
        .await
        .is_err());
    assert!(AtlasResolveTool
        .declared()
        .execute(
            &serde_json::json!({ "corpus": "definitely-not-a-real-corpus-zzz" }),
            &ctx
        )
        .await
        .is_err());
}

/// `--no-reader` is asked for by name; without it a missing Phase-1 cache is
/// refused, and the refusal names the flag rather than resolving empty.
#[test]
fn parse_args_reads_no_reader_and_it_is_off_unless_named() {
    let p = parse_args(&["bk".into()]).unwrap();
    assert!(!p.no_reader, "never assumed");
    let p = parse_args(&[
        "bk".into(),
        "--no-reader".into(),
        "--phase".into(),
        "all".into(),
    ])
    .unwrap();
    assert!(p.no_reader);
    assert_eq!(p.phase, ResolvePhase::All);
}

// The recipe owns the ontology; enrichment config.json holds init's copy. A recipe
// edited after init must not be resolved against the old copy in silence (rule 8;
// court-graph FINDINGS §41, setup hazard 1): the drift is named, as a warning.
const ONTOLOGY_RECIPE: &str = r#"
[corpus]
id = "drift-test"
name = "drift-test"
[acquire]
type = "local_file"
path = "/tmp/drift-test.jsonl"
[extract]
type = "markdown"
[chunk]
type = "passthrough"
[enrichment]
enabled = true
type = "atlas"
domain = "votes"
[enrichment.ontology]
version = 1

[[enrichment.ontology.types]]
name = "case"
kind = "entity"
identity = ["case_id"]
attributes = [{ name = "case_id", type = "text" }]

[[enrichment.ontology.types]]
name = "vote"
kind = "claim"
force = "assertive"
subject = "case"
attributes = [{ name = "stance", type = "text", values = ["majority", "dissent"] }]
"#;

fn recipe_at(dir: &Path, text: &str) -> PathBuf {
    let path = dir.join("recipe.toml");
    std::fs::write(&path, text).unwrap();
    path
}

fn spec_of(text: &str) -> corpus_engine::enrichment::pipeline::CustomAtlasSpec {
    corpus_engine::Recipe::from_toml(text)
        .unwrap()
        .custom_atlas_spec()
        .expect("the test recipe declares an ontology")
}

#[test]
fn a_recipe_ontology_equal_to_the_config_s_resolves() {
    let dir = tempfile::tempdir().unwrap();
    let recipe = recipe_at(dir.path(), ONTOLOGY_RECIPE);
    let config = spec_of(ONTOLOGY_RECIPE);
    // The config's copy goes through JSON, as init writes it.
    let config: corpus_engine::enrichment::pipeline::CustomAtlasSpec =
        serde_json::from_str(&serde_json::to_string(&config).unwrap()).unwrap();
    assert_eq!(recipe_ontology_drift(&recipe, Some(&config)), Ok(None));
}

#[test]
fn a_recipe_edited_after_init_is_named_field_by_field() {
    let dir = tempfile::tempdir().unwrap();
    let edited = ONTOLOGY_RECIPE.replace(
        r#"values = ["majority", "dissent"] }"#,
        r#"values = ["majority", "dissent"], description = "How the justice voted." }"#,
    );
    assert_ne!(edited, ONTOLOGY_RECIPE, "the edit must apply");
    let recipe = recipe_at(dir.path(), &edited);
    let config = spec_of(ONTOLOGY_RECIPE);
    let err = recipe_ontology_drift(&recipe, Some(&config))
        .unwrap()
        .expect("the drift is named");
    assert!(err.contains("differs"), "got: {err}");
    assert!(
        err.contains(&recipe.display().to_string()),
        "names the recipe: {err}"
    );
    assert!(err.contains("init"), "names the remedy: {err}");
    assert!(err.contains("description"), "names what differs: {err}");
    // A recipe that declares an ontology the config lacks is the same drift.
    assert!(recipe_ontology_drift(&recipe, None).unwrap().is_some());
}

#[test]
fn no_registered_recipe_leaves_the_config_s_ontology() {
    let dir = tempfile::tempdir().unwrap();
    let absent = dir.path().join("recipe.toml");
    assert_eq!(
        recipe_ontology_drift(&absent, Some(&spec_of(ONTOLOGY_RECIPE))),
        Ok(None)
    );
}

#[test]
fn a_recipe_that_does_not_load_is_an_error_not_a_pass() {
    let dir = tempfile::tempdir().unwrap();
    let recipe = recipe_at(dir.path(), "[corpus\nnot toml");
    let err = recipe_ontology_drift(&recipe, None).unwrap_err();
    assert!(err.contains("does not load"), "got: {err}");
}

#[test]
fn resolve_drops_sections_the_manifest_marks_paratext() {
    use corpus_engine::enrichment::pipeline::{ChapterEntry, ChapterManifest, VOICE_KEY};
    let root = tempfile::tempdir().unwrap();
    let atlas = root.path().join("atlas");
    let entry = |id: &str, voice: Option<&str>| ChapterEntry {
        id: id.into(),
        title: id.into(),
        part: None,
        chapter: None,
        first_line: String::new(),
        word_count: 0,
        chunk_ids: Vec::new(),
        characters_present: Vec::new(),
        metadata: voice
            .map(|v| [(VOICE_KEY.to_string(), v.to_string())].into())
            .unwrap_or_default(),
    };
    let mut manifest = ChapterManifest::new("c");
    manifest.chapters = vec![
        entry("toc", Some("paratext")),
        entry("body", None),
        entry("own", Some("author")),
    ];
    std::fs::write(
        root.path().join("chapters.json"),
        serde_json::to_string(&manifest).unwrap(),
    )
    .unwrap();
    let sections: Vec<SectionExtraction> = ["toc", "body", "own"]
        .iter()
        .map(|id| SectionExtraction {
            section_id: (*id).into(),
            ..Default::default()
        })
        .collect();
    let kept = without_paratext(&sections, &atlas).unwrap();
    let ids: Vec<&str> = kept.iter().map(|s| s.section_id.as_str()).collect();
    assert_eq!(ids, ["body", "own"]);
    // No manifest beside the atlas dir: nothing is dropped.
    let elsewhere = tempfile::tempdir().unwrap();
    assert_eq!(
        without_paratext(&sections, &elsewhere.path().join("atlas"))
            .unwrap()
            .len(),
        3
    );
}

/// A store with no Phase 1 cache says which kind it is by who wrote its
/// graph: a build here (`trajectories.json` beside `atoms.json`) keeps the
/// `--no-reader` line, and a graph restored from layers (`atoms.json` alone)
/// is not told it holds no read claims.
#[test]
fn a_graph_restored_from_layers_is_not_called_a_no_reader_build() {
    let dir = tempfile::tempdir().unwrap();
    let atlas = dir.path().join("atlas");
    std::fs::create_dir_all(&atlas).unwrap();
    // No graph yet: the line is the one it always was.
    assert_eq!(uncached_sections_line(&atlas, 3), no_reader_line(3));
    std::fs::write(atlas.join("atoms.json"), "{}").unwrap();
    let restored = uncached_sections_line(&atlas, 1);
    assert!(restored.starts_with("  from layers: "), "{restored}");
    assert!(restored.contains("1 section(s) from the chapter manifest"));
    assert!(!restored.contains("no read claims"), "{restored}");
    assert!(!restored.contains("--no-reader"), "{restored}");
    // Built on this machine: unchanged.
    std::fs::write(atlas.join("trajectories.json"), "{}").unwrap();
    let built = uncached_sections_line(&atlas, 1);
    assert_eq!(built, no_reader_line(1));
    assert!(
        built.starts_with(
            "  no reader (--no-reader): 1 section(s) from the chapter manifest, no read claims;"
        ),
        "{built}"
    );
}

/// A record restored from layers that carry the reader's account
/// (`corpus_engine::read_account`) derives its coverage from it: each
/// document's verdict, in sections that hold no claim. A graph a build here
/// wrote since does not take it, and neither does a record with none.
#[test]
fn a_restored_graph_takes_its_sections_from_the_readers_account() {
    use corpus_engine::enrichment::atlas::resolution_attest::ReadDocuments;
    use corpus_engine::read_account::ACCOUNT_FILE;
    let dir = tempfile::tempdir().unwrap();
    let atlas = dir.path().join("atlas");
    std::fs::create_dir_all(&atlas).unwrap();
    std::fs::write(atlas.join("atoms.json"), "{}").unwrap();
    // Restored with no account: none, as before.
    assert!(restored_account_at(&atlas).unwrap().is_none());
    std::fs::write(
        atlas.join(ACCOUNT_FILE),
        r#"{"layout": 1, "reader_model": "a-reader", "sections": [
            {"section_id": "sec-1", "enrichment_depth": "extracted", "documents": [
                {"document_id": "doc-a", "status": "read"},
                {"document_id": "doc-b", "status": "could_not_judge"}]}]}"#,
    )
    .unwrap();
    let account = restored_account_at(&atlas).unwrap().expect("the account");
    assert_eq!(account.reader_model.as_deref(), Some("a-reader"));
    let sections = account.sections();
    assert_eq!(sections.len(), 1);
    assert!(sections[0].claims.is_empty());
    let read = ReadDocuments::from_sections(&sections);
    assert_eq!(read.verdict("sec-1", "doc-a"), "read");
    assert_eq!(read.verdict("sec-1", "doc-b"), "could not judge");
    // An account this build cannot read is an error that names it, not a
    // record with no reader.
    std::fs::write(atlas.join(ACCOUNT_FILE), r#"{"layout": 2, "sections": []}"#).unwrap();
    let refused = restored_account_at(&atlas).unwrap_err();
    assert!(refused.contains("layout 2"), "{refused}");
    // Built on this machine since: the account is of another read.
    std::fs::write(atlas.join("trajectories.json"), "{}").unwrap();
    assert!(restored_account_at(&atlas).unwrap().is_none());
}
