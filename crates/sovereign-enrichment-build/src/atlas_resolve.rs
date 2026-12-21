// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/sovereign-enrichment-build/src/atlas_resolve.rs@4b029d3d0
//! `svrn enrich atlas-resolve` — Phase A Step 3a + Step 3b
//! driver.
//!
//! Reads the cached `Phase1Output` (section-level sketches),
//! resolves entity + event sketches into canonical atoms with
//! `Involves` edges (Step 3a), and — by default — extends resolution
//! with state/relation/claim/question atoms + Transition/Grounds edges,
//! the recipe's typed records (document stamps, RESOLVE, derived folds)
//! and a populated trajectories index (Step 3b). `--phase 3a` is the
//! explicit opt-in for entities and events alone.
//!
//! Idempotent: the writer overwrites atomically. Re-running on the
//! same cache reproduces the same atoms (modulo embedding
//! non-determinism, which the daemon's embed slot does not
//! introduce). The default runs 3a and 3b in one shot and writes the
//! union; 3a is recomputed every time so atom ids stay consistent.

use std::fs;
use std::path::{Path, PathBuf};

use corpus_engine::enrichment::asker::Asker;
use corpus_engine::enrichment::atlas::resolution_records::BuildAtoms;
use corpus_engine::enrichment::atlas::{
    ann_store::AtlasSeeding, resolve_entities_and_events_with, resolve_step_3b_with, write_atlas,
    write_atlas_full, ResolutionPolicy, ATLAS_DIRNAME,
};
use corpus_engine::enrichment::pipeline::{
    ExtractedQuestion, Phase1Output, PipelinePhase, SectionExtraction,
};
use corpus_engine::types::EmbedFn;
use corpus_engine::InferenceFn;

pub use super::atlas_resolve_documents::SourceCounts;
use super::config::EnrichConfig;
use super::inference_client::DaemonInferenceClient;
use super::paths;
use sovereign_contracts::tool_manifest::DeclaredTool;
use sovereign_contracts::types::{StepOutput, ToolContext};
use std::sync::Arc;

/// Resolve a corpus's cached Phase 1 sketches into the live atlas dir.
///
/// Keeps its progress printing — resolution embeds every description
/// through the daemon and the per-atom-kind lines are the operator's
/// view of a slow pass.
/// Does the corpus's registered recipe declare the ontology enrichment
/// config.json holds? The recipe owns it: `ceek-enrich init` copies the
/// recipe's into config.json, and RESOLVE reads the copy. A recipe edited
/// after init would otherwise be resolved against the old copy in silence
/// (rule 8; court-graph FINDINGS §41, setup hazard 1: a stance description
/// added to the recipe never reached ontology.json). The drift is named, as a
/// warning line, and RESOLVE goes on with config.json's copy as it always has:
/// a refusal would leave every graph built before a recipe edit unreplayable
/// (the operator's choice, 2026-11-18). `Ok(None)`: no drift, no recipe, or
/// one that declares no ontology (a `--pipeline` corpus). A recipe that does
/// not load is an error, never a pass.
pub(crate) fn recipe_ontology_drift(
    recipe: &Path,
    config: Option<&corpus_engine::enrichment::pipeline::CustomAtlasSpec>,
) -> Result<Option<String>, String> {
    if !recipe.exists() {
        return Ok(None);
    }
    let declared = corpus_engine::Recipe::from_file(recipe)
        .map_err(|e| format!("recipe {} does not load: {e}", recipe.display()))?
        .custom_atlas_spec();
    match (declared, config) {
        (None, _) => Ok(None),
        (Some(declared), Some(config)) if &declared == config => Ok(None),
        (Some(declared), config) => Ok(Some(format!(
            "the ontology {} declares differs from the one enrichment config.json holds, \
             which `ceek-enrich init` copied from an earlier recipe ({}); RESOLVE reads \
             config.json's copy. Run `ceek-enrich init` again to take the recipe's, or \
             restore the recipe.",
            recipe.display(),
            first_difference(
                &serde_json::to_value(&declared).unwrap_or_default(),
                &config
                    .map(|c| serde_json::to_value(c).unwrap_or_default())
                    .unwrap_or_default(),
                "ontology",
            )
            .unwrap_or_else(|| "no field-level difference found".to_string())
        ))),
    }
}

/// The first path at which two JSON values differ, with both sides, so the
/// warning says what changed rather than only that something did.
fn first_difference(
    recipe: &serde_json::Value,
    config: &serde_json::Value,
    at: &str,
) -> Option<String> {
    use serde_json::Value;
    match (recipe, config) {
        (Value::Object(a), Value::Object(b)) => a
            .keys()
            .chain(b.keys().filter(|k| !a.contains_key(*k)))
            .find_map(|k| {
                first_difference(
                    a.get(k).unwrap_or(&Value::Null),
                    b.get(k).unwrap_or(&Value::Null),
                    &format!("{at}.{k}"),
                )
            }),
        (Value::Array(a), Value::Array(b)) => (0..a.len().max(b.len())).find_map(|i| {
            first_difference(
                a.get(i).unwrap_or(&Value::Null),
                b.get(i).unwrap_or(&Value::Null),
                &format!("{at}[{i}]"),
            )
        }),
        _ if recipe == config => None,
        _ => {
            let short = |v: &Value| {
                let s = v.to_string();
                if s.chars().count() > 80 {
                    format!("{}...", s.chars().take(80).collect::<String>())
                } else {
                    s
                }
            };
            Some(format!(
                "at {at}: the recipe has {}, the config {}",
                short(recipe),
                short(config)
            ))
        }
    }
}

