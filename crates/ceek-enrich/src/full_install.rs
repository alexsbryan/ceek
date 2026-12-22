// SPDX-License-Identifier: AGPL-3.0-or-later
//! `install` through to a graph whose answers carry citation tokens
//! (docs/UI_LAYER_SPEC.md §7.1: "a recipe is all it takes").
//!
//! Until 2026-12-06 `install` registered and ingested only; the graph took
//! five more commands and a config.json edited by hand (the rebuild of
//! wessex-hoard-doc and sep-consciousness-doc on 2026-12-04: `init`, a `jq`
//! edit setting the reader and its URL, `extract --full --resume`, `resolve`,
//! `ontology export`). For a recipe the document reader reads, `install` now
//! runs them itself, and each run resumes where the last one stopped:
//!
//! - the index is built once: a stamp naming this recipe means it is done
//!   (building again would append a second documents layer, `refresh`'s note);
//! - `init` runs once, then the reader and its URL are written into
//!   config.json from the models given, and a different reader is refused;
//! - `extract` retries the windows that failed, reads the ones not yet read
//!   (`--full --resume`), and promotes the checkpoint (`--finalize`);
//! - `resolve` and the export run again only when the read checkpoint has
//!   changed since they last ran (`install-state.json` in the enrichment dir).
//!
//! The same steps run after `update`, `reindex` and `refresh` change a
//! record's documents ([`after_documents_changed`]), before its kept
//! questions run: until 2026-12-06 those verbs left the graph read from the
//! old documents, and a kept answer rested on old claims until `resolve`.
//!
//! The models come from flags or one file the user writes once
//! ([`models_path`]); none is defaulted (AGENTS rule 8), and a missing one is
//! named with the flag that sets it.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use sovereign_enrichment_catalog::config::EnrichConfig;
use sovereign_enrichment_catalog::paths;

/// The environment variable naming the models file.
pub(crate) const MODELS_ENV: &str = "CEEK_MODELS";

/// The models file: `[embed]`, `[reader]`, `[query]` and `[research]`, each
/// a `model` and a `base_url`. `[query]` is the model the engine writes a
/// typed query with (`ask`, the door); `[research]` is the deep-research
/// system's model (`research`, the door), which may also name the
/// `embed_base_url` its searches embed with (else `[embed]`'s) and the
/// `source` it searches by default (`record` or `web`). `[search]` is the
/// web search service a web run uses: `provider` (duckduckgo, brave, tavily,
/// searxng), its `api_key` or `api_key_env` (the variable holding it), and a
/// searxng instance's `base_url`. Install reads only `[embed]` and
/// `[reader]`, and `[transcribe]`, the speech-to-text model that hears a
/// sound or video file (`media.rs`).
#[derive(Debug, Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ModelsFile {
    embed: Option<Endpoint>,
    reader: Option<Endpoint>,
    query: Option<Endpoint>,
    /// The speech-to-text model that hears sound and video files (`media.rs`).
    transcribe: Option<Endpoint>,
    research: Option<ResearchEndpoint>,
    search: Option<SearchService>,
}

#[derive(Debug, Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ResearchEndpoint {
    model: Option<String>,
    base_url: Option<String>,
    embed_base_url: Option<String>,
    source: Option<String>,
}

#[derive(Debug, Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct SearchService {
    provider: Option<String>,
    api_key: Option<String>,
    api_key_env: Option<String>,
    base_url: Option<String>,
}

#[derive(Debug, Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Endpoint {
    model: Option<String>,
    base_url: Option<String>,
    /// For a server that asks for a key (a hosted service): the environment
    /// variable holding it. The key itself is never written in the file.
    api_key_env: Option<String>,
    /// For a server off this machine: the custody released to it
    /// (`personal`, `peer` or `public-web`). Without it the client sends
    /// that server no text.
    consent: Option<String>,
}

/// How a section's server is reached, for `guide`: what the two lines a
/// server off this machine needs say.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Access {
    /// The server is on this machine, so it needs neither line.
    pub on_box: bool,
    /// The variable `api_key_env` names, and whether it is set.
    pub key_var: Option<(String, bool)>,
    /// `consent` as written, once checked.
    pub consent: Option<String>,
}

impl Access {
    /// Why this server would be sent nothing, in the guide's words; `None`
    /// when it can be used.
    pub(crate) fn blocked(&self, section: &str) -> Option<String> {
        if let Some((var, false)) = &self.key_var {
            return Some(format!(
                "its `api_key_env` names {var}, which is not set in this shell"
            ));
        }
        if !self.on_box && self.consent.is_none() {
            return Some(format!(
                "it is not on this machine and [{section}] has no `consent` line, so ceek sends \
                 it nothing; to let this text go to it, add `consent = \"personal\"` under [{section}]"
            ));
        }
        None
    }
}

/// Hand each section's key and consent to the model client's table
/// (`inference_client::hosted`), keyed by the server's URL, so every client
/// built for that server sends the key and passes the release gate, and no
/// other server is sent it. `strict` refuses a key variable that is not set
/// (an install or an ask would fail at the server with a 401); the guide
/// reads leniently and says so in its own line. Returns each section's
/// [`Access`] in the order embed, reader, query.
fn register_hosted(file: &ModelsFile, strict: bool) -> Result<[Access; 3], String> {
    use sovereign_enrichment_build::inference_client::{hosted, parse_consent_class};
    let mut seen: Vec<(String, &str, Option<String>, Option<String>)> = Vec::new();
    let mut out: [Access; 3] = Default::default();
    for (i, (section, ep)) in [
        ("embed", &file.embed),
        ("reader", &file.reader),
        ("query", &file.query),
    ]
    .into_iter()
    .enumerate()
    {
        let Some(ep) = ep else { continue };
        let consent = ep
            .consent
            .as_deref()
            .map(|c| parse_consent_class(c).map_err(|e| format!("[{section}] consent: {e}")))
            .transpose()?;
        let mut key = None;
        if let Some(var) = &ep.api_key_env {
            match std::env::var(var) {
                Ok(k) if !k.trim().is_empty() => key = Some(k.trim().to_string()),
                _ if strict => {
                    return Err(format!(
                        "[{section}] api_key_env names {var}, which is not set"
                    ));
                }
                _ => {}
            }
            out[i].key_var = Some((var.clone(), key.is_some()));
        }
        out[i].consent = consent.map(|c| c.as_str().to_string());
        let Some(base) = ep.base_url.as_deref() else {
            continue;
        };
        out[i].on_box = hosted::on_this_machine(base);
        // One server, one row: two sections naming it must say the same of
        // it, or the later would silently overrule the earlier.
        let at = base.trim_end_matches('/').to_string();
        if let Some((_, other, var, said)) = seen.iter().find(|(b, ..)| *b == at) {
            if *var != ep.api_key_env || *said != out[i].consent {
                return Err(format!(
                    "[{other}] and [{section}] name the same server, {base}, with a different \
                     `api_key_env` or `consent`; write the same two lines under both"
                ));
            }
        }
        seen.push((at, section, ep.api_key_env.clone(), out[i].consent.clone()));
        if key.is_some() || consent.is_some() {
            hosted::register(
                base,
                hosted::Hosted {
                    api_key: key,
                    consent,
                },
            );
        }
    }
    Ok(out)
}

