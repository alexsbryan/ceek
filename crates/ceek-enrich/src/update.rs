// SPDX-License-Identifier: AGPL-3.0-or-later
//! `ceek-enrich update <recipe.toml>` and `ceek-enrich reindex <recipe.toml>
//! <document>...`: bring an installed corpus up to its re-pulled local source
//! in place, re-reading and re-embedding only some documents, and keeping
//! what the index held before as history.
//!
//! - `update` takes the delta path (`corpus_engine::update::delta`): every
//!   document of the source that is new, changed or gone.
//! - `reindex` takes the reindex path
//!   (`CorpusEngine::reindex_by_source_doc_id`): the documents named, read
//!   from their records in the source now, whether or not they changed (a
//!   reader's fix, a document flagged by hand).
//!
//! Why: neither path had an entry point but tests, and a source re-pulled
//! whole (cityhall's nightly Legistar pull) went through `refresh`, which
//! re-embeds every document. The operator approved giving both paths a real
//! job on 2026-11-24, with "old claims kept on every update path"
//! (EVIDENCE_BARS.md section 9).
//!
//! What both keep, as `refresh` does: the departing rows of each replaced or
//! deleted document and their texts (in `revisions/`), the departing records
//! store as an archived family under the departing snapshot (exported first
//! when no family represents it, [`super::export_departing`]), the store's
//! vocabulary beside the archive, and the departing snapshot in the order.
//!
//! The update is in place. The records store (`atlas/`) is the one the old
//! documents were read into until the corpus is read again; the query marks
//! its pins `not the current source` where their document changed.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use corpus_engine::CorpusEngine;
use sovereign_enrichment_catalog::paths;

use super::{ARCHIVED_VOCABULARY, Params, embedding_engine, export_departing};

const UPDATE_USAGE: &str = "usage: ceek-enrich update <recipe.toml> [--embed-model <stem>] [--embed-base-url <url>] [--reader-model <id> --reader-base-url <url>] [--models <file>] [--param k=v]... [--param-env k=VAR]...";
const REINDEX_USAGE: &str = "usage: ceek-enrich reindex <recipe.toml> <document>... [--embed-model <stem>] [--embed-base-url <url>] [--reader-model <id> --reader-base-url <url>] [--models <file>] [--param k=v]... [--param-env k=VAR]...";

/// `ceek-enrich update`.
pub async fn run(args: &[String]) -> i32 {
    dispatch(args, false).await
}

/// `ceek-enrich reindex`.
pub async fn run_reindex(args: &[String]) -> i32 {
    dispatch(args, true).await
}