pub async fn run(parsed: &ParsedResolve) -> Result<ResolveReport, String> {
    let cfg = EnrichConfig::require(&parsed.corpus_id)
        .map_err(|e| format!("loading enrichment config: {e}"))?;
    let recipe_path =
        corpus_engine::recipe_install::recipe_path_in(&paths::recipes_dir(), &cfg.corpus_id);
    let recipe_before = fs::read_to_string(&recipe_path)
        .ok()
        .map(|text| corpus_index::corpus::recipe_sha256(&text));
    let recipe_drift = recipe_ontology_drift(&recipe_path, cfg.ontology.as_ref())?;
    if let Some(drift) = &recipe_drift {
        eprintln!("warning: {drift}");
    }

    // Validate the pipeline is atlas-shaped. A `literary` (v1) cache
    // doesn't carry section_extraction payloads, so Phase 3a
    // resolution would produce an empty atlas — tell the operator
    // rather than silently writing empty files.
    if super::pipeline_resolve::resolve_pipeline(&cfg).is_none() {
        return Err(format!(
            "unknown pipeline `{}` in enrichment config",
            cfg.pipeline_id
        ));
    }
    if !cfg.pipeline_id.ends_with("_atlas") {
        return Err(format!(
            "pipeline `{}` does not produce atlas sketches. Re-init with --pipeline \
             literary_atlas (or another *_atlas pipeline) and re-run extract before \
             resolving.",
            cfg.pipeline_id
        ));
    }

    let sections = if parsed.no_reader {
        no_reader_sections(&cfg)?
    } else {
        // Load the Phase 1 cache. No cache = nothing to resolve.
        let cache = cfg.phase_cache();
        let phase1: Phase1Output = match cache.read(PipelinePhase::Questions) {
            Ok(Some(p)) => p,
            Ok(None) => {
                return Err(format!(
                    "no Phase 1 cache at {}. Run `svrn enrich extract {} --full` first, \
                     or resolve with `--no-reader` to build the graph from the documents' \
                     fields, declared tables and rules alone.",
                    paths::cache_dir(&cfg.corpus_id).display(),
                    cfg.corpus_id
                ))
            }
            Err(e) => return Err(format!("reading Phase 1 cache: {e}")),
        };

        // Extract section_extraction from each chapter. Skip chapters
        // that don't carry one (the legacy pipeline, or a pre-atlas
        // run) with a warning so the operator knows coverage is partial.
        let sections = collect_section_extractions(&phase1.questions_by_chapter);
        if sections.is_empty() {
            return Err(
                "Phase 1 cache contains no `section_extraction` payloads. Either \
                        re-run extract with the `literary_atlas` pipeline or resolve a \
                        different corpus."
                    .to_string(),
            );
        }
        println!(
            "  loaded {} section(s) with atlas sketches (of {} total chapter(s) in cache)",
            sections.len(),
            phase1.questions_by_chapter.len()
        );
        sections
    };

    // Build the embed closure. Resolution needs embeddings for the
    // description-cosine rule; the daemon client is the same one
    // used by `extract`.
    let client = DaemonInferenceClient::from_enrich_config(&cfg)
        .map_err(|e| format!("building daemon client: {e}"))?;
    let (embed, chat) = client
        .into_asked_closures(parsed.asker, &paths::enrichment_root(&cfg.corpus_id))
        .await?;

    // A listed value the reader read toward a record (a stance toward a
    // theory) is held to its own quote before RESOLVE, through the same
    // asker, so `--asker recorded` replays it (`document_read::field_check`).
    let mut sections = sections;
    if !parsed.no_reader {
        let policies = cfg
            .ontology
            .as_ref()
            .map(|spec| spec.policies())
            .unwrap_or_default();
        let check = corpus_engine::enrichment::pipeline::document_read::check_listed_fields(
            &policies,
            &mut sections,
            &chat,
        )
        .await;
        if check.statements > 0 {
            println!(
                "  ✓ field check: {} statement(s) with a listed value toward a record, {} with a \
                 value of no direction (not asked), {} call(s); the quote's direction: the value's {}, \
                 the other way {} (refused), neither {}, could not judge {}",
                check.statements,
                check.undirected,
                check.calls,
                check.says,
                check.reversed.len(),
                check.not_said,
                check.unjudged
            );
            println!(
                "    disputed, settled by a reasoned tiebreak: {} corrected the check's way, {} kept the reader's way",
                check.corrected.len(),
                check.disputed_kept
            );
            for (quote, field, was, now) in check.corrected.iter() {
                let head: String = quote.chars().take(90).collect();
                println!("    corrected {field} {was:?} -> {now:?} in \"{head}…\"");
            }
            for (quote, field, value, words) in check.reversed.iter() {
                let head: String = quote.chars().take(90).collect();
                println!("    refused {field} = {value:?}: {words:?} in \"{head}…\"");
            }
        }
    }

    // Resolve into the live atlas dir. The `enrich delta` command
    // calls `resolve_into_dir` directly with a staging tempdir; this
    // wrapper preserves the original "write to the corpus's canonical
    // atlas/" behaviour byte-for-byte.
    let atlas_dir = atlas_dir_for(&cfg.corpus_id);
    // An install can update the corpus stamp without rebuilding this atlas.
    // Drop a previous atlas stamp before any resolve attempt mutates the
    // graph, including a 3a-only or failed attempt.
    let stamp = corpus_index::corpus::Corpus::recipe_stamp_in(&atlas_dir);
    match fs::remove_file(&stamp) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("clearing prior atlas recipe stamp: {e}")),
    }
    let report = resolve_into_dir(&cfg, &sections, &embed, &chat, &atlas_dir, parsed.phase).await?;
    if matches!(report, ResolveReport::Full { .. }) {
        let recipe_after = fs::read_to_string(&recipe_path)
            .ok()
            .map(|text| corpus_index::corpus::recipe_sha256(&text));
        let index_stamp = corpus_index::corpus::Corpus::recipe_sha256_for_local_index(
            paths::indexes_dir(),
            &cfg.corpus_id,
        );
        if recipe_drift.is_none()
            && recipe_before.is_some()
            && recipe_before == recipe_after
            && recipe_before == index_stamp
        {
            let sha = recipe_before.unwrap();
            let tmp = stamp.with_extension("tmp");
            fs::write(&tmp, format!("{sha}\n"))
                .and_then(|()| fs::rename(&tmp, &stamp))
                .map_err(|e| format!("stamping completed atlas recipe: {e}"))?;
        } else {
            eprintln!(
                "warning: completed atlas has no current recipe stamp: registered recipe, index stamp or init ontology changed"
            );
        }
    }
    Ok(report)
}

/// The sections of a `--no-reader` resolve: one per chapter of the corpus's
/// manifest, each holding no read claim, so RESOLVE's model-free stages
/// (document fields, declared tables, rules, attestation) make the graph.
/// Failing input, named: llama-cpp-graph (2026-11-11), which had to write
/// empty `structural` section containers into `cache/questions.json` by hand
/// because resolve refused without a Phase-1 cache.
/// What [`searched_documents`] found for each record: the documents it was
/// searched in, each with whether a reader judged it, and which of the
/// records no document's fields name, so were searched in every document by
/// the document reader (`ReadScope::everywhere`), with the model that read.
#[derive(Debug, Clone, Default)]
pub struct Searched {
    pub documents: std::collections::BTreeMap<String, Vec<(String, bool)>>,
    pub everywhere: std::collections::BTreeSet<String>,
    /// The model stamped on the read, when some record was searched
    /// everywhere; `None` for an unstamped read.
    pub reader_model: Option<String>,
}

/// The documents naming each of `records` and whether a reader judged each,
/// derived again exactly as RESOLVE counts them for `__read_coverage`
/// ([`ReadScope`](corpus_engine::enrichment::atlas::resolution_attest::ReadScope)
/// over the corpus's documents and its Phase 1 cache), without writing the
/// atlas. Why: a coverage record must name what was searched, not only count
/// it (docs/EVIDENCE_GOALS.md promise 4), and the auditor ruled the atlas stays
/// byte-identical, so the list is derived at query time and the caller holds it
/// to the stamped counts. With no Phase 1 cache the sections are the
/// `--no-reader` ones, as `run` builds them.
pub fn searched_documents(corpus_id: &str, records: &[&str]) -> Result<Searched, String> {
    use super::searched_cache::UNNAMED;
    use corpus_engine::enrichment::atlas::project_source_atoms;
    use corpus_engine::enrichment::atlas::resolution_attest::{ReadDocuments, ReadScope};
    let cfg =
        EnrichConfig::require(corpus_id).map_err(|e| format!("loading enrichment config: {e}"))?;
    let policies = cfg
        .ontology
        .as_ref()
        .map(|spec| spec.policies())
        .unwrap_or_default();
    // The scope is the same for every query of one store state: derived once
    // and kept (`searched_cache`), since deriving it loads every document.
    let metadata_only = super::searched_scope::eligible(&policies)
        && super::corpus_io::corpus_source_id(&cfg).is_some()
        && super::searched_scope::has_manifest(&cfg)?;
    let mode = if metadata_only {
        super::searched_cache::Mode::MetadataOnly
    } else {
        super::searched_cache::Mode::Full
    };
    let key = super::searched_cache::key(&cfg, mode);
    let held = match key
        .as_deref()
        .and_then(|k| super::searched_cache::read(corpus_id, k, mode))
    {
        Some(held) => held,
        None => {
            let (documents, participants) = if metadata_only {
                let documents = super::searched_scope::load(&cfg)?;
                let projection = project_source_atoms(&documents, &policies, corpus_id)?;
                (Some(documents), projection.participants)
            } else {
                let inputs = super::atlas_resolve_documents::load(&cfg, &policies, true)?;
                (inputs.documents, inputs.participants)
            };
            let sections = reader_sections(&cfg)?;
            let read = ReadDocuments::from_sections(&sections);
            let scope = ReadScope::new(documents.as_ref(), &participants, &read);
            let mut all: super::searched_cache::Scope =
                super::searched_cache::records_named(&participants)
                    .into_iter()
                    .map(|r| {
                        let docs = scope.documents_of(&r);
                        (r, docs)
                    })
                    .collect();
            all.insert(UNNAMED.to_string(), scope.everywhere().to_vec());
            if let Some(k) = key.as_deref() {
                super::searched_cache::write(corpus_id, k, mode, &all);
            }
            all
        }
    };
    let searched_everywhere = held.get(UNNAMED).is_some_and(|d| !d.is_empty());
    let everywhere: std::collections::BTreeSet<String> = records
        .iter()
        .filter(|r| searched_everywhere && !held.contains_key(**r))
        .map(|r| r.to_string())
        .collect();
    let reader_model = (!everywhere.is_empty())
        .then(|| {
            cfg.phase_cache()
                .stamped_model(PipelinePhase::Questions)
                .or_else(|| restored_account(&cfg).ok().flatten()?.reader_model)
        })
        .flatten();
    Ok(Searched {
        documents: super::searched_cache::of(&held, records),
        everywhere,
        reader_model,
    })
}