/// The model flags as given on the command line.
#[derive(Debug, Default)]
pub(crate) struct Given {
    pub embed_model: Option<String>,
    pub embed_base_url: Option<String>,
    pub reader_model: Option<String>,
    pub reader_base_url: Option<String>,
    pub models_file: Option<String>,
}

impl Given {
    /// Take the model flag at `args[i]` and its value: `Some(Ok)` taken (two
    /// arguments), `Some(Err)` a model flag with no value, `None` another
    /// argument. One parser for `install`, `update`, `reindex` and `refresh`.
    pub(crate) fn take(&mut self, args: &[String], i: usize) -> Option<Result<(), String>> {
        let slot = match args[i].as_str() {
            "--embed-model" => &mut self.embed_model,
            "--embed-base-url" => &mut self.embed_base_url,
            "--reader-model" => &mut self.reader_model,
            "--reader-base-url" => &mut self.reader_base_url,
            "--models" => &mut self.models_file,
            _ => return None,
        };
        Some(match args.get(i + 1).filter(|v| !v.is_empty()) {
            Some(v) => {
                *slot = Some(v.clone());
                Ok(())
            }
            None => Err(format!("{} needs a value", args[i])),
        })
    }
}

/// The models an install uses, each from its flag or the models file.
#[derive(Debug)]
pub(crate) struct Models {
    pub embed_model: String,
    /// `None` only for an install that ends at the index, which embeds
    /// through the model service as before.
    pub embed_base_url: Option<String>,
    /// The reader and its URL, for an install that reads.
    pub reader: Option<(String, String)>,
}

/// Where the models file is: `--models`, else `$CEEK_MODELS`, else its
/// [`default_models_path`] under `$XDG_CONFIG_HOME` or `~/.config`. The
/// second element says whether it was named (a named file must exist; the
/// default place may be empty).
pub(crate) fn models_path(flag: Option<&str>) -> Option<(PathBuf, bool)> {
    if let Some(f) = flag {
        return Some((PathBuf::from(f), true));
    }
    if let Some(f) = std::env::var_os(MODELS_ENV).filter(|v| !v.is_empty()) {
        return Some((PathBuf::from(f), true));
    }
    Some((default_models_path(&config_home()?), false))
}

/// `$XDG_CONFIG_HOME`, else `.config` in the home folder. The home folder is
/// std's: `$HOME`, and on Windows, which sets no `HOME`, the user's profile
/// (through v0.1.0 a Windows user was named no place to write the file).
fn config_home() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::home_dir().map(|h| h.join(".config")))
}

/// `ceek/models.toml` under the config folder: the place the guide names, the
/// same for the release and a development build. Through v0.1.0 the program
/// read `ceek-enrich/models.toml`, so a file there is still read while there
/// is none at the new place.
fn default_models_path(config: &Path) -> PathBuf {
    let at = config.join("ceek").join("models.toml");
    let old = older_models_path(config);
    if !at.is_file() && old.is_file() {
        old
    } else {
        at
    }
}

fn older_models_path(config: &Path) -> PathBuf {
    config.join("ceek-enrich").join("models.toml")
}

/// The older default file, when another is read in its place.
fn unread_models_file(at: Option<&(PathBuf, bool)>) -> Option<PathBuf> {
    let (path, named) = at?;
    let old = older_models_path(&config_home()?);
    (!named && old.is_file() && old != *path).then_some(old)
}