async fn dispatch(args: &[String], reindex: bool) -> i32 {
    let usage = if reindex { REINDEX_USAGE } else { UPDATE_USAGE };
    let mut positional: Vec<&str> = Vec::new();
    let mut given = crate::full_install::Given::default();
    let mut params = Params::default();
    let mut i = 0;
    while i < args.len() {
        match params.take(args, i) {
            Some(Ok(())) => {
                i += 2;
                continue;
            }
            Some(Err(usage)) => {
                eprintln!("error: {usage}");
                return 2;
            }
            None => {}
        }
        match given.take(args, i) {
            Some(Ok(())) => {
                i += 2;
                continue;
            }
            Some(Err(e)) => {
                eprintln!("error: {e}\n{usage}");
                return 2;
            }
            None => {}
        }
        match args[i].as_str() {
            other if !other.starts_with("--") => {
                positional.push(other);
                i += 1;
            }
            other => {
                eprintln!("error: unexpected argument `{other}`\n{usage}");
                return 2;
            }
        }
    }
    let Some((target, names)) = positional.split_first() else {
        eprintln!("{usage}");
        return 2;
    };
    if reindex == names.is_empty() {
        eprintln!("{usage}");
        return 2;
    }
    let result = match prepare(target, given, params) {
        Ok(p) if reindex => reindex_named(p, names).await,
        Ok(p) => update(p).await,
        Err(e) => Err(e),
    };
    match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

/// An installed corpus, its re-pulled source, and the engine over it.
struct Prepared {
    id: String,
    source: PathBuf,
    indexes: PathBuf,
    root: PathBuf,
    engine: Arc<CorpusEngine>,
    /// The model flags, for the graph steps after the documents change.
    given: crate::full_install::Given,
}

fn prepare(
    target: &str,
    given: crate::full_install::Given,
    params: Params,
) -> Result<Prepared, String> {
    // The embedder from its flag or the models file; the reader is asked for
    // only by the graph steps, after the index is updated.
    let models = crate::full_install::resolve_models(&given, false)?;
    // The recipe is registered (an edited recipe takes effect, a relative
    // source path is resolved beside it), as `refresh <recipe.toml>` does.
    if !Path::new(target).is_file() {
        return Err(format!(
            "{target} is not a recipe file; this verb takes the recipe the source is pulled by"
        ));
    }
    let registered =
        corpus_engine::recipe_install::register(Path::new(target), &paths::recipes_dir())?
            .registered_at;
    let recipe = corpus_engine::Recipe::from_file(&registered)
        .map_err(|e| format!("recipe {} does not load: {e}", registered.display()))?;
    let recipe = params.resolve(recipe)?;
    let id = recipe.corpus.id.clone();
    let source = match &recipe.acquire {
        corpus_engine::recipe::AcquirerConfig::LocalFile { path, member, .. }
            if member.is_none() =>
        {
            expand_home(&with_parameters(path, &recipe.resolved_parameters)?)
        }
        _ => {
            return Err(format!(
                "{id}'s source is not one local file; this verb reads a `local_file` source (use refresh)"
            ));
        }
    };
    let indexes = paths::indexes_dir();
    let root = indexes.join(&id);
    if !root.join("_corpus_meta.json").is_file() {
        return Err(format!("{id} is not installed; install it first"));
    }
    let engine = Arc::new(embedding_engine(
        &indexes,
        &models.embed_model,
        models.embed_base_url.as_deref(),
    )?);
    Ok(Prepared {
        id,
        source,
        indexes,
        root,
        engine,
        given,
    })
}

async fn update(p: Prepared) -> Result<(), String> {
    let Prepared {
        id,
        source,
        indexes,
        root,
        engine,
        given,
    } = p;
    let delta = engine
        .source_update(&id, &source)
        .await
        .map_err(|e| format!("comparing {} with {id}: {e}", source.display()))?;
    let u = &delta.update;
    println!(
        "  update {id}: {} new, {} changed, {} gone, against {}",
        u.new_documents.len(),
        u.updated_documents.len(),
        u.deleted_documents.len(),
        source.display()
    );
    if u.new_documents.is_empty()
        && u.updated_documents.is_empty()
        && u.deleted_documents.is_empty()
    {
        println!("  update {id}: nothing changed");
        return Ok(());
    }
    // Which windows the graph was read from, before the documents change.
    crate::full_install::note_read_windows(&id).await?;
    let departing =
        corpus_index::index::history::source_snapshot(&root).map_err(|e| e.to_string())?;
    let aside = indexes.join("_update").join(&id);
    export_departing(&id, &root, &aside, "update").await?;

    // A document stored in several parts (a long Markdown file's sections)
    // is stored again with all of them; the graph steps after it read again
    // only the windows whose words changed.
    Arc::clone(&engine)
        .apply_source_update(
            delta,
            Box::new(|stage, current, total| {
                // One line per batch, so a long update is never silent.
                println!("  update: {stage:?} {current} of {total}");
            }),
        )
        .await
        .map_err(|e| format!("updating {id}: {e}"))?;
    let _ = std::fs::remove_dir_all(&aside);
    finish(&engine, &id, &root, departing.as_deref(), "update", &given).await
}

async fn reindex_named(p: Prepared, names: &[&str]) -> Result<(), String> {
    let Prepared {
        id,
        source,
        indexes,
        root,
        engine,
        given,
    } = p;
    let names: Vec<String> = names.iter().map(|n| n.to_string()).collect();
    let records = engine
        .source_records(&id, &source, &names)
        .await
        .map_err(|e| format!("reading {}: {e}", source.display()))?;
    let missing: Vec<&String> = names.iter().filter(|n| !records.contains_key(*n)).collect();
    if !missing.is_empty() {
        return Err(format!(
            "no record in {} is named {}; nothing was reindexed",
            source.display(),
            missing
                .iter()
                .map(|n| n.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    let recipe = engine
        .load_recipe(&id)
        .await
        .map_err(|e| format!("loading {id}'s recipe: {e}"))?;
    crate::full_install::note_read_windows(&id).await?;
    let departing =
        corpus_index::index::history::source_snapshot(&root).map_err(|e| e.to_string())?;
    let aside = indexes.join("_update").join(&id);
    export_departing(&id, &root, &aside, "reindex").await?;
    // One reindex of all the names: one departing snapshot, one new one.
    let documents: Vec<(&str, &str)> = names
        .iter()
        .map(|n| (n.as_str(), records[n].as_str()))
        .collect();
    let results = engine
        .reindex_by_source_doc_ids(&id, &documents, &recipe.extract, &recipe.chunk)
        .await
        .map_err(|e| format!("reindexing {} documents in {id}: {e}", documents.len()))?;
    for (name, result) in results {
        println!("  reindex {id}: {name}: {result:?}");
    }
    let _ = std::fs::remove_dir_all(&aside);
    finish(&engine, &id, &root, departing.as_deref(), "reindex", &given).await
}

/// After an in-place update: the vocabulary the departing records were
/// resolved under goes beside their archive, as `refresh` keeps it.
async fn finish(
    engine: &CorpusEngine,
    id: &str,
    root: &Path,
    departing: Option<&str>,
    verb: &str,
    given: &crate::full_install::Given,
) -> Result<(), String> {
    // The typed records were read from the old documents' metadata.
    for line in engine
        .rebuild_records(id)
        .await
        .map_err(|e| format!("rebuilding {id}'s records: {e}"))?
    {
        println!("  {verb} {id}: {line}");
    }
    if let Some(d) = departing {
        let vocabulary = root.join("atlas").join("ontology.json");
        let dir = corpus_index::index::history::snapshots_dir(root).join(d);
        for archive in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let to = archive.path().join(ARCHIVED_VOCABULARY);
            if archive.path().is_dir() && vocabulary.is_file() && !to.exists() {
                std::fs::copy(&vocabulary, &to).map_err(|e| format!("{}: {e}", to.display()))?;
            }
        }
        let archived = std::fs::read_dir(&dir).into_iter().flatten().count();
        println!("  {verb} {id}: the departing snapshot {d} holds {archived} archive(s)");
    }
    // Compact and prune, as a full build does at its end: this verb holds the
    // corpus alone, so no reader holds an old version and the retention is
    // zero. History is the revisions and the snapshot archives, never the
    // tables' old versions. Without it, every delta's versions piled up and
    // the storage's own cleanup read them all every 20 commits (2026-11-28).
    let index = corpus_index::index::CorpusIndex::open(root)
        .await
        .map_err(|e| format!("opening {id} to compact it: {e}"))?;
    let zero = corpus_index::index::Retention {
        min_age_days: 0,
        keep_versions: None,
    };
    let chunks = index
        .optimize(Some(zero))
        .await
        .map_err(|e| format!("compacting {id}'s chunks: {e}"))?;
    let records = index
        .maintain_records(&zero)
        .await
        .map_err(|e| format!("compacting {id}'s records: {e}"))?;
    println!(
        "  {verb} {id}: compacted; {} old chunk version(s) and {records} old record version(s) removed",
        chunks.old_versions_removed
    );
    let now = corpus_index::index::history::source_snapshot(root).map_err(|e| e.to_string())?;
    println!(
        "  {verb} {id}: now at snapshot {}",
        now.as_deref().unwrap_or("(no documents)")
    );
    let windows = crate::init::rewrite_window_manifest(id).await?;
    println!("{}", crate::init::windows_line(verb, id, &windows));
    // The checked answers this change put in doubt (receipts.rs), named
    // before the graph steps, which may fail on a record with no reader.
    crate::receipts::report_flagged(id, verb);
    // The graph is read again from the changed windows, as `install` reads
    // it; then every kept question over the record runs again, at the end of
    // the update itself (no daemon), and says whether the graph was read
    // again (kept.rs).
    let (graph, ran) = crate::full_install::after_documents_changed(id, given, verb).await;
    if !crate::kept::after_with(id, verb, &graph) {
        return Err(format!(
            "{id} is updated, but its kept questions were not run again"
        ));
    }
    if !ran {
        return Err(format!(
            "{id}'s index is updated, but its graph was not read again (above)"
        ));
    }
    Ok(())
}

/// `path` with its `{name}` placeholders filled from the recipe's resolved
/// parameters, as install fills a `local_file` path. Until 2026-12-15 update
/// read the path as written, so a recipe taking its mailbox as `--param
/// path=...` (the work-mail recipe) was compared against a folder named
/// `{path}`. A placeholder no parameter fills is refused, named.
fn with_parameters(
    path: &str,
    params: &corpus_engine::recipe::ResolvedParameters,
) -> Result<String, String> {
    let filled = params.values.iter().fold(path.to_string(), |p, (k, v)| {
        p.replace(&format!("{{{k}}}"), &v.as_interpolation())
    });
    match (filled.find('{'), filled.find('}')) {
        (Some(a), Some(b)) if a < b => Err(format!(
            "the source path `{path}` names {} and no --param gives it",
            &filled[a..=b]
        )),
        _ => Ok(filled),
    }
}

fn expand_home(path: &str) -> PathBuf {
    match (path.strip_prefix("~/"), std::env::var_os("HOME")) {
        (Some(rest), Some(home)) => PathBuf::from(home).join(rest),
        _ => PathBuf::from(path),
    }
}

#[cfg(test)]
mod tests {
    use super::with_parameters;
    use corpus_engine::recipe::{ParameterValue, ResolvedParameters};

    #[test]
    fn a_source_path_takes_its_parameters() {
        let mut p = ResolvedParameters::default();
        p.values
            .insert("path".into(), ParameterValue::String("/mail/quic".into()));
        assert_eq!(with_parameters("{path}", &p).unwrap(), "/mail/quic");
        assert_eq!(
            with_parameters("~/fixed/box.mbox", &p).unwrap(),
            "~/fixed/box.mbox"
        );
        let unfilled = with_parameters("{path}", &ResolvedParameters::default()).unwrap_err();
        assert!(unfilled.contains("{path}"), "{unfilled}");
    }
}