/// The sections the reader's reads are held in, as RESOLVE is given them: the
/// Phase 1 cache's, or with none the `--no-reader` ones `run` builds. What a
/// later state's reader verdicts are judged from (`ceek-enrich invalidated`).
pub fn reader_sections(cfg: &EnrichConfig) -> Result<Vec<SectionExtraction>, String> {
    match cfg.phase_cache().read(PipelinePhase::Questions) {
        Ok(Some(p)) => {
            let p: Phase1Output = p;
            Ok(collect_section_extractions(&p.questions_by_chapter))
        }
        Ok(None) => {
            if let Some(account) = restored_account(cfg)? {
                return Ok(account.sections());
            }
            let sections = manifest_sections(cfg)?;
            // To stderr, as `no_reader_sections` says why.
            eprintln!(
                "{}",
                uncached_sections_line(&atlas_dir_for(&cfg.corpus_id), sections.len())
            );
            Ok(sections)
        }
        Err(e) => Err(format!("reading Phase 1 cache: {e}")),
    }
}

/// The reader's account a record restored from published layers holds
/// (`corpus_engine::read_account`): each document's verdict with none of the
/// reader's words, which stands in for the Phase 1 cache such a record has
/// not. Only for a graph the restore wrote ([`restored_graph`]): one a build
/// on this machine wrote since is not the read the account is of.
fn restored_account(
    cfg: &EnrichConfig,
) -> Result<Option<corpus_engine::read_account::ReadAccount>, String> {
    restored_account_at(&atlas_dir_for(&cfg.corpus_id))
}

fn restored_account_at(
    atlas_dir: &Path,
) -> Result<Option<corpus_engine::read_account::ReadAccount>, String> {
    if !restored_graph(atlas_dir) {
        return Ok(None);
    }
    corpus_engine::read_account::ReadAccount::restored(atlas_dir).map_err(|e| e.to_string())
}

/// Whether the graph in `atlas_dir` is one a restore from published layers
/// wrote: a build on this machine writes `trajectories.json` with
/// `atoms.json` (`write_atlas_full`), and a restore writes `atoms.json` and
/// `edges.json` alone (`corpus_engine::ontology::restore_atlas`).
fn restored_graph(atlas_dir: &Path) -> bool {
    atlas_dir.join("atoms.json").is_file() && !atlas_dir.join("trajectories.json").is_file()
}

fn no_reader_line(sections: usize) -> String {
    format!(
        "  no reader (--no-reader): {sections} section(s) from the chapter manifest, no read \
         claims; the documents' fields, declared tables and rules make the graph"
    )
}

/// What a store with no Phase 1 cache says of its sections when a question's
/// coverage is derived. No cache has two causes, told apart by who wrote the
/// graph: a build on this machine writes `trajectories.json` with
/// `atoms.json` (`write_atlas_full`), and a restore from published layers
/// writes `atoms.json` and `edges.json` alone
/// (`corpus_engine::ontology::restore_atlas`). The second graph may hold a
/// reader's claims, which the `--no-reader` line denied: it was printed
/// directly above the read claims of wessex-hoard-read installed from its
/// layers (2026-12-20).
fn uncached_sections_line(atlas_dir: &Path, sections: usize) -> String {
    if restored_graph(atlas_dir) {
        format!(
            "  from layers: this record's graph and claims were restored from its published \
             layers, which carry no reader's record of each section; {sections} section(s) \
             from the chapter manifest stand in, and no document counts as judged by a reader"
        )
    } else {
        no_reader_line(sections)
    }
}

fn no_reader_sections(cfg: &EnrichConfig) -> Result<Vec<SectionExtraction>, String> {
    let sections = manifest_sections(cfg)?;
    // To stderr: this runs inside `ontology query --json` and `bundle --json` too (their coverage
    // record, `searched_documents`), whose stdout is one JSON document (rung 12, 2026-11-29: the
    // first query of a no-reader store printed this line before its JSON).
    eprintln!("{}", no_reader_line(sections.len()));
    Ok(sections)
}

/// One structural section per chapter of the manifest, with no reader's read.
fn manifest_sections(cfg: &EnrichConfig) -> Result<Vec<SectionExtraction>, String> {
    let path = paths::chapters_manifest_path(&cfg.corpus_id);
    let manifest = corpus_engine::enrichment::pipeline::ChapterManifest::load(&path)
        .map_err(|e| format!("reading the chapter manifest {}: {e}", path.display()))?
        .ok_or_else(|| {
            format!(
                "no chapter manifest at {}: run `ceek-enrich init {}` first",
                path.display(),
                cfg.corpus_id
            )
        })?;
    if manifest.chapters.is_empty() {
        return Err(format!(
            "the chapter manifest {} lists no section",
            path.display()
        ));
    }
    Ok(manifest
        .chapters
        .iter()
        .map(|c| SectionExtraction {
            section_id: c.id.clone(),
            enrichment_depth:
                corpus_engine::enrichment::pipeline::atlas::EnrichmentDepth::Structural,
            ..Default::default()
        })
        .collect())
}

/// Resolve the section sketches into `target_atlas_dir` (Step 3a +
/// optional 3b/typed extensions), writing `atoms.json`, `edges.json`,
/// `trajectories.json`, and `resolution_failures.json`.
///
/// Extracted from `cmd_atlas_resolve` so two callers can share the
/// resolve→write body against *different* output directories:
///   - `cmd_atlas_resolve` passes the corpus's live `atlas/` dir.
///   - `enrich delta` (`delta_cmd::cmd_delta`) passes a throwaway
///     staging tempdir, then content-hashes + merges the result into
///     the live atlas via `apply_atom_delta` — never overwriting the
///     live atlas wholesale.
///
/// Behaviour for the live-dir caller is identical to the pre-refactor
/// in-lined body: 3a always runs; 3b/typed extensions run when
/// `phase` is `All`; the writer overwrites atomically; failures
/// are always persisted (even empty) so the aggregator can tell
/// "ran cleanly" from "never ran".
///
/// On the error path the message is a complete sentence (the caller
/// just prefixes `error: ` and returns nonzero) so this fn carries no
/// process-exit policy of its own.
/// What resolution produced.
///
/// An ENUM rather than one struct with zeroed 3b fields: a 3a-only run
/// has no states because 3b never ran, and a full run with zero states
/// found none. Collapsing both into `states: 0` is the substitution ARCH
/// §18.3 forbids — and `resolve_into_dir` used to return `()`, so a
/// caller could not tell either case from the other, or from a run that
/// resolved four thousand atoms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolveReport {
    /// `--phase 3a`: entities, events, and the `Involves` edges.
    Step3aOnly {
        entities: usize,
        events: usize,
        edges: usize,
        failures: usize,
        sources: SourceCounts,
    },
    /// The default (`All`): 3a plus the typed extensions.
    Full {
        entities: usize,
        events: usize,
        states: usize,
        relations: usize,
        claims: usize,
        questions: usize,
        argument_reconstructions: usize,
        positions: usize,
        oppositions: usize,
        edges: usize,
        trajectories: usize,
        failures: usize,
        sources: SourceCounts,
    },
}

impl ResolveReport {
    /// One line naming what this step resolved, for the build
    /// orchestrator's `StepDone` event.
    pub fn summary(&self) -> String {
        let (head, failures, sources) = match self {
            Self::Step3aOnly {
                entities,
                events,
                edges,
                failures,
                sources,
            } => (
                format!("3a only: {entities} entity, {events} event atom(s), {edges} edge(s)"),
                *failures,
                *sources,
            ),
            Self::Full {
                entities,
                events,
                states,
                relations,
                claims,
                questions,
                edges,
                trajectories,
                failures,
                sources,
                ..
            } => (
                format!(
                    "{} atom(s) ({entities} entity, {events} event, {states} state, \
                     {relations} relation, {claims} claim, {questions} question), \
                     {edges} edge(s), {trajectories} trajectory chain(s)",
                    entities + events + states + relations + claims + questions
                ),
                *failures,
                *sources,
            ),
        };
        let head = if sources.projected == 0 {
            head
        } else {
            format!(
                "{head}; {} document-field atom(s), {} model atom(s) merged into them",
                sources.projected, sources.merged
            )
        };
        if failures == 0 {
            head
        } else {
            format!("{head}; {failures} resolution drop(s)")
        }
    }
}