fn load_models_file(at: Option<&(PathBuf, bool)>) -> Result<ModelsFile, String> {
    let Some((path, named)) = at else {
        return Ok(ModelsFile::default());
    };
    match std::fs::read_to_string(path) {
        Ok(text) => toml::from_str(&text).map_err(|e| {
            format!(
                "the models file {} does not read: {e}\n\
                 it holds [embed], [reader], [query], [transcribe] and [research], each with `model` \
                 and `base_url`",
                path.display()
            )
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && !named => Ok(ModelsFile::default()),
        Err(e) => Err(format!("the models file {}: {e}", path.display())),
    }
}

/// What the models file says, for `guide` and `ask`: where it is (none when
/// neither a flag, `$CEEK_MODELS` nor a home folder names a place), whether
/// it exists, and each section's `model` and `base_url` as written.
#[derive(Debug, Default)]
pub(crate) struct ModelsView {
    pub path: Option<PathBuf>,
    pub exists: bool,
    /// The older default file, when there is one and `path` is read in its
    /// place: named, so an edit to it is not made for nothing.
    pub unread: Option<PathBuf>,
    pub embed: (Option<String>, Option<String>),
    pub reader: (Option<String>, Option<String>),
    pub query: (Option<String>, Option<String>),
    /// `[transcribe]`'s model and URL: the speech-to-text model that hears
    /// sound and video files at install (`media.rs`).
    pub transcribe: (Option<String>, Option<String>),
    /// `[research]`'s model and URL, and the URL its searches embed with:
    /// its own `embed_base_url`, else `[embed]`'s `base_url`.
    pub research: (Option<String>, Option<String>, Option<String>),
    /// `[research]`'s `source`, checked: record unless it says web.
    pub research_source: crate::research::Source,
    /// `[search]`, checked: `None` when absent; `Some(Err)` names what is
    /// wrong with it (a provider without its key, a key variable unset).
    pub search: Option<Result<crate::research::WebSearch, String>>,
    /// How `[embed]`, `[reader]` and `[query]`'s servers are reached, in
    /// that order.
    pub access: [Access; 3],
}

/// What the models file says, with each hosted section's key and consent
/// handed to the model client. A key variable that is not set is an error.
pub(crate) fn models_view(flag: Option<&str>) -> Result<ModelsView, String> {
    models_view_as(flag, true)
}

/// [`models_view`] for `guide`, which reports a key variable that is not
/// set in its own line and goes on.
pub(crate) fn models_view_for_guide(flag: Option<&str>) -> Result<ModelsView, String> {
    models_view_as(flag, false)
}

fn models_view_as(flag: Option<&str>, strict: bool) -> Result<ModelsView, String> {
    let at = models_path(flag);
    let file = load_models_file(at.as_ref())?;
    let access = register_hosted(&file, strict)?;
    let pair = |e: Option<Endpoint>| e.map_or((None, None), |e| (e.model, e.base_url));
    let embed = pair(file.embed);
    let research_source = match file.research.as_ref().and_then(|r| r.source.as_deref()) {
        Some(s) => {
            crate::research::Source::parse(s).map_err(|e| format!("[research] source: {e}"))?
        }
        None => crate::research::Source::Record,
    };
    let research = file.research.map_or((None, None, None), |r| {
        (
            r.model,
            r.base_url,
            r.embed_base_url.or_else(|| embed.1.clone()),
        )
    });
    let search = file.search.map(|s| {
        let key = match (s.api_key, s.api_key_env) {
            (Some(k), _) => Some(k),
            (None, Some(var)) => match std::env::var(&var) {
                Ok(k) if !k.is_empty() => Some(k),
                _ => {
                    return Err(format!(
                        "[search] api_key_env names {var}, which is not set"
                    ));
                }
            },
            (None, None) => None,
        };
        let provider = s
            .provider
            .ok_or_else(|| "[search] needs a `provider`".to_string())?;
        crate::research::WebSearch::new(&provider, key, s.base_url)
    });
    Ok(ModelsView {
        exists: at.as_ref().is_some_and(|(p, _)| p.is_file()),
        unread: unread_models_file(at.as_ref()),
        path: at.map(|(p, _)| p),
        embed,
        reader: pair(file.reader),
        query: pair(file.query),
        transcribe: pair(file.transcribe),
        research,
        research_source,
        search,
        access,
    })
}

/// The models for an install, from the flags first and the models file
/// second. `reads` asks for the reader and for the embed URL as well (the
/// resolve step embeds the graph's atoms; with no embed URL config.json would
/// send them to the reader). A missing one is named with its flag.
pub(crate) fn resolve_models(given: &Given, reads: bool) -> Result<Models, String> {
    let at = models_path(given.models_file.as_deref());
    let file = load_models_file(at.as_ref())?;
    register_hosted(&file, true)?;
    let where_file = at.as_ref().map_or_else(
        || "a models file (--models <file>)".to_string(),
        |(p, _)| p.display().to_string(),
    );
    let pick = |flag: &Option<String>, section: Option<&Endpoint>, key: &str| {
        flag.clone().or_else(|| {
            section.and_then(|s| match key {
                "model" => s.model.clone(),
                _ => s.base_url.clone(),
            })
        })
    };
    crate::media::hear_with(hearer(file.transcribe.as_ref(), &where_file));
    let mut missing = Vec::new();
    let embed_model = pick(&given.embed_model, file.embed.as_ref(), "model");
    if embed_model.is_none() {
        missing.push(format!(
            "no embed model: pass --embed-model <stem>, or set `model` under [embed] in {where_file}"
        ));
    }
    let embed_base_url = pick(&given.embed_base_url, file.embed.as_ref(), "base_url");
    let mut reader = None;
    if reads {
        if embed_base_url.is_none() {
            missing.push(format!(
                "no embed URL: pass --embed-base-url <url>, or set `base_url` under [embed] in {where_file}"
            ));
        }
        let model = pick(&given.reader_model, file.reader.as_ref(), "model");
        let base = pick(&given.reader_base_url, file.reader.as_ref(), "base_url");
        if model.is_none() {
            missing.push(format!(
                "no reader model: pass --reader-model <id>, or set `model` under [reader] in {where_file}"
            ));
        }
        if base.is_none() {
            missing.push(format!(
                "no reader URL: pass --reader-base-url <url>, or set `base_url` under [reader] in {where_file}"
            ));
        }
        reader = model.zip(base);
    }
    if !missing.is_empty() {
        return Err(missing.join("\n"));
    }
    Ok(Models {
        embed_model: embed_model.unwrap_or_default(),
        embed_base_url,
        reader,
    })
}

/// The speech model under `[transcribe]`, or why there is none. A sound or
/// video file is listed as failed with that reason; the rest of a folder is
/// read. A server off this machine is sent sound only with `consent`, as the
/// other sections' servers are sent text.
fn hearer(ep: Option<&Endpoint>, where_file: &str) -> Result<crate::media::Hearer, String> {
    use sovereign_enrichment_build::inference_client::{hosted, parse_consent_class};
    let how = format!(
        "set `model` and `base_url` under [transcribe] in {where_file}: a server that answers \
         /v1/audio/transcriptions, such as nemo-speech or whisper.cpp's"
    );
    let Some(ep) = ep else {
        return Err(format!(
            "no speech-to-text model is set, so its speech was not heard: {how}"
        ));
    };
    let (Some(model), Some(base_url)) = (ep.model.clone(), ep.base_url.clone()) else {
        return Err(format!(
            "[transcribe] names no model or no URL, so its speech was not heard: {how}"
        ));
    };
    if !hosted::on_this_machine(&base_url) {
        match ep.consent.as_deref().map(parse_consent_class) {
            Some(Ok(_)) => {}
            Some(Err(e)) => return Err(format!("[transcribe] consent: {e}")),
            None => {
                return Err(format!(
                    "[transcribe] names {base_url}, a server off this machine, with no `consent`, \
                     so no sound was sent to it"
                ));
            }
        }
    }
    let key = match &ep.api_key_env {
        None => None,
        Some(var) => match std::env::var(var) {
            Ok(k) if !k.trim().is_empty() => Some(k.trim().to_string()),
            _ => {
                return Err(format!(
                    "[transcribe] api_key_env names {var}, which is not set"
                ));
            }
        },
    };
    Ok(crate::media::Hearer {
        model,
        base_url,
        key,
    })
}

/// The recipe file `arg` names: a path to a recipe file, else the recipe
/// installed under that id, else the recipe shipped under that id (written
/// with its sources into the data root's recipes dir first).
pub(crate) fn recipe_for(arg: &str) -> Result<PathBuf, String> {
    let path = Path::new(arg);
    if path.is_file() {
        return Ok(path.to_path_buf());
    }
    if arg.contains('/') || arg.ends_with(".toml") {
        return Err(format!("no recipe file at {arg}"));
    }
    let recipes = paths::recipes_dir();
    let installed = corpus_engine::recipe_install::recipe_path_in(&recipes, arg);
    if installed.is_file() {
        println!(
            "  recipe {arg}: the one installed at {}",
            installed.display()
        );
        return Ok(installed);
    }
    match corpus_engine::recipe_install::place_shipped(arg, &recipes)? {
        Some(placed) => {
            println!("  recipe {arg}: shipped; written to {}", placed.display());
            Ok(placed)
        }
        None => {
            let ids = corpus_engine::recipe_source::default_source().recipe_ids();
            Err(format!(
                "`{arg}` is not a recipe file, an installed recipe or a shipped recipe id; \
                 the shipped ids are: {}",
                ids.join(", ")
            ))
        }
    }
}

/// Whether the document reader reads this recipe: the reader whose claims
/// carry read pins, so whose answers carry tokens.
pub(crate) fn reads_documents(recipe: &corpus_engine::Recipe) -> bool {
    recipe
        .custom_atlas_spec()
        .is_some_and(|spec| spec.policies().reads_documents())
}

/// Whether the index under `id` was built from the registered recipe whose
/// stamp is `sha`: `Ok(true)` built from it, `Ok(false)` not built (or an
/// ingest that never finished, which writes no stamp), `Err` built from
/// another recipe.
pub(crate) fn index_built_from(id: &str, sha: &str) -> Result<bool, String> {
    match corpus_index::corpus::Corpus::recipe_sha256_for_local_index(paths::indexes_dir(), id) {
        None => Ok(false),
        Some(stamped) if stamped == sha => Ok(true),
        Some(stamped) => Err(format!(
            "{id}'s index was built from another recipe (stamp {stamped}, this one {sha}); \
             `ceek-enrich refresh {id}` builds it again from this one"
        )),
    }
}

/// What the read steps last ran on (the checkpoint's hash and the source
/// snapshot, [`graph_key`], when `resolve` and the export finished), and how
/// the graph was last resolved.
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
struct State {
    resolved_from: Option<String>,
    exported_from: Option<String>,
    /// The flags after the id that the graph was last resolved with, by
    /// `install` or the `resolve` verb, so a verb that changes the documents
    /// reads the graph again the same way. `None`: the record does not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    resolved_with: Option<Vec<String>>,
}

fn state_path(id: &str) -> PathBuf {
    paths::enrichment_root(id).join("install-state.json")
}

fn load_state(id: &str) -> State {
    std::fs::read(state_path(id))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn save_state(id: &str, state: &State) -> Result<(), String> {
    write_json(&state_path(id), state)
}

fn write_json<T: serde::Serialize>(path: &Path, value: &T) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("creating {}: {e}", dir.display()))?;
    }
    let tmp = path.with_extension("json.tmp");
    let bytes = serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, bytes).map_err(|e| format!("writing {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("writing {}: {e}", path.display()))
}

/// The `resolve` verb resolved `id`'s graph with `flags` (the arguments
/// after the id): recorded, so a verb that changes the documents resolves it
/// again the same way; the graph no longer matches any earlier install key.
pub(crate) fn record_resolve(id: &str, flags: Vec<String>) -> Result<(), String> {
    let mut state = load_state(id);
    state.resolved_with = Some(flags);
    state.resolved_from = None;
    state.exported_from = None;
    save_state(id, &state)
}

/// What the graph is read from: the read checkpoint and the source snapshot.
/// The snapshot is in the key because an update that changes no read window
/// still changes the rows the graph's claims are resolved against.
fn graph_key(id: &str, read: &str) -> String {
    let snapshot = corpus_index::index::history::source_snapshot(paths::index_root(id))
        .ok()
        .flatten()
        .unwrap_or_default();
    format!("{read}@{snapshot}")
}

/// `<enrichment>/<id>/read-windows.json`: each read window's id and what it
/// held ([`crate::init::window_signatures`]) when the checkpoint's entries
/// for it were read.
fn read_windows_path(id: &str) -> PathBuf {
    paths::enrichment_root(id).join("read-windows.json")
}

/// Before a verb changes `id`'s documents: record which windows the read
/// checkpoint was read from, when no record says so yet (a graph read before
/// this record was kept). The graph steps after the verb compare them with
/// the windows then, and read again only those whose words changed.
pub(crate) async fn note_read_windows(id: &str) -> Result<(), String> {
    let at = read_windows_path(id);
    if at.exists() || file_hash(&checkpoint_path(id)).is_none() {
        return Ok(());
    }
    if let Some(now) = crate::init::window_signatures(id).await? {
        write_json(&at, &now)?;
    }
    Ok(())
}

/// What carrying a read checkpoint over to the windows now did.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Carried {
    /// Windows read before whose words are unchanged, under the same id.
    pub kept: usize,
    /// Windows read before whose words are unchanged, now under another id
    /// (a window before them was added, dropped or moved).
    pub moved: usize,
    /// Windows now with no read of their words: the extract reads them.
    pub to_read: usize,
    /// Windows read before whose words no window holds now: their entries
    /// leave the checkpoint.
    pub dropped: usize,
}