// The chapters reader above only pays for a corpus that declares types;
// this is the cheap predicate that says so (a declared corpus has ≥1 type).
fn policy_is_declared(policies: &corpus_engine::enrichment::ontology::OntologyPolicies) -> bool {
    !policies.shape.types.is_empty()
}

pub async fn resolve_into_dir(
    cfg: &EnrichConfig,
    sections: &[SectionExtraction],
    embed: &EmbedFn,
    infer: &InferenceFn,
    target_atlas_dir: &Path,
    phase: ResolvePhase,
) -> Result<ResolveReport, String> {
    let policies = cfg
        .ontology
        .as_ref()
        .map(|spec| spec.policies())
        .unwrap_or_default();
    let want_3b = matches!(phase, ResolvePhase::All);
    let inputs = super::atlas_resolve_documents::load(cfg, &policies, want_3b)?;
    resolve_with_inputs(cfg, sections, inputs, embed, infer, target_atlas_dir, phase).await
}

/// [`resolve_into_dir`] with the documents' own inputs already loaded: the
/// one body both the CLI (the corpus's rows) and the contract tests (a
/// fixture's rows) run.
pub(crate) async fn resolve_with_inputs(
    cfg: &EnrichConfig,
    sections: &[SectionExtraction],
    mut inputs: super::atlas_resolve_documents::DocumentInputs,
    embed: &EmbedFn,
    infer: &InferenceFn,
    target_atlas_dir: &Path,
    phase: ResolvePhase,
) -> Result<ResolveReport, String> {
    // A section its source marks paratext resolves to nothing, so a cache
    // read before the source said so is cleaned without reading it again.
    let kept = without_paratext(sections, target_atlas_dir)?;
    let sections: &[SectionExtraction] = &kept;
    // The declared ontology, read once. Every resolver pass that reads it is
    // inert when nothing is declared, so a version-0 corpus (and every
    // prebuilt one) resolves through exactly the code it always did.
    let mut policies = cfg
        .ontology
        .as_ref()
        .map(|spec| spec.policies())
        .unwrap_or_default();
    // A table of terms is read beside the recipe (spec/ONTOLOGY.md 4.3).
    super::corpus_io::place_tenure_tables(cfg, &mut policies);
    // Section titles, for the section-context ref derivation (3c): a coin
    // inside "… › THE DEMANHUR HOARD › CATALOGUE" belongs to that hoard by
    // construction, and the chapters manifest beside the atlas dir says so
    // without asking the model. Absent file ⇒ empty map ⇒ the pass is
    // inert (every pre-existing caller shape).
    // The pipeline answers what an unscoped claim's scope is.
    let mut policy = ResolutionPolicy::new(&policies).with_default_claim_scope(
        super::pipeline_resolve::resolve_pipeline(&cfg)
            .map(|p| p.default_claim_scope())
            .ok_or_else(|| {
                format!(
                    "unknown pipeline `{}` in enrichment config",
                    cfg.pipeline_id
                )
            })?,
    );
    if policy_is_declared(&policies) {
        let chapters_path = target_atlas_dir.parent().map(|p| p.join("chapters.json"));
        if let Some(path) = chapters_path.filter(|p| p.exists()) {
            match std::fs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|s| {
                    serde_json::from_str::<serde_json::Value>(&s).map_err(|e| e.to_string())
                }) {
                Ok(doc) => {
                    let mut titles = std::collections::HashMap::new();
                    if let Some(list) = doc.get("chapters").and_then(|c| c.as_array()) {
                        for c in list {
                            if let (Some(id), Some(title)) = (
                                c.get("id").and_then(|v| v.as_str()),
                                c.get("title").and_then(|v| v.as_str()),
                            ) {
                                titles.insert(id.to_string(), title.to_string());
                            }
                        }
                    }
                    policy = policy.with_section_titles(titles);
                }
                Err(e) => {
                    // The map is an accelerator with a named fallback, not a
                    // precondition: report and continue without it.
                    tracing::warn!(
                        error = %e,
                        path = %path.display(),
                        "atlas resolve: chapters.json unreadable — section-context ref derivation skipped"
                    );
                }
            }
        }
    }

    // Claims read by rule (`rules` on a claim kind): fixed forms the recipe
    // declares, read from the documents' text with no model, added to the
    // sections that hold them so every pass below reads them as it reads
    // the window reader's.
    let (ruled, rules_report) = corpus_engine::enrichment::atlas::resolution_rules::rule_sketches(
        &policies,
        inputs.documents.as_ref(),
        &inputs.participants,
        inputs
            .projection
            .as_ref()
            .map(|p| p.atoms.as_slice())
            .unwrap_or_default(),
    )?;
    for line in rules_report.summary_lines() {
        println!("  ✓ {line}");
    }
    // Claims read pair by pair (`pairs` on a claim kind): one closed question
    // per candidate pair the documents' fields name, asked through the build's
    // asked chat port, each claim naming the model the answer store records
    // for its answer. Placed as the rules' claims are.
    let mut ruled = ruled;
    if policies.shape.types.iter().any(|t| t.pairs.is_some()) {
        let store = paths::enrichment_root(&cfg.corpus_id)
            .join(corpus_engine::enrichment::asker::ANSWERS_FILE);
        type Models = Box<dyn Fn(&str, &str) -> Option<String> + Send + Sync>;
        let models: std::sync::OnceLock<Models> = std::sync::OnceLock::new();
        let reader: &(dyn Fn(&str, &str) -> Option<String> + Sync) = &|key, answer| {
            models.get_or_init(|| {
                Box::new(corpus_engine::enrichment::asker::recorded_chat_models(
                    &store,
                ))
            })(key, answer)
        };
        let (paired, pairs_report) =
            corpus_engine::enrichment::atlas::resolution_pairs::pair_sketches(
                &policies,
                inputs.documents.as_ref(),
                &inputs.participants,
                inputs
                    .projection
                    .as_ref()
                    .map(|p| p.atoms.as_slice())
                    .unwrap_or_default(),
                infer,
                reader,
            )
            .await?;
        for line in pairs_report.summary_lines() {
            println!("  ✓ {line}");
        }
        // Every pair asked, what it was shown and answered, and every pair named
        // by fields only: a missing link placed at the layer that lost it.
        let trace: String = pairs_report
            .trace
            .iter()
            .map(|v| format!("{v}\n"))
            .collect();
        std::fs::create_dir_all(target_atlas_dir)
            .and_then(|()| std::fs::write(target_atlas_dir.join("pair_questions.jsonl"), trace))
            .map_err(|e| format!("writing pair_questions.jsonl: {e}"))?;
        for (section, claims) in paired {
            ruled.entry(section).or_default().extend(claims);
        }
    }
    // The line reader (`lines` on a claim kind, spec/ONTOLOGY.md 4.8): one
    // closed question per page line a value's labels match on a page no claim
    // of that value came from, asked through the same chat port, each claim
    // naming the model the answer store records. Placed as the rules' are.
    if policies.shape.types.iter().any(|t| t.lines.is_some()) {
        let store = paths::enrichment_root(&cfg.corpus_id)
            .join(corpus_engine::enrichment::asker::ANSWERS_FILE);
        type Models = Box<dyn Fn(&str, &str) -> Option<String> + Send + Sync>;
        let models: std::sync::OnceLock<Models> = std::sync::OnceLock::new();
        let reader: &(dyn Fn(&str, &str) -> Option<String> + Sync) = &|key, answer| {
            models.get_or_init(|| {
                Box::new(corpus_engine::enrichment::asker::recorded_chat_models(
                    &store,
                ))
            })(key, answer)
        };
        let (lined, lines_report) =
            corpus_engine::enrichment::atlas::resolution_lines::line_sketches(
                &policies,
                inputs.documents.as_ref(),
                sections,
                &inputs.participants,
                inputs
                    .projection
                    .as_ref()
                    .map(|p| p.atoms.as_slice())
                    .unwrap_or_default(),
                infer,
                reader,
            )
            .await?;
        for line in lines_report.summary_lines() {
            println!("  ✓ {line}");
        }
        for (section, claims) in lined {
            ruled.entry(section).or_default().extend(claims);
        }
    }
    // The table reader (`totals`, spec/ONTOLOGY.md 4.8): tables found in code,
    // one closed question per table to the reader, a few tokens each.
    if policies.shape.types.iter().any(|t| t.totals.is_some()) {
        let store = paths::enrichment_root(&cfg.corpus_id)
            .join(corpus_engine::enrichment::asker::ANSWERS_FILE);
        type Models = Box<dyn Fn(&str, &str) -> Option<String> + Send + Sync>;
        let models: std::sync::OnceLock<Models> = std::sync::OnceLock::new();
        let reader: &(dyn Fn(&str, &str) -> Option<String> + Sync) = &|key, answer| {
            models.get_or_init(|| {
                Box::new(corpus_engine::enrichment::asker::recorded_chat_models(
                    &store,
                ))
            })(key, answer)
        };
        let (totaled, report) =
            corpus_engine::enrichment::atlas::resolution_totals::total_sketches(
                &policies,
                inputs.documents.as_ref(),
                sections,
                &inputs.participants,
                inputs
                    .projection
                    .as_ref()
                    .map(|p| p.atoms.as_slice())
                    .unwrap_or_default(),
                infer,
                reader,
            )
            .await?;
        for line in report.summary_lines() {
            println!("  ✓ {line}");
        }
        // Every table question, its answer and what it wrote, and every page
        // skipped because a claim already states the concept there: what the
        // table reader did, checkable without the model.
        let trace: String = report.trace.iter().map(|v| format!("{v}\n")).collect();
        std::fs::create_dir_all(target_atlas_dir)
            .and_then(|()| std::fs::write(target_atlas_dir.join("table_questions.jsonl"), trace))
            .map_err(|e| format!("writing table_questions.jsonl: {e}"))?;
        for (section, claims) in totaled {
            ruled.entry(section).or_default().extend(claims);
        }
    }
    // A section a rule read that the build holds no extraction for (its
    // window read failed) keeps its rule claims, in a section of its own
    // that no reader judged (`place_rule_claims`).
    let with_rules: Vec<SectionExtraction>;
    let sections: &[SectionExtraction] = if ruled.is_empty() {
        sections
    } else {
        let order = inputs
            .documents
            .as_ref()
            .map(|d| d.sections().to_vec())
            .unwrap_or_default();
        with_rules = corpus_engine::enrichment::atlas::resolution_rules::place_rule_claims(
            sections, ruled, &order,
        );
        &with_rules
    };

    // A kind read only by its rules (`read_by = "rules"`, spec/ONTOLOGY.md
    // 4.4): every claim of it the reader read is refused and recorded (law
    // R1), the rules' kept, so a store read before the kind was given to its
    // rules re-resolves from its recorded reads with no new read.
    let mut read_by_failures = Vec::new();
    let rule_read: Vec<SectionExtraction>;
    let sections: &[SectionExtraction] = if policies
        .shape
        .types
        .iter()
        .any(|t| t.read_only_by_rules())
    {
        let mut owned = sections.to_vec();
        let refused =
            corpus_engine::enrichment::atlas::resolution_admission::refuse_reader_claims_of_rule_kinds(
                &mut owned,
                &policies,
                &mut read_by_failures,
            );
        for (kind, n) in &refused {
            println!("  ✓ read_by {kind}: rules only; {n} claim(s) the reader read refused");
        }
        rule_read = owned;
        &rule_read
    } else {
        sections
    };

    // Each claim held to the documents its kind may come from (`documents` on
    // a claim type), the reader's and the rules' alike, before any record is
    // made of it; a refused claim is a named failure, never re-kinded.
    let mut admission_failures = Vec::new();
    let admitted: Vec<SectionExtraction>;
    let filtered: Vec<&str> = policies
        .shape
        .types
        .iter()
        .filter(|t| !t.documents.is_empty())
        .map(|t| t.name.as_str())
        .collect();
    let sections: &[SectionExtraction] = match (filtered.is_empty(), inputs.documents.as_ref()) {
        (true, _) => sections,
        (false, Some(docs)) => {
            let mut owned = sections.to_vec();
            let report =
                corpus_engine::enrichment::atlas::resolution_admission::admit_claims_by_document(
                    &mut owned,
                    docs,
                    &policies,
                    &mut admission_failures,
                );
            for line in report.summary_lines() {
                println!("  ✓ {line}");
            }
            admitted = owned;
            &admitted
        }
        (false, None) => {
            println!(
                "  ! documents {}: not judged; no source documents were loaded",
                filtered.join(", ")
            );
            sections
        }
    };

    // Fields read from the claims' pages, not the reader (`heading`, `scales`
    // on a claim type, spec/ONTOLOGY.md 4.8), before `admit` holds the claims
    // to them; a claim whose page states no scale is refused and recorded.
    let mut page_failures = Vec::new();
    let paged: Vec<SectionExtraction>;
    let sections: &[SectionExtraction] = match (
        policies
            .shape
            .types
            .iter()
            .any(|t| t.heading.is_some() || t.scales.is_some()),
        inputs.documents.as_ref(),
    ) {
        (false, _) => sections,
        (true, Some(docs)) => {
            let mut owned = sections.to_vec();
            let report = corpus_engine::enrichment::atlas::resolution_fields::read_page_fields(
                &mut owned,
                docs,
                &policies,
                &mut page_failures,
            )?;
            for line in report.summary_lines() {
                println!("  ✓ {line}");
            }
            paged = owned;
            &paged
        }
        (true, None) => {
            println!("  ! heading, scales: not read; no source documents were loaded");
            sections
        }
    };

    // A claim kept only when its fields hold the values its kind admits, and a
    // figure signed by its line's label (`admit`, `sign` on a claim type,
    // spec/ONTOLOGY.md 4.8), before the period pass reads the claims' ends; a
    // claim refused by either is recorded, never re-kinded or guessed.
    let mut field_failures = Vec::new();
    let fielded: Vec<SectionExtraction>;
    let sections: &[SectionExtraction] = if policies
        .shape
        .types
        .iter()
        .any(|t| t.sign.is_some() || !t.admit.is_empty())
    {
        let mut owned = sections.to_vec();
        let report = corpus_engine::enrichment::atlas::resolution_signs::normalize_claim_fields(
            &mut owned,
            &policies,
            &mut field_failures,
        );
        for line in report.summary_lines() {
            println!("  ✓ {line}");
        }
        fielded = owned;
        &fielded
    } else {
        sections
    };

    // A kind's period start derived from the ends its documents state, not
    // read (`period` on a claim type, spec/ONTOLOGY.md 4.7); a claim whose
    // start cannot be derived is refused and recorded, never guessed.
    let mut period_failures = Vec::new();
    let periods: Vec<SectionExtraction>;
    let sections: &[SectionExtraction] = match (
        policies.shape.types.iter().any(|t| t.period.is_some()),
        inputs.documents.as_ref(),
    ) {
        (false, _) => sections,
        (true, Some(docs)) => {
            let mut owned = sections.to_vec();
            let report = corpus_engine::enrichment::atlas::resolution_periods::derive_period_starts(
                &mut owned,
                docs,
                &policies,
                &mut period_failures,
            );
            for line in report.summary_lines() {
                println!("  ✓ {line}");
            }
            periods = owned;
            &periods
        }
        (true, None) => {
            println!("  ! period: starts not derived; no source documents were loaded");
            sections
        }
    };

    // One cell's claims at two precisions resolved to the finer (`cells`,
    // spec/ONTOLOGY.md 4.8), after the period pass has given each its start.
    let celled: Vec<SectionExtraction>;
    let sections: &[SectionExtraction] = match (
        policies.shape.types.iter().any(|t| t.cells.is_some()),
        inputs.documents.as_ref(),
    ) {
        (true, Some(docs)) => {
            let mut owned = sections.to_vec();
            let removed = corpus_engine::enrichment::atlas::resolution_fields::resolve_cells(
                &mut owned, docs, &policies,
            );
            for (k, n) in &removed {
                println!("  ✓ cells {k}: {n} coarser claim(s) kept as consistent with a finer one of their cell");
            }
            celled = owned;
            &celled
        }
        _ => sections,
    };

    let want_3b = matches!(phase, ResolvePhase::All);
    // Collect structured drops across both resolution phases so the
    // aggregator (`svrn enrich errors`) can surface them grouped
    // by kind. Empty in the clean-run case.
    let mut resolution_failures: Vec<corpus_engine::enrichment::pipeline::PhaseFailure> =
        Vec::new();

    let sources = inputs
        .projection
        .as_ref()
        .map(|p| p.atoms.clone())
        .unwrap_or_default();

    // Step 3a: always runs. Step 3b is re-resolved from 3a's
    // output so the atom ids remain consistent regardless of
    // whether the caller chose 3a-only or 3b/all.
    let mut step_3a = resolve_entities_and_events_with(sections, embed, &policy, sources)
        .await
        .map_err(|e| format!("atlas resolution (3a) failed: {e}"))?;
    let atlas_dir = target_atlas_dir;
    resolution_failures.extend(read_by_failures);
    resolution_failures.extend(admission_failures);
    resolution_failures.extend(page_failures);
    resolution_failures.extend(field_failures);
    resolution_failures.extend(period_failures);
    resolution_failures.extend(step_3a.failures.iter().cloned());
    if let Some(p) = inputs.projection.take() {
        for line in p.report.summary_lines(&step_3a.sources) {
            println!("  ✓ {line}");
        }
        for (ty, r) in &p.report.same_as {
            println!("  ✓ {}", r.summary(ty));
        }
        // Every surface form and text mention `same_as` and `mentions` read,
        // and the record each went to with its vote (spec/ONTOLOGY.md 4.10).
        if !p.report.same_as.is_empty() {
            let trace: String = p.same_as.iter().map(|v| format!("{v}\n")).collect();
            std::fs::create_dir_all(atlas_dir)
                .and_then(|()| std::fs::write(atlas_dir.join("same_as.jsonl"), trace))
                .map_err(|e| format!("writing same_as.jsonl: {e}"))?;
        }
        resolution_failures.extend(p.report.failures);
    }
    let merged: usize = step_3a.sources.merged.values().sum();

    // Deferred init, not `Option` + `expect`: both branches assign
    // before yielding `w`, and the compiler proves it — so there is no
    // panic path asserting what the control flow already guarantees.
    let counts: ResolveReport;

    let written = if want_3b {
        let mut step_3b =
            resolve_step_3b_with(sections, &step_3a.entities, &step_3a.events, &policy)
                .map_err(|e| format!("atlas resolution (3b) failed: {e}"))?;
        resolution_failures.extend(step_3b.failures.iter().cloned());

        // Merge 3a + 3b edges — they use distinct id ranges so no
        // collision, but the order matters for stable diffing
        // across runs: 3a edges first, then 3b.
        let mut edges = step_3a.edges.clone();
        edges.extend(step_3b.edges.iter().cloned());

        // Gap B: project typed extensions into Position + Opposition
        // atoms + qualified Concept Entities + qualified Claims +
        // new edges. Runs after 3b so mechanism merge can fuzzy-match
        // against the existing Concept entities and EvidenceFor /
        // Concedes edges can target already-resolved positions /
        // claims.
        let mut typed = corpus_engine::enrichment::atlas::resolution::resolve_type_extensions(
            sections,
            &step_3a.entities,
            &[], // no pre-existing positions on first run
            &step_3b.claims,
            // Not `len() + 1`: folds leave gaps, projected atoms hash ids.
            corpus_engine::enrichment::atlas::next_entity_index(&step_3a.entities),
            step_3b.claims.len() + 1,
            1,
            1,
            edges.len() + 1,
        );
        resolution_failures.extend(typed.failures.iter().cloned());

        // Apply qualifier updates to existing entities — set
        // `concept_kind` on Concept atoms whose name matched a
        // mechanism sketch.
        let mut entities = step_3a.entities.clone();
        for e in entities.iter_mut() {
            if let Some(kind) = typed.entity_qualifier_updates.get(&e.id) {
                e.concept_kind = Some(kind.clone());
            }
            // Declared `ref` attributes that 3b snapped to atom ids. Same
            // shape as the qualifier updates above and applied at the same
            // point, because 3b borrows the entity vector this loop owns.
            if let Some(attrs) = step_3b.entity_attribute_updates.get(e.id.as_str()) {
                e.attributes = attrs.clone();
            }
        }
        // Merge new entities (mechanism Concepts the resolver
        // didn't fuzzy-match).
        entities.extend(typed.new_entities.iter().cloned());
        // Merge new claims (evidence + concession).
        let mut claims = step_3b.claims.clone();
        claims.extend(typed.new_claims.iter().cloned());
        // Merge new edges.
        edges.extend(typed.new_edges.iter().cloned());

        // `change.document` stamps, then RESOLVE: one decider per declared type.
        let atoms = BuildAtoms {
            entities: &mut entities,
            events: &mut step_3a.events,
            states: &mut step_3b.states,
            relations: &mut step_3b.relations,
            claims: &mut claims,
            argument_reconstructions: &mut step_3b.argument_reconstructions,
            positions: &mut typed.new_positions,
            oppositions: &mut typed.new_oppositions,
            edges: &mut edges,
            trajectories: &mut step_3b.trajectories,
        };
        let corpus = cfg.corpus_id.as_str();
        let applied = super::atlas_resolve_documents::apply(
            atoms, &inputs, sections, &policies, corpus, infer, embed, atlas_dir,
        );
        resolution_failures.extend(applied.await?);
        // A read claim's voice can name a record only RESOLVE makes, after 3b
        // looked for it (`resolution_voices`): attribute it now, and retract
        // the failure 3b wrote for it.
        // Each voice is asked of its own document first: the names that
        // document's fields give the atoms they name.
        let voices = corpus_engine::enrichment::atlas::resolution_voices::attribute_read_voices_in(
            &mut claims,
            &entities,
            &mut edges,
            &mut resolution_failures,
            inputs.documents.as_ref().map(|d| (d, &inputs.participants)),
            &corpus_engine::enrichment::atlas::resolution_voices::Authors {
                field: policies
                    .change
                    .document
                    .as_ref()
                    .and_then(|d| d.author.as_deref()),
                voice_types: &policies.assertion.voices.attributed_to,
            },
        );
        if voices.unattributed > 0 || voices.authored > 0 {
            println!("  ✓ {}", voices.summary());
        }
        // With each voice decided, a statement read in a stored message and
        // again in a later message's embedded copy is one claim
        // (`resolution_copies`); what named the copy names the original.
        if let Some(docs) = inputs.documents.as_ref() {
            let copies = corpus_engine::enrichment::atlas::resolution_copies::fold_embedded_copies(
                &mut claims,
                &mut edges,
                docs,
            );
            if copies.folded > 0 {
                let swap = |id: &mut corpus_engine::enrichment::atlas::atoms::AtomId| {
                    if let Some(kept) = copies.replaced.get(id) {
                        *id = kept.clone();
                    }
                };
                for p in typed.new_positions.iter_mut() {
                    p.evidence_ids.iter_mut().for_each(swap);
                    p.evidence_ids.dedup();
                }
                for o in typed.new_oppositions.iter_mut() {
                    o.left_atom_id.iter_mut().for_each(swap);
                    o.right_atom_id.iter_mut().for_each(swap);
                }
                println!("  ✓ {}", copies.summary());
            }
        }
        // Tables the recipe names (`source = { file = … }`): records no model
        // wrote, beside those RESOLVE made from the documents.
        let tables = corpus_engine::enrichment::atlas::resolution_tables::project_table_sources(
            &policies,
            super::corpus_io::source_dir(cfg).as_deref(),
            corpus,
            corpus_engine::enrichment::atlas::resolution_tables::TableAtoms {
                entities: &mut entities,
                relations: &mut step_3b.relations,
                edges: &mut edges,
                failures: &mut resolution_failures,
            },
        )?;
        for line in tables.summary_lines() {
            println!("  ✓ {line}");
        }
        // Relations the documents' own fields state (`source = { metadata,
        // from_field | to_field }`, spec/ONTOLOGY.md 4.13), after the tables,
        // so an endpoint may be a record a table made.
        let fields =
            corpus_engine::enrichment::atlas::resolution_field_relations::project_field_relations(
                &policies,
                inputs.documents.as_ref(),
                corpus,
                corpus_engine::enrichment::atlas::resolution_field_relations::FieldAtoms {
                    entities: &mut entities,
                    relations: &mut step_3b.relations,
                    edges: &mut edges,
                    failures: &mut resolution_failures,
                },
            )?;
        for line in fields.summary_lines() {
            println!("  ✓ {line}");
        }
        // Each table relation asked of the read: stated, differing, or
        // looked for in documents the build read and not found.
        let read =
            corpus_engine::enrichment::atlas::resolution_attest::ReadDocuments::from_sections(
                sections,
            );
        let attested = corpus_engine::enrichment::atlas::resolution_attest::attest_table_relations(
            &policies,
            &claims,
            &mut step_3b.relations,
            inputs.documents.as_ref(),
            &inputs.participants,
            &read,
        );
        for line in attested.summary_lines() {
            println!("  ✓ {line}");
        }
        // Every record, table row or none: the documents naming it and how
        // many were read, so a view's "no statement of kind K" carries its
        // search (llama-cpp-graph FINDINGS section 7: issue 1 had five
        // documents naming it and no coverage line, having no table row).
        {
            use corpus_engine::enrichment::atlas::resolution_attest::{
                stamp_read_coverage, ReadScope,
            };
            let scope = ReadScope::new(inputs.documents.as_ref(), &inputs.participants, &read);
            let coverage = stamp_read_coverage(&mut entities, &scope);
            println!("  ✓ {}", coverage.summary_line());
        }

        let result = write_atlas_full(
            atlas_dir,
            &entities,
            &step_3a.events,
            &step_3b.states,
            &step_3b.relations,
            &claims,
            &step_3b.questions,
            &[], // configurations — Phase 8 territory
            &step_3b.argument_reconstructions,
            &typed.new_positions,
            &typed.new_oppositions,
            &edges,
            &step_3b.trajectories,
            // The resolve step is where the atlas becomes real, and it is the
            // only lifecycle point that holds BOTH the finished atom set and an
            // embedder. So it writes the seed table here, in the same write as
            // the v2 store (ei-3-index; EPISTEMIC_INDEX section 1, Ideas row).
            // `embed` is the query-side closure the build was handed: the table
            // and the queries that search it must share one vector space.
            &AtlasSeeding::With(embed.clone()),
        );
        match result {
            Ok(w) => {
                println!("  ✓ {} entity atom(s)", entities.len());
                println!("  ✓ {} event atom(s)", step_3a.events.len());
                println!("  ✓ {} state atom(s)", step_3b.states.len());
                println!("  ✓ {} relation atom(s)", step_3b.relations.len());
                println!("  ✓ {} claim atom(s)", claims.len());
                println!("  ✓ {} question atom(s)", step_3b.questions.len());
                println!(
                    "  ✓ {} argument-reconstruction atom(s)",
                    step_3b.argument_reconstructions.len()
                );
                println!("  ✓ {} position atom(s)", typed.new_positions.len());
                println!("  ✓ {} opposition atom(s)", typed.new_oppositions.len());
                println!("  ✓ {} edge(s) total", edges.len());
                println!("  ✓ {} trajectory chain(s)", step_3b.trajectories.len());
                counts = ResolveReport::Full {
                    entities: entities.len(),
                    events: step_3a.events.len(),
                    states: step_3b.states.len(),
                    relations: step_3b.relations.len(),
                    claims: claims.len(),
                    questions: step_3b.questions.len(),
                    argument_reconstructions: step_3b.argument_reconstructions.len(),
                    positions: typed.new_positions.len(),
                    oppositions: typed.new_oppositions.len(),
                    edges: edges.len(),
                    trajectories: step_3b.trajectories.len(),
                    failures: 0,
                    sources: SourceCounts {
                        projected: step_3a.sources.projected,
                        merged,
                    },
                };
                let party_edges =
                    super::atlas_party_bridge::write_edges(&policies, corpus, atlas_dir)?;
                if party_edges > 0 {
                    println!("  ✓ party bridges: {party_edges} reciprocal proof edges written");
                }
                w
            }
            Err(e) => {
                return Err(format!("writing atlas files: {e}"));
            }
        }
    } else {
        // 3a-only path — mirrors the original behaviour.
        match write_atlas(
            atlas_dir,
            &step_3a.entities,
            &step_3a.events,
            &step_3a.edges,
        ) {
            Ok(w) => {
                println!("  ✓ {} entity atom(s)", step_3a.entities.len());
                println!("  ✓ {} event atom(s)", step_3a.events.len());
                println!("  ✓ {} involves edge(s)", step_3a.edges.len());
                counts = ResolveReport::Step3aOnly {
                    entities: step_3a.entities.len(),
                    events: step_3a.events.len(),
                    edges: step_3a.edges.len(),
                    failures: 0,
                    sources: SourceCounts {
                        projected: step_3a.sources.projected,
                        merged,
                    },
                };
                w
            }
            Err(e) => {
                return Err(format!("writing atlas files: {e}"));
            }
        }
    };

    println!("  ✓ wrote {}", written.atoms_path.display());
    println!("  ✓ wrote {}", written.edges_path.display());
    // The seed table's own line, in its own words -- a deferred or empty seed
    // reads differently from a written one, and none of the three is a zero
    // (ARCH 18.3).
    println!("  ✓ {}", written.seed.describe());

    // Record what this atlas was extracted under, beside the atoms. The
    // atlas directory has to answer that on its own — corpus-engine cannot
    // read this config.json, and `_summary.json` is a derived cache that must
    // be reproducible from the atlas dir alone. EVERY pipeline writes it
    // (EPISTEMIC_INDEX §1, Map row): a built-in genre writes its fixed
    // vocabulary down through the same struct, a prose-only custom atlas
    // writes its terms and the navigation defaults. The map is the
    // pipeline's own (`declared_ontology`), not this config's — one decider.
    match super::pipeline_resolve::resolve_pipeline(cfg) {
        Some(pipeline) => {
            // The ONE writer, shared with `svrn atlas migrate-all`'s converter
            // (`pipeline_map`), so a built atlas and a converted one carry the
            // same bytes for the same pipeline.
            match super::pipeline_map::write_pipeline_map(atlas_dir, cfg, &*pipeline) {
                Ok(w) => println!(
                    "  ✓ wrote {} ({} declared type(s), ontology version {}, pipeline {})",
                    w.path.display(),
                    w.declared_types,
                    w.ontology_version,
                    w.pipeline
                ),
                Err(e) => eprintln!("warning: writing ontology.json: {e}"),
            }
        }
        None => eprintln!(
            "warning: pipeline `{}` is not registered; ontology.json not written",
            cfg.pipeline_id
        ),
    }
    if want_3b {
        println!("  ✓ wrote {}", written.trajectories_path.display());
    } else {
        println!(
            "  ✓ wrote {} (empty — --phase 3a skips it; the default populates it)",
            written.trajectories_path.display()
        );
    }

    // Always persist resolution failures, even empty — that way the
    // aggregator knows "ran cleanly" vs. "hasn't run yet" by whether
    // the file exists. The schema-versioned file is atomic-safe so
    // a mid-run interrupt leaves the prior state intact.
    match corpus_engine::enrichment::atlas::write_atlas_failures(atlas_dir, &resolution_failures) {
        Ok(path) => {
            if resolution_failures.is_empty() {
                println!("  ✓ {} (no resolution drops)", path.display());
            } else {
                println!(
                    "  ! {} drop(s) — see {} (run `svrn enrich errors {}` for remediation)",
                    resolution_failures.len(),
                    path.display(),
                    cfg.corpus_id
                );
            }
        }
        Err(e) => {
            eprintln!("warning: writing resolution_failures.json: {e}");
        }
    }

    let mut report = counts;
    match &mut report {
        ResolveReport::Step3aOnly { failures, .. } | ResolveReport::Full { failures, .. } => {
            *failures = resolution_failures.len();
        }
    }
    Ok(report)
}