/// The checkpoint's entries (`lines`, read from the windows `read`) carried
/// to the windows `now`: a window now whose words some window read before
/// held takes that read, relabelled to its id; every other entry is dropped.
/// Window ids are positions (`sec_00001`, ...), so a changed document can
/// move every window after it; matching by words, not ids, keeps their reads.
pub(crate) fn carry_read(
    lines: &[serde_json::Value],
    read: &BTreeMap<String, String>,
    now: &BTreeMap<String, String>,
) -> (Vec<serde_json::Value>, Carried) {
    let mut groups: BTreeMap<String, Vec<&serde_json::Value>> = BTreeMap::new();
    for line in lines {
        if let Some(c) = line["chapter_id"].as_str() {
            groups.entry(c.to_string()).or_default().push(line);
        }
    }
    let mut source: BTreeMap<&str, &str> = BTreeMap::new();
    let mut used: std::collections::BTreeSet<&str> = Default::default();
    let mut carried = Carried::default();
    // Unchanged under the same id first, so a move never takes a window's
    // own read from it.
    for (c, sig) in now {
        if read.get(c) == Some(sig) && groups.contains_key(c) {
            source.insert(c, c);
            used.insert(c);
            carried.kept += 1;
        }
    }
    for (c, sig) in now {
        if source.contains_key(c.as_str()) {
            continue;
        }
        let from = read
            .iter()
            .find(|(o, s)| *s == sig && groups.contains_key(*o) && !used.contains(o.as_str()));
        match from {
            Some((o, _)) => {
                source.insert(c, o);
                used.insert(o);
                carried.moved += 1;
            }
            None => carried.to_read += 1,
        }
    }
    carried.dropped = groups.keys().filter(|o| !used.contains(o.as_str())).count();
    let mut out = Vec::new();
    for (c, o) in &source {
        for line in &groups[*o] {
            let mut line = (*line).clone();
            if c != o {
                relabel(&mut line, o, c);
            }
            out.push(line);
        }
    }
    (out, carried)
}