/// Collect the per-section atlas sketches from a cached
/// `Phase1Output`'s chapters. Chapters that don't carry a
/// `section_extraction` (legacy / pre-atlas runs) are skipped.
/// Shared with `delta_cmd` (the `enrich delta` subcommand reuses the
/// same filter against its subset cache).
/// `sections` less those whose chapter in the manifest beside the atlas dir
/// is paratext (`ChapterEntry::is_paratext`). No manifest: all of them.
fn without_paratext(
    sections: &[SectionExtraction],
    target_atlas_dir: &Path,
) -> Result<Vec<SectionExtraction>, String> {
    use corpus_engine::enrichment::pipeline::ChapterManifest;
    let Some(path) = target_atlas_dir.parent().map(|p| p.join("chapters.json")) else {
        return Ok(sections.to_vec());
    };
    let Some(manifest) = ChapterManifest::load(&path).map_err(|e| e.to_string())? else {
        tracing::debug!(path = %path.display(), "resolve: no chapter manifest; no paratext filter");
        return Ok(sections.to_vec());
    };
    let paratext: std::collections::HashSet<&str> = manifest
        .chapters
        .iter()
        .filter(|c| c.is_paratext())
        .map(|c| c.id.as_str())
        .collect();
    let kept: Vec<SectionExtraction> = sections
        .iter()
        .filter(|s| !paratext.contains(s.section_id.as_str()))
        .cloned()
        .collect();
    tracing::debug!(
        dropped = sections.len() - kept.len(),
        marked = paratext.len(),
        "resolve: paratext filter"
    );
    if kept.len() < sections.len() {
        println!(
            "  dropped {} paratext section(s) (voice = paratext in {})",
            sections.len() - kept.len(),
            path.display()
        );
    }
    Ok(kept)
}