/// Every string in `v` that is window id `from`, or starts `from/` (a
/// paragraph's local ref), now names `to`.
fn relabel(v: &mut serde_json::Value, from: &str, to: &str) {
    use serde_json::Value;
    match v {
        Value::String(s) => {
            if s == from {
                *s = to.to_string();
            } else if let Some(rest) = s.strip_prefix(from).filter(|r| r.starts_with('/')) {
                *s = format!("{to}{rest}");
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|x| relabel(x, from, to)),
        Value::Object(map) => map.values_mut().for_each(|x| relabel(x, from, to)),
        _ => {}
    }
}

/// Carry `id`'s read checkpoint to its windows now ([`carry_read`]) and
/// record those windows as the ones it is read from.
async fn carry_checkpoint(id: &str) -> Result<(), String> {
    let Some(now) = crate::init::window_signatures(id).await? else {
        return Err(format!("{id} has no window manifest; `init` writes it"));
    };
    let at = read_windows_path(id);
    let checkpoint = checkpoint_path(id);
    let read: Option<BTreeMap<String, String>> = std::fs::read(&at)
        .ok()
        .map(|b| serde_json::from_slice(&b))
        .transpose()
        .map_err(|e| format!("{}: {e}", at.display()))?;
    let text = std::fs::read_to_string(&checkpoint).unwrap_or_default();
    let lines = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(serde_json::from_str)
        .collect::<Result<Vec<serde_json::Value>, _>>()
        .map_err(|e| format!("{}: {e}", checkpoint.display()))?;
    match read {
        Some(read) if !lines.is_empty() => {
            let (out, c) = carry_read(&lines, &read, &now);
            if out != lines {
                let mut body = String::new();
                for line in &out {
                    body.push_str(&line.to_string());
                    body.push('\n');
                }
                let tmp = checkpoint.with_extension("jsonl.tmp");
                std::fs::write(&tmp, body).map_err(|e| format!("{}: {e}", tmp.display()))?;
                std::fs::rename(&tmp, &checkpoint)
                    .map_err(|e| format!("{}: {e}", checkpoint.display()))?;
            }
            println!(
                "  {id}: {} window(s) as read before, {} moved, {} to read; {} earlier read(s) dropped",
                c.kept, c.moved, c.to_read, c.dropped
            );
        }
        None if !lines.is_empty() => println!(
            "  {id}: no record of the windows its read was made from; the read is taken as made from the windows now"
        ),
        _ => {}
    }
    write_json(&at, &now)
}

fn checkpoint_path(id: &str) -> PathBuf {
    paths::runs_dir(id).join("_phase1_checkpoint.jsonl")
}

fn file_hash(path: &Path) -> Option<String> {
    std::fs::read(path)
        .ok()
        .filter(|b| !b.is_empty())
        .map(|b| blake3::hash(&b).to_hex().to_string())
}

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_string()).collect()
}

/// Write config.json (once) and point it at the given reader and embedder.
async fn configure(
    id: &str,
    models: &Models,
    reader: &str,
    reader_url: &str,
) -> Result<(), String> {
    let embed_url = models.embed_base_url.as_deref().unwrap_or_default();
    if !paths::config_path(id).exists() {
        let rc = crate::init::cmd_init(&args(&[
            id,
            "--from-corpus",
            id,
            "--chat-model",
            reader,
            "--embed-model",
            &models.embed_model,
            "--embed-base-url",
            embed_url,
        ]))
        .await;
        if rc != 0 {
            return Err(format!("init {id} exited {rc}"));
        }
    }
    let mut cfg = EnrichConfig::load(id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("{id}: init wrote no config.json"))?;
    // A read is one reader's: answers mixed from two readers would be one
    // graph claiming a read neither made.
    if cfg.chat_model != reader {
        return Err(format!(
            "{id} is being read by `{}`, and `{reader}` was given; to read it with `{reader}`, \
             install into a fresh data root (SOVEREIGN_DATA_DIR) or move {} aside",
            cfg.chat_model,
            paths::enrichment_root(id).display()
        ));
    }
    if cfg.embed_model != models.embed_model {
        return Err(format!(
            "{id}'s graph is embedded with `{}`, and `{}` was given",
            cfg.embed_model, models.embed_model
        ));
    }
    // The URLs may move between runs; the models may not.
    cfg.base_url = reader_url.to_string();
    cfg.embed_base_url = Some(embed_url.to_string());
    cfg.save().map_err(|e| e.to_string())?;
    println!(
        "  {id}: reader {reader} at {reader_url}; embed {} at {embed_url}",
        models.embed_model
    );
    Ok(())
}

/// How the graph steps resolve a graph the document reader read: the model
/// answers only what no earlier run of it answered (`corpus_engine::
/// enrichment::asker`), so a resolve after a small change asks only the new
/// questions, and a resolve run again after a failure asks none twice.
const READ_RESOLVE: [&str; 2] = ["--asker", "recorded"];