pub fn collect_section_extractions(chapters: &[ExtractedQuestion]) -> Vec<SectionExtraction> {
    chapters
        .iter()
        .filter_map(|c| c.section_extraction.clone())
        .collect()
}

fn atlas_dir_for(corpus_id: &str) -> PathBuf {
    paths::index_root(corpus_id).join(ATLAS_DIRNAME)
}

/// What one resolve run does. ONE decider for it: `All` is the default
/// everywhere (the verb, `enrich build`, the workflow leaf, `enrich
/// delta`), and `P3a` is an explicit opt-in. The old `P3b` behaved
/// exactly as `All` and was deleted (order ontology-layer-2-one-path).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolvePhase {
    P3a,
    All,
}

impl ResolvePhase {
    /// Parse a `--phase` / `phase` value. `3b` names the phase that was
    /// folded into the default; it refuses with that said rather than
    /// running as a silent synonym.
    pub fn parse(val: &str) -> Result<Self, String> {
        match val {
            "3a" => Ok(ResolvePhase::P3a),
            "all" => Ok(ResolvePhase::All),
            "3b" => Err("phase `3b` was removed: the default runs the whole layer; \
                 drop --phase, or pass --phase 3a for entities and events alone"
                .to_string()),
            other => Err(format!("unknown phase `{other}`; expected 3a or all")),
        }
    }
}