/// The graph steps after the index, run by `install` and, after the
/// documents changed, by `update`, `reindex` and `refresh`
/// ([`after_documents_changed`]): init, extract, resolve, export, each run
/// only as far as it is not done. The read checkpoint is first carried to the
/// windows now ([`carry_checkpoint`]), so only windows whose words changed
/// cost a read. `Err` carries the line to print.
pub(crate) async fn read_into_graph(id: &str, models: &Models) -> Result<(), String> {
    let Some((reader, reader_url)) = models.reader.as_ref() else {
        return Err("no reader given".into());
    };
    configure(id, models, reader, reader_url).await?;
    carry_checkpoint(id).await?;

    let checkpoint = checkpoint_path(id);
    if file_hash(&checkpoint).is_some() {
        let rc = crate::extract::run_extract(&args(&[id, "--retry-failed"])).await;
        if rc != 0 {
            return Err(format!(
                "retrying {id}'s failed windows exited {rc}; `ceek-enrich install {id}` tries them again"
            ));
        }
    }
    // A window the checkpoint no longer covers is asked through the answer
    // store: a question asked before, word for word, by this reader, gets its
    // recorded answer, which the read then checks as any answer. The
    // checkpoint's fingerprint covers each document's whole metadata, the
    // prompt only the declared fields, so a field added to the source
    // (sep-prep's `entry_title`) unsettled every read: refresh on 20 SEP
    // entries asked again questions it held the answers to, word for word
    // (2026-12-18, 31 of 162 asked before it was stopped). Failed windows are
    // retried above with a fresh answer.
    let rc = crate::extract::run_extract(&args(&[id, "--full", "--resume", "--asker", "recorded"]))
        .await;
    if rc != 0 {
        return Err(format!(
            "reading {id} exited {rc}; `ceek-enrich install {id}` resumes it and retries the windows that failed"
        ));
    }
    let rc = crate::extract::run_extract(&args(&[id, "--finalize"])).await;
    if rc != 0 {
        return Err(format!("promoting {id}'s read checkpoint exited {rc}"));
    }
    let read = file_hash(&checkpoint).ok_or_else(|| {
        format!(
            "{id}: the read left no checkpoint at {}",
            checkpoint.display()
        )
    })?;
    let key = graph_key(id, &read);

    let mut state = load_state(id);
    let atoms = paths::index_root(id).join("atlas").join("atoms.json");
    if state.resolved_from.as_deref() == Some(key.as_str()) && atoms.is_file() {
        println!("  {id}: resolved from this read already");
    } else {
        let flags: Vec<String> = READ_RESOLVE.iter().map(|s| (*s).to_string()).collect();
        resolve_graph(id, &flags).await?;
        state = load_state(id);
        state.resolved_from = Some(key.clone());
        save_state(id, &state)?;
    }
    if state.exported_from.as_deref() == Some(key.as_str()) {
        println!("  {id}: exported from this read already");
    } else {
        export_graph(id).await?;
        state.exported_from = Some(key);
        save_state(id, &state)?;
    }
    if pinned(&paths::index_root(id)) {
        println!(
            "  {id}: graph built; its claims carry read pins, so its answers' rows carry tokens"
        );
        Ok(())
    } else {
        Err(format!(
            "{id}: the graph was built but no claim in {} carries a read pin, so no answer from it carries a token",
            atoms.display()
        ))
    }
}

/// `resolve <id> <flags>` without its kept re-run (the verb that ran the
/// graph steps runs the kept questions once, after them), recorded.
async fn resolve_graph(id: &str, flags: &[String]) -> Result<(), String> {
    let mut a = vec![id.to_string()];
    a.extend(flags.iter().cloned());
    crate::resolve_quietly(&a)
        .await
        .map(|_| ())
        .map_err(|rc| format!("resolving {id} exited {rc}"))
}

async fn export_graph(id: &str) -> Result<(), String> {
    let rc = Box::pin(crate::ontology(&args(&["export", id]))).await;
    if rc == 0 {
        Ok(())
    } else {
        Err(format!("exporting {id}'s graph exited {rc}"))
    }
}

/// After `verb` changed `id`'s documents (its index updated and its read
/// windows written again): read the graph again the way it was last read,
/// so the kept questions that run next answer from the new claims.
///
/// - Resolved with `--no-reader` (its claims read by the recipe's rules): the
///   same `resolve` again and the export; no model reads.
/// - Read by the document reader: the graph steps ([`read_into_graph`]),
///   with the reader from `given` or the models file. With none, the index
///   stays updated and the graph is said to be behind, with the command that
///   brings it current.
/// - Otherwise (no graph, or one the record does not say how it was
///   resolved): the graph is left as it was and said to be behind.
///
/// Prints what it did; the `bool` is false when a step that ran failed.
pub(crate) async fn after_documents_changed(
    id: &str,
    given: &Given,
    verb: &str,
) -> (crate::kept::Graph, bool) {
    use crate::kept::Graph;
    let state = load_state(id);
    let behind = |why: String| {
        // `refresh` swaps in a new index without the graph; the others keep
        // the graph read from the old documents.
        let left = if verb == "refresh" {
            "so the record has no graph until it is"
        } else {
            "so it holds what was read before"
        };
        let note = crate::program::spell(&format!(
            "`{verb}` changed the documents, and the graph was not read again, {left}: {why}"
        ));
        println!("  {verb} {id}: {note}");
        Graph::Behind(note)
    };
    if let Some(flags) = state
        .resolved_with
        .as_ref()
        .filter(|f| f.iter().any(|a| a == "--no-reader"))
    {
        println!(
            "  {verb} {id}: the graph is read again as it was last resolved (`resolve {id} {}`)",
            flags.join(" ")
        );
        let done = match resolve_graph(id, flags).await {
            Ok(()) => export_graph(id).await,
            Err(e) => Err(e),
        };
        return match done {
            Ok(()) => (Graph::Read, true),
            Err(e) => (
                behind(format!(
                    "{e}; `ceek-enrich resolve {id} {}` reads it again",
                    flags.join(" ")
                )),
                false,
            ),
        };
    }
    let reads = matches!(
        crate::init::ontology_spec_at(&crate::init::recipe_path(id)),
        Ok(Some(spec)) if spec.policies().reads_documents()
    );
    let has_graph = file_hash(&checkpoint_path(id)).is_some()
        || state.resolved_with.is_some()
        || paths::index_root(id)
            .join("atlas")
            .join("atoms.json")
            .is_file();
    if !has_graph {
        return (Graph::of(id, verb), true);
    }
    if !reads {
        return (
            behind(format!(
                "the document reader does not read {id}'s recipe, and the record does not say how its graph \
                 was resolved; `ceek-enrich resolve {id}` (after `extract` where a reader reads it) reads it again"
            )),
            true,
        );
    }
    let command = match build_for(id) {
        Build::Command(c) => c,
        Build::None(why) => why,
    };
    match resolve_models(given, true) {
        Err(missing) => (
            behind(format!(
                "{}. `{command}` with the reader (--reader-model and --reader-base-url, or a models file) \
                 reads the changed windows and brings it current, and the kept questions run again after it",
                missing.lines().collect::<Vec<_>>().join("; ")
            )),
            true,
        ),
        Ok(models) => {
            println!("  {verb} {id}: the graph is read again from the changed windows");
            match read_into_graph(id, &models).await {
                Ok(()) => (Graph::Read, true),
                Err(e) => (
                    behind(format!(
                        "{e}; `{command}` resumes it, reading only the windows not yet read"
                    )),
                    false,
                ),
            }
        }
    }
}

const PIN: &[u8] = corpus_engine::enrichment::atlas::resolution_rules::PIN_ATTRIBUTE.as_bytes();