/// `atlas_resolve` — literary-atlas **Phase 3a/3b** as a workflow leaf: resolve
/// the Phase-1 section sketches into canonical atoms + edges + trajectories.
///
/// One atomic op wrapping the *exact* bespoke `resolve_into_dir` (entity merge by
/// description cosine, event dedupe, typed-atom resolution, type extensions) — so
/// a workflow-built atlas is byte-faithful to `svrn enrich atlas-resolve`.
/// It reuses the same machinery (`EnrichConfig`, `DaemonInferenceClient`,
/// `resolve_into_dir`), which is why this leaf lives here in `enrich_cmd` rather
/// than in `sovereign-tools`: the resolver needs a daemon embed closure (the
/// description-cosine rule), and that closure + config live in this crate.
///
/// Effect `Write` (writes the canonical `atlas/` files); needs the daemon up.
pub struct AtlasResolveTool;

impl AtlasResolveTool {
    /// Bind this tool's state to its `atlas_resolve` manifest row.
    ///
    /// The declared half — id, schema, permissions, retry — is the row in
    /// `tool-manifests/`. What is left here is the part that runs.
    pub fn declared(self) -> DeclaredTool {
        let state = Arc::new(self);
        sovereign_contracts::tool_manifest::declared("atlas_resolve", move |params, ctx| {
            let state = Arc::clone(&state);
            async move { state.run(&params, &ctx).await }
        })
    }