/// Whether any claim in the graph under `index` carries a read pin, the
/// thing a row's token is made from. Read in blocks and stopped at the first
/// one: a pinned graph names one in its first claim, an unpinned one is read
/// to its end (407 MB for the largest under ~/.svrnmesh on 2026-12-06).
pub(crate) fn pinned(index: &Path) -> bool {
    let Ok(mut file) = std::fs::File::open(index.join("atlas").join("atoms.json")) else {
        return false;
    };
    let mut buf = vec![0u8; 1 << 20];
    let mut kept = 0usize;
    loop {
        let n = match file.read(&mut buf[kept..]) {
            Ok(0) | Err(_) => return false,
            Ok(n) => n,
        };
        let end = kept + n;
        if buf[..end].windows(PIN.len()).any(|w| w == PIN) {
            return true;
        }
        // Keep the tail a pin could start in.
        let tail = PIN.len().saturating_sub(1).min(end);
        buf.copy_within(end - tail..end, 0);
        kept = tail;
    }
}

/// For a record with no graph, or a graph with no read pins: the one command
/// that builds it with pins, or why there is none.
pub(crate) enum Build {
    Command(String),
    None(String),
}

pub(crate) fn build_for(id: &str) -> Build {
    let installed = corpus_engine::recipe_install::recipe_path_in(&paths::recipes_dir(), id);
    let recipe = if installed.is_file() {
        match corpus_engine::Recipe::from_file(&installed) {
            Ok(r) => r,
            Err(e) => {
                return Build::None(format!(
                    "its recipe {} does not load: {e}",
                    installed.display()
                ));
            }
        }
    } else {
        match corpus_engine::recipe_source::default_source()
            .recipe_toml(id)
            .map(corpus_engine::Recipe::from_toml)
        {
            Some(Ok(r)) => r,
            Some(Err(e)) => return Build::None(format!("its shipped recipe does not load: {e}")),
            None => {
                return Build::None(
                    "no recipe for it is installed or shipped, so nothing here builds it".into(),
                );
            }
        }
    };
    if reads_documents(&recipe) {
        // A parameter the user must give (a source the recipe may not ship)
        // is part of the one command.
        let params: String = recipe
            .parameters
            .iter()
            .filter(|(_, spec)| spec.required && spec.default.is_none())
            .map(|(name, _)| format!(" --param {name}=<{name}>"))
            .collect();
        Build::Command(crate::program::spell(&format!(
            "ceek-enrich install {id}{params}"
        )))
    } else {
        Build::None(
            "the document reader does not read its recipe (it declares no `[enrichment.ontology]` \
             the reader reads, e.g. `reader = \"document\"`), so no install gives its answers tokens"
                .into(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn given(pairs: &[(&str, &str)]) -> Given {
        let mut g = Given::default();
        for (k, v) in pairs {
            let v = Some((*v).to_string());
            match *k {
                "embed_model" => g.embed_model = v,
                "embed_base_url" => g.embed_base_url = v,
                "reader_model" => g.reader_model = v,
                "reader_base_url" => g.reader_base_url = v,
                "models_file" => g.models_file = v,
                _ => unreachable!(),
            }
        }
        g
    }

    fn models_file(dir: &tempfile::TempDir, name: &str, text: &str) -> String {
        let file = dir.path().join(name);
        std::fs::write(&file, text).unwrap();
        file.to_str().unwrap().to_string()
    }

    /// A hosted section names the variable holding its key. An install or an
    /// ask refuses when the variable is not set, naming it; the guide reads
    /// on and says so in the section's own line. The key is never read from
    /// the file.
    #[test]
    fn a_hosted_sections_key_variable_must_be_set_and_is_named_when_it_is_not() {
        let dir = tempfile::tempdir().unwrap();
        let file = models_file(
            &dir,
            "m.toml",
            "[embed]\nmodel = \"e\"\nbase_url = \"http://127.0.0.1:1\"\n\
             [reader]\nmodel = \"r\"\nbase_url = \"https://unset-key.ceek-models.invalid\"\n\
             api_key_env = \"CEEK_TEST_KEY_NEVER_SET\"\nconsent = \"personal\"\n",
        );
        let err = resolve_models(&given(&[("models_file", &file)]), true).unwrap_err();
        assert_eq!(
            err,
            "[reader] api_key_env names CEEK_TEST_KEY_NEVER_SET, which is not set"
        );
        let err = models_view(Some(&file)).unwrap_err();
        assert!(err.contains("CEEK_TEST_KEY_NEVER_SET"), "{err}");

        let view = models_view_for_guide(Some(&file)).expect("the guide reads on");
        let [embed, reader, _] = &view.access;
        assert_eq!(embed.blocked("embed"), None, "a server on this machine");
        assert_eq!(
            reader.key_var,
            Some(("CEEK_TEST_KEY_NEVER_SET".to_string(), false))
        );
        let why = reader.blocked("reader").expect("no key, no use");
        assert!(why.contains("CEEK_TEST_KEY_NEVER_SET"), "{why}");

        let literal = models_file(
            &dir,
            "literal.toml",
            "[reader]\nmodel = \"r\"\nbase_url = \"https://x.invalid\"\napi_key = \"sk-1\"\n",
        );
        let err = models_view_for_guide(Some(&literal)).unwrap_err();
        assert!(
            err.contains("api_key"),
            "a key in the file is refused: {err}"
        );
    }

    /// A server off this machine is sent nothing until its section says
    /// `consent`, in the closed set; a server on this machine needs no such
    /// line; and two sections naming one server say the same of it.
    #[test]
    fn a_server_off_this_machine_needs_consent_and_one_server_has_one_answer() {
        let dir = tempfile::tempdir().unwrap();
        let section = |name: &str, host: &str, more: &str| {
            format!(
                "[{name}]\nmodel = \"m\"\nbase_url = \"https://{host}.ceek-models.invalid\"\n{more}"
            )
        };

        let file = models_file(&dir, "none.toml", &section("reader", "no-consent", ""));
        let view = models_view(Some(&file)).unwrap();
        let why = view.access[1]
            .blocked("reader")
            .expect("no consent, no text");
        assert!(why.contains("consent = \"personal\""), "{why}");

        let file = models_file(
            &dir,
            "yes.toml",
            &section("reader", "consented", "consent = \"personal\"\n"),
        );
        let view = models_view(Some(&file)).unwrap();
        assert_eq!(view.access[1].blocked("reader"), None);
        assert_eq!(view.access[1].consent.as_deref(), Some("personal"));

        let file = models_file(
            &dir,
            "typo.toml",
            &section("reader", "typo", "consent = \"everything\"\n"),
        );
        let err = models_view(Some(&file)).unwrap_err();
        assert!(err.starts_with("[reader] consent:"), "{err}");

        let two = format!(
            "{}{}",
            section("embed", "shared", ""),
            section("reader", "shared", "consent = \"personal\"\n")
        );
        let file = models_file(&dir, "two.toml", &two);
        let err = models_view(Some(&file)).unwrap_err();
        assert!(
            err.contains("[embed] and [reader] name the same server"),
            "{err}"
        );
    }

    /// The one default place, and the older one read only while the new one
    /// is empty.
    #[test]
    fn the_models_file_is_ceeks_and_the_older_one_only_without_it() {
        let config = tempfile::tempdir().unwrap();
        let at = |dir: &str| config.path().join(dir).join("models.toml");
        assert_eq!(default_models_path(config.path()), at("ceek"));
        for dir in ["ceek-enrich", "ceek"] {
            std::fs::create_dir(config.path().join(dir)).unwrap();
            std::fs::write(at(dir), "").unwrap();
            assert_eq!(default_models_path(config.path()), at(dir));
        }
    }

    /// A read needs all four; each missing one is named with its flag, none
    /// is filled in; the file fills what the flags leave, and a flag wins.
    #[test]
    fn every_model_comes_from_a_flag_or_the_file_and_none_is_defaulted() {
        let dir = tempfile::tempdir().unwrap();
        let absent = dir.path().join("absent.toml");
        let absent = absent.to_str().unwrap();
        let err = resolve_models(&given(&[("models_file", absent)]), true).unwrap_err();
        assert!(
            err.contains("models file"),
            "a named file must exist: {err}"
        );

        let empty = dir.path().join("empty.toml");
        std::fs::write(&empty, "").unwrap();
        let empty = empty.to_str().unwrap();
        let err = resolve_models(&given(&[("models_file", empty)]), true).unwrap_err();
        for flag in [
            "--embed-model",
            "--embed-base-url",
            "--reader-model",
            "--reader-base-url",
        ] {
            assert!(err.contains(flag), "{flag} not named in: {err}");
        }
        // An install that ends at the index needs the embed model only.
        let m = resolve_models(
            &given(&[("models_file", empty), ("embed_model", "e")]),
            false,
        )
        .unwrap();
        assert!(m.reader.is_none() && m.embed_base_url.is_none());

        let file = dir.path().join("models.toml");
        std::fs::write(
            &file,
            "[embed]\nmodel = \"e\"\nbase_url = \"http://e\"\n[reader]\nmodel = \"r\"\nbase_url = \"http://r\"\n",
        )
        .unwrap();
        let file = file.to_str().unwrap();
        let m = resolve_models(
            &given(&[("models_file", file), ("reader_model", "flag")]),
            true,
        )
        .unwrap();
        assert_eq!(m.embed_model, "e");
        assert_eq!(m.embed_base_url.as_deref(), Some("http://e"));
        assert_eq!(m.reader, Some(("flag".into(), "http://r".into())));

        let typo = dir.path().join("typo.toml");
        std::fs::write(&typo, "[reader]\nmodle = \"r\"\n").unwrap();
        assert!(resolve_models(&given(&[("models_file", typo.to_str().unwrap())]), true).is_err());
    }

    #[test]
    fn pinned_finds_a_pin_across_a_block_edge_and_none_where_there_is_none() {
        let dir = tempfile::tempdir().unwrap();
        let atlas = dir.path().join("atlas");
        std::fs::create_dir_all(&atlas).unwrap();
        assert!(!pinned(dir.path()), "no atoms.json");
        let mut body = vec![b' '; (1 << 20) - 5];
        body.extend_from_slice(b"\"__document_read_pin\": {}");
        std::fs::write(atlas.join("atoms.json"), &body).unwrap();
        assert!(pinned(dir.path()));
        std::fs::write(atlas.join("atoms.json"), vec![b'x'; (1 << 21) + 7]).unwrap();
        assert!(!pinned(dir.path()));
    }

    fn entry(window: &str) -> serde_json::Value {
        serde_json::json!({"kind": "success", "chapter_id": window, "extracted": {
            "chapter_id": window, "section_extraction": {"section_id": window, "claims": [
                {"attributes": {"__document_read_local_ref": format!("{window}/p1")}}]}}})
    }

    fn windows(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(w, s)| ((*w).to_string(), (*s).to_string()))
            .collect()
    }

    /// Only a window whose words changed is left to read: an unchanged one
    /// keeps its read, under its new id when a document before it moved it.
    #[test]
    fn a_read_is_kept_for_every_window_whose_words_are_unchanged() {
        let lines = vec![entry("sec_00001"), entry("sec_00002"), entry("sec_00003")];
        let read = windows(&[("sec_00001", "a"), ("sec_00002", "b"), ("sec_00003", "c")]);

        // One window's words changed: it alone is read again.
        let now = windows(&[("sec_00001", "a"), ("sec_00002", "b2"), ("sec_00003", "c")]);
        let (out, carried) = carry_read(&lines, &read, &now);
        assert_eq!(
            carried,
            Carried {
                kept: 2,
                moved: 0,
                to_read: 1,
                dropped: 1
            }
        );
        let ids: Vec<&str> = out
            .iter()
            .map(|l| l["chapter_id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, ["sec_00001", "sec_00003"]);

        // A document added before the last two moves them; their reads move
        // with them, every id in them relabelled, and only the new one is read.
        let now = windows(&[
            ("sec_00001", "a"),
            ("sec_00002", "new"),
            ("sec_00003", "b"),
            ("sec_00004", "c"),
        ]);
        let (out, carried) = carry_read(&lines, &read, &now);
        assert_eq!(
            carried,
            Carried {
                kept: 1,
                moved: 2,
                to_read: 1,
                dropped: 0
            }
        );
        assert_eq!(out.len(), 3);
        let moved = out
            .iter()
            .find(|l| l["chapter_id"] == "sec_00004")
            .expect("c's read is now window 4's");
        assert_eq!(moved["extracted"]["chapter_id"], "sec_00004");
        assert_eq!(
            moved["extracted"]["section_extraction"]["section_id"],
            "sec_00004"
        );
        assert_eq!(
            moved["extracted"]["section_extraction"]["claims"][0]["attributes"]["__document_read_local_ref"],
            "sec_00004/p1"
        );

        // Nothing changed: the checkpoint is as it was.
        let (out, carried) = carry_read(&lines, &read, &read);
        assert_eq!(out, lines);
        assert_eq!(carried.kept, 3);
    }
}