    /// The executable half of `atlas_resolve`.
    async fn run(
        &self,
        params: &serde_json::Value,
        _ctx: &ToolContext,
    ) -> sovereign_contracts::error::Result<StepOutput> {
        use sovereign_contracts::error::Error;

        let corpus = params
            .get("corpus")
            .and_then(|v| v.as_str())
            .ok_or_else(|| Error::Execution("atlas_resolve: missing required `corpus`".into()))?;
        // Parse the phase up front (pure) so a bad value fails before any IO.
        let phase = match params.get("phase").and_then(|v| v.as_str()) {
            None => ResolvePhase::All,
            Some(v) => ResolvePhase::parse(v)
                .map_err(|e| Error::Execution(format!("atlas_resolve: {e}")))?,
        };

        // Calls the same `run` the CLI verb calls. This block used to be
        // a line-for-line copy of it — same config load, same `_atlas`
        // pipeline check, same Phase-1 cache read, same
        // `collect_section_extractions`, same embed client, same
        // `resolve_into_dir` — because a `cmd_*` taking argv and
        // returning an exit code was not callable from here. It is now.
        let report = run(&ParsedResolve {
            corpus_id: corpus.to_string(),
            phase,
            asker: Asker::Daemon,
            no_reader: false,
        })
        .await
        .map_err(|e| Error::Execution(format!("atlas_resolve: {e}")))?;

        Ok(StepOutput::Text(format!(
            "atlas_resolve: {}",
            report.summary()
        )))
    }
}

/// A parsed `atlas-resolve` invocation. Public so the `enrich build`
/// orchestrator constructs one directly instead of round-tripping
/// through argv.
#[derive(Debug, Clone)]
pub struct ParsedResolve {
    pub corpus_id: String,
    pub phase: ResolvePhase,
    /// Where RESOLVE's answers and the build's embeddings come from
    /// (`--asker`, `corpus_engine::enrichment::asker`); `daemon` records.
    pub asker: Asker,
    /// `--no-reader`: resolve with no reader's claims, the chapter manifest's
    /// sections empty, so the graph is what the documents' fields, declared
    /// tables and rules make of it. Asked for by name, never assumed when the
    /// Phase-1 cache is missing (that is refused, naming this flag).
    pub no_reader: bool,
}

pub fn parse_args(args: &[String]) -> Result<ParsedResolve, String> {
    let mut corpus_id: Option<String> = None;
    let mut phase = ResolvePhase::All;
    let mut asker = Asker::default();
    let mut no_reader = false;

    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        match a.as_str() {
            "--phase" => {
                let val = args
                    .get(i + 1)
                    .ok_or("--phase requires a value (3a|all)".to_string())?;
                phase = ResolvePhase::parse(val)?;
                i += 2;
            }
            "--asker" => {
                let val = args
                    .get(i + 1)
                    .ok_or("--asker requires a value (daemon|replay|gold)".to_string())?;
                asker = Asker::parse(val)?;
                i += 2;
            }
            "--no-reader" => {
                no_reader = true;
                i += 1;
            }
            other if other.starts_with("--") => {
                return Err(format!("unknown flag: {other}"));
            }
            other => {
                if corpus_id.is_none() {
                    corpus_id = Some(other.to_string());
                    i += 1;
                } else {
                    return Err(format!("unexpected positional argument: {other}"));
                }
            }
        }
    }

    let corpus_id = corpus_id.ok_or_else(|| "missing <corpus-id>".to_string())?;
    Ok(ParsedResolve {
        corpus_id,
        phase,
        asker,
        no_reader,
    })
}

#[cfg(test)]
#[path = "atlas_resolve_tests.rs"]
mod tests;
